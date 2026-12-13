//! Windows exception dispatch (milestone 3, first parts: breakpoints and access violations).
//!
//! Titles assert with `int3`. On Windows that is an exception (STATUS_BREAKPOINT) the
//! title's own handlers see, and a title's assert handler may log it and go on; under
//! Calvados it was always fatal. Now a breakpoint in the title's code is dispatched as
//! Windows does: the signal handler builds a `CONTEXT` and an `EXCEPTION_RECORD` on the
//! faulting thread's stack and sends the thread to [`dispatch`], which runs the title's
//! vectored handlers, then its unhandled-exception filter. One that answers
//! `EXCEPTION_CONTINUE_EXECUTION` resumes the thread from the context it may have
//! changed; otherwise the crash is reported as before.
//!
//! Layouts are Windows x64's: `CONTEXT` (0x4d0 bytes, `FltSave` in `FXSAVE` format, which
//! is also how macOS saves the float state), `EXCEPTION_RECORD` (0x98).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

const CONTEXT_SIZE: usize = 0x4d0;
const RECORD_SIZE: usize = 0x98;
/// CONTEXT_AMD64 | CONTROL | INTEGER | SEGMENTS | FLOATING_POINT.
const CONTEXT_FULL: u32 = 0x0010_001f;
const STATUS_BREAKPOINT: u32 = 0x8000_0003;
const EXCEPTION_CONTINUE_EXECUTION: i32 = -1;

/// Offsets of Windows' x64 `CONTEXT`.
mod at {
    pub const FLAGS: usize = 0x30;
    pub const MXCSR: usize = 0x34;
    pub const CS: usize = 0x38;
    pub const SS: usize = 0x42;
    pub const EFLAGS: usize = 0x44;
    pub const RAX: usize = 0x78;
    pub const RSP: usize = 0x98;
    pub const RIP: usize = 0xf8;
    pub const FLTSAVE: usize = 0x100;
}

/// Sends a thread that hit `int3` in the title's code to [`dispatch`]: false when the
/// breakpoint is not the title's (the caller reports it as a crash).
pub fn redirect_breakpoint(ss: &mut libc::__darwin_x86_thread_state64, fs: &libc::__darwin_x86_float_state64) -> bool {
    let at = ss.__rip as usize - 1; // the int3, as Windows reports it
    if crate::modules::module_at(at).is_none() {
        return false;
    }
    // SAFETY: the byte before the faulting address is the title's mapped code.
    if unsafe { *(at as *const u8) } != 0xcc {
        return false;
    }
    build(ss, fs, STATUS_BREAKPOINT, at, &[0]); // BREAKPOINT_BREAK
    true
}

/// STATUS_ACCESS_VIOLATION.
const STATUS_ACCESS_VIOLATION: u32 = 0xC000_0005;

/// Lock-free, TLS-free table of `pthread_self()` values currently inside [`dispatch`],
/// so [`redirect_access_violation`] (called from the `SIGBUS`/`SIGSEGV` signal handler)
/// never acquires a mutex, allocates, or triggers lazy macOS TLS (`__tlv_bootstrap`).
const MAX_DISPATCHING: usize = 256;
static DISPATCH_COUNT: AtomicU32 = AtomicU32::new(0);
static DISPATCH_TIDS: [AtomicU64; MAX_DISPATCHING] = [const { AtomicU64::new(0) }; MAX_DISPATCHING];

fn current_pthread_id() -> u64 {
    // SAFETY: `pthread_self` reads the current thread pointer (`gs:[0]`), async-signal-safe.
    unsafe { libc::pthread_self() as u64 }
}

fn is_dispatching_current() -> bool {
    if DISPATCH_COUNT.load(Ordering::Acquire) == 0 {
        return false;
    }
    let me = current_pthread_id();
    DISPATCH_TIDS.iter().any(|slot| slot.load(Ordering::Acquire) == me)
}

fn enter_dispatch() -> Option<usize> {
    let me = current_pthread_id();
    DISPATCH_COUNT.fetch_add(1, Ordering::AcqRel);
    for (i, slot) in DISPATCH_TIDS.iter().enumerate() {
        if slot.compare_exchange(0, me, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            return Some(i);
        }
    }
    None
}

fn leave_dispatch(slot: Option<usize>) {
    if let Some(i) = slot {
        DISPATCH_TIDS[i].store(0, Ordering::Release);
    }
    DISPATCH_COUNT.fetch_sub(1, Ordering::AcqRel);
}

thread_local! {
    /// Whether this thread is in the title's unhandled-exception filter: an exception
    /// raised there (Breakpad breakpoints after its report) does not go to it again, as
    /// on Windows, where it ends the process.
    static IN_FILTER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sends a thread that faulted on memory to [`dispatch`] as STATUS_ACCESS_VIOLATION, as
/// Windows does (larp-gpu's guard pages, its guarded copies and the title's own handlers
/// take theirs): false when it is not to be dispatched (none would take it, a fault in a
/// dispatch, a stack overflow), and the caller reports it.
///
/// Runs inside the POSIX signal handler: must stay lock-free and allocation-free.
pub fn redirect_access_violation(
    ss: &mut libc::__darwin_x86_thread_state64,
    fs: &libc::__darwin_x86_float_state64,
    err: u32,
    fault: usize,
) -> bool {
    if is_dispatching_current() {
        return false;
    }
    if !crate::host::misc::has_vectored_handlers() && crate::host::kernel::unhandled_filter() == 0 {
        return false;
    }
    let rsp = ss.__rsp as usize;
    if fault < rsp && rsp - fault < 1 << 20 {
        return false; // the stack itself: no room to build a frame below it
    }
    let rip = ss.__rip as usize;
    // ExceptionInformation[0]: 0 a read, 1 a write, 8 an execution (page fault error bit 1:
    // a write).
    let kind = if fault == rip { 8 } else if err & 2 != 0 { 1 } else { 0 };
    build(ss, fs, STATUS_ACCESS_VIOLATION, rip, &[kind, fault as u64]);
    true
}

/// Builds the exception's `CONTEXT` (the thread's state, `Rip` = `at`) and
/// `EXCEPTION_RECORD` on the thread's stack and sends it to [`dispatch`].
fn build(ss: &mut libc::__darwin_x86_thread_state64, fs: &libc::__darwin_x86_float_state64, code: u32, at: usize, params: &[u64]) {
    // On the thread's stack, below what it uses: the context (16-aligned), the record, and
    // a call frame for `dispatch` (shadow space, a return address of 0).
    let base = (ss.__rsp as usize - 0x200 - CONTEXT_SIZE - RECORD_SIZE - 0x10) & !0xf;
    let (ctx, record) = (base, base + CONTEXT_SIZE);
    // SAFETY: free stack below the thread's stack pointer (Windows code keeps no red zone).
    unsafe {
        std::ptr::write_bytes(base as *mut u8, 0, CONTEXT_SIZE + RECORD_SIZE);
        let w64 = |off: usize, v: u64| ((ctx + off) as *mut u64).write(v);
        let w32 = |off: usize, v: u32| ((ctx + off) as *mut u32).write(v);
        w32(at::FLAGS, CONTEXT_FULL);
        w32(at::MXCSR, fs.__fpu_mxcsr);
        ((ctx + at::CS) as *mut u16).write(0x33);
        ((ctx + at::SS) as *mut u16).write(0x2b);
        w32(at::EFLAGS, ss.__rflags as u32);
        let gprs = [
            ss.__rax, ss.__rcx, ss.__rdx, ss.__rbx, ss.__rsp, ss.__rbp, ss.__rsi, ss.__rdi, ss.__r8, ss.__r9, ss.__r10,
            ss.__r11, ss.__r12, ss.__r13, ss.__r14, ss.__r15,
        ];
        for (i, v) in gprs.into_iter().enumerate() {
            w64(at::RAX + i * 8, v);
        }
        w64(at::RIP, at as u64);
        // The float state from `__fpu_fcw` on is an FXSAVE image, as FltSave is.
        std::ptr::copy_nonoverlapping((fs as *const _ as *const u8).add(8), (ctx + at::FLTSAVE) as *mut u8, 512);
        (record as *mut u32).write(code);
        ((record + 0x10) as *mut u64).write(at as u64);
        ((record + 0x18) as *mut u32).write(params.len() as u32);
        for (i, &p) in params.iter().enumerate() {
            ((record + 0x20 + 8 * i) as *mut u64).write(p);
        }
        let frame = base - 0x28;
        (frame as *mut u64).write(0);
        ss.__rsp = frame as u64;
    }
    ss.__rip = dispatch as *const () as u64;
    ss.__rcx = record as u64;
    ss.__rdx = ctx as u64;
}

/// Breakpoints the title's handlers continued at without moving past: (address, count).
static REPEATS: Mutex<(usize, u32)> = Mutex::new((0, 0));

/// Runs the title's handlers for the exception at `record` (thread state at `ctx`).
extern "win64" fn dispatch(record: *mut u8, ctx: *mut u8) -> ! {
    let pointers = [record as usize, ctx as usize];
    // SAFETY: the record and context `build` made on this thread's stack.
    let (code, address, param) = unsafe {
        (
            (record as *const u32).read(),
            ((record as usize + 0x10) as *const usize).read(),
            ((record as usize + 0x28) as *const usize).read(),
        )
    };
    let dispatch_slot = enter_dispatch();
    let mut handlers = crate::host::misc::vectored_handlers();
    let filter = crate::host::kernel::unhandled_filter();
    // A breakpoint no vectored handler takes is stepped over, as an attached debugger
    // would ([`step_over`]), not given to the unhandled-exception filter.
    let step = code == STATUS_BREAKPOINT && breakpoints_stepped_over();
    if filter != 0 && !IN_FILTER.with(std::cell::Cell::get) && !step {
        handlers.push(filter);
    }
    // The title's handlers expect a title thread (its TEB through gs); ours do not.
    if crate::thread::teb() == 0 {
        handlers.retain(|&h| crate::modules::module_at(h).is_none());
    }
    // Frame-based handlers (the title's `__try`/`__except`, C++ catch) after the vectored
    // ones and before the filter, as Windows; breakpoints keep going to the filter or are
    // stepped over (a title's soft asserts), and only title threads have title frames.
    let frames = code != STATUS_BREAKPOINT && crate::thread::teb() != 0;
    let mut frames_done = !frames;
    for h in handlers {
        if h == filter && !frames_done {
            frames_done = true;
            if crate::host::unwind::dispatch_fault(record, ctx) {
                leave_dispatch(dispatch_slot);
                // SAFETY: the context `build` made: a whole context for this thread.
                unsafe { resume(ctx) }
            }
        }
        if h == filter {
            // Past every vectored handler: the title's unhandled-exception filter is its
            // crash reporter, which may end the process its own way (a report, then a
            // breakpoint of its own). Said here, while the exception is still known.
            // SAFETY: the context `build` made.
            let rsp = unsafe { ((ctx as usize + at::RSP) as *const usize).read() };
            // SAFETY: ExceptionInformation[0] of the record `build` made.
            let kind = unsafe { ((record as usize + 0x20) as *const usize).read() };
            report_to_filter(code, address, kind, param, rsp);
        }
        // SAFETY: the title's PVECTORED_EXCEPTION_HANDLER / unhandled filter (Microsoft x64).
        let f: extern "win64" fn(*const usize) -> i32 = unsafe { std::mem::transmute(h) };
        let in_filter = h == filter;
        if in_filter {
            IN_FILTER.with(|c| c.set(true));
        }
        let verdict = f(pointers.as_ptr());
        if in_filter {
            IN_FILTER.with(|c| c.set(false));
        }
        if verdict == EXCEPTION_CONTINUE_EXECUTION {
            leave_dispatch(dispatch_slot);
            // SAFETY: the context, as the handler left it.
            let rip = unsafe { ((ctx as usize + at::RIP) as *const usize).read() };
            if code == STATUS_BREAKPOINT && rip == address {
                let mut r = REPEATS.lock().unwrap_or_else(|e| e.into_inner());
                *r = if r.0 == address { (address, r.1 + 1) } else { (address, 1) };
                if r.1 >= 3 {
                    // Continued at the int3 again and again: past it, as a debugger would.
                    if r.1 == 3 {
                        eprintln!(
                            "calvados: the title's handler continues at its breakpoint {} without moving past it: stepping over it",
                            crate::modules::describe(address)
                        );
                    }
                    // SAFETY: as above.
                    unsafe { ((ctx as usize + at::RIP) as *mut usize).write(address + 1) };
                }
            }
            // SAFETY: a whole context for this thread (it was this thread's own state).
            unsafe { resume(ctx) }
        }
    }
    if !frames_done && crate::host::unwind::dispatch_fault(record, ctx) {
        leave_dispatch(dispatch_slot);
        // SAFETY: as above.
        unsafe { resume(ctx) }
    }
    if code == STATUS_BREAKPOINT {
        // SAFETY: the context `build` made.
        let rsp = unsafe { ((ctx as usize + at::RSP) as *const usize).read() };
        if step {
            leave_dispatch(dispatch_slot);
            step_over(address, rsp);
            // SAFETY: the context, past the int3; a whole context for this thread.
            unsafe {
                ((ctx as usize + at::RIP) as *mut usize).write(address + 1);
                resume(ctx)
            }
        }
        crate::crash::fatal_breakpoint(address, rsp)
    }
    // SAFETY: the context `build` made.
    let rsp = unsafe { ((ctx as usize + at::RSP) as *const usize).read() };
    crate::crash::fatal_access(address, param, rsp)
}

/// Whether breakpoints no vectored handler takes are stepped over (the default) or go to
/// the title's unhandled-exception filter as on Windows (`CALVADOS_BREAKPOINTS=stop`).
///
/// A title's breakpoint without a debugger goes, on the console too, to its handlers and
/// its crash reporter (GTA VI's Breakpad, which writes its report and ends the game). Its
/// soft asserts (`int3` with the code going on after it) do not fire on the console, so
/// one firing here marks something Calvados does differently. Stepping over it, as a
/// debugger attached to a development kit does, lets the title go on; each place is said
/// with its stack the first time, then counted.
fn breakpoints_stepped_over() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("CALVADOS_BREAKPOINTS").map_or(true, |v| v.trim() != "stop"))
}

/// Says a stepped-over breakpoint: its place and stack the first time, then its count at
/// powers of ten.
fn step_over(address: usize, rsp: usize) {
    static SEEN: Mutex<Vec<(usize, u64)>> = Mutex::new(Vec::new());
    let n = {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        match seen.iter_mut().find(|e| e.0 == address) {
            Some(e) => {
                e.1 += 1;
                e.1
            }
            None => {
                seen.push((address, 1));
                1
            }
        }
    };
    if n == 1 {
        eprintln!();
        eprintln!(
            "calvados: the title's breakpoint at {} (an assert: nothing took it); stepped over, as a debugger would \
             (CALVADOS_BREAKPOINTS=stop gives it to the title's crash reporter instead)",
            crate::modules::describe(address)
        );
        crate::crash::print_stack(rsp, 512, 16);
    } else if n.is_power_of_two() && n >= 8 || n % 1000 == 0 {
        eprintln!("calvados: the title's breakpoint at {} stepped over {n} times", crate::modules::describe(address));
    }
}

/// Says what goes to the title's unhandled-exception filter (once for each code and place).
fn report_to_filter(code: u32, address: usize, kind: usize, param: usize, rsp: usize) {
    static SAID: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
    {
        let mut said = SAID.lock().unwrap_or_else(|e| e.into_inner());
        if said.contains(&(code, address)) || said.len() >= 16 {
            return;
        }
        said.push((code, address));
    }
    let what = match code {
        STATUS_ACCESS_VIOLATION => {
            let how = match kind {
                1 => "writing",
                8 => "executing",
                _ => "reading",
            };
            format!("an access violation ({how} {param:#x})")
        }
        STATUS_BREAKPOINT => "a breakpoint".to_owned(),
        _ => format!("exception {code:#010x}"),
    };
    eprintln!();
    eprintln!(
        "calvados: {what} at {} went past every vectored handler to the title's unhandled-exception filter (its crash reporter)",
        crate::modules::describe(address)
    );
    let mut name = [0 as libc::c_char; 64];
    // SAFETY: a buffer of its stated size for this thread's name, NUL-terminated after.
    let name = unsafe {
        libc::pthread_getname_np(libc::pthread_self(), name.as_mut_ptr(), name.len());
        std::ffi::CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned()
    };
    eprintln!("           thread \"{name}\", rsp {rsp:#x}");
    crate::crash::print_stack(rsp, 512, 24);
}

/// [`resume`], for the exception dispatcher (`crate::host::unwind`).
///
/// # Safety
/// `ctx` is a whole Windows `CONTEXT` this thread can run on.
pub(crate) unsafe fn resume_context(ctx: *mut u8) -> ! {
    // Unwinding via `RtlUnwindEx` can jump out of `dispatch` directly into a
    // catch/`__except` target; clear this thread's dispatch entry first so future
    // guard-page faults on this thread continue to be dispatched.
    let me = current_pthread_id();
    for slot in &DISPATCH_TIDS {
        if slot.compare_exchange(me, 0, Ordering::AcqRel, Ordering::Relaxed).is_ok() {
            DISPATCH_COUNT.fetch_sub(1, Ordering::AcqRel);
            break;
        }
    }
    // SAFETY: the caller's contract.
    unsafe { resume(ctx) }
}

/// Resumes this thread from the Windows `CONTEXT` at `ctx`: every general register, the
/// flags, the FXSAVE state, then a jump to `Rip` on stack `Rsp`.
#[unsafe(naked)]
unsafe extern "win64" fn resume(ctx: *mut u8) -> ! {
    core::arch::naked_asm!(
        "mov rax, [rcx + 0x98]",
        "sub rax, 16",
        "mov rdx, [rcx + 0xf8]",
        "mov [rax + 8], rdx",
        "mov edx, [rcx + 0x44]",
        "mov [rax], rdx",
        "fxrstor [rcx + 0x100]",
        "mov rsp, rax",
        "mov rax, [rcx + 0x78]",
        "mov rdx, [rcx + 0x88]",
        "mov rbx, [rcx + 0x90]",
        "mov rbp, [rcx + 0xa0]",
        "mov rsi, [rcx + 0xa8]",
        "mov rdi, [rcx + 0xb0]",
        "mov r8, [rcx + 0xb8]",
        "mov r9, [rcx + 0xc0]",
        "mov r10, [rcx + 0xc8]",
        "mov r11, [rcx + 0xd0]",
        "mov r12, [rcx + 0xd8]",
        "mov r13, [rcx + 0xe0]",
        "mov r14, [rcx + 0xe8]",
        "mov r15, [rcx + 0xf0]",
        "mov rcx, [rcx + 0x80]",
        "popfq",
        "ret",
    )
}
