//! Windows thread state for title code on macOS: a TEB and PEB, the image's
//! static TLS block, and the `gs` slots Windows code reads them through.
//!
//! On x86-64 macOS, `gs` points at the thread's TSD block. MSVC-compiled code
//! reads the TEB at `gs:[0x30]` and the TLS array at `gs:[0x58]`; those are TSD
//! slots 6 and 11, which macOS keeps free for exactly this use (Wine relies on
//! them too). Writing them per thread gives every title thread its own TEB.

use crate::image::Mapped;

const TEB_SIZE: usize = 0x2000;
const PEB_SIZE: usize = 0x1000;
const TLS_SLOTS: usize = 64;

// TEB offsets (x64).
const TEB_STACK_BASE: usize = 0x08;
const TEB_STACK_LIMIT: usize = 0x10;
const TEB_SELF: usize = 0x30;
const TEB_PROCESS_ID: usize = 0x40;
const TEB_THREAD_ID: usize = 0x48;
const TEB_TLS_POINTER: usize = 0x58;
const TEB_PEB: usize = 0x60;
// PEB offsets (x64).
const PEB_IMAGE_BASE: usize = 0x10;

fn zeroed(len: usize) -> usize {
    // SAFETY: plain zeroed allocation, leaked for the life of the process.
    let p = unsafe { libc::calloc(1, len) };
    assert!(!p.is_null(), "out of memory");
    p as usize
}

fn put(at: usize, v: u64) {
    // SAFETY: callers only write inside blocks they allocated.
    unsafe { (at as *mut u64).write_unaligned(v) }
}

/// The process-wide PEB.
pub fn make_peb(m: &Mapped) -> usize {
    let peb = zeroed(PEB_SIZE);
    put(peb + PEB_IMAGE_BASE, m.base as u64);
    peb
}

/// The image's static TLS: a copy of its template and the index it reads.
pub struct StaticTls {
    template: Vec<u8>,
    zero_fill: usize,
}

/// Reads the image's `IMAGE_TLS_DIRECTORY64` (after relocation) and writes its TLS index (0).
pub fn static_tls(m: &Mapped) -> Option<StaticTls> {
    let tls = m.info.tls.as_ref()?;
    let d = tls.directory_rva;
    // SAFETY: the TLS directory lies inside the image; its VAs were relocated.
    let (start, end, index_va, zero_fill): (u64, u64, u64, u32) =
        unsafe { (m.read(d), m.read(d + 8), m.read(d + 16), m.read(d + 32)) };
    let len = end.saturating_sub(start) as usize;
    let mut template = vec![0u8; len];
    if len > 0 {
        // SAFETY: the template is a range of the mapped image.
        unsafe { std::ptr::copy_nonoverlapping(start as *const u8, template.as_mut_ptr(), len) };
    }
    if index_va != 0 {
        // SAFETY: the index variable is in the image's data.
        unsafe { (index_va as *mut u32).write_unaligned(0) };
    }
    Some(StaticTls { template, zero_fill: zero_fill as usize })
}

/// Makes this thread a title thread: allocates its TEB and TLS and points `gs` at them.
pub fn enter(peb: usize, tls: Option<&StaticTls>) -> usize {
    let teb = zeroed(TEB_SIZE);
    let array = zeroed(TLS_SLOTS * 8);
    if let Some(t) = tls {
        let block = zeroed(t.template.len() + t.zero_fill + 16);
        // SAFETY: `block` was sized for the template.
        unsafe { std::ptr::copy_nonoverlapping(t.template.as_ptr(), block as *mut u8, t.template.len()) };
        put(array, block as u64);
    }
    // SAFETY: plain pthread queries on the current thread.
    let (top, size) = unsafe {
        let me = libc::pthread_self();
        (libc::pthread_get_stackaddr_np(me) as usize, libc::pthread_get_stacksize_np(me))
    };
    put(teb + TEB_STACK_BASE, top as u64);
    put(teb + TEB_STACK_LIMIT, (top - size) as u64);
    put(teb + TEB_SELF, teb as u64);
    // SAFETY: plain getpid / thread id queries.
    put(teb + TEB_PROCESS_ID, unsafe { libc::getpid() } as u64);
    let mut tid = 0u64;
    // SAFETY: writes our own thread's id into `tid`.
    unsafe { libc::pthread_threadid_np(0 as libc::pthread_t, &mut tid) };
    put(teb + TEB_THREAD_ID, tid);
    put(teb + TEB_TLS_POINTER, array as u64);
    put(teb + TEB_PEB, peb as u64);
    // SAFETY: TSD slots 6 and 11 are reserved for this use on x86-64 macOS.
    unsafe {
        core::arch::asm!("mov gs:[0x30], {0}", in(reg) teb as u64, options(nostack, preserves_flags));
        core::arch::asm!("mov gs:[0x58], {0}", in(reg) array as u64, options(nostack, preserves_flags));
    }
    teb
}
