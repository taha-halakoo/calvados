//! WASAPI on CoreAudio: FMOD (in the title) outputs audio through Windows'
//! `MMDeviceEnumerator` -> `IMMDevice` -> `IAudioClient` -> `IAudioRenderClient`,
//! reached via `CoCreateInstance`.
//!
//! Each started `IAudioClient` (and XAudio2 mastering voice via [`AudioOutput`])
//! owns an AudioToolbox `DefaultOutput` `AudioUnit` pulling interleaved float32
//! stereo frames from a lock-free ring buffer. CoreAudio handles sample-rate
//! conversion to the Mac's output hardware and mixes multiple streams natively.
#![allow(non_snake_case)]

use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use super::{Handle, wstr};

pub(crate) type HRESULT = i32;
pub(crate) type Guid = [u8; 16];

pub(crate) const S_OK: HRESULT = 0;
const S_FALSE: HRESULT = 1;
pub(crate) const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
pub(crate) const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_ACCESSDENIED: HRESULT = 0x8007_0005_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
pub(crate) const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
const E_NOTFOUND: HRESULT = 0x8007_0490_u32 as i32;

const AUDCLNT_E_NOT_INITIALIZED: HRESULT = 0x8889_0001_u32 as i32;
const AUDCLNT_E_ALREADY_INITIALIZED: HRESULT = 0x8889_0002_u32 as i32;
const AUDCLNT_E_NOT_STOPPED: HRESULT = 0x8889_0005_u32 as i32;
const AUDCLNT_E_BUFFER_TOO_LARGE: HRESULT = 0x8889_0006_u32 as i32;
pub(crate) const AUDCLNT_E_UNSUPPORTED_FORMAT: HRESULT = 0x8889_0008_u32 as i32;
const AUDCLNT_E_INVALID_SIZE: HRESULT = 0x8889_0009_u32 as i32;
const AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED: HRESULT = 0x8889_000E_u32 as i32;

const DEVICE_STATE_ACTIVE: u32 = 1;
const AUDCLNT_SHAREMODE_SHARED: u32 = 0;
const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
const AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ: u32 = 1;

const WAVE_FORMAT_PCM: u16 = 1;
pub(crate) const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

const VT_EMPTY: u16 = 0;
const VT_UI4: u16 = 19;
const VT_LPWSTR: u16 = 31;
pub(crate) const VT_BLOB: u16 = 65;

pub(crate) const DEFAULT_RATE: u32 = 48_000;

/// Global live audio controls (wired to the F10 Control Center overlay; lock-free on CoreAudio thread).
static MASTER_VOLUME_BITS: AtomicU32 = AtomicU32::new(0x3F80_0000); // 1.0f32
static MASTER_MUTED: AtomicBool = AtomicBool::new(false);
static TOTAL_CALLBACKS: AtomicU64 = AtomicU64::new(0);
static TOTAL_UNDERRUNS: AtomicU64 = AtomicU64::new(0);
static ACTIVE_SAMPLE_RATE: AtomicU32 = AtomicU32::new(DEFAULT_RATE);

pub fn set_master_volume(vol: f32) {
    let clamped = if vol.is_finite() { vol.clamp(0.0, 2.0) } else { 1.0 };
    MASTER_VOLUME_BITS.store(clamped.to_bits(), Ordering::Relaxed);
}

pub fn master_volume() -> f32 {
    f32::from_bits(MASTER_VOLUME_BITS.load(Ordering::Relaxed))
}

pub fn set_muted(muted: bool) {
    MASTER_MUTED.store(muted, Ordering::Relaxed);
}

pub fn is_muted() -> bool {
    MASTER_MUTED.load(Ordering::Relaxed)
}

/// Live CoreAudio telemetry: `(sample_rate_hz, callbacks, underruns)`.
pub fn audio_stats() -> (u32, u64, u64) {
    (
        ACTIVE_SAMPLE_RATE.load(Ordering::Relaxed),
        TOTAL_CALLBACKS.load(Ordering::Relaxed),
        TOTAL_UNDERRUNS.load(Ordering::Relaxed),
    )
}
const DEFAULT_PERIOD_HNS: i64 = 100_000; // 10 ms in 100 ns units
const MIN_PERIOD_HNS: i64 = 30_000; // 3 ms
const DEVICE_ID: &str = "{0.0.0.00000000}.{calvados-default-output}";
const DEVICE_NAME: &str = "Calvados Audio Output";

pub(crate) const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

pub(crate) const IID_IUNKNOWN: Guid =
    guid(0x0000_0000, 0x0000, 0x0000, [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46]);
const CLSID_MM_DEVICE_ENUMERATOR: Guid =
    guid(0xBCDE_0395, 0xE52F, 0x467C, [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E]);
const IID_IMM_DEVICE_ENUMERATOR: Guid =
    guid(0xA956_64D2, 0x9614, 0x4F35, [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6]);
const IID_IMM_DEVICE_COLLECTION: Guid =
    guid(0x0BD7_A1BE, 0x7A1A, 0x44DB, [0x83, 0x97, 0xCC, 0x53, 0x92, 0x38, 0x7B, 0x5E]);
const IID_IMM_DEVICE: Guid =
    guid(0xD666_063F, 0x1587, 0x4E43, [0x81, 0xF1, 0xB9, 0x48, 0xE8, 0x07, 0x36, 0x3F]);
const IID_IPROPERTY_STORE: Guid =
    guid(0x886D_8EEB, 0x8CF2, 0x4446, [0x8D, 0x02, 0xCD, 0xBA, 0x1D, 0xBD, 0xCF, 0x99]);
const IID_IAUDIO_CLIENT: Guid =
    guid(0x1CB9_AD4C, 0xDBFA, 0x4C32, [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2]);
const IID_IAUDIO_CLIENT2: Guid =
    guid(0x7267_78CD, 0xF60A, 0x4EDA, [0x82, 0xDE, 0xE4, 0x76, 0x10, 0xCD, 0x78, 0xAA]);
const IID_IAUDIO_CLIENT3: Guid =
    guid(0x7ED4_EE07, 0x8E67, 0x4CD4, [0x8C, 0x1A, 0x2B, 0x7A, 0x59, 0x87, 0xAD, 0x42]);
const IID_IAUDIO_RENDER_CLIENT: Guid =
    guid(0xF294_ACFC, 0x3146, 0x4483, [0xA7, 0xBF, 0xAD, 0xDC, 0xA7, 0xC2, 0x60, 0xE2]);
const IID_IAUDIO_CLOCK: Guid =
    guid(0xCD63_314F, 0x3FBA, 0x4A1B, [0x81, 0x2C, 0xEF, 0x96, 0x35, 0x87, 0x28, 0xE7]);
const IID_ISIMPLE_AUDIO_VOLUME: Guid =
    guid(0x87CE_5498, 0x68D6, 0x44E5, [0x92, 0x15, 0x6D, 0xA4, 0x7E, 0xF8, 0x83, 0xD8]);

const KSDATAFORMAT_SUBTYPE_PCM: Guid =
    guid(0x0000_0001, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid =
    guid(0x0000_0003, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);

const PKEY_DEVICE_FRIENDLY_NAME_FMTID: Guid =
    guid(0xA45C_254E, 0xDF1C, 0x4EFD, [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0]);
const PKEY_DEVICE_FRIENDLY_NAME_PID: u32 = 14;

const PKEY_AUDIO_ENGINE_DEVICE_FORMAT_FMTID: Guid =
    guid(0xF19F_064D, 0x082C, 0x4E27, [0xBC, 0x73, 0x68, 0x82, 0xA1, 0xBB, 0x8E, 0x4C]);
const PKEY_AUDIO_ENGINE_DEVICE_FORMAT_PID: u32 = 0;

const PKEY_AUDIO_ENDPOINT_FORM_FACTOR_FMTID: Guid =
    guid(0x1DA5_D803, 0xD492, 0x4EDD, [0x8C, 0x23, 0xE0, 0xC0, 0xFF, 0xEE, 0x7F, 0x0E]);
const PKEY_AUDIO_ENDPOINT_FORM_FACTOR_PID: u32 = 0;
const ENDPOINT_FORM_FACTOR_SPEAKERS: u32 = 1;

/// COM method table of `N` `extern "win64"` function pointers.
#[repr(transparent)]
pub(crate) struct Table<const N: usize>(pub(crate) [*const (); N]);
// SAFETY: every slot holds a function address.
unsafe impl<const N: usize> Sync for Table<N> {}

pub(crate) fn read_guid(p: *const u8) -> Option<Guid> {
    if p.is_null() {
        return None;
    }
    let mut g = [0u8; 16];
    // SAFETY: caller passed a 16-byte GUID.
    unsafe { std::ptr::copy_nonoverlapping(p, g.as_mut_ptr(), 16) };
    Some(g)
}

pub(crate) fn fmt_guid(g: &Guid) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([g[0], g[1], g[2], g[3]]),
        u16::from_le_bytes([g[4], g[5]]),
        u16::from_le_bytes([g[6], g[7]]),
        g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]
    )
}

fn co_task_mem_alloc(bytes: &[u8]) -> *mut u8 {
    // SAFETY: `CoTaskMemFree` in `host/kernel.rs` calls `libc::free`.
    let p = unsafe { libc::malloc(bytes.len().max(1)) as *mut u8 };
    if !p.is_null() && !bytes.is_empty() {
        // SAFETY: freshly allocated buffer of `bytes.len()` bytes.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len()) };
    }
    p
}

fn co_task_mem_wstr(s: &str) -> *mut u16 {
    let mut u: Vec<u16> = s.encode_utf16().collect();
    u.push(0);
    let byte_len = u.len() * 2;
    // SAFETY: `CoTaskMemFree` calls `libc::free`.
    let p = unsafe { libc::malloc(byte_len) as *mut u16 };
    if !p.is_null() {
        // SAFETY: freshly allocated buffer of `u.len()` UTF-16 code units.
        unsafe { std::ptr::copy_nonoverlapping(u.as_ptr(), p, u.len()) };
    }
    p
}

pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ============================================================================
// CoreAudio (AudioToolbox DefaultOutput AudioUnit) + lock-free stereo ring
// ============================================================================

#[repr(C)]
struct AudioComponentDescription {
    component_type: u32,
    component_sub_type: u32,
    component_manufacturer: u32,
    component_flags: u32,
    component_flags_mask: u32,
}

#[repr(C)]
struct AudioStreamBasicDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioBuffer {
    number_channels: u32,
    data_byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    number_buffers: u32,
    buffers: [AudioBuffer; 1],
}

type RenderCallback = unsafe extern "C" fn(
    ref_con: *mut c_void,
    action_flags: *mut u32,
    time_stamp: *const c_void,
    bus_number: u32,
    number_frames: u32,
    data: *mut AudioBufferList,
) -> i32;

#[repr(C)]
struct AURenderCallbackStruct {
    input_proc: Option<RenderCallback>,
    input_proc_ref_con: *mut c_void,
}

const K_AUDIO_UNIT_TYPE_OUTPUT: u32 = u32::from_be_bytes(*b"auou");
const K_AUDIO_UNIT_SUBTYPE_DEFAULT_OUTPUT: u32 = u32::from_be_bytes(*b"def ");
const K_AUDIO_UNIT_MANUFACTURER_APPLE: u32 = u32::from_be_bytes(*b"appl");
const K_AUDIO_FORMAT_LINEAR_PCM: u32 = u32::from_be_bytes(*b"lpcm");
const K_AUDIO_FORMAT_FLAG_IS_FLOAT: u32 = 1 << 0;
const K_AUDIO_FORMAT_FLAG_IS_PACKED: u32 = 1 << 3;
const K_AUDIO_UNIT_SCOPE_INPUT: u32 = 1;
const K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT: u32 = 8;
const K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK: u32 = 23;

unsafe extern "C" {
    fn AudioComponentFindNext(in_component: *mut c_void, in_desc: *const AudioComponentDescription) -> *mut c_void;
    fn AudioComponentInstanceNew(in_component: *mut c_void, out_instance: *mut *mut c_void) -> i32;
    fn AudioComponentInstanceDispose(in_instance: *mut c_void) -> i32;
    fn AudioUnitSetProperty(
        in_unit: *mut c_void,
        in_id: u32,
        in_scope: u32,
        in_element: u32,
        in_data: *const c_void,
        in_data_size: u32,
    ) -> i32;
    fn AudioUnitInitialize(in_unit: *mut c_void) -> i32;
    fn AudioUnitUninitialize(in_unit: *mut c_void) -> i32;
    fn AudioOutputUnitStart(ci: *mut c_void) -> i32;
    fn AudioOutputUnitStop(ci: *mut c_void) -> i32;
}

/// Lock-free single-producer / single-consumer stereo float32 ring buffer.
/// The CoreAudio render callback only touches atomics and its disjoint read slice,
/// never locking any mutex.
pub(crate) struct AudioRing {
    capacity: usize, // power of 2, in stereo frames
    mask: usize,
    logical_capacity: u32, // WASAPI buffer_frames exposed to the client
    write_pos: AtomicU64,
    read_pos: AtomicU64,
    volume_bits: AtomicU32, // f32 bits, 0.0..=1.0
    muted: AtomicBool,
    coreaudio_live: AtomicBool,
    callbacks: AtomicU64,
    last_l_bits: AtomicU32,
    last_r_bits: AtomicU32,
    underruns: AtomicU64,
    samples: UnsafeCell<Box<[f32]>>,
}

// SAFETY: SPSC discipline — only the producer writes indices `[write_pos..write_pos+n)`
// while `write_pos - read_pos + n <= capacity`, and only the consumer reads
// `[read_pos..read_pos+m)` while `m <= write_pos - read_pos`, synchronized via
// Acquire/Release on `write_pos` and `read_pos`.
unsafe impl Sync for AudioRing {}
unsafe impl Send for AudioRing {}

impl AudioRing {
    pub(crate) fn new(logical_frames: u32) -> Arc<Self> {
        let cap = (logical_frames as usize).max(1024).next_power_of_two();
        Arc::new(Self {
            capacity: cap,
            mask: cap - 1,
            logical_capacity: logical_frames.max(1),
            write_pos: AtomicU64::new(0),
            read_pos: AtomicU64::new(0),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            muted: AtomicBool::new(false),
            coreaudio_live: AtomicBool::new(false),
            callbacks: AtomicU64::new(0),
            last_l_bits: AtomicU32::new(0),
            last_r_bits: AtomicU32::new(0),
            underruns: AtomicU64::new(0),
            samples: UnsafeCell::new(vec![0.0f32; cap * 2].into_boxed_slice()),
        })
    }

    pub(crate) fn logical_capacity(&self) -> u32 {
        self.logical_capacity
    }

    pub(crate) fn queued_frames(&self) -> u32 {
        let w = self.write_pos.load(Ordering::Acquire);
        let r = self.read_pos.load(Ordering::Acquire);
        w.saturating_sub(r).min(u64::from(self.logical_capacity)) as u32
    }

    /// The ring's size the client sees, in frames.
    pub(crate) fn capacity_frames(&self) -> u32 {
        self.logical_capacity
    }

    pub(crate) fn free_frames(&self) -> u32 {
        self.logical_capacity.saturating_sub(self.queued_frames())
    }

    pub(crate) fn read_pos(&self) -> u64 {
        self.read_pos.load(Ordering::Acquire)
    }

    pub(crate) fn set_volume(&self, v: f32) {
        self.volume_bits.store(v.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    }

    pub(crate) fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    pub(crate) fn set_muted(&self, m: bool) {
        self.muted.store(m, Ordering::Relaxed);
    }

    pub(crate) fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }

    /// Resets positions when the stream is stopped (no concurrent reader).
    pub(crate) fn reset(&self) {
        self.write_pos.store(0, Ordering::Release);
        self.read_pos.store(0, Ordering::Release);
        self.last_l_bits.store(0, Ordering::Relaxed);
        self.last_r_bits.store(0, Ordering::Relaxed);
        // SAFETY: only called while AudioUnit / pacer is stopped.
        let buf = unsafe { &mut *self.samples.get() };
        buf.fill(0.0);
    }

    /// Pushes interleaved stereo f32 frames (`frames.len() / 2` frames). Returns frames written.
    pub(crate) fn push_stereo(&self, stereo: &[f32]) -> usize {
        let want = stereo.len() / 2;
        if want == 0 {
            return 0;
        }
        let w = self.write_pos.load(Ordering::Relaxed);
        let r = self.read_pos.load(Ordering::Acquire);
        let avail = self.capacity.saturating_sub(w.saturating_sub(r) as usize);
        let n = want.min(avail);
        if n == 0 {
            return 0;
        }
        // SAFETY: SPSC writer owns `[w..w+n)` disjoint from reader's `[r..w)`.
        let buf = unsafe { &mut *self.samples.get() };
        for i in 0..n {
            let slot = ((w as usize + i) & self.mask) * 2;
            buf[slot] = stereo[i * 2];
            buf[slot + 1] = stereo[i * 2 + 1];
        }
        self.write_pos.store(w + n as u64, Ordering::Release);
        n
    }

    /// Pushes `n` silent stereo frames.
    pub(crate) fn push_silence(&self, n: usize) -> usize {
        if n == 0 {
            return 0;
        }
        let w = self.write_pos.load(Ordering::Relaxed);
        let r = self.read_pos.load(Ordering::Acquire);
        let avail = self.capacity.saturating_sub(w.saturating_sub(r) as usize);
        let count = n.min(avail);
        if count == 0 {
            return 0;
        }
        // SAFETY: SPSC writer owns `[w..w+count)`.
        let buf = unsafe { &mut *self.samples.get() };
        for i in 0..count {
            let slot = ((w as usize + i) & self.mask) * 2;
            buf[slot] = 0.0;
            buf[slot + 1] = 0.0;
        }
        self.write_pos.store(w + count as u64, Ordering::Release);
        count
    }

    /// Consumer side: pulls up to `out_frames` stereo frames into `out`, applying volume/mute
    /// and smoothly decaying any underrun tail (avoiding hard step clicks). Returns
    /// `(frames_pulled, any_non_silent)`.
    fn pull_stereo(&self, out: &mut [f32]) -> (usize, bool) {
        let want = out.len() / 2;
        let w = self.write_pos.load(Ordering::Acquire);
        let r = self.read_pos.load(Ordering::Relaxed);
        let avail = w.saturating_sub(r) as usize;
        let n = want.min(avail);
        let gain = if self.muted.load(Ordering::Relaxed) { 0.0 } else { self.volume() };
        let mut audible = false;
        let mut last_l = f32::from_bits(self.last_l_bits.load(Ordering::Relaxed));
        let mut last_r = f32::from_bits(self.last_r_bits.load(Ordering::Relaxed));
        // SAFETY: SPSC reader owns `[r..r+n)` disjoint from writer's `[w..w+...)`.
        let buf = unsafe { &*self.samples.get() };
        for i in 0..n {
            let slot = ((r as usize + i) & self.mask) * 2;
            let raw_l = buf[slot];
            let raw_r = buf[slot + 1];
            let l = if raw_l.is_finite() { raw_l * gain } else { 0.0 };
            let rr = if raw_r.is_finite() { raw_r * gain } else { 0.0 };
            if l.abs() > 1e-6 || rr.abs() > 1e-6 {
                audible = true;
            }
            out[i * 2] = l;
            out[i * 2 + 1] = rr;
            last_l = l;
            last_r = rr;
        }
        if n < want {
            if w > 0 {
                self.underruns.fetch_add(1, Ordering::Relaxed);
            }
            // Exponential ~1.5 ms de-click decay to zero rather than a hard vertical step.
            const DECAY: f32 = 0.95;
            for i in n..want {
                last_l *= DECAY;
                last_r *= DECAY;
                if last_l.abs() < 1e-6 {
                    last_l = 0.0;
                }
                if last_r.abs() < 1e-6 {
                    last_r = 0.0;
                }
                out[i * 2] = last_l;
                out[i * 2 + 1] = last_r;
            }
        }
        self.last_l_bits.store(last_l.to_bits(), Ordering::Relaxed);
        self.last_r_bits.store(last_r.to_bits(), Ordering::Relaxed);
        if n > 0 {
            self.read_pos.store(r + n as u64, Ordering::Release);
        }
        (n, audible)
    }

    /// Headless fallback drain when no macOS audio hardware is reachable.
    fn drain_fallback(&self, max_frames: usize) -> usize {
        let w = self.write_pos.load(Ordering::Acquire);
        let r = self.read_pos.load(Ordering::Relaxed);
        let n = max_frames.min(w.saturating_sub(r) as usize);
        if n > 0 {
            self.read_pos.store(r + n as u64, Ordering::Release);
        }
        n
    }
}

unsafe extern "C" fn coreaudio_render(
    ref_con: *mut c_void,
    _action_flags: *mut u32,
    _time_stamp: *const c_void,
    _bus_number: u32,
    number_frames: u32,
    data: *mut AudioBufferList,
) -> i32 {
    if ref_con.is_null() || data.is_null() {
        return 0;
    }
    // SAFETY: `ref_con` is `&AudioRing` kept alive by `CoreAudioOutput` until after dispose.
    let ring = unsafe { &*(ref_con as *const AudioRing) };
    ring.callbacks.fetch_add(1, Ordering::Relaxed);
    TOTAL_CALLBACKS.fetch_add(1, Ordering::Relaxed);
    // SAFETY: CoreAudio passes a valid `AudioBufferList` with at least 1 buffer for interleaved stereo.
    let abl = unsafe { &mut *data };
    if abl.number_buffers == 0 {
        return 0;
    }
    let ab = &mut abl.buffers[0];
    if ab.data.is_null() {
        return 0;
    }
    let total_floats = (number_frames as usize * 2).min((ab.data_byte_size as usize) / 4);
    // SAFETY: `ab.data` holds `ab.data_byte_size` writable bytes of float32 stereo PCM.
    let out = unsafe { std::slice::from_raw_parts_mut(ab.data as *mut f32, total_floats) };
    let (pulled, audible) = ring.pull_stereo(out);
    if pulled < (number_frames as usize) && ring.coreaudio_live.load(Ordering::Relaxed) && audible {
        TOTAL_UNDERRUNS.fetch_add(1, Ordering::Relaxed);
    }
    if audible && ring.coreaudio_live.load(Ordering::Relaxed) {
        crate::progress::mark_sound_heard();
    }
    // Live master volume & mute from the Control Center overlay (lock-free, real-time safe).
    if MASTER_MUTED.load(Ordering::Relaxed) {
        out.fill(0.0);
    } else {
        let gain = f32::from_bits(MASTER_VOLUME_BITS.load(Ordering::Relaxed));
        if (gain - 1.0).abs() > 1e-4 {
            for s in out.iter_mut() {
                *s = (*s * gain).clamp(-1.0, 1.0);
            }
        }
    }
    0
}

/// Phase-locked Bresenham pacer for full-period clients (Windows Spatial Audio, 480-frame
/// 10 ms quanta vs CoreAudio's 512-frame ~10.67 ms pulls).
///
/// Advances `signalled_at` by `period_frames` (never discarding the `512 - 480 = 32` frame
/// remainder, which previously drifted 6.7% slow and drained the ring), and rate-limits
/// catch-up signals so the title's mixer is never woken at 500 Hz to push empty quanta.
struct QuantumPacer {
    period_frames: u32,
    target_queued: u32,
    signalled_at: u64,
    last_signal_ms: u64,
}

impl QuantumPacer {
    fn new(period_frames: u32, capacity_frames: u32, initial_read: u64) -> Self {
        let target_queued = (period_frames * 4).min(capacity_frames.saturating_sub(period_frames));
        Self {
            period_frames: period_frames.max(64),
            target_queued,
            signalled_at: initial_read,
            last_signal_ms: 0,
        }
    }

    fn should_signal(&mut self, cur_read: u64, queued: u32, free: u32, now_ms: u64) -> bool {
        if free < self.period_frames {
            return false;
        }
        let period = u64::from(self.period_frames);
        let since = now_ms.saturating_sub(self.last_signal_ms);
        // 1. Exact hardware-clock phase accumulator (15 x 512 == 16 x 480 == 7680 frames).
        let consumed = cur_read.wrapping_sub(self.signalled_at);
        if consumed >= period && since >= 5 {
            self.signalled_at = self.signalled_at.wrapping_add(period);
            // If CoreAudio jumped far ahead after a stall, bound phase lag to 2 quanta so we
            // recover smoothly instead of bursting.
            let max_lag = period * 2;
            if cur_read.wrapping_sub(self.signalled_at) > max_lag {
                self.signalled_at = cur_read.wrapping_sub(max_lag);
            }
            self.last_signal_ms = now_ms;
            return true;
        }
        // 2. Gentle pre-roll / low-water refill (~140 Hz max, never 500 Hz spam that starves
        //    the title's internal mixer and interleaves silent quanta).
        if queued < self.target_queued && since >= 7 {
            if cur_read > self.signalled_at && cur_read.wrapping_sub(self.signalled_at) > period {
                self.signalled_at = cur_read;
            }
            self.last_signal_ms = now_ms;
            return true;
        }
        false
    }
}

/// Live AudioToolbox `DefaultOutput` stream (shared by WASAPI, Spatial Audio, and XAudio2).
pub(crate) struct AudioOutput {
    unit: *mut c_void, // null when running on the headless fallback
    ring: Arc<AudioRing>,
    sample_rate: u32,
    running: Arc<AtomicBool>,
    pacer: Option<std::thread::JoinHandle<()>>,
    event: Arc<AtomicUsize>,
    period_frames: u32,
    require_full_period: bool,
}

// SAFETY: `unit` is only touched under the owning `Mutex` (Start/Stop/Drop).
unsafe impl Send for AudioOutput {}

impl AudioOutput {
    pub(crate) fn new(ring: Arc<AudioRing>, sample_rate: u32, period_frames: u32, event: Arc<AtomicUsize>) -> Self {
        Self::new_with_mode(ring, sample_rate, period_frames, event, false)
    }

    /// Creates a CoreAudio output stream whose event pacer only signals when at least
    /// `quantum_frames` of space are free in the ring (used by Spatial Audio, where
    /// every `BeginUpdatingAudioObjects` cycle produces a full quantum).
    pub(crate) fn new_quantum(
        ring: Arc<AudioRing>,
        sample_rate: u32,
        quantum_frames: u32,
        event: Arc<AtomicUsize>,
    ) -> Self {
        Self::new_with_mode(ring, sample_rate, quantum_frames, event, true)
    }

    fn new_with_mode(
        ring: Arc<AudioRing>,
        sample_rate: u32,
        period_frames: u32,
        event: Arc<AtomicUsize>,
        require_full_period: bool,
    ) -> Self {
        ACTIVE_SAMPLE_RATE.store(sample_rate, Ordering::Relaxed);
        let unit = Self::open_unit(&ring, sample_rate);
        if !unit.is_null() {
            ring.coreaudio_live.store(true, Ordering::Release);
        }
        Self {
            unit,
            ring,
            sample_rate: sample_rate.max(8_000),
            running: Arc::new(AtomicBool::new(false)),
            pacer: None,
            event,
            period_frames: period_frames.max(64),
            require_full_period,
        }
    }

    fn open_unit(ring: &Arc<AudioRing>, sample_rate: u32) -> *mut c_void {
        let desc = AudioComponentDescription {
            component_type: K_AUDIO_UNIT_TYPE_OUTPUT,
            component_sub_type: K_AUDIO_UNIT_SUBTYPE_DEFAULT_OUTPUT,
            component_manufacturer: K_AUDIO_UNIT_MANUFACTURER_APPLE,
            component_flags: 0,
            component_flags_mask: 0,
        };
        // SAFETY: AudioToolbox C calls with valid descriptors and initialized structs.
        unsafe {
            let comp = AudioComponentFindNext(std::ptr::null_mut(), &desc);
            if comp.is_null() {
                return std::ptr::null_mut();
            }
            let mut unit: *mut c_void = std::ptr::null_mut();
            if AudioComponentInstanceNew(comp, &mut unit) != 0 || unit.is_null() {
                return std::ptr::null_mut();
            }
            let asbd = AudioStreamBasicDescription {
                sample_rate: f64::from(sample_rate),
                format_id: K_AUDIO_FORMAT_LINEAR_PCM,
                format_flags: K_AUDIO_FORMAT_FLAG_IS_FLOAT | K_AUDIO_FORMAT_FLAG_IS_PACKED,
                bytes_per_packet: 8,
                frames_per_packet: 1,
                bytes_per_frame: 8,
                channels_per_frame: 2,
                bits_per_channel: 32,
                reserved: 0,
            };
            if AudioUnitSetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_STREAM_FORMAT,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&asbd as *const AudioStreamBasicDescription).cast(),
                size_of::<AudioStreamBasicDescription>() as u32,
            ) != 0
            {
                AudioComponentInstanceDispose(unit);
                return std::ptr::null_mut();
            }
            let cb = AURenderCallbackStruct {
                input_proc: Some(coreaudio_render),
                input_proc_ref_con: Arc::as_ptr(ring) as *mut c_void,
            };
            if AudioUnitSetProperty(
                unit,
                K_AUDIO_UNIT_PROPERTY_SET_RENDER_CALLBACK,
                K_AUDIO_UNIT_SCOPE_INPUT,
                0,
                (&cb as *const AURenderCallbackStruct).cast(),
                size_of::<AURenderCallbackStruct>() as u32,
            ) != 0
            {
                AudioComponentInstanceDispose(unit);
                return std::ptr::null_mut();
            }
            if AudioUnitInitialize(unit) != 0 {
                AudioComponentInstanceDispose(unit);
                return std::ptr::null_mut();
            }
            unit
        }
    }

    pub(crate) fn start(&mut self) -> bool {
        if self.running.swap(true, Ordering::AcqRel) {
            return true;
        }
        let mut live = false;
        if !self.unit.is_null() {
            self.ring.coreaudio_live.store(true, Ordering::Release);
            // SAFETY: initialized AudioUnit owned by `self`.
            let status = unsafe { AudioOutputUnitStart(self.unit) };
            if status == 0 {
                live = true;
                static LOGGED: AtomicBool = AtomicBool::new(false);
                if !LOGGED.swap(true, Ordering::Relaxed) {
                    eprintln!(
                        "calvados: audio: CoreAudio DefaultOutput started ({} Hz, stereo f32, buffer {} frames)",
                        self.sample_rate,
                        self.ring.logical_capacity()
                    );
                }
            } else {
                eprintln!("calvados: audio: AudioOutputUnitStart returned {status}; falling back to silent pacer");
                self.ring.coreaudio_live.store(false, Ordering::Release);
            }
        }
        // Signal immediately if the client registered an event handle and there is room.
        let ev = self.event.load(Ordering::Acquire);
        let ready = if self.require_full_period {
            self.ring.free_frames() >= self.period_frames
        } else {
            self.ring.free_frames() > 0
        };
        if ev != 0 && ready {
            super::sync::signal_event(ev);
        }
        let running = Arc::clone(&self.running);
        let ring = Arc::clone(&self.ring);
        let event = Arc::clone(&self.event);
        let rate = self.sample_rate;
        let period_frames = self.period_frames;
        let require_full_period = self.require_full_period;
        let sleep_ms = if require_full_period {
            2
        } else {
            ((u64::from(period_frames) * 1000) / u64::from(rate)).clamp(4, 20) / 2
        };
        self.pacer = std::thread::Builder::new()
            .name("calvados-audio-pacer".into())
            .spawn(move || {
                let started = Instant::now();
                let mut last_drain = started;
                let mut last_read = ring.read_pos();
                let mut qp = QuantumPacer::new(period_frames, ring.capacity_frames(), last_read);
                let mut last_cb = ring.callbacks.load(Ordering::Acquire);
                let mut last_cb_at = started;
                let mut logged_underruns = 0u64;
                while running.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(sleep_ms.max(1)));
                    if !running.load(Ordering::Acquire) {
                        break;
                    }
                    let cur_cb = ring.callbacks.load(Ordering::Acquire);
                    if cur_cb != last_cb {
                        last_cb = cur_cb;
                        last_cb_at = Instant::now();
                        last_drain = Instant::now();
                    } else if !live || last_cb_at.elapsed() >= Duration::from_millis(120) {
                        // No live CoreAudio pull (no output device or sandboxed test):
                        // drain at nominal rate so clients never stall waiting for space.
                        let elapsed = last_drain.elapsed();
                        let frames = ((elapsed.as_nanos() * u128::from(rate)) / 1_000_000_000) as usize;
                        if frames > 0 {
                            last_drain = Instant::now();
                            ring.drain_fallback(frames);
                        }
                    }
                    let u = ring.underruns.load(Ordering::Relaxed);
                    if u != logged_underruns && (u == 1 || u == 10 || u == 100 || u % 500 == 0) {
                        logged_underruns = u;
                        eprintln!(
                            "calvados: audio: CoreAudio ring underruns={u} (queued={} / {} frames)",
                            ring.queued_frames(),
                            ring.capacity_frames()
                        );
                    }
                    let ev = event.load(Ordering::Acquire);
                    if ev != 0 {
                        let cur_read = ring.read_pos();
                        let should_signal = if require_full_period {
                            let now_ms = started.elapsed().as_millis() as u64;
                            qp.should_signal(cur_read, ring.queued_frames(), ring.free_frames(), now_ms)
                        } else {
                            cur_read != last_read || ring.free_frames() >= period_frames
                        };
                        if should_signal {
                            last_read = cur_read;
                            super::sync::signal_event(ev);
                        }
                    }
                }
            })
            .ok();
        live
    }

    pub(crate) fn stop(&mut self) {
        if !self.running.swap(false, Ordering::AcqRel) {
            return;
        }
        if !self.unit.is_null() {
            // SAFETY: initialized AudioUnit owned by `self`.
            unsafe { AudioOutputUnitStop(self.unit) };
        }
        if let Some(h) = self.pacer.take() {
            let _ = h.join();
        }
    }
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        self.stop();
        if !self.unit.is_null() {
            // SAFETY: stops and disposes the AudioUnit before `self.ring` drops,
            // so `coreaudio_render` can never observe a freed `AudioRing`.
            unsafe {
                AudioUnitUninitialize(self.unit);
                AudioComponentInstanceDispose(self.unit);
            }
            self.unit = std::ptr::null_mut();
        }
    }
}

// ============================================================================
// Sample conversion & multichannel downmix to stereo f32
// ============================================================================

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SampleFormat {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ClientFormat {
    pub(crate) sample_rate: u32,
    pub(crate) channels: u16,
    pub(crate) block_align: u16,
    pub(crate) sample_format: SampleFormat,
}

pub(crate) fn parse_wave_format(p: *const u8) -> Option<ClientFormat> {
    if p.is_null() {
        return None;
    }
    // SAFETY: `WAVEFORMATEX` is 18 bytes.
    let (tag, channels, rate, block_align, bits, cb_size) = unsafe {
        (
            (p as *const u16).read_unaligned(),
            (p.add(2) as *const u16).read_unaligned(),
            (p.add(4) as *const u32).read_unaligned(),
            (p.add(12) as *const u16).read_unaligned(),
            (p.add(14) as *const u16).read_unaligned(),
            (p.add(16) as *const u16).read_unaligned(),
        )
    };
    if channels == 0 || channels > 8 || !(8_000..=192_000).contains(&rate) {
        return None;
    }
    let sample_format = match tag {
        WAVE_FORMAT_IEEE_FLOAT if bits == 32 => SampleFormat::Float32,
        WAVE_FORMAT_PCM => match bits {
            16 => SampleFormat::Pcm16,
            24 => SampleFormat::Pcm24,
            32 => SampleFormat::Pcm32,
            _ => return None,
        },
        WAVE_FORMAT_EXTENSIBLE if cb_size >= 22 => {
            // SubFormat GUID sits at offset 24 of WAVEFORMATEXTENSIBLE.
            // SAFETY: `cb_size >= 22` guarantees 40 bytes total.
            let sub = read_guid(unsafe { p.add(24) })?;
            if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
                SampleFormat::Float32
            } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
                match bits {
                    16 => SampleFormat::Pcm16,
                    24 => SampleFormat::Pcm24,
                    32 => SampleFormat::Pcm32,
                    _ => return None,
                }
            } else {
                return None;
            }
        }
        _ => return None,
    };
    let expected_align = channels * (bits / 8);
    let align = if block_align == 0 { expected_align } else { block_align };
    if align < expected_align {
        return None;
    }
    Some(ClientFormat { sample_rate: rate, channels, block_align: align, sample_format })
}

fn mix_format_bytes() -> [u8; 40] {
    let mut b = [0u8; 40];
    b[0..2].copy_from_slice(&WAVE_FORMAT_EXTENSIBLE.to_le_bytes());
    b[2..4].copy_from_slice(&2u16.to_le_bytes()); // nChannels
    b[4..8].copy_from_slice(&DEFAULT_RATE.to_le_bytes()); // nSamplesPerSec
    b[8..12].copy_from_slice(&(DEFAULT_RATE * 8).to_le_bytes()); // nAvgBytesPerSec
    b[12..14].copy_from_slice(&8u16.to_le_bytes()); // nBlockAlign
    b[14..16].copy_from_slice(&32u16.to_le_bytes()); // wBitsPerSample
    b[16..18].copy_from_slice(&22u16.to_le_bytes()); // cbSize
    b[18..20].copy_from_slice(&32u16.to_le_bytes()); // wValidBitsPerSample
    b[20..24].copy_from_slice(&3u32.to_le_bytes()); // dwChannelMask (FL | FR)
    b[24..40].copy_from_slice(&KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);
    b
}

/// Converts `frames` of `fmt` PCM/float samples into stereo f32 frames (downmixing >2 channels).
pub(crate) fn convert_to_stereo_f32(
    src: &[u8],
    frames: usize,
    channels: usize,
    block_align: usize,
    sample_format: SampleFormat,
    out: &mut Vec<f32>,
) {
    out.clear();
    out.reserve(frames * 2);
    let bps = match sample_format {
        SampleFormat::Float32 | SampleFormat::Pcm32 => 4,
        SampleFormat::Pcm24 => 3,
        SampleFormat::Pcm16 => 2,
    };
    let read_sample = |frame_bytes: &[u8], ch: usize| -> f32 {
        let off = ch * bps;
        if off + bps > frame_bytes.len() {
            return 0.0;
        }
        match sample_format {
            SampleFormat::Float32 => f32::from_le_bytes([
                frame_bytes[off],
                frame_bytes[off + 1],
                frame_bytes[off + 2],
                frame_bytes[off + 3],
            ]),
            SampleFormat::Pcm16 => {
                f32::from(i16::from_le_bytes([frame_bytes[off], frame_bytes[off + 1]])) / 32768.0
            }
            SampleFormat::Pcm24 => {
                let raw = ((i32::from(frame_bytes[off + 2]) << 24)
                    | (i32::from(frame_bytes[off + 1]) << 16)
                    | (i32::from(frame_bytes[off]) << 8))
                    >> 8;
                (raw as f32) / 8_388_608.0
            }
            SampleFormat::Pcm32 => {
                let raw = i32::from_le_bytes([
                    frame_bytes[off],
                    frame_bytes[off + 1],
                    frame_bytes[off + 2],
                    frame_bytes[off + 3],
                ]);
                (raw as f64 / 2_147_483_648.0) as f32
            }
        }
    };
    const SQRT_HALF: f32 = 0.707_106_77;
    for f in 0..frames {
        let base = f * block_align;
        let frame = &src[base..base + block_align];
        let (l, r) = match channels {
            1 => {
                let s = read_sample(frame, 0);
                (s, s)
            }
            2 => (read_sample(frame, 0), read_sample(frame, 1)),
            4 => {
                // FL, FR, BL, BR
                let fl = read_sample(frame, 0);
                let fr = read_sample(frame, 1);
                let bl = read_sample(frame, 2);
                let br = read_sample(frame, 3);
                ((fl + SQRT_HALF * bl).clamp(-1.0, 1.0), (fr + SQRT_HALF * br).clamp(-1.0, 1.0))
            }
            6 => {
                // FL, FR, FC, LFE, BL, BR
                let fl = read_sample(frame, 0);
                let fr = read_sample(frame, 1);
                let fc = read_sample(frame, 2);
                let bl = read_sample(frame, 4);
                let br = read_sample(frame, 5);
                (
                    (fl + SQRT_HALF * fc + SQRT_HALF * bl).clamp(-1.0, 1.0),
                    (fr + SQRT_HALF * fc + SQRT_HALF * br).clamp(-1.0, 1.0),
                )
            }
            8 => {
                // FL, FR, FC, LFE, BL, BR, SL, SR
                let fl = read_sample(frame, 0);
                let fr = read_sample(frame, 1);
                let fc = read_sample(frame, 2);
                let bl = read_sample(frame, 4);
                let br = read_sample(frame, 5);
                let sl = read_sample(frame, 6);
                let sr = read_sample(frame, 7);
                (
                    (fl + SQRT_HALF * (fc + bl + sl)).clamp(-1.0, 1.0),
                    (fr + SQRT_HALF * (fc + br + sr)).clamp(-1.0, 1.0),
                )
            }
            n => {
                let mut l = read_sample(frame, 0);
                let mut r = read_sample(frame, 1);
                for ch in 2..n {
                    let s = read_sample(frame, ch) * SQRT_HALF;
                    if ch % 2 == 0 {
                        l += s;
                    } else {
                        r += s;
                    }
                }
                (l.clamp(-1.0, 1.0), r.clamp(-1.0, 1.0))
            }
        };
        out.push(l);
        out.push(r);
    }
}

// ============================================================================
// Entry point for CoCreateInstance
// ============================================================================

/// Creates WASAPI COM classes requested via `CoCreateInstance`, or returns `None`
/// if `clsid` is not a WASAPI class.
pub fn co_create_instance(clsid: *const u8, iid: *const u8, out: *mut usize) -> Option<HRESULT> {
    let clsid = read_guid(clsid)?;
    if clsid != CLSID_MM_DEVICE_ENUMERATOR {
        return None;
    }
    if out.is_null() {
        return Some(E_POINTER);
    }
    let Some(iid) = read_guid(iid) else {
        return Some(E_INVALIDARG);
    };
    if iid != IID_IUNKNOWN && iid != IID_IMM_DEVICE_ENUMERATOR {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return Some(E_NOINTERFACE);
    }
    let obj = Box::into_raw(Box::new(DeviceEnumerator {
        vtable: &ENUMERATOR_VTBL,
        refs: AtomicU32::new(1),
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    Some(S_OK)
}

// ============================================================================
// IMMDeviceEnumerator
// ============================================================================

#[repr(C)]
struct DeviceEnumerator {
    vtable: &'static Table<8>,
    refs: AtomicU32,
}

static ENUMERATOR_VTBL: Table<8> = Table([
    enum_qi as *const (),
    enum_add_ref as *const (),
    enum_release as *const (),
    enum_audio_endpoints as *const (),
    enum_get_default_audio_endpoint as *const (),
    enum_get_device as *const (),
    enum_register_cb as *const (),
    enum_unregister_cb as *const (),
]);

extern "win64" fn enum_qi(this: *mut DeviceEnumerator, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IMM_DEVICE_ENUMERATOR {
        enum_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn enum_add_ref(this: *mut DeviceEnumerator) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn enum_release(this: *mut DeviceEnumerator) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `co_create_instance`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn enum_audio_endpoints(
    _this: *mut DeviceEnumerator,
    data_flow: u32,
    state_mask: u32,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // eRender = 0, eCapture = 1, eAll = 2
    let count = if (data_flow == 0 || data_flow == 2) && (state_mask & DEVICE_STATE_ACTIVE) != 0 { 1 } else { 0 };
    let coll = Box::into_raw(Box::new(DeviceCollection {
        vtable: &COLLECTION_VTBL,
        refs: AtomicU32::new(1),
        count,
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(coll as usize) };
    S_OK
}

extern "win64" fn enum_get_default_audio_endpoint(
    _this: *mut DeviceEnumerator,
    data_flow: u32,
    _role: u32,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    if data_flow != 0 {
        // No capture endpoint.
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return E_NOTFOUND;
    }
    let dev = Box::into_raw(Box::new(MMDevice { vtable: &DEVICE_VTBL, refs: AtomicU32::new(1) }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(dev as usize) };
    S_OK
}

extern "win64" fn enum_get_device(_this: *mut DeviceEnumerator, id: *const u16, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    if id.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return E_INVALIDARG;
    }
    // SAFETY: NUL-terminated UTF-16 device id.
    let s = unsafe { wstr(id) };
    if s.eq_ignore_ascii_case(DEVICE_ID) {
        let dev = Box::into_raw(Box::new(MMDevice { vtable: &DEVICE_VTBL, refs: AtomicU32::new(1) }));
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(dev as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOTFOUND
}

extern "win64" fn enum_register_cb(_this: *mut DeviceEnumerator, _client: usize) -> HRESULT {
    S_OK
}

extern "win64" fn enum_unregister_cb(_this: *mut DeviceEnumerator, _client: usize) -> HRESULT {
    S_OK
}

// ============================================================================
// IMMDeviceCollection
// ============================================================================

#[repr(C)]
struct DeviceCollection {
    vtable: &'static Table<5>,
    refs: AtomicU32,
    count: u32,
}

static COLLECTION_VTBL: Table<5> = Table([
    coll_qi as *const (),
    coll_add_ref as *const (),
    coll_release as *const (),
    coll_get_count as *const (),
    coll_item as *const (),
]);

extern "win64" fn coll_qi(this: *mut DeviceCollection, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IMM_DEVICE_COLLECTION {
        coll_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn coll_add_ref(this: *mut DeviceCollection) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn coll_release(this: *mut DeviceCollection) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `enum_audio_endpoints`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn coll_get_count(this: *mut DeviceCollection, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live object and non-null out pointer.
    unsafe { out.write_unaligned((*this).count) };
    S_OK
}

extern "win64" fn coll_item(this: *mut DeviceCollection, index: u32, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live object.
    let count = unsafe { (*this).count };
    if index >= count {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return E_INVALIDARG;
    }
    let dev = Box::into_raw(Box::new(MMDevice { vtable: &DEVICE_VTBL, refs: AtomicU32::new(1) }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(dev as usize) };
    S_OK
}

// ============================================================================
// IMMDevice
// ============================================================================

#[repr(C)]
struct MMDevice {
    vtable: &'static Table<7>,
    refs: AtomicU32,
}

static DEVICE_VTBL: Table<7> = Table([
    dev_qi as *const (),
    dev_add_ref as *const (),
    dev_release as *const (),
    dev_activate as *const (),
    dev_open_property_store as *const (),
    dev_get_id as *const (),
    dev_get_state as *const (),
]);

extern "win64" fn dev_qi(this: *mut MMDevice, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IMM_DEVICE {
        dev_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn dev_add_ref(this: *mut MMDevice) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn dev_release(this: *mut MMDevice) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by enumerator / collection.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn dev_activate(
    _this: *mut MMDevice,
    iid: *const u8,
    _cls_ctx: u32,
    _params: usize,
    out: *mut usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IAUDIO_CLIENT || g == IID_IAUDIO_CLIENT2 || g == IID_IAUDIO_CLIENT3 {
        let client = Box::into_raw(Box::new(AudioClient {
            vtable: &AUDIO_CLIENT_VTBL,
            refs: AtomicU32::new(1),
            shared: Arc::new(ClientShared::new()),
        }));
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(client as usize) };
        return S_OK;
    }
    if g == super::spatial::IID_ISPATIAL_AUDIO_CLIENT {
        let client = super::spatial::create_spatial_audio_client();
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(client) };
        return S_OK;
    }
    eprintln!("calvados: wasapi: IMMDevice::Activate unsupported IID {}", fmt_guid(&g));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn dev_open_property_store(_this: *mut MMDevice, _access: u32, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let ps = Box::into_raw(Box::new(PropertyStore { vtable: &PROP_STORE_VTBL, refs: AtomicU32::new(1) }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(ps as usize) };
    S_OK
}

extern "win64" fn dev_get_id(_this: *mut MMDevice, out: *mut *mut u16) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let p = co_task_mem_wstr(DEVICE_ID);
    if p.is_null() {
        return E_OUTOFMEMORY;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(p) };
    S_OK
}

extern "win64" fn dev_get_state(_this: *mut MMDevice, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(DEVICE_STATE_ACTIVE) };
    S_OK
}

// ============================================================================
// IPropertyStore
// ============================================================================

#[repr(C)]
struct PropertyStore {
    vtable: &'static Table<8>,
    refs: AtomicU32,
}

static PROP_STORE_VTBL: Table<8> = Table([
    ps_qi as *const (),
    ps_add_ref as *const (),
    ps_release as *const (),
    ps_get_count as *const (),
    ps_get_at as *const (),
    ps_get_value as *const (),
    ps_set_value as *const (),
    ps_commit as *const (),
]);

extern "win64" fn ps_qi(this: *mut PropertyStore, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IPROPERTY_STORE {
        ps_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn ps_add_ref(this: *mut PropertyStore) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn ps_release(this: *mut PropertyStore) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `dev_open_property_store`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn ps_get_count(_this: *mut PropertyStore, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(3) };
    S_OK
}

extern "win64" fn ps_get_at(_this: *mut PropertyStore, index: u32, out: *mut u8) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let (fmtid, pid) = match index {
        0 => (PKEY_DEVICE_FRIENDLY_NAME_FMTID, PKEY_DEVICE_FRIENDLY_NAME_PID),
        1 => (PKEY_AUDIO_ENGINE_DEVICE_FORMAT_FMTID, PKEY_AUDIO_ENGINE_DEVICE_FORMAT_PID),
        2 => (PKEY_AUDIO_ENDPOINT_FORM_FACTOR_FMTID, PKEY_AUDIO_ENDPOINT_FORM_FACTOR_PID),
        _ => return E_INVALIDARG,
    };
    // SAFETY: `PROPERTYKEY` is 20 bytes: 16-byte GUID + 4-byte pid.
    unsafe {
        std::ptr::copy_nonoverlapping(fmtid.as_ptr(), out, 16);
        (out.add(16) as *mut u32).write_unaligned(pid);
    }
    S_OK
}

extern "win64" fn ps_get_value(_this: *mut PropertyStore, key: *const u8, pv: *mut u8) -> HRESULT {
    if key.is_null() || pv.is_null() {
        return E_POINTER;
    }
    // SAFETY: caller's 24-byte PROPVARIANT and 20-byte PROPERTYKEY.
    unsafe { std::ptr::write_bytes(pv, 0, 24) };
    let Some(fmtid) = read_guid(key) else {
        return E_INVALIDARG;
    };
    // SAFETY: `key` is 20 bytes.
    let pid = unsafe { (key.add(16) as *const u32).read_unaligned() };
    if fmtid == PKEY_DEVICE_FRIENDLY_NAME_FMTID && pid == PKEY_DEVICE_FRIENDLY_NAME_PID {
        let s = co_task_mem_wstr(DEVICE_NAME);
        if s.is_null() {
            return E_OUTOFMEMORY;
        }
        // SAFETY: `PROPVARIANT`: vt at +0, pwszVal at +8.
        unsafe {
            (pv as *mut u16).write_unaligned(VT_LPWSTR);
            (pv.add(8) as *mut usize).write_unaligned(s as usize);
        }
        return S_OK;
    }
    if fmtid == PKEY_AUDIO_ENGINE_DEVICE_FORMAT_FMTID && pid == PKEY_AUDIO_ENGINE_DEVICE_FORMAT_PID {
        let fmt = mix_format_bytes();
        let blob = co_task_mem_alloc(&fmt);
        if blob.is_null() {
            return E_OUTOFMEMORY;
        }
        // SAFETY: `PROPVARIANT`: vt at +0, blob.cbSize at +8, blob.pBlobData at +16.
        unsafe {
            (pv as *mut u16).write_unaligned(VT_BLOB);
            (pv.add(8) as *mut u32).write_unaligned(fmt.len() as u32);
            (pv.add(16) as *mut usize).write_unaligned(blob as usize);
        }
        return S_OK;
    }
    if fmtid == PKEY_AUDIO_ENDPOINT_FORM_FACTOR_FMTID && pid == PKEY_AUDIO_ENDPOINT_FORM_FACTOR_PID {
        // SAFETY: `PROPVARIANT`: vt at +0, ulVal at +8.
        unsafe {
            (pv as *mut u16).write_unaligned(VT_UI4);
            (pv.add(8) as *mut u32).write_unaligned(ENDPOINT_FORM_FACTOR_SPEAKERS);
        }
        return S_OK;
    }
    // Missing property: VT_EMPTY, S_OK.
    // SAFETY: checked non-null.
    unsafe { (pv as *mut u16).write_unaligned(VT_EMPTY) };
    S_OK
}

extern "win64" fn ps_set_value(_this: *mut PropertyStore, _key: *const u8, _pv: *const u8) -> HRESULT {
    E_ACCESSDENIED
}

extern "win64" fn ps_commit(_this: *mut PropertyStore) -> HRESULT {
    S_OK
}

// ============================================================================
// IAudioClient / IAudioClient2 / IAudioClient3 + RenderClient / Clock / Volume
// ============================================================================

struct ClientInner {
    format: Option<ClientFormat>,
    buffer_frames: u32,
    ring: Arc<AudioRing>,
    output: Option<AudioOutput>,
    started: bool,
    staging: Vec<u8>,
    scratch_stereo: Vec<f32>,
    locked_frames: u32,
}

struct ClientShared {
    inner: Mutex<ClientInner>,
    event: Arc<AtomicUsize>,
    start_instant: Instant,
}

impl ClientShared {
    fn new() -> Self {
        Self {
            inner: Mutex::new(ClientInner {
                format: None,
                buffer_frames: 0,
                ring: AudioRing::new(1920),
                output: None,
                started: false,
                staging: Vec::new(),
                scratch_stereo: Vec::new(),
                locked_frames: 0,
            }),
            event: Arc::new(AtomicUsize::new(0)),
            start_instant: Instant::now(),
        }
    }
}

#[repr(C)]
struct AudioClient {
    vtable: &'static Table<21>,
    refs: AtomicU32,
    shared: Arc<ClientShared>,
}

static AUDIO_CLIENT_VTBL: Table<21> = Table([
    ac_qi as *const (),
    ac_add_ref as *const (),
    ac_release as *const (),
    ac_initialize as *const (),
    ac_get_buffer_size as *const (),
    ac_get_stream_latency as *const (),
    ac_get_current_padding as *const (),
    ac_is_format_supported as *const (),
    ac_get_mix_format as *const (),
    ac_get_device_period as *const (),
    ac_start as *const (),
    ac_stop as *const (),
    ac_reset as *const (),
    ac_set_event_handle as *const (),
    ac_get_service as *const (),
    // IAudioClient2
    ac_is_offload_capable as *const (),
    ac_set_client_properties as *const (),
    ac_get_buffer_size_limits as *const (),
    // IAudioClient3
    ac_get_shared_mode_engine_period as *const (),
    ac_get_current_shared_mode_engine_period as *const (),
    ac_initialize_shared_audio_stream as *const (),
]);

extern "win64" fn ac_qi(this: *mut AudioClient, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IAUDIO_CLIENT || g == IID_IAUDIO_CLIENT2 || g == IID_IAUDIO_CLIENT3 {
        ac_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn ac_add_ref(this: *mut AudioClient) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn ac_release(this: *mut AudioClient) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `dev_activate`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn initialize_client(shared: &ClientShared, share_mode: u32, hns_duration: i64, fmt_ptr: *const u8) -> HRESULT {
    if share_mode != AUDCLNT_SHAREMODE_SHARED {
        return AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED;
    }
    let Some(fmt) = parse_wave_format(fmt_ptr) else {
        return AUDCLNT_E_UNSUPPORTED_FORMAT;
    };
    let mut inner = lock(&shared.inner);
    if inner.format.is_some() {
        return AUDCLNT_E_ALREADY_INITIALIZED;
    }
    let period_frames = (fmt.sample_rate / 100).max(64); // 10 ms
    let wanted = if hns_duration <= 0 {
        period_frames * 4
    } else {
        ((hns_duration as u128 * u128::from(fmt.sample_rate) + 9_999_999) / 10_000_000) as u32
    };
    let buffer_frames = wanted.clamp(period_frames, fmt.sample_rate * 2);
    let ring = AudioRing::new(buffer_frames);
    let output = AudioOutput::new(Arc::clone(&ring), fmt.sample_rate, period_frames, Arc::clone(&shared.event));
    inner.staging = vec![0u8; buffer_frames as usize * usize::from(fmt.block_align)];
    inner.scratch_stereo = Vec::with_capacity(buffer_frames as usize * 2);
    inner.buffer_frames = buffer_frames;
    inner.ring = ring;
    inner.output = Some(output);
    inner.format = Some(fmt);
    inner.locked_frames = 0;
    S_OK
}

extern "win64" fn ac_initialize(
    this: *mut AudioClient,
    share_mode: u32,
    _stream_flags: u32,
    hns_duration: i64,
    _hns_periodicity: i64,
    fmt: *const u8,
    _session_guid: *const u8,
) -> HRESULT {
    // SAFETY: live COM object.
    let shared = unsafe { &(*this).shared };
    initialize_client(shared, share_mode, hns_duration, fmt)
}

extern "win64" fn ac_get_buffer_size(this: *mut AudioClient, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(inner.buffer_frames) };
    S_OK
}

extern "win64" fn ac_get_stream_latency(this: *mut AudioClient, out: *mut i64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(DEFAULT_PERIOD_HNS) };
    S_OK
}

extern "win64" fn ac_get_current_padding(this: *mut AudioClient, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    let padding = inner.ring.queued_frames();
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(padding) };
    S_OK
}

extern "win64" fn ac_is_format_supported(
    _this: *mut AudioClient,
    share_mode: u32,
    fmt: *const u8,
    closest: *mut *mut u8,
) -> HRESULT {
    if !closest.is_null() {
        // SAFETY: checked non-null.
        unsafe { closest.write_unaligned(std::ptr::null_mut()) };
    }
    if fmt.is_null() {
        return E_POINTER;
    }
    if share_mode != AUDCLNT_SHAREMODE_SHARED {
        return AUDCLNT_E_UNSUPPORTED_FORMAT;
    }
    if parse_wave_format(fmt).is_some() {
        return S_OK;
    }
    if !closest.is_null() {
        let mix = mix_format_bytes();
        let p = co_task_mem_alloc(&mix);
        if p.is_null() {
            return E_OUTOFMEMORY;
        }
        // SAFETY: checked non-null.
        unsafe { closest.write_unaligned(p) };
        return S_FALSE;
    }
    AUDCLNT_E_UNSUPPORTED_FORMAT
}

extern "win64" fn ac_get_mix_format(_this: *mut AudioClient, out: *mut *mut u8) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let mix = mix_format_bytes();
    let p = co_task_mem_alloc(&mix);
    if p.is_null() {
        return E_OUTOFMEMORY;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(p) };
    S_OK
}

extern "win64" fn ac_get_device_period(_this: *mut AudioClient, default_out: *mut i64, min_out: *mut i64) -> HRESULT {
    if default_out.is_null() && min_out.is_null() {
        return E_POINTER;
    }
    if !default_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { default_out.write_unaligned(DEFAULT_PERIOD_HNS) };
    }
    if !min_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { min_out.write_unaligned(MIN_PERIOD_HNS) };
    }
    S_OK
}

extern "win64" fn ac_start(this: *mut AudioClient) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    if inner.started {
        return AUDCLNT_E_NOT_STOPPED;
    }
    inner.started = true;
    if let Some(out) = inner.output.as_mut() {
        out.start();
    }
    S_OK
}

extern "win64" fn ac_stop(this: *mut AudioClient) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    inner.started = false;
    if let Some(out) = inner.output.as_mut() {
        out.stop();
    }
    S_OK
}

extern "win64" fn ac_reset(this: *mut AudioClient) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    if inner.started {
        return AUDCLNT_E_NOT_STOPPED;
    }
    inner.ring.reset();
    inner.locked_frames = 0;
    S_OK
}

extern "win64" fn ac_set_event_handle(this: *mut AudioClient, event: Handle) -> HRESULT {
    if event == 0 {
        return E_INVALIDARG;
    }
    // SAFETY: live COM object.
    let shared = unsafe { &(*this).shared };
    let inner = lock(&shared.inner);
    if inner.format.is_none() {
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    shared.event.store(event, Ordering::Release);
    S_OK
}

extern "win64" fn ac_get_service(this: *mut AudioClient, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    // SAFETY: live COM object.
    let shared = unsafe { &(*this).shared };
    if lock(&shared.inner).format.is_none() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return AUDCLNT_E_NOT_INITIALIZED;
    }
    if g == IID_IAUDIO_RENDER_CLIENT {
        let rc = Box::into_raw(Box::new(AudioRenderClient {
            vtable: &RENDER_CLIENT_VTBL,
            refs: AtomicU32::new(1),
            shared: Arc::clone(shared),
        }));
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(rc as usize) };
        return S_OK;
    }
    if g == IID_IAUDIO_CLOCK {
        let clk = Box::into_raw(Box::new(AudioClock {
            vtable: &AUDIO_CLOCK_VTBL,
            refs: AtomicU32::new(1),
            shared: Arc::clone(shared),
        }));
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(clk as usize) };
        return S_OK;
    }
    if g == IID_ISIMPLE_AUDIO_VOLUME {
        let vol = Box::into_raw(Box::new(SimpleAudioVolume {
            vtable: &SIMPLE_VOLUME_VTBL,
            refs: AtomicU32::new(1),
            shared: Arc::clone(shared),
        }));
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(vol as usize) };
        return S_OK;
    }
    eprintln!("calvados: wasapi: IAudioClient::GetService unsupported IID {}", fmt_guid(&g));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn ac_is_offload_capable(_this: *mut AudioClient, _cat: u32, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    S_OK
}

extern "win64" fn ac_set_client_properties(_this: *mut AudioClient, props: *const u8) -> HRESULT {
    if props.is_null() { E_POINTER } else { S_OK }
}

extern "win64" fn ac_get_buffer_size_limits(
    _this: *mut AudioClient,
    _fmt: *const u8,
    _event_driven: i32,
    min_out: *mut i64,
    max_out: *mut i64,
) -> HRESULT {
    if !min_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { min_out.write_unaligned(MIN_PERIOD_HNS) };
    }
    if !max_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { max_out.write_unaligned(20_000_000) }; // 2 s
    }
    S_OK
}

extern "win64" fn ac_get_shared_mode_engine_period(
    _this: *mut AudioClient,
    fmt: *const u8,
    def_out: *mut u32,
    fund_out: *mut u32,
    min_out: *mut u32,
    max_out: *mut u32,
) -> HRESULT {
    let rate = parse_wave_format(fmt).map_or(DEFAULT_RATE, |f| f.sample_rate);
    let frames = (rate / 100).max(64);
    for p in [def_out, fund_out, min_out, max_out] {
        if !p.is_null() {
            // SAFETY: checked non-null.
            unsafe { p.write_unaligned(frames) };
        }
    }
    S_OK
}

extern "win64" fn ac_get_current_shared_mode_engine_period(
    this: *mut AudioClient,
    fmt_out: *mut *mut u8,
    frames_out: *mut u32,
) -> HRESULT {
    if !fmt_out.is_null() {
        let hr = ac_get_mix_format(this, fmt_out);
        if hr < 0 {
            return hr;
        }
    }
    if !frames_out.is_null() {
        // SAFETY: checked non-null.
        unsafe { frames_out.write_unaligned(DEFAULT_RATE / 100) };
    }
    S_OK
}

extern "win64" fn ac_initialize_shared_audio_stream(
    this: *mut AudioClient,
    _stream_flags: u32,
    period_frames: u32,
    fmt: *const u8,
    _session_guid: *const u8,
) -> HRESULT {
    let rate = parse_wave_format(fmt).map_or(DEFAULT_RATE, |f| f.sample_rate);
    let hns = if period_frames == 0 {
        DEFAULT_PERIOD_HNS * 4
    } else {
        ((u128::from(period_frames) * 10_000_000) / u128::from(rate)) as i64 * 2
    };
    // SAFETY: live COM object.
    let shared = unsafe { &(*this).shared };
    initialize_client(shared, AUDCLNT_SHAREMODE_SHARED, hns, fmt)
}

// ============================================================================
// IAudioRenderClient
// ============================================================================

#[repr(C)]
struct AudioRenderClient {
    vtable: &'static Table<5>,
    refs: AtomicU32,
    shared: Arc<ClientShared>,
}

static RENDER_CLIENT_VTBL: Table<5> = Table([
    rc_qi as *const (),
    rc_add_ref as *const (),
    rc_release as *const (),
    rc_get_buffer as *const (),
    rc_release_buffer as *const (),
]);

extern "win64" fn rc_qi(this: *mut AudioRenderClient, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IAUDIO_RENDER_CLIENT {
        rc_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn rc_add_ref(this: *mut AudioRenderClient) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn rc_release(this: *mut AudioRenderClient) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `ac_get_service`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn rc_get_buffer(this: *mut AudioRenderClient, num_frames: u32, out: *mut *mut u8) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    let Some(fmt) = inner.format else {
        return AUDCLNT_E_NOT_INITIALIZED;
    };
    let avail = inner.ring.free_frames();
    if num_frames > avail {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(std::ptr::null_mut()) };
        return AUDCLNT_E_BUFFER_TOO_LARGE;
    }
    let bytes = num_frames as usize * usize::from(fmt.block_align);
    if inner.staging.len() < bytes {
        inner.staging.resize(bytes, 0);
    }
    inner.staging[..bytes].fill(0);
    inner.locked_frames = num_frames;
    let ptr = inner.staging.as_mut_ptr();
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(ptr) };
    S_OK
}

extern "win64" fn rc_release_buffer(this: *mut AudioRenderClient, num_frames: u32, flags: u32) -> HRESULT {
    // SAFETY: live COM object.
    let mut inner = lock(unsafe { &(&*this).shared.inner });
    let Some(fmt) = inner.format else {
        return AUDCLNT_E_NOT_INITIALIZED;
    };
    if num_frames > inner.locked_frames {
        return AUDCLNT_E_INVALID_SIZE;
    }
    inner.locked_frames = 0;
    if num_frames == 0 {
        return S_OK;
    }
    if (flags & AUDCLNT_BUFFERFLAGS_SILENT) != 0 {
        inner.ring.push_silence(num_frames as usize);
        return S_OK;
    }
    let ClientInner { staging, scratch_stereo, ring, .. } = &mut *inner;
    convert_to_stereo_f32(
        staging,
        num_frames as usize,
        usize::from(fmt.channels),
        usize::from(fmt.block_align),
        fmt.sample_format,
        scratch_stereo,
    );
    ring.push_stereo(scratch_stereo);
    S_OK
}

// ============================================================================
// IAudioClock
// ============================================================================

#[repr(C)]
struct AudioClock {
    vtable: &'static Table<6>,
    refs: AtomicU32,
    shared: Arc<ClientShared>,
}

static AUDIO_CLOCK_VTBL: Table<6> = Table([
    clk_qi as *const (),
    clk_add_ref as *const (),
    clk_release as *const (),
    clk_get_frequency as *const (),
    clk_get_position as *const (),
    clk_get_characteristics as *const (),
]);

extern "win64" fn clk_qi(this: *mut AudioClock, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IAUDIO_CLOCK {
        clk_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn clk_add_ref(this: *mut AudioClock) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn clk_release(this: *mut AudioClock) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `ac_get_service`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn clk_get_frequency(this: *mut AudioClock, out: *mut u64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let inner = lock(unsafe { &(&*this).shared.inner });
    let rate = inner.format.map_or(DEFAULT_RATE, |f| f.sample_rate);
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(u64::from(rate)) };
    S_OK
}

extern "win64" fn clk_get_position(this: *mut AudioClock, pos_out: *mut u64, qpc_out: *mut u64) -> HRESULT {
    if pos_out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let shared = unsafe { &(*this).shared };
    let played = lock(&shared.inner).ring.read_pos();
    // SAFETY: checked non-null.
    unsafe { pos_out.write_unaligned(played) };
    if !qpc_out.is_null() {
        let hns = (shared.start_instant.elapsed().as_nanos() / 100) as u64;
        // SAFETY: checked non-null.
        unsafe { qpc_out.write_unaligned(hns) };
    }
    S_OK
}

extern "win64" fn clk_get_characteristics(_this: *mut AudioClock, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(AUDIOCLOCK_CHARACTERISTIC_FIXED_FREQ) };
    S_OK
}

// ============================================================================
// ISimpleAudioVolume
// ============================================================================

#[repr(C)]
struct SimpleAudioVolume {
    vtable: &'static Table<7>,
    refs: AtomicU32,
    shared: Arc<ClientShared>,
}

static SIMPLE_VOLUME_VTBL: Table<7> = Table([
    vol_qi as *const (),
    vol_add_ref as *const (),
    vol_release as *const (),
    vol_set_master as *const (),
    vol_get_master as *const (),
    vol_set_mute as *const (),
    vol_get_mute as *const (),
]);

extern "win64" fn vol_qi(this: *mut SimpleAudioVolume, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_ISIMPLE_AUDIO_VOLUME {
        vol_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn vol_add_ref(this: *mut SimpleAudioVolume) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn vol_release(this: *mut SimpleAudioVolume) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `ac_get_service`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

extern "win64" fn vol_set_master(this: *mut SimpleAudioVolume, level: f32, _ctx: *const u8) -> HRESULT {
    if !(0.0..=1.0).contains(&level) {
        return E_INVALIDARG;
    }
    // SAFETY: live COM object.
    lock(unsafe { &(&*this).shared.inner }).ring.set_volume(level);
    S_OK
}

extern "win64" fn vol_get_master(this: *mut SimpleAudioVolume, out: *mut f32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let v = lock(unsafe { &(&*this).shared.inner }).ring.volume();
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(v) };
    S_OK
}

extern "win64" fn vol_set_mute(this: *mut SimpleAudioVolume, mute: i32, _ctx: *const u8) -> HRESULT {
    // SAFETY: live COM object.
    lock(unsafe { &(&*this).shared.inner }).ring.set_muted(mute != 0);
    S_OK
}

extern "win64" fn vol_get_mute(this: *mut SimpleAudioVolume, out: *mut i32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live COM object.
    let m = lock(unsafe { &(&*this).shared.inner }).ring.muted();
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(i32::from(m)) };
    S_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_push_pull_volume_and_audible() {
        let ring = AudioRing::new(256);
        assert_eq!(ring.push_stereo(&[0.5, -0.5, 0.25, -0.25]), 2);
        assert_eq!(ring.queued_frames(), 2);
        ring.set_volume(0.5);
        let mut out = [0.0f32; 6];
        let (n, audible) = ring.pull_stereo(&mut out);
        assert_eq!(n, 2);
        assert!(audible);
        assert_eq!(&out[..4], &[0.25, -0.25, 0.125, -0.125]);
        // Underrun tail decays smoothly instead of hard-stepping to zero.
        assert!((out[4] - 0.125 * 0.95).abs() < 1e-6);
        assert!((out[5] + 0.125 * 0.95).abs() < 1e-6);
        assert_eq!(ring.queued_frames(), 0);
        assert_eq!(ring.read_pos(), 2);

        // Muted samples are silent and not audible.
        ring.set_muted(true);
        ring.push_stereo(&[1.0, 1.0]);
        let (n2, audible2) = ring.pull_stereo(&mut out[..2]);
        assert_eq!(n2, 1);
        assert!(!audible2);
        assert_eq!(&out[..2], &[0.0, 0.0]);
    }

    #[test]
    fn quantum_pacer_locks_512_to_480_without_drift() {
        let cap = 480 * 10;
        let mut p = QuantumPacer::new(480, cap, 0);
        let mut read = 0u64;
        let mut queued = 480 * 5u32; // pre-rolled above target_queued (4 quanta)
        let mut signals = 0u32;
        // Simulate 15 CoreAudio pulls of 512 frames (7680 frames = 160 ms) polled every 2 ms,
        // plus 10 ms tail so the 16th accumulated quantum fires after pull #15.
        for ms in (0u64..=170).step_by(2) {
            let expected_pulls = ((ms as f64 / (512.0 / 48.0)).floor() as u64).min(15);
            let target_read = expected_pulls * 512;
            if target_read > read {
                let delta = (target_read - read) as u32;
                read = target_read;
                queued = queued.saturating_sub(delta);
            }
            if p.should_signal(read, queued, cap - queued, ms + 10) {
                signals += 1;
                queued += 480;
            }
        }
        // 15 pulls * 512 = 7680 frames -> must produce 16 quanta * 480 = 7680 frames (0 drift).
        assert_eq!(signals, 16);
        assert_eq!(queued, 480 * 5);
    }

    #[test]
    fn converts_pcm16_and_downmixes_51() {
        let mut out = Vec::new();
        let pcm16: Vec<u8> = [16384i16, -16384i16].iter().flat_map(|s| s.to_le_bytes()).collect();
        convert_to_stereo_f32(&pcm16, 1, 2, 4, SampleFormat::Pcm16, &mut out);
        assert!((out[0] - 0.5).abs() < 1e-4 && (out[1] + 0.5).abs() < 1e-4);

        // 5.1 (FL, FR, FC, LFE, BL, BR): center-only signal spreads equally to L & R.
        let ch6: Vec<u8> = [0.0f32, 0.0, 1.0, 0.0, 0.0, 0.0].iter().flat_map(|s| s.to_le_bytes()).collect();
        convert_to_stereo_f32(&ch6, 1, 6, 24, SampleFormat::Float32, &mut out);
        assert!((out[0] - 0.707_106_77).abs() < 1e-4 && (out[1] - 0.707_106_77).abs() < 1e-4);
    }
}
