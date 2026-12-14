//! Synchronisation and threads: critical sections, SRW locks, condition
//! variables and init-once on macOS address waits; events, semaphores,
//! mutexes and threads as waitable handles; thread creation with a TEB.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{Bool, FALSE, Handle, TRUE};
use crate::exports;
use crate::thread;

pub fn exports() -> Vec<super::Export> {
    exports![
        InitializeCriticalSection, InitializeCriticalSectionAndSpinCount, InitializeCriticalSectionEx,
        EnterCriticalSection, TryEnterCriticalSection, LeaveCriticalSection, DeleteCriticalSection,
        InitializeSRWLock, AcquireSRWLockExclusive, TryAcquireSRWLockExclusive, ReleaseSRWLockExclusive,
        InitializeConditionVariable, SleepConditionVariableSRW, SleepConditionVariableCS,
        WakeConditionVariable, WakeAllConditionVariable, InitOnceExecuteOnce,
        CreateEventA, CreateEventW, SetEvent, ResetEvent, CreateMutexA, ReleaseMutex,
        CreateSemaphoreW, CreateSemaphoreExW, ReleaseSemaphore,
        WaitForSingleObject, WaitForSingleObjectEx, WaitForMultipleObjects, CloseHandle,
        Sleep, SwitchToThread, CreateThread, ResumeThread, SuspendThread, OpenThread, GetExitCodeThread,
        GetThreadPriority, SetThreadPriority, GetThreadGroupAffinity, SetThreadGroupAffinity,
        CreateThreadpoolWork, SubmitThreadpoolWork, CloseThreadpoolWork, FreeLibraryWhenCallbackReturns,
    ]
}

// ---- address waits (macOS 14.4+) ----

unsafe extern "C" {
    fn os_sync_wait_on_address(addr: *mut libc::c_void, value: u64, size: usize, flags: u32) -> i32;
    fn os_sync_wait_on_address_with_timeout(
        addr: *mut libc::c_void,
        value: u64,
        size: usize,
        flags: u32,
        clock: u32,
        timeout_ns: u64,
    ) -> i32;
    fn os_sync_wake_by_address_any(addr: *mut libc::c_void, size: usize, flags: u32) -> i32;
    fn os_sync_wake_by_address_all(addr: *mut libc::c_void, size: usize, flags: u32) -> i32;
}
const OS_CLOCK_MACH_ABSOLUTE_TIME: u32 = 32;

/// Waits while `*a == value`; `false` on timeout.
fn wait32(a: &AtomicU32, value: u32, timeout: Option<Duration>) -> bool {
    let p = a.as_ptr().cast();
    // SAFETY: waits on a live 4-byte atomic.
    let r = unsafe {
        match timeout {
            None => os_sync_wait_on_address(p, u64::from(value), 4, 0),
            Some(d) => os_sync_wait_on_address_with_timeout(
                p,
                u64::from(value),
                4,
                0,
                OS_CLOCK_MACH_ABSOLUTE_TIME,
                d.as_nanos().min(u64::MAX as u128) as u64,
            ),
        }
    };
    !(r < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ETIMEDOUT))
}

fn wake32(a: &AtomicU32, all: bool) {
    let p = a.as_ptr().cast();
    // SAFETY: wakes waiters on a live 4-byte atomic.
    unsafe {
        if all { os_sync_wake_by_address_all(p, 4, 0) } else { os_sync_wake_by_address_any(p, 4, 0) };
    }
}

/// A futex mutex in a 32-bit word: 0 free, 1 locked, 2 locked with waiters.
fn lock_word(w: &AtomicU32) {
    if w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok() {
        return;
    }
    while w.swap(2, Ordering::Acquire) != 0 {
        wait32(w, 2, None);
    }
}

fn try_lock_word(w: &AtomicU32) -> bool {
    w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok()
}

fn unlock_word(w: &AtomicU32) {
    if w.swap(0, Ordering::Release) == 2 {
        wake32(w, false);
    }
}

fn ms_timeout(ms: u32) -> Option<Duration> {
    (ms != u32::MAX).then(|| Duration::from_millis(u64::from(ms)))
}

// ---- critical sections, in place in the 40-byte CRITICAL_SECTION ----
// (+8 lock word, +12 recursion count, +16 owning thread)

fn cs_parts<'a>(cs: usize) -> (&'a AtomicU32, &'a AtomicU32, &'a AtomicU64) {
    // SAFETY: a caller's CRITICAL_SECTION, 8-aligned, live while in use.
    unsafe { (&*((cs + 8) as *const AtomicU32), &*((cs + 12) as *const AtomicU32), &*((cs + 16) as *const AtomicU64)) }
}

extern "win64" fn InitializeCriticalSection(cs: usize) {
    // SAFETY: the caller's 40-byte CRITICAL_SECTION.
    unsafe { std::ptr::write_bytes(cs as *mut u8, 0, 40) }
}

extern "win64" fn InitializeCriticalSectionAndSpinCount(cs: usize, _spin: u32) -> Bool {
    InitializeCriticalSection(cs);
    TRUE
}

extern "win64" fn InitializeCriticalSectionEx(cs: usize, _spin: u32, _flags: u32) -> Bool {
    InitializeCriticalSection(cs);
    TRUE
}

fn me() -> u64 {
    u64::from(thread::current_thread_id())
}

extern "win64" fn EnterCriticalSection(cs: usize) {
    let (word, rec, owner) = cs_parts(cs);
    if owner.load(Ordering::Relaxed) == me() {
        rec.fetch_add(1, Ordering::Relaxed);
        return;
    }
    lock_word(word);
    owner.store(me(), Ordering::Relaxed);
    rec.store(1, Ordering::Relaxed);
}

extern "win64" fn TryEnterCriticalSection(cs: usize) -> Bool {
    let (word, rec, owner) = cs_parts(cs);
    if owner.load(Ordering::Relaxed) == me() {
        rec.fetch_add(1, Ordering::Relaxed);
        return TRUE;
    }
    if !try_lock_word(word) {
        return FALSE;
    }
    owner.store(me(), Ordering::Relaxed);
    rec.store(1, Ordering::Relaxed);
    TRUE
}

extern "win64" fn LeaveCriticalSection(cs: usize) {
    let (word, rec, owner) = cs_parts(cs);
    if rec.fetch_sub(1, Ordering::Relaxed) == 1 {
        owner.store(0, Ordering::Relaxed);
        unlock_word(word);
    }
}

extern "win64" fn DeleteCriticalSection(_cs: usize) {}

// ---- SRW locks (exclusive) and condition variables, in their 8-byte words ----

fn word<'a>(p: usize) -> &'a AtomicU32 {
    // SAFETY: the caller's SRWLOCK / CONDITION_VARIABLE (8 bytes; we use the low 4).
    unsafe { &*(p as *const AtomicU32) }
}

extern "win64" fn InitializeSRWLock(l: usize) {
    word(l).store(0, Ordering::Relaxed);
}

extern "win64" fn AcquireSRWLockExclusive(l: usize) {
    lock_word(word(l));
}

extern "win64" fn TryAcquireSRWLockExclusive(l: usize) -> u8 {
    u8::from(try_lock_word(word(l)))
}

extern "win64" fn ReleaseSRWLockExclusive(l: usize) {
    unlock_word(word(l));
}

extern "win64" fn InitializeConditionVariable(cv: usize) {
    word(cv).store(0, Ordering::Relaxed);
}

const ERROR_TIMEOUT: u32 = 1460;

fn cv_wait(cv: usize, ms: u32, unlock: impl FnOnce(), relock: impl FnOnce()) -> Bool {
    let seq = word(cv).load(Ordering::Acquire);
    unlock();
    let woke = wait32(word(cv), seq, ms_timeout(ms));
    relock();
    if woke {
        TRUE
    } else {
        thread::set_last_error(ERROR_TIMEOUT);
        FALSE
    }
}

extern "win64" fn SleepConditionVariableSRW(cv: usize, l: usize, ms: u32, _flags: u32) -> Bool {
    cv_wait(cv, ms, || unlock_word(word(l)), || lock_word(word(l)))
}

extern "win64" fn SleepConditionVariableCS(cv: usize, cs: usize, ms: u32) -> Bool {
    cv_wait(cv, ms, || LeaveCriticalSection(cs), || EnterCriticalSection(cs))
}

extern "win64" fn WakeConditionVariable(cv: usize) {
    word(cv).fetch_add(1, Ordering::Release);
    wake32(word(cv), false);
}

extern "win64" fn WakeAllConditionVariable(cv: usize) {
    word(cv).fetch_add(1, Ordering::Release);
    wake32(word(cv), true);
}

/// INIT_ONCE: 0 not run, 1 running, 2 done.
extern "win64" fn InitOnceExecuteOnce(once: usize, f: usize, param: usize, ctx: *mut usize) -> Bool {
    let w = word(once);
    loop {
        match w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Acquire) {
            Ok(_) => {
                // SAFETY: the title's PINIT_ONCE_FN.
                let f: extern "win64" fn(usize, usize, *mut usize) -> Bool = unsafe { std::mem::transmute(f) };
                let ok = f(once, param, ctx);
                w.store(if ok != 0 { 2 } else { 0 }, Ordering::Release);
                wake32(w, true);
                return ok;
            }
            Err(2) => return TRUE,
            Err(s) => {
                wait32(w, s, None);
            }
        }
    }
}

// ---- waitable kernel objects ----

enum Obj {
    Event { manual: bool, signaled: bool },
    Semaphore { count: i32, max: i32 },
    Mutex { owner: u32, depth: u32 },
    Thread(ThreadState),
    /// Any other kind (files...): not waitable here.
    Other,
}

struct ThreadState {
    tid: u32,
    done: bool,
    code: u32,
    suspended: bool,
}

struct Table {
    next: Handle,
    handles: HashMap<Handle, usize>,
    objs: HashMap<usize, (Obj, usize)>, // object, reference count
    next_obj: usize,
}

static TABLE: std::sync::LazyLock<Mutex<Table>> = std::sync::LazyLock::new(|| {
    Mutex::new(Table { next: 0x1000, handles: HashMap::new(), objs: HashMap::new(), next_obj: 1 })
});
static CHANGED: Condvar = Condvar::new();

fn table() -> MutexGuard<'static, Table> {
    TABLE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A new handle for a new object.
fn create(o: Obj) -> Handle {
    let mut t = table();
    let id = t.next_obj;
    t.next_obj += 1;
    t.objs.insert(id, (o, 1));
    let h = t.next;
    t.next += 4;
    t.handles.insert(h, id);
    h
}

/// A handle space other host modules (files) share, so `CloseHandle` covers them.
pub fn new_other_handle() -> Handle {
    create(Obj::Other)
}

fn with<R>(h: Handle, f: impl FnOnce(&mut Obj) -> R) -> Option<R> {
    let mut t = table();
    let id = *t.handles.get(&h)?;
    let r = t.objs.get_mut(&id).map(|(o, _)| f(o));
    drop(t);
    CHANGED.notify_all();
    r
}

extern "win64" fn CreateEventA(_sa: usize, manual: Bool, initial: Bool, _name: usize) -> Handle {
    create(Obj::Event { manual: manual != 0, signaled: initial != 0 })
}

pub(crate) extern "win64" fn CreateEventW(sa: usize, manual: Bool, initial: Bool, name: usize) -> Handle {
    CreateEventA(sa, manual, initial, name)
}

pub(crate) extern "win64" fn SetEvent(h: Handle) -> Bool {
    with(h, |o| {
        if let Obj::Event { signaled, .. } = o {
            *signaled = true;
        }
    })
    .map_or(FALSE, |_| TRUE)
}

extern "win64" fn ResetEvent(h: Handle) -> Bool {
    with(h, |o| {
        if let Obj::Event { signaled, .. } = o {
            *signaled = false;
        }
    })
    .map_or(FALSE, |_| TRUE)
}

extern "win64" fn CreateMutexA(_sa: usize, owned: Bool, _name: usize) -> Handle {
    if owned != 0 {
        create(Obj::Mutex { owner: thread::current_thread_id(), depth: 1 })
    } else {
        create(Obj::Mutex { owner: 0, depth: 0 })
    }
}

extern "win64" fn ReleaseMutex(h: Handle) -> Bool {
    let me = thread::current_thread_id();
    with(h, |o| match o {
        Obj::Mutex { owner, depth } if *owner == me && *depth > 0 => {
            *depth -= 1;
            if *depth == 0 {
                *owner = 0;
            }
            TRUE
        }
        _ => FALSE,
    })
    .unwrap_or(FALSE)
}

extern "win64" fn CreateSemaphoreW(_sa: usize, initial: i32, max: i32, _name: usize) -> Handle {
    create(Obj::Semaphore { count: initial, max })
}

extern "win64" fn CreateSemaphoreExW(sa: usize, initial: i32, max: i32, name: usize, _f: u32, _a: u32) -> Handle {
    CreateSemaphoreW(sa, initial, max, name)
}

extern "win64" fn ReleaseSemaphore(h: Handle, n: i32, prev: *mut i32) -> Bool {
    with(h, |o| match o {
        Obj::Semaphore { count, max } if *count + n <= *max => {
            if !prev.is_null() {
                // SAFETY: the caller's optional out pointer.
                unsafe { prev.write_unaligned(*count) };
            }
            *count += n;
            TRUE
        }
        _ => FALSE,
    })
    .unwrap_or(FALSE)
}

const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;
const WAIT_FAILED: u32 = u32::MAX;

fn signaled(o: &Obj, me: u32) -> bool {
    match o {
        Obj::Event { signaled, .. } => *signaled,
        Obj::Semaphore { count, .. } => *count > 0,
        Obj::Mutex { owner, .. } => *owner == 0 || *owner == me,
        Obj::Thread(t) => t.done,
        Obj::Other => true,
    }
}

fn satisfy(o: &mut Obj, me: u32) {
    match o {
        Obj::Event { manual: false, signaled } => *signaled = false,
        Obj::Semaphore { count, .. } => *count -= 1,
        Obj::Mutex { owner, depth } => {
            *owner = me;
            *depth += 1;
        }
        _ => {}
    }
}

fn wait_many(hs: &[Handle], all: bool, ms: u32) -> u32 {
    let me = thread::current_thread_id();
    let deadline = ms_timeout(ms).map(|d| Instant::now() + d);
    let mut t = table();
    loop {
        let ids: Option<Vec<usize>> = hs.iter().map(|h| t.handles.get(h).copied()).collect();
        let Some(ids) = ids else {
            thread::set_last_error(6); // ERROR_INVALID_HANDLE
            return WAIT_FAILED;
        };
        let ready: Vec<bool> = ids.iter().map(|id| t.objs.get(id).is_some_and(|(o, _)| signaled(o, me))).collect();
        if all && ready.iter().all(|&r| r) {
            for id in &ids {
                if let Some((o, _)) = t.objs.get_mut(id) {
                    satisfy(o, me);
                }
            }
            return WAIT_OBJECT_0;
        }
        if !all && let Some(i) = ready.iter().position(|&r| r) {
            if let Some((o, _)) = t.objs.get_mut(&ids[i]) {
                satisfy(o, me);
            }
            return WAIT_OBJECT_0 + i as u32;
        }
        match deadline {
            None => t = CHANGED.wait(t).unwrap_or_else(|e| e.into_inner()),
            Some(d) => {
                let now = Instant::now();
                if now >= d {
                    return WAIT_TIMEOUT;
                }
                t = CHANGED.wait_timeout(t, d - now).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    }
}

extern "win64" fn WaitForSingleObject(h: Handle, ms: u32) -> u32 {
    wait_many(&[h], false, ms)
}

extern "win64" fn WaitForSingleObjectEx(h: Handle, ms: u32, _alertable: Bool) -> u32 {
    wait_many(&[h], false, ms)
}

extern "win64" fn WaitForMultipleObjects(n: u32, hs: *const Handle, all: Bool, ms: u32) -> u32 {
    // SAFETY: the caller's array of `n` handles.
    let hs = unsafe { std::slice::from_raw_parts(hs, n as usize) };
    wait_many(hs, all != 0, ms)
}

pub(crate) extern "win64" fn CloseHandle(h: Handle) -> Bool {
    if super::kernel_pseudo(h) {
        return TRUE;
    }
    let mut t = table();
    let Some(id) = t.handles.remove(&h) else {
        drop(t);
        return if super::files::close(h) { TRUE } else { FALSE };
    };
    if let Some((_, refs)) = t.objs.get_mut(&id) {
        *refs -= 1;
        if *refs == 0 {
            t.objs.remove(&id);
        }
    }
    drop(t);
    super::files::close(h);
    TRUE
}

/// Closes a handle (for other host modules).
pub fn close(h: Handle) {
    CloseHandle(h);
}

/// Signals an event handle (overlapped I/O completion).
pub fn signal_event(h: Handle) {
    SetEvent(h);
}

// ---- for host code outside the title's calls (D3DMetal's event host) ----

/// A new event.
pub fn create_event(manual: bool, initial: bool) -> Handle {
    create(Obj::Event { manual, signaled: initial })
}

/// Unsignals an event.
pub fn reset_event(h: Handle) {
    ResetEvent(h);
}

/// A new semaphore.
pub fn create_semaphore(initial: i32, max: i32) -> Handle {
    create(Obj::Semaphore { count: initial, max: max.max(1) })
}

/// Releases a semaphore `n` times.
pub fn release_semaphore(h: Handle, n: i32) -> bool {
    ReleaseSemaphore(h, n, std::ptr::null_mut()) != 0
}

/// Waits for one object, as `WaitForSingleObject`.
pub fn wait(h: Handle, ms: u32) -> u32 {
    wait_many(&[h], false, ms)
}

/// A second handle to the object behind `h`, as `DuplicateHandle` (0 if `h` is not one).
pub fn duplicate(h: Handle) -> Handle {
    let mut t = table();
    let Some(&id) = t.handles.get(&h) else { return 0 };
    if let Some((_, refs)) = t.objs.get_mut(&id) {
        *refs += 1;
    }
    let d = t.next;
    t.next += 4;
    t.handles.insert(d, id);
    d
}

// ---- time slices ----

extern "win64" fn Sleep(ms: u32) {
    if ms == 0 {
        std::thread::yield_now();
    } else {
        std::thread::sleep(Duration::from_millis(u64::from(ms)));
    }
}

extern "win64" fn SwitchToThread() -> Bool {
    std::thread::yield_now();
    TRUE
}

// ---- threads ----

struct Start {
    handle: Handle,
    start: usize,
    param: usize,
}

thread_local! {
    static CURRENT: std::cell::Cell<Handle> = const { std::cell::Cell::new(0) };
}

extern "C" fn thread_main(arg: *mut libc::c_void) -> *mut libc::c_void {
    // SAFETY: the Box made by `spawn`.
    let s = unsafe { Box::from_raw(arg.cast::<Start>()) };
    thread::enter();
    CURRENT.with(|c| c.set(s.handle));
    // Held here until ResumeThread when created suspended.
    let mut t = table();
    loop {
        let id = t.handles.get(&s.handle).copied();
        let suspended = id.and_then(|id| t.objs.get(&id)).is_some_and(|(o, _)| matches!(o, Obj::Thread(ts) if ts.suspended));
        if !suspended {
            break;
        }
        t = CHANGED.wait(t).unwrap_or_else(|e| e.into_inner());
    }
    drop(t);
    // SAFETY: the title's LPTHREAD_START_ROUTINE.
    let f: extern "win64" fn(usize) -> u32 = unsafe { std::mem::transmute(s.start) };
    let code = f(s.param);
    finish(s.handle, code);
    std::ptr::null_mut()
}

fn finish(h: Handle, code: u32) {
    with(h, |o| {
        if let Obj::Thread(t) = o {
            t.done = true;
            t.code = code;
        }
    });
}

/// Starts a title thread at `start(param)` (win64), with its own TEB. Returns its handle and id.
pub fn spawn(start: usize, param: usize, stack: usize, suspended: bool) -> (Handle, u32) {
    let h = create(Obj::Thread(ThreadState { tid: 0, done: false, code: 259, suspended }));
    // A second reference, held by the running thread.
    {
        let mut t = table();
        if let Some(id) = t.handles.get(&h).copied()
            && let Some((_, refs)) = t.objs.get_mut(&id)
        {
            *refs += 1;
        }
    }
    let arg = Box::into_raw(Box::new(Start { handle: h, start, param }));
    let mut pt: libc::pthread_t = 0 as libc::pthread_t;
    // SAFETY: plain pthread creation with a stack size.
    unsafe {
        let mut attr: libc::pthread_attr_t = std::mem::zeroed();
        libc::pthread_attr_init(&mut attr);
        libc::pthread_attr_setstacksize(&mut attr, stack.max(8 << 20));
        libc::pthread_create(&mut pt, &attr, thread_main, arg.cast());
        libc::pthread_attr_destroy(&mut attr);
    }
    let mut tid = 0u64;
    // SAFETY: the new thread's id.
    unsafe { libc::pthread_threadid_np(pt, &mut tid) };
    with(h, |o| {
        if let Obj::Thread(t) = o {
            t.tid = tid as u32;
        }
    });
    (h, tid as u32)
}

/// Ends the calling title thread (`_endthreadex`).
pub fn exit_current(code: u32) -> ! {
    finish(CURRENT.with(std::cell::Cell::get), code);
    // SAFETY: the thread was made by pthread_create in `spawn`; only title frames lie above.
    unsafe { libc::pthread_exit(std::ptr::null_mut()) }
}

extern "win64" fn CreateThread(_sa: usize, stack: usize, start: usize, param: usize, flags: u32, tid: *mut u32) -> Handle {
    const CREATE_SUSPENDED: u32 = 4;
    let (h, id) = spawn(start, param, stack, flags & CREATE_SUSPENDED != 0);
    if !tid.is_null() {
        // SAFETY: the caller's optional id out pointer.
        unsafe { tid.write_unaligned(id) };
    }
    h
}

extern "win64" fn ResumeThread(h: Handle) -> u32 {
    with(h, |o| match o {
        Obj::Thread(t) if t.suspended => {
            t.suspended = false;
            1
        }
        _ => 0,
    })
    .unwrap_or(u32::MAX)
}

extern "win64" fn SuspendThread(_h: Handle) -> u32 {
    0
}

extern "win64" fn OpenThread(_access: u32, _inherit: Bool, tid: u32) -> Handle {
    let mut t = table();
    let found = t.objs.iter().find_map(|(id, (o, _))| matches!(o, Obj::Thread(ts) if ts.tid == tid).then_some(*id));
    let Some(id) = found else { return 0 };
    if let Some((_, refs)) = t.objs.get_mut(&id) {
        *refs += 1;
    }
    let h = t.next;
    t.next += 4;
    t.handles.insert(h, id);
    h
}

extern "win64" fn GetExitCodeThread(h: Handle, code: *mut u32) -> Bool {
    with(h, |o| match o {
        Obj::Thread(t) => {
            // SAFETY: the caller's out pointer.
            unsafe { code.write_unaligned(t.code) };
            TRUE
        }
        _ => FALSE,
    })
    .unwrap_or(FALSE)
}

thread_local! {
    static THREAD_PRIORITY: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

/// Maps a Win32 thread priority (`THREAD_PRIORITY_*`) to the matching macOS Apple Silicon
/// QoS class so frame/translator threads land on P-cores (`USER_INTERACTIVE`) and
/// background compilers/cache threads land on E-cores (`UTILITY` / `BACKGROUND`).
fn win32_priority_to_qos(p: i32) -> libc::qos_class_t {
    if p >= 1 {
        libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE
    } else if p == 0 {
        libc::qos_class_t::QOS_CLASS_USER_INITIATED
    } else if p == -1 {
        libc::qos_class_t::QOS_CLASS_UTILITY
    } else {
        libc::qos_class_t::QOS_CLASS_BACKGROUND
    }
}

extern "win64" fn GetThreadPriority(h: Handle) -> i32 {
    if h == super::kernel::CURRENT_THREAD {
        THREAD_PRIORITY.with(|c| c.get())
    } else {
        0
    }
}

extern "win64" fn SetThreadPriority(h: Handle, p: i32) -> Bool {
    if h == super::kernel::CURRENT_THREAD {
        let qos = win32_priority_to_qos(p);
        // SAFETY: sets QoS class on the calling pthread; 0 relative priority is always valid.
        let r = unsafe { libc::pthread_set_qos_class_self_np(qos, 0) };
        if r == 0 {
            THREAD_PRIORITY.with(|c| c.set(p));
        }
    }
    TRUE
}

extern "win64" fn GetThreadGroupAffinity(_h: Handle, out: *mut u8) -> Bool {
    let n = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(8);
    // SAFETY: the caller's 16-byte GROUP_AFFINITY.
    unsafe {
        std::ptr::write_bytes(out, 0, 16);
        (out as *mut u64).write_unaligned(if n >= 64 { u64::MAX } else { (1u64 << n) - 1 });
    }
    TRUE
}

extern "win64" fn SetThreadGroupAffinity(_h: Handle, _new: usize, old: *mut u8) -> Bool {
    if !old.is_null() {
        GetThreadGroupAffinity(0, old);
    }
    TRUE
}

// ---- thread pool work: each submission runs on a title thread of its own ----

struct Work {
    callback: usize,
    context: usize,
}

extern "win64" fn CreateThreadpoolWork(callback: usize, context: usize, _env: usize) -> usize {
    Box::into_raw(Box::new(Work { callback, context })) as usize
}

extern "win64" fn work_trampoline(work: usize) -> u32 {
    // SAFETY: a Work made by CreateThreadpoolWork, alive until CloseThreadpoolWork.
    let w = unsafe { &*(work as *const Work) };
    // SAFETY: the title's PTP_WORK_CALLBACK(instance, context, work).
    let f: extern "win64" fn(usize, usize, usize) = unsafe { std::mem::transmute(w.callback) };
    f(0, w.context, work);
    0
}

extern "win64" fn SubmitThreadpoolWork(work: usize) {
    let (h, _) = spawn(work_trampoline as *const () as usize, work, 0, false);
    CloseHandle(h);
}

extern "win64" fn CloseThreadpoolWork(_work: usize) {}

extern "win64" fn FreeLibraryWhenCallbackReturns(_inst: usize, _module: usize) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_thread_priority_updates_macos_qos_class() {
        let cur = super::super::kernel::CURRENT_THREAD;
        assert_eq!(SetThreadPriority(cur, 1), TRUE);
        assert_eq!(GetThreadPriority(cur), 1);
        let mut qos = libc::qos_class_t::QOS_CLASS_UNSPECIFIED;
        let mut rel = 0i32;
        // SAFETY: valid pthread handle and out pointers.
        let rc = unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut qos, &mut rel) };
        assert_eq!(rc, 0);
        assert_eq!(qos as u32, libc::qos_class_t::QOS_CLASS_USER_INTERACTIVE as u32);

        assert_eq!(SetThreadPriority(cur, -1), TRUE);
        assert_eq!(GetThreadPriority(cur), -1);
        // SAFETY: valid pthread handle and out pointers.
        let rc = unsafe { libc::pthread_get_qos_class_np(libc::pthread_self(), &mut qos, &mut rel) };
        assert_eq!(rc, 0);
        assert_eq!(qos as u32, libc::qos_class_t::QOS_CLASS_UTILITY as u32);

        // Restore normal QoS for the test runner thread.
        assert_eq!(SetThreadPriority(cur, 0), TRUE);
        assert_eq!(GetThreadPriority(cur), 0);
    }
}
