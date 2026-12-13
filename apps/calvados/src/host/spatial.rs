//! Windows Spatial Audio on CoreAudio: `ISpatialAudioClient`, `IAudioFormatEnumerator`,
//! `ISpatialAudioObjectRenderStream`, and `ISpatialAudioObject`, activated via
//! `IMMDevice::Activate(IID_ISpatialAudioClient)`.
//!
//! GTA VI (RAGE audio) outputs through Spatial Audio rather than `IAudioRenderClient`:
//! it activates `ISpatialAudioClient` on the default render endpoint, queries the
//! supported mono float32 format, activates an `ISpatialAudioObjectRenderStream` with
//! its static speaker bed and a Windows event handle, and waits on that event in its
//! audio output thread to fill each object buffer per quantum. Each stream is backed by
//! [`wasapi::AudioOutput`] (AudioToolbox `DefaultOutput` `AudioUnit` + lock-free ring),
//! mixing static and dynamic objects down to stereo float32 on `EndUpdatingAudioObjects`.
#![allow(non_snake_case)]

use std::cell::UnsafeCell;
use std::f32::consts::FRAC_PI_4;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use super::wasapi::{
    AUDCLNT_E_UNSUPPORTED_FORMAT, AudioOutput, AudioRing, DEFAULT_RATE, E_INVALIDARG, E_NOINTERFACE,
    E_POINTER, Guid, HRESULT, IID_IUNKNOWN, S_OK, SampleFormat, Table, VT_BLOB,
    WAVE_FORMAT_IEEE_FLOAT, fmt_guid, guid, lock, parse_wave_format, read_guid,
};

const SPTLAUDCLNT_E_OUT_OF_ORDER: HRESULT = 0x8889_0101_u32 as i32;
const SPTLAUDCLNT_E_RESOURCES_INVALIDATED: HRESULT = 0x8889_0102_u32 as i32;
const SPTLAUDCLNT_E_NO_MORE_OBJECTS: HRESULT = 0x8889_0103_u32 as i32;
const SPTLAUDCLNT_E_STREAM_NOT_AVAILABLE: HRESULT = 0x8889_0107_u32 as i32;
const SPTLAUDCLNT_E_STREAM_NOT_STOPPED: HRESULT = 0x8889_010A_u32 as i32;
const SPTLAUDCLNT_E_STATIC_OBJECT_NOT_AVAILABLE: HRESULT = 0x8889_010B_u32 as i32;
const SPTLAUDCLNT_E_OBJECT_ALREADY_ACTIVE: HRESULT = 0x8889_010C_u32 as i32;

pub(crate) const IID_ISPATIAL_AUDIO_CLIENT: Guid =
    guid(0xBBF8_E066, 0xAAAA, 0x49BE, [0x9A, 0x4D, 0xFD, 0x2A, 0x85, 0x8E, 0xA2, 0x7F]);
const IID_IAUDIO_FORMAT_ENUMERATOR: Guid =
    guid(0xDCDA_A858, 0x895A, 0x4A22, [0xA5, 0xEB, 0x67, 0xBD, 0xA5, 0x06, 0x09, 0x6D]);
const IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM_BASE: Guid =
    guid(0xFEAA_F403, 0xC1D8, 0x450D, [0xAA, 0x05, 0xE0, 0xCC, 0xEE, 0x75, 0x02, 0xA8]);
const IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM: Guid =
    guid(0xBAB5_F473, 0xB423, 0x477B, [0x85, 0xF5, 0xB5, 0xA3, 0x32, 0xA0, 0x41, 0x53]);
const IID_ISPATIAL_AUDIO_OBJECT_BASE: Guid =
    guid(0xCCE0_B8F2, 0x8D4D, 0x4EFB, [0xA8, 0xCF, 0x3D, 0x6E, 0xCF, 0x1C, 0x30, 0xE0]);
const IID_ISPATIAL_AUDIO_OBJECT: Guid =
    guid(0xDDE2_8967, 0x521B, 0x46E5, [0x8F, 0x00, 0xBD, 0x6F, 0x2B, 0xC8, 0xAB, 0x1D]);

const AUDIO_OBJECT_TYPE_DYNAMIC: u32 = 0x0000_0001;
const AUDIO_OBJECT_TYPE_FRONT_LEFT: u32 = 0x0000_0002;
const AUDIO_OBJECT_TYPE_FRONT_RIGHT: u32 = 0x0000_0004;
const AUDIO_OBJECT_TYPE_FRONT_CENTER: u32 = 0x0000_0008;
const AUDIO_OBJECT_TYPE_LOW_FREQUENCY: u32 = 0x0000_0010;
const AUDIO_OBJECT_TYPE_SIDE_LEFT: u32 = 0x0000_0020;
const AUDIO_OBJECT_TYPE_SIDE_RIGHT: u32 = 0x0000_0040;
const AUDIO_OBJECT_TYPE_BACK_LEFT: u32 = 0x0000_0080;
const AUDIO_OBJECT_TYPE_BACK_RIGHT: u32 = 0x0000_0100;
const AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT: u32 = 0x0000_0200;
const AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT: u32 = 0x0000_0400;
const AUDIO_OBJECT_TYPE_TOP_BACK_LEFT: u32 = 0x0000_0800;
const AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT: u32 = 0x0000_1000;
const AUDIO_OBJECT_TYPE_BOTTOM_FRONT_LEFT: u32 = 0x0000_2000;
const AUDIO_OBJECT_TYPE_BOTTOM_FRONT_RIGHT: u32 = 0x0000_4000;
const AUDIO_OBJECT_TYPE_BOTTOM_BACK_LEFT: u32 = 0x0000_8000;
const AUDIO_OBJECT_TYPE_BOTTOM_BACK_RIGHT: u32 = 0x0001_0000;
const AUDIO_OBJECT_TYPE_BACK_CENTER: u32 = 0x0002_0000;

const ALL_STATIC_OBJECT_MASK: u32 = 0x0003_FFFE;
const MAX_DYNAMIC_OBJECTS: u32 = 128;
const ACTIVATION_PARAMS_SIZE: u32 = 0x28; // sizeof(SpatialAudioObjectRenderStreamActivationParams) on x64
const NO_EOS: u32 = u32::MAX;

/// Static 18-byte `WAVEFORMATEX` for mono 48 kHz IEEE float32 (kept `'static` so
/// pointers returned by `IAudioFormatEnumerator::GetFormat` remain valid even after
/// the enumerator is released).
#[repr(C, packed)]
struct WaveFormatEx {
    w_format_tag: u16,
    n_channels: u16,
    n_samples_per_sec: u32,
    n_avg_bytes_per_sec: u32,
    n_block_align: u16,
    w_bits_per_sample: u16,
    cb_size: u16,
}

static MONO_F32_48K: WaveFormatEx = WaveFormatEx {
    w_format_tag: WAVE_FORMAT_IEEE_FLOAT,
    n_channels: 1,
    n_samples_per_sec: DEFAULT_RATE,
    n_avg_bytes_per_sec: DEFAULT_RATE * 4,
    n_block_align: 4,
    w_bits_per_sample: 32,
    cb_size: 0,
};

fn quantum_frames_for_rate(rate: u32) -> u32 {
    // 10 ms quantum (480 frames at 48 kHz), matching Windows Spatial Audio / WASAPI.
    ((u64::from(rate) * 10 + 500) / 1000).max(64) as u32
}

fn parse_mono_f32_format(wf: *const u8) -> Option<u32> {
    let fmt = parse_wave_format(wf)?;
    if fmt.channels == 1 && fmt.sample_format == SampleFormat::Float32 {
        Some(fmt.sample_rate)
    } else {
        None
    }
}

/// Right-handed speaker positions (+X right, +Y up, -Z front) for `GetStaticObjectPosition`.
fn static_speaker_position(obj_type: u32) -> Option<(f32, f32, f32)> {
    const D2: f32 = 0.707_106_77; // 1 / sqrt(2)
    const D3: f32 = 0.577_350_27; // 1 / sqrt(3)
    match obj_type {
        AUDIO_OBJECT_TYPE_FRONT_LEFT => Some((-D2, 0.0, -D2)),
        AUDIO_OBJECT_TYPE_FRONT_RIGHT => Some((D2, 0.0, -D2)),
        AUDIO_OBJECT_TYPE_FRONT_CENTER => Some((0.0, 0.0, -1.0)),
        AUDIO_OBJECT_TYPE_LOW_FREQUENCY => Some((0.0, -0.5, -0.866_025_4)),
        AUDIO_OBJECT_TYPE_SIDE_LEFT => Some((-1.0, 0.0, 0.0)),
        AUDIO_OBJECT_TYPE_SIDE_RIGHT => Some((1.0, 0.0, 0.0)),
        AUDIO_OBJECT_TYPE_BACK_LEFT => Some((-D2, 0.0, D2)),
        AUDIO_OBJECT_TYPE_BACK_RIGHT => Some((D2, 0.0, D2)),
        AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT => Some((-D3, D3, -D3)),
        AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT => Some((D3, D3, -D3)),
        AUDIO_OBJECT_TYPE_TOP_BACK_LEFT => Some((-D3, D3, D3)),
        AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT => Some((D3, D3, D3)),
        AUDIO_OBJECT_TYPE_BOTTOM_FRONT_LEFT => Some((-D3, -D3, -D3)),
        AUDIO_OBJECT_TYPE_BOTTOM_FRONT_RIGHT => Some((D3, -D3, -D3)),
        AUDIO_OBJECT_TYPE_BOTTOM_BACK_LEFT => Some((-D3, -D3, D3)),
        AUDIO_OBJECT_TYPE_BOTTOM_BACK_RIGHT => Some((D3, -D3, D3)),
        AUDIO_OBJECT_TYPE_BACK_CENTER => Some((0.0, 0.0, 1.0)),
        _ => None,
    }
}

/// Stereo `(left_gain, right_gain)` downmix weights for a static or dynamic spatial object.
fn object_stereo_gains(obj_type: u32, pos: (f32, f32, f32), volume: f32) -> (f32, f32) {
    const SQRT_HALF: f32 = 0.707_106_77;
    let (l, r) = match obj_type {
        AUDIO_OBJECT_TYPE_FRONT_LEFT => (1.0, 0.0),
        AUDIO_OBJECT_TYPE_FRONT_RIGHT => (0.0, 1.0),
        AUDIO_OBJECT_TYPE_FRONT_CENTER => (SQRT_HALF, SQRT_HALF),
        AUDIO_OBJECT_TYPE_LOW_FREQUENCY | AUDIO_OBJECT_TYPE_BACK_CENTER => (0.5, 0.5),
        AUDIO_OBJECT_TYPE_SIDE_LEFT
        | AUDIO_OBJECT_TYPE_BACK_LEFT
        | AUDIO_OBJECT_TYPE_TOP_FRONT_LEFT
        | AUDIO_OBJECT_TYPE_TOP_BACK_LEFT
        | AUDIO_OBJECT_TYPE_BOTTOM_FRONT_LEFT
        | AUDIO_OBJECT_TYPE_BOTTOM_BACK_LEFT => (SQRT_HALF, 0.0),
        AUDIO_OBJECT_TYPE_SIDE_RIGHT
        | AUDIO_OBJECT_TYPE_BACK_RIGHT
        | AUDIO_OBJECT_TYPE_TOP_FRONT_RIGHT
        | AUDIO_OBJECT_TYPE_TOP_BACK_RIGHT
        | AUDIO_OBJECT_TYPE_BOTTOM_FRONT_RIGHT
        | AUDIO_OBJECT_TYPE_BOTTOM_BACK_RIGHT => (0.0, SQRT_HALF),
        AUDIO_OBJECT_TYPE_DYNAMIC => {
            let (x, y, z) = pos;
            let dist = (x * x + y * y + z * z).sqrt();
            let pan = if dist > 1e-4 { (x / dist).clamp(-1.0, 1.0) } else { 0.0 };
            let angle = (pan + 1.0) * FRAC_PI_4;
            (angle.cos(), angle.sin())
        }
        _ => (SQRT_HALF, SQRT_HALF),
    };
    (l * volume, r * volume)
}

/// Allocates a new `ISpatialAudioClient` COM object for `IMMDevice::Activate`.
pub(crate) fn create_spatial_audio_client() -> usize {
    let obj = Box::into_raw(Box::new(SpatialAudioClient {
        vtable: &SPATIAL_CLIENT_VTBL,
        refs: AtomicU32::new(1),
    }));
    obj as usize
}

// ============================================================================
// IAudioFormatEnumerator
// ============================================================================

#[repr(C)]
struct AudioFormatEnumerator {
    vtable: &'static Table<5>,
    refs: AtomicU32,
}

static FORMAT_ENUM_VTBL: Table<5> = Table([
    fe_qi as *const (),
    fe_add_ref as *const (),
    fe_release as *const (),
    fe_get_count as *const (),
    fe_get_format as *const (),
]);

extern "win64" fn fe_qi(this: *mut AudioFormatEnumerator, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IAUDIO_FORMAT_ENUMERATOR {
        fe_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn fe_add_ref(this: *mut AudioFormatEnumerator) -> u32 {
    // SAFETY: live COM object.
    unsafe { (&*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn fe_release(this: *mut AudioFormatEnumerator) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (&*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `sc_get_supported_formats`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn fe_get_count(_this: *mut AudioFormatEnumerator, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(1) };
    S_OK
}

extern "win64" fn fe_get_format(
    _this: *mut AudioFormatEnumerator,
    index: u32,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    if index != 0 {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return E_INVALIDARG;
    }
    // SAFETY: checked non-null; `MONO_F32_48K` is `'static`.
    unsafe { out.write_unaligned((&raw const MONO_F32_48K) as usize) };
    S_OK
}

// ============================================================================
// ISpatialAudioClient
// ============================================================================

#[repr(C)]
struct SpatialAudioClient {
    vtable: &'static Table<11>,
    refs: AtomicU32,
}

static SPATIAL_CLIENT_VTBL: Table<11> = Table([
    sc_qi as *const (),
    sc_add_ref as *const (),
    sc_release as *const (),
    sc_get_static_object_position as *const (),
    sc_get_native_static_mask as *const (),
    sc_get_max_dynamic_count as *const (),
    sc_get_supported_formats as *const (),
    sc_get_max_frame_count as *const (),
    sc_is_format_supported as *const (),
    sc_is_stream_available as *const (),
    sc_activate_stream as *const (),
]);

extern "win64" fn sc_qi(this: *mut SpatialAudioClient, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_ISPATIAL_AUDIO_CLIENT {
        sc_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn sc_add_ref(this: *mut SpatialAudioClient) -> u32 {
    // SAFETY: live COM object.
    unsafe { (&*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn sc_release(this: *mut SpatialAudioClient) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (&*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `create_spatial_audio_client`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn sc_get_static_object_position(
    _this: *mut SpatialAudioClient,
    obj_type: u32,
    x: *mut f32,
    y: *mut f32,
    z: *mut f32,
) -> HRESULT {
    if x.is_null() || y.is_null() || z.is_null() {
        return E_POINTER;
    }
    let Some((px, py, pz)) = static_speaker_position(obj_type) else {
        return E_INVALIDARG;
    };
    // SAFETY: all three pointers checked non-null.
    unsafe {
        x.write_unaligned(px);
        y.write_unaligned(py);
        z.write_unaligned(pz);
    }
    S_OK
}

extern "win64" fn sc_get_native_static_mask(
    _this: *mut SpatialAudioClient,
    out: *mut u32,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(AUDIO_OBJECT_TYPE_FRONT_LEFT | AUDIO_OBJECT_TYPE_FRONT_RIGHT) };
    S_OK
}

extern "win64" fn sc_get_max_dynamic_count(
    _this: *mut SpatialAudioClient,
    out: *mut u32,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(MAX_DYNAMIC_OBJECTS) };
    S_OK
}

extern "win64" fn sc_get_supported_formats(
    _this: *mut SpatialAudioClient,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let fe = Box::into_raw(Box::new(AudioFormatEnumerator {
        vtable: &FORMAT_ENUM_VTBL,
        refs: AtomicU32::new(1),
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(fe as usize) };
    S_OK
}

extern "win64" fn sc_get_max_frame_count(
    _this: *mut SpatialAudioClient,
    format: *const u8,
    out: *mut u32,
) -> HRESULT {
    if format.is_null() || out.is_null() {
        return E_POINTER;
    }
    let Some(rate) = parse_mono_f32_format(format) else {
        return AUDCLNT_E_UNSUPPORTED_FORMAT;
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(quantum_frames_for_rate(rate)) };
    S_OK
}

extern "win64" fn sc_is_format_supported(
    _this: *mut SpatialAudioClient,
    format: *const u8,
) -> HRESULT {
    if format.is_null() {
        return E_POINTER;
    }
    if parse_mono_f32_format(format).is_some() {
        S_OK
    } else {
        AUDCLNT_E_UNSUPPORTED_FORMAT
    }
}

extern "win64" fn sc_is_stream_available(
    _this: *mut SpatialAudioClient,
    stream_uuid: *const u8,
    _auxiliary_info: *const u8,
) -> HRESULT {
    let Some(g) = read_guid(stream_uuid) else {
        return E_INVALIDARG;
    };
    if g == IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM
        || g == IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM_BASE
    {
        S_OK
    } else {
        SPTLAUDCLNT_E_STREAM_NOT_AVAILABLE
    }
}

extern "win64" fn sc_activate_stream(
    _this: *mut SpatialAudioClient,
    activation_params: *const u8,
    riid: *const u8,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    if activation_params.is_null() {
        return E_INVALIDARG;
    }
    let Some(g) = read_guid(riid) else {
        return E_INVALIDARG;
    };
    if g != IID_IUNKNOWN
        && g != IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM_BASE
        && g != IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM
    {
        eprintln!("calvados: spatial: ActivateSpatialAudioStream unsupported IID {}", fmt_guid(&g));
        return E_NOINTERFACE;
    }

    // PROPVARIANT layout on x64: vt (u16) at +0, blob.cbSize (u32) at +8, blob.pBlobData (*const u8) at +16.
    // SAFETY: caller passed a valid 24-byte PROPVARIANT.
    let (vt, cb_size, blob_ptr) = unsafe {
        (
            (activation_params as *const u16).read_unaligned(),
            (activation_params.add(8) as *const u32).read_unaligned(),
            (activation_params.add(16) as *const usize).read_unaligned() as *const u8,
        )
    };
    if vt != VT_BLOB || cb_size < ACTIVATION_PARAMS_SIZE || blob_ptr.is_null() {
        return E_INVALIDARG;
    }

    // SpatialAudioObjectRenderStreamActivationParams on x64:
    // +0x00 ObjectFormat (*const WAVEFORMATEX)
    // +0x08 StaticObjectTypeMask (u32)
    // +0x0c MinDynamicObjectCount (u32)
    // +0x10 MaxDynamicObjectCount (u32)
    // +0x14 Category (u32)
    // +0x18 EventHandle (HANDLE / usize)
    // +0x20 NotifyObject (*mut c_void / usize)
    // SAFETY: `cb_size >= 0x28` and `blob_ptr` non-null.
    let (fmt_ptr, static_mask, min_dyn, max_dyn, _category, event_handle) = unsafe {
        (
            (blob_ptr as *const usize).read_unaligned() as *const u8,
            (blob_ptr.add(0x08) as *const u32).read_unaligned(),
            (blob_ptr.add(0x0c) as *const u32).read_unaligned(),
            (blob_ptr.add(0x10) as *const u32).read_unaligned(),
            (blob_ptr.add(0x14) as *const u32).read_unaligned(),
            (blob_ptr.add(0x18) as *const usize).read_unaligned(),
        )
    };
    let Some(sample_rate) = parse_mono_f32_format(fmt_ptr) else {
        return AUDCLNT_E_UNSUPPORTED_FORMAT;
    };
    if (static_mask & !ALL_STATIC_OBJECT_MASK) != 0
        || min_dyn > max_dyn
        || min_dyn > MAX_DYNAMIC_OBJECTS
    {
        return E_INVALIDARG;
    }
    let max_dynamic = max_dyn.min(MAX_DYNAMIC_OBJECTS);
    let quantum = quantum_frames_for_rate(sample_rate);
    // 10 quanta (~100 ms) logical buffer: absorbs CoreAudio IO-buffer jitter and Rosetta
    // frame-prep spikes while `QuantumPacer` holds ~40 ms steady lead locked 1:1 to CoreAudio.
    let ring = AudioRing::new(quantum * 10);
    let event = Arc::new(AtomicUsize::new(event_handle));
    let output = AudioOutput::new_quantum(Arc::clone(&ring), sample_rate, quantum, Arc::clone(&event));

    static LOGGED: AtomicBool = AtomicBool::new(false);
    if !LOGGED.swap(true, Ordering::Relaxed) {
        eprintln!(
            "calvados: spatial: activated stream ({sample_rate} Hz, quantum {quantum} frames, static_mask=0x{static_mask:x}, max_dyn={max_dynamic})"
        );
    }

    let shared = Arc::new(StreamShared {
        quantum_frames: quantum,
        updating: AtomicBool::new(false),
        inner: Mutex::new(StreamInner {
            static_mask,
            max_dynamic,
            ring,
            output,
            started: false,
            objects: Vec::new(),
            mix_buf: vec![0.0f32; quantum as usize * 2],
        }),
    });
    let stream = Box::into_raw(Box::new(SpatialAudioRenderStream {
        vtable: &SPATIAL_STREAM_VTBL,
        refs: AtomicU32::new(1),
        shared,
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(stream as usize) };
    S_OK
}

// ============================================================================
// ISpatialAudioObjectRenderStream + ISpatialAudioObject
// ============================================================================

struct ObjectState {
    obj_type: u32,
    active: AtomicBool,
    written_this_cycle: AtomicBool,
    eos_frames: AtomicU32,
    volume_bits: AtomicU32,
    pos: Mutex<(f32, f32, f32)>,
    /// Fixed-size mono float32 quantum buffer (`quantum_frames` floats).
    /// Never reallocated so pointers handed out by `GetBuffer` remain valid until
    /// `EndUpdatingAudioObjects`.
    buffer: UnsafeCell<Box<[f32]>>,
}

// SAFETY: `buffer` is written by the title thread strictly between
// `BeginUpdatingAudioObjects` and `EndUpdatingAudioObjects` (when `StreamShared::updating`
// is true) and read/zeroed by the stream strictly inside `Begin`/`EndUpdatingAudioObjects`.
unsafe impl Sync for ObjectState {}
unsafe impl Send for ObjectState {}

impl ObjectState {
    fn new(obj_type: u32, quantum_frames: u32) -> Arc<Self> {
        Arc::new(Self {
            obj_type,
            active: AtomicBool::new(true),
            written_this_cycle: AtomicBool::new(false),
            eos_frames: AtomicU32::new(NO_EOS),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            pos: Mutex::new((0.0, 0.0, -1.0)),
            buffer: UnsafeCell::new(vec![0.0f32; quantum_frames as usize].into_boxed_slice()),
        })
    }

    fn zero_buffer(&self) {
        // SAFETY: called only inside `BeginUpdatingAudioObjects` before any `GetBuffer` for this cycle.
        unsafe { (&mut *self.buffer.get()).fill(0.0) };
    }

    fn buffer_ptr_and_bytes(&self) -> (*mut u8, u32) {
        // SAFETY: `Box<[f32]>` has a fixed allocation for the lifetime of `ObjectState`.
        let slice = unsafe { &mut *self.buffer.get() };
        (slice.as_mut_ptr() as *mut u8, (slice.len() * 4) as u32)
    }

    fn samples(&self) -> &[f32] {
        // SAFETY: called only inside `EndUpdatingAudioObjects` after the title finished writing.
        unsafe { &*self.buffer.get() }
    }
}

struct StreamInner {
    static_mask: u32,
    max_dynamic: u32,
    ring: Arc<AudioRing>,
    output: AudioOutput,
    started: bool,
    objects: Vec<Arc<ObjectState>>,
    mix_buf: Vec<f32>,
}

impl StreamInner {
    fn active_dynamic_count(&self) -> u32 {
        self.objects
            .iter()
            .filter(|o| o.obj_type == AUDIO_OBJECT_TYPE_DYNAMIC && o.active.load(Ordering::Acquire))
            .count() as u32
    }

    /// Mixes all active objects written during the current cycle into `self.mix_buf`
    /// and deactivates any object whose end-of-stream was marked.
    fn mix_cycle(&mut self, quantum_frames: usize) {
        self.mix_buf.resize(quantum_frames * 2, 0.0);
        self.mix_buf.fill(0.0);

        for obj in &self.objects {
            if !obj.active.load(Ordering::Acquire) {
                continue;
            }
            let eos = obj.eos_frames.load(Ordering::Acquire);
            if obj.written_this_cycle.load(Ordering::Acquire) {
                let count = if eos == NO_EOS {
                    quantum_frames
                } else {
                    (eos as usize).min(quantum_frames)
                };
                if count > 0 {
                    let vol = f32::from_bits(obj.volume_bits.load(Ordering::Relaxed));
                    let pos = if obj.obj_type == AUDIO_OBJECT_TYPE_DYNAMIC {
                        *lock(&obj.pos)
                    } else {
                        (0.0, 0.0, -1.0)
                    };
                    let (gl, gr) = object_stereo_gains(obj.obj_type, pos, vol);
                    let src = obj.samples();
                    let n = count.min(src.len());
                    for i in 0..n {
                        let s = src[i];
                        if !s.is_finite() {
                            continue;
                        }
                        self.mix_buf[i * 2] += s * gl;
                        self.mix_buf[i * 2 + 1] += s * gr;
                    }
                }
            }
            if eos != NO_EOS {
                obj.active.store(false, Ordering::Release);
            }
        }

        // A soft knee above 0.9 instead of a hard clip: summed objects that peak past full
        // scale round off rather than crack.
        for s in &mut self.mix_buf {
            let a = s.abs();
            if a > 0.9 {
                *s = s.signum() * (0.9 + 0.1 * ((a - 0.9) / 0.1).tanh());
            }
        }
        self.objects.retain(|o| o.active.load(Ordering::Acquire));
    }
}

struct StreamShared {
    quantum_frames: u32,
    updating: AtomicBool,
    inner: Mutex<StreamInner>,
}

#[repr(C)]
struct SpatialAudioRenderStream {
    vtable: &'static Table<11>,
    refs: AtomicU32,
    shared: Arc<StreamShared>,
}

static SPATIAL_STREAM_VTBL: Table<11> = Table([
    ss_qi as *const (),
    ss_add_ref as *const (),
    ss_release as *const (),
    ss_get_available_dynamic_count as *const (),
    ss_get_service as *const (),
    ss_start as *const (),
    ss_stop as *const (),
    ss_reset as *const (),
    ss_begin_updating as *const (),
    ss_end_updating as *const (),
    ss_activate_object as *const (),
]);

extern "win64" fn ss_qi(
    this: *mut SpatialAudioRenderStream,
    iid: *const u8,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN
        || g == IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM_BASE
        || g == IID_ISPATIAL_AUDIO_OBJECT_RENDER_STREAM
    {
        ss_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn ss_add_ref(this: *mut SpatialAudioRenderStream) -> u32 {
    // SAFETY: live COM object.
    unsafe { (&*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn ss_release(this: *mut SpatialAudioRenderStream) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (&*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `sc_activate_stream`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn ss_get_available_dynamic_count(
    this: *mut SpatialAudioRenderStream,
    out: *mut u32,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let inner = lock(unsafe { &(&*this).shared.inner });
    let avail = inner.max_dynamic.saturating_sub(inner.active_dynamic_count());
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(avail) };
    S_OK
}

extern "win64" fn ss_get_service(
    _this: *mut SpatialAudioRenderStream,
    iid: *const u8,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    if let Some(g) = read_guid(iid) {
        eprintln!(
            "calvados: spatial: ISpatialAudioObjectRenderStream::GetService unsupported IID {}",
            fmt_guid(&g)
        );
    }
    E_NOINTERFACE
}

extern "win64" fn ss_start(this: *mut SpatialAudioRenderStream) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    if !inner.started {
        inner.started = true;
        inner.output.start();
    }
    S_OK
}

extern "win64" fn ss_stop(this: *mut SpatialAudioRenderStream) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    if inner.started {
        inner.started = false;
        inner.output.stop();
    }
    S_OK
}

extern "win64" fn ss_reset(this: *mut SpatialAudioRenderStream) -> HRESULT {
    // SAFETY: live COM object.
    let shared = unsafe { &(&*this).shared };
    let mut inner = lock(&shared.inner);
    if inner.started {
        return SPTLAUDCLNT_E_STREAM_NOT_STOPPED;
    }
    for obj in &inner.objects {
        obj.active.store(false, Ordering::Release);
    }
    inner.objects.clear();
    inner.ring.reset();
    shared.updating.store(false, Ordering::Release);
    S_OK
}

extern "win64" fn ss_begin_updating(
    this: *mut SpatialAudioRenderStream,
    avail_dynamic_out: *mut u32,
    frame_count_out: *mut u32,
) -> HRESULT {
    // SAFETY: live COM object.
    let shared = unsafe { &(&*this).shared };
    let mut inner = lock(&shared.inner);
    if shared.updating.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_OUT_OF_ORDER;
    }
    inner.objects.retain(|o| o.active.load(Ordering::Acquire));
    for obj in &inner.objects {
        obj.zero_buffer();
        obj.written_this_cycle.store(false, Ordering::Release);
        obj.eos_frames.store(NO_EOS, Ordering::Release);
    }
    shared.updating.store(true, Ordering::Release);
    let avail = inner.max_dynamic.saturating_sub(inner.active_dynamic_count());
    let frames = shared.quantum_frames;
    if !avail_dynamic_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { avail_dynamic_out.write_unaligned(avail) };
    }
    if !frame_count_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { frame_count_out.write_unaligned(frames) };
    }
    S_OK
}

extern "win64" fn ss_end_updating(this: *mut SpatialAudioRenderStream) -> HRESULT {
    // SAFETY: live COM object.
    let shared = unsafe { &(&*this).shared };
    let mut inner = lock(&shared.inner);
    if !shared.updating.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_OUT_OF_ORDER;
    }
    let quantum = shared.quantum_frames as usize;
    inner.mix_cycle(quantum);
    inner.ring.push_stereo(&inner.mix_buf);
    shared.updating.store(false, Ordering::Release);
    S_OK
}

extern "win64" fn ss_activate_object(
    this: *mut SpatialAudioRenderStream,
    obj_type: u32,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    // SAFETY: live COM object.
    let shared = unsafe { &(&*this).shared };
    let mut inner = lock(&shared.inner);
    if !shared.updating.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_OUT_OF_ORDER;
    }
    inner.objects.retain(|o| o.active.load(Ordering::Acquire));

    if obj_type == AUDIO_OBJECT_TYPE_DYNAMIC {
        if inner.active_dynamic_count() >= inner.max_dynamic {
            return SPTLAUDCLNT_E_NO_MORE_OBJECTS;
        }
    } else {
        if obj_type == 0 || !obj_type.is_power_of_two() || (obj_type & inner.static_mask) == 0 {
            return SPTLAUDCLNT_E_STATIC_OBJECT_NOT_AVAILABLE;
        }
        if inner.objects.iter().any(|o| o.obj_type == obj_type && o.active.load(Ordering::Acquire)) {
            return SPTLAUDCLNT_E_OBJECT_ALREADY_ACTIVE;
        }
    }

    let state = ObjectState::new(obj_type, shared.quantum_frames);
    inner.objects.push(Arc::clone(&state));
    let obj = Box::into_raw(Box::new(SpatialAudioObject {
        vtable: &SPATIAL_OBJECT_VTBL,
        refs: AtomicU32::new(1),
        stream: Arc::clone(shared),
        state,
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

// ============================================================================
// ISpatialAudioObject
// ============================================================================

#[repr(C)]
struct SpatialAudioObject {
    vtable: &'static Table<9>,
    refs: AtomicU32,
    stream: Arc<StreamShared>,
    state: Arc<ObjectState>,
}

static SPATIAL_OBJECT_VTBL: Table<9> = Table([
    so_qi as *const (),
    so_add_ref as *const (),
    so_release as *const (),
    so_get_buffer as *const (),
    so_set_end_of_stream as *const (),
    so_is_active as *const (),
    so_get_type as *const (),
    so_set_position as *const (),
    so_set_volume as *const (),
]);

extern "win64" fn so_qi(this: *mut SpatialAudioObject, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_ISPATIAL_AUDIO_OBJECT_BASE || g == IID_ISPATIAL_AUDIO_OBJECT {
        so_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn so_add_ref(this: *mut SpatialAudioObject) -> u32 {
    // SAFETY: live COM object.
    unsafe { (&*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn so_release(this: *mut SpatialAudioObject) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (&*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `ss_activate_object`.
        let obj = unsafe { Box::from_raw(this) };
        obj.state.active.store(false, Ordering::Release);
        // Prune eagerly if the stream lock is free; otherwise the next cycle prunes it.
        if let Ok(mut inner) = obj.stream.inner.try_lock() {
            inner.objects.retain(|o| o.active.load(Ordering::Acquire));
        }
    }
    left
}

extern "win64" fn so_get_buffer(
    this: *mut SpatialAudioObject,
    buffer_out: *mut *mut u8,
    bytes_out: *mut u32,
) -> HRESULT {
    if buffer_out.is_null() || bytes_out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let obj = unsafe { &*this };
    if !obj.state.active.load(Ordering::Acquire) {
        // SAFETY: checked non-null.
        unsafe {
            buffer_out.write_unaligned(std::ptr::null_mut());
            bytes_out.write_unaligned(0);
        }
        return SPTLAUDCLNT_E_RESOURCES_INVALIDATED;
    }
    if !obj.stream.updating.load(Ordering::Acquire) {
        // SAFETY: checked non-null.
        unsafe {
            buffer_out.write_unaligned(std::ptr::null_mut());
            bytes_out.write_unaligned(0);
        }
        return SPTLAUDCLNT_E_OUT_OF_ORDER;
    }
    obj.state.written_this_cycle.store(true, Ordering::Release);
    let (ptr, bytes) = obj.state.buffer_ptr_and_bytes();
    // SAFETY: checked non-null.
    unsafe {
        buffer_out.write_unaligned(ptr);
        bytes_out.write_unaligned(bytes);
    }
    S_OK
}

extern "win64" fn so_set_end_of_stream(this: *mut SpatialAudioObject, frame_count: u32) -> HRESULT {
    // SAFETY: live COM object.
    let obj = unsafe { &*this };
    if !obj.state.active.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_RESOURCES_INVALIDATED;
    }
    if obj.state.obj_type == AUDIO_OBJECT_TYPE_DYNAMIC {
        obj.state.eos_frames.store(frame_count, Ordering::Release);
    }
    S_OK
}

extern "win64" fn so_is_active(this: *mut SpatialAudioObject, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let active = unsafe { (&*this).state.active.load(Ordering::Acquire) };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(i32::from(active)) };
    S_OK
}

extern "win64" fn so_get_type(this: *mut SpatialAudioObject, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let ty = unsafe { (&*this).state.obj_type };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(ty) };
    S_OK
}

extern "win64" fn so_set_position(this: *mut SpatialAudioObject, x: f32, y: f32, z: f32) -> HRESULT {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return E_INVALIDARG;
    }
    // SAFETY: live COM object.
    let obj = unsafe { &*this };
    if !obj.state.active.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_RESOURCES_INVALIDATED;
    }
    *lock(&obj.state.pos) = (x, y, z);
    S_OK
}

extern "win64" fn so_set_volume(this: *mut SpatialAudioObject, volume: f32) -> HRESULT {
    if !volume.is_finite() || volume < 0.0 {
        return E_INVALIDARG;
    }
    // SAFETY: live COM object.
    let obj = unsafe { &*this };
    if !obj.state.active.load(Ordering::Acquire) {
        return SPTLAUDCLNT_E_RESOURCES_INVALIDATED;
    }
    obj.state.volume_bits.store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_and_dynamic_panning_and_mixing() {
        let (fl_l, fl_r) = object_stereo_gains(AUDIO_OBJECT_TYPE_FRONT_LEFT, (0.0, 0.0, -1.0), 1.0);
        assert_eq!((fl_l, fl_r), (1.0, 0.0));
        let (fr_l, fr_r) = object_stereo_gains(AUDIO_OBJECT_TYPE_FRONT_RIGHT, (0.0, 0.0, -1.0), 1.0);
        assert_eq!((fr_l, fr_r), (0.0, 1.0));
        let (fc_l, fc_r) = object_stereo_gains(AUDIO_OBJECT_TYPE_FRONT_CENTER, (0.0, 0.0, -1.0), 1.0);
        assert!((fc_l - 0.707_106_77).abs() < 1e-5 && (fc_r - 0.707_106_77).abs() < 1e-5);

        // Dynamic object far right (+X) pans to right channel.
        let (dr_l, dr_r) = object_stereo_gains(AUDIO_OBJECT_TYPE_DYNAMIC, (10.0, 0.0, 0.0), 0.5);
        assert!(dr_l.abs() < 1e-5 && (dr_r - 0.5).abs() < 1e-5);

        // Dynamic object centered in front (-Z) splits equally (~0.707 each).
        let (dc_l, dc_r) = object_stereo_gains(AUDIO_OBJECT_TYPE_DYNAMIC, (0.0, 0.0, -5.0), 1.0);
        assert!((dc_l - 0.707_106_77).abs() < 1e-5 && (dc_r - 0.707_106_77).abs() < 1e-5);

        // Every static speaker position is non-zero (safe to normalize).
        for bit in 1..=17 {
            let ty = 1u32 << bit;
            let (x, y, z) = static_speaker_position(ty).expect("static position");
            assert!(x * x + y * y + z * z > 0.5);
        }
    }
}
