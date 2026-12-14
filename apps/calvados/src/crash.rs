//! Reports a fault in the title's terms (`title+offset`) or, in host code, by symbol.
//! Milestone 3 replaces this with real structured-exception dispatch.

use std::sync::atomic::{AtomicBool, Ordering};

/// Where `at` is: `title+offset` / `module+offset` for the title's images, else the
/// symbol and image of host code (Calvados, larp-gpu, D3DMetal, the system), else nothing.
fn place(at: usize) -> String {
    if crate::modules::module_at(at).is_some() {
        return crate::modules::describe(at);
    }
    host_place(at).unwrap_or_else(|| format!("{at:#x}"))
}

/// Host code at `at`, by its image's own symbol table (`crate::symbols`).
fn host_place(at: usize) -> Option<String> {
    crate::symbols::describe(at)
}

/// Set by the first thread to report a fault: the others wait for the process to end.
static REPORTING: AtomicBool = AtomicBool::new(false);

extern "C" fn on_fault(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    if sig == libc::SIGILL {
        // SAFETY: the kernel hands a valid ucontext to an SA_SIGINFO handler; its thread
        // and float state are ours to change before returning.
        let mc = unsafe { &mut *(*(ctx as *mut libc::ucontext_t)).uc_mcontext };
        if crate::console_insn::emulate(&mut mc.__ss, &mut mc.__fs) {
            return; // an instruction of the console's processor, done or changed
        }
    }
    if sig == libc::SIGSEGV || sig == libc::SIGBUS {
        // SAFETY: as above.
        let mc = unsafe { &mut *(*(ctx as *mut libc::ucontext_t)).uc_mcontext };
        let (fs, err) = (mc.__fs, mc.__es.__err);
        // SAFETY: the kernel's siginfo for this fault.
        let fault = unsafe { (*info).si_addr as usize };
        if crate::seh::redirect_access_violation(&mut mc.__ss, &fs, err, fault) {
            return; // the vectored handlers get it (larp-gpu's guard pages among them)
        }
    }
    if sig == libc::SIGTRAP {
        // SAFETY: as above; the float state is read only.
        let mc = unsafe { &mut *(*(ctx as *mut libc::ucontext_t)).uc_mcontext };
        let fs = mc.__fs;
        if crate::seh::redirect_breakpoint(&mut mc.__ss, &fs) {
            return; // the title's own handlers get it (`crate::seh::dispatch`)
        }
    }
    if REPORTING.swap(true, Ordering::AcqRel) {
        loop {
            // SAFETY: parks this thread until the reporting thread ends the process.
            unsafe { libc::pause() };
        }
    }
    // SAFETY: the kernel hands a valid siginfo and ucontext to an SA_SIGINFO handler.
    let (addr, ss) = unsafe {
        let uc = ctx as *mut libc::ucontext_t;
        ((*info).si_addr as usize, (*(*uc).uc_mcontext).__ss)
    };
    let (rip, rsp) = (ss.__rip as usize, ss.__rsp as usize);
    let name = match sig {
        libc::SIGSEGV => "SIGSEGV (access violation)",
        libc::SIGBUS => "SIGBUS (access violation)",
        libc::SIGILL => "SIGILL (illegal instruction)",
        libc::SIGFPE => "SIGFPE (arithmetic)",
        libc::SIGTRAP => "SIGTRAP (breakpoint)",
        libc::SIGABRT => "SIGABRT (abort: an uncaught C++ exception or a failed check)",
        _ => "signal",
    };
    crate::host::ucrt::flush_all();
    let mut thread = [0 as libc::c_char; 64];
    // SAFETY: this thread's name into a buffer of its size.
    unsafe { libc::pthread_getname_np(libc::pthread_self(), thread.as_mut_ptr(), thread.len()) };
    // SAFETY: NUL-terminated by pthread_getname_np.
    let thread = unsafe { std::ffi::CStr::from_ptr(thread.as_ptr()) }.to_string_lossy().into_owned();
    let whose = if crate::modules::module_at(rip).is_some() {
        "in the title"
    } else if host_place(rip).is_some() {
        "in host code"
    } else {
        "at an address that is no code"
    };
    eprintln!();
    eprintln!("calvados: {name} {whose} (thread \"{thread}\")");
    eprintln!("           at {}  (fault address {:#x}, rsp {:#x})", place(rip), addr, rsp);
    eprintln!(
        "           rax {:#x} rcx {:#x} rdx {:#x} r8 {:#x} r9 {:#x} rdi {:#x} rsi {:#x}",
        ss.__rax, ss.__rcx, ss.__rdx, ss.__r8, ss.__r9, ss.__rdi, ss.__rsi
    );
    if rip == addr {
        // A jump or call to a bad address: the caller's return address is at the stack top.
        // SAFETY: the faulting thread's stack top, mapped (the fault was not a stack fault).
        let ret = unsafe { *(rsp as *const usize) };
        eprintln!("           called from {}", place(ret));
    }
    // Return-address candidates on the faulting stack: code of the title or of a loaded
    // image. An abort unwinds through many frames first, so it looks deeper.
    let (depth, most) = if sig == libc::SIGABRT { (2048, 40) } else { (128, 16) };
    let mut frames: Vec<String> = Vec::new();
    for i in 0..depth {
        // SAFETY: the faulting thread's stack, read word by word up to a mapped limit.
        let Some(w) = (unsafe { readable_word(rsp + i * 8) }) else { break };
        if crate::modules::module_at(w).is_some() || host_place(w).is_some() {
            frames.push(place(w));
            if frames.len() == most {
                break;
            }
        }
    }
    if !frames.is_empty() {
        eprintln!("           code addresses on the stack:");
        for f in frames {
            eprintln!("             {f}");
        }
    }
    crate::trace::dump(60);
    crate::progress::panel(&format!("{name} at {}", place(rip)));
    crate::host::ucrt::flush_all();
    // Use `_exit` (async-signal-safe) instead of `std::process::exit` so C++/Obj-C `atexit`
    // handlers never deadlock when a host thread faults.
    // SAFETY: immediate process termination after reporting the fault.
    unsafe { libc::_exit(4) };
}

/// The word at `at`, if its page is mapped and readable.
///
/// # Safety
/// Reads memory: only after checking its page with `mincore`-free `mach_vm_read`.
unsafe fn readable_word(at: usize) -> Option<usize> {
    unsafe extern "C" {
        fn mach_task_self() -> u32;
        fn mach_vm_read_overwrite(task: u32, address: u64, size: u64, data: u64, out: *mut u64) -> i32;
    }
    let mut word = 0usize;
    let mut got = 0u64;
    // SAFETY: the kernel copies 8 bytes into our local, or fails for an unmapped page.
    let r = unsafe { mach_vm_read_overwrite(mach_task_self(), at as u64, 8, (&raw mut word) as u64, &mut got) };
    (r == 0).then_some(word)
}

/// The code addresses among the `words` stack words from `rsp` (at most `frames`): the
/// callers, and older return addresses left on the stack.
pub fn print_stack(rsp: usize, words: usize, frames: usize) {
    let mut found = Vec::new();
    for i in 0..words {
        // SAFETY: a thread's stack, read word by word (an unmapped page ends it).
        let Some(w) = (unsafe { readable_word(rsp + i * 8) }) else { break };
        if crate::modules::module_at(w).is_some() || host_place(w).is_some() {
            found.push(place(w));
            if found.len() == frames {
                break;
            }
        }
    }
    if !found.is_empty() {
        eprintln!("           code addresses on the stack:");
        for f in found {
            eprintln!("             {f}");
        }
    }
}

/// An access violation no exception handler took: reported as a crash.
pub fn fatal_access(at: usize, fault: usize, rsp: usize) -> ! {
    if REPORTING.swap(true, Ordering::AcqRel) {
        loop {
            // SAFETY: parks this thread until the reporting thread ends the process.
            unsafe { libc::pause() };
        }
    }
    crate::host::ucrt::flush_all();
    eprintln!();
    eprintln!("calvados: access violation, which no exception handler took");
    eprintln!("           at {}  (fault address {fault:#x}, rsp {rsp:#x})", place(at));
    print_stack(rsp, 512, 24);
    crate::trace::dump(60);
    crate::progress::panel(&format!("access violation at {} (fault {fault:#x})", place(at)));
    crate::host::ucrt::flush_all();
    std::process::exit(4)
}

/// A breakpoint in the title that none of its handlers took: reported as a crash.
pub fn fatal_breakpoint(address: usize, rsp: usize) -> ! {
    if REPORTING.swap(true, Ordering::AcqRel) {
        loop {
            // SAFETY: parks this thread until the reporting thread ends the process.
            unsafe { libc::pause() };
        }
    }
    crate::host::ucrt::flush_all();
    eprintln!();
    eprintln!("calvados: SIGTRAP (breakpoint) in the title, which none of its exception handlers took");
    eprintln!("           at {}  (rsp {rsp:#x})", place(address));
    print_stack(rsp, 512, 24);
    crate::trace::dump(60);
    crate::progress::panel(&format!("SIGTRAP (breakpoint) at {}", place(address)));
    crate::host::ucrt::flush_all();
    std::process::exit(4)
}

/// Unblocks synchronous hardware-fault signals on the calling thread so a thread can
/// never inherit a masked `SIGBUS`/`SIGSEGV` (which would make XNU terminate the process
/// instead of calling `on_fault`).
pub fn unblock_fault_signals() {
    // SAFETY: plain POSIX signal-mask unblock for synchronous trap signals.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP] {
            libc::sigaddset(&mut set, sig);
        }
        libc::pthread_sigmask(libc::SIG_UNBLOCK, &set, std::ptr::null_mut());
    }
}

/// Installs the reporter for the title's faults.
pub fn install() {
    for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP, libc::SIGABRT] {
        // SAFETY: a plain SA_SIGINFO handler installation.
        // SA_NODEFER keeps synchronous trap signals unmasked during delivery (re-entry is
        // already guarded by `seh`'s lock-free `DISPATCH_TIDS` and `REPORTING`).
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_fault as *const () as usize;
            let defer = if sig == libc::SIGABRT { 0 } else { libc::SA_NODEFER };
            sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | defer;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
    unblock_fault_signals();
}

/// Gives the current thread an alternate signal stack, so a stack overflow is reported too.
pub fn alt_stack() {
    const LEN: usize = 256 << 10;
    // SAFETY: a leaked buffer becomes this thread's signal stack.
    unsafe {
        let mem = libc::malloc(LEN);
        let ss = libc::stack_t { ss_sp: mem, ss_size: LEN, ss_flags: 0 };
        libc::sigaltstack(&ss, std::ptr::null_mut());
    }
}
