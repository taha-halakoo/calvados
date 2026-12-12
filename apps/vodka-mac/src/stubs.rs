//! Reporting stubs for imports the macOS host does not provide yet. Each stub
//! is a few bytes of code that, when the title calls it, names the import and
//! the call site and stops the run: the first stub reached is the next
//! function to implement.

use std::sync::Mutex;

/// Size of one stub: `mov r11d, imm32` (6) + `mov rax, imm64` (10) + `jmp rax` (2), padded.
const STUB: usize = 32;
const CHUNK: usize = 64 << 10;

struct Arena {
    names: Vec<String>,
    next: usize,
    end: usize,
}

static ARENA: Mutex<Arena> = Mutex::new(Arena { names: Vec::new(), next: 0, end: 0 });

/// A stub for `dll!name`.
pub fn stub(dll: &str, name: &str) -> usize {
    let mut a = ARENA.lock().unwrap_or_else(|e| e.into_inner());
    if a.next + STUB > a.end {
        // SAFETY: a fresh anonymous RWX chunk for stubs (x86-64 process, not hardened).
        let p = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                CHUNK,
                libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        assert!(p != libc::MAP_FAILED, "no memory for import stubs");
        a.next = p as usize;
        a.end = p as usize + CHUNK;
    }
    let index = a.names.len() as u32;
    a.names.push(format!("{dll}!{name}"));
    let s = a.next;
    a.next += STUB;
    let trap = import_trap as *const () as u64;
    let mut code = [0xccu8; STUB];
    code[0..2].copy_from_slice(&[0x41, 0xbb]); // mov r11d, index
    code[2..6].copy_from_slice(&index.to_le_bytes());
    code[6..8].copy_from_slice(&[0x48, 0xb8]); // mov rax, import_trap
    code[8..16].copy_from_slice(&trap.to_le_bytes());
    code[16..18].copy_from_slice(&[0xff, 0xe0]); // jmp rax
    // SAFETY: inside the arena's writable chunk.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), s as *mut u8, STUB) };
    s
}

/// The imports still bound to stubs, as `dll!name`.
pub fn names() -> Vec<String> {
    ARENA.lock().map(|a| a.names.clone()).unwrap_or_default()
}

/// How many stubs exist (imports bound to nothing yet).
pub fn count() -> usize {
    ARENA.lock().map(|a| a.names.len()).unwrap_or(0)
}

#[unsafe(naked)]
unsafe extern "C" fn import_trap() {
    core::arch::naked_asm!(
        "mov rcx, r11",   // stub index
        "mov rdx, [rsp]", // the caller's return address
        "and rsp, -16",
        "sub rsp, 32",
        "call {report}",
        "ud2",
        report = sym unimplemented,
    )
}

extern "win64" fn unimplemented(index: u64, from: u64) -> ! {
    crate::host::ucrt::flush_all();
    let what = ARENA
        .lock()
        .ok()
        .and_then(|a| a.names.get(index as usize).cloned())
        .unwrap_or_else(|| format!("stub #{index}"));
    eprintln!();
    eprintln!("vodka-mac: the title called {what}");
    eprintln!("           from {} (return address)", crate::modules::describe(from as usize));
    eprintln!("           which the macOS host does not provide yet: this is the next function to implement.");
    if crate::progress::is_xbox_dll(what.split('!').next().unwrap_or("")) {
        crate::progress::stage(crate::progress::XBOX);
    }
    crate::progress::panel(&what);
    std::process::exit(3);
}
