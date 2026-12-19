//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

// macOS (Calvados): `windows` and `windows_sys` are bindings with the Microsoft x64 convention,
// so the code below runs unchanged on Apple's D3DMetal and Calvados' Win32 host.
#[cfg(not(windows))]
extern crate calvados_windows as windows;
#[cfg(not(windows))]
extern crate calvados_windows_sys as windows_sys;

mod submitzones;
mod submitahead;
pub mod framewaits;
#[cfg(feature = "aftermath")]
mod aftermath;
mod allocators;
mod askwhy;
mod texheap;
// D3D12 Memory Allocator is built only for Windows (`build.rs`): elsewhere, committed textures.
#[cfg(not(windows))]
mod texheap_committed;
mod barriers;
mod byteviews;
mod cullfirst;
pub mod nvprofile;
mod pix;
mod made;
pub mod meshfallback;
pub mod bench;
mod heaps;
mod sparse;
pub mod cardmem;
mod hostmem;
mod poolheap;
mod ownedslab;
pub mod heapfeed;
/// What ends the host's render passes, counted.
#[cfg(feature = "diagnostics")]
mod passes;
pub mod pager;
pub mod pieces;
/// Streamed mip levels on the card, under handles (in the title's memory's place).
pub mod mips;
mod detile_gpu;
mod bufobj;
/// The title's freed view slots, held back from its pool while lists in flight can name them.
pub mod slotfree;
/// Diagnostics: what each host descriptor shows, and those that show a destroyed object.
mod shows;
/// Diagnostics: the slots a material's texture-index table names, by what each names.
#[cfg(feature = "diagnostics")]
pub mod tableslots;
pub mod bvh;
pub mod dlss;
pub mod dlssfg;
pub mod framewarp;
pub mod rr;
pub(crate) mod mip_bias;
pub mod ffx;
pub mod fsr;
pub mod xess;
pub mod xefg;
mod fsrfg;
pub use fsrfg::selftest as fg_selftest;
pub use ffx::set_thread_setup as set_vendor_thread_setup;
pub mod capture;
pub mod console;
pub mod copyback;
#[cfg(feature = "diagnostics")]
mod constcheck;
#[cfg(feature = "diagnostics")]
pub mod passrec;
#[cfg(feature = "diagnostics")]
mod copystat;
/// The diagnostics build's counting allocator, for the binary to wrap its
/// own in.
#[cfg(feature = "diagnostics")]
pub use copystat::Counting;
pub mod descriptor;
pub mod device;
mod draw;
mod drivercache;
pub mod dxgi;
pub mod fence;
pub mod frame;
pub mod hdr;
mod finals;
pub mod cardzones;
mod fillclose;
mod formatviews;
mod halves;
mod host;
mod indirect;
pub mod list;
#[cfg(feature = "diagnostics")]
mod loopreport;
pub mod object;
pub mod overlay;
mod perf_flags;
pub mod pipeline;
mod primitive;
pub mod query;
pub mod queue;
mod queues;
pub mod reflex;
pub mod streamline;
pub mod regions;
mod residency;
pub mod resource;
pub mod root;
pub mod rootsize;
mod renderopt;
mod rt;

/// Live-enables (`true`) or bypasses (`false`, binds empty TLAS & skips per-frame TLAS/BLAS refits)
/// hardware ray queries on the next frame.
pub fn rt_set_live_trace(enabled: bool) {
    rt::set_live_trace(enabled);
}

/// True when live hardware ray queries are active (not bypassed and `LARP_RT` is not `off`).
pub fn rt_live_trace() -> bool {
    rt::live_trace()
}

/// Sets the live RT dynamic BLAS/TLAS update rate (`1` = every frame, `2..=4` = every Nth frame).
pub fn rt_set_update_rate(rate: u32) {
    rt::set_update_rate(rate);
}

/// Current live RT dynamic BLAS/TLAS update rate (`1..=4`).
pub fn rt_update_rate() -> u32 {
    rt::update_rate()
}

/// True when startup hardware BVH building is enabled (`LARP_RT` is not `off`).
pub fn rt_bvh_enabled() -> bool {
    rt::bvh_enabled()
}

/// Live-updates the frame-interval hitch warning threshold in milliseconds (`0` disables).
pub fn set_hitch_threshold_ms(ms: u32) {
    host::set_hitch_threshold_ms(ms);
}

/// Current frame-interval hitch warning threshold in milliseconds (`0` = disabled).
pub fn hitch_threshold_ms() -> u32 {
    host::hitch_threshold_ms()
}
mod sampler;
pub mod shader_cache;
pub mod shader_replace;
pub mod sharpen;
mod memory;
mod shadow;
mod safecopy;
mod staging;
#[cfg(feature = "diagnostics")]
mod nullviews;
#[cfg(feature = "diagnostics")]
mod skinstat;
pub mod signature;
pub mod texevents;
#[cfg(feature = "diagnostics")]
mod pickwatch;
#[cfg(feature = "diagnostics")]
mod texlevels;
mod texture;
mod titleviews;
mod planes;
mod stall;
pub mod streamed;
pub mod tablefill;
mod vmcalls;
mod watch;
pub mod wcheap;
pub mod wcdemand;
#[cfg(feature = "diagnostics")]
mod writers;

pub use host::{
    alt_enter, ask_display_mode, display_mode_status, on_background_thread, on_every_report,
    on_failure, on_frame_thread, set_frame_threads,
    on_report, on_window_input, window_input,
};
pub use hostmem::title_wc_heap;
pub use watch::set_view_test;
pub use dxgi::set_display_size;
pub use titleviews::title_memory_view;
/// For the runtime's changes of mapping (`larp-hle` xmem): `f`, a call
/// that maps (`unmap` false) or takes away (true) a view of title memory,
/// timed with our own memory-map calls in diagnostics builds.
pub fn mapping_call<T>(unmap: bool, f: impl FnOnce() -> T) -> T {
    let _zone = if unmap {
        larp_tracy::zone!("title memory: unmap a view")
    } else {
        larp_tracy::zone!("title memory: map a view")
    };
    vmcalls::timed(f, |_| if unmap { vmcalls::Vm::Unmap } else { vmcalls::Vm::Map })
}
/// The runtime's memory-map calls other than mapping a view into a
/// placeholder and taking one away ([`mapping_call`]).
#[derive(Clone, Copy)]
pub enum MappingCall {
    /// Splitting a placeholder around a range before mapping a view there,
    /// or joining the placeholders a range lies over.
    Split,
}
/// For the runtime's other memory-map calls: `f`, a call of kind `kind`,
/// timed with our own memory-map calls in diagnostics builds; `ok` says
/// whether it did what it was asked (a split that failed is counted apart).
pub fn mapping_call_of<T>(kind: MappingCall, f: impl FnOnce() -> T, ok: impl FnOnce(&T) -> bool) -> T {
    let _zone = match kind {
        MappingCall::Split => larp_tracy::zone!("title memory: split a placeholder"),
    };
    vmcalls::timed(f, |r| match kind {
        MappingCall::Split if ok(r) => vmcalls::Vm::Split,
        MappingCall::Split => vmcalls::Vm::SplitFailed,
    })
}
/// Diagnostics, for the runtime's changes of mapping: counts `n` under
/// `what` (0 scattered mappings, 1 their pages, 2 their runs of addresses
/// that follow one another, 3 pages mapped where they are shown already,
/// 4 placeholder splits not made as the range was known to be one
/// placeholder, 5 of those mappings failing all the same).
pub fn mapping_note(what: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    vmcalls::mapping_note(what, n);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (what, n);
}
/// Where a change of title memory's mapping comes from ([`mapping_change`]).
#[derive(Clone, Copy)]
pub enum MappingOrigin {
    /// `XMemMapPhysicalPages` called by `XMemMapPhysicalPagesScatter`, page
    /// by page.
    Scatter,
    /// `XMemMapPhysicalPages` called by the title, returning to `at`; the
    /// title's image is at `image` (0 unknown).
    Title { at: usize, image: usize },
}
/// Diagnostics: one change of title memory's mapping from `origin`, mapping
/// (`map`) or clearing `pages` pages.
pub fn mapping_change(origin: MappingOrigin, map: bool, pages: u64) {
    #[cfg(feature = "diagnostics")]
    vmcalls::mapping_change(origin, map, pages);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (origin, map, pages);
}
pub use watch::{
    ViewShort, kernel_write_begins, kernel_wrote, title_memory_reading, title_memory_remapped,
    title_memory_remapping,
    title_memory_view_again, title_memory_view_call, title_memory_view_cut, title_memory_view_short,
};

fn enabled_by_default(name: &str) -> bool {
    !std::env::var(name).is_ok_and(|value| {
        let value = value.trim();
        value == "0" || value.eq_ignore_ascii_case("off")
    })
}

/// Makes the host device and larp-gpu's own pipelines outside any title and says how each
/// went (a platform's `--gpu-selftest`): the in-process shader compiler, the indirect
/// argument clamp and the GPU mip detile, which failed in-game on macOS with an empty error.
pub fn selftest() {
    eprintln!("host device: {}", if host::host().is_some() { "made" } else { "none" });
    let cs = "RWStructuredBuffer<uint> o : register(u0);\n[numthreads(64,1,1)] void main(uint3 t : SV_DispatchThreadID) { o[t.x] = t.x * 2; }\n";
    match host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")) {
        Ok(b) => eprintln!("D3DCompile in process: {} bytes", b.len()),
        Err(e) => eprintln!("D3DCompile in process: failed: {:#010x} {e}", e.code().0 as u32),
    }
    eprintln!("argument clamp pipeline: {}", indirect::selftest());
    eprintln!("mip detile pipeline: {}", detile_gpu::selftest());
    eprintln!("ray tracing structure build: {}", rt::selftest());
    eprintln!("NGX / MetalFX upscaler + FG: {}", dlss::selftest());
    eprintln!("formats (R9G9B9E5 / R32G32B32): {}", formats_selftest());
    eprintln!("hardware probes (RayQuery / R32->R9 alias / MetalFX pixels / mesh ring UAV): {}", hardware_probes_selftest());
}

fn formats_selftest() -> String {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    let Some(host) = host::host() else {
        return "no host device".to_owned();
    };
    let fmt_info = |f: DXGI_FORMAT| -> (u32, u32) {
        let mut s = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: f, ..Default::default() };
        let ok = unsafe {
            host.device
                .CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut s).cast(), size_of_val(&s) as u32)
                .is_ok()
        };
        if ok { (s.Support1.0 as u32, s.Support2.0 as u32) } else { (0, 0) }
    };
    let (f67_1, f67_2) = fmt_info(DXGI_FORMAT_R9G9B9E5_SHAREDEXP);
    let (f6_1, f6_2) = fmt_info(DXGI_FORMAT_R32G32B32_FLOAT);
    let (f86_1, _) = fmt_info(DXGI_FORMAT_B5G5R5A1_UNORM);
    let (f115_1, _) = fmt_info(DXGI_FORMAT_B4G4R4A4_UNORM);

    // Live GPU test 1: UAV write to R9G9B9E5_SHAREDEXP (format 67) and read back raw u32 bits.
    let r9_uav = (|| -> Result<u32, String> {
        let cs = "RWTexture2D<float4> o : register(u0);\n[numthreads(1,1,1)] void main(uint3 t : SV_DispatchThreadID) { o[t.xy] = float4(1.0, 0.5, 0.25, 1.0); }\n";
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .map_err(|e| format!("compile: {e}"))?;
        let range = D3D12_DESCRIPTOR_RANGE {
            RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
            NumDescriptors: 1,
            BaseShaderRegister: 0,
            RegisterSpace: 0,
            OffsetInDescriptorsFromTableStart: 0,
        };
        let param = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 1,
                    pDescriptorRanges: &range,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let rdesc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: &param, ..Default::default() };
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("rs blob: {e}"))?;
            let blob = blob.ok_or("rs blob null")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, bytes).map_err(|e| format!("rs: {e}"))?;
            let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc.as_ptr().cast(), BytecodeLength: bc.len() },
                ..Default::default()
            };
            let pso: ID3D12PipelineState = host.device.CreateComputePipelineState(&pso_desc).map_err(|e| format!("pso: {e}"))?;
            std::mem::ManuallyDrop::into_inner(pso_desc.pRootSignature);
            let def = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let tdesc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: 4,
                Height: 4,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_R9G9B9E5_SHAREDEXP,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            let mut tex: Option<ID3D12Resource> = None;
            host.device
                .CreateCommittedResource(&def, D3D12_HEAP_FLAG_NONE, &tdesc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut tex)
                .map_err(|e| format!("tex: {e}"))?;
            let tex = tex.ok_or("tex null")?;
            let rb_props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let rb_desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256 * 4,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: DXGI_FORMAT_UNKNOWN,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut rb: Option<ID3D12Resource> = None;
            host.device
                .CreateCommittedResource(&rb_props, D3D12_HEAP_FLAG_NONE, &rb_desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut rb)
                .map_err(|e| format!("rb: {e}"))?;
            let rb = rb.ok_or("rb null")?;
            let heap: ID3D12DescriptorHeap = host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            }).map_err(|e| format!("heap: {e}"))?;
            host.device.CreateUnorderedAccessView(&tex, None, None, heap.GetCPUDescriptorHandleForHeapStart());
            let list = host.new_list().map_err(|e| format!("list: {e}"))?;
            list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
            list.list.Dispatch(1, 1, 1);
            let bar = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::ManuallyDrop::new(Some(tex.clone())),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    }),
                },
            };
            list.list.ResourceBarrier(&[bar]);
            let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            host.device.GetCopyableFootprints(&tdesc, 0, 1, 0, Some(&mut fp), None, None, None);
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(rb.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp },
            };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
            list.note_gpu_work();
            list.close();
            host.execute(&[&list]);
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("map: {e}"))?;
            let val = *(p as *const u32);
            rb.Unmap(0, None);
            Ok(val)
        }
    })();

    // Live GPU test 2: R32G32B32_FLOAT typed buffer SRV readback of element 0 and element 1.
    let rgb32 = (|| -> Result<[f32; 6], String> {
        let cs = "Buffer<float3> b : register(t0); RWStructuredBuffer<float> o : register(u0);\n[numthreads(1,1,1)] void main() { float3 a = b[0]; float3 c = b[1]; o[0]=a.x; o[1]=a.y; o[2]=a.z; o[3]=c.x; o[4]=c.y; o[5]=c.z; }\n";
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1"))
            .map_err(|e| format!("compile: {e}"))?;
        let ranges = [
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 0,
            },
            D3D12_DESCRIPTOR_RANGE {
                RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV,
                NumDescriptors: 1,
                BaseShaderRegister: 0,
                RegisterSpace: 0,
                OffsetInDescriptorsFromTableStart: 1,
            },
        ];
        let param = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: 2,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        };
        let rdesc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: &param, ..Default::default() };
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("rs blob: {e}"))?;
            let blob = blob.ok_or("rs blob null")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            let root: ID3D12RootSignature = host.device.CreateRootSignature(0, bytes).map_err(|e| format!("rs: {e}"))?;
            let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc.as_ptr().cast(), BytecodeLength: bc.len() },
                ..Default::default()
            };
            let pso: ID3D12PipelineState = host.device.CreateComputePipelineState(&pso_desc).map_err(|e| format!("pso: {e}"))?;
            std::mem::ManuallyDrop::into_inner(pso_desc.pRootSignature);
            let up = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_UPLOAD, ..Default::default() };
            let def = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let rb_p = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let mkbuf = |props, flags, state| -> Result<ID3D12Resource, String> {
                let d = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: 256,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_UNKNOWN,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: flags,
                    ..Default::default()
                };
                let mut r = None;
                host.device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &d, state, None, &mut r).map_err(|e| format!("buf: {e}"))?;
                r.ok_or_else(|| "buf null".to_owned())
            };
            let src = mkbuf(up, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
            let mut p = std::ptr::null_mut();
            src.Map(0, None, Some(&mut p)).map_err(|e| format!("map: {e}"))?;
            let data: [f32; 6] = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
            std::ptr::copy_nonoverlapping(data.as_ptr(), p.cast::<f32>(), 6);
            src.Unmap(0, None);
            let out = mkbuf(def, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
            let rb = mkbuf(rb_p, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
            let heap: ID3D12DescriptorHeap = host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            }).map_err(|e| format!("heap: {e}"))?;
            let step = host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let base = heap.GetCPUDescriptorHandleForHeapStart().ptr;
            let srv = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: DXGI_FORMAT_R32G32B32_FLOAT,
                ViewDimension: D3D12_SRV_DIMENSION_BUFFER,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_SRV { FirstElement: 0, NumElements: 2, StructureByteStride: 0, Flags: D3D12_BUFFER_SRV_FLAG_NONE },
                },
            };
            #[cfg(target_os = "macos")]
            let _expanded_keep = crate::descriptor::host::expand_rgb32_typed_srv(
                data.as_ptr() as u64,
                size_of_val(&data) as u64,
                &srv,
                DXGI_FORMAT_R32G32B32A32_FLOAT,
                D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base },
            )
            .ok_or_else(|| "expand_rgb32_typed_srv failed".to_owned())?;
            #[cfg(not(target_os = "macos"))]
            host.device.CreateShaderResourceView(&src, Some(&srv), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base });
            let uav = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: DXGI_FORMAT_UNKNOWN,
                ViewDimension: D3D12_UAV_DIMENSION_BUFFER,
                Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                    Buffer: D3D12_BUFFER_UAV { FirstElement: 0, NumElements: 6, StructureByteStride: 4, CounterOffsetInBytes: 0, Flags: D3D12_BUFFER_UAV_FLAG_NONE },
                },
            };
            host.device.CreateUnorderedAccessView(&out, None, Some(&uav), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base + step });
            let list = host.new_list().map_err(|e| format!("list: {e}"))?;
            list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
            list.list.Dispatch(1, 1, 1);
            let bar = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                        pResource: std::mem::ManuallyDrop::new(Some(out.clone())),
                        Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                        StateBefore: D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                        StateAfter: D3D12_RESOURCE_STATE_COPY_SOURCE,
                    }),
                },
            };
            list.list.ResourceBarrier(&[bar]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 24);
            list.note_gpu_work();
            list.close();
            host.execute(&[&list]);
            let mut rp = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut rp)).map_err(|e| format!("rb map: {e}"))?;
            let mut got = [0.0f32; 6];
            std::ptr::copy_nonoverlapping(rp.cast::<f32>(), got.as_mut_ptr(), 6);
            rb.Unmap(0, None);
            Ok(got)
        }
    })();

    format!(
        "f67=({f67_1:#x},{f67_2:#x}) f6=({f6_1:#x},{f6_2:#x}) f86={f86_1:#x} f115={f115_1:#x} | R9G9B9E5_UAV={r9_uav:#x?} | R32G32B32_SRV={rgb32:?}"
    )
}

fn hardware_probes_selftest() -> String {
    use windows::Win32::Graphics::Direct3D12::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::core::Interface;
    let Some(host) = host::host() else {
        return "no host device".to_owned();
    };

    let make_buf = |ht: D3D12_HEAP_TYPE, bytes: u64, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES| -> Result<ID3D12Resource, String> {
        let props = D3D12_HEAP_PROPERTIES { Type: ht, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: flags,
            ..Default::default()
        };
        let mut r = None;
        unsafe { host.device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r) }
            .map_err(|e| format!("buf({bytes}): {e}"))?;
        r.ok_or_else(|| "buf null".to_owned())
    };
    let make_tex = |w: u32, h: u32, fmt: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES| -> Result<ID3D12Resource, String> {
        let props = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(w),
            Height: h,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: fmt,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: flags,
            ..Default::default()
        };
        let mut r = None;
        unsafe { host.device.CreateCommittedResource(&props, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r) }
            .map_err(|e| format!("tex({w}x{h} f{}): {e}", fmt.0))?;
        r.ok_or_else(|| "tex null".to_owned())
    };
    let transition = |res: &ID3D12Resource, before: D3D12_RESOURCE_STATES, after: D3D12_RESOURCE_STATES| D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: std::mem::ManuallyDrop::new(Some(res.clone())),
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    };
    let uav_bar = |res: Option<&ID3D12Resource>| D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: std::mem::ManuallyDrop::new(res.cloned()),
            }),
        },
    };
    let make_root = |params: &[D3D12_ROOT_PARAMETER]| -> Result<ID3D12RootSignature, String> {
        let rdesc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: params.len() as u32,
            pParameters: params.as_ptr(),
            ..Default::default()
        };
        unsafe {
            let mut blob = None;
            D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)
                .map_err(|e| format!("rs blob: {e}"))?;
            let blob = blob.ok_or("rs blob null")?;
            let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            host.device.CreateRootSignature(0, bytes).map_err(|e| format!("rs: {e}"))
        }
    };
    let make_cs_pso = |root: &ID3D12RootSignature, bc: &[u8]| -> Result<ID3D12PipelineState, String> {
        unsafe {
            let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc.as_ptr().cast(), BytecodeLength: bc.len() },
                ..Default::default()
            };
            let pso = host.device.CreateComputePipelineState(&desc).map_err(|e| format!("cs pso: {e}"));
            let _ = std::mem::ManuallyDrop::into_inner(desc.pRootSignature);
            pso
        }
    };

    // Probe 1: Live RayQuery triangle hit test (BLAS + TLAS + cs_6_5 RayQuery).
    let ray_query = (|| -> Result<[f32; 5], String> {
        let device5: ID3D12Device5 = host.device.cast().map_err(|e| format!("device5: {e}"))?;
        let cs = r#"
RaytracingAccelerationStructure tlas : register(t0);
RWStructuredBuffer<float> o : register(u0);
[numthreads(1,1,1)]
void main() {
    RayDesc r0; r0.Origin = float3(0.25, 0.25, 0.0); r0.TMin = 0.001; r0.Direction = float3(0, 0, 1); r0.TMax = 10.0;
    RayQuery<RAY_FLAG_NONE> q0;
    q0.TraceRayInline(tlas, RAY_FLAG_NONE, 0xFF, r0);
    while (q0.Proceed()) {}
    o[0] = (float)q0.CommittedStatus();
    o[1] = q0.CommittedRayT();
    float2 b0 = q0.CommittedTriangleBarycentrics();
    o[2] = b0.x; o[3] = b0.y;
    RayDesc r1; r1.Origin = float3(5.0, 5.0, 0.0); r1.TMin = 0.001; r1.Direction = float3(0, 0, 1); r1.TMax = 10.0;
    RayQuery<RAY_FLAG_NONE> q1;
    q1.TraceRayInline(tlas, RAY_FLAG_NONE, 0xFF, r1);
    while (q1.Proceed()) {}
    o[4] = (float)q1.CommittedStatus();
}
"#;
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_6_5"))
            .map_err(|e| format!("compile cs_6_5: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root = make_root(&params)?;
        let pso = make_cs_pso(&root, &bc)?;

        let verts: [f32; 9] = [0.0, 0.0, 1.0, 2.0, 0.0, 1.0, 0.0, 2.0, 1.0];
        let vbuf = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            vbuf.Map(0, None, Some(&mut p)).map_err(|e| format!("vbuf map: {e}"))?;
            std::ptr::copy_nonoverlapping(verts.as_ptr(), p.cast::<f32>(), 9);
            vbuf.Unmap(0, None);
        }
        let geom = D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    Transform3x4: 0,
                    IndexFormat: DXGI_FORMAT_UNKNOWN,
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    IndexCount: 0,
                    VertexCount: 3,
                    IndexBuffer: 0,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE {
                        StartAddress: unsafe { vbuf.GetGPUVirtualAddress() },
                        StrideInBytes: 12,
                    },
                },
            },
        };
        let blas_in = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &geom },
        };
        let mut blas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device5.GetRaytracingAccelerationStructurePrebuildInfo(&blas_in, &mut blas_info) };
        let blas_sz = blas_info.ResultDataMaxSizeInBytes.max(256).next_multiple_of(256);
        let blas = make_buf(
            D3D12_HEAP_TYPE_DEFAULT,
            blas_sz,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
        )?;
        let ibuf = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let inst = D3D12_RAYTRACING_INSTANCE_DESC {
            Transform: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            _bitfield1: 0xFF << 24, // InstanceID=0, InstanceMask=0xFF
            _bitfield2: 0,
            AccelerationStructure: unsafe { blas.GetGPUVirtualAddress() },
        };
        unsafe {
            let mut p = std::ptr::null_mut();
            ibuf.Map(0, None, Some(&mut p)).map_err(|e| format!("ibuf map: {e}"))?;
            std::ptr::copy_nonoverlapping(&inst as *const _, p.cast::<D3D12_RAYTRACING_INSTANCE_DESC>(), 1);
            ibuf.Unmap(0, None);
        }
        let tlas_in = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 {
                InstanceDescs: unsafe { ibuf.GetGPUVirtualAddress() },
            },
        };
        let mut tlas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device5.GetRaytracingAccelerationStructurePrebuildInfo(&tlas_in, &mut tlas_info) };
        let tlas_sz = tlas_info.ResultDataMaxSizeInBytes.max(256).next_multiple_of(256);
        let tlas = make_buf(
            D3D12_HEAP_TYPE_DEFAULT,
            tlas_sz,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
        )?;
        let scratch_sz = blas_info.ScratchDataSizeInBytes.max(tlas_info.ScratchDataSizeInBytes).max(256).next_multiple_of(256);
        let scratch = make_buf(
            D3D12_HEAP_TYPE_DEFAULT,
            scratch_sz,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;

        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        let l4: ID3D12GraphicsCommandList4 = list.list.cast().map_err(|e| format!("l4: {e}"))?;
        unsafe {
            let bdesc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: blas.GetGPUVirtualAddress(),
                Inputs: blas_in,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: scratch.GetGPUVirtualAddress(),
            };
            l4.BuildRaytracingAccelerationStructure(&bdesc, None);
            l4.ResourceBarrier(&[uav_bar(Some(&blas)), uav_bar(Some(&scratch))]);
            let tdesc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: tlas.GetGPUVirtualAddress(),
                Inputs: tlas_in,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: scratch.GetGPUVirtualAddress(),
            };
            l4.BuildRaytracingAccelerationStructure(&tdesc, None);
            l4.ResourceBarrier(&[uav_bar(Some(&tlas))]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootShaderResourceView(0, tlas.GetGPUVirtualAddress());
            list.list.SetComputeRootUnorderedAccessView(1, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 20);
        }
        list.note_gpu_work();
        list.keep(&vbuf); list.keep(&ibuf); list.keep(&blas); list.keep(&tlas); list.keep(&scratch); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let mut got = [0.0f32; 5];
        unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            std::ptr::copy_nonoverlapping(p.cast::<f32>(), got.as_mut_ptr(), 5);
            rb.Unmap(0, None);
        }
        Ok(got)
    })();

    // Probe 2: R32_UINT -> staging buffer -> R9G9B9E5_SHAREDEXP alias copy readback.
    let alias_r9 = (|| -> Result<[f32; 4], String> {
        let cs_w = "RWTexture2D<uint> o : register(u0);\n[numthreads(1,1,1)] void main() { o[uint2(0,0)] = 0x81010100u; }\n";
        let cs_r = "Texture2D<float4> t : register(t0); RWStructuredBuffer<float> o : register(u0);\n[numthreads(1,1,1)] void main() { float4 v = t.Load(int3(0,0,0)); o[0]=v.x; o[1]=v.y; o[2]=v.z; o[3]=v.w; }\n";
        let bc_w = host::compile(cs_w, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("bc_w: {e}"))?;
        let bc_r = host::compile(cs_r, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("bc_r: {e}"))?;
        let r_uav = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV, NumDescriptors: 1, BaseShaderRegister: 0, RegisterSpace: 0, OffsetInDescriptorsFromTableStart: 0 };
        let r_srv = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_SRV, NumDescriptors: 1, BaseShaderRegister: 0, RegisterSpace: 0, OffsetInDescriptorsFromTableStart: 0 };
        let p_w = [D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &r_uav } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL }];
        let p_r = [
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &r_srv } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
        ];
        let root_w = make_root(&p_w)?;
        let root_r = make_root(&p_r)?;
        let pso_w = make_cs_pso(&root_w, &bc_w)?;
        let pso_r = make_cs_pso(&root_r, &bc_r)?;
        let t_u32 = make_tex(4, 4, DXGI_FORMAT_R32_UINT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let t_r9 = make_tex(4, 4, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let stage = make_buf(D3D12_HEAP_TYPE_DEFAULT, 2048, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("heap: {e}"))?;
        let step = unsafe { host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as usize;
        let cpu0 = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        let gpu0 = unsafe { heap.GetGPUDescriptorHandleForHeapStart() };
        unsafe {
            host.device.CreateUnorderedAccessView(&t_u32, None, None, cpu0);
            host.device.CreateShaderResourceView(&t_r9, None, D3D12_CPU_DESCRIPTOR_HANDLE { ptr: cpu0.ptr + step });
        }
        let mut fp_w = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut fp_r = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe {
            host.device.GetCopyableFootprints(&t_u32.GetDesc(), 0, 1, 0, Some(&mut fp_w), None, None, None);
            host.device.GetCopyableFootprints(&t_r9.GetDesc(), 0, 1, 0, Some(&mut fp_r), None, None, None);
        }
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.list.SetComputeRootSignature(&root_w);
            list.list.SetPipelineState(&pso_w);
            list.list.SetComputeRootDescriptorTable(0, gpu0);
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[
                transition(&t_u32, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE),
                transition(&stage, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST),
            ]);
            let src0 = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(t_u32.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst0 = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(stage.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp_w } };
            list.list.CopyTextureRegion(&dst0, 0, 0, 0, &src0, None);
            list.list.ResourceBarrier(&[transition(&stage, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let src1 = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(stage.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp_r } };
            let dst1 = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(t_r9.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            list.list.CopyTextureRegion(&dst1, 0, 0, 0, &src1, None);
            list.list.ResourceBarrier(&[transition(&t_r9, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            list.list.SetComputeRootSignature(&root_r);
            list.list.SetPipelineState(&pso_r);
            list.list.SetComputeRootDescriptorTable(0, D3D12_GPU_DESCRIPTOR_HANDLE { ptr: gpu0.ptr + step as u64 });
            list.list.SetComputeRootUnorderedAccessView(1, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 16);
        }
        list.note_gpu_work();
        list.keep(&t_u32); list.keep(&t_r9); list.keep(&stage); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let mut got = [0.0f32; 4];
        unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            std::ptr::copy_nonoverlapping(p.cast::<f32>(), got.as_mut_ptr(), 4);
            rb.Unmap(0, None);
        }
        Ok(got)
    })();

    // Probe 3: Mesh-fallback non-zero GPUVA offset (0 & 64 MiB) + single resource-scoped UAV barrier Compute -> Graphics.
    let mesh_ring_uav = (|| -> Result<[[f32; 4]; 2], String> {
        let cs = r#"
RWByteAddressBuffer b : register(u0);
cbuffer C : register(b0) { float4 col; float x0; float x1; };
[numthreads(1,1,1)]
void main() {
    b.Store4(0, asuint(col));
    b.Store4(16, asuint(float4(x0, x1, 0.0, 0.0)));
}
"#;
        let vs = r#"
RWByteAddressBuffer b : register(u0);
struct Out { float4 pos : SV_Position; float4 col : COLOR0; };
Out main(uint vid : SV_VertexID) {
    float4 col = asfloat(b.Load4(0));
    float4 xr = asfloat(b.Load4(16));
    float2 pts[3] = { float2(xr.x, -1.0), float2(xr.y, -1.0), float2(xr.x, 3.0) };
    Out o; o.pos = float4(pts[vid], 0.0, 1.0); o.col = col; return o;
}
"#;
        let ps = "struct In { float4 pos : SV_Position; float4 col : COLOR0; }; float4 main(In i) : SV_Target { return i.col; }";
        let bc_c = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
        let bc_v = host::compile(vs, windows::core::s!("main"), windows::core::s!("vs_5_1")).map_err(|e| format!("vs: {e}"))?;
        let bc_p = host::compile(ps, windows::core::s!("main"), windows::core::s!("ps_5_1")).map_err(|e| format!("ps: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 6 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
        ];
        let root = make_root(&params)?;
        let cpso = make_cs_pso(&root, &bc_c)?;
        let mut gpso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc_v.as_ptr().cast(), BytecodeLength: bc_v.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc_p.as_ptr().cast(), BytecodeLength: bc_p.len() },
            SampleMask: u32::MAX,
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        gpso_desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 0xF;
        gpso_desc.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        gpso_desc.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        gpso_desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let gpso: ID3D12PipelineState = unsafe {
            let r = host.device.CreateGraphicsPipelineState(&gpso_desc).map_err(|e| format!("gpso: {e}"));
            let _ = std::mem::ManuallyDrop::into_inner(gpso_desc.pRootSignature);
            r
        }?;

        let ring = make_buf(D3D12_HEAP_TYPE_DEFAULT, 128 << 20, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rt = make_tex(4, 4, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };

        let base_va = unsafe { ring.GetGPUVirtualAddress() };
        let off1 = 64u64 << 20;
        let c0: [u32; 6] = [1.0f32.to_bits(), 0.25f32.to_bits(), 0.5f32.to_bits(), 1.0f32.to_bits(), (-1.0f32).to_bits(), 0.0f32.to_bits()];
        let c1: [u32; 6] = [0.25f32.to_bits(), 0.75f32.to_bits(), 1.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits(), 2.0f32.to_bits()];

        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&cpso);
            list.list.SetComputeRootUnorderedAccessView(0, base_va);
            list.list.SetComputeRoot32BitConstants(1, 6, c0.as_ptr().cast(), 0);
            list.list.Dispatch(1, 1, 1);
            list.list.SetComputeRootUnorderedAccessView(0, base_va + off1);
            list.list.SetComputeRoot32BitConstants(1, 6, c1.as_ptr().cast(), 0);
            list.list.Dispatch(1, 1, 1);
            // Single resource-scoped UAV barrier
            list.list.ResourceBarrier(&[uav_bar(Some(&ring))]);

            list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
            let vp = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 4.0, Height: 4.0, MinDepth: 0.0, MaxDepth: 1.0 };
            let sc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 4, bottom: 4 };
            list.list.RSSetViewports(&[vp]);
            list.list.RSSetScissorRects(&[sc]);
            list.list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
            list.list.SetGraphicsRootSignature(&root);
            list.list.SetPipelineState(&gpso);
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.SetGraphicsRootUnorderedAccessView(0, base_va);
            list.list.DrawInstanced(3, 1, 0, 0);
            list.list.SetGraphicsRootUnorderedAccessView(0, base_va + off1);
            list.list.DrawInstanced(3, 1, 0, 0);

            list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&ring); list.keep(&rt); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let mut px = [[0.0f32; 4]; 2];
        unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            // Row 2 (y=2, inside both triangles): pixel (0,2) and pixel (2,2)
            let row = (p as *const u8).add(512) as *const [f32; 4];
            px[0] = *row.add(0);
            px[1] = *row.add(2);
            rb.Unmap(0, None);
        }
        Ok(px)
    })();

    // Probe 4: CreateReservedResource + UpdateTileMappings (Class::Positions & Class::Geometry on D3DMetal).
    let sparse_buf = (|| -> Result<([u32; 4], [u32; 4]), String> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 16 * 65536, // 1 MiB = 16 tiles
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_UNKNOWN,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut res_opt: Option<ID3D12Resource> = None;
        unsafe {
            host.device.CreateReservedResource(&desc, D3D12_RESOURCE_STATE_COMMON, None, &mut res_opt)
        }.map_err(|e| format!("CreateReservedResource: {e}"))?;
        let reserved = res_opt.ok_or("reserved null")?;
        let heap_desc = D3D12_HEAP_DESC {
            SizeInBytes: 4 * 65536,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 65536,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        };
        let mut heap_opt: Option<ID3D12Heap> = None;
        unsafe { host.device.CreateHeap(&heap_desc, &mut heap_opt) }.map_err(|e| format!("CreateHeap: {e}"))?;
        let heap = heap_opt.ok_or("heap null")?;
        // Map tile 0 -> heap tile 0, and tile 5 -> heap tile 2 (exactly how sparse.rs maps non-contiguous chunks).
        let coords = [
            D3D12_TILED_RESOURCE_COORDINATE { X: 0, Y: 0, Z: 0, Subresource: 0 },
            D3D12_TILED_RESOURCE_COORDINATE { X: 5, Y: 0, Z: 0, Subresource: 0 },
        ];
        let sizes = [
            D3D12_TILE_REGION_SIZE { NumTiles: 1, UseBox: false.into(), Width: 0, Height: 0, Depth: 0 },
            D3D12_TILE_REGION_SIZE { NumTiles: 1, UseBox: false.into(), Width: 0, Height: 0, Depth: 0 },
        ];
        let flags = [D3D12_TILE_RANGE_FLAG_NONE, D3D12_TILE_RANGE_FLAG_NONE];
        let heap_offsets = [0u32, 2u32];
        let counts = [1u32, 1u32];
        host.tiles_send(false, |queue| unsafe {
            queue.UpdateTileMappings(
                &reserved,
                2,
                Some(coords.as_ptr()),
                Some(sizes.as_ptr()),
                &heap,
                2,
                Some(flags.as_ptr()),
                Some(heap_offsets.as_ptr()),
                Some(counts.as_ptr()),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
        });
        let up = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let pat0: [u32; 4] = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
        let pat5: [u32; 4] = [0x5555_5555, 0x6666_6666, 0x7777_7777, 0x8888_8888];
        unsafe {
            let mut p = std::ptr::null_mut();
            up.Map(0, None, Some(&mut p)).map_err(|e| format!("up map: {e}"))?;
            std::ptr::copy_nonoverlapping(pat0.as_ptr(), p.cast::<u32>(), 4);
            std::ptr::copy_nonoverlapping(pat5.as_ptr(), (p.cast::<u32>()).add(4), 4);
            up.Unmap(0, None);
        }
        // Compute shader that reads tile 0 & tile 5 from reserved buffer via root SRV and writes to out.
        let cs = r#"
ByteAddressBuffer b : register(t0);
RWByteAddressBuffer o : register(u0);
[numthreads(1,1,1)]
void main() {
    o.Store4(0, b.Load4(0));
    o.Store4(16, b.Load4(5 * 65536));
}
"#;
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
        ];
        let root = make_root(&params)?;
        let pso = make_cs_pso(&root, &bc)?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.ResourceBarrier(&[transition(&reserved, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.list.CopyBufferRegion(&reserved, 0, &up, 0, 16);
            list.list.CopyBufferRegion(&reserved, 5 * 65536, &up, 16, 16);
            list.list.ResourceBarrier(&[transition(&reserved, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootShaderResourceView(0, reserved.GetGPUVirtualAddress());
            list.list.SetComputeRootUnorderedAccessView(1, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 32);
        }
        list.note_gpu_work();
        list.keep(&reserved); list.keep(&heap); list.keep(&up); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let mut g0 = [0u32; 4];
        let mut g5 = [0u32; 4];
        unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            std::ptr::copy_nonoverlapping(p.cast::<u32>(), g0.as_mut_ptr(), 4);
            std::ptr::copy_nonoverlapping((p.cast::<u32>()).add(4), g5.as_mut_ptr(), 4);
            rb.Unmap(0, None);
        }
        Ok((g0, g5))
    })();

    // Probe 5: Mesh-fallback Batch 1 -> resource-scoped UAV barrier -> Batch 2 OVERWRITING offset 0
    // in the same command list (tests whether D3DMetal Metal 4 synchronizes VS UAV read -> CS UAV write
    // across a resource-scoped UAV barrier, or lets Batch 2 clobber Batch 1's vertices mid-render-pass).
    let mesh_ring_reuse = (|| -> Result<String, String> {
        // Heavy enough vertex shader (4096 verts = ~1365 triangles covering a 256x256 RT) so Batch 1's
        // render pass is still in flight on the TBDR GPU when Batch 2's compute starts if un-synchronized.
        let cs = r#"
RWByteAddressBuffer b : register(u0);
cbuffer C : register(b0) { float4 col; float x0; float x1; uint count; };
[numthreads(64,1,1)]
void main(uint3 tid : SV_DispatchThreadID) {
    if (tid.x < count) {
        uint off = tid.x * 32;
        b.Store4(off, asuint(col));
        b.Store4(off + 16, asuint(float4(x0, x1, 0.0, 0.0)));
    }
}
"#;
        let vs = r#"
RWByteAddressBuffer b : register(u0);
struct Out { float4 pos : SV_Position; float4 col : COLOR0; };
Out main(uint vid : SV_VertexID) {
    uint tri = vid / 3;
    uint corner = vid % 3;
    uint off = tri * 32;
    float4 col = asfloat(b.Load4(off));
    float4 xr = asfloat(b.Load4(off + 16));
    float2 pts[3] = { float2(xr.x, -1.0), float2(xr.y, -1.0), float2(xr.x, 3.0) };
    Out o; o.pos = float4(pts[corner], 0.0, 1.0); o.col = col; return o;
}
"#;
        let ps = "struct In { float4 pos : SV_Position; float4 col : COLOR0; }; float4 main(In i) : SV_Target { return i.col; }";
        let bc_c = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
        let bc_v = host::compile(vs, windows::core::s!("main"), windows::core::s!("vs_5_1")).map_err(|e| format!("vs: {e}"))?;
        let bc_p = host::compile(ps, windows::core::s!("main"), windows::core::s!("ps_5_1")).map_err(|e| format!("ps: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
            D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS, Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 7 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL },
        ];
        let root = make_root(&params)?;
        let cpso = make_cs_pso(&root, &bc_c)?;
        let mut gpso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc_v.as_ptr().cast(), BytecodeLength: bc_v.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc_p.as_ptr().cast(), BytecodeLength: bc_p.len() },
            SampleMask: u32::MAX,
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        gpso_desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 0xF;
        gpso_desc.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        gpso_desc.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        gpso_desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let gpso: ID3D12PipelineState = unsafe {
            let r = host.device.CreateGraphicsPipelineState(&gpso_desc).map_err(|e| format!("gpso: {e}"));
            let _ = std::mem::ManuallyDrop::into_inner(gpso_desc.pRootSignature);
            r
        }?;
        let tris = 4096u32;
        let ring = make_buf(D3D12_HEAP_TYPE_DEFAULT, 16 << 20, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rt = make_tex(256, 256, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        unsafe { host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, Some(&mut total)) };
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };
        let base_va = unsafe { ring.GetGPUVirtualAddress() };
        let mut mismatches = 0u32;
        for iter in 0..8u32 {
            let red: [u32; 7] = [1.0f32.to_bits(), 0.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), (-1.0f32).to_bits(), 0.0f32.to_bits(), tris];
            let green: [u32; 7] = [0.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits(), 1.0f32.to_bits(), 0.0f32.to_bits(), 2.0f32.to_bits(), tris];
            let list = host.new_list().map_err(|e| format!("list: {e}"))?;
            unsafe {
                list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
                let vp = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 256.0, Height: 256.0, MinDepth: 0.0, MaxDepth: 1.0 };
                let sc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 256, bottom: 256 };
                list.list.RSSetViewports(&[vp]);
                list.list.RSSetScissorRects(&[sc]);
                list.list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
                // Batch 1: write RED left-half at offset 0 -> scoped UAV barrier -> draw
                list.list.SetComputeRootSignature(&root);
                list.list.SetPipelineState(&cpso);
                list.list.SetComputeRootUnorderedAccessView(0, base_va);
                list.list.SetComputeRoot32BitConstants(1, 7, red.as_ptr().cast(), 0);
                list.list.Dispatch(tris / 64, 1, 1);
                list.list.ResourceBarrier(&[uav_bar(Some(&ring))]);
                list.list.SetGraphicsRootSignature(&root);
                list.list.SetPipelineState(&gpso);
                list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
                list.list.SetGraphicsRootUnorderedAccessView(0, base_va);
                list.list.DrawInstanced(tris * 3, 1, 0, 0);
                // Batch 2: scoped UAV barrier -> OVERWRITE offset 0 with GREEN right-half -> scoped UAV barrier -> draw
                list.list.ResourceBarrier(&[uav_bar(Some(&ring))]);
                list.list.SetComputeRootSignature(&root);
                list.list.SetPipelineState(&cpso);
                list.list.SetComputeRootUnorderedAccessView(0, base_va);
                list.list.SetComputeRoot32BitConstants(1, 7, green.as_ptr().cast(), 0);
                list.list.Dispatch(tris / 64, 1, 1);
                list.list.ResourceBarrier(&[uav_bar(Some(&ring))]);
                list.list.SetGraphicsRootSignature(&root);
                list.list.SetPipelineState(&gpso);
                list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
                list.list.SetGraphicsRootUnorderedAccessView(0, base_va);
                list.list.DrawInstanced(tris * 3, 1, 0, 0);
                list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
                let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
                list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                if iter < 7 {
                    list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
                }
            }
            list.note_gpu_work();
            list.keep(&ring); list.keep(&rt); list.keep(&rb);
            list.close();
            host.execute(&[&list]);
            unsafe {
                let mut p = std::ptr::null_mut();
                rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
                let row = (p as *const u8).add(128 * fp.Footprint.RowPitch as usize) as *const [f32; 4];
                let left = *row.add(32);
                let right = *row.add(192);
                rb.Unmap(0, None);
                if (left[0] - 1.0).abs() > 0.01 || left[1].abs() > 0.01 || right[0].abs() > 0.01 || (right[1] - 1.0).abs() > 0.01 {
                    mismatches += 1;
                    if mismatches == 1 {
                        return Ok(format!("CORRUPT iter={iter} left={left:?} right={right:?}"));
                    }
                }
            }
        }
        Ok(format!("ok (8/8 clean, mismatches={mismatches})"))
    })();

    // Probe 6: Full GTA VI MetalFX (1720x720 -> 3440x1440, format=67 R9G9B9E5) + sharpen::record_from (AMD RCAS HDR)!
    let rcas_r9_3440 = (|| -> Result<String, String> {
        let out_src = make_tex(3440, 1440, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let out_dst = make_tex(3440, 1440, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        // Fill out_src with a bright HDR color [0.8, 0.4, 0.2] via compute
        let cs = "RWTexture2D<float4> o : register(u0);\n[numthreads(8,8,1)] void main(uint3 t : SV_DispatchThreadID) { if (t.x < 3440 && t.y < 1440) o[t.xy] = float4(0.8, 0.4, 0.2, 1.0); }\n";
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
        let rng = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV, NumDescriptors: 1, BaseShaderRegister: 0, RegisterSpace: 0, OffsetInDescriptorsFromTableStart: 0 };
        let par = [D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &rng } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL }];
        let root = make_root(&par)?;
        let pso = make_cs_pso(&root, &bc)?;
        let heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV, NumDescriptors: 1, Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE, NodeMask: 0 })
        }.map_err(|e| format!("heap: {e}"))?;
        unsafe { host.device.CreateUnorderedAccessView(&out_src, None, None, heap.GetCPUDescriptorHandleForHeapStart()) };
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total = 0u64;
        unsafe { host.device.GetCopyableFootprints(&out_dst.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, Some(&mut total)) };
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, total, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        let mut state = draw::State::default();
        unsafe {
            list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootDescriptorTable(0, heap.GetGPUDescriptorHandleForHeapStart());
            list.list.Dispatch(3440u32.div_ceil(8), 1440u32.div_ceil(8), 1);
            list.list.ResourceBarrier(&[uav_bar(Some(&out_src))]);
        }
        sharpen::record_from(&list, &mut state, &out_src, out_dst.as_raw(), true, 0.35, sharpen::Mode::Rcas);
        unsafe {
            list.list.ResourceBarrier(&[transition(&out_dst, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(out_dst.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&out_src); list.keep(&out_dst); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let raw = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            let off = fp.Offset as usize + 720 * fp.Footprint.RowPitch as usize + 1720 * 4;
            let v = *((p as *const u8).add(off) as *const u32);
            rb.Unmap(0, None);
            v
        };
        let exp = (raw >> 27) as i32 - 24;
        let sc = 2.0f32.powi(exp);
        let r = (raw & 0x1ff) as f32 * sc;
        let g = ((raw >> 9) & 0x1ff) as f32 * sc;
        let b = ((raw >> 18) & 0x1ff) as f32 * sc;
        Ok(format!("ok (3440x1440 f67 raw={raw:#010x} rgb=[{r:.3},{g:.3},{b:.3}])"))
    })();

    // Probe 7: Async Compute queue (D3D12_COMMAND_LIST_TYPE_COMPUTE) + Enhanced Barrier + cross-queue fence Wait
    let async_compute_probe = (|| -> Result<String, String> {
        let cs = "RWStructuredBuffer<uint> o : register(u0);\n[numthreads(1,1,1)] void main() { o[0] = 0xCAFEBABEu; }\n";
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
        let par = [D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV, Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL }];
        let root = make_root(&par)?;
        let pso = make_cs_pso(&root, &bc)?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let alloc: ID3D12CommandAllocator = unsafe { host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_COMPUTE) }.map_err(|e| format!("alloc: {e}"))?;
        let clist: ID3D12GraphicsCommandList = unsafe { host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_COMPUTE, &alloc, None) }.map_err(|e| format!("clist: {e}"))?;
        let clist7: ID3D12GraphicsCommandList7 = clist.cast().map_err(|e| format!("clist7: {e}"))?;
        let cqueue: ID3D12CommandQueue = unsafe { host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_COMPUTE, ..Default::default() }) }.map_err(|e| format!("cqueue: {e}"))?;
        let cfence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(|e| format!("cfence: {e}"))?;
        unsafe {
            clist.SetComputeRootSignature(&root);
            clist.SetPipelineState(&pso);
            clist.SetComputeRootUnorderedAccessView(0, out.GetGPUVirtualAddress());
            clist.Dispatch(1, 1, 1);
            let gb = D3D12_GLOBAL_BARRIER { SyncBefore: D3D12_BARRIER_SYNC_COMPUTE_SHADING, SyncAfter: D3D12_BARRIER_SYNC_ALL, AccessBefore: D3D12_BARRIER_ACCESS_UNORDERED_ACCESS, AccessAfter: D3D12_BARRIER_ACCESS_COMMON };
            let grp = D3D12_BARRIER_GROUP { Type: D3D12_BARRIER_TYPE_GLOBAL, NumBarriers: 1, Anonymous: D3D12_BARRIER_GROUP_0 { pGlobalBarriers: &gb } };
            clist7.Barrier(&[grp]);
            clist.Close().map_err(|e| format!("close: {e}"))?;
            cqueue.ExecuteCommandLists(&[Some(clist.cast().unwrap())]);
            cqueue.Signal(&cfence, 1).map_err(|e| format!("sig: {e}"))?;
        }
        // Wait for compute queue on graphics queue and copy to readback
        let gqueue: ID3D12CommandQueue = unsafe { host.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }) }.map_err(|e| format!("gqueue: {e}"))?;
        let gfence: ID3D12Fence = unsafe { host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE) }.map_err(|e| format!("gfence: {e}"))?;
        let glist = host.new_list().map_err(|e| format!("glist: {e}"))?;
        unsafe {
            glist.list.CopyBufferRegion(&rb, 0, &out, 0, 4);
        }
        glist.note_gpu_work();
        glist.keep(&out); glist.keep(&rb);
        glist.close();
        unsafe {
            gqueue.Wait(&cfence, 1).map_err(|e| format!("wait: {e}"))?;
            gqueue.ExecuteCommandLists(&[Some(glist.list.cast().unwrap())]);
            gqueue.Signal(&gfence, 1).map_err(|e| format!("gsig: {e}"))?;
            while gfence.GetCompletedValue() < 1 {
                std::thread::yield_now();
            }
        }
        let got = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            let v = *(p as *const u32);
            rb.Unmap(0, None);
            v
        };
        Ok(format!("ok (val={got:#010x})"))
    })();

    // Probe 8: Shared meshfallback::ring_buffer alignment/size + 16-byte indirect_slot alignment.
    let mesh_ring_multilist = (|| -> Result<String, String> {
        let l1 = host.new_list().map_err(|e| format!("l1: {e}"))?;
        let l2 = host.new_list().map_err(|e| format!("l2: {e}"))?;
        let (va1, _, sz1) = meshfallback::ring_buffer(&l1, 64 << 10).ok_or("ring1 failed")?;
        let (va2, _, sz2) = meshfallback::ring_buffer(&l2, 64 << 10).ok_or("ring2 failed")?;
        if va1 != va2 || sz1 != sz2 || sz1 < (512 << 20) || va1 % 256 != 0 {
            return Err(format!("unexpected ring: va=({va1:#x},{va2:#x}) sz=({sz1},{sz2})"));
        }
        let (_, a1) = l1.indirect_slot(28).ok_or("slot1 failed")?;
        let (_, a2) = l1.indirect_slot(28).ok_or("slot2 failed")?;
        if a1 % 16 != 0 || a2 % 16 != 0 || a2 < a1 + 28 {
            return Err(format!("unaligned indirect slots: a1={a1} a2={a2}"));
        }
        l1.close();
        l2.close();
        Ok(format!("ok (ring={} MiB aligned=true indirect=({a1},{a2}))", sz1 >> 20))
    })();

    // Probe 9: Batched indirect mesh-fallback clamps (prepare_mesh_fallback_args + flush_mesh_fallback_clamps)
    // verifying 2 coalesced clamps behind a single PSO bind + single clamp_after barrier on live M6 hardware.
    let indirect_mesh_3phase = (|| -> Result<String, String> {
        let src_up = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            src_up.Map(0, None, Some(&mut p)).map_err(|e| format!("src map: {e}"))?;
            let w = p as *mut u32;
            // Record 0 at offset 0: 7 mesh groups, 1, 1 (clamped to most=16, 12 verts/group -> 84 verts)
            *w.add(0) = 7; *w.add(1) = 1; *w.add(2) = 1;
            // Record 1 at offset 16: 50 mesh groups, 1, 1 (clamped to most=16, 12 verts/group -> 16 groups, 192 verts)
            *w.add(4) = 50; *w.add(5) = 1; *w.add(6) = 1;
            src_up.Unmap(0, None);
        }
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        let (cl0, dst0, at0) = indirect::prepare_mesh_fallback_args(&list, (&src_up, 0), None, 16, 12)
            .ok_or("prepare clamp 0 failed")?;
        let (cl1, dst1, at1) = indirect::prepare_mesh_fallback_args(&list, (&src_up, 16), None, 16, 12)
            .ok_or("prepare clamp 1 failed")?;
        if !indirect::flush_mesh_fallback_clamps(&list, &[&cl0, &cl1]) {
            return Err("flush_mesh_fallback_clamps returned false".into());
        }
        unsafe {
            list.list.CopyBufferRegion(&rb, 0, &dst0, at0, 28);
            list.list.CopyBufferRegion(&rb, 32, &dst1, at1, 28);
        }
        list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let (r0, r1) = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            let w0 = std::slice::from_raw_parts(p as *const u32, 7);
            let w1 = std::slice::from_raw_parts((p as *const u8).add(32) as *const u32, 7);
            let res = ([w0[0], w0[1], w0[2], w0[3], w0[4]], [w1[0], w1[1], w1[2], w1[3], w1[4]]);
            rb.Unmap(0, None);
            res
        };
        if r0 != [7, 1, 1, 84, 1] || r1 != [16, 1, 1, 192, 1] {
            return Err(format!("mismatch r0={r0:?} r1={r1:?}"));
        }
        Ok(format!("ok (r0={r0:?} r1={r1:?})"))
    })();

    // Probe 10: Can D3DMetal actually RENDER to R9G9B9E5_SHAREDEXP (format 67) as an RTV,
    // and UAV-write B5G5R5A1 (86) / B4G4R4A4 (115), as its CheckFeatureSupport claims?
    let r9_rtv_probe = (|| -> Result<String, String> {
        let rt = make_tex(4, 4, DXGI_FORMAT_R9G9B9E5_SHAREDEXP, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };
        let vs = "float4 main(uint id: SV_VertexID) : SV_Position { float2 p[3] = { float2(-1,-1), float2(3,-1), float2(-1,3) }; return float4(p[id], 0, 1); }\n";
        let ps = "float4 main() : SV_Target0 { return float4(0.5, 0.25, 0.125, 1.0); }\n";
        let vs_bc = host::compile(vs, windows::core::s!("main"), windows::core::s!("vs_5_1")).map_err(|e| format!("vs: {e}"))?;
        let ps_bc = host::compile(ps, windows::core::s!("main"), windows::core::s!("ps_5_1")).map_err(|e| format!("ps: {e}"))?;
        let root = make_root(&[])?;
        let mut pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs_bc.as_ptr().cast(), BytecodeLength: vs_bc.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps_bc.as_ptr().cast(), BytecodeLength: ps_bc.len() },
            BlendState: D3D12_BLEND_DESC { RenderTarget: [D3D12_RENDER_TARGET_BLEND_DESC { RenderTargetWriteMask: 0xf, ..Default::default() }; 8], ..Default::default() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        pso_desc.RTVFormats[0] = DXGI_FORMAT_R9G9B9E5_SHAREDEXP;
        let gpso: ID3D12PipelineState = unsafe {
            let r = host.device.CreateGraphicsPipelineState(&pso_desc).map_err(|e| format!("gpso: {e}"));
            std::mem::ManuallyDrop::drop(&mut pso_desc.pRootSignature);
            r
        }?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
            let vp = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 4.0, Height: 4.0, MinDepth: 0.0, MaxDepth: 1.0 };
            let sc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 4, bottom: 4 };
            list.list.RSSetViewports(&[vp]);
            list.list.RSSetScissorRects(&[sc]);
            list.list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
            list.list.SetGraphicsRootSignature(&root);
            list.list.SetPipelineState(&gpso);
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.DrawInstanced(3, 1, 0, 0);
            list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&rt); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let raw = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            let v = *(p as *const u32);
            rb.Unmap(0, None);
            v
        };
        let exp = (raw >> 27) as i32 - 24;
        let sc = 2.0f32.powi(exp);
        let rgb = [(raw & 0x1ff) as f32 * sc, ((raw >> 9) & 0x1ff) as f32 * sc, ((raw >> 18) & 0x1ff) as f32 * sc];
        Ok(format!("raw={raw:#010x} rgb=[{:.3},{:.3},{:.3}]", rgb[0], rgb[1], rgb[2]))
    })();

    // Probe 11: Test UAV write + RTV draw on B5G5R5A1 (86) and B4G4R4A4 (115).
    let f86_f115_probe = (|| -> Result<String, String> {
        let mut results = Vec::new();
        for (name, fmt) in [("f86", DXGI_FORMAT_B5G5R5A1_UNORM), ("f115", DXGI_FORMAT_B4G4R4A4_UNORM)] {
            let tex = make_tex(4, 4, fmt, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET | D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
            match tex {
                Err(e) => results.push(format!("{name}=CREATE_ERR({e})")),
                Ok(t) => {
                    let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
                    let heap: ID3D12DescriptorHeap = unsafe {
                        host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                            NumDescriptors: 1,
                            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                            NodeMask: 0,
                        })
                    }.map_err(|e| format!("uav heap: {e}"))?;
                    let cpu = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
                    let gpu = unsafe { heap.GetGPUDescriptorHandleForHeapStart() };
                    unsafe { host.device.CreateUnorderedAccessView(&t, None, None, cpu) };
                    let cs = "RWTexture2D<float4> o : register(u0);\n[numthreads(1,1,1)] void main() { o[uint2(0,0)] = float4(1.0, 0.5, 0.25, 1.0); }\n";
                    let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_5_1")).map_err(|e| format!("cs: {e}"))?;
                    let range = D3D12_DESCRIPTOR_RANGE { RangeType: D3D12_DESCRIPTOR_RANGE_TYPE_UAV, NumDescriptors: 1, BaseShaderRegister: 0, RegisterSpace: 0, OffsetInDescriptorsFromTableStart: 0 };
                    let par = [D3D12_ROOT_PARAMETER { ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE, Anonymous: D3D12_ROOT_PARAMETER_0 { DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE { NumDescriptorRanges: 1, pDescriptorRanges: &range } }, ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL }];
                    let root = make_root(&par)?;
                    let pso = make_cs_pso(&root, &bc)?;
                    let list = host.new_list().map_err(|e| format!("list: {e}"))?;
                    unsafe {
                        list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
                        list.list.SetComputeRootSignature(&root);
                        list.list.SetPipelineState(&pso);
                        list.list.SetComputeRootDescriptorTable(0, gpu);
                        list.list.Dispatch(1, 1, 1);
                        list.list.ResourceBarrier(&[transition(&t, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
                        host.device.GetCopyableFootprints(&t.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None);
                        let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(t.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
                        let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
                        list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
                    }
                    list.note_gpu_work();
                    list.keep(&t); list.keep(&rb);
                    list.close();
                    host.execute(&[&list]);
                    let raw = unsafe {
                        let mut p = std::ptr::null_mut();
                        rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
                        let v = *(p as *const u16);
                        rb.Unmap(0, None);
                        v
                    };
                    results.push(format!("{name}=uav({raw:#06x})"));
                }
            }
        }
        Ok(results.join(","))
    })();

    // Probe 12: Live GPU execution of `detile_gpu::record` on a 256x256 SW_64KB_S BC7 mip
    // (64 KiB, 16 BPE) vs CPU `larp_formats::texture::Layout::detile` + sampling `BC7_UNORM_SRGB`.
    let detile_gpu_probe = (|| -> Result<String, String> {
        use larp_formats::texture::{Desc, Dimension, Layout, Swizzle};
        let layout = Layout::new(&Desc {
            dimension: Dimension::Tex2d,
            width: 256,
            height: 256,
            depth: 1,
            mips: 1,
            element_bytes: 16,
            block: 4,
            samples: 1,
            swizzle: Swizzle::SW_64KB_S,
        })
        .map_err(|e| format!("layout: {e:?}"))?;
        // Fill a 64 KiB tiled source with deterministic non-zero BC7-like block patterns.
        let src_len = layout.size as usize;
        let mut src = vec![0u8; src_len];
        for (i, b) in src.iter_mut().enumerate() {
            *b = ((i.wrapping_mul(37) ^ (i >> 5) ^ 0xA5) & 0xff) as u8;
        }
        // Create a real BC7_UNORM_SRGB destination texture and query its placed footprint.
        let tex_desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 256,
            Height: 256,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_BC7_UNORM_SRGB,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..Default::default()
        };
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut total_bytes = 0u64;
        unsafe {
            host.device.GetCopyableFootprints(&tex_desc, 0, 1, 0, Some(&mut fp), None, None, Some(&mut total_bytes));
        }
        let prepared = detile_gpu::prepare(&layout, 0, &src, fp, total_bytes)
            .ok_or("detile_gpu::prepare returned None")?;
        // Compute CPU reference detiled output into the same row pitch.
        let mut cpu_ref = vec![0u8; total_bytes as usize];
        layout
            .detile(&src, 0, 0, &mut cpu_ref, fp.Footprint.RowPitch as usize, total_bytes as usize)
            .map_err(|e| format!("cpu detile: {e:?}"))?;
        // Run `detile_gpu::record` -> CopyTextureRegion into BC7_UNORM_SRGB -> read back BOTH
        // the detiled buffer and the texture!
        let tex = make_tex(256, 256, DXGI_FORMAT_BC7_UNORM_SRGB, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rb_buf = make_buf(D3D12_HEAP_TYPE_READBACK, total_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rb_tex = make_buf(D3D12_HEAP_TYPE_READBACK, total_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            detile_gpu::record(&list.list, &prepared);
            // Copy detiled scratch output into rb_buf AND into the BC7 texture.
            list.list.CopyBufferRegion(&rb_buf, 0, &prepared.output, prepared.footprint.Offset, total_bytes);
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(prepared.output.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: prepared.footprint },
            };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &from, None);
            list.list.ResourceBarrier(&[
                transition(&prepared.output, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON),
                transition(&tex, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE),
            ]);
            let mut rb_fp = fp;
            rb_fp.Offset = 0;
            let tsrc = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let tdst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::ManuallyDrop::new(Some(rb_tex.clone())),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: rb_fp },
            };
            list.list.CopyTextureRegion(&tdst, 0, 0, 0, &tsrc, None);
        }
        list.note_gpu_work();
        list.keep(&tex); list.keep(&rb_buf); list.keep(&rb_tex);
        list.keep(&prepared.raw); list.keep(&prepared.output);
        let _hold = prepared.scratch_hold();
        list.close();
        host.execute(&[&list]);
        let (buf_mismatch, tex_mismatch, first_gpu, first_ref) = unsafe {
            let mut pb = std::ptr::null_mut();
            let mut pt = std::ptr::null_mut();
            rb_buf.Map(0, None, Some(&mut pb)).map_err(|e| format!("map buf: {e}"))?;
            rb_tex.Map(0, None, Some(&mut pt)).map_err(|e| format!("map tex: {e}"))?;
            let sb = std::slice::from_raw_parts(pb as *const u8, total_bytes as usize);
            let st = std::slice::from_raw_parts(pt as *const u8, total_bytes as usize);
            let mut bm = 0usize;
            let mut tm = 0usize;
            let pitch = fp.Footprint.RowPitch as usize;
            for row in 0..64 {
                for col in 0..(64 * 16) {
                    let off = row * pitch + col;
                    if sb[off] != cpu_ref[off] { bm += 1; }
                    if st[off] != cpu_ref[off] { tm += 1; }
                }
            }
            let fg = u32::from_le_bytes([sb[0], sb[1], sb[2], sb[3]]);
            let fr = u32::from_le_bytes([cpu_ref[0], cpu_ref[1], cpu_ref[2], cpu_ref[3]]);
            rb_buf.Unmap(0, None);
            rb_tex.Unmap(0, None);
            (bm, tm, fg, fr)
        };
        if buf_mismatch != 0 || tex_mismatch != 0 {
            return Err(format!("MISMATCH buf={buf_mismatch} tex={tex_mismatch} first_gpu={first_gpu:#010x} first_ref={first_ref:#010x}"));
        }
        Ok(format!("ok (64KiB BC7_SRGB exact match first={first_gpu:#010x})"))
    })();

    // Probe 13: Live test of SV_Barycentrics + ddx_fine/ddy_fine vertex_basis reconstruction
    // (the exact macOS `rebuilds_vertices()` math used in larp-shader when replacing attributeAtVertex).
    let bary_probe = (|| -> Result<String, String> {
        let rt = make_tex(8, 8, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 4096, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };
        let vs = r#"
struct Out { float4 pos : SV_Position; float val : TEXCOORD0; };
Out main(uint id : SV_VertexID) {
    float2 p[3] = { float2(-1, -1), float2(3, -1), float2(-1, 3) };
    float v[3] = { 10.0, 20.0, 40.0 };
    Out o; o.pos = float4(p[id], 0, 1); o.val = v[id]; return o;
}
"#;
        let ps = r#"
float4 main(float4 pos : SV_Position, float a : TEXCOORD0, float3 bary : SV_Barycentrics) : SV_Target0 {
    float y = bary.y, z = bary.z;
    float ax = ddx_fine(a), ay = ddy_fine(a);
    float yx = ddx_fine(y), yy = ddy_fine(y);
    float zx = ddx_fine(z), zy = ddy_fine(z);
    float det = yx * zy - zx * yy;
    float d1 = (det == 0.0) ? 0.0 : (ax * zy - zx * ay) / det;
    float d2 = (det == 0.0) ? 0.0 : (yx * ay - ax * yy) / det;
    float p0 = a - (y * d1 + z * d2);
    return float4(p0, p0 + d1, p0 + d2, bary.x + bary.y + bary.z);
}
"#;
        let vs_bc = host::compile(vs, windows::core::s!("main"), windows::core::s!("vs_6_1")).map_err(|e| format!("vs: {e}"))?;
        let ps_bc = host::compile(ps, windows::core::s!("main"), windows::core::s!("ps_6_1")).map_err(|e| format!("ps: {e}"))?;
        let root = make_root(&[])?;
        let mut pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs_bc.as_ptr().cast(), BytecodeLength: vs_bc.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps_bc.as_ptr().cast(), BytecodeLength: ps_bc.len() },
            BlendState: D3D12_BLEND_DESC { RenderTarget: [D3D12_RENDER_TARGET_BLEND_DESC { RenderTargetWriteMask: 0xf, ..Default::default() }; 8], ..Default::default() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        pso_desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let gpso: ID3D12PipelineState = unsafe {
            let r = host.device.CreateGraphicsPipelineState(&pso_desc).map_err(|e| format!("gpso: {e}"));
            std::mem::ManuallyDrop::drop(&mut pso_desc.pRootSignature);
            r
        }?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
            let vp = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 8.0, Height: 8.0, MinDepth: 0.0, MaxDepth: 1.0 };
            let sc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 8, bottom: 8 };
            list.list.RSSetViewports(&[vp]);
            list.list.RSSetScissorRects(&[sc]);
            list.list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
            list.list.SetGraphicsRootSignature(&root);
            list.list.SetPipelineState(&gpso);
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.DrawInstanced(3, 1, 0, 0);
            list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&rt); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let px = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb map: {e}"))?;
            let f = std::slice::from_raw_parts(p as *const f32, 4);
            let v = [f[0], f[1], f[2], f[3]];
            rb.Unmap(0, None);
            v
        };
        Ok(format!("v=[{:.2},{:.2},{:.2}] sum={:.3} (expect [10,20,40] sum=1)", px[0], px[1], px[2], px[3]))
    })();

    // Probe 14: Live compute root UAV write + root SRV read on a CreateReservedResource +
    // UpdateTileMappings sparse buffer (exact path used by `rt.rs` Class::Positions pool on M6).
    let sparse_uav_probe = (|| -> Result<String, String> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256 * 1024,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut res: Option<ID3D12Resource> = None;
        unsafe {
            host.device
                .CreateReservedResource(&desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut res)
                .map_err(|e| format!("reserved: {e}"))?;
        }
        let sparse = res.ok_or("no reserved resource")?;
        let mut heap: Option<ID3D12Heap> = None;
        let hdesc = D3D12_HEAP_DESC {
            SizeInBytes: 128 * 1024,
            Properties: D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
            Alignment: 65536,
            Flags: D3D12_HEAP_FLAG_ALLOW_ONLY_BUFFERS,
        };
        unsafe { host.device.CreateHeap(&hdesc, &mut heap).map_err(|e| format!("heap: {e}"))? };
        let heap = heap.ok_or("no heap")?;
        let coord = D3D12_TILED_RESOURCE_COORDINATE { X: 1, Y: 0, Z: 0, Subresource: 0 };
        let rsize = D3D12_TILE_REGION_SIZE { NumTiles: 1, UseBox: false.into(), Width: 1, Height: 1, Depth: 1 };
        let range_flag = D3D12_TILE_RANGE_FLAG_NONE;
        let heap_off = 0u32;
        let tile_cnt = 1u32;
        host.tiles_send(false, |queue| unsafe {
            queue.UpdateTileMappings(
                &sparse,
                1,
                Some(&coord),
                Some(&rsize),
                &heap,
                1,
                Some(&range_flag),
                Some(&heap_off),
                Some(&tile_cnt),
                D3D12_TILE_MAPPING_FLAG_NONE,
            );
        });
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let cs_w = "RWByteAddressBuffer u : register(u0);\n[numthreads(1,1,1)] void main() { u.Store4(0, uint4(0x12345678u, 0x9abcdef0u, 0xcafebabeu, 0xdeadbeefu)); }\n";
        let cs_r = "ByteAddressBuffer s : register(t0); RWByteAddressBuffer o : register(u0);\n[numthreads(1,1,1)] void main() { o.Store4(0, s.Load4(0)); }\n";
        let bc_w = host::compile(cs_w, windows::core::s!("main"), windows::core::s!("cs_6_0")).map_err(|e| format!("cs_w: {e}"))?;
        let bc_r = host::compile(cs_r, windows::core::s!("main"), windows::core::s!("cs_6_0")).map_err(|e| format!("cs_r: {e}"))?;
        let root_w = make_root(&[host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0)])?;
        let root_r = make_root(&[
            host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
            host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
        ])?;
        let pso_w = make_cs_pso(&root_w, &bc_w)?;
        let pso_r = make_cs_pso(&root_r, &bc_r)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        let tile1_va = unsafe { sparse.GetGPUVirtualAddress() } + 65536;
        unsafe {
            list.list.SetComputeRootSignature(&root_w);
            list.list.SetPipelineState(&pso_w);
            list.list.SetComputeRootUnorderedAccessView(0, tile1_va);
            list.list.Dispatch(1, 1, 1);
            let uav_b = D3D12_RESOURCE_BARRIER {
                Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                Anonymous: D3D12_RESOURCE_BARRIER_0 {
                    UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                        pResource: std::mem::ManuallyDrop::new(Some(sparse.clone())),
                    }),
                },
            };
            list.list.ResourceBarrier(&[uav_b]);
            list.list.SetComputeRootSignature(&root_r);
            list.list.SetPipelineState(&pso_r);
            list.list.SetComputeRootShaderResourceView(0, tile1_va);
            list.list.SetComputeRootUnorderedAccessView(1, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 16);
        }
        list.note_gpu_work();
        list.keep(&sparse); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let vals = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("map: {e}"))?;
            let s = std::slice::from_raw_parts(p as *const u32, 4);
            let v = [s[0], s[1], s[2], s[3]];
            rb.Unmap(0, None);
            v
        };
        drop(heap);
        if vals != [0x12345678, 0x9abcdef0, 0xcafebabe, 0xdeadbeef] {
            return Err(format!("MISMATCH got={vals:#x?}"));
        }
        Ok(format!("ok (tile1 root UAV->SRV={vals:#x?})"))
    })();

    // Probe 15: SM 6.6 ResourceDescriptorHeap[1703935] + SamplerDescriptorHeap[0] sampling a
    // BC7_UNORM_SRGB texture on a 2,097,152-slot heap (exact GTA VI bindless high-slot path).
    let bindless_bc7_probe = (|| -> Result<String, String> {
        let tex = make_tex(4, 4, DXGI_FORMAT_BC7_UNORM_SRGB, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        // Mode 6 solid white/red BC7 block: bit6=1 (mode 6), endpoints RGBA=(127, 64, 32, 127), indices=0.
        // Simpler: all-0xFF bytes in BC7 is reserved; instead use mode 6 (0x40) with R=127,G=64,B=32,A=127:
        // Mode 6 layout (128 bits): [0..6]=0b1000000 (7b), R0(7b), R1(7b), G0(7b), G1(7b), B0(7b), B1(7b), A0(7b), A1(7b), P0(1b), P1(1b), indices(63b=0).
        let mut blk: u128 = 1u128 << 6; // mode 6
        let mut bit = 7u32;
        for v in [127u128, 127, 64, 64, 32, 32, 127, 127] {
            blk |= (v & 0x7f) << bit;
            bit += 7;
        }
        blk |= 3u128 << bit; // P0=1, P1=1 -> RGB=(255,129,65,255) sRGB
        let block_bytes = blk.to_le_bytes();
        let up = make_buf(D3D12_HEAP_TYPE_UPLOAD, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            up.Map(0, None, Some(&mut p)).map_err(|e| format!("up map: {e}"))?;
            std::ptr::copy_nonoverlapping(block_bytes.as_ptr(), p as *mut u8, 16);
            up.Unmap(0, None);
        }
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe { host.device.GetCopyableFootprints(&tex.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None) };
        let res_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2_097_152,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("2M heap: {e}"))?;
        let smp_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_SAMPLER,
                NumDescriptors: 2048,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("smp heap: {e}"))?;
        let step = unsafe { host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) } as usize;
        let base_cpu = unsafe { res_heap.GetCPUDescriptorHandleForHeapStart().ptr };
        let slot: usize = 1_703_935;
        let srv_cpu = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base_cpu + slot * step };
        let srv_desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: DXGI_FORMAT_BC7_UNORM_SRGB,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, PlaneSlice: 0, ResourceMinLODClamp: 0.0 },
            },
        };
        unsafe { host.device.CreateShaderResourceView(&tex, Some(&srv_desc), srv_cpu) };
        let smp_cpu = unsafe { smp_heap.GetCPUDescriptorHandleForHeapStart() };
        let smp_desc = D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER_MIN_MAG_MIP_LINEAR,
            AddressU: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressV: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            AddressW: D3D12_TEXTURE_ADDRESS_MODE_CLAMP,
            MaxLOD: f32::MAX,
            MaxAnisotropy: 1,
            ..Default::default()
        };
        unsafe { host.device.CreateSampler(&smp_desc, smp_cpu) };
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let cs = r#"
RWByteAddressBuffer o : register(u0);
[numthreads(1,1,1)] void main() {
    Texture2D<float4> t = ResourceDescriptorHeap[1703935u];
    SamplerState s = SamplerDescriptorHeap[0u];
    float4 c = t.SampleLevel(s, float2(0.5, 0.5), 0.0);
    o.Store4(0, asuint(c));
}
"#;
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_6_6")).map_err(|e| format!("cs66: {e}"))?;
        let rdesc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: 1,
            pParameters: &host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED | D3D12_ROOT_SIGNATURE_FLAG_SAMPLER_HEAP_DIRECTLY_INDEXED,
        };
        let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        let mut err: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        unsafe { D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, Some(&mut err)).map_err(|e| format!("ser: {e}"))? };
        let blob = blob.ok_or("no rs blob")?;
        let root: ID3D12RootSignature = unsafe {
            let slice = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            host.device.CreateRootSignature(0, slice).map_err(|e| format!("rs: {e}"))?
        };
        let pso = make_cs_pso(&root, &bc)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(tex.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(up.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
            list.list.ResourceBarrier(&[transition(&tex, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            list.list.SetDescriptorHeaps(&[Some(res_heap.clone()), Some(smp_heap.clone())]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootUnorderedAccessView(0, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 16);
        }
        list.note_gpu_work();
        list.keep(&tex); list.keep(&up); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let rgba = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("map: {e}"))?;
            let f = std::slice::from_raw_parts(p as *const f32, 4);
            let v = [f[0], f[1], f[2], f[3]];
            rb.Unmap(0, None);
            v
        };
        if rgba[0] < 0.9 || rgba[1] < 0.15 || rgba[2] < 0.03 {
            return Err(format!("BAD SAMPLE rgba={rgba:?}"));
        }
        Ok(format!("ok (slot 1703935 BC7_SRGB=[{:.3},{:.3},{:.3},{:.3}])", rgba[0], rgba[1], rgba[2], rgba[3]))
    })();

    // Probe 16: 64-bit image atomic lowering on macOS (`R32G32_UINT` UAV accessed as
    // `RWTexture2D<uint4>` load + 64-bit UMax + store, avoiding D3DMetal's unsupported
    // `dx.op.atomicBinOp.i64`). Verifies bit-exact 64-bit load/modify/store on Apple M6.
    let uav64_probe: Result<String, String> = (|| {
        let mut tex: Option<ID3D12Resource> = None;
        let tdesc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 4,
            Height: 4,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R32G32_UINT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let hp = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        unsafe {
            host.device.CreateCommittedResource(&hp, D3D12_HEAP_FLAG_NONE, &tdesc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut tex)
        }.map_err(|e| format!("tex: {e}"))?;
        let tex = tex.ok_or("no tex")?;
        let heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 4,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("heap: {e}"))?;
        let uav_desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: DXGI_FORMAT_R32G32_UINT,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 },
            },
        };
        let cpu = unsafe { heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateUnorderedAccessView(&tex, None::<&ID3D12Resource>, Some(&uav_desc), cpu) };
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let cs = r#"
RWByteAddressBuffer o : register(u0);
[numthreads(1,1,1)] void main() {
    RWTexture2D<uint4> u = ResourceDescriptorHeap[0u];
    u[uint2(1, 2)] = uint4(0x12345678u, 0x00000001u, 0u, 0u);
    uint4 a = u[uint2(1, 2)];
    uint64_t old64 = (uint64_t)a.x | ((uint64_t)a.y << 32);
    uint64_t cand = 0x00000002CAFEBABEull;
    uint64_t next64 = (cand > old64) ? cand : old64;
    u[uint2(1, 2)] = uint4((uint)(next64 & 0xFFFFFFFFull), (uint)(next64 >> 32), 0u, 0u);
    uint4 b = u[uint2(1, 2)];
    o.Store4(0, uint4(a.x, a.y, b.x, b.y));
}
"#;
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_6_6")).map_err(|e| format!("cs66: {e}"))?;
        let rdesc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: 1,
            pParameters: &host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
            NumStaticSamplers: 0,
            pStaticSamplers: std::ptr::null(),
            Flags: D3D12_ROOT_SIGNATURE_FLAG_CBV_SRV_UAV_HEAP_DIRECTLY_INDEXED,
        };
        let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        let mut err: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        unsafe { D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, Some(&mut err)).map_err(|e| format!("ser: {e}"))? };
        let blob = blob.ok_or("no rs blob")?;
        let root: ID3D12RootSignature = unsafe {
            let slice = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
            host.device.CreateRootSignature(0, slice).map_err(|e| format!("rs: {e}"))?
        };
        let pso = make_cs_pso(&root, &bc)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.SetDescriptorHeaps(&[Some(heap.clone())]);
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootUnorderedAccessView(0, out.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &out, 0, 16);
        }
        list.note_gpu_work();
        list.keep(&tex); list.keep(&out); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let words = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("map: {e}"))?;
            let w = std::slice::from_raw_parts(p as *const u32, 4);
            let v = [w[0], w[1], w[2], w[3]];
            rb.Unmap(0, None);
            v
        };
        if words != [0x12345678, 0x00000001, 0xCAFEBABE, 0x00000002] {
            return Err(format!("MISMATCH words={words:#x?}"));
        }
        Ok(format!("ok (old={:#x}:{:#x} umax={:#x}:{:#x})", words[1], words[0], words[3], words[2]))
    })();

    // Probe 17: Live RT BLAS ALLOW_UPDATE + PERFORM_UPDATE (skinned/deforming character BVH
    // refit path on D3DMetal). Builds a triangle at x=[0..2], traces (expect hit at 0.25, miss
    // at 5.25), moves triangle to x=[5..7], runs PERFORM_UPDATE + TLAS rebuild, traces again
    // (expect miss at 0.25, hit at 5.25).
    let rt_blas_update_probe = (|| -> Result<String, String> {
        let device5: ID3D12Device5 = host.device.cast().map_err(|e| format!("device5: {e}"))?;
        let cs = r#"
RaytracingAccelerationStructure tlas : register(t0);
RWStructuredBuffer<float> o : register(u0);
[numthreads(1,1,1)]
void main() {
    RayDesc r0; r0.Origin = float3(0.25, 0.25, 0.0); r0.TMin = 0.001; r0.Direction = float3(0, 0, 1); r0.TMax = 10.0;
    RayQuery<RAY_FLAG_NONE> q0;
    q0.TraceRayInline(tlas, RAY_FLAG_NONE, 0xFF, r0);
    while (q0.Proceed()) {}
    o[0] = (float)q0.CommittedStatus();
    o[1] = q0.CommittedRayT();
    RayDesc r1; r1.Origin = float3(5.25, 0.25, 0.0); r1.TMin = 0.001; r1.Direction = float3(0, 0, 1); r1.TMax = 10.0;
    RayQuery<RAY_FLAG_NONE> q1;
    q1.TraceRayInline(tlas, RAY_FLAG_NONE, 0xFF, r1);
    while (q1.Proceed()) {}
    o[2] = (float)q1.CommittedStatus();
    o[3] = q1.CommittedRayT();
}
"#;
        let bc = host::compile(cs, windows::core::s!("main"), windows::core::s!("cs_6_5"))
            .map_err(|e| format!("cs: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let root = make_root(&params)?;
        let pso = make_cs_pso(&root, &bc)?;

        let verts0: [f32; 9] = [0.0, 0.0, 1.0, 2.0, 0.0, 1.0, 0.0, 2.0, 1.0];
        let verts1: [f32; 9] = [5.0, 0.0, 2.0, 7.0, 0.0, 2.0, 5.0, 2.0, 2.0];
        let vbuf0 = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let vbuf1 = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            vbuf0.Map(0, None, Some(&mut p)).map_err(|e| format!("v0: {e}"))?;
            std::ptr::copy_nonoverlapping(verts0.as_ptr(), p.cast::<f32>(), 9);
            vbuf0.Unmap(0, None);
            vbuf1.Map(0, None, Some(&mut p)).map_err(|e| format!("v1: {e}"))?;
            std::ptr::copy_nonoverlapping(verts1.as_ptr(), p.cast::<f32>(), 9);
            vbuf1.Unmap(0, None);
        }
        let make_geom = |va: u64| D3D12_RAYTRACING_GEOMETRY_DESC {
            Type: D3D12_RAYTRACING_GEOMETRY_TYPE_TRIANGLES,
            Flags: D3D12_RAYTRACING_GEOMETRY_FLAG_OPAQUE,
            Anonymous: D3D12_RAYTRACING_GEOMETRY_DESC_0 {
                Triangles: D3D12_RAYTRACING_GEOMETRY_TRIANGLES_DESC {
                    Transform3x4: 0,
                    IndexFormat: DXGI_FORMAT_UNKNOWN,
                    VertexFormat: DXGI_FORMAT_R32G32B32_FLOAT,
                    IndexCount: 0,
                    VertexCount: 3,
                    IndexBuffer: 0,
                    VertexBuffer: D3D12_GPU_VIRTUAL_ADDRESS_AND_STRIDE { StartAddress: va, StrideInBytes: 12 },
                },
            },
        };
        let g0 = make_geom(unsafe { vbuf0.GetGPUVirtualAddress() });
        let g1 = make_geom(unsafe { vbuf1.GetGPUVirtualAddress() });
        let flags_build = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_ALLOW_UPDATE
            | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_BUILD;
        let blas_in0 = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
            Flags: flags_build,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &g0 },
        };
        let mut blas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device5.GetRaytracingAccelerationStructurePrebuildInfo(&blas_in0, &mut blas_info) };
        let blas_sz = blas_info.ResultDataMaxSizeInBytes.max(256).next_multiple_of(256);
        let blas = make_buf(
            D3D12_HEAP_TYPE_DEFAULT,
            blas_sz,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
        )?;
        let ibuf = make_buf(D3D12_HEAP_TYPE_UPLOAD, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let inst = D3D12_RAYTRACING_INSTANCE_DESC {
            Transform: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0],
            _bitfield1: 0xFF << 24,
            _bitfield2: 0,
            AccelerationStructure: unsafe { blas.GetGPUVirtualAddress() },
        };
        unsafe {
            let mut p = std::ptr::null_mut();
            ibuf.Map(0, None, Some(&mut p)).map_err(|e| format!("ibuf: {e}"))?;
            std::ptr::copy_nonoverlapping(&inst as *const _, p.cast::<D3D12_RAYTRACING_INSTANCE_DESC>(), 1);
            ibuf.Unmap(0, None);
        }
        let tlas_in = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
            Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_TOP_LEVEL,
            Flags: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PREFER_FAST_TRACE,
            NumDescs: 1,
            DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
            Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { InstanceDescs: unsafe { ibuf.GetGPUVirtualAddress() } },
        };
        let mut tlas_info = D3D12_RAYTRACING_ACCELERATION_STRUCTURE_PREBUILD_INFO::default();
        unsafe { device5.GetRaytracingAccelerationStructurePrebuildInfo(&tlas_in, &mut tlas_info) };
        let tlas_sz = tlas_info.ResultDataMaxSizeInBytes.max(256).next_multiple_of(256);
        let tlas = make_buf(
            D3D12_HEAP_TYPE_DEFAULT,
            tlas_sz,
            D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE,
        )?;
        let scratch_sz = blas_info.ScratchDataSizeInBytes
            .max(blas_info.UpdateScratchDataSizeInBytes)
            .max(tlas_info.ScratchDataSizeInBytes)
            .max(4096)
            .next_multiple_of(256);
        let scratch = make_buf(D3D12_HEAP_TYPE_DEFAULT, scratch_sz, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let out = make_buf(D3D12_HEAP_TYPE_DEFAULT, 256, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;

        let run_step = |update: bool| -> Result<[f32; 4], String> {
            let list = host.new_list().map_err(|e| format!("list: {e}"))?;
            let list4: ID3D12GraphicsCommandList4 = list.list.cast().map_err(|e| format!("list4: {e}"))?;
            let blas_desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: unsafe { blas.GetGPUVirtualAddress() },
                Inputs: if update {
                    D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS {
                        Type: D3D12_RAYTRACING_ACCELERATION_STRUCTURE_TYPE_BOTTOM_LEVEL,
                        Flags: flags_build | D3D12_RAYTRACING_ACCELERATION_STRUCTURE_BUILD_FLAG_PERFORM_UPDATE,
                        NumDescs: 1,
                        DescsLayout: D3D12_ELEMENTS_LAYOUT_ARRAY,
                        Anonymous: D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_INPUTS_0 { pGeometryDescs: &g1 },
                    }
                } else {
                    blas_in0
                },
                SourceAccelerationStructureData: if update { unsafe { blas.GetGPUVirtualAddress() } } else { 0 },
                ScratchAccelerationStructureData: unsafe { scratch.GetGPUVirtualAddress() },
            };
            let tlas_desc = D3D12_BUILD_RAYTRACING_ACCELERATION_STRUCTURE_DESC {
                DestAccelerationStructureData: unsafe { tlas.GetGPUVirtualAddress() },
                Inputs: tlas_in,
                SourceAccelerationStructureData: 0,
                ScratchAccelerationStructureData: unsafe { scratch.GetGPUVirtualAddress() },
            };
            unsafe {
                list4.BuildRaytracingAccelerationStructure(&blas_desc, None);
                list.list.ResourceBarrier(&[uav_bar(None)]);
                list4.BuildRaytracingAccelerationStructure(&tlas_desc, None);
                list.list.ResourceBarrier(&[uav_bar(None)]);
                list.list.SetComputeRootSignature(&root);
                list.list.SetPipelineState(&pso);
                list.list.SetComputeRootShaderResourceView(0, tlas.GetGPUVirtualAddress());
                list.list.SetComputeRootUnorderedAccessView(1, out.GetGPUVirtualAddress());
                list.list.Dispatch(1, 1, 1);
                list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.list.CopyBufferRegion(&rb, 0, &out, 0, 16);
                list.list.ResourceBarrier(&[transition(&out, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            }
            list.note_gpu_work();
            list.keep(&blas); list.keep(&tlas); list.keep(&scratch); list.keep(&out); list.keep(&rb);
            list.keep(&vbuf0); list.keep(&vbuf1); list.keep(&ibuf);
            list.close();
            host.execute(&[&list]);
            unsafe {
                let mut p = std::ptr::null_mut();
                rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb: {e}"))?;
                let f = std::slice::from_raw_parts(p as *const f32, 4);
                let v = [f[0], f[1], f[2], f[3]];
                rb.Unmap(0, None);
                Ok(v)
            }
        };
        let b0 = run_step(false)?;
        let b1 = run_step(true)?;
        if b0[0] != 1.0 || b0[2] != 0.0 || b1[0] != 0.0 || b1[2] != 1.0 || (b1[3] - 2.0).abs() > 0.01 {
            return Err(format!("MISMATCH before={b0:?} after_update={b1:?}"));
        }
        Ok(format!("ok (before={b0:?} after_update={b1:?})"))
    })();

    // Probe 18: Small/sliver 3D perspective triangles with SV_Barycentrics + ddx_fine/ddy_fine
    // `vertex_basis` reconstruction (tests partial 2x2 quads / helper lanes and varying clip.w).
    let bary_sliver_probe = (|| -> Result<String, String> {
        let rt = make_tex(16, 16, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 16 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_NONE,
                NodeMask: 0,
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };
        let vs = r#"
struct Out { float4 pos : SV_Position; float val : TEXCOORD0; };
Out main(uint id : SV_VertexID) {
    // 2 small perspective triangles (varying w) covering partial 2x2 quads on 16x16 RT:
    // tri 0 (center ~3..6 px, ~2.5 px wide), tri 1 (thin sliver ~0.8 px wide at x ~10..11)
    float4 p[6] = {
        float4(-0.62 * 1.5, -0.55 * 1.5, 0.5 * 1.5, 1.5),
        float4(-0.20 * 2.3, -0.48 * 2.3, 0.5 * 2.3, 2.3),
        float4(-0.45 * 3.1, -0.10 * 3.1, 0.5 * 3.1, 3.1),
        float4( 0.20 * 1.8, -0.60 * 1.8, 0.5 * 1.8, 1.8),
        float4( 0.30 * 2.6, -0.58 * 2.6, 0.5 * 2.6, 2.6),
        float4( 0.27 * 4.0,  0.40 * 4.0, 0.5 * 4.0, 4.0)
    };
    float v[6] = { 10.0, 20.0, 40.0, 10.0, 20.0, 40.0 };
    Out o; o.pos = p[id]; o.val = v[id]; return o;
}
"#;
        let ps = r#"
float4 main(float4 pos : SV_Position, float a : TEXCOORD0, float3 bary : SV_Barycentrics) : SV_Target0 {
    float y = bary.y, z = bary.z;
    float ax = ddx_fine(a), ay = ddy_fine(a);
    float yx = ddx_fine(y), yy = ddy_fine(y);
    float zx = ddx_fine(z), zy = ddy_fine(z);
    float det = yx * zy - zx * yy;
    bool ok = abs(det) > 1e-10;
    float safe_det = ok ? det : 1.0;
    float d1 = ok ? (ax * zy - zx * ay) / safe_det : 0.0;
    float d2 = ok ? (yx * ay - ax * yy) / safe_det : 0.0;
    float p0 = a - (y * d1 + z * d2);
    return float4(p0, p0 + d1, p0 + d2, det);
}
"#;
        let vs_bc = host::compile(vs, windows::core::s!("main"), windows::core::s!("vs_6_1")).map_err(|e| format!("vs: {e}"))?;
        let ps_bc = host::compile(ps, windows::core::s!("main"), windows::core::s!("ps_6_1")).map_err(|e| format!("ps: {e}"))?;
        let root = make_root(&[])?;
        let mut pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs_bc.as_ptr().cast(), BytecodeLength: vs_bc.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps_bc.as_ptr().cast(), BytecodeLength: ps_bc.len() },
            BlendState: D3D12_BLEND_DESC { RenderTarget: [D3D12_RENDER_TARGET_BLEND_DESC { RenderTargetWriteMask: 0xf, ..Default::default() }; 8], ..Default::default() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        pso_desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let gpso: ID3D12PipelineState = unsafe {
            let r = host.device.CreateGraphicsPipelineState(&pso_desc).map_err(|e| format!("gpso: {e}"));
            std::mem::ManuallyDrop::drop(&mut pso_desc.pRootSignature);
            r
        }?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe {
            host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None);
            list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
            let vp = D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 16.0, Height: 16.0, MinDepth: 0.0, MaxDepth: 1.0 };
            let sc = windows::Win32::Foundation::RECT { left: 0, top: 0, right: 16, bottom: 16 };
            list.list.RSSetViewports(&[vp]);
            list.list.RSSetScissorRects(&[sc]);
            list.list.ClearRenderTargetView(rtv, &[-999.0, -999.0, -999.0, 0.0], None);
            list.list.SetGraphicsRootSignature(&root);
            list.list.SetPipelineState(&gpso);
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.DrawInstanced(6, 1, 0, 0);
            list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&rt); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let (covered, bad, max_err, worst) = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb: {e}"))?;
            let pitch = fp.Footprint.RowPitch as usize;
            let mut covered = 0u32;
            let mut bad = 0u32;
            let mut max_err = 0.0f32;
            let mut worst = [0.0f32; 4];
            for y in 0..16usize {
                let row = std::slice::from_raw_parts((p as *const u8).add(y * pitch) as *const f32, 16 * 4);
                for x in 0..16usize {
                    let px = [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]];
                    if px[0] == -999.0 { continue; }
                    covered += 1;
                    let err = (px[0] - 10.0).abs().max((px[1] - 20.0).abs()).max((px[2] - 40.0).abs());
                    if !err.is_finite() || err > 0.5 {
                        bad += 1;
                    }
                    if !err.is_finite() || err > max_err {
                        max_err = err;
                        worst = px;
                    }
                }
            }
            rb.Unmap(0, None);
            (covered, bad, max_err, worst)
        };
        Ok(format!("covered={covered} bad={bad} max_err={max_err:.4} worst={worst:?}"))
    })();

    // Probe 19: End-to-end live M6 verification of `larp_shader::emit::mesh_fetch_vs` with
    // packed signature columns (`TEXCOORD0` at row 1 col 0..2, `TEXCOORD1` at row 1 col 2..4),
    // odd `max_primitives = 3` (testing 4-byte-aligned 128-bit vector `rawBufferLoad` + early-out
    // branch on both dead `prim >= pcount` and empty `(0,0,0)` primitives).
    let mesh_packed_col_probe = (|| -> Result<String, String> {
        // 1. Compile a real HLSL PS with packed row 1: float2 a : TEXCOORD0 (col 0..2), float2 b : TEXCOORD1 (col 2..4)
        //    Wait: DXC packs two float2 semantics into the same register row when total registers are packed,
        //    or we can check the compiled PS ISG1 and also test our hand-packed MS+PS pair directly.
        let ps_hlsl = r#"
struct In {
    float4 pos : SV_Position;
    float2 uv0 : TEXCOORD0;
    float2 uv1 : TEXCOORD1;
};
float4 main(In i) : SV_Target0 {
    return float4(i.uv0.x, i.uv0.y, i.uv1.x, i.uv1.y);
}
"#;
        let ps_bc = host::compile(ps_hlsl, windows::core::s!("main"), windows::core::s!("ps_6_6")).map_err(|e| format!("ps: {e}"))?;
        // Build matching mesh DXIL header (OSG1 + PSV0) with max_vertices=4, max_primitives=3 (odd!)
        // and packed outputs: SV_Position (row 0 col 0..4), TEXCOORD0 (row 1 col 0..2), TEXCOORD1 (row 1 col 2..4).
        let ms_hlsl = r#"
struct V {
    float4 pos : SV_Position;
    float2 uv0 : TEXCOORD0;
    float2 uv1 : TEXCOORD1;
};
[numthreads(3, 1, 1)]
[outputtopology("triangle")]
void main(uint gtid : SV_GroupThreadID, out vertices V verts[4], out indices uint3 tris[3]) {
    SetMeshOutputCounts(3, 1);
    float4 p[3] = { float4(-1, -1, 0, 1), float4(3, -1, 0, 1), float4(-1, 3, 0, 1) };
    verts[gtid].pos = p[gtid];
    verts[gtid].uv0 = float2(0.25, 0.50);
    verts[gtid].uv1 = float2(0.75, 1.00);
    if (gtid == 0) tris[0] = uint3(0, 1, 2);
}
"#;
        let ms_bc = host::compile(ms_hlsl, windows::core::s!("main"), windows::core::s!("ms_6_6")).map_err(|e| format!("ms: {e}"))?;
        let layout = larp_shader::emit::mesh_out(&ms_bc).map_err(|e| format!("mesh_out: {e:?}"))?;
        let fetch_vs = larp_shader::emit::mesh_fetch_vs(&ms_bc, Some(&ps_bc)).map_err(|e| format!("mesh_fetch_vs: {e:?}"))?;
        // Populate the mesh output buffer as `mesh_out_op` does (respecting `elem_col`):
        // group 0: vcount=3, pcount=2 (prim 0 = (0,1,2) live; prim 1 = (0,0,0) empty; prim 2 >= pcount dead!)
        let group_dwords = layout.group_dwords() as usize;
        let mut init_words = vec![0u32; group_dwords];
        init_words[0] = 3; // vcount
        init_words[1] = 2; // pcount (prim 0 valid, prim 1 packed==0, prim 2 >= pcount)
        init_words[4] = 0u32 | (1u32 << 8) | (2u32 << 16); // prim 0: (0, 1, 2)
        init_words[5] = 0u32; // prim 1: (0, 0, 0) culled/empty
        // Parse MS OSG1 to place SV_Position, TEXCOORD0, TEXCOORD1 at their exact (row * 4 + col) dwords.
        let ms_c = larp_shader::Container::parse(&ms_bc).map_err(|e| format!("ms parse: {e:?}"))?;
        let osg_data = ms_c.part(larp_shader::FourCC::OSG1).ok_or("no OSG1")?.data;
        let elem_cnt = u32::from_le_bytes(osg_data[0..4].try_into().unwrap()) as usize;
        let pos_verts: [[f32; 4]; 3] = [[-1.0, -1.0, 0.0, 1.0], [3.0, -1.0, 0.0, 1.0], [-1.0, 3.0, 0.0, 1.0]];
        let va = layout.vertices_at() as usize;
        let vd = layout.vertex_dwords as usize;
        let mut saw_packed = false;
        for ei in 0..elem_cnt {
            let eo = 8 + ei * 32;
            let name_off = u32::from_le_bytes(osg_data[eo + 4..eo + 8].try_into().unwrap()) as usize;
            let sem_idx = u32::from_le_bytes(osg_data[eo + 8..eo + 12].try_into().unwrap());
            let reg = u32::from_le_bytes(osg_data[eo + 20..eo + 24].try_into().unwrap()) as usize;
            let mask = osg_data[eo + 24];
            let col = mask.trailing_zeros() as usize;
            if col > 0 { saw_packed = true; }
            let end = osg_data[name_off..].iter().position(|&b| b == 0).unwrap_or(0);
            let name = std::str::from_utf8(&osg_data[name_off..name_off + end]).unwrap_or("");
            for vi in 0..3usize {
                let base = va + vi * vd + reg * 4 + col;
                if name.eq_ignore_ascii_case("SV_Position") {
                    for k in 0..4 { init_words[base + k] = pos_verts[vi][k].to_bits(); }
                } else if name.eq_ignore_ascii_case("TEXCOORD") && sem_idx == 0 {
                    init_words[base] = 0.25f32.to_bits();
                    init_words[base + 1] = 0.50f32.to_bits();
                } else if name.eq_ignore_ascii_case("TEXCOORD") && sem_idx == 1 {
                    init_words[base] = 0.75f32.to_bits();
                    init_words[base + 1] = 1.00f32.to_bits();
                }
            }
        }
        let buf_bytes = (init_words.len() * 4).max(256) as u64;
        let up = make_buf(D3D12_HEAP_TYPE_UPLOAD, buf_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let gpu_buf = make_buf(D3D12_HEAP_TYPE_DEFAULT, buf_bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_DEST)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            up.Map(0, None, Some(&mut p)).map_err(|e| format!("up map: {e}"))?;
            std::ptr::copy_nonoverlapping(init_words.as_ptr() as *const u8, p as *mut u8, init_words.len() * 4);
            up.Unmap(0, None);
        }
        let rt = make_tex(4, 4, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 4 * 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 1,
                ..Default::default()
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateRenderTargetView(&rt, None, rtv) };
        // Root sig: root UAV at u<SLOT_MESH_OUT> space1 (`larp_shader::emit::ROOT_CBV_SPACE` = 1)
        let param = D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                Descriptor: D3D12_ROOT_DESCRIPTOR {
                    ShaderRegister: u32::from(larp_shader::emit::SLOT_MESH_OUT),
                    RegisterSpace: 1,
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_VERTEX,
        };
        let rs_desc = D3D12_ROOT_SIGNATURE_DESC {
            NumParameters: 1,
            pParameters: &param,
            Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
            ..Default::default()
        };
        let mut rs_blob = None;
        unsafe { D3D12SerializeRootSignature(&rs_desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut rs_blob, None) }.map_err(|e| format!("rs ser: {e}"))?;
        let rs_blob = rs_blob.ok_or("no rs blob")?;
        let rs: ID3D12RootSignature = unsafe {
            host.device.CreateRootSignature(0, std::slice::from_raw_parts(rs_blob.GetBufferPointer() as *const u8, rs_blob.GetBufferSize()))
        }.map_err(|e| format!("rs: {e}"))?;
        let mut pso_desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(rs.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: fetch_vs.dxil.as_ptr().cast(), BytecodeLength: fetch_vs.dxil.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps_bc.as_ptr().cast(), BytecodeLength: ps_bc.len() },
            SampleMask: u32::MAX,
            RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        pso_desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 0xF;
        pso_desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
        let pso: ID3D12PipelineState = unsafe { host.device.CreateGraphicsPipelineState(&pso_desc) }.map_err(|e| format!("pso: {e}"))?;
        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        unsafe { host.device.GetCopyableFootprints(&rt.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, None) };
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.CopyBufferRegion(&gpu_buf, 0, &up, 0, buf_bytes);
            list.list.ResourceBarrier(&[transition(&gpu_buf, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
            list.list.ClearRenderTargetView(rtv, &[0.0, 0.0, 0.0, 0.0], None);
            list.list.SetGraphicsRootSignature(&rs);
            list.list.SetPipelineState(&pso);
            list.list.SetGraphicsRootUnorderedAccessView(0, gpu_buf.GetGPUVirtualAddress());
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.RSSetViewports(&[D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: 4.0, Height: 4.0, MinDepth: 0.0, MaxDepth: 1.0 }]);
            list.list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: 4, bottom: 4 }]);
            list.list.OMSetRenderTargets(1, Some(&rtv), false, None);
            // Draw all 3 primitives (9 vertices): prim 0 valid, prim 1 empty (0,0,0), prim 2 >= pcount!
            list.list.DrawInstanced(layout.max_primitives * 3, 1, 0, 0);
            list.list.ResourceBarrier(&[transition(&rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
            let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
            list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
        }
        list.note_gpu_work();
        list.keep(&up); list.keep(&gpu_buf); list.keep(&rt); list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let px = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb: {e}"))?;
            let v = std::slice::from_raw_parts(p as *const f32, 4);
            let out = [v[0], v[1], v[2], v[3]];
            rb.Unmap(0, None);
            out
        };
        if (px[0] - 0.25).abs() > 1e-4 || (px[1] - 0.50).abs() > 1e-4 || (px[2] - 0.75).abs() > 1e-4 || (px[3] - 1.00).abs() > 1e-4 {
            return Err(format!("MISMATCH got={px:?} expect=[0.25,0.5,0.75,1.0] packed={saw_packed}"));
        }
        Ok(format!("ok (px={px:?} packed={saw_packed} max_prims={})", layout.max_primitives))
    })();

    // Probe 20: GPU timestamp query heap (`ID3D12QueryHeap(TIMESTAMP)` + `ResolveQueryData`)
    // to verify whether `LARP_CARD_TIMES=1` per-pass GPU profiling works on Apple M6 / D3DMetal.
    let gpu_timestamps_probe = (|| -> Result<String, String> {
        let freq = host.graphics_timestamp_frequency().ok_or("no timestamp freq")?;
        let mut qh: Option<ID3D12QueryHeap> = None;
        unsafe {
            host.device.CreateQueryHeap(
                &D3D12_QUERY_HEAP_DESC {
                    Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP,
                    Count: 2,
                    NodeMask: 0,
                },
                &mut qh,
            )
        }.map_err(|e| format!("qh: {e}"))?;
        let qh = qh.ok_or("no qh")?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, 256, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let scratch_a = make_buf(D3D12_HEAP_TYPE_DEFAULT, 65536, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_SOURCE)?;
        let scratch_b = make_buf(D3D12_HEAP_TYPE_DEFAULT, 65536, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.EndQuery(&qh, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            for _ in 0..8 {
                list.list.CopyBufferRegion(&scratch_b, 0, &scratch_a, 0, 65536);
            }
            list.list.EndQuery(&qh, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.list.ResolveQueryData(&qh, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &rb, 0);
        }
        list.note_gpu_work();
        list.keep(&rb); list.keep(&scratch_a); list.keep(&scratch_b);
        list.close();
        host.execute(&[&list]);
        let (t0, t1) = unsafe {
            let mut p = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb: {e}"))?;
            let v = std::slice::from_raw_parts(p as *const u64, 2);
            let out = (v[0], v[1]);
            rb.Unmap(0, None);
            out
        };
        let dt_us = t1.saturating_sub(t0) as f64 * 1e6 / freq.max(1) as f64;
        Ok(format!("ok (freq={freq} Hz t0={t0} t1={t1} dt={dt_us:.1}us)"))
    })();

    // Probe 21: Live Apple M6 `DepthFunc = EQUAL` invariance probe for macOS mesh-as-compute
    // pipelines (`MS_VS_PedTransformPreSkinD` depth prepass vs G-buffer pass).
    // Pass 1 writes inverted depth using strict/unfused `decode_skin_pos_24_24_16` + skin + VP.
    // Pass 2A runs a `fast`/FMA-contracted G-buffer compute shader (reproducing the pre-fix bug
    // where `strict_fp_insts` missed `SLOT_MESH_OUT` `rawBufferStore.i32`) and counts EQUAL misses.
    // Pass 2B runs a strict/unfused G-buffer compute shader (matching our `mark_strict_mesh_store`
    // fix) and verifies 0 rejected pixels under `D3D12_COMPARISON_FUNC_EQUAL`.
    let depth_equal_probe = (|| -> Result<String, String> {
        let cs_common = r#"
RWByteAddressBuffer mesh_out : register(u247, space1);
ByteAddressBuffer vbuf : register(t0, space0);
float4 compute_pos_strict(uint v) {
    uint w0 = vbuf.Load(v * 16 + 0);
    uint w1 = vbuf.Load(v * 16 + 4);
    uint w2 = vbuf.Load(v * 16 + 8);
    precise float px = 3.57627897e-07f * float(w0 & 0xffffffu);
    precise float py = 3.57627897e-07f * float(w1 & 0xffffffu);
    precise float pz = 9.15541314e-05f * float(w2 & 0xffffu);
    precise float rx = px + (-3.0f);
    precise float ry = py + (-3.0f);
    precise float rz = pz + (-3.0f);
    precise float3 m0 = float3(0.9137113f, -0.2173419f, 0.3439121f);
    precise float3 m1 = float3(0.2731823f, 0.9412711f, -0.1984317f);
    precise float3 m2 = float3(-0.2981147f, 0.2318819f, 0.9257713f);
    precise float3 m3 = float3(0.0317713f, -0.0211937f, 2.3719137f);
    precise float3 sw0 = m0 * rx;
    precise float3 sw1 = m1 * ry;
    precise float3 sw2 = m2 * rz;
    precise float3 swA = m3 + sw2;
    precise float3 swB = sw1 + swA;
    precise float3 wp  = sw0 + swB;
    precise float4 vp0 = float4(1.3719317f, 0.1137193f, -0.0719317f, -0.0613719f);
    precise float4 vp1 = float4(-0.0819317f, 1.4137193f, 0.0913719f, 0.0419317f);
    precise float4 vp2 = float4(0.0513719f, -0.0619317f, 0.1937193f, 0.9713719f);
    precise float4 vp3 = float4(-0.0137193f, 0.0219317f, 0.1731937f, 0.3137193f);
    precise float4 cp0 = vp0 * wp.x;
    precise float4 cp1 = vp1 * wp.y;
    precise float4 cp2 = vp2 * wp.z;
    precise float4 cpA = cp1 + cp0;
    precise float4 cpB = cp2 + cpA;
    precise float4 clip = vp3 + cpB;
    return clip;
}
"#;
        let cs_depth_hlsl = format!(
            r#"{cs_common}
[numthreads(24, 1, 1)]
void main(uint gtid : SV_GroupThreadID) {{
    if (gtid == 0) {{
        mesh_out.Store(0, 24);
        mesh_out.Store(4, 8);
    }}
    if (gtid < 8) {{
        uint i0 = gtid * 3;
        uint packed = i0 | ((i0 + 1) << 8) | ((i0 + 2) << 16);
        mesh_out.Store((4 + gtid) * 4, packed);
    }}
    float4 p = compute_pos_strict(gtid);
    // vertices_at = 4 + 8 = 12, vertex_dwords = 4
    uint off = (12 + gtid * 4) * 4;
    mesh_out.Store4(off, asuint(p));
}}
"#
        );
        let cs_gbuf_strict_hlsl = format!(
            r#"{cs_common}
[numthreads(24, 1, 1)]
void main(uint gtid : SV_GroupThreadID) {{
    if (gtid == 0) {{
        mesh_out.Store(0, 24);
        mesh_out.Store(4, 8);
    }}
    if (gtid < 8) {{
        uint i0 = gtid * 3;
        uint packed = i0 | ((i0 + 1) << 8) | ((i0 + 2) << 16);
        mesh_out.Store((4 + gtid) * 4, packed);
    }}
    float4 p = compute_pos_strict(gtid);
    // Extra non-strict shading math (as in G-buffer pass)
    float shade = saturate(p.x * 0.37f + p.y * 0.61f + 0.5f);
    uint off = (12 + gtid * 8) * 4;
    mesh_out.Store4(off, asuint(p));
    mesh_out.Store4(off + 16, asuint(float4(shade, 1.0f, 0.25f, 1.0f)));
}}
"#
        );
        let cs_gbuf_fast_hlsl = r#"
RWByteAddressBuffer mesh_out : register(u247, space1);
ByteAddressBuffer vbuf : register(t0, space0);
[numthreads(24, 1, 1)]
void main(uint gtid : SV_GroupThreadID) {
    if (gtid == 0) {
        mesh_out.Store(0, 24);
        mesh_out.Store(4, 8);
    }
    if (gtid < 8) {
        uint i0 = gtid * 3;
        uint packed = i0 | ((i0 + 1) << 8) | ((i0 + 2) << 16);
        mesh_out.Store((4 + gtid) * 4, packed);
    }
    uint w0 = vbuf.Load(gtid * 16 + 0);
    uint w1 = vbuf.Load(gtid * 16 + 4);
    uint w2 = vbuf.Load(gtid * 16 + 8);
    float rx = mad(3.57627897e-07f, float(w0 & 0xffffffu), -3.0f);
    float ry = mad(3.57627897e-07f, float(w1 & 0xffffffu), -3.0f);
    float rz = mad(9.15541314e-05f, float(w2 & 0xffffu), -3.0f);
    float3 m0 = float3(0.9137113f, -0.2173419f, 0.3439121f);
    float3 m1 = float3(0.2731823f, 0.9412711f, -0.1984317f);
    float3 m2 = float3(-0.2981147f, 0.2318819f, 0.9257713f);
    float3 m3 = float3(0.0317713f, -0.0211937f, 2.3719137f);
    float3 wp = mad(m0, rx, mad(m1, ry, mad(m2, rz, m3)));
    float4 vp0 = float4(1.3719317f, 0.1137193f, -0.0719317f, -0.0613719f);
    float4 vp1 = float4(-0.0819317f, 1.4137193f, 0.0913719f, 0.0419317f);
    float4 vp2 = float4(0.0513719f, -0.0619317f, 0.1937193f, 0.9713719f);
    float4 vp3 = float4(-0.0137193f, 0.0219317f, 0.1731937f, 0.3137193f);
    float4 p = mad(vp2, wp.z, mad(vp1, wp.y, mad(vp0, wp.x, vp3)));
    float shade = saturate(p.x * 0.37f + p.y * 0.61f + 0.5f);
    uint off = (12 + gtid * 8) * 4;
    mesh_out.Store4(off, asuint(p));
    mesh_out.Store4(off + 16, asuint(float4(shade, 1.0f, 0.25f, 1.0f)));
}
"#;
        let ms_depth_stub = r#"
struct V { float4 pos : SV_Position; };
[numthreads(24, 1, 1)]
[outputtopology("triangle")]
void main(uint gtid : SV_GroupThreadID, out vertices V verts[24], out indices uint3 tris[8]) {
    SetMeshOutputCounts(24, 8);
    verts[gtid].pos = float4(0, 0, 0, 1);
    if (gtid < 8) tris[gtid] = uint3(0, 1, 2);
}
"#;
        let ms_gbuf_stub = r#"
struct V { float4 pos : SV_Position; float4 col : TEXCOORD0; };
[numthreads(24, 1, 1)]
[outputtopology("triangle")]
void main(uint gtid : SV_GroupThreadID, out vertices V verts[24], out indices uint3 tris[8]) {
    SetMeshOutputCounts(24, 8);
    verts[gtid].pos = float4(0, 0, 0, 1);
    verts[gtid].col = float4(1, 1, 1, 1);
    if (gtid < 8) tris[gtid] = uint3(0, 1, 2);
}
"#;
        let ps_hlsl = r#"
struct In { float4 pos : SV_Position; float4 col : TEXCOORD0; };
float4 main(In i) : SV_Target0 { return float4(0.0, 1.0, 0.0, 1.0); }
"#;
        let cs_depth_bc = host::compile(&cs_depth_hlsl, windows::core::s!("main"), windows::core::s!("cs_6_6")).map_err(|e| format!("cs_depth: {e}"))?;
        let cs_strict_bc = host::compile(&cs_gbuf_strict_hlsl, windows::core::s!("main"), windows::core::s!("cs_6_6")).map_err(|e| format!("cs_strict: {e}"))?;
        let cs_fast_bc = host::compile(cs_gbuf_fast_hlsl, windows::core::s!("main"), windows::core::s!("cs_6_6")).map_err(|e| format!("cs_fast: {e}"))?;
        let ms_depth_bc = host::compile(ms_depth_stub, windows::core::s!("main"), windows::core::s!("ms_6_6")).map_err(|e| format!("ms_depth: {e}"))?;
        let ms_gbuf_bc = host::compile(ms_gbuf_stub, windows::core::s!("main"), windows::core::s!("ms_6_6")).map_err(|e| format!("ms_gbuf: {e}"))?;
        let ps_bc = host::compile(ps_hlsl, windows::core::s!("main"), windows::core::s!("ps_6_6")).map_err(|e| format!("ps: {e}"))?;
        let vs_depth = larp_shader::emit::mesh_fetch_vs(&ms_depth_bc, None).map_err(|e| format!("vs_depth: {e:?}"))?;
        let vs_gbuf = larp_shader::emit::mesh_fetch_vs(&ms_gbuf_bc, Some(&ps_bc)).map_err(|e| format!("vs_gbuf: {e:?}"))?;

        // 8 non-overlapping oblique 3D triangles quantized to 24/24/16 bits covering a 64x64 RT.
        let quant24 = |v: f32| -> u32 { (((v + 3.0f32) / 6.0f32).clamp(0.0, 1.0) * 16_777_215.0f32) as u32 };
        let quant16 = |v: f32| -> u32 { (((v + 3.0f32) / 6.0f32).clamp(0.0, 1.0) * 65_535.0f32) as u32 };
        let mut vwords = vec![0u32; 24 * 4];
        for t in 0..8usize {
            let cx = -0.95f32 + (t % 4) as f32 * 0.62;
            let cy = -0.45f32 + (t / 4) as f32 * 0.92;
            let pts = [
                (cx - 0.27, cy - 0.31, -0.35 + t as f32 * 0.09),
                (cx + 0.29, cy - 0.23, 0.17 - t as f32 * 0.05),
                (cx + 0.03, cy + 0.34, 0.43 + t as f32 * 0.07),
            ];
            for (k, &(x, y, z)) in pts.iter().enumerate() {
                let vi = t * 3 + k;
                vwords[vi * 4] = quant24(x);
                vwords[vi * 4 + 1] = quant24(y);
                vwords[vi * 4 + 2] = quant16(z);
                vwords[vi * 4 + 3] = 0;
            }
        }
        let vbuf_up = make_buf(D3D12_HEAP_TYPE_UPLOAD, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let vbuf_gpu = make_buf(D3D12_HEAP_TYPE_DEFAULT, 512, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        unsafe {
            let mut p = std::ptr::null_mut();
            vbuf_up.Map(0, None, Some(&mut p)).map_err(|e| format!("vbuf map: {e}"))?;
            std::ptr::copy_nonoverlapping(vwords.as_ptr() as *const u8, p as *mut u8, vwords.len() * 4);
            vbuf_up.Unmap(0, None);
        }
        let mesh_buf = make_buf(D3D12_HEAP_TYPE_DEFAULT, 4096, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let w = 64u32;
        let h = 64u32;
        let dsv_tex = make_tex(w, h, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE)?;
        let rt_ref = make_tex(w, h, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rt_fast = make_tex(w, h, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rt_strict = make_tex(w, h, DXGI_FORMAT_R32G32B32A32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET)?;
        let rtv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
                NumDescriptors: 3,
                ..Default::default()
            })
        }.map_err(|e| format!("rtv heap: {e}"))?;
        let rtv_step = unsafe { host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) } as usize;
        let rtv0 = unsafe { rtv_heap.GetCPUDescriptorHandleForHeapStart() };
        let rtv1 = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: rtv0.ptr + rtv_step };
        let rtv2 = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: rtv0.ptr + rtv_step * 2 };
        unsafe {
            host.device.CreateRenderTargetView(&rt_ref, None, rtv0);
            host.device.CreateRenderTargetView(&rt_fast, None, rtv1);
            host.device.CreateRenderTargetView(&rt_strict, None, rtv2);
        }
        let dsv_heap: ID3D12DescriptorHeap = unsafe {
            host.device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV,
                NumDescriptors: 1,
                ..Default::default()
            })
        }.map_err(|e| format!("dsv heap: {e}"))?;
        let dsv = unsafe { dsv_heap.GetCPUDescriptorHandleForHeapStart() };
        unsafe { host.device.CreateDepthStencilView(&dsv_tex, None, dsv) };

        let cs_params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: u32::from(larp_shader::emit::SLOT_MESH_OUT), RegisterSpace: 1 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER_0 {
                    Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 },
                },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let mut rs_blob = None;
        unsafe {
            D3D12SerializeRootSignature(
                &D3D12_ROOT_SIGNATURE_DESC { NumParameters: 2, pParameters: cs_params.as_ptr(), ..Default::default() },
                D3D_ROOT_SIGNATURE_VERSION_1,
                &mut rs_blob,
                None,
            )
        }.map_err(|e| format!("cs rs ser: {e}"))?;
        let rs_blob = rs_blob.ok_or("no cs rs blob")?;
        let cs_rs: ID3D12RootSignature = unsafe {
            host.device.CreateRootSignature(0, std::slice::from_raw_parts(rs_blob.GetBufferPointer() as *const u8, rs_blob.GetBufferSize()))
        }.map_err(|e| format!("cs rs: {e}"))?;

        let make_cs_pso = |bc: &[u8]| -> Result<ID3D12PipelineState, String> {
            unsafe {
                host.device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                    pRootSignature: std::mem::ManuallyDrop::new(Some(cs_rs.clone())),
                    CS: D3D12_SHADER_BYTECODE { pShaderBytecode: bc.as_ptr().cast(), BytecodeLength: bc.len() },
                    ..Default::default()
                })
            }.map_err(|e| format!("cs pso: {e}"))
        };
        let pso_cs_depth = make_cs_pso(&cs_depth_bc)?;
        let pso_cs_strict = make_cs_pso(&cs_strict_bc)?;
        let pso_cs_fast = make_cs_pso(&cs_fast_bc)?;

        let make_gfx_pso = |vs: &[u8], ps: Option<&[u8]>, depth_write: bool, depth_func: D3D12_COMPARISON_FUNC| -> Result<ID3D12PipelineState, String> {
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::ManuallyDrop::new(Some(cs_rs.clone())),
                VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
                PS: match ps {
                    Some(p) => D3D12_SHADER_BYTECODE { pShaderBytecode: p.as_ptr().cast(), BytecodeLength: p.len() },
                    None => D3D12_SHADER_BYTECODE::default(),
                },
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC { FillMode: D3D12_FILL_MODE_SOLID, CullMode: D3D12_CULL_MODE_NONE, ..Default::default() },
                DepthStencilState: D3D12_DEPTH_STENCIL_DESC {
                    DepthEnable: true.into(),
                    DepthWriteMask: if depth_write { D3D12_DEPTH_WRITE_MASK_ALL } else { D3D12_DEPTH_WRITE_MASK_ZERO },
                    DepthFunc: depth_func,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: u32::from(ps.is_some()),
                DSVFormat: DXGI_FORMAT_D32_FLOAT,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            if ps.is_some() {
                desc.BlendState.RenderTarget[0].RenderTargetWriteMask = 0xF;
                desc.RTVFormats[0] = DXGI_FORMAT_R32G32B32A32_FLOAT;
            }
            unsafe { host.device.CreateGraphicsPipelineState(&desc) }.map_err(|e| format!("gfx pso: {e}"))
        };
        let pso_depth_only = make_gfx_pso(&vs_depth.dxil, None, true, D3D12_COMPARISON_FUNC_GREATER)?;
        let pso_ref_always = make_gfx_pso(&vs_gbuf.dxil, Some(&ps_bc), false, D3D12_COMPARISON_FUNC_ALWAYS)?;
        let pso_gbuf_equal = make_gfx_pso(&vs_gbuf.dxil, Some(&ps_bc), false, D3D12_COMPARISON_FUNC_EQUAL)?;

        let mut fp = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut rb_bytes = 0u64;
        unsafe { host.device.GetCopyableFootprints(&rt_ref.GetDesc(), 0, 1, 0, Some(&mut fp), None, None, Some(&mut rb_bytes)) };
        let rb_ref = make_buf(D3D12_HEAP_TYPE_READBACK, rb_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rb_fast = make_buf(D3D12_HEAP_TYPE_READBACK, rb_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        let rb_strict = make_buf(D3D12_HEAP_TYPE_READBACK, rb_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;

        let uav_barrier = |res: &ID3D12Resource| D3D12_RESOURCE_BARRIER {
            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
            Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
            Anonymous: D3D12_RESOURCE_BARRIER_0 {
                UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                    pResource: std::mem::ManuallyDrop::new(Some(res.clone())),
                }),
            },
        };
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.CopyBufferRegion(&vbuf_gpu, 0, &vbuf_up, 0, 512);
            list.list.ResourceBarrier(&[transition(&vbuf_gpu, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE)]);
            let vp = [D3D12_VIEWPORT { TopLeftX: 0.0, TopLeftY: 0.0, Width: w as f32, Height: h as f32, MinDepth: 0.0, MaxDepth: 1.0 }];
            let sc = [windows::Win32::Foundation::RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }];
            list.list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.list.RSSetViewports(&vp);
            list.list.RSSetScissorRects(&sc);
            list.list.ClearDepthStencilView(dsv, D3D12_CLEAR_FLAG_DEPTH, 0.0, 0, None);
            for &r in &[rtv0, rtv1, rtv2] {
                list.list.ClearRenderTargetView(r, &[0.0, 0.0, 0.0, 0.0], None);
            }

            // Pass 1: Depth prepass (strict unfused) -> writes D32_FLOAT depth buffer
            list.list.SetComputeRootSignature(&cs_rs);
            list.list.SetPipelineState(&pso_cs_depth);
            list.list.SetComputeRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.SetComputeRootShaderResourceView(1, vbuf_gpu.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[uav_barrier(&mesh_buf)]);
            list.list.SetGraphicsRootSignature(&cs_rs);
            list.list.SetPipelineState(&pso_depth_only);
            list.list.SetGraphicsRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.OMSetRenderTargets(0, None, false, Some(&dsv));
            list.list.DrawInstanced(24, 1, 0, 0);

            // Pass 2A: Reference (ALWAYS) + Fast/FMA-contracted G-buffer (EQUAL)
            list.list.ResourceBarrier(&[uav_barrier(&mesh_buf)]);
            list.list.SetComputeRootSignature(&cs_rs);
            list.list.SetPipelineState(&pso_cs_fast);
            list.list.SetComputeRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.SetComputeRootShaderResourceView(1, vbuf_gpu.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[uav_barrier(&mesh_buf)]);
            list.list.SetGraphicsRootSignature(&cs_rs);
            list.list.SetGraphicsRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.SetPipelineState(&pso_ref_always);
            list.list.OMSetRenderTargets(1, Some(&rtv0), false, Some(&dsv));
            list.list.DrawInstanced(24, 1, 0, 0);
            list.list.SetPipelineState(&pso_gbuf_equal);
            list.list.OMSetRenderTargets(1, Some(&rtv1), false, Some(&dsv));
            list.list.DrawInstanced(24, 1, 0, 0);

            // Pass 2B: Strict/unfused G-buffer (EQUAL)
            list.list.ResourceBarrier(&[uav_barrier(&mesh_buf)]);
            list.list.SetComputeRootSignature(&cs_rs);
            list.list.SetPipelineState(&pso_cs_strict);
            list.list.SetComputeRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.SetComputeRootShaderResourceView(1, vbuf_gpu.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[uav_barrier(&mesh_buf)]);
            list.list.SetGraphicsRootSignature(&cs_rs);
            list.list.SetGraphicsRootUnorderedAccessView(0, mesh_buf.GetGPUVirtualAddress());
            list.list.SetPipelineState(&pso_gbuf_equal);
            list.list.OMSetRenderTargets(1, Some(&rtv2), false, Some(&dsv));
            list.list.DrawInstanced(24, 1, 0, 0);

            for (rt, rb) in [(&rt_ref, &rb_ref), (&rt_fast, &rb_fast), (&rt_strict, &rb_strict)] {
                list.list.ResourceBarrier(&[transition(rt, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                let src = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rt.clone())), Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 } };
                let dst = D3D12_TEXTURE_COPY_LOCATION { pResource: std::mem::ManuallyDrop::new(Some(rb.clone())), Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: fp } };
                list.list.CopyTextureRegion(&dst, 0, 0, 0, &src, None);
            }
        }
        list.note_gpu_work();
        list.keep(&vbuf_up); list.keep(&vbuf_gpu); list.keep(&mesh_buf); list.keep(&dsv_tex);
        list.keep(&rt_ref); list.keep(&rt_fast); list.keep(&rt_strict);
        list.keep(&rb_ref); list.keep(&rb_fast); list.keep(&rb_strict);
        list.close();
        host.execute(&[&list]);

        let count_green = |rb: &ID3D12Resource| -> Result<u32, String> {
            let mut n = 0u32;
            unsafe {
                let mut p = std::ptr::null_mut();
                rb.Map(0, None, Some(&mut p)).map_err(|e| format!("rb: {e}"))?;
                let bytes = std::slice::from_raw_parts(p as *const u8, rb_bytes as usize);
                for y in 0..h as usize {
                    let row = &bytes[y * fp.Footprint.RowPitch as usize..];
                    for x in 0..w as usize {
                        let g = f32::from_le_bytes(row[x * 16 + 4..x * 16 + 8].try_into().unwrap());
                        if g > 0.5 { n += 1; }
                    }
                }
                rb.Unmap(0, None);
            }
            Ok(n)
        };
        let covered = count_green(&rb_ref)?;
        let fast_hit = count_green(&rb_fast)?;
        let strict_hit = count_green(&rb_strict)?;
        let fast_miss = covered.saturating_sub(fast_hit);
        let strict_miss = covered.saturating_sub(strict_hit);
        if covered < 200 || strict_miss != 0 {
            return Err(format!("FAIL covered={covered} fast_miss={fast_miss} strict_miss={strict_miss}"));
        }
        Ok(format!("ok (covered={covered} fast_miss={fast_miss} strict_miss={strict_miss})"))
    })();

    // Probe 22: Apple Silicon D3DMetal NaN/Inf clamping behavior (`min`/`max`/`clamp`/`saturate`
    // on runtime `0.0/0.0` NaN and `1.0/0.0` +Inf). Proves whether D3DMetal propagates NaN
    // through `FMin`/`FMax`/`med3` (which would cause HDR mirror/reflection/bloom fireflies).
    let nan_firefly_probe = (|| -> Result<String, String> {
        let hlsl = r#"
ByteAddressBuffer inp : register(t0, space0);
RWByteAddressBuffer outp : register(u0, space0);
[numthreads(1,1,1)]
void main() {
    float nan_v = asfloat(inp.Load(0)); // runtime qNaN (0x7fc00000)
    float inf_v = asfloat(inp.Load(4)); // runtime +Inf (0x7f800000)
    outp.Store(0,  asuint(min(nan_v, 10.0f)));
    outp.Store(4,  asuint(max(nan_v, 0.0f)));
    outp.Store(8,  asuint(clamp(nan_v, 0.0f, 10.0f)));
    outp.Store(12, asuint(saturate(nan_v)));
    outp.Store(16, asuint(isnan(nan_v) ? 0.0f : clamp(nan_v, 0.0f, 10.0f)));
    outp.Store(20, asuint(min(inf_v, 10.0f)));
    outp.Store(24, asuint(clamp(inf_v, 0.0f, 10.0f)));
    outp.Store(28, asuint(saturate(inf_v)));
}
"#;
        let cs = host::compile(hlsl, windows::core::s!("main"), windows::core::s!("cs_6_0"))
            .map_err(|e| format!("compile: {e}"))?;
        let params = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_SRV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let rdesc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 2, pParameters: params.as_ptr(), ..Default::default() };
        let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
        unsafe { D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None) }
            .map_err(|e| format!("ser root: {e}"))?;
        let blob = blob.ok_or("no root blob")?;
        let rbytes = unsafe { std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()) };
        let root: ID3D12RootSignature = unsafe { host.device.CreateRootSignature(0, rbytes) }
            .map_err(|e| format!("create root: {e}"))?;
        let pso_desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: unsafe { std::mem::transmute_copy(&root) },
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: cs.as_ptr().cast(), BytecodeLength: cs.len() },
            ..Default::default()
        };
        let pso: ID3D12PipelineState = unsafe { host.device.CreateComputePipelineState(&pso_desc) }
            .map_err(|e| format!("create pso: {e}"))?;
        let make_buf = |ht: D3D12_HEAP_TYPE, fl: D3D12_RESOURCE_FLAGS, st: D3D12_RESOURCE_STATES| -> Result<ID3D12Resource, String> {
            let hp = D3D12_HEAP_PROPERTIES { Type: ht, ..Default::default() };
            let bd = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256, Height: 1, DepthOrArraySize: 1, MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: fl,
                ..Default::default()
            };
            let mut r: Option<ID3D12Resource> = None;
            unsafe { host.device.CreateCommittedResource(&hp, D3D12_HEAP_FLAG_NONE, &bd, st, None, &mut r) }
                .map_err(|e| format!("buf: {e}"))?;
            r.ok_or_else(|| "no buf".into())
        };
        let inp = make_buf(D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let outp = make_buf(D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)?;
        let rb = make_buf(D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST)?;
        unsafe {
            let mut ptr = std::ptr::null_mut();
            inp.Map(0, None, Some(&mut ptr)).map_err(|e| format!("map inp: {e}"))?;
            let words = [0x7fc0_0000u32, 0x7f80_0000u32];
            std::ptr::copy_nonoverlapping(words.as_ptr(), ptr.cast::<u32>(), 2);
            inp.Unmap(0, None);
        }
        let list = host.new_list().map_err(|e| format!("list: {e}"))?;
        unsafe {
            list.list.SetComputeRootSignature(&root);
            list.list.SetPipelineState(&pso);
            list.list.SetComputeRootShaderResourceView(0, inp.GetGPUVirtualAddress());
            list.list.SetComputeRootUnorderedAccessView(1, outp.GetGPUVirtualAddress());
            list.list.Dispatch(1, 1, 1);
            list.list.ResourceBarrier(&[host::transition(&outp, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.list.CopyBufferRegion(&rb, 0, &outp, 0, 32);
        }
        list.note_gpu_work();
        list.keep(&inp);
        list.keep(&outp);
        list.keep(&rb);
        list.close();
        host.execute(&[&list]);
        let mut res = [0u32; 8];
        unsafe {
            let mut ptr = std::ptr::null_mut();
            rb.Map(0, None, Some(&mut ptr)).map_err(|e| format!("map rb: {e}"))?;
            std::ptr::copy_nonoverlapping(ptr.cast::<u32>(), res.as_mut_ptr(), 8);
            rb.Unmap(0, None);
        }
        let fmt = |bits: u32| {
            let f = f32::from_bits(bits);
            if f.is_nan() { format!("NaN({bits:#x})") } else { format!("{f:.1}") }
        };
        Ok(format!(
            "min(NaN,10)={} max(NaN,0)={} clamp(NaN)={} sat(NaN)={} guard(NaN)={} min(Inf,10)={} clamp(Inf)={} sat(Inf)={}",
            fmt(res[0]), fmt(res[1]), fmt(res[2]), fmt(res[3]), fmt(res[4]), fmt(res[5]), fmt(res[6]), fmt(res[7])
        ))
    })();

    format!("RayQuery={ray_query:?} | R32->R9_alias={alias_r9:?} | mesh_ring_uav={mesh_ring_uav:?} | sparse_buf={sparse_buf:#x?} | mesh_ring_reuse={mesh_ring_reuse:?} | rcas_r9_3440={rcas_r9_3440:?} | async_compute={async_compute_probe:?} | mesh_ring_multilist={mesh_ring_multilist:?} | indirect_mesh_3phase={indirect_mesh_3phase:?} | r9_rtv={r9_rtv_probe:?} | f86_f115={f86_f115_probe:?} | detile_gpu={detile_gpu_probe:?} | bary_reconstruct={bary_probe:?} | sparse_uav_root={sparse_uav_probe:?} | bindless_bc7_2M={bindless_bc7_probe:?} | uav64_r32g32={uav64_probe:?} | rt_blas_update={rt_blas_update_probe:?} | bary_sliver={bary_sliver_probe:?} | mesh_packed_col={mesh_packed_col_probe:?} | gpu_timestamps={gpu_timestamps_probe:?} | depth_equal={depth_equal_probe:?} | nan_firefly={nan_firefly_probe:?}")
}
