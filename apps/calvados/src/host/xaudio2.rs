//! `XAudio2_9.dll` (ordinal #1: `XAudio2Create`) backed by Calvados' CoreAudio
//! output engine (`host::wasapi::{AudioOutput, AudioRing}`).
//!
//! Supports `IXAudio2`, `IXAudio2MasteringVoice`, `IXAudio2SubmixVoice`, and
//! `IXAudio2SourceVoice` with real software mixing (PCM16/24/32 and float32,
//! multichannel downmix, linear resampling, per-voice volume, and buffer callbacks)
//! routed into CoreAudio `DefaultOutput`.
#![allow(non_snake_case)]

use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::wasapi::{AudioOutput, AudioRing, SampleFormat, convert_to_stereo_f32};
use crate::exports;

pub fn exports() -> Vec<super::Export> {
    exports![XAudio2Create]
}

type HRESULT = i32;
type Guid = [u8; 16];

const S_OK: HRESULT = 0;
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;

const XAUDIO2_END_OF_STREAM: u32 = 0x0040;
const XAUDIO2_DEFAULT_CHANNELS: u32 = 0;
const XAUDIO2_DEFAULT_SAMPLERATE: u32 = 0;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let (a, b, c) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a[0], a[1], a[2], a[3], b[0], b[1], c[0], c[1], d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}

const IID_IUNKNOWN: Guid = guid(0x0000_0000, 0x0000, 0x0000, [0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46]);
const IID_IXAUDIO2: Guid = guid(0x2B02_E3CF, 0x2E0B, 0x4EC3, [0xBE, 0x45, 0x1B, 0x2A, 0x3F, 0xE7, 0x21, 0x0D]);
const KSDATAFORMAT_SUBTYPE_PCM: Guid =
    guid(0x0000_0001, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: Guid =
    guid(0x0000_0003, 0x0000, 0x0010, [0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71]);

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

// XAudio2 structs are `#pragma pack(push, 1)` in xaudio2.h.
#[repr(C, packed)]
#[derive(Clone, Copy)]
struct VoiceDetails {
    creation_flags: u32,
    active_flags: u32,
    input_channels: u32,
    input_sample_rate: u32,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct FilterParameters {
    kind: u32,
    frequency: f32,
    one_over_q: f32,
}

impl Default for FilterParameters {
    fn default() -> Self {
        Self { kind: 0, frequency: 1.0, one_over_q: 1.0 }
    }
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct XAudio2Buffer {
    flags: u32,
    audio_bytes: u32,
    audio_data: *const u8,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
    context: usize,
}

#[repr(C, packed)]
#[derive(Clone, Copy)]
struct VoiceState {
    current_buffer_context: usize,
    buffers_queued: u32,
    samples_played: u64,
}

#[repr(C, packed)]
#[derive(Clone, Copy, Default)]
struct PerformanceData {
    audio_cycles_since_last_query: u64,
    total_cycles_since_last_query: u64,
    minimum_cycles_per_quantum: u32,
    maximum_cycles_per_quantum: u32,
    memory_usage_in_bytes: u32,
    current_latency_in_samples: u32,
    glitches_since_engine_started: u32,
    active_source_voice_count: u32,
    total_source_voice_count: u32,
    active_submix_voice_count: u32,
    active_resampler_count: u32,
    active_matrix_mix_count: u32,
    active_xma_source_voices: u32,
    active_xma_streams: u32,
}

#[derive(Clone, Copy)]
struct SrcFormat {
    sample_rate: u32,
    channels: u16,
    block_align: u16,
    sample_format: SampleFormat,
}

fn parse_src_format(p: *const u8) -> Option<SrcFormat> {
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
    if channels == 0 || channels > 8 || !(1_000..=200_000).contains(&rate) {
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
    let expected = channels * (bits / 8);
    let align = if block_align == 0 { expected } else { block_align };
    if align < expected {
        return None;
    }
    Some(SrcFormat { sample_rate: rate, channels, block_align: align, sample_format })
}

// ============================================================================
// Engine & mixer state
// ============================================================================

struct QueuedBuffer {
    stereo: Vec<f32>, // interleaved stereo f32 at source sample rate
    frame_pos: f64,
    context: usize,
    end_of_stream: bool,
    started: bool,
}

struct SourceState {
    format: Mutex<SrcFormat>,
    creation_flags: u32,
    callback: usize, // IXAudio2VoiceCallback*
    volume: AtomicU32,
    freq_ratio: AtomicU32,
    channel_volumes: Mutex<Vec<f32>>,
    filter: Mutex<FilterParameters>,
    playing: AtomicBool,
    destroyed: AtomicBool,
    samples_played: AtomicU64,
    queue: Mutex<VecDeque<QueuedBuffer>>,
}

struct MasterState {
    channels: u32,
    sample_rate: u32,
    ring: Arc<AudioRing>,
    output: Mutex<AudioOutput>,
    volume: AtomicU32,
    channel_volumes: Mutex<Vec<f32>>,
    filter: Mutex<FilterParameters>,
}

struct EngineState {
    running: AtomicBool,
    alive: AtomicBool,
    master: Mutex<Option<Arc<MasterState>>>,
    sources: Mutex<Vec<Arc<SourceState>>>,
    submix_count: AtomicU32,
    mixer: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl EngineState {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            running: AtomicBool::new(true),
            alive: AtomicBool::new(true),
            master: Mutex::new(None),
            sources: Mutex::new(Vec::new()),
            submix_count: AtomicU32::new(0),
            mixer: Mutex::new(None),
        })
    }

    fn ensure_mixer(self: &Arc<Self>) {
        let mut slot = lock(&self.mixer);
        if slot.is_some() {
            return;
        }
        let engine = Arc::clone(self);
        *slot = std::thread::Builder::new()
            .name("calvados-xaudio2-mix".into())
            .spawn(move || {
                // Voice callbacks are title code (`extern "win64"`).
                crate::thread::enter();
                let mut mix_buf = Vec::<f32>::new();
                while engine.alive.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(10));
                    if !engine.running.load(Ordering::Acquire) {
                        continue;
                    }
                    let master = lock(&engine.master).clone();
                    let Some(master) = master else { continue };
                    let quantum = (master.sample_rate / 100).max(64) as usize; // 10 ms
                    if master.ring.free_frames() < quantum as u32 {
                        continue;
                    }
                    mix_buf.clear();
                    mix_buf.resize(quantum * 2, 0.0);

                    let sources: Vec<Arc<SourceState>> = {
                        let mut s = lock(&engine.sources);
                        s.retain(|v| !v.destroyed.load(Ordering::Acquire));
                        s.clone()
                    };

                    let mut any_mixed = false;
                    let mut callbacks: Vec<(usize, CallbackEvent)> = Vec::new();

                    for src in &sources {
                        if !src.playing.load(Ordering::Acquire) {
                            continue;
                        }
                        let vol = f32::from_bits(src.volume.load(Ordering::Relaxed));
                        let ratio = f32::from_bits(src.freq_ratio.load(Ordering::Relaxed)).clamp(0.01, 16.0);
                        let src_rate = lock(&src.format).sample_rate;
                        let step = (f64::from(src_rate) / f64::from(master.sample_rate)) * f64::from(ratio);
                        let mut q = lock(&src.queue);
                        let mut out_i = 0usize;
                        while out_i < quantum {
                            let Some(front) = q.front_mut() else { break };
                            if !front.started {
                                front.started = true;
                                if src.callback != 0 {
                                    callbacks.push((src.callback, CallbackEvent::BufferStart(front.context)));
                                }
                            }
                            let total_frames = front.stereo.len() / 2;
                            if total_frames == 0 || front.frame_pos >= total_frames as f64 {
                                let done = q.pop_front().expect("front");
                                if src.callback != 0 {
                                    callbacks.push((src.callback, CallbackEvent::BufferEnd(done.context)));
                                    if done.end_of_stream {
                                        callbacks.push((src.callback, CallbackEvent::StreamEnd));
                                    }
                                }
                                continue;
                            }
                            let start_pos = front.frame_pos;
                            while out_i < quantum && front.frame_pos < total_frames as f64 {
                                let idx = front.frame_pos as usize;
                                let frac = (front.frame_pos - idx as f64) as f32;
                                let next = (idx + 1).min(total_frames - 1);
                                let l0 = front.stereo[idx * 2];
                                let r0 = front.stereo[idx * 2 + 1];
                                let l1 = front.stereo[next * 2];
                                let r1 = front.stereo[next * 2 + 1];
                                mix_buf[out_i * 2] += (l0 + (l1 - l0) * frac) * vol;
                                mix_buf[out_i * 2 + 1] += (r0 + (r1 - r0) * frac) * vol;
                                front.frame_pos += step;
                                out_i += 1;
                                any_mixed = true;
                            }
                            let advanced = (front.frame_pos - start_pos).max(0.0) as u64;
                            src.samples_played.fetch_add(advanced, Ordering::Relaxed);
                            if front.frame_pos >= total_frames as f64 {
                                let done = q.pop_front().expect("front");
                                if src.callback != 0 {
                                    callbacks.push((src.callback, CallbackEvent::BufferEnd(done.context)));
                                    if done.end_of_stream {
                                        callbacks.push((src.callback, CallbackEvent::StreamEnd));
                                    }
                                }
                            }
                        }
                    }

                    if any_mixed {
                        for s in &mut mix_buf {
                            *s = s.clamp(-1.0, 1.0);
                        }
                        master.ring.push_stereo(&mix_buf);
                    } else {
                        master.ring.push_silence(quantum);
                    }

                    // Fire voice callbacks outside locks.
                    for (cb, ev) in callbacks {
                        fire_voice_callback(cb, ev);
                    }
                }
            })
            .ok();
    }
}

enum CallbackEvent {
    BufferStart(usize),
    BufferEnd(usize),
    StreamEnd,
}

fn fire_voice_callback(cb: usize, ev: CallbackEvent) {
    if cb == 0 {
        return;
    }
    // SAFETY: `cb` is a title `IXAudio2VoiceCallback*` whose first field is its vtable pointer.
    // Slots: 0=OnVoiceProcessingPassStart, 1=OnVoiceProcessingPassEnd, 2=OnStreamEnd,
    // 3=OnBufferStart, 4=OnBufferEnd.
    unsafe {
        let vtbl = *(cb as *const *const usize);
        if vtbl.is_null() {
            return;
        }
        match ev {
            CallbackEvent::StreamEnd => {
                let f: extern "win64" fn(usize) = std::mem::transmute(*vtbl.add(2));
                f(cb);
            }
            CallbackEvent::BufferStart(ctx) => {
                let f: extern "win64" fn(usize, usize) = std::mem::transmute(*vtbl.add(3));
                f(cb, ctx);
            }
            CallbackEvent::BufferEnd(ctx) => {
                let f: extern "win64" fn(usize, usize) = std::mem::transmute(*vtbl.add(4));
                f(cb, ctx);
            }
        }
    }
}

// ============================================================================
// XAudio2Create (XAudio2_9.dll ordinal #1)
// ============================================================================

/// `XAudio2Create(IXAudio2** ppXAudio2, UINT32 Flags, XAUDIO2_PROCESSOR Processor)`
pub extern "win64" fn XAudio2Create(out: *mut usize, _flags: u32, _processor: u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let obj = Box::into_raw(Box::new(XAudio2Obj {
        vtable: &XAUDIO2_VTBL,
        refs: AtomicU32::new(1),
        engine: EngineState::new(),
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(obj as usize) };
    S_OK
}

// ============================================================================
// IXAudio2 (13 slots)
// ============================================================================

#[repr(C)]
struct XAudio2Obj {
    vtable: &'static Table<13>,
    refs: AtomicU32,
    engine: Arc<EngineState>,
}

static XAUDIO2_VTBL: Table<13> = Table([
    xa_qi as *const (),
    xa_add_ref as *const (),
    xa_release as *const (),
    xa_register_cb as *const (),
    xa_unregister_cb as *const (),
    xa_create_source_voice as *const (),
    xa_create_submix_voice as *const (),
    xa_create_mastering_voice as *const (),
    xa_start_engine as *const (),
    xa_stop_engine as *const (),
    xa_commit_changes as *const (),
    xa_get_perf_data as *const (),
    xa_set_debug_config as *const (),
]);

extern "win64" fn xa_qi(this: *mut XAudio2Obj, iid: *const u8, out: *mut usize) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(g) = read_guid(iid) else {
        return E_INVALIDARG;
    };
    if g == IID_IUNKNOWN || g == IID_IXAUDIO2 {
        xa_add_ref(this);
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(this as usize) };
        return S_OK;
    }
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(0) };
    E_NOINTERFACE
}

extern "win64" fn xa_add_ref(this: *mut XAudio2Obj) -> u32 {
    // SAFETY: live COM object.
    unsafe { (*this).refs.fetch_add(1, Ordering::Relaxed) + 1 }
}

extern "win64" fn xa_release(this: *mut XAudio2Obj) -> u32 {
    // SAFETY: live COM object.
    let left = unsafe { (*this).refs.fetch_sub(1, Ordering::AcqRel) } - 1;
    if left == 0 {
        // SAFETY: boxed by `XAudio2Create`.
        let obj = unsafe { Box::from_raw(this) };
        obj.engine.alive.store(false, Ordering::Release);
        obj.engine.running.store(false, Ordering::Release);
        if let Some(m) = lock(&obj.engine.master).take() {
            lock(&m.output).stop();
        }
        if let Some(h) = lock(&obj.engine.mixer).take() {
            let _ = h.join();
        }
    }
    left
}

extern "win64" fn xa_register_cb(_this: *mut XAudio2Obj, _cb: usize) -> HRESULT {
    S_OK
}

extern "win64" fn xa_unregister_cb(_this: *mut XAudio2Obj, _cb: usize) {}

extern "win64" fn xa_create_source_voice(
    this: *mut XAudio2Obj,
    out: *mut usize,
    fmt: *const u8,
    flags: u32,
    _max_freq_ratio: f32,
    callback: usize,
    _send_list: usize,
    _effect_chain: usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let Some(fmt) = parse_src_format(fmt) else {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
        return E_INVALIDARG;
    };
    let state = Arc::new(SourceState {
        format: Mutex::new(fmt),
        creation_flags: flags,
        callback,
        volume: AtomicU32::new(1.0f32.to_bits()),
        freq_ratio: AtomicU32::new(1.0f32.to_bits()),
        channel_volumes: Mutex::new(vec![1.0f32; usize::from(fmt.channels)]),
        filter: Mutex::new(FilterParameters::default()),
        playing: AtomicBool::new(false),
        destroyed: AtomicBool::new(false),
        samples_played: AtomicU64::new(0),
        queue: Mutex::new(VecDeque::new()),
    });
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    lock(&engine.sources).push(Arc::clone(&state));
    let voice = Box::into_raw(Box::new(SourceVoice { vtable: &SOURCE_VOICE_VTBL, state }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(voice as usize) };
    S_OK
}

extern "win64" fn xa_create_submix_voice(
    this: *mut XAudio2Obj,
    out: *mut usize,
    channels: u32,
    sample_rate: u32,
    flags: u32,
    _stage: u32,
    _send_list: usize,
    _effect_chain: usize,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let ch = channels.clamp(1, 8);
    let rate = if sample_rate == 0 { 48_000 } else { sample_rate };
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    engine.submix_count.fetch_add(1, Ordering::Relaxed);
    let voice = Box::into_raw(Box::new(SubmixVoice {
        vtable: &SUBMIX_VOICE_VTBL,
        engine: Arc::clone(engine),
        flags,
        channels: ch,
        sample_rate: rate,
        volume: AtomicU32::new(1.0f32.to_bits()),
        channel_volumes: Mutex::new(vec![1.0f32; ch as usize]),
        filter: Mutex::new(FilterParameters::default()),
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(voice as usize) };
    S_OK
}

extern "win64" fn xa_create_mastering_voice(
    this: *mut XAudio2Obj,
    out: *mut usize,
    input_channels: u32,
    input_sample_rate: u32,
    _flags: u32,
    _device_id: *const u16,
    _effect_chain: usize,
    _category: u32,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let channels = if input_channels == XAUDIO2_DEFAULT_CHANNELS { 2 } else { input_channels.clamp(1, 8) };
    let rate = if input_sample_rate == XAUDIO2_DEFAULT_SAMPLERATE { 48_000 } else { input_sample_rate.clamp(8_000, 192_000) };
    let period = (rate / 100).max(64);
    let ring = AudioRing::new(period * 4);
    let mut output = AudioOutput::new(Arc::clone(&ring), rate, period, Arc::new(AtomicUsize::new(0)));
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    if engine.running.load(Ordering::Acquire) {
        output.start();
    }
    let master = Arc::new(MasterState {
        channels,
        sample_rate: rate,
        ring,
        output: Mutex::new(output),
        volume: AtomicU32::new(1.0f32.to_bits()),
        channel_volumes: Mutex::new(vec![1.0f32; channels as usize]),
        filter: Mutex::new(FilterParameters::default()),
    });
    *lock(&engine.master) = Some(Arc::clone(&master));
    engine.ensure_mixer();
    let voice = Box::into_raw(Box::new(MasteringVoice {
        vtable: &MASTERING_VOICE_VTBL,
        engine: Arc::clone(engine),
        state: master,
    }));
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(voice as usize) };
    S_OK
}

extern "win64" fn xa_start_engine(this: *mut XAudio2Obj) -> HRESULT {
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    engine.running.store(true, Ordering::Release);
    if let Some(m) = lock(&engine.master).as_ref() {
        lock(&m.output).start();
    }
    S_OK
}

extern "win64" fn xa_stop_engine(this: *mut XAudio2Obj) {
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    engine.running.store(false, Ordering::Release);
    if let Some(m) = lock(&engine.master).as_ref() {
        lock(&m.output).stop();
    }
}

extern "win64" fn xa_commit_changes(_this: *mut XAudio2Obj, _op_set: u32) -> HRESULT {
    S_OK
}

extern "win64" fn xa_get_perf_data(this: *mut XAudio2Obj, out: *mut PerformanceData) {
    if out.is_null() {
        return;
    }
    // SAFETY: live COM object.
    let engine = unsafe { &(*this).engine };
    let sources = lock(&engine.sources);
    let active = sources.iter().filter(|s| s.playing.load(Ordering::Relaxed)).count() as u32;
    let perf = PerformanceData {
        current_latency_in_samples: 480,
        active_source_voice_count: active,
        total_source_voice_count: sources.len() as u32,
        active_submix_voice_count: engine.submix_count.load(Ordering::Relaxed),
        ..Default::default()
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(perf) };
}

extern "win64" fn xa_set_debug_config(_this: *mut XAudio2Obj, _cfg: usize, _reserved: usize) {}

// ============================================================================
// Common voice stubs
// ============================================================================

extern "win64" fn voice_ok_1(_: *mut c_void, _: usize) -> HRESULT {
    S_OK
}
extern "win64" fn voice_ok_2(_: *mut c_void, _: u32, _: u32) -> HRESULT {
    S_OK
}
extern "win64" fn voice_get_effect_state(_: *mut c_void, _: u32, out: *mut i32) {
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(0) };
    }
}
extern "win64" fn voice_set_effect_params(_: *mut c_void, _: u32, _: usize, _: u32, _: u32) -> HRESULT {
    S_OK
}
extern "win64" fn voice_get_effect_params(_: *mut c_void, _: u32, _: usize, _: u32) -> HRESULT {
    S_OK
}
extern "win64" fn voice_set_out_filter(_: *mut c_void, _: usize, _: *const FilterParameters, _: u32) -> HRESULT {
    S_OK
}
extern "win64" fn voice_get_out_filter(_: *mut c_void, _: usize, out: *mut FilterParameters) {
    if !out.is_null() {
        // SAFETY: checked non-null.
        unsafe { out.write_unaligned(FilterParameters::default()) };
    }
}
extern "win64" fn voice_set_matrix(_: *mut c_void, _: usize, _: u32, _: u32, _: *const f32, _: u32) -> HRESULT {
    S_OK
}
extern "win64" fn voice_get_matrix(_: *mut c_void, _: usize, src_ch: u32, dst_ch: u32, out: *mut f32) {
    if out.is_null() {
        return;
    }
    let n = (src_ch as usize).saturating_mul(dst_ch as usize);
    for i in 0..n {
        let s = i % src_ch.max(1) as usize;
        let d = i / src_ch.max(1) as usize;
        // SAFETY: caller's `src_ch * dst_ch` float matrix.
        unsafe { out.add(i).write_unaligned(if s == d { 1.0 } else { 0.0 }) };
    }
}

// ============================================================================
// IXAudio2MasteringVoice (20 slots)
// ============================================================================

#[repr(C)]
struct MasteringVoice {
    vtable: &'static Table<20>,
    engine: Arc<EngineState>,
    state: Arc<MasterState>,
}

static MASTERING_VOICE_VTBL: Table<20> = Table([
    mv_get_details as *const (),
    voice_ok_1 as *const (),
    voice_ok_1 as *const (),
    voice_ok_2 as *const (),
    voice_ok_2 as *const (),
    voice_get_effect_state as *const (),
    voice_set_effect_params as *const (),
    voice_get_effect_params as *const (),
    mv_set_filter as *const (),
    mv_get_filter as *const (),
    voice_set_out_filter as *const (),
    voice_get_out_filter as *const (),
    mv_set_volume as *const (),
    mv_get_volume as *const (),
    mv_set_ch_vol as *const (),
    mv_get_ch_vol as *const (),
    voice_set_matrix as *const (),
    voice_get_matrix as *const (),
    mv_destroy as *const (),
    mv_get_channel_mask as *const (),
]);

extern "win64" fn mv_get_details(this: *mut MasteringVoice, out: *mut VoiceDetails) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    // SAFETY: checked non-null.
    unsafe {
        out.write_unaligned(VoiceDetails {
            creation_flags: 0,
            active_flags: 0,
            input_channels: st.channels,
            input_sample_rate: st.sample_rate,
        });
    }
}

extern "win64" fn mv_set_filter(this: *mut MasteringVoice, p: *const FilterParameters, _: u32) -> HRESULT {
    if p.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice and non-null pointer.
    *lock(unsafe { &(&*this).state.filter }) = unsafe { p.read_unaligned() };
    S_OK
}

extern "win64" fn mv_get_filter(this: *mut MasteringVoice, out: *mut FilterParameters) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let f = *lock(unsafe { &(&*this).state.filter });
    unsafe { out.write_unaligned(f) };
}

extern "win64" fn mv_set_volume(this: *mut MasteringVoice, vol: f32, _: u32) -> HRESULT {
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    st.volume.store(vol.to_bits(), Ordering::Relaxed);
    st.ring.set_volume(vol);
    S_OK
}

extern "win64" fn mv_get_volume(this: *mut MasteringVoice, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let v = f32::from_bits(unsafe { (&*this).state.volume.load(Ordering::Relaxed) });
    unsafe { out.write_unaligned(v) };
}

extern "win64" fn mv_set_ch_vol(this: *mut MasteringVoice, ch: u32, vols: *const f32, _: u32) -> HRESULT {
    if vols.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice.
    let mut cv = lock(unsafe { &(&*this).state.channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed `ch` floats.
        cv[i] = unsafe { vols.add(i).read_unaligned() };
    }
    S_OK
}

extern "win64" fn mv_get_ch_vol(this: *mut MasteringVoice, ch: u32, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let cv = lock(unsafe { &(&*this).state.channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed room for `ch` floats.
        unsafe { out.add(i).write_unaligned(cv[i]) };
    }
}

extern "win64" fn mv_destroy(this: *mut MasteringVoice) {
    // SAFETY: boxed by `xa_create_mastering_voice`.
    let mv = unsafe { Box::from_raw(this) };
    lock(&mv.state.output).stop();
    let mut slot = lock(&mv.engine.master);
    if slot.as_ref().is_some_and(|m| Arc::ptr_eq(m, &mv.state)) {
        *slot = None;
    }
}

extern "win64" fn mv_get_channel_mask(this: *mut MasteringVoice, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice.
    let ch = unsafe { (&*this).state.channels };
    let mask = match ch {
        1 => 0x4,  // SPEAKER_FRONT_CENTER
        2 => 0x3,  // SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT
        6 => 0x3F, // 5.1
        8 => 0x63F, // 7.1
        _ => (1u32 << ch.min(16)) - 1,
    };
    // SAFETY: checked non-null.
    unsafe { out.write_unaligned(mask) };
    S_OK
}

// ============================================================================
// IXAudio2SubmixVoice (19 slots)
// ============================================================================

#[repr(C)]
struct SubmixVoice {
    vtable: &'static Table<19>,
    engine: Arc<EngineState>,
    flags: u32,
    channels: u32,
    sample_rate: u32,
    volume: AtomicU32,
    channel_volumes: Mutex<Vec<f32>>,
    filter: Mutex<FilterParameters>,
}

static SUBMIX_VOICE_VTBL: Table<19> = Table([
    sm_get_details as *const (),
    voice_ok_1 as *const (),
    voice_ok_1 as *const (),
    voice_ok_2 as *const (),
    voice_ok_2 as *const (),
    voice_get_effect_state as *const (),
    voice_set_effect_params as *const (),
    voice_get_effect_params as *const (),
    sm_set_filter as *const (),
    sm_get_filter as *const (),
    voice_set_out_filter as *const (),
    voice_get_out_filter as *const (),
    sm_set_volume as *const (),
    sm_get_volume as *const (),
    sm_set_ch_vol as *const (),
    sm_get_ch_vol as *const (),
    voice_set_matrix as *const (),
    voice_get_matrix as *const (),
    sm_destroy as *const (),
]);

extern "win64" fn sm_get_details(this: *mut SubmixVoice, out: *mut VoiceDetails) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let v = unsafe { &*this };
    // SAFETY: checked non-null.
    unsafe {
        out.write_unaligned(VoiceDetails {
            creation_flags: v.flags,
            active_flags: v.flags,
            input_channels: v.channels,
            input_sample_rate: v.sample_rate,
        });
    }
}

extern "win64" fn sm_set_filter(this: *mut SubmixVoice, p: *const FilterParameters, _: u32) -> HRESULT {
    if p.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice and non-null pointer.
    *lock(unsafe { &(*this).filter }) = unsafe { p.read_unaligned() };
    S_OK
}

extern "win64" fn sm_get_filter(this: *mut SubmixVoice, out: *mut FilterParameters) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let f = *lock(unsafe { &(*this).filter });
    unsafe { out.write_unaligned(f) };
}

extern "win64" fn sm_set_volume(this: *mut SubmixVoice, vol: f32, _: u32) -> HRESULT {
    // SAFETY: live voice.
    unsafe { (*this).volume.store(vol.to_bits(), Ordering::Relaxed) };
    S_OK
}

extern "win64" fn sm_get_volume(this: *mut SubmixVoice, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let v = f32::from_bits(unsafe { (*this).volume.load(Ordering::Relaxed) });
    unsafe { out.write_unaligned(v) };
}

extern "win64" fn sm_set_ch_vol(this: *mut SubmixVoice, ch: u32, vols: *const f32, _: u32) -> HRESULT {
    if vols.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice.
    let mut cv = lock(unsafe { &(*this).channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed `ch` floats.
        cv[i] = unsafe { vols.add(i).read_unaligned() };
    }
    S_OK
}

extern "win64" fn sm_get_ch_vol(this: *mut SubmixVoice, ch: u32, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let cv = lock(unsafe { &(*this).channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed room for `ch` floats.
        unsafe { out.add(i).write_unaligned(cv[i]) };
    }
}

extern "win64" fn sm_destroy(this: *mut SubmixVoice) {
    // SAFETY: boxed by `xa_create_submix_voice`.
    let v = unsafe { Box::from_raw(this) };
    v.engine.submix_count.fetch_sub(1, Ordering::Relaxed);
}

// ============================================================================
// IXAudio2SourceVoice (29 slots)
// ============================================================================

#[repr(C)]
struct SourceVoice {
    vtable: &'static Table<29>,
    state: Arc<SourceState>,
}

static SOURCE_VOICE_VTBL: Table<29> = Table([
    sv_get_details as *const (),
    voice_ok_1 as *const (),
    voice_ok_1 as *const (),
    voice_ok_2 as *const (),
    voice_ok_2 as *const (),
    voice_get_effect_state as *const (),
    voice_set_effect_params as *const (),
    voice_get_effect_params as *const (),
    sv_set_filter as *const (),
    sv_get_filter as *const (),
    voice_set_out_filter as *const (),
    voice_get_out_filter as *const (),
    sv_set_volume as *const (),
    sv_get_volume as *const (),
    sv_set_ch_vol as *const (),
    sv_get_ch_vol as *const (),
    voice_set_matrix as *const (),
    voice_get_matrix as *const (),
    sv_destroy as *const (),
    // IXAudio2SourceVoice
    sv_start as *const (),
    sv_stop as *const (),
    sv_submit_buffer as *const (),
    sv_flush_buffers as *const (),
    sv_discontinuity as *const (),
    sv_exit_loop as *const (),
    sv_get_state as *const (),
    sv_set_freq_ratio as *const (),
    sv_get_freq_ratio as *const (),
    sv_set_source_sample_rate as *const (),
]);

extern "win64" fn sv_get_details(this: *mut SourceVoice, out: *mut VoiceDetails) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    let fmt = *lock(&st.format);
    // SAFETY: checked non-null.
    unsafe {
        out.write_unaligned(VoiceDetails {
            creation_flags: st.creation_flags,
            active_flags: st.creation_flags,
            input_channels: u32::from(fmt.channels),
            input_sample_rate: fmt.sample_rate,
        });
    }
}

extern "win64" fn sv_set_filter(this: *mut SourceVoice, p: *const FilterParameters, _: u32) -> HRESULT {
    if p.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice and non-null pointer.
    *lock(unsafe { &(&*this).state.filter }) = unsafe { p.read_unaligned() };
    S_OK
}

extern "win64" fn sv_get_filter(this: *mut SourceVoice, out: *mut FilterParameters) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let f = *lock(unsafe { &(&*this).state.filter });
    unsafe { out.write_unaligned(f) };
}

extern "win64" fn sv_set_volume(this: *mut SourceVoice, vol: f32, _: u32) -> HRESULT {
    // SAFETY: live voice.
    unsafe { (&*this).state.volume.store(vol.to_bits(), Ordering::Relaxed) };
    S_OK
}

extern "win64" fn sv_get_volume(this: *mut SourceVoice, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let v = f32::from_bits(unsafe { (&*this).state.volume.load(Ordering::Relaxed) });
    unsafe { out.write_unaligned(v) };
}

extern "win64" fn sv_set_ch_vol(this: *mut SourceVoice, ch: u32, vols: *const f32, _: u32) -> HRESULT {
    if vols.is_null() {
        return E_POINTER;
    }
    // SAFETY: live voice.
    let mut cv = lock(unsafe { &(&*this).state.channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed `ch` floats.
        cv[i] = unsafe { vols.add(i).read_unaligned() };
    }
    S_OK
}

extern "win64" fn sv_get_ch_vol(this: *mut SourceVoice, ch: u32, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let cv = lock(unsafe { &(&*this).state.channel_volumes });
    for i in 0..(ch as usize).min(cv.len()) {
        // SAFETY: caller passed room for `ch` floats.
        unsafe { out.add(i).write_unaligned(cv[i]) };
    }
}

extern "win64" fn sv_destroy(this: *mut SourceVoice) {
    // SAFETY: boxed by `xa_create_source_voice`.
    let sv = unsafe { Box::from_raw(this) };
    sv.state.playing.store(false, Ordering::Release);
    sv.state.destroyed.store(true, Ordering::Release);
    lock(&sv.state.queue).clear();
}

extern "win64" fn sv_start(this: *mut SourceVoice, _flags: u32, _op_set: u32) -> HRESULT {
    // SAFETY: live voice.
    unsafe { (&*this).state.playing.store(true, Ordering::Release) };
    S_OK
}

extern "win64" fn sv_stop(this: *mut SourceVoice, _flags: u32, _op_set: u32) -> HRESULT {
    // SAFETY: live voice.
    unsafe { (&*this).state.playing.store(false, Ordering::Release) };
    S_OK
}

extern "win64" fn sv_submit_buffer(this: *mut SourceVoice, buf: *const XAudio2Buffer, _wma: usize) -> HRESULT {
    if buf.is_null() {
        return E_POINTER;
    }
    // SAFETY: caller's packed `XAUDIO2_BUFFER`.
    let b = unsafe { buf.read_unaligned() };
    if b.audio_bytes > 0 && b.audio_data.is_null() {
        return E_INVALIDARG;
    }
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    let fmt = *lock(&st.format);
    let total_frames = (b.audio_bytes as usize) / usize::from(fmt.block_align);
    let begin = (b.play_begin as usize).min(total_frames);
    let count = if b.play_length == 0 {
        total_frames - begin
    } else {
        (b.play_length as usize).min(total_frames - begin)
    };
    let mut stereo = Vec::new();
    if count > 0 {
        let byte_off = begin * usize::from(fmt.block_align);
        let byte_len = count * usize::from(fmt.block_align);
        // SAFETY: `b.audio_data` has `b.audio_bytes` readable bytes.
        let slice = unsafe { std::slice::from_raw_parts(b.audio_data.add(byte_off), byte_len) };
        convert_to_stereo_f32(
            slice,
            count,
            usize::from(fmt.channels),
            usize::from(fmt.block_align),
            fmt.sample_format,
            &mut stereo,
        );
    }
    lock(&st.queue).push_back(QueuedBuffer {
        stereo,
        frame_pos: 0.0,
        context: b.context,
        end_of_stream: (b.flags & XAUDIO2_END_OF_STREAM) != 0,
        started: false,
    });
    S_OK
}

extern "win64" fn sv_flush_buffers(this: *mut SourceVoice) -> HRESULT {
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    let contexts: Vec<usize> = {
        let mut q = lock(&st.queue);
        q.drain(..).map(|b| b.context).collect()
    };
    if st.callback != 0 {
        for ctx in contexts {
            fire_voice_callback(st.callback, CallbackEvent::BufferEnd(ctx));
        }
    }
    S_OK
}

extern "win64" fn sv_discontinuity(_this: *mut SourceVoice) -> HRESULT {
    S_OK
}

extern "win64" fn sv_exit_loop(_this: *mut SourceVoice, _op_set: u32) -> HRESULT {
    S_OK
}

extern "win64" fn sv_get_state(this: *mut SourceVoice, out: *mut VoiceState, _flags: u32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice.
    let st = unsafe { &(*this).state };
    let q = lock(&st.queue);
    let ctx = q.front().map_or(0, |b| b.context);
    let queued = q.len() as u32;
    let played = st.samples_played.load(Ordering::Relaxed);
    // SAFETY: checked non-null.
    unsafe {
        out.write_unaligned(VoiceState {
            current_buffer_context: ctx,
            buffers_queued: queued,
            samples_played: played,
        });
    }
}

extern "win64" fn sv_set_freq_ratio(this: *mut SourceVoice, ratio: f32, _op_set: u32) -> HRESULT {
    if !(0.000_1..=1024.0).contains(&ratio) {
        return E_INVALIDARG;
    }
    // SAFETY: live voice.
    unsafe { (&*this).state.freq_ratio.store(ratio.to_bits(), Ordering::Relaxed) };
    S_OK
}

extern "win64" fn sv_get_freq_ratio(this: *mut SourceVoice, out: *mut f32) {
    if out.is_null() {
        return;
    }
    // SAFETY: live voice and non-null pointer.
    let r = f32::from_bits(unsafe { (&*this).state.freq_ratio.load(Ordering::Relaxed) });
    unsafe { out.write_unaligned(r) };
}

extern "win64" fn sv_set_source_sample_rate(this: *mut SourceVoice, rate: u32) -> HRESULT {
    if !(1_000..=200_000).contains(&rate) {
        return E_INVALIDARG;
    }
    // SAFETY: live voice.
    lock(unsafe { &(&*this).state.format }).sample_rate = rate;
    S_OK
}
