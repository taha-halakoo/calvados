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

/// Host code at `at`, as `symbol+offset (image)`.
fn host_place(at: usize) -> Option<String> {
    // SAFETY: an address lookup; `dladdr` reads only the loaded images' tables.
    unsafe {
        let mut info: libc::Dl_info = std::mem::zeroed();
        if at < 0x1000 || libc::dladdr(at as *const libc::c_void, &mut info) == 0 || info.dli_fbase.is_null() {
            return None;
        }
        let image = std::ffi::CStr::from_ptr(info.dli_fname).to_string_lossy();
        let image = image.rsplit('/').next().unwrap_or("?").to_owned();
        // Calvados' own functions are not exported: their nearest exported name would
        // mislead, so they are an offset (`atos -o calvados 0x10000+offset`).
        if image == "calvados" || info.dli_sname.is_null() {
            return Some(format!("{image}+{:#x}", at - info.dli_fbase as usize));
        }
        let sym = std::ffi::CStr::from_ptr(info.dli_sname).to_string_lossy();
        Some(format!("{sym}+{:#x} ({image})", at - info.dli_saddr as usize))
    }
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
    // SAFETY: reading up to 48 return-address candidates from the faulting stack.
    let words = unsafe { std::slice::from_raw_parts(rsp as *const usize, 48) };
    let frames: Vec<String> = words
        .iter()
        .filter(|&&w| crate::modules::module_at(w).is_some() || host_place(w).is_some_and(|p| p.contains('(') || p.starts_with("calvados+")))
        .take(12)
        .map(|&w| place(w))
        .collect();
    if !frames.is_empty() {
        eprintln!("           code addresses on the stack:");
        for f in frames {
            eprintln!("             {f}");
        }
    }
    crate::trace::dump(60);
    crate::progress::panel(&format!("{name} at {}", place(rip)));
    crate::host::ucrt::flush_all();
    std::process::exit(4);
}

/// A breakpoint in the title that none of its handlers took: reported as a crash.
pub fn fatal_breakpoint(address: usize) -> ! {
    if REPORTING.swap(true, Ordering::AcqRel) {
        loop {
            // SAFETY: parks this thread until the reporting thread ends the process.
            unsafe { libc::pause() };
        }
    }
    crate::host::ucrt::flush_all();
    eprintln!();
    eprintln!("calvados: SIGTRAP (breakpoint) in the title, which none of its exception handlers took");
    eprintln!("           at {}", place(address));
    crate::trace::dump(60);
    crate::progress::panel(&format!("SIGTRAP (breakpoint) at {}", place(address)));
    crate::host::ucrt::flush_all();
    std::process::exit(4)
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
