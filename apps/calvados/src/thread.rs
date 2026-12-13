//! Windows thread state for title code on macOS: a TEB and PEB, every
//! module's static TLS block, and the `gs` slots Windows code reads them
//! through.
//!
//! On x86-64 macOS, `gs` points at the thread's TSD block. MSVC-compiled code
//! reads the TEB at `gs:[0x30]` and the TLS array at `gs:[0x58]`; those are TSD
//! slots 6 and 11, which macOS keeps free for exactly this use (Wine relies on
//! them too). Writing them per thread gives every title thread its own TEB.

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::image::Mapped;

const TEB_SIZE: usize = 0x2000;
const PEB_SIZE: usize = 0x1000;
const TLS_SLOTS: usize = 64;

// TEB offsets (x64).
pub const TEB_STACK_BASE: usize = 0x08;
pub const TEB_STACK_LIMIT: usize = 0x10;
pub const TEB_SELF: usize = 0x30;
pub const TEB_PROCESS_ID: usize = 0x40;
pub const TEB_THREAD_ID: usize = 0x48;
pub const TEB_TLS_POINTER: usize = 0x58;
pub const TEB_PEB: usize = 0x60;
pub const TEB_LAST_ERROR: usize = 0x68;
// PEB offsets (x64).
const PEB_IMAGE_BASE: usize = 0x10;

static PEB: AtomicUsize = AtomicUsize::new(0);

struct StaticTls {
    template: Vec<u8>,
    zero_fill: usize,
}

static TLS: Mutex<Vec<StaticTls>> = Mutex::new(Vec::new());

fn zeroed(len: usize) -> usize {
    // SAFETY: plain zeroed allocation, owned by the thread state for the life of the process.
    let p = unsafe { libc::calloc(1, len) };
    assert!(!p.is_null(), "out of memory");
    p as usize
}

fn put(at: usize, v: u64) {
    // SAFETY: callers only write inside blocks they allocated.
    unsafe { (at as *mut u64).write_unaligned(v) }
}

/// The process-wide PEB, made once for the title image at `image_base`.
pub fn init_peb(image_base: usize) {
    let peb = zeroed(PEB_SIZE);
    put(peb + PEB_IMAGE_BASE, image_base as u64);
    PEB.store(peb, Ordering::Release);
}

/// Records a module's static TLS template and writes the index it reads; returns that index.
pub fn register_static_tls(m: &Mapped) -> Option<usize> {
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
    let mut all = TLS.lock().unwrap_or_else(|e| e.into_inner());
    let index = all.len();
    all.push(StaticTls { template, zero_fill: zero_fill as usize });
    if index_va != 0 {
        // SAFETY: the index variable is in the image's data.
        unsafe { (index_va as *mut u32).write_unaligned(index as u32) };
    }
    Some(index)
}

/// The current thread's TEB (0 if it is not a title thread).
pub fn teb() -> usize {
    let t: usize;
    // SAFETY: reads TSD slot 6, which holds the TEB on title threads and 0 elsewhere.
    unsafe { core::arch::asm!("mov {0}, gs:[0x30]", out(reg) t, options(nostack, readonly, preserves_flags)) };
    t
}

/// Makes the calling thread a title thread: a TEB, TLS blocks for every module, and `gs`.
pub fn enter() -> usize {
    let teb = zeroed(TEB_SIZE);
    let array = zeroed(TLS_SLOTS * 8);
    for (i, t) in TLS.lock().unwrap_or_else(|e| e.into_inner()).iter().enumerate().take(TLS_SLOTS) {
        let block = zeroed(t.template.len() + t.zero_fill + 16);
        // SAFETY: `block` was sized for the template.
        unsafe { std::ptr::copy_nonoverlapping(t.template.as_ptr(), block as *mut u8, t.template.len()) };
        put(array + i * 8, block as u64);
    }
    // SAFETY: plain pthread queries on the current thread.
    let (top, size) = unsafe {
        let me = libc::pthread_self();
        (libc::pthread_get_stackaddr_np(me) as usize, libc::pthread_get_stacksize_np(me))
    };
    put(teb + TEB_STACK_BASE, top as u64);
    put(teb + TEB_STACK_LIMIT, (top - size) as u64);
    put(teb + TEB_SELF, teb as u64);
    // SAFETY: plain process id query.
    put(teb + TEB_PROCESS_ID, unsafe { libc::getpid() } as u64);
    put(teb + TEB_THREAD_ID, current_thread_id() as u64);
    put(teb + TEB_TLS_POINTER, array as u64);
    put(teb + TEB_PEB, PEB.load(Ordering::Acquire) as u64);
    // SAFETY: TSD slots 6 and 11 are reserved for this use on x86-64 macOS.
    unsafe {
        core::arch::asm!("mov gs:[0x30], {0}", in(reg) teb as u64, options(nostack, preserves_flags));
        core::arch::asm!("mov gs:[0x58], {0}", in(reg) array as u64, options(nostack, preserves_flags));
    }
    crate::crash::alt_stack();
    crate::crash::unblock_fault_signals();
    teb
}

/// A 32-bit thread id like Windows hands out.
pub fn current_thread_id() -> u32 {
    let mut tid = 0u64;
    // SAFETY: writes the calling thread's id into `tid`.
    unsafe { libc::pthread_threadid_np(0 as libc::pthread_t, &mut tid) };
    tid as u32
}

/// `GetLastError` / `SetLastError` storage of the current title thread.
pub fn last_error() -> u32 {
    let t = teb();
    // SAFETY: inside the current thread's TEB.
    if t == 0 { 0 } else { unsafe { ((t + TEB_LAST_ERROR) as *const u32).read() } }
}

pub fn set_last_error(e: u32) {
    let t = teb();
    if t != 0 {
        // SAFETY: inside the current thread's TEB.
        unsafe { ((t + TEB_LAST_ERROR) as *mut u32).write(e) }
    }
}
