//! AMD FSR frame generation: the second of [`crate::dlssfg`]'s two
//! generators, through AMD's runtime ([`crate::ffx`]), which runs the newest
//! version the card has (FSR 4's frame generation on the cards that have
//! it, else FSR 3.1's frame interpolation). It generates one frame to each
//! of the title's.
//!
//! It is driven by hand (`frame-interpolation-api.md`, "Dispatch frame
//! generation"): AMD's replacement swap chain is not made, since
//! [`crate::dlssfg`] shows and paces the pictures itself. The configuration
//! and the preparation name `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`
//! (the generation has no flags), which keeps the
//! context off the swap chain, as AMD's sample does where it has no
//! replacement swap chain (`fsrapirendermodule.cpp`).
//!
//! A frame of the title's is given to it by three calls, in the order FSR 4
//! requires (`frame-interpolation-ml.md`, "Call order"), all recorded at the
//! title's present on [`crate::dlssfg`]'s list, on the graphics queue
//! (no asynchronous work): the configuration; the preparation, with the
//! frame's depth, motion vectors, jitter and camera, as the title gives
//! them to its own FidelityFX upscaler; and the generation, with the
//! title's picture in and the frame before it out. The three name one
//! frame number, one more than the last frame's: any other step, or a
//! reset, starts the generation anew.
//!
//! The context is not thread-safe (`frame-interpolation-api.md`, "Thread
//! safety"): it is made, used and destroyed under [`crate::dlssfg`]'s lock
//! of its presenting side.

#![cfg_attr(target_os = "macos", allow(dead_code, unused_imports))]

use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::{ID3D12GraphicsCommandList, ID3D12Resource};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT, DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_FORMAT_R16G16B16A16_FLOAT,
};
use windows::core::Interface;

use crate::ffx::{self, Header, OK, Resource};

/// `FfxApiCreateContextFramegenerationFlags`.
const MOTION_VECTORS_AT_OUTPUT: u32 = 1 << 1;
const MOTION_VECTORS_JITTERED: u32 = 1 << 2;
const DEPTH_INVERTED: u32 = 1 << 3;
const HIGH_DYNAMIC_RANGE: u32 = 1 << 5;

/// `FFX_FRAMEGENERATION_FLAG_NO_SWAPCHAIN_CONTEXT_NOTIFY`.
const NO_SWAP_CHAIN: u32 = 1 << 3;

/// `FFX_FRAMEGENERATION_VERSION`: the headers these descriptions are from
/// (4.0.2).
const HEADERS_VERSION: u32 = (4 << 22) | 2;

/// `FfxApiBackbufferTransferFunction`.
const TRANSFER_SRGB: u32 = 0;
const TRANSFER_PQ: u32 = 1;
const TRANSFER_SCRGB: u32 = 2;

/// `ffxCreateContextDescFrameGeneration`.
#[repr(C)]
struct CreateDesc {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

/// `ffxCreateContextDescFrameGenerationVersion`.
#[repr(C)]
struct CreateVersion {
    header: Header,
    version: u32,
}

/// `ffxConfigureDescFrameGeneration`.
#[repr(C)]
struct Configure {
    header: Header,
    swap_chain: *mut c_void,
    present_callback: *const c_void,
    present_callback_context: *mut c_void,
    generation_callback: *const c_void,
    generation_callback_context: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    frame: u64,
}

/// `ffxDispatchDescFrameGenerationPrepareV2`.
#[repr(C)]
struct Prepare {
    header: Header,
    frame: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    frame_ms: f32,
    reset: bool,
    near: f32,
    far: f32,
    fov: f32,
    meters: f32,
    depth: Resource,
    vectors: Resource,
    position: [f32; 3],
    up: [f32; 3],
    right: [f32; 3],
    forward: [f32; 3],
}

/// `ffxDispatchDescFrameGeneration`.
#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    picture: Resource,
    outputs: [Resource; 4],
    count: u32,
    reset: bool,
    transfer: u32,
    luminance: [f32; 2],
    rect: [i32; 4],
    frame: u64,
}

/// `FfxApiEffectMemoryUsage` and `ffxQueryDescFrameGenerationGetGPUMemoryUsage`.
#[repr(C)]
#[derive(Default)]
struct MemoryUsage {
    total: u64,
    aliasable: u64,
}

#[repr(C)]
struct MemoryQuery {
    header: Header,
    usage: *mut MemoryUsage,
}

// The headers' layouts on x64.
const _: () = {
    assert!(std::mem::size_of::<Resource>() == 48);
    assert!(std::mem::size_of::<CreateDesc>() == 40);
    assert!(std::mem::size_of::<Configure>() == 144);
    assert!(std::mem::size_of::<Prepare>() == 232);
    assert!(std::mem::size_of::<Generate>() == 312);
};

/// The context's creation flags for these inputs and pictures; a context
/// is made again when they change.
pub(crate) fn flags(depth_inverted: bool, vectors_jittered: bool, vectors_at_output: bool, picture: DXGI_FORMAT) -> u32 {
    let mut flags = 0;
    for (on, flag) in [
        (depth_inverted, DEPTH_INVERTED),
        (vectors_jittered, MOTION_VECTORS_JITTERED),
        (vectors_at_output, MOTION_VECTORS_AT_OUTPUT),
        (hdr(picture), HIGH_DYNAMIC_RANGE),
    ] {
        if on {
            flags |= flag;
        }
    }
    flags
}

/// The swap chain's colour space is left at DXGI's default, which for a
/// half-float picture is linear scRGB: the one picture format of ours that
/// is high dynamic range.
fn hdr(picture: DXGI_FORMAT) -> bool {
    picture == DXGI_FORMAT_R16G16B16A16_FLOAT
        || (picture == DXGI_FORMAT_R10G10B10A2_UNORM && crate::hdr::hdr_active())
}

fn transfer_and_luminance(picture: DXGI_FORMAT) -> (u32, [f32; 2]) {
    if picture == DXGI_FORMAT_R10G10B10A2_UNORM && crate::hdr::hdr_active() {
        (TRANSFER_PQ, [0.0, 10000.0])
    } else if picture == DXGI_FORMAT_R16G16B16A16_FLOAT {
        (TRANSFER_SCRGB, [0.0, 80.0])
    } else {
        (TRANSFER_SRGB, [0.0, 0.0])
    }
}

/// A frame generation context of the runtime's (AMD FidelityFX on Windows, or
/// Apple D3DMetal MetalFX Frame Interpolation via NGX Feature 11 on macOS).
#[cfg(not(target_os = "macos"))]
pub(crate) struct Context {
    handle: ffx::Context,
    /// The number of the next frame given to it.
    next: AtomicU64,
    /// The version the runtime runs for it, as it names it.
    pub(crate) provider: String,
    /// The card memory it took, in bytes (0: not said).
    pub(crate) memory: u64,
}

#[cfg(target_os = "macos")]
enum MacBackend {
    /// AMD's runtime (`LARP_FSR_PATH`): its context.
    Amd {
        handle: usize,
    },
    MetalFx {
        handle: usize,
        params: usize,
        real_out: ID3D12Resource,
    },
    Mvfi {
        prev: ID3D12Resource,
    },
}

#[cfg(target_os = "macos")]
pub(crate) struct Context {
    backend: MacBackend,
    next: AtomicU64,
    pub(crate) provider: String,
    pub(crate) memory: u64,
}

// SAFETY: the runtime's handle, used under [`crate::dlssfg`]'s lock.
unsafe impl Send for Context {}
// SAFETY: as above.
unsafe impl Sync for Context {}

#[cfg(not(target_os = "macos"))]
impl Drop for Context {
    fn drop(&mut self) {
        amd_destroy(self.handle);
    }
}

#[cfg(target_os = "macos")]
impl Drop for Context {
    fn drop(&mut self) {
        if let MacBackend::Amd { handle } = self.backend {
            amd_destroy(handle as ffx::Context);
            return;
        }
        if let MacBackend::MetalFx { handle, params, .. } = self.backend {
            let Some(ngx) = crate::dlss::ngx() else { return };
            let _held = crate::dlss::lock();
            // SAFETY: handle and params were created by D3DMetal NGX.
            unsafe {
                if handle != 0 {
                    let _ = (ngx.release)(handle as *mut c_void);
                }
                if params != 0 {
                    let _ = (ngx.destroy)(params as *mut crate::dlss::Params);
                }
            }
        }
    }
}

/// What one generation is given.
pub(crate) struct Frame<'a> {
    /// The swap chain the pictures are shown on.
    pub swap_chain: *mut c_void,
    /// Our copies of the frame's depth and motion vectors, in the state of
    /// a shader's read outside the pixel stage.
    pub depth: &'a ID3D12Resource,
    pub vectors: &'a ID3D12Resource,
    /// The title's picture, in the same state; and the generated one's
    /// texture, in the state of unordered access. Each is left as it was.
    pub picture: &'a ID3D12Resource,
    pub output: &'a ID3D12Resource,
    pub size: [u32; 2],
    pub format: DXGI_FORMAT,
    pub render: [u32; 2],
    /// As the title gives them to its upscaler: jitter in render pixels,
    /// the motion vectors' scale to pixels, the two plane distances in its
    /// order and the vertical field of view in radians.
    pub jitter: [f32; 2],
    pub vectors_scale: [f32; 2],
    pub planes: [f32; 2],
    pub fov: f32,
    pub aspect: f32,
    pub depth_inverted: bool,
    pub frame_ms: f32,
    pub reset: bool,
    /// The camera in the world: its position and its unit axes.
    pub position: [f32; 3],
    pub up: [f32; 3],
    pub right: [f32; 3],
    pub forward: [f32; 3],
}

/// AMD's FidelityFX frame generation (FSR 3.1's frame interpolation, or FSR 4's where the card
/// has it), through the runtime `crate::ffx` loads: on Windows the only backend; on macOS the
/// first, where `LARP_FSR_PATH` names AMD's DX12 runtime (loaded by Calvados' PE loader; the
/// runtime calls D3DMetal's device by its Microsoft x64 methods).
/// A context for pictures of `size` and `format`, from inputs of
/// `render` at most, with creation `flags` ([`flags`]).
fn amd_make(size: [u32; 2], format: DXGI_FORMAT, render: [u32; 2], flags: u32) -> Result<(ffx::Context, String, u64), String> {
    ffx::ready_thread();
    let api = ffx::api().ok_or("no FidelityFX runtime")?;
    let mut backend = ffx::backend().ok_or("no host device")?;
    let mut version =
        CreateVersion { header: Header { kind: ffx::CREATE_FRAMEGENERATION_VERSION, next: &mut backend.header }, version: HEADERS_VERSION };
    let mut desc = CreateDesc {
        header: Header { kind: ffx::CREATE_FRAMEGENERATION, next: &mut version.header },
        flags,
        display: size,
        max_render: render,
        format: ffx::surface_format(format),
    };
    let mut handle: ffx::Context = std::ptr::null_mut();
    // SAFETY: a chain of descriptions that live until the call returns;
    // no allocation callbacks.
    let result = unsafe { (api.create)(&mut handle, &mut desc.header, std::ptr::null()) };
    if result != OK || handle.is_null() {
        return Err(format!("the context could not be made (FidelityFX {result})"));
    }
    let provider = ffx::provider(&mut handle).unwrap_or_else(|| "?".to_owned());
    let mut usage = MemoryUsage::default();
    let mut query = MemoryQuery { header: Header::new(ffx::QUERY_FRAMEGENERATION_GPU_MEMORY_USAGE), usage: &mut usage };
    // SAFETY: a context the runtime made; it writes the usage.
    let memory = if unsafe { (api.query)(&mut handle, &mut query.header) } == OK { usage.total } else { 0 };
    Ok((handle, provider, memory))
}

/// Records the generation of the frame before `f`'s picture on `list`;
/// Err: the call that failed and its code.
fn amd_generate(handle: ffx::Context, next: &AtomicU64, list: &ID3D12GraphicsCommandList, f: &Frame) -> Result<(), String> {
    ffx::ready_thread();
    let api = ffx::api().ok_or("no FidelityFX runtime")?;
    let frame = next.fetch_add(1, Relaxed);
    let rect = [0, 0, f.size[0] as i32, f.size[1] as i32];
    let mut handle = handle;
    let configure = Configure {
        header: Header::new(ffx::CONFIGURE_FRAMEGENERATION),
        swap_chain: f.swap_chain,
        present_callback: std::ptr::null(),
        present_callback_context: std::ptr::null_mut(),
        generation_callback: std::ptr::null(),
        generation_callback_context: std::ptr::null_mut(),
        enabled: true,
        allow_async: false,
        hudless: Resource::NONE,
        flags: NO_SWAP_CHAIN,
        only_generated: false,
        rect,
        frame,
    };
    // SAFETY: a context the runtime made and a description that lives
    // until the call returns.
    let result = unsafe { (api.configure)(&mut handle, &configure.header) };
    if result != OK {
        return Err(format!("configuring returned FidelityFX {result}"));
    }
    let prepare = Prepare {
        header: Header::new(ffx::DISPATCH_FRAMEGENERATION_PREPARE_V2),
        frame,
        flags: NO_SWAP_CHAIN,
        list: list.as_raw(),
        render: f.render,
        jitter: f.jitter,
        vectors_scale: f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v }),
        frame_ms: f.frame_ms,
        reset: f.reset,
        near: f.planes[0],
        far: f.planes[1],
        fov: f.fov,
        // As AMD's sample: the runtime's own unit.
        meters: 0.0,
        depth: ffx::resource(f.depth, ffx::STATE_COMPUTE_READ),
        vectors: ffx::resource(f.vectors, ffx::STATE_COMPUTE_READ),
        position: f.position,
        up: f.up,
        right: f.right,
        forward: f.forward,
    };
    // SAFETY: as above; an open list of ours and live textures.
    let result = unsafe { (api.dispatch)(&mut handle, &prepare.header) };
    if result != OK {
        return Err(format!("the preparation returned FidelityFX {result}"));
    }
    let mut outputs = [Resource::NONE; 4];
    outputs[0] = ffx::resource(f.output, ffx::STATE_UNORDERED_ACCESS);
    let (transfer, luminance) = transfer_and_luminance(f.format);
    let generate = Generate {
        header: Header::new(ffx::DISPATCH_FRAMEGENERATION),
        list: list.as_raw(),
        picture: ffx::resource(f.picture, ffx::STATE_COMPUTE_READ),
        outputs,
        count: 1,
        reset: f.reset,
        transfer,
        luminance,
        rect,
        frame,
    };
    // SAFETY: as above.
    let result = unsafe { (api.dispatch)(&mut handle, &generate.header) };
    if result != OK {
        return Err(format!("the generation returned FidelityFX {result}"));
    }
    Ok(())
}

fn amd_destroy(mut handle: ffx::Context) {
    ffx::ready_thread();
    let Some(api) = ffx::api() else { return };
    // SAFETY: a context the runtime made; every list of ours that named it has run.
    let result = unsafe { (api.destroy)(&mut handle, std::ptr::null()) };
    if result != OK {
        tracing::warn!(result, "FSR frame generation: the context could not be destroyed");
    }
}

#[cfg(not(target_os = "macos"))]
impl Context {
    /// A context for pictures of `size` and `format`, from inputs of
    /// `render` at most, with creation `flags` ([`flags`]).
    pub(crate) fn make(size: [u32; 2], format: DXGI_FORMAT, render: [u32; 2], flags: u32) -> Result<Context, String> {
        let (handle, provider, memory) = amd_make(size, format, render, flags)?;
        Ok(Context { handle, next: AtomicU64::new(0), provider, memory })
    }

    /// Records the generation of the frame before `f`'s picture on `list`;
    /// Err: the call that failed and its code.
    pub(crate) fn generate(&self, list: &ID3D12GraphicsCommandList, f: &Frame) -> Result<(), String> {
        amd_generate(self.handle, &self.next, list, f)
    }
}

#[cfg(target_os = "macos")]
mod mvfi {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;

    /// 5 descriptors per dispatch (t0 prev, t1 curr, t2 mv, t3 depth, u0 out) x 32 ring slots.
    const SLOTS: u32 = 32;
    const PER_SLOT: u32 = 5;

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub(super) struct Params {
        pub out_w: u32,
        pub out_h: u32,
        pub mv_w: u32,
        pub mv_h: u32,
        pub mv_scale_x: f32,
        pub mv_scale_y: f32,
        pub depth_inverted: u32,
        pub reset: u32,
    }

    const CONSTANTS: u32 = (size_of::<Params>() / 4) as u32;

    const SHADER: &str = r#"
cbuffer Params : register(b0) {
    uint g_out_w;
    uint g_out_h;
    uint g_mv_w;
    uint g_mv_h;
    float g_mv_scale_x;
    float g_mv_scale_y;
    uint g_depth_inverted;
    uint g_reset;
};

Texture2D<float4> tPrev : register(t0);
Texture2D<float4> tCurr : register(t1);
Texture2D<float2> tMV   : register(t2);
Texture2D<float>  tDepth: register(t3);
RWTexture2D<float4> uOut : register(u0);
SamplerState sLinear : register(s0);

float luma(float3 c) {
    return dot(c, float3(0.299, 0.587, 0.114));
}

[numthreads(8, 8, 1)]
void main(uint3 tid : SV_DispatchThreadID) {
    if (tid.x >= g_out_w || tid.y >= g_out_h) {
        return;
    }
    float2 inv_out = float2(1.0 / max((float)g_out_w, 1.0), 1.0 / max((float)g_out_h, 1.0));
    float2 uv = (float2(tid.xy) + 0.5) * inv_out;
    float4 curr_center = tCurr.SampleLevel(sLinear, uv, 0);
    if (g_reset != 0) {
        uOut[tid.xy] = curr_center;
        return;
    }

    // 5-tap closest-depth cross dilation so moving foreground objects keep crisp edges
    // while cutting full-resolution depth fetches nearly in half on Apple Silicon.
    int2 mv_max = int2(max((int)g_mv_w - 1, 0), max((int)g_mv_h - 1, 0));
    int2 mv_center = clamp(int2(uv * float2((float)g_mv_w, (float)g_mv_h)), int2(0, 0), mv_max);
    int2 best_p = mv_center;
    float best_d = tDepth.Load(int3(mv_center, 0));
    static const int2 kCross[4] = { int2(-1, -1), int2(1, -1), int2(-1, 1), int2(1, 1) };
    [unroll]
    for (int i = 0; i < 4; ++i) {
        int2 q = clamp(mv_center + kCross[i], int2(0, 0), mv_max);
        float d = tDepth.Load(int3(q, 0));
        bool closer = (g_depth_inverted != 0) ? (d > best_d) : (d < best_d);
        if (closer) {
            best_d = d;
            best_p = q;
        }
    }

    float2 raw_mv = tMV.Load(int3(best_p, 0));
    float2 mv_px = raw_mv * float2(g_mv_scale_x, g_mv_scale_y);
    float2 mv_uv = mv_px / float2(max((float)g_mv_w, 1.0), max((float)g_mv_h, 1.0));
    float mv_len = length(mv_uv);

    // Guard against NaN/Inf or scene-cut teleport spikes.
    if (!all(isfinite(mv_uv)) || mv_len > 0.25) {
        uOut[tid.xy] = curr_center;
        return;
    }

    // Midpoint (t = 0.5) bidirectional motion warp.
    float2 uv_prev = clamp(uv + 0.5 * mv_uv, inv_out * 0.5, 1.0 - inv_out * 0.5);
    float2 uv_curr = clamp(uv - 0.5 * mv_uv, inv_out * 0.5, 1.0 - inv_out * 0.5);
    float4 c_prev = tPrev.SampleLevel(sLinear, uv_prev, 0);
    float4 c_curr = tCurr.SampleLevel(sLinear, uv_curr, 0);

    // 5-tap local neighborhood bounds around current pixel to suppress disocclusion ghosting.
    float3 c_min = curr_center.rgb;
    float3 c_max = curr_center.rgb;
    static const float2 kBox[4] = { float2(-1, 0), float2(1, 0), float2(0, -1), float2(0, 1) };
    [unroll]
    for (int j = 0; j < 4; ++j) {
        float3 s = tCurr.SampleLevel(sLinear, clamp(uv + kBox[j] * inv_out, 0.0, 1.0), 0).rgb;
        c_min = min(c_min, s);
        c_max = max(c_max, s);
    }
    float3 margin = max((c_max - c_min) * 0.25, float3(0.04, 0.04, 0.04));
    float3 clamped_prev = clamp(c_prev.rgb, c_min - margin, c_max + margin);
    float out_of_box = length(c_prev.rgb - clamped_prev);
    float disocc = saturate(out_of_box * 6.0);
    float luma_jump = saturate(abs(luma(c_prev.rgb) - luma(c_curr.rgb)) * 2.5 - 0.35);
    float w_curr = lerp(0.5, 0.85, max(disocc, luma_jump * 0.6));

    float3 blended = lerp(c_prev.rgb, c_curr.rgb, w_curr);
    uOut[tid.xy] = float4(blended, curr_center.a);
}
"#;

    pub(super) struct Pass {
        root: ID3D12RootSignature,
        pso: ID3D12PipelineState,
        views: ID3D12DescriptorHeap,
        cpu: usize,
        gpu: u64,
        step: u32,
        next: AtomicU32,
    }

    unsafe impl Send for Pass {}
    unsafe impl Sync for Pass {}

    pub(super) fn srv_format_for_depth(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
        match fmt {
            DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT => DXGI_FORMAT_R32_FLOAT,
            DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
            DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
            DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_D16_UNORM => DXGI_FORMAT_R16_UNORM,
            other => other,
        }
    }

    pub(super) fn color_format(fmt: DXGI_FORMAT) -> DXGI_FORMAT {
        match fmt {
            DXGI_FORMAT_B8G8R8A8_TYPELESS | DXGI_FORMAT_B8G8R8A8_UNORM_SRGB => DXGI_FORMAT_B8G8R8A8_UNORM,
            DXGI_FORMAT_R8G8B8A8_TYPELESS | DXGI_FORMAT_R8G8B8A8_UNORM_SRGB => DXGI_FORMAT_R8G8B8A8_UNORM,
            DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
            DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
            other => other,
        }
    }

    pub(super) fn pass(device: &ID3D12Device) -> Result<&'static Pass, String> {
        static PASS: OnceLock<Result<Pass, String>> = OnceLock::new();
        PASS.get_or_init(|| Pass::new(device)).as_ref().map_err(Clone::clone)
    }

    impl Pass {
        fn new(device: &ID3D12Device) -> Result<Pass, String> {
            let bytecode = crate::host::compile(SHADER, windows::core::s!("main"), windows::core::s!("cs_5_1"))
                .map_err(|e| format!("MVFI shader compile failed: {e}"))?;
            let ranges = [
                D3D12_DESCRIPTOR_RANGE {
                    RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                    NumDescriptors: 4,
                    BaseShaderRegister: 0,
                    RegisterSpace: 0,
                    OffsetInDescriptorsFromTableStart: 0,
                },
                D3D12_DESCRIPTOR_RANGE {
                    RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                    NumDescriptors: 1,
                    BaseShaderRegister: 0,
                    RegisterSpace: 0,
                    OffsetInDescriptorsFromTableStart: 4,
                },
            ];
            let params = [
                crate::host::root_param_constants(0, CONSTANTS),
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                            NumDescriptorRanges: ranges.len() as u32,
                            pDescriptorRanges: ranges.as_ptr(),
                        },
                    },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
            ];
            let sampler = D3D12_STATIC_SAMPLER_DESC {
                Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
                AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
                MipLODBias: 0.0,
                MaxAnisotropy: 1,
                ComparisonFunc: D3D12_COMPARISON_FUNC_NEVER,
                BorderColor: D3D12_STATIC_BORDER_COLOR_TRANSPARENT_BLACK,
                MinLOD: 0.0,
                MaxLOD: f32::MAX,
                ShaderRegister: 0,
                RegisterSpace: 0,
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            };
            let desc = D3D12_ROOT_SIGNATURE_DESC {
                NumParameters: params.len() as u32,
                pParameters: params.as_ptr(),
                NumStaticSamplers: 1,
                pStaticSamplers: &sampler,
                Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
            };
            unsafe {
                let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
                D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                    .map_err(|e| format!("MVFI SerializeRootSignature: {e}"))?;
                let blob = blob.ok_or("MVFI root signature blob null")?;
                let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
                let root: ID3D12RootSignature = device
                    .CreateRootSignature(0, bytes)
                    .map_err(|e| format!("MVFI CreateRootSignature: {e}"))?;
                let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bytecode.as_ptr().cast(), BytecodeLength: bytecode.len() },
                    ..Default::default()
                };
                let pso: ID3D12PipelineState = device
                    .CreateComputePipelineState(&pso_desc)
                    .map_err(|e| format!("MVFI CreateComputePipelineState: {e}"))?;
                std::mem::ManuallyDrop::into_inner(pso_desc.pRootSignature);
                let views: ID3D12DescriptorHeap = device
                    .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                        Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                        NumDescriptors: SLOTS * PER_SLOT,
                        Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                        NodeMask: 0,
                    })
                    .map_err(|e| format!("MVFI CreateDescriptorHeap: {e}"))?;
                let cpu = views.GetCPUDescriptorHandleForHeapStart().ptr;
                let gpu = views.GetGPUDescriptorHandleForHeapStart().ptr;
                let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
                Ok(Pass { root, pso, views, cpu, gpu, step, next: AtomicU32::new(0) })
            }
        }

        pub(super) fn record(
            &self,
            device: &ID3D12Device,
            list: &ID3D12GraphicsCommandList,
            prev: &ID3D12Resource,
            curr: &ID3D12Resource,
            mv: &ID3D12Resource,
            depth: &ID3D12Resource,
            out: &ID3D12Resource,
            params: Params,
        ) {
            let slot = (self.next.fetch_add(1, Relaxed) % SLOTS) * PER_SLOT;
            let cpu_at = |i: u32| D3D12_CPU_DESCRIPTOR_HANDLE {
                ptr: self.cpu + ((slot + i) as usize) * (self.step as usize),
            };
            let gpu = D3D12_GPU_DESCRIPTOR_HANDLE {
                ptr: self.gpu + u64::from(slot) * u64::from(self.step),
            };
            let tex2d_srv = |fmt: DXGI_FORMAT| D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: fmt,
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: 0, ResourceMinLODClamp: 0.0 },
                },
            };
            unsafe {
                let prev_fmt = color_format(prev.GetDesc().Format);
                let curr_fmt = color_format(curr.GetDesc().Format);
                let mv_fmt = color_format(mv.GetDesc().Format);
                let depth_fmt = srv_format_for_depth(depth.GetDesc().Format);
                let out_fmt = color_format(out.GetDesc().Format);
                device.CreateShaderResourceView(prev, Some(&tex2d_srv(prev_fmt)), cpu_at(0));
                device.CreateShaderResourceView(curr, Some(&tex2d_srv(curr_fmt)), cpu_at(1));
                device.CreateShaderResourceView(mv, Some(&tex2d_srv(mv_fmt)), cpu_at(2));
                device.CreateShaderResourceView(depth, Some(&tex2d_srv(depth_fmt)), cpu_at(3));
                let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                    Format: out_fmt,
                    ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                    Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
                    },
                };
                device.CreateUnorderedAccessView(out, None, Some(&uav), cpu_at(4));
                list.SetDescriptorHeaps(&[Some(self.views.clone())]);
                list.SetComputeRootSignature(&self.root);
                list.SetPipelineState(&self.pso);
                list.SetComputeRoot32BitConstants(0, CONSTANTS, (&raw const params).cast(), 0);
                list.SetComputeRootDescriptorTable(1, gpu);
                list.Dispatch(params.out_w.div_ceil(8), params.out_h.div_ceil(8), 1);
            }
        }
    }
}

#[cfg(target_os = "macos")]
impl Context {
    /// `NVSDK_NGX_Feature_FrameGeneration` (implemented by D3DMetal via `MTLFXFrameInterpolator`).
    const NGX_FEATURE_FRAME_GENERATION: i32 = 11;

    /// Creates a frame interpolation context on macOS: uses D3DMetal's native
    /// `MTLFXFrameInterpolator` when `FrameGeneration.Available == 1`, otherwise uses our
    /// GPU Motion-Vector + Depth-Dilated Frame Interpolator (`MVFI 2x`) compute pass.
    pub(crate) fn make(size: [u32; 2], format: DXGI_FORMAT, render: [u32; 2], flags: u32) -> Result<Context, String> {
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;

        // AMD's runtime first, where `LARP_FSR_PATH` names it (optical flow and the title's
        // motion vectors and depth: the interpolation AMD ships).
        if ffx::prepare().is_ok() {
            match amd_make(size, format, render, flags) {
                Ok((handle, provider, memory)) => {
                    tracing::info!(%provider, "FSR frame generation: AMD's runtime");
                    return Ok(Context {
                        backend: MacBackend::Amd { handle: handle as usize },
                        next: AtomicU64::new(0),
                        provider,
                        memory,
                    });
                }
                Err(e) => tracing::warn!(%e, "FSR frame generation: AMD's runtime made no context; the built-in interpolation instead"),
            }
        }

        let host = crate::host::host().ok_or("no host device")?;
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };

        // Prefer D3DMetal's native MetalFX Frame Interpolation when enabled by D3DMetal.
        if crate::dlss::fg_available()
            && let Some(ngx) = crate::dlss::ngx()
        {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: u64::from(size[0]),
                Height: size[1],
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: format,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            let mut real_out: Option<ID3D12Resource> = None;
            if unsafe {
                host.device.CreateCommittedResource(
                    &props,
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                    None,
                    &mut real_out,
                )
            }
            .is_ok()
                && let Some(real_out) = real_out
                && let Ok(list) = host.new_list()
            {
                let mut params = std::ptr::null_mut();
                let mut handle = std::ptr::null_mut();
                let created = {
                    let _held = crate::dlss::lock();
                    let alloc_res = unsafe { (ngx.allocate)(&mut params) };
                    if crate::dlss::succeeded(alloc_res) && !params.is_null() {
                        let map = crate::dlss::Map { params, layout: ngx.layout };
                        map.set_u32(c"Width", size[0]);
                        map.set_u32(c"Height", size[1]);
                        map.set_u32(c"DLSSG.DynamicResolution", 1);
                        let create_res = unsafe {
                            (ngx.create)(list.list.as_raw(), Self::NGX_FEATURE_FRAME_GENERATION, params, &mut handle)
                        };
                        if crate::dlss::succeeded(create_res) && !handle.is_null() {
                            true
                        } else {
                            unsafe { let _ = (ngx.destroy)(params); }
                            false
                        }
                    } else {
                        false
                    }
                };
                if created {
                    list.note_gpu_work();
                    list.close();
                    host.execute(&[&list]);
                    return Ok(Context {
                        backend: MacBackend::MetalFx {
                            handle: handle as usize,
                            params: params as usize,
                            real_out,
                        },
                        next: AtomicU64::new(0),
                        provider: "MetalFX Frame Interpolation".to_owned(),
                        memory: 0,
                    });
                }
            }
        }

        // GPU Motion-Vector + Depth-Dilated Frame Interpolation (MVFI 2x) compute pass.
        let _ = mvfi::pass(&host.device)?;
        let prev_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(size[0]),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: mvfi::color_format(format),
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let mut prev: Option<ID3D12Resource> = None;
        unsafe {
            host.device.CreateCommittedResource(
                &props,
                D3D12_HEAP_FLAG_NONE,
                &prev_desc,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                None,
                &mut prev,
            )
        }
        .map_err(|e| format!("MVFI previous frame texture failed: {e}"))?;
        let prev = prev.ok_or("MVFI previous frame texture was null")?;
        let memory = u64::from(size[0]) * u64::from(size[1]) * 4;
        Ok(Context {
            backend: MacBackend::Mvfi { prev },
            next: AtomicU64::new(0),
            provider: "GPU Motion-Vector Frame Gen (2x)".to_owned(),
            memory,
        })
    }

    /// Records frame interpolation on `list` into `f.output`.
    pub(crate) fn generate(&self, list: &ID3D12GraphicsCommandList, f: &Frame) -> Result<(), String> {
        if let MacBackend::Amd { handle } = &self.backend {
            return amd_generate(*handle as ffx::Context, &self.next, list, f);
        }
        let frame = self.next.fetch_add(1, Relaxed);
        match &self.backend {
            MacBackend::MetalFx { handle, params, real_out } => {
                let ngx = crate::dlss::ngx().ok_or("NGX / MetalFX is not initialized")?;
                let aspect = if f.aspect.is_finite() && f.aspect > 0.0 {
                    f.aspect
                } else {
                    f.size[0] as f32 / f.size[1].max(1) as f32
                };
                let mv_scale = f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v });
                let _held = crate::dlss::lock();
                let map = crate::dlss::Map {
                    params: *params as *mut crate::dlss::Params,
                    layout: ngx.layout,
                };
                map.set_resource(c"DLSSG.Backbuffer", f.picture.as_raw());
                map.set_resource(c"DLSSG.MVecs", f.vectors.as_raw());
                map.set_resource(c"DLSSG.Depth", f.depth.as_raw());
                map.set_resource(c"DLSSG.OutputInterpolated", f.output.as_raw());
                map.set_resource(c"DLSSG.OutputReal", real_out.as_raw());
                map.set_f32(c"DLSSG.CameraNear", f.planes[0]);
                map.set_f32(c"DLSSG.CameraFar", f.planes[1]);
                map.set_f32(c"DLSSG.CameraFOV", f.fov);
                map.set_f32(c"DLSSG.CameraAspectRatio", aspect);
                map.set_i32(c"DLSSG.Reset", i32::from(f.reset || frame == 0));
                map.set_f32(c"DLSSG.MvecScaleX", mv_scale[0]);
                map.set_f32(c"DLSSG.MvecScaleY", mv_scale[1]);
                map.set_i32(c"DLSSG.DepthInverted", i32::from(f.depth_inverted));
                map.set_u32(c"DLSSG.BackbufferSubrectBaseX", 0);
                map.set_u32(c"DLSSG.BackbufferSubrectBaseY", 0);
                map.set_u32(c"DLSSG.DepthSubrectBaseX", 0);
                map.set_u32(c"DLSSG.DepthSubrectBaseY", 0);
                map.set_u32(c"DLSSG.DepthSubrectWidth", f.render[0]);
                map.set_u32(c"DLSSG.DepthSubrectHeight", f.render[1]);
                map.set_u32(c"DLSSG.MVecsSubrectBaseX", 0);
                map.set_u32(c"DLSSG.MVecsSubrectBaseY", 0);
                map.set_f32(c"DLSSG.JitterOffsetX", f.jitter[0]);
                map.set_f32(c"DLSSG.JitterOffsetY", f.jitter[1]);
                map.set_u32(c"DLSSG.EvalFlags", 0);
                map.set_f32(c"DLSSG.CameraRightX", f.right[0]);
                map.set_f32(c"DLSSG.CameraRightY", f.right[1]);
                map.set_f32(c"DLSSG.CameraRightZ", f.right[2]);
                map.set_f32(c"DLSSG.CameraUpX", f.up[0]);
                map.set_f32(c"DLSSG.CameraUpY", f.up[1]);
                map.set_f32(c"DLSSG.CameraUpZ", f.up[2]);
                map.set_f32(c"DLSSG.CameraFwdX", f.forward[0]);
                map.set_f32(c"DLSSG.CameraFwdY", f.forward[1]);
                map.set_f32(c"DLSSG.CameraFwdZ", f.forward[2]);
                map.set_f32(c"DLSSG.CameraPosX", f.position[0]);
                map.set_f32(c"DLSSG.CameraPosY", f.position[1]);
                map.set_f32(c"DLSSG.CameraPosZ", f.position[2]);
                let result = unsafe {
                    (ngx.evaluate)(
                        list.as_raw(),
                        *handle as *const c_void,
                        *params as *const crate::dlss::Params,
                        std::ptr::null(),
                    )
                };
                if !crate::dlss::succeeded(result) {
                    return Err(format!("NGX EvaluateFeature(FrameGeneration) returned {result:#x}"));
                }
                Ok(())
            }
            MacBackend::Amd { .. } => unreachable!("taken above"),
            MacBackend::Mvfi { prev } => {
                use windows::Win32::Graphics::Direct3D12::*;
                let host = crate::host::host().ok_or("no host device")?;
                let pass = mvfi::pass(&host.device)?;
                let mv_desc = unsafe { f.vectors.GetDesc() };
                let mv_scale = f.vectors_scale.map(|v| if v == 0.0 { 1.0 } else { v });
                let params = mvfi::Params {
                    out_w: f.size[0],
                    out_h: f.size[1],
                    mv_w: f.render[0].min(mv_desc.Width as u32).max(1),
                    mv_h: f.render[1].min(mv_desc.Height).max(1),
                    mv_scale_x: mv_scale[0],
                    mv_scale_y: mv_scale[1],
                    depth_inverted: u32::from(f.depth_inverted),
                    reset: u32::from(f.reset || frame == 0),
                };
                pass.record(&host.device, list, prev, f.picture, f.vectors, f.depth, f.output, params);
                // Save current picture into `prev` for the next frame's midpoint interpolation.
                unsafe {
                    list.ResourceBarrier(&[
                        crate::host::transition(
                            prev,
                            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                        ),
                        crate::host::transition(
                            f.picture,
                            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                        ),
                    ]);
                    list.CopyResource(prev, f.picture);
                    list.ResourceBarrier(&[
                        crate::host::transition(
                            prev,
                            D3D12_RESOURCE_STATE_COPY_DEST,
                            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                        ),
                        crate::host::transition(
                            f.picture,
                            D3D12_RESOURCE_STATE_COPY_SOURCE,
                            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                        ),
                    ]);
                }
                Ok(())
            }
        }
    }
}

/// `calvados --fg-test`: frame generation as the title's present runs it, with no title: a
/// context at `size` from `render` inputs (the runtime `LARP_FSR_PATH` names when set, else the
/// built-in interpolation), then `frames` generations from plain inputs, each recorded on a list
/// of ours, run and waited for. Says the provider, the context's memory and each frame's time.
/// A plain 2D texture on the host device, for the self tests.
pub(crate) fn test_texture(
    w: u32,
    h: u32,
    fmt: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT,
    flags: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_FLAGS,
    state: windows::Win32::Graphics::Direct3D12::D3D12_RESOURCE_STATES,
) -> Option<ID3D12Resource> {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    let host = crate::host::host()?;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(w),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: fmt,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: flags,
        ..Default::default()
    };
    let mut r: Option<ID3D12Resource> = None;
    // SAFETY: plain creation.
    unsafe {
        host.device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut r,
        )
    }
    .ok()?;
    r
}

pub fn selftest(size: [u32; 2], render: [u32; 2], frames: u32) -> String {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    let Some(host) = crate::host::host() else { return "no host device".into() };
    let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
    let format = DXGI_FORMAT_R16G16B16A16_FLOAT;
    let (Some(picture), Some(depth), Some(vectors), Some(output)) = (
        test_texture(size[0], size[1], format, D3D12_RESOURCE_FLAG_NONE, read),
        test_texture(render[0], render[1], DXGI_FORMAT_R32_FLOAT, D3D12_RESOURCE_FLAG_NONE, read),
        test_texture(render[0], render[1], DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_NONE, read),
        test_texture(size[0], size[1], format, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS),
    ) else {
        return "textures could not be made".into();
    };
    let t = std::time::Instant::now();
    let ctx = match Context::make(size, format, render, flags(true, false, false, format)) {
        Ok(c) => c,
        Err(e) => return format!("no context: {e}"),
    };
    let mut out = format!(
        "context by {} in {:.0} ms, {:.1} MB of card memory;",
        ctx.provider,
        t.elapsed().as_secs_f64() * 1e3,
        ctx.memory as f64 / 1e6
    );
    eprintln!("fg-test: {out}");
    if let Some(ms) = std::env::var("LARP_FG_TEST_WAIT_MS").ok().and_then(|v| v.parse().ok()) {
        std::thread::sleep(std::time::Duration::from_millis(ms));
    }
    for i in 0..frames {
        let Ok(list) = host.new_list() else { return out + " no list" };
        let f = Frame {
            swap_chain: std::ptr::null_mut(),
            depth: &depth,
            vectors: &vectors,
            picture: &picture,
            output: &output,
            size,
            format,
            render,
            jitter: [0.25, -0.25],
            vectors_scale: [render[0] as f32, render[1] as f32],
            planes: [1000.0, 0.1],
            fov: 1.0,
            aspect: size[0] as f32 / size[1].max(1) as f32,
            depth_inverted: true,
            frame_ms: 33.0,
            reset: i == 0,
            position: [0.0; 3],
            up: [0.0, 1.0, 0.0],
            right: [1.0, 0.0, 0.0],
            forward: [0.0, 0.0, 1.0],
        };
        if let Err(e) = ctx.generate(&list.list, &f) {
            return out + &format!(" frame {i}: {e}");
        }
        list.note_gpu_work();
        for r in [&picture, &depth, &vectors, &output] {
            list.keep(r);
        }
        list.close();
        let t = std::time::Instant::now();
        host.execute(&[&list]);
        out += &format!(" frame {i} {:.2} ms", t.elapsed().as_secs_f64() * 1e3);
    }
    out
}
