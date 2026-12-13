//! Windows x64 exception dispatch and unwinding (milestone 3): what `ntdll` does with a
//! module's `.pdata`/`.xdata`, so a title's `__try`/`__except`, its C++ `throw`/`catch`
//! (`vcruntime140.dll`'s `_CxxThrowException` and `__CxxFrameHandler4`) and its stack walks
//! work as on Windows.
//!
//! - [`RtlLookupFunctionEntry`]: the `RUNTIME_FUNCTION` of a code address, by binary search
//!   of its module's exception directory.
//! - [`RtlVirtualUnwind`]: one frame unwound by its `UNWIND_INFO` codes (version 1 and 2;
//!   chained entries), returning the frame's language handler when asked for.
//! - `RaiseException`: the caller's `CONTEXT` captured, the vectored handlers, then the
//!   frame-based handlers from the caller up (`ExceptionContinueExecution` resumes,
//!   `ExceptionContinueSearch` goes on), then the unhandled-exception filter.
//! - `RtlUnwindEx`/`RtlUnwind`: from the frame that raised up to the target frame, each
//!   frame's termination handler called (`EXCEPTION_UNWINDING`, `EXCEPTION_TARGET_UNWIND`
//!   at the target), then the target frame resumed at the target address with the return
//!   value in `rax`; `STATUS_UNWIND_CONSOLIDATE` (how a C++ catch runs) calls the record's
//!   callback first, with the target frame's non-volatile registers, and resumes where it
//!   says.
//! - `RtlCaptureContext`, `RtlCaptureStackBackTrace`.
//!
//! Calvados' own code has no unwind data: the entry points that a walk would cross
//! (`RaiseException`, the consolidate call) record the title context they were entered from
//! as a boundary of the thread, and a walk that reaches code outside the title's modules goes
//! on from the nearest boundary above it on the stack. A walk also starts from the frame
//! that raised, not from inside the handler that asked for the unwind (the handler's own
//! frames are left behind by the jump to the target, as on Windows, with none of their
//! termination handlers run: the C++ runtime's have none).
//!
//! Not done: unwinding from inside an epilog (a fault there; exceptions raised by calls are
//! never in one), `ExceptionCollidedUnwind` and nested-exception dispositions (treated as
//! continue search), dynamic function tables.
#![allow(non_snake_case)]

use std::cell::RefCell;

use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        RtlCaptureContext, RtlLookupFunctionEntry, RtlVirtualUnwind, RtlUnwind, RtlUnwindEx, RaiseException,
        RtlCaptureStackBackTrace, __C_specific_handler,
    ]
}

// ---- CONTEXT (Windows x64, 0x4d0 bytes) ----

const CONTEXT_SIZE: usize = 0x4d0;
const C_FLAGS: usize = 0x30;
const C_RSP: usize = 0x98;
const C_RIP: usize = 0xf8;
const C_RAX: usize = 0x78;
/// General register `i` (0 rax, 1 rcx, 2 rdx, 3 rbx, 4 rsp, 5 rbp, 6 rsi, 7 rdi, 8-15 r8-r15).
const fn gpr(i: usize) -> usize {
    0x78 + 8 * i
}
/// `Xmm<i>` in `FltSave`.
const fn xmm(i: usize) -> usize {
    0x1a0 + 16 * i
}

/// A `CONTEXT` of ours (16-aligned, for `fxsave`/`fxrstor`).
#[repr(C, align(16))]
#[derive(Clone)]
struct Context([u8; CONTEXT_SIZE]);

impl Context {
    /// A copy of the `CONTEXT` at `p`.
    ///
    /// # Safety
    /// `p` points at a whole `CONTEXT`.
    unsafe fn read(p: *const u8) -> Box<Context> {
        let mut c = Box::new(Context([0; CONTEXT_SIZE]));
        // SAFETY: by the contract.
        unsafe { std::ptr::copy_nonoverlapping(p, c.0.as_mut_ptr(), CONTEXT_SIZE) };
        c
    }
    fn get(&self, at: usize) -> u64 {
        u64::from_le_bytes(self.0[at..at + 8].try_into().unwrap())
    }
    fn set(&mut self, at: usize, v: u64) {
        self.0[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
    fn rip(&self) -> u64 {
        self.get(C_RIP)
    }
    fn rsp(&self) -> u64 {
        self.get(C_RSP)
    }
    fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
}

/// Reads a u64 of the title's memory.
///
/// # Safety
/// `at` is readable.
unsafe fn r64(at: u64) -> u64 {
    // SAFETY: by the contract.
    unsafe { (at as *const u64).read_unaligned() }
}

// ---- the walk's boundaries: title contexts our own frames were entered from ----

thread_local! {
    static BOUNDARIES: RefCell<Vec<Box<Context>>> = const { RefCell::new(Vec::new()) };
}

/// Records `ctx` (a title context entering our code) as a boundary of this thread, dropping
/// those below it on the stack (left behind).
fn push_boundary(ctx: &Context) {
    BOUNDARIES.with(|b| {
        let mut b = b.borrow_mut();
        let rsp = ctx.rsp();
        b.retain(|c| c.rsp() > rsp);
        b.push(Box::new(ctx.clone()));
    });
}

/// The nearest boundary above stack address `rsp`.
fn boundary_above(rsp: u64) -> Option<Box<Context>> {
    BOUNDARIES.with(|b| b.borrow().iter().filter(|c| c.rsp() >= rsp).min_by_key(|c| c.rsp()).cloned())
}

// ---- function entries ----

/// The exception directory of the module at `base`: (address, count of entries).
fn exception_directory(base: usize) -> Option<(usize, usize)> {
    // SAFETY: a mapped PE image's headers (the module list's own).
    unsafe {
        let nt = base + (((base + 0x3c) as *const u32).read_unaligned() as usize);
        let opt = nt + 0x18;
        if ((opt) as *const u16).read_unaligned() != 0x20b {
            return None;
        }
        let dir = opt + 0x70 + 3 * 8;
        let (rva, size) = (((dir) as *const u32).read_unaligned(), ((dir + 4) as *const u32).read_unaligned());
        (rva != 0 && size >= 12).then(|| (base + rva as usize, size as usize / 12))
    }
}

/// The `RUNTIME_FUNCTION` holding `pc` and its module's base, if `pc` is in a title module
/// with unwind data for it.
fn lookup(pc: u64) -> Option<(usize, usize)> {
    let m = crate::modules::module_at(pc as usize)?;
    let base = m.m.base;
    let (table, n) = exception_directory(base)?;
    let rva = (pc as usize).checked_sub(base)? as u32;
    let entry = |i: usize| {
        // SAFETY: entry `i` < `n` of the directory.
        unsafe {
            let e = (table + 12 * i) as *const u32;
            (e.read_unaligned(), e.add(1).read_unaligned())
        }
    };
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let (begin, end) = entry(mid);
        if rva < begin {
            hi = mid;
        } else if rva >= end {
            lo = mid + 1;
        } else {
            return Some((table + 12 * mid, base));
        }
    }
    None
}

extern "win64" fn RtlLookupFunctionEntry(pc: u64, base: *mut u64, _history: usize) -> usize {
    match lookup(pc) {
        Some((f, b)) => {
            if !base.is_null() {
                // SAFETY: the caller's out pointer.
                unsafe { base.write_unaligned(b as u64) };
            }
            f
        }
        None => 0,
    }
}

// ---- one frame ----

const UNW_FLAG_EHANDLER: u8 = 1;
const UNW_FLAG_UHANDLER: u8 = 2;
const UNW_FLAG_CHAININFO: u8 = 4;

/// What unwinding a frame found.
struct Unwound {
    handler: u64,
    handler_data: u64,
    frame: u64,
}

/// Unwinds the frame of function `entry` (a `RUNTIME_FUNCTION`) in the module at `base`, at
/// `pc`, in `ctx`: on return `ctx` is the caller's. The handler is the frame's if its flags
/// include one of `kinds`.
///
/// # Safety
/// `entry` is a function entry of the module at `base`; the frame's stack is readable.
unsafe fn virtual_unwind(kinds: u8, base: u64, pc: u64, entry: usize, ctx: &mut Context) -> Unwound {
    let mut out = Unwound { handler: 0, handler_data: 0, frame: 0 };
    let mut entry = entry;
    let mut first = true;
    let mut machine_frame = false;
    loop {
        // SAFETY: by the contract, the entry and its unwind info.
        let (begin, info) = unsafe {
            let e = entry as *const u32;
            (u64::from(e.read_unaligned()), base + u64::from(e.add(2).read_unaligned()))
        };
        // SAFETY: the UNWIND_INFO header.
        let (flags, count, frame_reg, frame_off) = unsafe {
            let p = info as *const u8;
            (p.read() >> 3, usize::from(p.add(2).read()), usize::from(p.add(3).read() & 0xf), u64::from(p.add(3).read() >> 4) * 16)
        };
        let codes = info + 4;
        let code = |i: usize| -> u16 {
            // SAFETY: slot `i` of the codes array.
            unsafe { ((codes + 2 * i as u64) as *const u16).read_unaligned() }
        };
        let frame = if frame_reg != 0 { ctx.get(gpr(frame_reg)).wrapping_sub(frame_off) } else { ctx.rsp() };
        if first {
            out.frame = frame;
        }
        // How far into the function `pc` is: codes past it are not done yet. For a chained
        // entry `pc` lies past its range (every code done).
        let offset = pc.wrapping_sub(base + begin);
        let mut i = 0;
        while i < count {
            let c = code(i);
            let at = u64::from(c & 0xff);
            let (op, op_info) = (usize::from((c >> 8) & 0xf), usize::from(c >> 12));
            let slots = match op {
                1 if op_info == 0 => 2,
                1 => 3,
                4 | 8 => 2,
                5 | 7 | 9 => 3,
                6 => 2,
                _ => 1,
            };
            if first && offset < at {
                // Not yet executed in this frame.
                i += slots;
                continue;
            }
            match op {
                0 => {
                    // UWOP_PUSH_NONVOL
                    // SAFETY: the frame's stack.
                    let v = unsafe { r64(ctx.rsp()) };
                    ctx.set(gpr(op_info), v);
                    ctx.set(C_RSP, ctx.rsp() + 8);
                }
                1 => {
                    // UWOP_ALLOC_LARGE
                    let size = if op_info == 0 {
                        u64::from(code(i + 1)) * 8
                    } else {
                        u64::from(code(i + 1)) | u64::from(code(i + 2)) << 16
                    };
                    ctx.set(C_RSP, ctx.rsp() + size);
                }
                2 => ctx.set(C_RSP, ctx.rsp() + op_info as u64 * 8 + 8), // UWOP_ALLOC_SMALL
                3 => ctx.set(C_RSP, ctx.get(gpr(frame_reg)).wrapping_sub(frame_off)), // UWOP_SET_FPREG
                4 | 5 => {
                    // UWOP_SAVE_NONVOL(_FAR)
                    let off = if op == 4 { u64::from(code(i + 1)) * 8 } else { u64::from(code(i + 1)) | u64::from(code(i + 2)) << 16 };
                    // SAFETY: the frame's stack.
                    let v = unsafe { r64(frame + off) };
                    ctx.set(gpr(op_info), v);
                }
                8 | 9 => {
                    // UWOP_SAVE_XMM128(_FAR)
                    let off = if op == 8 { u64::from(code(i + 1)) * 16 } else { u64::from(code(i + 1)) | u64::from(code(i + 2)) << 16 };
                    // SAFETY: the frame's stack.
                    let (lo, hi) = unsafe { (r64(frame + off), r64(frame + off + 8)) };
                    ctx.set(xmm(op_info), lo);
                    ctx.set(xmm(op_info) + 8, hi);
                }
                10 => {
                    // UWOP_PUSH_MACHFRAME: rip, cs, eflags, rsp, ss (after an error code if info)
                    let at = ctx.rsp() + if op_info != 0 { 8 } else { 0 };
                    // SAFETY: the frame's stack.
                    let (rip, rsp) = unsafe { (r64(at), r64(at + 24)) };
                    ctx.set(C_RIP, rip);
                    ctx.set(C_RSP, rsp);
                    machine_frame = true;
                }
                _ => {} // UWOP_EPILOG (version 2) and spares: nothing to undo here
            }
            i += slots;
        }
        if flags & UNW_FLAG_CHAININFO != 0 {
            entry = (codes + 2 * ((count as u64 + 1) & !1)) as usize;
            first = false;
            continue;
        }
        if flags & kinds & (UNW_FLAG_EHANDLER | UNW_FLAG_UHANDLER) != 0 && first {
            let at = codes + 2 * ((count as u64 + 1) & !1);
            // SAFETY: the handler's RVA after the codes.
            out.handler = base + u64::from(unsafe { (at as *const u32).read_unaligned() });
            out.handler_data = at + 4;
        }
        break;
    }
    if !machine_frame {
        // SAFETY: the return address on the frame's stack.
        let rip = unsafe { r64(ctx.rsp()) };
        ctx.set(C_RIP, rip);
        ctx.set(C_RSP, ctx.rsp() + 8);
    }
    out
}

extern "win64" fn RtlVirtualUnwind(
    kind: u32,
    base: u64,
    pc: u64,
    entry: usize,
    ctx: *mut u8,
    handler_data: *mut u64,
    frame: *mut u64,
    _pointers: usize,
) -> u64 {
    // SAFETY: the caller's CONTEXT, function entry and out pointers.
    unsafe {
        let mut c = Context::read(ctx);
        let u = virtual_unwind(kind as u8, base, pc, entry, &mut c);
        std::ptr::copy_nonoverlapping(c.0.as_ptr(), ctx, CONTEXT_SIZE);
        if !handler_data.is_null() {
            handler_data.write_unaligned(u.handler_data);
        }
        if !frame.is_null() {
            frame.write_unaligned(u.frame);
        }
        u.handler
    }
}

/// One step of a walk: `ctx` becomes its caller's. Code with no unwind data in a title
/// module is a leaf (its return address on top); code outside the title's modules (ours)
/// goes to the nearest boundary above. `None` at the walk's end.
fn step(kinds: u8, ctx: &mut Context) -> Option<(Unwound, u64, usize)> {
    let pc = ctx.rip();
    if pc == 0 {
        return None;
    }
    match lookup(pc) {
        Some((entry, base)) => {
            // SAFETY: the function's entry in its module; the title's stack.
            let u = unsafe { virtual_unwind(kinds, base as u64, pc, entry, ctx) };
            Some((u, base as u64, entry))
        }
        None if crate::modules::module_at(pc as usize).is_some() => {
            let frame = ctx.rsp();
            // SAFETY: a leaf's return address on the stack.
            let rip = unsafe { r64(frame) };
            ctx.set(C_RIP, rip);
            ctx.set(C_RSP, frame + 8);
            Some((Unwound { handler: 0, handler_data: 0, frame }, 0, 0))
        }
        None => {
            let b = boundary_above(ctx.rsp())?;
            if b.rsp() == ctx.rsp() && b.rip() == pc {
                return None;
            }
            *ctx = *b;
            Some((Unwound { handler: 0, handler_data: 0, frame: 0 }, 0, 0))
        }
    }
}

// ---- dispatch ----

/// `DISPATCHER_CONTEXT` (0x50 bytes).
#[repr(C)]
struct DispatcherContext {
    control_pc: u64,
    image_base: u64,
    function_entry: u64,
    establisher_frame: u64,
    target_ip: u64,
    context_record: *mut u8,
    language_handler: u64,
    handler_data: u64,
    history_table: u64,
    scope_index: u32,
    fill: u32,
}

type Handler = extern "win64" fn(*mut u8, u64, *mut u8, *mut DispatcherContext) -> u32;

const EXCEPTION_CONTINUE_EXECUTION: u32 = 0;
const EXCEPTION_CONTINUE_SEARCH: u32 = 1;
const EXCEPTION_NONCONTINUABLE: u32 = 1;
const EXCEPTION_UNWINDING: u32 = 2;
const EXCEPTION_EXIT_UNWIND: u32 = 4;
const EXCEPTION_TARGET_UNWIND: u32 = 0x20;
const STATUS_UNWIND: u32 = 0xC000_0027;
const STATUS_UNWIND_CONSOLIDATE: u32 = 0x8000_0029;

#[repr(C)]
struct ExceptionPointers {
    record: *mut u8,
    context: *mut u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ScopeRecord {
    begin_addr: u32,
    end_addr: u32,
    handler_addr: u32,
    jump_target: u32,
}

/// Windows x64 C structured exception handler (`__try`/`__except`/`__finally`): walks the
/// function's `SCOPE_TABLE` in `dispatcher.handler_data` during dispatch and unwind passes.
extern "win64" fn __C_specific_handler(
    record: *mut u8,
    establisher_frame: u64,
    context: *mut u8,
    dispatcher: *mut DispatcherContext,
) -> u32 {
    if record.is_null() || dispatcher.is_null() {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    // SAFETY: valid dispatcher context and exception record passed by `dispatch_frames`/`RtlUnwindEx`.
    let dc = unsafe { &mut *dispatcher };
    if dc.handler_data == 0 {
        return EXCEPTION_CONTINUE_SEARCH;
    }
    let table = dc.handler_data as *const u32;
    // SAFETY: `SCOPE_TABLE` begins with `Count: u32` followed by `Count` `ScopeRecord` entries.
    let count = unsafe { table.read_unaligned() };
    let records = unsafe { table.add(1) as *const ScopeRecord };
    let control_rva = dc.control_pc.wrapping_sub(dc.image_base) as u32;
    let flags = unsafe { (record.add(4) as *const u32).read_unaligned() };
    let code = unsafe { (record as *const u32).read_unaligned() };

    if flags & (EXCEPTION_UNWINDING | EXCEPTION_EXIT_UNWIND) == 0 {
        let mut ep = ExceptionPointers { record, context };
        for i in dc.scope_index..count {
            // SAFETY: `i < count`.
            let rec = unsafe { records.add(i as usize).read_unaligned() };
            if rec.jump_target != 0 && control_rva >= rec.begin_addr && control_rva < rec.end_addr {
                let disp = if rec.handler_addr == 1 {
                    1
                } else {
                    // SAFETY: filter function `(EXCEPTION_POINTERS*, u64 establisher_frame) -> i32`.
                    let filter: extern "win64" fn(*mut ExceptionPointers, u64) -> i32 =
                        unsafe { std::mem::transmute((dc.image_base + u64::from(rec.handler_addr)) as usize) };
                    filter(&mut ep, establisher_frame)
                };
                if disp < 0 {
                    return EXCEPTION_CONTINUE_EXECUTION;
                }
                if disp > 0 {
                    let target_ip = dc.image_base + u64::from(rec.jump_target);
                    RtlUnwindEx(establisher_frame, target_ip, record, u64::from(code), context, dc.history_table as usize);
                }
            }
        }
    } else {
        let target_rva = dc.target_ip.wrapping_sub(dc.image_base) as u32;
        while dc.scope_index < count {
            let i = dc.scope_index;
            // SAFETY: `i < count`.
            let rec = unsafe { records.add(i as usize).read_unaligned() };
            if control_rva >= rec.begin_addr && control_rva < rec.end_addr {
                if flags & EXCEPTION_TARGET_UNWIND != 0 && target_rva >= rec.begin_addr && target_rva < rec.end_addr {
                    break;
                }
                dc.scope_index = i + 1;
                if rec.jump_target == 0 && rec.handler_addr != 0 {
                    // SAFETY: `__finally` termination handler `(abnormal: u8, establisher_frame: u64)`.
                    let term: extern "win64" fn(u8, u64) =
                        unsafe { std::mem::transmute((dc.image_base + u64::from(rec.handler_addr)) as usize) };
                    term(1, establisher_frame);
                }
            } else {
                dc.scope_index = i + 1;
            }
        }
    }
    EXCEPTION_CONTINUE_SEARCH
}

/// Runs the frame-based handlers from the frame of `ctx` up. True if one asked to continue
/// execution (the caller resumes `ctx`).
fn dispatch_frames(record: *mut u8, start: &Context) -> bool {
    let mut ctx = Box::new(start.clone());
    for _ in 0..1024 {
        let before = ctx.clone();
        let pc = ctx.rip();
        let Some((u, base, entry)) = step(UNW_FLAG_EHANDLER, &mut ctx) else { return false };
        if u.handler != 0 {
            let mut here = before.clone();
            let mut dc = DispatcherContext {
                control_pc: pc,
                image_base: base,
                function_entry: entry as u64,
                establisher_frame: u.frame,
                target_ip: 0,
                context_record: here.ptr(),
                language_handler: u.handler,
                handler_data: u.handler_data,
                history_table: 0,
                scope_index: 0,
                fill: 0,
            };
            // SAFETY: the frame's language handler (Microsoft x64), as Windows calls it.
            let h: Handler = unsafe { std::mem::transmute(u.handler) };
            if h(record, u.frame, here.ptr(), &mut dc) == EXCEPTION_CONTINUE_EXECUTION {
                // SAFETY: the record's flags.
                let flags = unsafe { (record.add(4) as *const u32).read_unaligned() };
                if flags & EXCEPTION_NONCONTINUABLE == 0 {
                    return true;
                }
            }
        }
        if ctx.rsp() <= before.rsp() && ctx.rip() == before.rip() {
            return false;
        }
    }
    false
}

/// The caller's context, captured at the entry of a naked function into the `CONTEXT` at
/// `rsp + 0x40` (`FRAME` bytes reserved below the return address).
macro_rules! save_caller_context {
    ($frame:literal) => {
        concat!(
            "mov [rsp+0xb8], rax\n",
            "mov [rsp+0xc0], rcx\n",
            "mov [rsp+0xc8], rdx\n",
            "mov [rsp+0xd0], rbx\n",
            "mov [rsp+0xe0], rbp\n",
            "mov [rsp+0xe8], rsi\n",
            "mov [rsp+0xf0], rdi\n",
            "mov [rsp+0xf8], r8\n",
            "mov [rsp+0x100], r9\n",
            "mov [rsp+0x108], r10\n",
            "mov [rsp+0x110], r11\n",
            "mov [rsp+0x118], r12\n",
            "mov [rsp+0x120], r13\n",
            "mov [rsp+0x128], r14\n",
            "mov [rsp+0x130], r15\n",
            "lea rax, [rsp+", $frame, "+8]\n",
            "mov [rsp+0xd8], rax\n",
            "mov rax, [rsp+", $frame, "]\n",
            "mov [rsp+0x138], rax\n",
            "pushfq\n",
            "pop rax\n",
            "mov [rsp+0x84], eax\n",
            "stmxcsr [rsp+0x74]\n",
            "fxsave [rsp+0x140]\n",
            "mov dword ptr [rsp+0x70], 0x10000f\n",
            "mov ax, cs\n",
            "mov [rsp+0x78], ax\n",
            "mov ax, ss\n",
            "mov [rsp+0x82], ax\n",
            "mov rax, [rsp+0xb8]\n",
        )
    };
}

/// `RtlCaptureContext(ctx)`: the caller's registers, as they are at its call.
#[unsafe(naked)]
extern "win64" fn RtlCaptureContext(_ctx: *mut u8) {
    core::arch::naked_asm!(
        "mov [rcx+0x78], rax",
        "mov [rcx+0x80], rcx",
        "mov [rcx+0x88], rdx",
        "mov [rcx+0x90], rbx",
        "mov [rcx+0xa0], rbp",
        "mov [rcx+0xa8], rsi",
        "mov [rcx+0xb0], rdi",
        "mov [rcx+0xb8], r8",
        "mov [rcx+0xc0], r9",
        "mov [rcx+0xc8], r10",
        "mov [rcx+0xd0], r11",
        "mov [rcx+0xd8], r12",
        "mov [rcx+0xe0], r13",
        "mov [rcx+0xe8], r14",
        "mov [rcx+0xf0], r15",
        "lea rax, [rsp+8]",
        "mov [rcx+0x98], rax",
        "mov rax, [rsp]",
        "mov [rcx+0xf8], rax",
        "pushfq",
        "pop rax",
        "mov [rcx+0x44], eax",
        "stmxcsr [rcx+0x34]",
        "fxsave [rcx+0x100]",
        "mov dword ptr [rcx+0x30], 0x10000f",
        "mov ax, cs",
        "mov [rcx+0x38], ax",
        "mov ax, ss",
        "mov [rcx+0x42], ax",
        "mov rax, [rcx+0x78]",
        "ret",
    )
}

/// `RaiseException(code, flags, n, args)`: the caller's context captured (rsp + 0x40), then
/// [`raise`] with it as a fifth argument.
#[unsafe(naked)]
extern "win64" fn RaiseException(_code: u32, _flags: u32, _n: u32, _args: *const usize) {
    core::arch::naked_asm!(
        "sub rsp, 0x518",
        save_caller_context!("0x518"),
        "lea rax, [rsp+0x40]",
        "mov [rsp+0x20], rax",
        "call {raise}",
        "ud2",
        raise = sym raise,
    )
}

/// MSVC's "set thread name" exception: a debugger names the thread; without one, the
/// title's `__try`/`__except` around the raise swallows it and goes on after the call.
const MS_VC_THREAD_NAME: u32 = 0x406D_1388;

extern "win64" fn raise(code: u32, flags: u32, n: u32, args: *const usize, ctx: *mut u8) -> ! {
    // SAFETY: the context the entry captured.
    let mut caller = unsafe { Context::read(ctx) };
    if code == MS_VC_THREAD_NAME && n >= 3 && !args.is_null() {
        // THREADNAME_INFO: type (0x1000), the name, the thread id (-1: the caller), flags.
        // SAFETY: the caller's arguments, `n` words.
        let (kind, name, thread) = unsafe { (*args, *args.add(1), *args.add(2) as u32) };
        if kind == 0x1000 && name != 0 && (thread == u32::MAX || thread == crate::thread::current_thread_id()) {
            // SAFETY: a NUL-terminated name; macOS names only the calling thread.
            let name = unsafe { super::cstr(name as *const u8) };
            if let Ok(c) = std::ffi::CString::new(name.chars().take(63).collect::<String>()) {
                // SAFETY: a NUL-terminated name for the calling thread.
                unsafe { libc::pthread_setname_np(c.as_ptr()) };
            }
        }
        // SAFETY: the caller's context: back after its call.
        unsafe { crate::seh::resume_context(caller.ptr()) }
    }
    // EXCEPTION_RECORD (0x98): code, flags, record, address, count, information[15].
    let mut record = [0u8; 0x98];
    let n = n.min(15);
    record[0..4].copy_from_slice(&code.to_le_bytes());
    record[4..8].copy_from_slice(&(flags & EXCEPTION_NONCONTINUABLE).to_le_bytes());
    record[0x10..0x18].copy_from_slice(&caller.rip().to_le_bytes());
    record[0x18..0x1c].copy_from_slice(&n.to_le_bytes());
    for i in 0..n as usize {
        // SAFETY: the caller's arguments, `n` words.
        let a = unsafe { *args.add(i) } as u64;
        record[0x20 + 8 * i..0x28 + 8 * i].copy_from_slice(&a.to_le_bytes());
    }
    push_boundary(&caller);
    dispatch(record.as_mut_ptr(), &mut caller)
}

/// Vectored handlers, frame-based handlers, the unhandled-exception filter; resumes `ctx`
/// when one continues execution, else the title stops (reported).
fn dispatch(record: *mut u8, ctx: &mut Context) -> ! {
    let pointers = [record as usize, ctx.ptr() as usize];
    for h in crate::host::misc::vectored_handlers() {
        // SAFETY: the title's PVECTORED_EXCEPTION_HANDLER (Microsoft x64).
        let f: extern "win64" fn(*const usize) -> i32 = unsafe { std::mem::transmute(h) };
        if f(pointers.as_ptr()) == -1 {
            // SAFETY: the context the handler may have changed.
            unsafe { crate::seh::resume_context(ctx.ptr()) }
        }
    }
    if dispatch_frames(record, ctx) {
        // SAFETY: the raising frame's context.
        unsafe { crate::seh::resume_context(ctx.ptr()) }
    }
    let filter = crate::host::kernel::unhandled_filter();
    if filter != 0 {
        // SAFETY: the title's unhandled-exception filter (Microsoft x64).
        let f: extern "win64" fn(*const usize) -> i32 = unsafe { std::mem::transmute(filter) };
        if f(pointers.as_ptr()) == -1 {
            // SAFETY: as above.
            unsafe { crate::seh::resume_context(ctx.ptr()) }
        }
    }
    // SAFETY: the record built above.
    let (code, flags, n) = unsafe {
        (
            (record as *const u32).read_unaligned(),
            (record.add(4) as *const u32).read_unaligned(),
            (record.add(0x18) as *const u32).read_unaligned(),
        )
    };
    crate::host::misc::raise_fatal(code, flags, n, record.wrapping_add(0x20) as *const usize)
}

/// The frame-based handlers for an exception Calvados raised itself from a fault (the
/// `CONTEXT` at `ctx` is the faulting title frame): true if one continues execution.
pub(crate) fn dispatch_fault(record: *mut u8, ctx: *mut u8) -> bool {
    // SAFETY: the context the fault handler built.
    let c = unsafe { Context::read(ctx) };
    push_boundary(&c);
    dispatch_frames(record, &c)
}

// ---- unwinding ----

/// `RtlUnwindEx(frame, target_ip, record, return_value, ctx, history)`: the caller's
/// context captured, then [`unwind`].
#[unsafe(naked)]
extern "win64" fn RtlUnwindEx(_frame: u64, _ip: u64, _record: *mut u8, _value: u64, _ctx: *mut u8, _history: usize) {
    core::arch::naked_asm!(
        "sub rsp, 0x518",
        save_caller_context!("0x518"),
        "mov rax, [rsp+0x518+0x28]",
        "mov [rsp+0x20], rax",
        "lea rax, [rsp+0x40]",
        "mov [rsp+0x28], rax",
        "call {unwind}",
        "ud2",
        unwind = sym unwind,
    )
}

/// `RtlUnwind(frame, target_ip, record, return_value)`.
#[unsafe(naked)]
extern "win64" fn RtlUnwind(_frame: u64, _ip: u64, _record: *mut u8, _value: u64) {
    core::arch::naked_asm!(
        "sub rsp, 0x518",
        save_caller_context!("0x518"),
        "mov qword ptr [rsp+0x20], 0",
        "lea rax, [rsp+0x40]",
        "mov [rsp+0x28], rax",
        "call {unwind}",
        "ud2",
        unwind = sym unwind,
    )
}

extern "win64" fn unwind(target: u64, target_ip: u64, record: *mut u8, value: u64, out_ctx: *mut u8, caller: *mut u8) -> ! {
    let mut own = [0u8; 0x98];
    let record = if record.is_null() {
        own[0..4].copy_from_slice(&STATUS_UNWIND.to_le_bytes());
        // SAFETY: the caller's context.
        let rip = unsafe { Context::read(caller) }.rip();
        own[0x10..0x18].copy_from_slice(&rip.to_le_bytes());
        own.as_mut_ptr()
    } else {
        record
    };
    // SAFETY: the record's flags.
    let flags_at = unsafe { record.add(4) } as *mut u32;
    let mut flags = unsafe { flags_at.read_unaligned() } | EXCEPTION_UNWINDING;
    if target == 0 {
        flags |= EXCEPTION_EXIT_UNWIND;
    }
    // SAFETY: as above.
    unsafe { flags_at.write_unaligned(flags) };
    // From the frame that raised (the nearest boundary above the caller), else the caller.
    // SAFETY: the caller's context.
    let caller = unsafe { Context::read(caller) };
    let mut ctx = boundary_above(caller.rsp()).unwrap_or(caller);
    let _ = out_ctx;
    for _ in 0..1024 {
        let before = ctx.clone();
        let pc = ctx.rip();
        let Some((u, base, entry)) = step(UNW_FLAG_UHANDLER, &mut ctx) else { break };
        let at_target = target != 0 && u.frame == target;
        if at_target {
            // SAFETY: as above.
            unsafe { flags_at.write_unaligned(flags_at.read_unaligned() | EXCEPTION_TARGET_UNWIND) };
        }
        if u.handler != 0 {
            let mut here = before.clone();
            let mut dc = DispatcherContext {
                control_pc: pc,
                image_base: base,
                function_entry: entry as u64,
                establisher_frame: u.frame,
                target_ip,
                context_record: here.ptr(),
                language_handler: u.handler,
                handler_data: u.handler_data,
                history_table: 0,
                scope_index: 0,
                fill: 0,
            };
            // SAFETY: the frame's language handler, as Windows calls it for an unwind.
            let h: Handler = unsafe { std::mem::transmute(u.handler) };
            h(record, u.frame, here.ptr(), &mut dc);
        }
        if at_target {
            ctx = before;
            break;
        }
        if u.frame != 0 && target != 0 && u.frame > target {
            ctx = before;
            break;
        }
    }
    ctx.set(C_RAX, value);
    ctx.set(C_RIP, target_ip);
    // SAFETY: the record's code and first parameter.
    let (code, n, callback) = unsafe {
        (
            (record as *const u32).read_unaligned(),
            (record.add(0x18) as *const u32).read_unaligned(),
            (record.add(0x20) as *const u64).read_unaligned(),
        )
    };
    if code == STATUS_UNWIND_CONSOLIDATE && n >= 1 && callback != 0 {
        push_boundary(&ctx);
        // SAFETY: the record's consolidation callback (the C++ runtime's catch caller),
        // called with the target frame's non-volatile registers.
        let ip = unsafe { consolidate(ctx.ptr(), callback, record) };
        ctx.set(C_RIP, ip);
    }
    // SAFETY: the target frame's context.
    unsafe { crate::seh::resume_context(ctx.ptr()) }
}

/// Calls `callback(record)` with the non-volatile registers of the `CONTEXT` at `ctx`
/// (rbx, rbp, rsi, rdi, r12-r15), on this stack; returns what it returns.
#[unsafe(naked)]
unsafe extern "win64" fn consolidate(_ctx: *mut u8, _callback: u64, _record: *mut u8) -> u64 {
    core::arch::naked_asm!(
        "push rbx",
        "push rbp",
        "push rsi",
        "push rdi",
        "push r12",
        "push r13",
        "push r14",
        "push r15",
        "sub rsp, 0x28",
        "mov rbx, [rcx+0x90]",
        "mov rbp, [rcx+0xa0]",
        "mov rsi, [rcx+0xa8]",
        "mov rdi, [rcx+0xb0]",
        "mov r12, [rcx+0xd8]",
        "mov r13, [rcx+0xe0]",
        "mov r14, [rcx+0xe8]",
        "mov r15, [rcx+0xf0]",
        "mov rcx, r8",
        "call rdx",
        "add rsp, 0x28",
        "pop r15",
        "pop r14",
        "pop r13",
        "pop r12",
        "pop rdi",
        "pop rsi",
        "pop rbp",
        "pop rbx",
        "ret",
    )
}

// ---- stack walks ----

/// `RtlCaptureStackBackTrace(skip, n, out, hash)`: the caller's context captured, then
/// [`back_trace`].
#[unsafe(naked)]
extern "win64" fn RtlCaptureStackBackTrace(_skip: u32, _n: u32, _out: *mut usize, _hash: *mut u32) -> u16 {
    core::arch::naked_asm!(
        "sub rsp, 0x518",
        save_caller_context!("0x518"),
        "lea rax, [rsp+0x40]",
        "mov [rsp+0x20], rax",
        "call {walk}",
        "add rsp, 0x518",
        "ret",
        walk = sym back_trace,
    )
}

extern "win64" fn back_trace(skip: u32, n: u32, out: *mut usize, hash: *mut u32, ctx: *mut u8) -> u16 {
    // SAFETY: the context the entry captured.
    let mut c = unsafe { Context::read(ctx) };
    let (mut got, mut sum) = (0u32, 0u32);
    let mut i = 0;
    while got < n && i < 256 {
        let rip = c.rip();
        if rip == 0 || crate::modules::module_at(rip as usize).is_none() {
            break;
        }
        if i >= skip {
            if !out.is_null() {
                // SAFETY: the caller's array of `n` entries.
                unsafe { out.add(got as usize).write_unaligned(rip as usize) };
            }
            sum = sum.wrapping_add(rip as u32);
            got += 1;
        }
        i += 1;
        let before = c.rsp();
        if step(0, &mut c).is_none() || c.rsp() <= before {
            break;
        }
    }
    if !hash.is_null() {
        // SAFETY: the caller's optional hash out pointer.
        unsafe { hash.write_unaligned(sum) };
    }
    got as u16
}
