//! Mesh pipelines run without a host mesh program: the mesh program as a compute dispatch
//! that writes its vertices, primitives and counts to a buffer
//! (`larp_shader::emit::translate_mesh_as_compute`), a UAV barrier, then a plain draw of
//! `groups * max_primitives * 3` vertices whose vertex program reads them back
//! (`larp_shader::emit::mesh_fetch_vs`) for the title's pixel program.
//!
//! For hosts whose compiler cannot take the title's mesh programs: on macOS, Apple's
//! (D3DMetal) crashes in its register allocator on GTA VI's mesh programs with many output
//! rows (XPC_ERROR_CONNECTION_INTERRUPTED; the pipeline is then a no-op) or refuses them
//! over 32 KiB of outputs. Measured offline on 183 mesh pairs of 9 to 21 rows: 88 made as
//! mesh pipelines; every one made as compute plus fetch and pixel. Under 9 rows all made.
//!
//! `LARP_MESH_FALLBACK`: the output rows from which a mesh pipeline takes the fallback
//! (`all` every one, `0` none); every one on macOS, none elsewhere. (9 rows was the first
//! default, from the offline sample; in the game Apple's compiler crashed on mesh pipelines
//! of 4 to 8 rows too: 40 of 40 kept in the 2026-12-13 16:30 run.)
//!
//! The buffer is one for the process, grown as a dispatch needs and kept by each list that
//! uses it; UAV barriers before the dispatch (the last draw has read it) and after it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

use crate::host::HostList;
use crate::pipeline::Shader;

/// The largest buffer made: byte offsets in it stay below 2 GiB.
const MOST: u64 = 2 << 30;

static MADE: AtomicU64 = AtomicU64::new(0);
static DISPATCHED: AtomicU64 = AtomicU64::new(0);
static BATCHES: AtomicU64 = AtomicU64::new(0);
/// `0` = uninitialized (read from `LARP_MESH_BATCH`), `1` = disabled, `2` = enabled.
static BATCH_STATE: AtomicU8 = AtomicU8::new(0);

/// `LARP_MESH_BATCH` (default on on macOS; `0`/`off` disables): batch consecutive
/// mesh-fallback compute dispatches into disjoint slices of the ring buffer and flush
/// their draw halves together behind a single resource-scoped UAV barrier so Apple
/// Silicon's TBDR GPU stays in one render pass instead of breaking per mesh draw.
pub(crate) fn batch_enabled() -> bool {
    match BATCH_STATE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = match std::env::var("LARP_MESH_BATCH").ok().as_deref().map(str::trim) {
                Some("0" | "off" | "false" | "no") => false,
                Some("1" | "on" | "true" | "yes") => true,
                _ => cfg!(target_os = "macos"),
            };
            let _ = BATCH_STATE.compare_exchange(0, if on { 2 } else { 1 }, Relaxed, Relaxed);
            BATCH_STATE.load(Relaxed) == 2
        }
    }
}

/// Live toggle for `LARP_MESH_BATCH` (takes effect on the next mesh-fallback draw).
pub fn set_batch_enabled(on: bool) {
    BATCH_STATE.store(if on { 2 } else { 1 }, Relaxed);
}

/// Whether mesh-fallback render-pass batching is currently active.
pub fn is_batch_enabled() -> bool {
    batch_enabled()
}

/// Live mesh-fallback counters: `(pipelines_made, dispatches, batches)`.
pub fn stats() -> (u64, u64, u64) {
    (MADE.load(Relaxed), DISPATCHED.load(Relaxed), BATCHES.load(Relaxed))
}

/// Records one flushed mesh-fallback batch of `count` draws.
pub(crate) fn note_batch(count: u64) {
    if count == 0 {
        return;
    }
    let b = BATCHES.fetch_add(1, Relaxed) + 1;
    if [1, 100, 1_000, 10_000, 100_000].contains(&b) {
        let d = DISPATCHED.load(Relaxed);
        tracing::info!(
            batches = b,
            dispatches = d,
            avg_per_batch = format_args!("{:.1}", d as f64 / b as f64),
            "mesh fallback: batched render passes (LARP_MESH_BATCH)"
        );
    }
}

fn rows_from() -> Option<u32> {
    static FROM: std::sync::OnceLock<Option<u32>> = std::sync::OnceLock::new();
    *FROM.get_or_init(|| match std::env::var("LARP_MESH_FALLBACK").ok().as_deref().map(str::trim) {
        Some("all") => Some(0),
        Some("0" | "off") => None,
        Some(n) => match n.parse() {
            Ok(n) => Some(n),
            Err(_) => {
                tracing::warn!(value = n, "LARP_MESH_FALLBACK: not a row count, all or 0; the default is used");
                cfg!(target_os = "macos").then_some(0)
            }
        },
        None => cfg!(target_os = "macos").then_some(0),
    })
}

/// Whether mesh program `ms` takes the fallback: its vertex outputs' rows.
pub(crate) fn wanted(ms: &Shader) -> bool {
    let Some(from) = rows_from() else { return false };
    if from == 0 {
        return true;
    }
    ms.dxil_bytes(false, false)
        .and_then(|d| larp_shader::emit::mesh_out(&d).ok())
        .is_some_and(|l| l.vertex_dwords / 4 >= from)
}

/// A mesh pipeline made with the fallback.
pub(crate) fn made(shaders: &[std::sync::Arc<Shader>]) {
    let n = MADE.fetch_add(1, Relaxed) + 1;
    if n == 1 {
        tracing::info!(
            ?shaders,
            "mesh fallback: first mesh pipeline made as a compute dispatch and a draw (LARP_MESH_FALLBACK)"
        );
    } else {
        tracing::debug!(?shaders, n, "mesh fallback: made");
    }
}

/// A mesh pipeline the fallback was wanted for and could not be made: the mesh pipeline.
pub(crate) fn not_made(shaders: &[std::sync::Arc<Shader>], why: &str) {
    tracing::warn!(?shaders, why, "mesh fallback: not made, the mesh pipeline is used");
}

static FIRST_DRAW: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();

/// Sets what runs at the first mesh draw recorded with the fallback (the world's geometry:
/// the title's mesh programs draw it), once.
pub fn on_first_draw(hook: fn()) {
    let _ = FIRST_DRAW.set(hook);
}

/// A dispatch recorded with the fallback: said at 1, 10, 100, ...
pub(crate) fn dispatched() {
    let n = DISPATCHED.fetch_add(1, Relaxed) + 1;
    if n == 1
        && let Some(f) = FIRST_DRAW.get()
    {
        f();
    }
    if [1, 10, 100, 1_000, 10_000, 100_000, 1_000_000].contains(&n) {
        tracing::info!(dispatches = n, pipelines = MADE.load(Relaxed), "mesh fallback: drawn");
    }
}

/// Allocates a 256-byte-aligned disjoint slice of at least `min_bytes` from the shared
/// mesh-fallback ring buffer (kept by `list`), returning `(slice_gpu_va, buffer, wrapped)`.
///
/// Advancing a monotonic process-wide cursor across the 512 MiB ring keeps parallel
/// `larp-list-*` command lists and consecutive batches in disjoint memory without
/// resetting to offset 0 after every batch (avoiding cross-list vertex overwrites and
/// ~300 unnecessary render-pass-to-compute UAV drains per frame). `wrapped` is true
/// only when the cursor wraps past the end of the ring and the caller must emit a
/// global UAV barrier before overwriting offset 0.
/// Ring floor size when mesh batching is active: 1 GiB on macOS systems with >= 24 GiB
/// unified RAM (32 disjoint 32 MiB indirect slots per wrap, minimizing Metal TBDR
/// render-pass breaks), 512 MiB otherwise.
fn batch_ring_floor() -> u64 {
    #[cfg(target_os = "macos")]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: zero-initialized POD struct with `dwLength` set.
        let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.ullTotalPhys >= (24u64 << 30) {
            return 1024u64 << 20;
        }
    }
    512u64 << 20
}

/// Returns the shared mesh-fallback ring output buffer `(base_gpu_va, buffer, size_bytes)`
/// of at least `min_bytes` (kept alive by `list`).
///
/// Each `draw::State` maintains its own per-list offset and synchronization flag
/// (`mesh_ring_off` / `mesh_ring_synced`), emitting a resource-scoped UAV barrier on this
/// buffer before its first compute write in a command list and on local wrap. This avoids
/// cross-thread cursor races when parallel `larp-list-*` workers translate command lists
/// out of GPU execution order.
pub(crate) fn ring_buffer(list: &HostList, min_bytes: u64) -> Option<(u64, ID3D12Resource, u64)> {
    static BUFFER: Mutex<Option<(ID3D12Resource, u64, u64)>> = Mutex::new(None);
    let aligned = min_bytes.max(256).next_multiple_of(256);
    let mut held = BUFFER.lock().unwrap_or_else(|e| e.into_inner());
    let floor = if batch_enabled() { batch_ring_floor() } else { 64u64 << 20 };
    if held.as_ref().is_none_or(|&(_, _, size)| size < aligned) {
        if aligned > MOST {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| tracing::warn!(bytes = aligned, "mesh fallback: a dispatch over 2 GiB of outputs is dropped"));
            return None;
        }
        let size = aligned.next_power_of_two().clamp(floor, MOST);
        let host = crate::host::host()?;
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: size,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        let r = unsafe {
            host.device.CreateCommittedResource(
                &heap,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                None,
                &mut made,
            )
        };
        let Some(made) = r.ok().and(made) else {
            tracing::warn!(size, "mesh fallback: no buffer made");
            return None;
        };
        crate::hostmem::committed(crate::hostmem::Pool::Geometry, &heap, &made);
        crate::host::name(&made, || "mesh fallback outputs".to_owned());
        // SAFETY: a live buffer.
        let va = unsafe { made.GetGPUVirtualAddress() };
        tracing::info!(mb = size >> 20, "mesh fallback: ring output buffer made");
        list.keep(&made);
        let ret = (va, made.clone(), size);
        *held = Some((made, va, size));
        return Some(ret);
    }
    let (b, va, size) = held.as_ref()?;
    list.keep(b);
    Some((*va, b.clone(), *size))
}

/// A UAV barrier scoped to `resource` when provided (avoiding full-GPU pipeline drains
/// across unrelated RT/shadow/texture work), or global when `None`.
pub(crate) fn barrier(list: &HostList, resource: Option<&ID3D12Resource>) {
    let b = D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            UAV: std::mem::ManuallyDrop::new(D3D12_RESOURCE_UAV_BARRIER {
                pResource: std::mem::ManuallyDrop::new(resource.cloned()),
            }),
        },
    };
    let bs = [b];
    // SAFETY: an open list; `ManuallyDrop` owns the cloned COM reference which we drop after.
    unsafe {
        list.list.ResourceBarrier(&bs);
        let [b] = bs;
        let uav = std::mem::ManuallyDrop::into_inner(b.Anonymous.UAV);
        drop(std::mem::ManuallyDrop::into_inner(uav.pResource));
    }
}
