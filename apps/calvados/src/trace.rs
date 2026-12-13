//! `CALVADOS_TRACE=1`: the title's calls into host functions, recorded with their first
//! four arguments and their return value, the last of them printed when the run stops.
//!
//! Each traced import is bound to a 32-byte thunk (`mov r11d, index; mov rax, entry;
//! jmp rax`). The entry saves the argument registers, records the call, swaps the return
//! address for a landing pad (keeping the real one on a per-thread stack) and jumps to the
//! host function; the landing pad records the return value and returns to the title.
//! Functions that rely on their real return address (setjmp/longjmp, exceptions, stack
//! unwinding) are never traced.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static ON: AtomicBool = AtomicBool::new(false);

/// Turns tracing on when `CALVADOS_TRACE` is set (before the imports are bound).
pub fn init() {
    if std::env::var_os("CALVADOS_TRACE").is_some_and(|v| v != "0") {
        ON.store(true, Ordering::Relaxed);
        eprintln!("calvados: CALVADOS_TRACE: the title's calls into the host are recorded");
    }
}

/// Whether `name` may be traced: not when the function depends on its return address.
pub fn traceable(name: &str) -> bool {
    const NEVER: &[&str] = &[
        "setjmp", "longjmp", "_setjmp", "_setjmpex", "_longjmp", "RtlCaptureContext", "RtlRestoreContext",
        "RtlUnwind", "RtlUnwindEx", "RtlVirtualUnwind", "RtlLookupFunctionEntry", "RtlPcToFileHeader",
        "RtlCaptureStackBackTrace", "RaiseException", "_CxxThrowException", "__C_specific_handler",
        "__CxxFrameHandler3", "__CxxFrameHandler4", "ExitThread", "ExitProcess", "_exit", "exit", "abort",
    ];
    ON.load(Ordering::Relaxed) && !NEVER.contains(&name) && !name.contains("jmp")
}

const THUNK: usize = 32;
const CHUNK: usize = 64 << 10;

struct Thunks {
    names: Vec<String>,
    targets: Vec<usize>,
    next: usize,
    end: usize,
}

static THUNKS: Mutex<Thunks> = Mutex::new(Thunks { names: Vec::new(), targets: Vec::new(), next: 0, end: 0 });

/// Calvados' own code: `[start, end)` of its `__TEXT,__text` section. Data the host
/// exports (interface ids such as `IID_ID3D12Device`, in `__TEXT,__const` or `__DATA`)
/// lies outside it and is never traced.
fn host_code() -> (usize, usize) {
    static RANGE: std::sync::OnceLock<(usize, usize)> = std::sync::OnceLock::new();
    *RANGE.get_or_init(|| {
        unsafe extern "C" {
            fn _dyld_get_image_header(index: u32) -> *const libc::c_void;
            fn getsectiondata(
                header: *const libc::c_void,
                segment: *const libc::c_char,
                section: *const libc::c_char,
                size: *mut u64,
            ) -> *const u8;
        }
        let mut size = 0u64;
        // SAFETY: the main executable's header (image 0) and its own section table.
        let start =
            unsafe { getsectiondata(_dyld_get_image_header(0), c"__TEXT".as_ptr(), c"__text".as_ptr(), &mut size) } as usize;
        (start, start + size as usize)
    })
}

/// A recording thunk for host function `target`, called by the title as `name`; `target`
/// itself when it is data, not code.
pub fn thunk(name: &str, target: usize) -> usize {
    let (start, end) = host_code();
    if !(start..end).contains(&target) {
        return target;
    }
    let mut t = THUNKS.lock().unwrap_or_else(|e| e.into_inner());
    if t.next + THUNK > t.end {
        // SAFETY: a fresh anonymous RWX chunk for thunks (x86-64 process, not hardened).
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
        assert!(p != libc::MAP_FAILED, "no memory for trace thunks");
        t.next = p as usize;
        t.end = p as usize + CHUNK;
    }
    let index = t.names.len() as u32;
    t.names.push(name.to_owned());
    t.targets.push(target);
    let at = t.next;
    t.next += THUNK;
    let entry = entry as *const () as u64;
    let mut code = [0xccu8; THUNK];
    code[0..2].copy_from_slice(&[0x41, 0xbb]); // mov r11d, index
    code[2..6].copy_from_slice(&index.to_le_bytes());
    code[6..8].copy_from_slice(&[0x48, 0xb8]); // mov rax, entry
    code[8..16].copy_from_slice(&entry.to_le_bytes());
    code[16..18].copy_from_slice(&[0xff, 0xe0]); // jmp rax
    // SAFETY: inside the chunk's writable bytes.
    unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, THUNK) };
    at
}

#[derive(Clone, Copy)]
struct Call {
    seq: u64,
    thread: u64,
    index: u32,
    args: [u64; 4],
    ret: Option<u64>,
    /// The title's return address: where the call was made from.
    from: u64,
    /// How many times this thread made this call (same function, first argument and call
    /// site) in a row of recent calls: a polling loop takes one entry, not the whole log.
    count: u32,
}

/// Calls kept (`CALVADOS_TRACE_KEEP`, default 4000).
fn kept() -> usize {
    static N: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *N.get_or_init(|| std::env::var("CALVADOS_TRACE_KEEP").ok().and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(4000))
}

/// How far back a repeated call is looked for (`Call::count`).
const FOLD: usize = 256;
static LOG: Mutex<VecDeque<Call>> = Mutex::new(VecDeque::new());
static SEQ: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// The real return addresses of this thread's calls in progress, with their sequence numbers.
    static RETURNS: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
}

fn thread_number() -> u64 {
    let mut id = 0u64;
    // SAFETY: this thread's id into a local.
    unsafe { libc::pthread_threadid_np(0, &mut id) };
    id
}

/// Records a call: `regs` holds r9, r8, rdx, rcx (as pushed), `ret` the return address slot,
/// which becomes the landing pad. Returns the host function to run.
extern "win64" fn enter(index: u64, regs: *const u64, ret: *mut u64) -> u64 {
    let seq = SEQ.fetch_add(1, Ordering::Relaxed);
    // SAFETY: the entry's saved registers and the title's return address slot.
    let (args, real) = unsafe { ([*regs.add(3), *regs.add(2), *regs.add(1), *regs], *ret) };
    RETURNS.with(|r| r.borrow_mut().push((real, seq)));
    // SAFETY: the return slot of this call (on the title's stack).
    unsafe { ret.write(landing as *const () as u64) };
    let thread = thread_number();
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    let again = log.iter_mut().rev().take(FOLD).find(|c| {
        c.thread == thread && c.index == index as u32 && c.args[0] == args[0] && c.from == real && c.ret.is_some()
    });
    if let Some(c) = again {
        c.count += 1;
        c.seq = seq;
        c.args = args;
        c.ret = None;
    } else {
        if log.len() >= kept() {
            log.pop_front();
        }
        log.push_back(Call { seq, thread, index: index as u32, args, ret: None, from: real, count: 1 });
    }
    drop(log);
    let t = THUNKS.lock().unwrap_or_else(|e| e.into_inner());
    t.targets[index as usize] as u64
}

/// Records the return value of this thread's latest call; returns its real return address.
extern "win64" fn leave(value: u64) -> u64 {
    let Some((real, seq)) = RETURNS.with(|r| r.borrow_mut().pop()) else {
        eprintln!("calvados: CALVADOS_TRACE: a return with no call recorded on this thread");
        std::process::abort();
    };
    let mut log = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(c) = log.iter_mut().rev().find(|c| c.seq == seq) {
        c.ret = Some(value);
    }
    real
}

#[unsafe(naked)]
unsafe extern "C" fn entry() {
    core::arch::naked_asm!(
        // [rsp]: the title's return address; r11: the thunk's index.
        "push rbp",
        "mov rbp, rsp",
        "push rcx",
        "push rdx",
        "push r8",
        "push r9",
        "sub rsp, 0x40",
        "movdqu [rsp], xmm0",
        "movdqu [rsp + 0x10], xmm1",
        "movdqu [rsp + 0x20], xmm2",
        "movdqu [rsp + 0x30], xmm3",
        "mov rcx, r11",
        "lea rdx, [rbp - 32]",
        "lea r8, [rbp + 8]",
        "sub rsp, 0x20",
        "call {enter}",
        "add rsp, 0x20",
        "movdqu xmm0, [rsp]",
        "movdqu xmm1, [rsp + 0x10]",
        "movdqu xmm2, [rsp + 0x20]",
        "movdqu xmm3, [rsp + 0x30]",
        "add rsp, 0x40",
        "pop r9",
        "pop r8",
        "pop rdx",
        "pop rcx",
        "pop rbp",
        "jmp rax",
        enter = sym enter,
    )
}

#[unsafe(naked)]
unsafe extern "C" fn landing() {
    core::arch::naked_asm!(
        // The host function returned here: put the real return address back.
        "sub rsp, 8",
        "push rax",
        "push rdx",
        "sub rsp, 0x18",
        "movdqu [rsp], xmm0",
        "mov rcx, rax",
        "sub rsp, 0x20",
        "call {leave}",
        "add rsp, 0x20",
        "mov [rsp + 0x28], rax",
        "movdqu xmm0, [rsp]",
        "add rsp, 0x18",
        "pop rdx",
        "pop rax",
        "ret",
        leave = sym leave,
    )
}

/// Prints the last `n` recorded calls (oldest first), the crashing thread's marked.
pub fn dump(n: usize) {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let me = thread_number();
    let log = match LOG.try_lock() {
        Ok(l) => l.clone(),
        Err(_) => {
            eprintln!("   (call trace busy)");
            return;
        }
    };
    let names = match THUNKS.try_lock() {
        Ok(t) => t.names.clone(),
        Err(_) => return,
    };
    let title = crate::host::title::main_image().unwrap_or(0);
    eprintln!("   ── the title's last calls into the host (CALVADOS_TRACE) ──");
    for c in log.iter().skip(log.len().saturating_sub(n)) {
        let name = names.get(c.index as usize).map_or("?", String::as_str);
        let ret = c.ret.map_or("(running)".to_owned(), |r| format!("{r:#x}"));
        let mark = if c.thread == me { "▶" } else { " " };
        let from = if title != 0 && c.from >= title as u64 && c.from < title as u64 + 0x1000_0000 {
            format!("title+{:#x}", c.from - title as u64)
        } else {
            format!("{:#x}", c.from)
        };
        let times = if c.count > 1 { format!(" ×{}", c.count) } else { String::new() };
        eprintln!(
            "   {mark} #{:<6} t{:<6} {name}({:#x}, {:#x}, {:#x}, {:#x}) -> {ret}  from {from}{times}",
            c.seq,
            c.thread % 100_000,
            c.args[0],
            c.args[1],
            c.args[2],
            c.args[3]
        );
    }
}

/// `kill -USR1 <pid>`: prints the whole call trace (to see what a stalled title waits for).
pub fn dump_on_signal() {
    static ASKED: AtomicBool = AtomicBool::new(false);
    extern "C" fn asked(_: libc::c_int) {
        ASKED.store(true, Ordering::Relaxed);
    }
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the handler only stores to an atomic.
    unsafe { libc::signal(libc::SIGUSR1, asked as usize) };
    let _ = std::thread::Builder::new().name("calvados: trace on SIGUSR1".into()).spawn(|| loop {
        std::thread::sleep(std::time::Duration::from_millis(250));
        if ASKED.swap(false, Ordering::Relaxed) {
            dump(usize::MAX);
            crate::host::dstorage::report();
        }
    });
}
