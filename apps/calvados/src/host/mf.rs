//! Media Foundation (`MFPlat.DLL` and `MFReadWrite.dll`):
//! `MFStartup`, `MFShutdown`, `MFGetSystemTime`, `MFCreateAttributes`,
//! `MFCreateMediaType`, `MFCreateSourceResolver`, and
//! `MFCreateSourceReaderFromMediaSource`.
//!
//! `IMFAttributes` and `IMFMediaType` are real COM property bags supporting all
//! seven Media Foundation attribute types (`UINT32`, `UINT64`, `DOUBLE`, `GUID`,
//! `STRING`, `BLOB`, `IUnknown`). `IMFSourceResolver` enforces the local-file-only
//! sandbox rule (mirroring `crates/larp-hle/src/modules/media.rs`) and maps Xbox
//! drive paths through `host::host_path`.
#![allow(non_snake_case)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::Instant;

use super::{Handle, host_path, wstr};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![
        MFStartup,
        MFShutdown,
        MFGetSystemTime,
        MFCreateAttributes,
        MFCreateMediaType,
        MFCreateSourceResolver,
        MFCreateSourceReaderFromMediaSource,
    ]
}

type HRESULT = i32;
type Guid = [u8; 16];

const S_OK: HRESULT = 0;
const S_FALSE: HRESULT = 1;
const E_NOTIMPL: HRESULT = 0x8000_4001_u32 as i32;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
const ERROR_INSUFFICIENT_BUFFER_HR: HRESULT = 0x8007_007A_u32 as i32;
const ERROR_FILE_NOT_FOUND_HR: HRESULT = 0x8007_0002_u32 as i32;

const MF_E_INVALIDSTREAMNUMBER: HRESULT = 0xC00D_36B3_u32 as i32;
const MF_E_NO_MORE_TYPES: HRESULT = 0xC00D_36B9_u32 as i32;
const MF_E_INVALIDTYPE: HRESULT = 0xC00D_36BD_u32 as i32;
const MF_E_UNSUPPORTED_SCHEME: HRESULT = 0xC00D_36C3_u32 as i32;
const MF_E_ATTRIBUTENOTFOUND: HRESULT = 0xC00D_36E6_u32 as i32;

const MF_OBJECT_MEDIASOURCE: u32 = 0;
const MF_SOURCE_READERF_ENDOFSTREAM: u32 = 0x2;
const MF_SOURCE_READER_ALL_STREAMS: u32 = 0xFFFF_FFFE;
const MF_SOURCE_READER_FIRST_AUDIO_STREAM: u32 = 0xFFFF_FFFD;
const MF_SOURCE_READER_FIRST_VIDEO_STREAM: u32 = 0xFFFF_FFFC;

const MF_MEDIATYPE_EQUAL_MAJOR_TYPES: u32 = 0x1;
const MF_MEDIATYPE_EQUAL_FORMAT_TYPES: u32 = 0x2;
const MF_MEDIATYPE_EQUAL_FORMAT_DATA: u32 = 0x4;

// MF_ATTRIBUTE_TYPE / VARTYPE values
const VT_R8: u16 = 5;
const VT_UNKNOWN: u16 = 13;
const VT_UI4: u16 = 19;
const VT_UI8: u16 = 21;
const VT_LPWSTR: u16 = 31;
const VT_CLSID: u16 = 72;
const VT_VECTOR_UI1: u16 = 0x1011;

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

const IID_IUNKNOWN: Guid = guid(0x0000_0000, 0x0000, 0x0000, [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46]);
const IID_IMF_ATTRIBUTES: Guid =
    guid(0x2CD2_D921, 0xC447, 0x44A7, [0xA1, 0x3C, 0x4A, 0xDA, 0xBF, 0xC2, 0x47, 0xE3]);
const IID_IMF_MEDIA_TYPE: Guid =
    guid(0x44AE_0FA8, 0xEA31, 0x4109, [0x8D, 0x2E, 0x4C, 0xAE, 0x49, 0x97, 0xC5, 0x55]);
const IID_IMF_SOURCE_RESOLVER: Guid =
    guid(0xFBE5_A32D, 0xA497, 0x4B61, [0xBB, 0x85, 0x97, 0xB1, 0xA8, 0x48, 0xA6, 0xE3]);
const IID_IMF_MEDIA_SOURCE: Guid =
    guid(0x279A_808D, 0xAEC7, 0x40C8, [0x9C, 0x6B, 0xA6, 0xB4, 0x92, 0xC7, 0x8A, 0x66]);
const IID_IMF_SOURCE_READER: Guid =
    guid(0x70AE_66F2, 0xC809, 0x4E4F, [0x89, 0x15, 0xBD, 0xCB, 0x40, 0x6B, 0x79, 0x93]);

const MF_MT_MAJOR_TYPE: Guid =
    guid(0x48EB_A18E, 0xF8C9, 0x4687, [0xBF, 0x11, 0x0A, 0x74, 0xC9, 0xF9, 0x6A, 0x8F]);
const MF_MT_SUBTYPE: Guid =
    guid(0xF7E3_4C9A, 0x42E8, 0x4714, [0xB7, 0x4B, 0xCB, 0x29, 0xD7, 0x2C, 0x35, 0xE5]);
const MF_MT_ALL_SAMPLES_INDEPENDENT: Guid =
    guid(0xC917_3739, 0x5E56, 0x461C, [0xB7, 0x13, 0x46, 0xFB, 0x99, 0x5C, 0xB9, 0x5F]);

#[repr(transparent)]
struct Table<const N: usize>([*const (); N]);
// SAFETY: every slot holds a function address.
unsafe impl<const N: usize> Sync for Table<N> {}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn read_guid(p: *const u8) -> Option<Guid> {
    if p.is_null() {
        return None;
    }
    let mut g = [0u8; 16];
    // SAFETY: 16-byte GUID from caller.
    unsafe { std::ptr::copy_nonoverlapping(p, g.as_mut_ptr(), 16) };
    Some(g)
}

fn co_alloc_bytes(bytes: &[u8]) -> *mut u8 {
    // SAFETY: `CoTaskMemFree` calls `libc::free`.
    let p = unsafe { libc::malloc(bytes.len().max(1)) as *mut u8 };
    if !p.is_null() && !bytes.is_empty() {
        // SAFETY: freshly allocated buffer of `bytes.len()` bytes.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len()) };
    }
    p
}

fn co_alloc_wstr(units: &[u16]) -> *mut u16 {
    let n = units.len() + 1;
    // SAFETY: `CoTaskMemFree` calls `libc::free`.
    let p = unsafe { libc::malloc(n * 2) as *mut u16 };
    if !p.is_null() {
        // SAFETY: freshly allocated buffer of `n` UTF-16 units.
        unsafe {
            std::ptr::copy_nonoverlapping(units.as_ptr(), p, units.len());
            p.add(units.len()).write(0);
        }
    }
    p
}

fn unk_add_ref(p: usize) {
    if p == 0 {
        return;
    }
    // SAFETY: COM object with IUnknown vtable at slot 1 (`AddRef`).
    unsafe {
        let vtbl = *(p as *const *const usize);
        let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(*vtbl.add(1));
        f(p);
    }
}

fn unk_release(p: usize) {
    if p == 0 {
        return;
    }
    // SAFETY: COM object with IUnknown vtable at slot 2 (`Release`).
    unsafe {
        let vtbl = *(p as *const *const usize);
        let f: extern "win64" fn(usize) -> u32 = std::mem::transmute(*vtbl.add(2));
        f(p);
    }
}

fn unk_qi(p: usize, iid: *const u8, out: *mut usize) -> HRESULT {
    if p == 0 {
        return E_NOINTERFACE;
    }
    // SAFETY: COM object with IUnknown vtable at slot 0 (`QueryInterface`).
    unsafe {
        let vtbl = *(p as *const *const usize);
        let f: extern "win64" fn(usize, *const u8, *mut usize) -> HRESULT = std::mem::transmute(*vtbl);
        f(p, iid, out)
    }
}

// ============================================================================
// Platform lifecycle & clock
// ============================================================================

static STARTED: AtomicU32 = AtomicU32::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();

pub extern "win64" fn MFStartup(_version: u32, _flags: u32) -> HRESULT {
    EPOCH.get_or_init(Instant::now);
    STARTED.fetch_add(1, Ordering::Relaxed);
    S_OK
}

pub extern "win64" fn MFShutdown() -> HRESULT {
    let _ = STARTED.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| Some(n.saturating_sub(1)));
    S_OK
}

/// 100-nanosecond monotonic system time (`MFTIME`).
pub extern "win64" fn MFGetSystemTime() -> i64 {
    let start = EPOCH.get_or_init(Instant::now);
    (start.elapsed().as_nanos() / 100) as i64
}

// ============================================================================
// Attribute store (shared by IMFAttributes and IMFMediaType)
// ============================================================================

#[derive(PartialEq)]
enum AttrVal {
    U32(u32),
    U64(u64),
    F64(f64),
    Guid(Guid),
    Str(Vec<u16>), // without trailing NUL
    Blob(Vec<u8>),
    Unknown(usize), // holds one COM ref
}

impl Clone for AttrVal {
    fn clone(&self) -> Self {
        match self {
            Self::U32(v) => Self::U32(*v),
            Self::U64(v) => Self::U64(*v),
            Self::F64(v) => Self::F64(*v),
            Self::Guid(v) => Self::Guid(*v),
            Self::Str(v) => Self::Str(v.clone()),
            Self::Blob(v) => Self::Blob(v.clone()),
            Self::Unknown(p) => {
                unk_add_ref(*p);
                Self::Unknown(*p)
            }
        }
    }
}

impl Drop for AttrVal {
    fn drop(&mut self) {
        if let Self::Unknown(p) = *self {
            unk_release(p);
        }
    }
}

impl AttrVal {
    fn mf_type(&self) -> u32 {
        match self {
            Self::U32(_) => u32::from(VT_UI4),
            Self::U64(_) => u32::from(VT_UI8),
            Self::F64(_) => u32::from(VT_R8),
            Self::Guid(_) => u32::from(VT_CLSID),
            Self::Str(_) => u32::from(VT_LPWSTR),
            Self::Blob(_) => u32::from(VT_VECTOR_UI1),
            Self::Unknown(_) => u32::from(VT_UNKNOWN),
        }
    }

    fn write_propvariant(&self, pv: *mut u8) -> HRESULT {
        if pv.is_null() {
            return S_OK;
        }
        // SAFETY: caller's 24-byte PROPVARIANT.
        unsafe { std::ptr::write_bytes(pv, 0, 24) };
        match self {
            Self::U32(v) => unsafe {
                (pv as *mut u16).write_unaligned(VT_UI4);
                (pv.add(8) as *mut u32).write_unaligned(*v);
            },
            Self::U64(v) => unsafe {
                (pv as *mut u16).write_unaligned(VT_UI8);
                (pv.add(8) as *mut u64).write_unaligned(*v);
            },
            Self::F64(v) => unsafe {
                (pv as *mut u16).write_unaligned(VT_R8);
                (pv.add(8) as *mut f64).write_unaligned(*v);
            },
            Self::Guid(g) => {
                let p = co_alloc_bytes(g);
                if p.is_null() {
                    return E_OUTOFMEMORY;
                }
                unsafe {
                    (pv as *mut u16).write_unaligned(VT_CLSID);
                    (pv.add(8) as *mut usize).write_unaligned(p as usize);
                }
            }
            Self::Str(u) => {
                let p = co_alloc_wstr(u);
                if p.is_null() {
                    return E_OUTOFMEMORY;
                }
                unsafe {
                    (pv as *mut u16).write_unaligned(VT_LPWSTR);
                    (pv.add(8) as *mut usize).write_unaligned(p as usize);
                }
            }
            Self::Blob(b) => {
                let p = co_alloc_bytes(b);
                if p.is_null() {
                    return E_OUTOFMEMORY;
                }
                unsafe {
                    (pv as *mut u16).write_unaligned(VT_VECTOR_UI1);
                    (pv.add(8) as *mut u32).write_unaligned(b.len() as u32);
                    (pv.add(16) as *mut usize).write_unaligned(p as usize);
                }
            }
            Self::Unknown(p) => {
                unk_add_ref(*p);
                unsafe {
                    (pv as *mut u16).write_unaligned(VT_UNKNOWN);
                    (pv.add(8) as *mut usize).write_unaligned(*p);
                }
            }
        }
        S_OK
    }

    fn from_propvariant(pv: *const u8) -> Option<Self> {
        if pv.is_null() {
            return None;
        }
        // SAFETY: caller's 24-byte PROPVARIANT.
        let vt = unsafe { (pv as *const u16).read_unaligned() };
        match vt {
            VT_UI4 => Some(Self::U32(unsafe { (pv.add(8) as *const u32).read_unaligned() })),
            VT_UI8 => Some(Self::U64(unsafe { (pv.add(8) as *const u64).read_unaligned() })),
            VT_R8 => Some(Self::F64(unsafe { (pv.add(8) as *const f64).read_unaligned() })),
            VT_CLSID => {
                let p = unsafe { (pv.add(8) as *const *const u8).read_unaligned() };
                Some(Self::Guid(read_guid(p)?))
            }
            VT_LPWSTR => {
                let p = unsafe { (pv.add(8) as *const *const u16).read_unaligned() };
                if p.is_null() {
                    return Some(Self::Str(Vec::new()));
                }
                let len = unsafe { super::wlen(p) };
                let s = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
                Some(Self::Str(s))
            }
            VT_VECTOR_UI1 => {
                let len = unsafe { (pv.add(8) as *const u32).read_unaligned() } as usize;
                let p = unsafe { (pv.add(16) as *const *const u8).read_unaligned() };
                if len == 0 {
                    return Some(Self::Blob(Vec::new()));
                }
                if p.is_null() {
                    return None;
                }
                let b = unsafe { std::slice::from_raw_parts(p, len) }.to_vec();
                Some(Self::Blob(b))
            }
            VT_UNKNOWN => {
                let p = unsafe { (pv.add(8) as *const usize).read_unaligned() };
                unk_add_ref(p);
                Some(Self::Unknown(p))
            }
            _ => None,
        }
    }
}

/// Both `IMFAttributes` (first 33 slots) and `IMFMediaType` (all 38 slots) share
/// this layout; `is_media_type` controls `QueryInterface` for `IID_IMFMediaType`.
#[repr(C)]
struct AttrObj {
    vtable: &'static Table<38>,
    refs: AtomicU32,
    is_media_type: bool,
    map: Mutex<HashMap<Guid, AttrVal>>,
}

static ATTR_VTBL: Table<38> = Table([
    attr_qi as *const (),
    attr_add_ref as *const (),
    attr_release as *const (),
    attr_get_item as *const (),
    attr_get_item_type as *const (),
    attr_compare_item as *const (),
    attr_compare as *const (),
    attr_get_u32 as *const (),
    attr_get_u64 as *const (),
    attr_get_f64 as *const (),
    attr_get_guid as *const (),
    attr_get_str_len as *const (),
    attr_get_str as *const (),
    attr_get_alloc_str as *const (),
    attr_get_blob_size as *const (),
    attr_get_blob as *const (),
    attr_get_alloc_blob as *const (),
    attr_get_unknown as *const (),
    attr_set_item as *const (),
    attr_delete_item as *const (),
    attr_delete_all as *const (),
    attr_set_u32 as *const (),
    attr_set_u64 as *const (),
    attr_set_f64 as *const (),
    attr_set_guid as *const (),
    attr_set_str as *const (),
    attr_set_blob as *const (),
    attr_set_unknown as *const (),
    attr_lock_store as *const (),
    attr_unlock_store as *const (),
    attr_get_count as *const (),
    attr_get_item_by_index as *const (),
    attr_copy_all as *const (),
    // IMFMediaType
    mt_get_major_type as *const (),
    mt_is_compressed as *const (),
    mt_is_equal as *const (),
    mt_get_repr as *const (),
    mt_free_repr as *const (),
]);

fn new_attr_obj(initial: usize, is_media_type: bool) -> *mut AttrObj {
    Box::into_raw(Box::new(AttrObj {
        vtable: &ATTR_VTBL,
        refs: AtomicU32::new(1),
        is_media_type,
        map: Mutex::new(HashMap::with_capacity(initial.min(256))),
    }))
}

pub extern "win64" fn MFCreateAttributes(out: *mut usize, initial_size: u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let obj = new_attr_obj(initial_size as usize, false);
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

pub extern "win64" fn MFCreateMediaType(out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let obj = new_attr_obj(8, true);
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

extern "win64" fn attr_qi(this: *mut AttrObj, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    // SAFETY: live COM object.
    let is_mt = unsafe { (*this).is_media_type };
    if g == IID_IUNKNOWN || g == IID_IMF_ATTRIBUTES || (is_mt && g == IID_IMF_MEDIA_TYPE) {
        attr_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn attr_add_ref(this: *mut AttrObj) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn attr_release(this: *mut AttrObj) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `new_attr_obj`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn attr_get_item(this: *mut AttrObj, key: *const u8, pv: *mut u8) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    let map = lock(unsafe { &(*this).map });
    let Some(val) = map.get(&k) else { return MF_E_ATTRIBUTENOTFOUND };
    val.write_propvariant(pv)
}

extern "win64" fn attr_get_item_type(this: *mut AttrObj, key: *const u8, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    let map = lock(unsafe { &(*this).map });
    let Some(val) = map.get(&k) else { return MF_E_ATTRIBUTENOTFOUND };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(val.mf_type()) };
    S_OK
}

extern "win64" fn attr_compare_item(this: *mut AttrObj, key: *const u8, pv: *const u8, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    let eq = match AttrVal::from_propvariant(pv) {
        Some(rhs) => {
            // SAFETY: live object.
            let map = lock(unsafe { &(*this).map });
            map.get(&k).is_some_and(|lhs| *lhs == rhs)
        }
        None => false,
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(i32::from(eq)) };
    S_OK
}

extern "win64" fn attr_compare(this: *mut AttrObj, theirs: *mut AttrObj, match_type: u32, out: *mut i32) -> HRESULT {
    if out.is_null() || theirs.is_null() {
        return E_POINTER;
    }
    // Check if `theirs` is one of ours by vtable identity; fall back to COM calls otherwise.
    // SAFETY: live COM objects.
    let same_vtbl = unsafe { std::ptr::eq((*theirs).vtable, &ATTR_VTBL) };
    let eq = if std::ptr::eq(this, theirs) {
        true
    } else if same_vtbl {
        // SAFETY: both are `AttrObj`; lock in address order to prevent deadlock.
        let (a, b) = if (this as usize) < (theirs as usize) {
            (lock(unsafe { &(*this).map }), lock(unsafe { &(*theirs).map }))
        } else {
            let b = lock(unsafe { &(*theirs).map });
            let a = lock(unsafe { &(*this).map });
            (a, b)
        };
        let ours_in_theirs = || a.iter().all(|(k, v)| b.get(k) == Some(v));
        let theirs_in_ours = || b.iter().all(|(k, v)| a.get(k) == Some(v));
        match match_type {
            0 => ours_in_theirs(),                                      // OUR_ITEMS
            1 => theirs_in_ours(),                                      // THEIR_ITEMS
            2 => a.len() == b.len() && ours_in_theirs(),                // ALL_ITEMS
            3 => a.iter().all(|(k, v)| b.get(k).is_none_or(|tv| tv == v)), // INTERSECTION
            4 => if a.len() <= b.len() { ours_in_theirs() } else { theirs_in_ours() }, // SMALLER
            _ => return E_INVALIDARG,
        }
    } else {
        false
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(i32::from(eq)) };
    S_OK
}

extern "win64" fn attr_get_u32(this: *mut AttrObj, key: *const u8, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::U32(v)) => {
            unsafe { out.write_unaligned(*v) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_u64(this: *mut AttrObj, key: *const u8, out: *mut u64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::U64(v)) => {
            unsafe { out.write_unaligned(*v) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_f64(this: *mut AttrObj, key: *const u8, out: *mut f64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::F64(v)) => {
            unsafe { out.write_unaligned(*v) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_guid(this: *mut AttrObj, key: *const u8, out: *mut u8) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Guid(g)) => {
            unsafe { std::ptr::copy_nonoverlapping(g.as_ptr(), out, 16) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_str_len(this: *mut AttrObj, key: *const u8, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Str(s)) => {
            unsafe { out.write_unaligned(s.len() as u32) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_str(
    this: *mut AttrObj,
    key: *const u8,
    buf: *mut u16,
    cch_buf: u32,
    out_len: *mut u32,
) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Str(s)) => {
            if !out_len.is_null() {
                unsafe { out_len.write_unaligned(s.len() as u32) };
            }
            if buf.is_null() || (cch_buf as usize) < s.len() + 1 {
                return ERROR_INSUFFICIENT_BUFFER_HR;
            }
            unsafe {
                std::ptr::copy_nonoverlapping(s.as_ptr(), buf, s.len());
                buf.add(s.len()).write(0);
            }
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_alloc_str(
    this: *mut AttrObj,
    key: *const u8,
    out: *mut *mut u16,
    out_len: *mut u32,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Str(s)) => {
            let p = co_alloc_wstr(s);
            if p.is_null() {
                return E_OUTOFMEMORY;
            }
            unsafe { out.write_unaligned(p) };
            if !out_len.is_null() {
                unsafe { out_len.write_unaligned(s.len() as u32) };
            }
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_blob_size(this: *mut AttrObj, key: *const u8, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Blob(b)) => {
            unsafe { out.write_unaligned(b.len() as u32) };
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_blob(
    this: *mut AttrObj,
    key: *const u8,
    buf: *mut u8,
    cb_buf: u32,
    out_size: *mut u32,
) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Blob(b)) => {
            if !out_size.is_null() {
                unsafe { out_size.write_unaligned(b.len() as u32) };
            }
            if buf.is_null() || (cb_buf as usize) < b.len() {
                return ERROR_INSUFFICIENT_BUFFER_HR;
            }
            if !b.is_empty() {
                unsafe { std::ptr::copy_nonoverlapping(b.as_ptr(), buf, b.len()) };
            }
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_alloc_blob(
    this: *mut AttrObj,
    key: *const u8,
    out: *mut *mut u8,
    out_size: *mut u32,
) -> HRESULT {
    if out.is_null() || out_size.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Blob(b)) => {
            let p = co_alloc_bytes(b);
            if p.is_null() {
                return E_OUTOFMEMORY;
            }
            unsafe {
                out.write_unaligned(p);
                out_size.write_unaligned(b.len() as u32);
            }
            S_OK
        }
        Some(_) => MF_E_INVALIDTYPE,
        None => MF_E_ATTRIBUTENOTFOUND,
    }
}

extern "win64" fn attr_get_unknown(this: *mut AttrObj, key: *const u8, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    let ptr = match lock(unsafe { &(*this).map }).get(&k) {
        Some(AttrVal::Unknown(p)) => *p,
        Some(_) => return MF_E_INVALIDTYPE,
        None => return MF_E_ATTRIBUTENOTFOUND,
    };
    unk_qi(ptr, iid, out)
}

extern "win64" fn attr_set_item(this: *mut AttrObj, key: *const u8, pv: *const u8) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    let Some(v) = AttrVal::from_propvariant(pv) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, v);
    S_OK
}

extern "win64" fn attr_delete_item(this: *mut AttrObj, key: *const u8) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).remove(&k);
    S_OK
}

extern "win64" fn attr_delete_all(this: *mut AttrObj) -> HRESULT {
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).clear();
    S_OK
}

extern "win64" fn attr_set_u32(this: *mut AttrObj, key: *const u8, v: u32) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::U32(v));
    S_OK
}

extern "win64" fn attr_set_u64(this: *mut AttrObj, key: *const u8, v: u64) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::U64(v));
    S_OK
}

extern "win64" fn attr_set_f64(this: *mut AttrObj, key: *const u8, v: f64) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::F64(v));
    S_OK
}

extern "win64" fn attr_set_guid(this: *mut AttrObj, key: *const u8, val: *const u8) -> HRESULT {
    let (Some(k), Some(g)) = (read_guid(key), read_guid(val)) else { return E_INVALIDARG };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::Guid(g));
    S_OK
}

extern "win64" fn attr_set_str(this: *mut AttrObj, key: *const u8, val: *const u16) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    let units = if val.is_null() {
        Vec::new()
    } else {
        // SAFETY: NUL-terminated UTF-16 string.
        let len = unsafe { super::wlen(val) };
        unsafe { std::slice::from_raw_parts(val, len) }.to_vec()
    };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::Str(units));
    S_OK
}

extern "win64" fn attr_set_blob(this: *mut AttrObj, key: *const u8, buf: *const u8, cb: u32) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    if cb > 0 && buf.is_null() {
        return E_POINTER;
    }
    let data = if cb == 0 {
        Vec::new()
    } else {
        // SAFETY: caller passed `cb` readable bytes.
        unsafe { std::slice::from_raw_parts(buf, cb as usize) }.to_vec()
    };
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::Blob(data));
    S_OK
}

extern "win64" fn attr_set_unknown(this: *mut AttrObj, key: *const u8, unk: usize) -> HRESULT {
    let Some(k) = read_guid(key) else { return E_INVALIDARG };
    if unk == 0 {
        // SAFETY: live object.
        lock(unsafe { &(*this).map }).remove(&k);
        return S_OK;
    }
    unk_add_ref(unk);
    // SAFETY: live object.
    lock(unsafe { &(*this).map }).insert(k, AttrVal::Unknown(unk));
    S_OK
}

extern "win64" fn attr_lock_store(_this: *mut AttrObj) -> HRESULT {
    S_OK
}

extern "win64" fn attr_unlock_store(_this: *mut AttrObj) -> HRESULT {
    S_OK
}

extern "win64" fn attr_get_count(this: *mut AttrObj, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live object and non-null out pointer.
    let n = lock(unsafe { &(*this).map }).len() as u32;
    unsafe { out.write_unaligned(n) };
    S_OK
}

extern "win64" fn attr_get_item_by_index(this: *mut AttrObj, index: u32, key_out: *mut u8, pv: *mut u8) -> HRESULT {
    // SAFETY: live object.
    let map = lock(unsafe { &(*this).map });
    let Some((k, v)) = map.iter().nth(index as usize) else {
        return E_INVALIDARG;
    };
    if !key_out.is_null() {
        // SAFETY: caller's 16-byte GUID out buffer.
        unsafe { std::ptr::copy_nonoverlapping(k.as_ptr(), key_out, 16) };
    }
    v.write_propvariant(pv)
}

extern "win64" fn attr_copy_all(this: *mut AttrObj, dest: *mut AttrObj) -> HRESULT {
    if dest.is_null() {
        return E_POINTER;
    }
    if std::ptr::eq(this, dest) {
        return S_OK;
    }
    // SAFETY: live object.
    let items: Vec<(Guid, AttrVal)> = lock(unsafe { &(*this).map }).iter().map(|(k, v)| (*k, v.clone())).collect();
    // SAFETY: live destination object.
    if unsafe { std::ptr::eq((*dest).vtable, &ATTR_VTBL) } {
        let mut dst = lock(unsafe { &(*dest).map });
        dst.clear();
        for (k, v) in items {
            dst.insert(k, v);
        }
        return S_OK;
    }
    E_INVALIDARG
}

// ---- IMFMediaType extra methods (slots 33..38) ----

extern "win64" fn mt_get_major_type(this: *mut AttrObj, out: *mut u8) -> HRESULT {
    attr_get_guid(this, MF_MT_MAJOR_TYPE.as_ptr(), out)
}

extern "win64" fn mt_is_compressed(this: *mut AttrObj, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live object.
    let compressed = match lock(unsafe { &(*this).map }).get(&MF_MT_ALL_SAMPLES_INDEPENDENT) {
        Some(AttrVal::U32(0)) => 1,
        _ => 0,
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(compressed) };
    S_OK
}

extern "win64" fn mt_is_equal(this: *mut AttrObj, other: *mut AttrObj, flags_out: *mut u32) -> HRESULT {
    if other.is_null() || flags_out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live objects.
    let mut flags = 0u32;
    if std::ptr::eq(this, other) {
        flags = MF_MEDIATYPE_EQUAL_MAJOR_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_DATA;
        unsafe { flags_out.write_unaligned(flags) };
        return S_OK;
    }
    if unsafe { std::ptr::eq((*other).vtable, &ATTR_VTBL) } {
        let (a, b) = if (this as usize) < (other as usize) {
            (lock(unsafe { &(*this).map }), lock(unsafe { &(*other).map }))
        } else {
            let b = lock(unsafe { &(*other).map });
            let a = lock(unsafe { &(*this).map });
            (a, b)
        };
        if a.get(&MF_MT_MAJOR_TYPE).is_some() && a.get(&MF_MT_MAJOR_TYPE) == b.get(&MF_MT_MAJOR_TYPE) {
            flags |= MF_MEDIATYPE_EQUAL_MAJOR_TYPES;
        }
        if a.get(&MF_MT_SUBTYPE).is_some() && a.get(&MF_MT_SUBTYPE) == b.get(&MF_MT_SUBTYPE) {
            flags |= MF_MEDIATYPE_EQUAL_FORMAT_TYPES;
        }
        if a.len() == b.len() && a.iter().all(|(k, v)| b.get(k) == Some(v)) {
            flags |= MF_MEDIATYPE_EQUAL_FORMAT_DATA;
        }
    }
    // SAFETY: checked non-null.
    unsafe { flags_out.write_unaligned(flags) };
    if (flags & (MF_MEDIATYPE_EQUAL_MAJOR_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_DATA))
        == (MF_MEDIATYPE_EQUAL_MAJOR_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_TYPES | MF_MEDIATYPE_EQUAL_FORMAT_DATA)
    {
        S_OK
    } else {
        S_FALSE
    }
}

extern "win64" fn mt_get_repr(_this: *mut AttrObj, _repr: *const u8, out: *mut usize) -> HRESULT {
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
    }
    E_NOTIMPL
}

extern "win64" fn mt_free_repr(_this: *mut AttrObj, _repr: *const u8, _p: usize) -> HRESULT {
    S_OK
}

// ============================================================================
// IMFSourceResolver (local-file-only URL policy) + IMFMediaSource
// ============================================================================

/// Resolves a Media Foundation URL to a local host path, refusing network schemes
/// (`http:`, `https:`, `rtsp:`, UNC paths) with `MF_E_UNSUPPORTED_SCHEME`.
fn local_url_path(url: &str) -> Result<PathBuf, HRESULT> {
    let drive = |s: &str| {
        let b = s.as_bytes();
        b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':'
    };
    let win_path = if let Some(rest) = url.strip_prefix(r"\\?\") {
        if !drive(rest) {
            return Err(MF_E_UNSUPPORTED_SCHEME);
        }
        rest.to_owned()
    } else if url.starts_with(r"\\") || url.starts_with("//") {
        return Err(MF_E_UNSUPPORTED_SCHEME);
    } else if drive(url) {
        url.to_owned()
    } else if let Some((scheme, rest)) = url.split_once(':').filter(|(s, _)| {
        s.len() > 1 && s.bytes().all(|c| c.is_ascii_alphanumeric() || b"+-.".contains(&c))
    }) {
        if !scheme.eq_ignore_ascii_case("file") {
            return Err(MF_E_UNSUPPORTED_SCHEME);
        }
        let path = if let Some(after) = rest.strip_prefix("//") {
            let host = after.split(['/', '\\']).next().unwrap_or("");
            if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
                return Err(MF_E_UNSUPPORTED_SCHEME);
            }
            &after[host.len()..]
        } else {
            rest
        };
        path.trim_start_matches('/').to_owned()
    } else {
        url.to_owned()
    };
    Ok(host_path(&win_path))
}

#[repr(C)]
struct SourceResolver {
    vtable: &'static Table<10>,
    refs: AtomicU32,
}

static RESOLVER_VTBL: Table<10> = Table([
    sr_qi as *const (),
    sr_add_ref as *const (),
    sr_release as *const (),
    sr_create_from_url as *const (),
    sr_create_from_stream as *const (),
    sr_begin_from_url as *const (),
    sr_end_from_url as *const (),
    sr_begin_from_stream as *const (),
    sr_end_from_stream as *const (),
    sr_cancel as *const (),
]);

pub extern "win64" fn MFCreateSourceResolver(out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let obj = Box::into_raw(Box::new(SourceResolver { vtable: &RESOLVER_VTBL, refs: AtomicU32::new(1) }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

extern "win64" fn sr_qi(this: *mut SourceResolver, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else { return E_INVALIDARG };
    if g == IID_IUNKNOWN || g == IID_IMF_SOURCE_RESOLVER {
        sr_add_ref(this);
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn sr_add_ref(this: *mut SourceResolver) -> u32 {
    // SAFETY: live object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn sr_release(this: *mut SourceResolver) -> u32 {
    // SAFETY: live object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `MFCreateSourceResolver`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn sr_create_from_url(
    _this: *mut SourceResolver,
    url: *const u16,
    _flags: u32,
    _props: usize,
    obj_type: *mut u32,
    out: *mut usize,
) -> HRESULT {
    if url.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: NUL-terminated UTF-16 URL.
    let url_str = unsafe { wstr(url) };
    let path = match local_url_path(&url_str) {
        Ok(p) => p,
        Err(hr) => {
            unsafe { out.write_unaligned(0) };
            return hr;
        }
    };
    if !path.is_file() {
        unsafe { out.write_unaligned(0) };
        return ERROR_FILE_NOT_FOUND_HR;
    }
    let src = Box::into_raw(Box::new(MediaSource {
        vtable: &MEDIA_SOURCE_VTBL,
        refs: AtomicU32::new(1),
        _path: Some(path),
        shutdown: AtomicU32::new(0),
    }));
    if !obj_type.is_null() {
        unsafe { obj_type.write_unaligned(MF_OBJECT_MEDIASOURCE) };
    }
    unsafe { out.write_unaligned(src as usize) };
    S_OK
}

extern "win64" fn sr_create_from_stream(
    _this: *mut SourceResolver,
    stream: usize,
    _url: *const u16,
    _flags: u32,
    _props: usize,
    obj_type: *mut u32,
    out: *mut usize,
) -> HRESULT {
    if stream == 0 || out.is_null() {
        return E_POINTER;
    }
    let src = Box::into_raw(Box::new(MediaSource {
        vtable: &MEDIA_SOURCE_VTBL,
        refs: AtomicU32::new(1),
        _path: None,
        shutdown: AtomicU32::new(0),
    }));
    if !obj_type.is_null() {
        unsafe { obj_type.write_unaligned(MF_OBJECT_MEDIASOURCE) };
    }
    unsafe { out.write_unaligned(src as usize) };
    S_OK
}

extern "win64" fn sr_begin_from_url(
    _this: *mut SourceResolver,
    url: *const u16,
    _flags: u32,
    _props: usize,
    _cookie: *mut usize,
    _cb: usize,
    _state: usize,
) -> HRESULT {
    if url.is_null() {
        return E_POINTER;
    }
    // SAFETY: NUL-terminated UTF-16 URL.
    let s = unsafe { wstr(url) };
    if let Err(hr) = local_url_path(&s) {
        return hr;
    }
    E_NOTIMPL
}

extern "win64" fn sr_end_from_url(_: *mut SourceResolver, _: usize, _: *mut u32, out: *mut usize) -> HRESULT {
    if !out.is_null() {
        unsafe { out.write_unaligned(0) };
    }
    E_NOTIMPL
}

extern "win64" fn sr_begin_from_stream(
    _: *mut SourceResolver,
    _: usize,
    _: *const u16,
    _: u32,
    _: usize,
    _: *mut usize,
    _: usize,
    _: usize,
) -> HRESULT {
    E_NOTIMPL
}

extern "win64" fn sr_end_from_stream(_: *mut SourceResolver, _: usize, _: *mut u32, out: *mut usize) -> HRESULT {
    if !out.is_null() {
        unsafe { out.write_unaligned(0) };
    }
    E_NOTIMPL
}

extern "win64" fn sr_cancel(_: *mut SourceResolver, _: usize) -> HRESULT {
    S_OK
}

// ============================================================================
// IMFMediaSource (13 slots)
// ============================================================================

#[repr(C)]
struct MediaSource {
    vtable: &'static Table<13>,
    refs: AtomicU32,
    _path: Option<PathBuf>,
    shutdown: AtomicU32,
}

static MEDIA_SOURCE_VTBL: Table<13> = Table([
    ms_qi as *const (),
    ms_add_ref as *const (),
    ms_release as *const (),
    ms_not_impl as *const (), // GetEvent
    ms_not_impl as *const (), // BeginGetEvent
    ms_not_impl as *const (), // EndGetEvent
    ms_ok as *const (),       // QueueEvent
    ms_get_characteristics as *const (),
    ms_not_impl as *const (), // CreatePresentationDescriptor
    ms_ok as *const (),       // Start
    ms_ok as *const (),       // Stop
    ms_ok as *const (),       // Pause
    ms_shutdown as *const (), // Shutdown
]);

extern "win64" fn ms_qi(this: *mut MediaSource, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else { return E_INVALIDARG };
    if g == IID_IUNKNOWN || g == IID_IMF_MEDIA_SOURCE {
        ms_add_ref(this);
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn ms_add_ref(this: *mut MediaSource) -> u32 {
    // SAFETY: live object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn ms_release(this: *mut MediaSource) -> u32 {
    // SAFETY: live object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `sr_create_from_url`/`sr_create_from_stream`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn ms_not_impl(_: *mut c_void) -> HRESULT {
    E_NOTIMPL
}

extern "win64" fn ms_ok(_: *mut c_void) -> HRESULT {
    S_OK
}

extern "win64" fn ms_get_characteristics(_: *mut MediaSource, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // MFMEDIASOURCE_CAN_SEEK (2) | MFMEDIASOURCE_CAN_PAUSE (8)
    unsafe { out.write_unaligned(0xA) };
    S_OK
}

extern "win64" fn ms_shutdown(this: *mut MediaSource) -> HRESULT {
    // SAFETY: live object.
    unsafe { (*this).shutdown.store(1, Ordering::Release) };
    S_OK
}

// ============================================================================
// IMFSourceReader (13 slots)
// ============================================================================

struct ReaderState {
    selected: HashMap<u32, bool>,
    media_types: HashMap<u32, usize>, // holds one COM ref to IMFMediaType
}

impl Drop for ReaderState {
    fn drop(&mut self) {
        for (_, p) in self.media_types.drain() {
            unk_release(p);
        }
    }
}

#[repr(C)]
struct SourceReader {
    vtable: &'static Table<13>,
    refs: AtomicU32,
    source: usize,
    attrs: usize,
    state: Mutex<ReaderState>,
}

static SOURCE_READER_VTBL: Table<13> = Table([
    rdr_qi as *const (),
    rdr_add_ref as *const (),
    rdr_release as *const (),
    rdr_get_stream_selection as *const (),
    rdr_set_stream_selection as *const (),
    rdr_get_native_media_type as *const (),
    rdr_get_current_media_type as *const (),
    rdr_set_current_media_type as *const (),
    rdr_set_current_position as *const (),
    rdr_read_sample as *const (),
    rdr_flush as *const (),
    rdr_get_service_for_stream as *const (),
    rdr_get_presentation_attr as *const (),
]);

pub extern "win64" fn MFCreateSourceReaderFromMediaSource(source: Handle, attrs: Handle, out: *mut usize) -> HRESULT {
    if source == 0 || out.is_null() {
        return E_POINTER;
    }
    unk_add_ref(source);
    if attrs != 0 {
        unk_add_ref(attrs);
    }
    let mut selected = HashMap::new();
    selected.insert(0, true);
    let obj = Box::into_raw(Box::new(SourceReader {
        vtable: &SOURCE_READER_VTBL,
        refs: AtomicU32::new(1),
        source,
        attrs,
        state: Mutex::new(ReaderState { selected, media_types: HashMap::new() }),
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

fn resolve_stream(index: u32) -> Option<u32> {
    match index {
        MF_SOURCE_READER_FIRST_AUDIO_STREAM | MF_SOURCE_READER_FIRST_VIDEO_STREAM => Some(0),
        0..=15 => Some(index),
        _ => None,
    }
}

extern "win64" fn rdr_qi(this: *mut SourceReader, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else { return E_INVALIDARG };
    if g == IID_IUNKNOWN || g == IID_IMF_SOURCE_READER {
        rdr_add_ref(this);
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn rdr_add_ref(this: *mut SourceReader) -> u32 {
    // SAFETY: live object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn rdr_release(this: *mut SourceReader) -> u32 {
    // SAFETY: live object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `MFCreateSourceReaderFromMediaSource`.
        let r = unsafe { Box::from_raw(this) };
        unk_release(r.source);
        if r.attrs != 0 {
            unk_release(r.attrs);
        }
    }
    left
}

extern "win64" fn rdr_get_stream_selection(this: *mut SourceReader, index: u32, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(idx) = resolve_stream(index) else { return MF_E_INVALIDSTREAMNUMBER };
    // SAFETY: live object.
    let sel = lock(unsafe { &(*this).state }).selected.get(&idx).copied().unwrap_or(false);
    unsafe { out.write_unaligned(i32::from(sel)) };
    S_OK
}

extern "win64" fn rdr_set_stream_selection(this: *mut SourceReader, index: u32, selected: i32) -> HRESULT {
    // SAFETY: live object.
    let mut st = lock(unsafe { &(*this).state });
    if index == MF_SOURCE_READER_ALL_STREAMS {
        for v in st.selected.values_mut() {
            *v = selected != 0;
        }
        return S_OK;
    }
    let Some(idx) = resolve_stream(index) else { return MF_E_INVALIDSTREAMNUMBER };
    st.selected.insert(idx, selected != 0);
    S_OK
}

extern "win64" fn rdr_get_native_media_type(
    this: *mut SourceReader,
    index: u32,
    type_index: u32,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(idx) = resolve_stream(index) else { return MF_E_INVALIDSTREAMNUMBER };
    if type_index > 0 {
        unsafe { out.write_unaligned(0) };
        return MF_E_NO_MORE_TYPES;
    }
    rdr_get_current_media_type(this, idx, out)
}

extern "win64" fn rdr_get_current_media_type(this: *mut SourceReader, index: u32, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(idx) = resolve_stream(index) else { return MF_E_INVALIDSTREAMNUMBER };
    // SAFETY: live object.
    let mut st = lock(unsafe { &(*this).state });
    let mt = *st.media_types.entry(idx).or_insert_with(|| new_attr_obj(4, true) as usize);
    unk_add_ref(mt);
    unsafe { out.write_unaligned(mt) };
    S_OK
}

extern "win64" fn rdr_set_current_media_type(
    this: *mut SourceReader,
    index: u32,
    _reserved: *mut u32,
    media_type: usize,
) -> HRESULT {
    if media_type == 0 {
        return E_POINTER;
    }
    let Some(idx) = resolve_stream(index) else { return MF_E_INVALIDSTREAMNUMBER };
    unk_add_ref(media_type);
    // SAFETY: live object.
    if let Some(prev) = lock(unsafe { &(*this).state }).media_types.insert(idx, media_type) {
        unk_release(prev);
    }
    S_OK
}

extern "win64" fn rdr_set_current_position(_: *mut SourceReader, _: *const u8, _: *const u8) -> HRESULT {
    S_OK
}

extern "win64" fn rdr_read_sample(
    _this: *mut SourceReader,
    index: u32,
    _flags: u32,
    actual_index: *mut u32,
    sample_flags: *mut u32,
    timestamp: *mut i64,
    sample: *mut usize,
) -> HRESULT {
    let idx = resolve_stream(index).unwrap_or(0);
    if !actual_index.is_null() {
        unsafe { actual_index.write_unaligned(idx) };
    }
    if !sample_flags.is_null() {
        unsafe { sample_flags.write_unaligned(MF_SOURCE_READERF_ENDOFSTREAM) };
    }
    if !timestamp.is_null() {
        unsafe { timestamp.write_unaligned(0) };
    }
    if !sample.is_null() {
        unsafe { sample.write_unaligned(0) };
    }
    S_OK
}

extern "win64" fn rdr_flush(_: *mut SourceReader, _: u32) -> HRESULT {
    S_OK
}

extern "win64" fn rdr_get_service_for_stream(
    _: *mut SourceReader,
    _: u32,
    _: *const u8,
    _: *const u8,
    out: *mut usize,
) -> HRESULT {
    if !out.is_null() {
        unsafe { out.write_unaligned(0) };
    }
    E_NOINTERFACE
}

extern "win64" fn rdr_get_presentation_attr(
    _: *mut SourceReader,
    _: u32,
    _: *const u8,
    pv: *mut u8,
) -> HRESULT {
    if !pv.is_null() {
        unsafe { std::ptr::write_bytes(pv, 0, 24) };
    }
    MF_E_ATTRIBUTENOTFOUND
}
