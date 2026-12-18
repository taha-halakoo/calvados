//! `calvados --gpu-bench`: where the CPU time of a frame's command lists goes on the host
//! device (D3DMetal under Rosetta), with no title. A frame of GTA VI in the world is about
//! 1,200-2,400 draws in ~208 lists sent in ~20 `ExecuteCommandLists` calls; the run of
//! 2026-12-16 spent 17-28 ms a frame on `larp-submit-ahead` sending them, while the GPU
//! worked 12-20 ms. This measures, for the same shape of work, recording, `Close`,
//! `ExecuteCommandLists` and the GPU, one thread or several, so the time is placed in
//! D3DMetal or in larp-gpu.

use std::time::Instant;

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

struct Kit {
    device: ID3D12Device,
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    rtv: D3D12_CPU_DESCRIPTOR_HANDLE,
    _target: ID3D12Resource,
    _heap: ID3D12DescriptorHeap,
}

const VS: &str = "cbuffer c : register(b0) { float4 k; };\n\
float4 main(uint v : SV_VertexID) : SV_Position {\n\
  float2 p = float2((v << 1) & 2, v & 2) * 0.02 + k.xy;\n\
  return float4(p * 2 - 1, 0, 1);\n}\n";
const PS: &str = "cbuffer c : register(b0) { float4 k; };\n\
float4 main() : SV_Target { return float4(k.zw, 0.5, 1); }\n";

fn kit() -> Result<Kit, String> {
    let host = crate::host::host().ok_or("no host device")?;
    let device = host.device.clone();
    let vs = crate::host::compile(VS, windows::core::s!("main"), windows::core::s!("vs_5_1")).map_err(|e| format!("vs: {e}"))?;
    let ps = crate::host::compile(PS, windows::core::s!("main"), windows::core::s!("ps_5_1")).map_err(|e| format!("ps: {e}"))?;
    let par = [D3D12_ROOT_PARAMETER {
        ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
        Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 4 } },
        ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
    }];
    let rdesc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 1, pParameters: par.as_ptr(), ..Default::default() };
    // SAFETY: plain creation calls with descriptions that outlive them.
    unsafe {
        let mut blob = None;
        D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).map_err(|e| format!("rs: {e}"))?;
        let blob = blob.ok_or("rs blob")?;
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes).map_err(|e| format!("root: {e}"))?;
        let mut d = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr().cast(), BytecodeLength: ps.len() },
            SampleMask: u32::MAX,
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        d.RTVFormats[0] = DXGI_FORMAT_R8G8B8A8_UNORM;
        d.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        d.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        d.BlendState.RenderTarget[0].RenderTargetWriteMask = 0xF;
        let pso = device.CreateGraphicsPipelineState(&d).map_err(|e| format!("pso: {e}"));
        let _ = std::mem::ManuallyDrop::into_inner(d.pRootSignature);
        let pso: ID3D12PipelineState = pso?;
        let heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 1, ..Default::default() })
            .map_err(|e| format!("rtv heap: {e}"))?;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 1920,
            Height: 1080,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
            ..Default::default()
        };
        let mut target: Option<ID3D12Resource> = None;
        device
            .CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_RENDER_TARGET,
                None,
                &mut target,
            )
            .map_err(|e| format!("target: {e}"))?;
        let target = target.ok_or("target")?;
        let rtv = heap.GetCPUDescriptorHandleForHeapStart();
        device.CreateRenderTargetView(&target, None, rtv);
        Ok(Kit { device, root, pso, rtv, _target: target, _heap: heap })
    }
}

struct Lists {
    allocs: Vec<ID3D12CommandAllocator>,
    lists: Vec<ID3D12GraphicsCommandList>,
}

fn make_lists(k: &Kit, n: usize) -> Result<Lists, String> {
    let mut allocs = Vec::new();
    let mut lists = Vec::new();
    for _ in 0..n {
        // SAFETY: plain creation.
        unsafe {
            let a: ID3D12CommandAllocator = k.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).map_err(|e| format!("alloc: {e}"))?;
            let l: ID3D12GraphicsCommandList =
                k.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).map_err(|e| format!("list: {e}"))?;
            l.Close().map_err(|e| format!("close: {e}"))?;
            allocs.push(a);
            lists.push(l);
        }
    }
    Ok(Lists { allocs, lists })
}

/// Records `draws` draws into list `i` (state set as a title's list sets it), without Close.
fn record(k: &Kit, l: &Lists, i: usize, draws: usize) {
    let (a, list) = (&l.allocs[i], &l.lists[i]);
    // SAFETY: the list's allocator is idle (the caller waited for the GPU).
    unsafe {
        let _ = a.Reset();
        let _ = list.Reset(a, None);
        if LABELS.load(std::sync::atomic::Ordering::Relaxed) {
            let wide: Vec<u16> = format!("bench-list-{}", i % 4).encode_utf16().chain([0]).collect();
            let _ = list.SetName(windows::core::PCWSTR(wide.as_ptr()));
            // PIX's plain-string event (metadata 1: UTF-16 / ANSI string).
            let label = format!("bench-pass-{}\0", i % 4);
            list.BeginEvent(1, Some(label.as_ptr().cast()), label.len() as u32);
        }
        list.SetGraphicsRootSignature(&k.root);
        list.SetPipelineState(&k.pso);
        list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
        list.RSSetViewports(&[D3D12_VIEWPORT { Width: 1920.0, Height: 1080.0, MaxDepth: 1.0, ..Default::default() }]);
        list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1080 }]);
        list.OMSetRenderTargets(1, Some(&k.rtv), false, None);
        for d in 0..draws {
            let f = (d * 37 % 97) as f32 / 97.0;
            let c = [f.to_bits(), (1.0 - f).to_bits(), f.to_bits(), 0.5f32.to_bits()];
            list.SetGraphicsRoot32BitConstants(0, 4, c.as_ptr().cast(), 0);
            list.DrawInstanced(3, 1, 0, 0);
        }
        if LABELS.load(std::sync::atomic::Ordering::Relaxed) {
            list.EndEvent();
        }
    }
}

/// Whether bench lists carry names and events (`loop` with `labels`).
static LABELS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn set_labels(on: bool) {
    LABELS.store(on, std::sync::atomic::Ordering::Relaxed);
}

#[derive(Default, Clone, Copy)]
struct Times {
    record: f64,
    close: f64,
    execute: f64,
    gpu: f64,
}

/// One frame: `lists` lists of `draws` draws, sent in calls of `per_call` lists with a fence
/// signal behind each, recorded on `threads` threads.
fn frame(k: &Kit, l: &Lists, q: &ID3D12CommandQueue, f: &ID3D12Fence, v: &mut u64, lists: usize, draws: usize, per_call: usize, threads: usize) -> Times {
    let ms = |t: Instant| t.elapsed().as_secs_f64() * 1e3;
    let mut t = Times::default();
    let start = Instant::now();
    if threads <= 1 {
        let mut close = 0.0;
        for i in 0..lists {
            record(k, l, i, draws);
            let c = Instant::now();
            // SAFETY: an open list.
            let _ = unsafe { l.lists[i].Close() };
            close += ms(c);
        }
        t.record = ms(start) - close;
        t.close = close;
    } else {
        std::thread::scope(|s| {
            for th in 0..threads {
                s.spawn(move || {
                    let mut i = th;
                    while i < lists {
                        record(k, l, i, draws);
                        // SAFETY: an open list.
                        let _ = unsafe { l.lists[i].Close() };
                        i += threads;
                    }
                });
            }
        });
        t.record = ms(start);
    }
    let e = Instant::now();
    let mut i = 0;
    while i < lists {
        let end = (i + per_call).min(lists);
        let batch: Vec<Option<ID3D12CommandList>> = l.lists[i..end].iter().map(|x| Some(x.cast().expect("list"))).collect();
        *v += 1;
        // SAFETY: closed lists, our queue and fence.
        unsafe {
            q.ExecuteCommandLists(&batch);
            let _ = q.Signal(f, *v);
        }
        i = end;
    }
    t.execute = ms(e);
    let g = Instant::now();
    // SAFETY: a plain query.
    while unsafe { f.GetCompletedValue() } < *v {
        std::thread::yield_now();
    }
    t.gpu = ms(g);
    t
}

/// The benchmark: a line per shape of work, medians of 7 frames after 2 warm-ups.
pub fn run() {
    let k = match kit() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("gpu bench: {e}");
            return;
        }
    };
    // SAFETY: plain creation.
    let (q, f): (ID3D12CommandQueue, ID3D12Fence) = unsafe {
        (
            k.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).expect("queue"),
            k.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence"),
        )
    };
    let l = match make_lists(&k, 256) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("gpu bench: {e}");
            return;
        }
    };
    let mut v = 0u64;
    eprintln!("gpu bench (D3DMetal under Rosetta; ms a frame, medians of 7): lists x draws, lists per call, threads: record / close / ExecuteCommandLists / GPU after");
    for &(lists, draws, per_call, threads) in &[
        (208usize, 9usize, 10usize, 1usize), // GTA VI's shape: ~1,900 draws in 208 lists, ~20 calls
        (208, 9, 208, 1),                    // the same, one call
        (208, 9, 1, 1),                      // the same, a call per list
        (20, 94, 1, 1),                      // the same draws in 20 lists
        (208, 0, 10, 1),                     // empty lists: the per-list cost alone
        (208, 9, 10, 4),                     // recorded on 4 threads
        (208, 9, 10, 8),                     // recorded on 8 threads
    ] {
        let mut all = Vec::new();
        for n in 0..9 {
            let t = frame(&k, &l, &q, &f, &mut v, lists, draws, per_call, threads);
            if n >= 2 {
                all.push(t);
            }
        }
        let med = |g: fn(&Times) -> f64| {
            let mut x: Vec<f64> = all.iter().map(g).collect();
            x.sort_by(|a, b| a.total_cmp(b));
            x[x.len() / 2]
        };
        eprintln!(
            "  {lists:>3} x {draws:>3}, {per_call:>3} a call, {threads} thread(s): record {:6.2}  close {:6.2}  execute {:6.2}  GPU {:6.2}",
            med(|t| t.record),
            med(|t| t.close),
            med(|t| t.execute),
            med(|t| t.gpu)
        );
    }
}

/// `calvados --gpu-bench wait <seconds>`: does a queue `Wait` on a fence nobody has signalled
/// yet, held for `seconds`, end as a GPU hang on D3DMetal? (The title's queues wait on each
/// other's fences; a flight sent long before its fence is signalled would.)
pub fn wait_test(seconds: u64) {
    let k = match kit() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("gpu bench: {e}");
            return;
        }
    };
    let l = make_lists(&k, 1).expect("lists");
    // SAFETY: plain creation and calls on our own objects.
    unsafe {
        let q: ID3D12CommandQueue =
            k.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).expect("queue");
        let gate: ID3D12Fence = k.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        let done: ID3D12Fence = k.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        record(&k, &l, 0, 9);
        let _ = l.lists[0].Close();
        let _ = q.Wait(&gate, 1);
        q.ExecuteCommandLists(&[Some(l.lists[0].cast().expect("list"))]);
        let _ = q.Signal(&done, 1);
        eprintln!("gpu bench: a list waits on the GPU for a fence; signalling it from the CPU in {seconds} s");
        std::thread::sleep(std::time::Duration::from_secs(seconds));
        let _ = gate.Signal(1);
        let t = Instant::now();
        while done.GetCompletedValue() < 1 && t.elapsed().as_secs() < 10 {
            std::thread::yield_now();
        }
        eprintln!(
            "gpu bench: after the signal the list {} ({:.1} ms); a D3DMetal 'completion error' above means a long wait ends as a GPU hang",
            if done.GetCompletedValue() >= 1 { "ran" } else { "did NOT run within 10 s" },
            t.elapsed().as_secs_f64() * 1e3
        );
    }
}

/// `calvados --gpu-bench timestamps`: whether D3DMetal's timestamp queries measure GPU work
/// (larp-gpu's per-pass card times, `LARP_CARD_TIMES`, rest on them): two timestamps around
/// 2,000 draws, resolved and read back, against the queue's frequency.
pub fn timestamp_test() {
    let k = match kit() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("gpu bench: {e}");
            return;
        }
    };
    let l = make_lists(&k, 1).expect("lists");
    // SAFETY: plain creation and calls on our own objects; the read-back after the fence.
    unsafe {
        let q: ID3D12CommandQueue =
            k.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).expect("queue");
        let f: ID3D12Fence = k.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        let mut heap: Option<ID3D12QueryHeap> = None;
        if let Err(e) = k.device.CreateQueryHeap(&D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 }, &mut heap) {
            eprintln!("gpu bench: timestamps: no query heap ({e})");
            return;
        }
        let Some(heap) = heap else {
            eprintln!("gpu bench: timestamps: no query heap");
            return;
        };
        let mut rb: Option<ID3D12Resource> = None;
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: 256,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        k.device
            .CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut rb)
            .expect("readback");
        let rb = rb.expect("readback");
        let freq = q.GetTimestampFrequency().unwrap_or(0);
        for draws in [100usize, 2000, 20000] {
            let (a, list) = (&l.allocs[0], &l.lists[0]);
            let _ = a.Reset();
            let _ = list.Reset(a, None);
            list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
            list.SetGraphicsRootSignature(&k.root);
            list.SetPipelineState(&k.pso);
            list.IASetPrimitiveTopology(windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY(4));
            list.RSSetViewports(&[D3D12_VIEWPORT { Width: 1920.0, Height: 1080.0, MaxDepth: 1.0, ..Default::default() }]);
            list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: 1920, bottom: 1080 }]);
            list.OMSetRenderTargets(1, Some(&k.rtv), false, None);
            for d in 0..draws {
                let c = [(d as f32 / draws as f32).to_bits(), 0.5f32.to_bits(), 0.25f32.to_bits(), 0.5f32.to_bits()];
                list.SetGraphicsRoot32BitConstants(0, 4, c.as_ptr().cast(), 0);
                list.DrawInstanced(3, 1, 0, 0);
            }
            list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
            list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &rb, 0);
            let _ = list.Close();
            q.ExecuteCommandLists(&[Some(list.cast().expect("list"))]);
            let v = f.GetCompletedValue() + 1;
            let _ = q.Signal(&f, v);
            let t = Instant::now();
            while f.GetCompletedValue() < v {
                std::thread::yield_now();
            }
            let wall = t.elapsed().as_secs_f64() * 1e3;
            let mut p = std::ptr::null_mut();
            let _ = rb.Map(0, None, Some(&mut p));
            let ts = std::slice::from_raw_parts(p as *const u64, 2);
            let (t0, t1) = (ts[0], ts[1]);
            rb.Unmap(0, None);
            let gpu_ms = if freq > 0 { t1.wrapping_sub(t0) as f64 * 1e3 / freq as f64 } else { -1.0 };
            eprintln!("gpu bench: timestamps: {draws:>5} draws: GPU {gpu_ms:.3} ms by timestamps (t0 {t0}, t1 {t1}, frequency {freq}), {wall:.3} ms wall");
        }
    }
}

/// `calvados --gpu-bench loop <seconds>`: GTA VI-shaped frames (208 lists, ~1,900 draws)
/// back to back, for attaching a profiler (Metal System Trace) to a known load.
pub fn loop_frames(seconds: u64) {
    let k = match kit() {
        Ok(k) => k,
        Err(e) => {
            eprintln!("gpu bench: {e}");
            return;
        }
    };
    // SAFETY: plain creation.
    let (q, f): (ID3D12CommandQueue, ID3D12Fence) = unsafe {
        (
            k.device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).expect("queue"),
            k.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence"),
        )
    };
    let l = make_lists(&k, 256).expect("lists");
    let mut v = 0u64;
    let t = Instant::now();
    let mut n = 0u64;
    while t.elapsed().as_secs() < seconds {
        frame(&k, &l, &q, &f, &mut v, 208, 9, 10, 1);
        n += 1;
    }
    eprintln!("gpu bench: {n} frames in {seconds} s");
}

/// `calvados --gpu-bench splits`: what a compute dispatch inside a render pass costs on this
/// GPU through D3DMetal. A G-buffer-like pass (4 RGBA16F targets + D32 depth at 2304x964, as
/// GTA VI's at 67% of 3440x1440) of 2,000 draws, without and with a small compute dispatch
/// (and UAV barrier) every N draws, as the mesh fallback's batches do (~108 a frame in the
/// 2026-12-19 run). Apple GPUs keep a pass's targets on chip: a dispatch ends the pass, its
/// targets are stored and loaded again.
pub fn splits_test() {
    use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY;
    let Some(host) = crate::host::host() else {
        eprintln!("gpu bench: no host device");
        return;
    };
    let device = host.device.clone();
    let (w, h) = (2304u64, 964u32);
    let vs = crate::host::compile(VS, windows::core::s!("main"), windows::core::s!("vs_5_1")).expect("vs");
    let ps_src = "cbuffer c : register(b0) { float4 k; };\n\
        struct O { float4 a : SV_Target0; float4 b : SV_Target1; float4 c : SV_Target2; float4 d : SV_Target3; };\n\
        O main(float4 p : SV_Position) { O o; o.a = k; o.b = k.yzwx; o.c = k.zwxy; o.d = float4(p.xy * 0.001, 0, 1); return o; }\n";
    let ps = crate::host::compile(ps_src, windows::core::s!("main"), windows::core::s!("ps_5_1")).expect("ps");
    let cs_src = "RWByteAddressBuffer u : register(u0);\n[numthreads(64,1,1)] void main(uint3 t : SV_DispatchThreadID) { u.Store(t.x * 4, t.x); }\n";
    let cs = crate::host::compile(cs_src, windows::core::s!("main"), windows::core::s!("cs_5_1")).expect("cs");
    // SAFETY: plain creation calls; descriptions outlive them; the GPU waited for after each run.
    unsafe {
        let par = [
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Constants: D3D12_ROOT_CONSTANTS { ShaderRegister: 0, RegisterSpace: 0, Num32BitValues: 4 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
            D3D12_ROOT_PARAMETER {
                ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                Anonymous: D3D12_ROOT_PARAMETER_0 { Descriptor: D3D12_ROOT_DESCRIPTOR { ShaderRegister: 0, RegisterSpace: 0 } },
                ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
            },
        ];
        let rdesc = D3D12_ROOT_SIGNATURE_DESC { NumParameters: 2, pParameters: par.as_ptr(), ..Default::default() };
        let mut blob = None;
        D3D12SerializeRootSignature(&rdesc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None).expect("rs");
        let blob = blob.expect("rs");
        let root: ID3D12RootSignature = device
            .CreateRootSignature(0, std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize()))
            .expect("root");
        let mut d = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            VS: D3D12_SHADER_BYTECODE { pShaderBytecode: vs.as_ptr().cast(), BytecodeLength: vs.len() },
            PS: D3D12_SHADER_BYTECODE { pShaderBytecode: ps.as_ptr().cast(), BytecodeLength: ps.len() },
            SampleMask: u32::MAX,
            PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
            NumRenderTargets: 4,
            DSVFormat: DXGI_FORMAT_D32_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            ..Default::default()
        };
        for i in 0..4 {
            d.RTVFormats[i] = DXGI_FORMAT_R16G16B16A16_FLOAT;
            d.BlendState.RenderTarget[i].RenderTargetWriteMask = 0xF;
        }
        d.RasterizerState.FillMode = D3D12_FILL_MODE_SOLID;
        d.RasterizerState.CullMode = D3D12_CULL_MODE_NONE;
        d.DepthStencilState.DepthEnable = true.into();
        d.DepthStencilState.DepthWriteMask = D3D12_DEPTH_WRITE_MASK_ALL;
        d.DepthStencilState.DepthFunc = D3D12_COMPARISON_FUNC_ALWAYS;
        let pso: ID3D12PipelineState = device.CreateGraphicsPipelineState(&d).expect("pso");
        let _ = std::mem::ManuallyDrop::into_inner(d.pRootSignature);
        let cdesc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: cs.as_ptr().cast(), BytecodeLength: cs.len() },
            ..Default::default()
        };
        let cpso: ID3D12PipelineState = device.CreateComputePipelineState(&cdesc).expect("cpso");
        let _ = std::mem::ManuallyDrop::into_inner(cdesc.pRootSignature);
        let rtv_heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV, NumDescriptors: 4, ..Default::default() })
            .expect("rtv heap");
        let dsv_heap: ID3D12DescriptorHeap = device
            .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC { Type: D3D12_DESCRIPTOR_HEAP_TYPE_DSV, NumDescriptors: 1, ..Default::default() })
            .expect("dsv heap");
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize;
        let tex = |fmt: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES| -> ID3D12Resource {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                Width: w,
                Height: h,
                DepthOrArraySize: 1,
                MipLevels: 1,
                Format: fmt,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Flags: flags,
                ..Default::default()
            };
            let mut r: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut r)
                .expect("texture");
            r.expect("texture")
        };
        let mut rtvs = Vec::new();
        let mut targets = Vec::new();
        for i in 0..4 {
            let t = tex(DXGI_FORMAT_R16G16B16A16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, D3D12_RESOURCE_STATE_RENDER_TARGET);
            let mut hnd = rtv_heap.GetCPUDescriptorHandleForHeapStart();
            hnd.ptr += i * step;
            device.CreateRenderTargetView(&t, None, hnd);
            rtvs.push(hnd);
            targets.push(t);
        }
        let depth = tex(DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, D3D12_RESOURCE_STATE_DEPTH_WRITE);
        let dsv = dsv_heap.GetCPUDescriptorHandleForHeapStart();
        device.CreateDepthStencilView(&depth, None, dsv);
        let ubuf = {
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 1 << 20,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                ..Default::default()
            };
            let mut r: Option<ID3D12Resource> = None;
            device
                .CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, None, &mut r)
                .expect("uav");
            r.expect("uav")
        };
        let q: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() }).expect("queue");
        let f: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
        let a: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).expect("alloc");
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &a, None).expect("list");
        let _ = list.Close();
        let mut v = 0u64;
        eprintln!("gpu bench: render pass splits (4x RGBA16F + D32 at {w}x{h}, 2,000 draws; ms on the GPU, median of 7)");
        for every in [0usize, 200, 100, 50, 20, 10] {
            let mut times = Vec::new();
            for rep in 0..9 {
                let _ = a.Reset();
                let _ = list.Reset(&a, None);
                list.SetGraphicsRootSignature(&root);
                list.SetComputeRootSignature(&root);
                list.SetComputeRootUnorderedAccessView(1, ubuf.GetGPUVirtualAddress());
                list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY(4));
                list.RSSetViewports(&[D3D12_VIEWPORT { Width: w as f32, Height: h as f32, MaxDepth: 1.0, ..Default::default() }]);
                list.RSSetScissorRects(&[windows::Win32::Foundation::RECT { left: 0, top: 0, right: w as i32, bottom: h as i32 }]);
                list.OMSetRenderTargets(4, Some(rtvs.as_ptr()), false, Some(&dsv));
                list.SetPipelineState(&pso);
                let mut splits = 0;
                for dr in 0..2000usize {
                    if every > 0 && dr > 0 && dr % every == 0 {
                        list.SetPipelineState(&cpso);
                        list.Dispatch(4, 1, 1);
                        let b = D3D12_RESOURCE_BARRIER {
                            Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                            Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER { pResource: std::mem::ManuallyDrop::new(Some(ubuf.clone())) }) },
                            ..Default::default()
                        };
                        list.ResourceBarrier(&[b]);
                        list.SetPipelineState(&pso);
                        splits += 1;
                    }
                    let fx = (dr % 50) as f32 / 50.0;
                    let fy = (dr / 50) as f32 / 40.0;
                    let c = [fx.to_bits(), fy.to_bits(), 0.5f32.to_bits(), 1.0f32.to_bits()];
                    list.SetGraphicsRoot32BitConstants(0, 4, c.as_ptr().cast(), 0);
                    list.DrawInstanced(3, 1, 0, 0);
                }
                let _ = list.Close();
                v += 1;
                let t = Instant::now();
                q.ExecuteCommandLists(&[Some(list.cast().expect("list"))]);
                let _ = q.Signal(&f, v);
                while f.GetCompletedValue() < v {
                    std::thread::yield_now();
                }
                if rep >= 2 {
                    times.push(t.elapsed().as_secs_f64() * 1e3);
                }
                if rep == 8 {
                    times.sort_by(|a, b| a.total_cmp(b));
                    eprintln!("  a compute dispatch every {:>4} draws ({splits:>3} splits): {:7.2} ms", if every == 0 { "none".to_owned() } else { every.to_string() }, times[times.len() / 2]);
                }
            }
        }
    }
}
