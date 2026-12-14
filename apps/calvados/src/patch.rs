//! Changes to the title's code, for larp's title hooks (`crate::hooks`): bytes replaced
//! only where they are the bytes expected, and functions replaced by a jump to ours.
//!
//! A `jmp rel32` reaches 2 GiB; Calvados' own code lies near address 0 and the title at
//! 0x140000000, so a replacement jumps to a stub placed beside the title, which jumps on
//! to our function with an absolute jump.

use std::sync::Mutex;

/// Why a change was not made.
#[derive(Debug)]
pub enum Refused {
    /// The bytes there are not the ones expected (another build, or patched already).
    OtherCode(usize, Vec<u8>),
    /// No stub could be placed within a jump's reach of the title.
    NoRoom,
    /// A length the change does not fit.
    Length(usize),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::OtherCode(at, found) => write!(f, "the code at {at:#x} is {found:02x?}, not the bytes expected"),
            Refused::NoRoom => write!(f, "no memory within a jump's reach of the title"),
            Refused::Length(n) => write!(f, "a change of {n} bytes does not fit"),
        }
    }
}

/// Pages made writable before entry (`writable`), trampoline chunks (`near`), and
/// split data-only pages (`near_split`). [`seal`] restores exact PE section permissions
/// on the title image, seals `NEAR_CHUNKS` to `PROT_READ | PROT_EXEC`, and seals
/// `NEAR_DATA_CHUNKS` to `PROT_READ | PROT_WRITE` (never RX!) before any title code runs
/// so Rosetta 2 never tracks `.text` or trampolines as self-modifying code.
static PATCHED_PAGES: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static NEAR_CHUNKS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());
static NEAR_DATA_CHUNKS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

unsafe extern "C" {
    fn sys_icache_invalidate(start: *mut libc::c_void, len: usize);
}

/// Makes the title's pages holding `[at, at+len)` writable (and keeps them executable),
/// recording the range so [`seal`] restores `PROT_READ | PROT_EXEC` before title entry.
fn writable(at: usize, len: usize) {
    let page = at & !0xfff;
    let pages = (at + len - page).next_multiple_of(0x1000);
    // SAFETY: the title's own mapped code pages; they stay executable.
    unsafe { libc::mprotect(page as *mut libc::c_void, pages, libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC) };
    PATCHED_PAGES.lock().unwrap_or_else(|e| e.into_inner()).push((page, pages));
}

/// Writes raw bytes into title code before any title thread runs, tracking the page for [`seal`].
///
/// # Safety
/// `at` is mapped title code and no thread executes it yet.
pub unsafe fn write_pre_entry(at: usize, code: &[u8]) {
    if code.is_empty() {
        return;
    }
    writable(at, code.len());
    // SAFETY: by contract, `[at, at + code.len())` is mapped and writable before entry.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        sys_icache_invalidate(at as *mut libc::c_void, code.len());
    }
}

fn seal_near_chunks() -> (usize, usize) {
    let mut chunks = NEAR_CHUNKS.lock().unwrap_or_else(|e| e.into_inner());
    let mut data_chunks = NEAR_DATA_CHUNKS.lock().unwrap_or_else(|e| e.into_inner());
    let mut sealed_rx = 0usize;
    for (chunk, len) in chunks.drain(..) {
        // SAFETY: anonymous trampoline chunks allocated by `near`/`near_split` before entry.
        unsafe {
            sys_icache_invalidate(chunk as *mut libc::c_void, len);
            libc::mprotect(chunk as *mut libc::c_void, len, libc::PROT_READ | libc::PROT_EXEC);
        }
        sealed_rx += 1;
    }
    let mut sealed_rw = 0usize;
    for (chunk, len) in data_chunks.drain(..) {
        // SAFETY: anonymous writable-data prefix chunks allocated by `near_split` before entry.
        unsafe {
            libc::mprotect(chunk as *mut libc::c_void, len, libc::PROT_READ | libc::PROT_WRITE);
        }
        sealed_rw += 1;
    }
    // Reset `NEAR` cursor so any unexpected post-seal allocation takes a fresh page
    // rather than writing into a sealed RX chunk.
    *NEAR.lock().unwrap_or_else(|e| e.into_inner()) = (0, 0);
    (sealed_rx, sealed_rw)
}

/// Seals every patched image section back to its original PE protection (via
/// [`crate::image::protect`]: `.text` → `RX`, `.rdata` → `R`, `.data` → `RW`, never
/// stripping `PROT_WRITE` from writable data sections), seals every trampoline chunk
/// allocated by [`near`] to `PROT_READ | PROT_EXEC`, seals data prefixes of [`near_split`]
/// to `PROT_READ | PROT_WRITE`, and flushes the instruction cache before title execution
/// begins. Prevents Rosetta 2 from tracking `.text` or trampolines as self-modifying code
/// (`TranslationCacheJit.cpp:197 handle_jit_breakpoint`).
pub fn seal(exe: &crate::modules::Module) {
    let mut pages = PATCHED_PAGES.lock().unwrap_or_else(|e| e.into_inner());
    for (page, len) in pages.drain(..) {
        // SAFETY: ranges recorded from mapped title pages before entry.
        unsafe { sys_icache_invalidate(page as *mut libc::c_void, len) };
    }
    if let Err(e) = crate::image::protect(&exe.m) {
        eprintln!("calvados: patch: restoring PE section protections failed: {e}");
    }
    let (sealed_rx, sealed_rw) = seal_near_chunks();
    if sealed_rx > 0 || sealed_rw > 0 {
        tracing::debug!(sealed_rx, sealed_rw, "patch: sealed near chunks (RX code / RW data)");
    }
}

fn check(at: usize, expected: &[u8]) -> Result<(), Refused> {
    // SAFETY: the title's mapped code, as many bytes as expected.
    let found = unsafe { std::slice::from_raw_parts(at as *const u8, expected.len()) };
    if found == expected { Ok(()) } else { Err(Refused::OtherCode(at, found.to_vec())) }
}

/// Writes `new` over `old` at `at`, if the bytes there are `old`.
///
/// # Safety
/// `at` is the title's mapped code, no thread runs it yet, and `new` is code that
/// belongs there.
pub unsafe fn patch(at: usize, old: &[u8], new: &[u8]) -> Result<(), Refused> {
    if old.is_empty() || new.len() != old.len() {
        return Err(Refused::Length(new.len()));
    }
    check(at, old)?;
    writable(at, old.len());
    // SAFETY: by the contract; the pages are writable now.
    unsafe { std::ptr::copy_nonoverlapping(new.as_ptr(), at as *mut u8, new.len()) };
    Ok(())
}

/// Replaces the function at `at`, whose first bytes are `entry` (at least 5), by `hook`
/// (a `win64` function of the same signature): a jump there, the rest of `entry` `int3`.
///
/// # Safety
/// As [`patch`]; `hook` lives as long as the process.
pub unsafe fn replace(at: usize, entry: &[u8], hook: usize) -> Result<(), Refused> {
    if entry.len() < 5 {
        return Err(Refused::Length(entry.len()));
    }
    check(at, entry)?;
    let stub = stub(at, hook)?;
    let rel = i32::try_from(stub as i64 - (at as i64 + 5)).map_err(|_| Refused::NoRoom)?;
    let mut code = vec![0xccu8; entry.len()];
    code[0] = 0xe9;
    code[1..5].copy_from_slice(&rel.to_le_bytes());
    writable(at, code.len());
    // SAFETY: by the contract; the pages are writable now.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len()) };
    Ok(())
}

/// Aims the direct call at `at` (its five bytes `old`, an `E8 rel32`) at `hook` (a
/// `win64` function of the called one's signature), through a stub beside the title.
///
/// # Safety
/// As [`patch`]; `hook` lives as long as the process.
pub unsafe fn call_site(at: usize, old: &[u8; 5], hook: usize) -> Result<(), Refused> {
    if old[0] != 0xe8 {
        return Err(Refused::OtherCode(at, old.to_vec()));
    }
    check(at, old)?;
    let stub = stub(at, hook)?;
    let rel = i32::try_from(stub as i64 - (at as i64 + 5)).map_err(|_| Refused::NoRoom)?;
    let mut new = [0xe8u8; 5];
    new[1..].copy_from_slice(&rel.to_le_bytes());
    // SAFETY: by the contract.
    unsafe { patch(at, old, &new) }
}

/// Memory of ours beside the title: `[next, end)` of the current chunk.
static NEAR: Mutex<(usize, usize)> = Mutex::new((0, 0));
const CHUNK: usize = 1 << 20;

/// `size` bytes (16-aligned) of executable memory within a jump's reach of `near`.
pub fn near(near: usize, size: usize) -> Result<usize, Refused> {
    let size = size.next_multiple_of(16);
    let mut n = NEAR.lock().unwrap_or_else(|e| e.into_inner());
    let reach = |p: usize| (p as i64 - near as i64).unsigned_abs() < (1 << 31) - CHUNK as u64;
    if n.0 == 0 || n.0 + size > n.1 || !reach(n.0) {
        let len = CHUNK.max(size.next_multiple_of(0x1000));
        // Above the title's image (which starts at `near` or below): the first free range
        // from 256 MiB past it.
        let hint = (near + (256 << 20)) & !0xffff;
        // SAFETY: anonymous memory placed by the kernel at or above the hint.
        let p = unsafe {
            libc::mmap(
                hint as *mut libc::c_void,
                len,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if p == libc::MAP_FAILED || !reach(p as usize) {
            if p != libc::MAP_FAILED {
                // SAFETY: the mapping just made, out of reach.
                unsafe { libc::munmap(p, len) };
            }
            return Err(Refused::NoRoom);
        }
        *n = (p as usize, p as usize + len);
        NEAR_CHUNKS.lock().unwrap_or_else(|e| e.into_inner()).push((p as usize, len));
    }
    let at = n.0;
    n.0 += size;
    Ok(at)
}

/// `size` bytes of writable, non-executable (`PROT_READ | PROT_WRITE`) data memory within
/// RIP-relative reach of `near` (e.g. the enlarged alias page table filled by
/// `XMemAllocatePhysicalPages`). Never sealed to `PROT_READ | PROT_EXEC` by [`seal`].
pub fn near_data(near: usize, size: usize) -> Result<usize, Refused> {
    const PAGE16K: usize = 0x4000;
    let len = size.max(PAGE16K).next_multiple_of(PAGE16K);
    let reach = |p: usize| (p as i64 - near as i64).unsigned_abs() < (1 << 31) - len as u64;
    let hint = (near + (256 << 20)) & !0xffff;
    // SAFETY: anonymous writable data mapping placed by the kernel at or above the hint.
    let p = unsafe {
        libc::mmap(
            hint as *mut libc::c_void,
            len,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if p == libc::MAP_FAILED || !reach(p as usize) {
        if p != libc::MAP_FAILED {
            // SAFETY: mapping just created, out of reach.
            unsafe { libc::munmap(p, len) };
        }
        return Err(Refused::NoRoom);
    }
    Ok(p as usize)
}

/// Contiguous near mapping split on Apple Silicon's 16 KiB hardware page boundary into a
/// writable-data prefix `[base, base + data_size)` and an executable-code suffix
/// `[base + data_size, base + data_size + code_size)`.
///
/// Mapped `RWX` while pre-entry patches write both halves; [`seal`] drops `PROT_EXEC` on
/// the data prefix (`RW`) and drops `PROT_WRITE` on the code suffix (`RX`) so runtime
/// writes (e.g. `larp-ultrawide` HUD thread-ID slots) never touch an executable 16 KiB
/// page and never trigger Rosetta 2's self-modifying-code trap.
pub fn near_split(near: usize, data_size: usize, code_size: usize) -> Result<usize, Refused> {
    const PAGE16K: usize = 0x4000;
    if data_size == 0 || data_size % PAGE16K != 0 || code_size == 0 {
        return Err(Refused::Length(data_size + code_size));
    }
    let code_len = code_size.next_multiple_of(PAGE16K);
    let total = data_size + code_len;
    let reach = |p: usize| (p as i64 - near as i64).unsigned_abs() < (1 << 31) - total as u64;
    let hint = (near + (256 << 20)) & !0xffff;
    // SAFETY: anonymous mapping placed by the kernel at or above the hint (always page-aligned).
    let p = unsafe {
        libc::mmap(
            hint as *mut libc::c_void,
            total,
            libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
            libc::MAP_PRIVATE | libc::MAP_ANON,
            -1,
            0,
        )
    };
    if p == libc::MAP_FAILED || !reach(p as usize) || (p as usize) % PAGE16K != 0 {
        if p != libc::MAP_FAILED {
            // SAFETY: mapping just created, out of reach or misaligned.
            unsafe { libc::munmap(p, total) };
        }
        return Err(Refused::NoRoom);
    }
    let base = p as usize;
    NEAR_DATA_CHUNKS.lock().unwrap_or_else(|e| e.into_inner()).push((base, data_size));
    NEAR_CHUNKS.lock().unwrap_or_else(|e| e.into_inner()).push((base + data_size, code_len));
    Ok(base)
}

/// A stub near `at` that jumps to `hook`: `jmp [rip+0]` and the address.
fn stub(at: usize, hook: usize) -> Result<usize, Refused> {
    let s = near(at, 16)?;
    let mut code = [0xccu8; 16];
    code[..6].copy_from_slice(&[0xff, 0x25, 0, 0, 0, 0]);
    code[6..14].copy_from_slice(&(hook as u64).to_le_bytes());
    // SAFETY: 16 bytes of our own executable memory, just taken.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), s as *mut u8, 16) };
    Ok(s)
}

/// Puts `hook` in place of the function at `at`, whose first bytes are `entry` (whole
/// instructions, at least 5, none a relative branch nor branched into), and returns what
/// to call for the function as it was: a copy of `entry` beside the title (each 32-bit
/// RIP-relative displacement at the offsets `rip_relative` aimed again), then a jump to
/// the rest of the function. On an error the function is as it was.
///
/// # Safety
/// As [`replace`]; `hook` has the function's signature (`win64`).
pub unsafe fn detour(at: usize, entry: &[u8], rip_relative: &[usize], hook: usize) -> Result<usize, Refused> {
    let len = entry.len();
    if !(5..=32).contains(&len) || rip_relative.iter().any(|&r| r + 4 > len) {
        return Err(Refused::Length(len));
    }
    check(at, entry)?;
    let copy = near(at, len + 14)?;
    let mut code = entry.to_vec();
    for &r in rip_relative {
        let old = i32::from_le_bytes(code[r..r + 4].try_into().expect("four bytes"));
        let aimed = (at + r + 4).wrapping_add_signed(old as isize);
        let new = i32::try_from(aimed as i64 - (copy + r + 4) as i64).map_err(|_| Refused::NoRoom)?;
        code[r..r + 4].copy_from_slice(&new.to_le_bytes());
    }
    // jmp [rip+0] to the rest of the function.
    code.extend_from_slice(&[0xff, 0x25, 0, 0, 0, 0]);
    code.extend_from_slice(&((at + len) as u64).to_le_bytes());
    // SAFETY: our own executable memory, just taken, of that length.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), copy as *mut u8, code.len()) };
    // SAFETY: by the contract.
    unsafe { replace(at, entry, hook)? };
    Ok(copy)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TEST_LOCK: Mutex<()> = Mutex::new(());
    static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

    extern "win64" fn hook(a: u64, b: u64) -> u64 {
        // SAFETY: the copy `detour` returned, the function's signature.
        let original: extern "win64" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
        original(a, b) + 100
    }

    /// A function `rcx + rdx` (`mov rax, rcx; add rax, rdx; ret`) detoured: the hook runs
    /// and reaches the function as it was through the copy of its first two instructions.
    #[test]
    fn detour_calls_the_original() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let code = [0x48, 0x89, 0xc8, 0x48, 0x01, 0xd0, 0xc3];
        let at = super::near(0x1_4000_0000, 64).expect("memory");
        // SAFETY: our own executable memory, 64 bytes.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len()) };
        // SAFETY: the function just written, its first 6 bytes two whole instructions.
        let copy = unsafe { super::detour(at, &code[..6], &[], hook as *const () as usize) }.expect("detoured");
        ORIGINAL.store(copy, Ordering::Release);
        // SAFETY: the detoured function, `win64`, two integer arguments.
        let f: extern "win64" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(at) };
        assert_eq!(f(2, 3), 105);
        // Another build's bytes are refused, and nothing changes.
        assert!(matches!(unsafe { super::detour(at, &code[..6], &[], 0) }, Err(super::Refused::OtherCode(..))));
    }

    /// Regression test for the `XMemAllocatePhysicalPages` crash: `near_data` (used for
    /// GTA VI's enlarged `alias_page_table`) and the data prefix of `near_split` (used for
    /// `larp-ultrawide`'s HUD thread-ID slots) MUST remain writable after `seal_near_chunks`,
    /// while the code suffix of `near_split` remains executable (`PROT_READ | PROT_EXEC`).
    #[test]
    fn near_data_and_split_survive_seal() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let data = super::near_data(0x1_4000_0000, 0x4_0000).expect("near_data");
        let split = super::near_split(0x1_4000_0000, 0x4000, 0x4000).expect("near_split");
        // Write a tiny `mov eax, 42; ret` function into the code page of `near_split`.
        let code = [0xb8u8, 42, 0, 0, 0, 0xc3];
        // SAFETY: `split + 0x4000` is the freshly mapped code page before seal.
        unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), (split + 0x4000) as *mut u8, code.len()) };

        let (rx, rw) = super::seal_near_chunks();
        assert!(rx >= 1 && rw >= 1);

        // Both `near_data` and the `near_split` data prefix must still be writable!
        // SAFETY: `data` has 256 KiB RW; `split` has 16 KiB RW.
        unsafe {
            (data as *mut u64).write_volatile(0xDEAD_BEEF_CAFE_BABE);
            assert_eq!((data as *const u64).read_volatile(), 0xDEAD_BEEF_CAFE_BABE);
            (split as *mut u32).write_volatile(0x1234_5678);
            assert_eq!((split as *const u32).read_volatile(), 0x1234_5678);
        }
        // And the code page of `near_split` must still execute!
        // SAFETY: `split + 0x4000` is sealed `PROT_READ | PROT_EXEC` with `mov eax, 42; ret`.
        let f: extern "win64" fn() -> u32 = unsafe { std::mem::transmute(split + 0x4000) };
        assert_eq!(f(), 42);
    }
}

/// [`detour`], storing what to call for the function as it was in `original` (larp's
/// `larp_loader::detour` form, for code ported from larp).
///
/// # Safety
/// As [`detour`].
pub unsafe fn detour_into(
    at: usize,
    entry: &[u8],
    rip_relative: &[usize],
    hook: usize,
    original: &std::sync::atomic::AtomicUsize,
) -> Result<(), Refused> {
    // SAFETY: the caller's contract.
    let was = unsafe { detour(at, entry, rip_relative, hook) }?;
    original.store(was, std::sync::atomic::Ordering::Release);
    Ok(())
}
