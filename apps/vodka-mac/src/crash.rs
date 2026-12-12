//! Reports a fault in the title in the title's own terms (`title+offset`).
//! Milestone 3 replaces this with real structured-exception dispatch.

fn place(at: usize) -> String {
    crate::modules::describe(at)
}

extern "C" fn on_fault(sig: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    // SAFETY: the kernel hands a valid siginfo and ucontext to an SA_SIGINFO handler.
    let (addr, rip, rsp) = unsafe {
        let uc = ctx as *mut libc::ucontext_t;
        let ss = &(*(*uc).uc_mcontext).__ss;
        ((*info).si_addr as usize, ss.__rip as usize, ss.__rsp as usize)
    };
    let name = match sig {
        libc::SIGSEGV => "SIGSEGV (access violation)",
        libc::SIGBUS => "SIGBUS (access violation)",
        libc::SIGILL => "SIGILL (illegal instruction)",
        libc::SIGFPE => "SIGFPE (arithmetic)",
        libc::SIGTRAP => "SIGTRAP (breakpoint)",
        _ => "signal",
    };
    crate::host::ucrt::flush_all();
    eprintln!();
    eprintln!("vodka-mac: {name} in the title");
    eprintln!("           at {}  (fault address {:#x}, rsp {:#x})", place(rip), addr, rsp);
    // SAFETY: reading up to 8 return-address candidates from the faulting stack.
    let words = unsafe { std::slice::from_raw_parts(rsp as *const usize, 8) };
    let frames: Vec<String> = words.iter().filter(|&&w| crate::modules::module_at(w).is_some()).map(|&w| place(w)).collect();
    if !frames.is_empty() {
        eprintln!("           code addresses on the stack: {}", frames.join(", "));
    }
    crate::progress::panel(&format!("{name} at {}", place(rip)));
    std::process::exit(4);
}

/// Installs the reporter for the title's faults.
pub fn install() {
    for sig in [libc::SIGSEGV, libc::SIGBUS, libc::SIGILL, libc::SIGFPE, libc::SIGTRAP] {
        // SAFETY: a plain SA_SIGINFO handler installation.
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = on_fault as *const () as usize;
            sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK;
            libc::sigemptyset(&mut sa.sa_mask);
            libc::sigaction(sig, &sa, std::ptr::null_mut());
        }
    }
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
