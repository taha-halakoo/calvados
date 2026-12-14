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
