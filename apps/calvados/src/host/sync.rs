//! Synchronisation and threads: critical sections, SRW locks, condition
//! variables and init-once on macOS address waits; events, semaphores,
//! mutexes and threads as waitable handles; thread creation with a TEB.
#![allow(non_snake_case)]

use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock};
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
/// Spins briefly in user space before dropping into `os_sync_wait_on_address` so
/// short RAGE critical sections avoid Rosetta-to-kernel transitions.
fn lock_word(w: &AtomicU32) {
    if w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok() {
        return;
    }
    for _ in 0..32 {
        std::hint::spin_loop();
        if w.load(Ordering::Relaxed) == 0
            && w.compare_exchange(0, 1, Ordering::Acquire, Ordering::Relaxed).is_ok()
        {
            return;
        }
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
    priority: AtomicI32,
}

/// Each waitable handle owns its own mutex and condvar so `WaitForSingleObject` /
/// `SetEvent` / `ReleaseSemaphore` never contend on a global lock or cause a
/// process-wide `notify_all()` thundering herd across GTA VI's 30+ threads.
struct SyncObj {
    state: Mutex<Obj>,
    cv: Condvar,
    waiters: AtomicU32,
}

impl SyncObj {
    fn new(obj: Obj) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(obj),
            cv: Condvar::new(),
            waiters: AtomicU32::new(0),
        })
    }

    #[inline]
    fn notify(&self, all: bool) {
        // SeqCst fence pairs with `waiters.fetch_add(1, SeqCst)` / `MULTI_WAITERS.fetch_add(1, SeqCst)`.
        if self.waiters.load(Ordering::SeqCst) > 0 {
            if all {
                self.cv.notify_all();
            } else {
                self.cv.notify_one();
            }
        }
        notify_multi();
    }
}

/// Side channel woken only while at least one `WaitForMultipleObjects` call is active.
static MULTI_WAITERS: AtomicU32 = AtomicU32::new(0);
static MULTI_EPOCH: Mutex<u64> = Mutex::new(0);
static MULTI_CV: Condvar = Condvar::new();

#[inline]
fn notify_multi() {
    if MULTI_WAITERS.load(Ordering::SeqCst) > 0 {
        let mut epoch = MULTI_EPOCH.lock().unwrap_or_else(|e| e.into_inner());
        *epoch = epoch.wrapping_add(1);
        MULTI_CV.notify_all();
    }
}

struct WaiterGuard<'a>(&'a AtomicU32);
impl Drop for WaiterGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

const HANDLE_BASE: Handle = 0x1000;

struct HandleTable {
    slots: Vec<Option<Arc<SyncObj>>>,
    free: Vec<usize>,
}

static HANDLES: std::sync::LazyLock<RwLock<HandleTable>> = std::sync::LazyLock::new(|| {
    RwLock::new(HandleTable { slots: Vec::with_capacity(1024), free: Vec::new() })
});

#[inline]
fn handle_slot(h: Handle) -> Option<usize> {
    let off = h.checked_sub(HANDLE_BASE)?;
    if off & 3 != 0 {
        return None;
    }
    Some(off >> 2)
}

#[inline]
fn lookup(h: Handle) -> Option<Arc<SyncObj>> {
    let slot = handle_slot(h)?;
    let table = HANDLES.read().unwrap_or_else(|e| e.into_inner());
    table.slots.get(slot).and_then(|o| o.as_ref().cloned())
}

fn insert_obj(obj: Arc<SyncObj>) -> Handle {
    let mut table = HANDLES.write().unwrap_or_else(|e| e.into_inner());
    let slot = if let Some(idx) = table.free.pop() {
        table.slots[idx] = Some(obj);
        idx
    } else {
        let idx = table.slots.len();
        table.slots.push(Some(obj));
        idx
    };
    HANDLE_BASE + (slot << 2)
}

/// A new handle for a new object.
fn create(o: Obj) -> Handle {
    insert_obj(SyncObj::new(o))
}

/// A handle space other host modules (files) share, so `CloseHandle` covers them.
pub fn new_other_handle() -> Handle {
    create(Obj::Other)
}

extern "win64" fn CreateEventA(_sa: usize, manual: Bool, initial: Bool, _name: usize) -> Handle {
    create(Obj::Event { manual: manual != 0, signaled: initial != 0 })
}

pub(crate) extern "win64" fn CreateEventW(sa: usize, manual: Bool, initial: Bool, name: usize) -> Handle {
    CreateEventA(sa, manual, initial, name)
}

pub(crate) extern "win64" fn SetEvent(h: Handle) -> Bool {
    let Some(obj) = lookup(h) else { return FALSE };
    let wake_all = {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Obj::Event { manual, signaled } = &mut *g {
            *signaled = true;
            Some(*manual)
        } else {
            None
        }
    };
    if let Some(manual) = wake_all {
        obj.notify(manual);
    }
    TRUE
}

extern "win64" fn ResetEvent(h: Handle) -> Bool {
    let Some(obj) = lookup(h) else { return FALSE };
    let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
    if let Obj::Event { signaled, .. } = &mut *g {
        *signaled = false;
    }
    TRUE
}

extern "win64" fn CreateMutexA(_sa: usize, owned: Bool, _name: usize) -> Handle {
    if owned != 0 {
        create(Obj::Mutex { owner: thread::current_thread_id(), depth: 1 })
    } else {
        create(Obj::Mutex { owner: 0, depth: 0 })
    }
}

extern "win64" fn ReleaseMutex(h: Handle) -> Bool {
    let Some(obj) = lookup(h) else { return FALSE };
    let me = thread::current_thread_id();
    let (ok, freed) = {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *g {
            Obj::Mutex { owner, depth } if *owner == me && *depth > 0 => {
                *depth -= 1;
                let freed = *depth == 0;
                if freed {
                    *owner = 0;
                }
                (true, freed)
            }
            _ => (false, false),
        }
    };
    if freed {
        obj.notify(false);
    }
    if ok { TRUE } else { FALSE }
}

extern "win64" fn CreateSemaphoreW(_sa: usize, initial: i32, max: i32, _name: usize) -> Handle {
    create(Obj::Semaphore { count: initial, max })
}

extern "win64" fn CreateSemaphoreExW(sa: usize, initial: i32, max: i32, name: usize, _f: u32, _a: u32) -> Handle {
    CreateSemaphoreW(sa, initial, max, name)
}

extern "win64" fn ReleaseSemaphore(h: Handle, n: i32, prev: *mut i32) -> Bool {
    let Some(obj) = lookup(h) else { return FALSE };
    let ok = {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *g {
            Obj::Semaphore { count, max } if n >= 0 && count.checked_add(n).is_some_and(|v| v <= *max) => {
                if !prev.is_null() {
                    // SAFETY: the caller's optional out pointer.
                    unsafe { prev.write_unaligned(*count) };
                }
                *count += n;
                true
            }
            _ => false,
        }
    };
    if ok && n > 0 {
        obj.notify(n > 1);
    }
    if ok { TRUE } else { FALSE }
}

const WAIT_OBJECT_0: u32 = 0;
const WAIT_TIMEOUT: u32 = 0x102;
const WAIT_FAILED: u32 = u32::MAX;

#[inline]
fn signaled(o: &Obj, me: u32) -> bool {
    match o {
        Obj::Event { signaled, .. } => *signaled,
        Obj::Semaphore { count, .. } => *count > 0,
        Obj::Mutex { owner, .. } => *owner == 0 || *owner == me,
        Obj::Thread(t) => t.done,
        Obj::Other => true,
    }
}

#[inline]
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

fn wait_one(h: Handle, ms: u32) -> u32 {
    let Some(obj) = lookup(h) else {
        thread::set_last_error(6); // ERROR_INVALID_HANDLE
        return WAIT_FAILED;
    };
    let me = thread::current_thread_id();
    let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
    if signaled(&g, me) {
        satisfy(&mut g, me);
        return WAIT_OBJECT_0;
    }
    if ms == 0 {
        return WAIT_TIMEOUT;
    }
    let deadline = ms_timeout(ms).map(|d| Instant::now() + d);
    obj.waiters.fetch_add(1, Ordering::SeqCst);
    let _guard = WaiterGuard(&obj.waiters);
    loop {
        if signaled(&g, me) {
            satisfy(&mut g, me);
            return WAIT_OBJECT_0;
        }
        match deadline {
            None => g = obj.cv.wait(g).unwrap_or_else(|e| e.into_inner()),
            Some(d) => {
                let now = Instant::now();
                if now >= d {
                    return WAIT_TIMEOUT;
                }
                g = obj.cv.wait_timeout(g, d - now).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    }
}

fn wait_many(hs: &[Handle], all: bool, ms: u32) -> u32 {
    if hs.is_empty() {
        thread::set_last_error(87); // ERROR_INVALID_PARAMETER
        return WAIT_FAILED;
    }
    if hs.len() == 1 {
        return wait_one(hs[0], ms);
    }
    // Resolve every handle once under a single shared read lock.
    let objs: Vec<Arc<SyncObj>> = {
        let table = HANDLES.read().unwrap_or_else(|e| e.into_inner());
        let mut v = Vec::with_capacity(hs.len());
        for &h in hs {
            let Some(slot) = handle_slot(h) else {
                thread::set_last_error(6);
                return WAIT_FAILED;
            };
            let Some(obj) = table.slots.get(slot).and_then(|o| o.as_ref().cloned()) else {
                thread::set_last_error(6);
                return WAIT_FAILED;
            };
            v.push(obj);
        }
        v
    };
    let me = thread::current_thread_id();
    let deadline = ms_timeout(ms).map(|d| Instant::now() + d);

    // Deterministic address order for locking all objects together without deadlock.
    let order: Vec<usize> = if all {
        let mut idx: Vec<usize> = (0..objs.len()).collect();
        idx.sort_by_key(|&i| Arc::as_ptr(&objs[i]) as usize);
        idx
    } else {
        Vec::new()
    };

    let try_acquire = || -> Option<u32> {
        if !all {
            for (i, obj) in objs.iter().enumerate() {
                let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
                if signaled(&g, me) {
                    satisfy(&mut g, me);
                    return Some(WAIT_OBJECT_0 + i as u32);
                }
            }
            None
        } else {
            // Lock unique objects in ascending pointer order.
            let mut unique: Vec<&SyncObj> = Vec::with_capacity(order.len());
            for &i in &order {
                let ptr = Arc::as_ptr(&objs[i]);
                if unique.last().is_none_or(|last| (*last as *const SyncObj) != ptr) {
                    unique.push(&objs[i]);
                }
            }
            let mut guards: Vec<std::sync::MutexGuard<'_, Obj>> = Vec::with_capacity(unique.len());
            for obj in &unique {
                guards.push(obj.state.lock().unwrap_or_else(|e| e.into_inner()));
            }
            if guards.iter().all(|g| signaled(g, me)) {
                for g in &mut guards {
                    satisfy(g, me);
                }
                Some(WAIT_OBJECT_0)
            } else {
                None
            }
        }
    };

    if let Some(res) = try_acquire() {
        return res;
    }
    if ms == 0 {
        return WAIT_TIMEOUT;
    }

    MULTI_WAITERS.fetch_add(1, Ordering::SeqCst);
    let _guard = WaiterGuard(&MULTI_WAITERS);
    loop {
        let epoch = *MULTI_EPOCH.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(res) = try_acquire() {
            return res;
        }
        let g = MULTI_EPOCH.lock().unwrap_or_else(|e| e.into_inner());
        if *g != epoch {
            continue;
        }
        match deadline {
            None => {
                drop(MULTI_CV.wait(g).unwrap_or_else(|e| e.into_inner()));
            }
            Some(d) => {
                let now = Instant::now();
                if now >= d {
                    return WAIT_TIMEOUT;
                }
                drop(MULTI_CV.wait_timeout(g, d - now).unwrap_or_else(|e| e.into_inner()));
            }
        }
    }
}

extern "win64" fn WaitForSingleObject(h: Handle, ms: u32) -> u32 {
    wait_one(h, ms)
}

extern "win64" fn WaitForSingleObjectEx(h: Handle, ms: u32, _alertable: Bool) -> u32 {
    wait_one(h, ms)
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
    let removed = if let Some(slot) = handle_slot(h) {
        let mut table = HANDLES.write().unwrap_or_else(|e| e.into_inner());
        if slot < table.slots.len() && table.slots[slot].is_some() {
            table.slots[slot] = None;
            table.free.push(slot);
            true
        } else {
            false
        }
    } else {
        false
    };
    if !removed {
        return if super::files::close(h) { TRUE } else { FALSE };
    }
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
    wait_one(h, ms)
}

/// A second handle to the object behind `h`, as `DuplicateHandle` (0 if `h` is not one).
pub fn duplicate(h: Handle) -> Handle {
    let Some(obj) = lookup(h) else { return 0 };
    insert_obj(obj)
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
    obj: Arc<SyncObj>,
    start: usize,
    param: usize,
}

thread_local! {
    static CURRENT_OBJ: std::cell::RefCell<Option<Arc<SyncObj>>> = const { std::cell::RefCell::new(None) };
}

extern "C" fn thread_main(arg: *mut libc::c_void) -> *mut libc::c_void {
    // SAFETY: the Box made by `spawn`.
    let s = unsafe { Box::from_raw(arg.cast::<Start>()) };
    thread::enter();
    CURRENT_OBJ.with(|c| *c.borrow_mut() = Some(s.obj.clone()));
    // Held here until ResumeThread when created suspended.
    let initial_prio = {
        let mut g = s.obj.state.lock().unwrap_or_else(|e| e.into_inner());
        s.obj.waiters.fetch_add(1, Ordering::SeqCst);
        let _guard = WaiterGuard(&s.obj.waiters);
        loop {
            match &*g {
                Obj::Thread(ts) if ts.suspended => {
                    g = s.obj.cv.wait(g).unwrap_or_else(|e| e.into_inner());
                }
                Obj::Thread(ts) => break ts.priority.load(Ordering::Relaxed),
                _ => break 0,
            }
        }
    };
    if initial_prio != 0 {
        apply_self_priority(initial_prio);
    }
    // SAFETY: the title's LPTHREAD_START_ROUTINE.
    let f: extern "win64" fn(usize) -> u32 = unsafe { std::mem::transmute(s.start) };
    let code = f(s.param);
    finish_obj(&s.obj, code);
    CURRENT_OBJ.with(|c| *c.borrow_mut() = None);
    std::ptr::null_mut()
}

fn finish_obj(obj: &SyncObj, code: u32) {
    {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Obj::Thread(t) = &mut *g {
            t.done = true;
            t.code = code;
        }
    }
    obj.notify(true);
}

/// Starts a title thread at `start(param)` (win64), with its own TEB. Returns its handle and id.
pub fn spawn(start: usize, param: usize, stack: usize, suspended: bool) -> (Handle, u32) {
    let obj = SyncObj::new(Obj::Thread(ThreadState {
        tid: 0,
        done: false,
        code: 259,
        suspended,
        priority: AtomicI32::new(0),
    }));
    let h = insert_obj(obj.clone());
    let arg = Box::into_raw(Box::new(Start { obj: obj.clone(), start, param }));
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
    {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Obj::Thread(t) = &mut *g {
            t.tid = tid as u32;
        }
    }
    (h, tid as u32)
}

/// Ends the calling title thread (`_endthreadex`).
pub fn exit_current(code: u32) -> ! {
    let obj = CURRENT_OBJ.with(|c| c.borrow_mut().take());
    if let Some(obj) = obj {
        finish_obj(&obj, code);
    }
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
    let Some(obj) = lookup(h) else { return u32::MAX };
    let resumed = {
        let mut g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        match &mut *g {
            Obj::Thread(t) if t.suspended => {
                t.suspended = false;
                true
            }
            _ => false,
        }
    };
    if resumed {
        obj.notify(true);
        1
    } else {
        0
    }
}

extern "win64" fn SuspendThread(_h: Handle) -> u32 {
    0
}

extern "win64" fn OpenThread(_access: u32, _inherit: Bool, tid: u32) -> Handle {
    let found = {
        let table = HANDLES.read().unwrap_or_else(|e| e.into_inner());
        table.slots.iter().flatten().find_map(|obj| {
            let g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
            matches!(&*g, Obj::Thread(ts) if ts.tid == tid).then(|| obj.clone())
        })
    };
    let Some(obj) = found else { return 0 };
    insert_obj(obj)
}

extern "win64" fn GetExitCodeThread(h: Handle, code: *mut u32) -> Bool {
    let Some(obj) = lookup(h) else { return FALSE };
    let g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
    match &*g {
        Obj::Thread(t) => {
            // SAFETY: the caller's out pointer.
            unsafe { code.write_unaligned(t.code) };
            TRUE
        }
        _ => FALSE,
    }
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

fn apply_self_priority(p: i32) {
    let qos = win32_priority_to_qos(p);
    // SAFETY: sets QoS class on the calling pthread; 0 relative priority is always valid.
    let r = unsafe { libc::pthread_set_qos_class_self_np(qos, 0) };
    if r == 0 {
        THREAD_PRIORITY.with(|c| c.set(p));
    }
}

extern "win64" fn GetThreadPriority(h: Handle) -> i32 {
    if h == super::kernel::CURRENT_THREAD {
        return THREAD_PRIORITY.with(|c| c.get());
    }
    if let Some(obj) = lookup(h) {
        let g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Obj::Thread(ts) = &*g {
            return ts.priority.load(Ordering::Relaxed);
        }
    }
    0
}

extern "win64" fn SetThreadPriority(h: Handle, p: i32) -> Bool {
    if h == super::kernel::CURRENT_THREAD {
        apply_self_priority(p);
        return TRUE;
    }
    // Store priority on target thread so threads created suspended (CreateThread ->
    // SetThreadPriority -> ResumeThread, RAGE's standard worker launch pattern) immediately
    // apply their intended Apple Silicon P-core / E-core QoS class on start.
    if let Some(obj) = lookup(h) {
        let g = obj.state.lock().unwrap_or_else(|e| e.into_inner());
        if let Obj::Thread(ts) = &*g {
            ts.priority.store(p, Ordering::Relaxed);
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

    #[test]
    fn per_object_events_semaphores_and_wait_multiple_work_under_concurrency() {
        // Auto-reset event + duplicate handle.
        let ev = create_event(false, false);
        let ev_dup = duplicate(ev);
        assert_ne!(ev_dup, 0);
        assert_eq!(WaitForSingleObject(ev, 0), WAIT_TIMEOUT);
        assert_eq!(SetEvent(ev_dup), TRUE);
        assert_eq!(WaitForSingleObject(ev, 50), WAIT_OBJECT_0);
        assert_eq!(WaitForSingleObject(ev, 0), WAIT_TIMEOUT); // auto-reset consumed

        // Multi-threaded semaphore stress (8 consumers, 64 releases).
        let sem = create_semaphore(0, 64);
        let done = std::sync::Arc::new(AtomicU32::new(0));
        let mut threads = Vec::new();
        for _ in 0..8 {
            let done_c = done.clone();
            threads.push(std::thread::spawn(move || {
                for _ in 0..8 {
                    assert_eq!(WaitForSingleObject(sem, 2000), WAIT_OBJECT_0);
                    done_c.fetch_add(1, Ordering::Relaxed);
                }
            }));
        }
        for _ in 0..64 {
            assert!(release_semaphore(sem, 1));
        }
        for th in threads {
            th.join().unwrap();
        }
        assert_eq!(done.load(Ordering::Relaxed), 64);

        // WaitForMultipleObjects (wait_any and wait_all).
        let e1 = create_event(true, false);
        let e2 = create_event(true, false);
        let hs = [e1, e2];
        assert_eq!(wait_many(&hs, false, 0), WAIT_TIMEOUT);
        let t1 = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            SetEvent(e2);
        });
        assert_eq!(wait_many(&hs, false, 1000), WAIT_OBJECT_0 + 1);
        t1.join().unwrap();

        let t2 = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(10));
            SetEvent(e1);
        });
        assert_eq!(wait_many(&hs, true, 1000), WAIT_OBJECT_0);
        t2.join().unwrap();

        CloseHandle(ev);
        CloseHandle(ev_dup);
        CloseHandle(sem);
        CloseHandle(e1);
        CloseHandle(e2);
    }
}

/// Signals `h` as `SignalObjectAndWait` does: an event set, else a semaphore released by one,
/// else a mutex released.
pub(crate) fn signal_any(h: Handle) -> Bool {
    if SetEvent(h) != FALSE {
        return TRUE;
    }
    if ReleaseSemaphore(h, 1, std::ptr::null_mut()) != FALSE {
        return TRUE;
    }
    ReleaseMutex(h)
}

/// `WaitForSingleObject` for other host modules.
pub(crate) fn wait_one_handle(h: Handle, ms: u32) -> u32 {
    wait_one(h, ms)
}
