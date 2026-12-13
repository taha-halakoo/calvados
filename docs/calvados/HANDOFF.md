# Handoff: Claude Code (Opus) → Antigravity, 2026-12-14

Claude Code ran out of usage. This page is everything it did in its last sessions, the big
open problems in order, and exactly where to start. Read [`AGENTS.md`](../../AGENTS.md)
(rules, including **the user's rules**), then this page, then [`STATUS.md`](STATUS.md).

Branch `macos-port`, last commit by Claude: see `git log` (04cf4cd code, then docs).
`git pull --rebase` first.

## Where the game is (run of 2026-12-14 01:07)

The title boots, compiles its pipelines, reaches the world and keeps running, with
sound and input, in a 2560x1440 window, with the overlay. The world is **hazy and empty**
at **0.2-0.5 fps**. Per frame: 370-950 draws, 150-500 dropped "without a host pipeline",
600-4,600 indirect executions dropped, ~6 GB copied (700-950 ms), 1.5-4.4 s on the GPU,
1.3-4.2 s copying back 15-50 MB. The progress table ends "✘ in game".

## The big problems, most important first

### 1. No mesh-shader draw ever runs → the world's geometry is missing (THE blocker)

- Evidence: the log never says `mesh fallback: drawn` (said at the 1st, 10th, 100th...
  draw by `larp_gpu::meshfallback::dispatched`), and progress ends "✘ in game" (hooked to
  that first draw). The world is drawn with mesh shaders; only sky/fog/full-screen
  passes reach the screen.
- The mesh pipelines ARE made (log: `mesh fallback: first mesh pipeline made as a compute
  dispatch and a draw`); `pipeline.mesh = true`, `mesh_fallback = Some(..)`
  (`crates/larp-gpu/src/pipeline/host.rs` ~860).
- The title uses indirect mesh dispatches (ExecuteIndirect, argument type 10, stride 12,
  max 1). They reach `State::execute_indirect` (`crates/larp-gpu/src/draw.rs` ~7929),
  pass the pipeline and kind checks, go into `State::indirect_mesh_fallback` and return
  false. The only log was `indirect execution: dropped (said once per signature) ...
  args=[[10, 0, ...]]` from `list.rs` ~2510.
- `indirect_mesh_fallback` can fail at: `meshfallback::buffer` (512 MiB UAV buffer),
  `indirect::mesh_fallback_args` (argument rewrite pass; its `once!` never printed, so
  probably not this), `host_signature_cloned(2,12)` / `(0,16)`, `self.bind(list,
  &fb.compute, true)` with `roots_from_graphics` (suspect: the log has one
  `descriptor table: a draw or dispatch reads one nothing described ... slot=1 ... dropped`
  and one `draw: dropped, its tables' lists could not be made`), or the draw half
  `prepare_for(list, false, true)` → `prepare_with` → `bind` / `input_buffers`.
- **04cf4cd made every one of those say why, once** (`draw::said_once`, log lines ending
  `(said once)`). That build has not been run yet. **Next step: the user runs it into the
  world for a minute; `grep "said once" ~/Games/calvados/last-run.log` names the failing
  step; fix that.**
- Also check direct `DispatchMesh` (`draw.rs` ~5788, `dispatch_mesh_fallback`): it never
  drew either (the title may simply not use it).
- Design of the fallback (Claude's): `larp_shader::emit::translate_mesh_as_compute`
  writes the mesh shader's outputs to root UAV `u247` (`SLOT_MESH_OUT`, `MeshOut`
  layout); a vertex shader `mesh_fetch_vs` reads them back for a plain triangle-list
  draw. Indirect: `indirect::mesh_fallback_args` (clamp shader mode bit 64, 8 root
  constants) writes a dispatch record (g,1,1) and a draw record (g*group_vertices,1,0,0)
  with `g = min(x*y*z, most_groups)`; then ExecuteIndirect(dispatch), UAV barrier,
  ExecuteIndirect(draw).

### 2. ~6 GB of title memory copied to the GPU every frame

- macOS has no `GetWriteWatch`, so larp-gpu cannot see which XMem pages the title wrote
  and copies whole buffers. Claude added guard-page tracking for XMem ranges
  (`apps/calvados/src/host/memory.rs`: `is_xmem`, `guard_range`, `CALVADOS_GUARD`;
  `larp_gpu::set_view_test` in `crates/larp-gpu/src/watch.rs`). That cut the first
  world frame from 8-30 GB to 67 MB.
- But guarding **all** XMem froze the game: Rosetta cannot take a write fault inside
  `vcvtps2ph [rsi],ymm0,3` (title+0x638afb): "rosetta error: unexpectedly need to
  EmulateForward on a synchronous exception". So the default `CALVADOS_GUARD=arena`
  guards only the streaming arena and the pieces range, and ~6 GB a frame are still copied.
- Untested option: `CALVADOS_GUARD=most` (all XMem except the 3840 MiB write-combined
  heap, guessed to be where that store writes). If it freezes the same way, find the
  range holding title+0x638afb's target (print `rsi` from the fault handler) and exclude
  only that.
- D3DMetal does **not** implement `OpenExistingHeapFromAddress` (its binary logs
  "Unsupported"), so zero-copy heaps over title memory are not possible that way.

### 3. GPU time 1.5-4.4 s and copy-back 1.3-4.2 s per frame

- Not studied yet. Probably follows from 1 and 2 (the copies, plus the waits on them).
  Look again after 1 and 2 are fixed.

### 4. 150-500 draws a frame dropped "without a host pipeline (0 being made)"

- Not explained yet. 04cf4cd logs `draw dropped: no host pipeline (mesh ...)` and
  `... its pipeline is skipped` once each. 16 pipelines are refused because D3DMetal
  aborts on them (`~/Games/calvados/cache/convert-check/62445a58e691644e/aborts/`);
  `rejected/` only keeps examples of pipelines D3DMetal made as no-ops (`compile` 377,
  `xpc` 1160, `mesh-size` 940, mostly from before the mesh fallback existed); they are not
  refused.

### 5. Other warnings to look at

- `host ray tracing: a build's scratch is not in memory the card owns; refused`.
- `unordered buffer view: the host would refuse it, left null format=39 ...`.
- `buffer view: not on an element of its host copy, left null`.
- D3DMetal: `R32G32B32 typed buffers not supported, using R32G32 instead`.
- `shader-written bytes at risk: ... found no snapshot`.
- `send as prepared: sent_with_unsent_dependency=1` (must be zero).

## Done in Claude's last sessions (commits on `macos-port`)

| Commit | What |
|---|---|
| beb3aa5 | Guard-page write tracking for XMem (replaces the missing GetWriteWatch) |
| 4066199 | `D3DCompile`: D3DMetal's in-process one returns S_FALSE and no bytecode; Calvados falls back to DXC (`apps/calvados/src/gpu/platform.rs`). larp-gpu's helper pipelines (argument clamp, mip detile) are now made. Gemini's root-signature theory was tested and wrong. |
| cb54927, e8fc6c1 | Render size for the display (`CALVADOS_RESOLUTION`, default the largest title size that fits: 2560x1440), aspect-correct; windowed by default (`CALVADOS_FULLSCREEN=1` for fullscreen) |
| 9915897 | Guard only the streaming arena (`CALVADOS_GUARD`): all-XMem froze under Rosetta |
| 772b96d | Port of larp's ray-tracing builder hooks (`apps/calvados/src/hooks/bvh.rs`) |
| 19de550 | Indirect mesh dispatches through the mesh fallback (problem 1: it does not draw yet) |
| 475c2e3, 04cf4cd | Spatial Audio pacing. 475c2e3 caused crackle (512-frame pulls vs 480-frame periods drained the ring); 04cf4cd keeps the ring at least half full and soft-limits the mix. Audio tests pass; the user has not heard it yet. |
| 173eab6, e33a6ca, 04cf4cd | Performance overlay (`apps/calvados/src/gpu/overlay.m`, `overlay.rs`): FPS, frame-time graph, CPU/GPU load, temperatures, fans, memory, disk. Now a view inside the game window at the picture's corner. Shortcuts: ⌃⌥O show/hide, ⌃⌥P corner, ⌃⌥M compact (also F12, ⇧F12, ⌥F12). `CALVADOS_OVERLAY=0` hides it. |
| 04cf4cd | macOS logs each distinct reason a draw or indirect execution is dropped, once |
| earlier | larp hooks ported: capacities, range_allocator, pieces, streamed_final, wcheap_final, constant_uploads, fence_wait, view_pool_free, stream_band_choice, video_planes, heap_events, weather (opt-in); x64 SEH unwinder; mesh fallback (`crates/larp-gpu/src/meshfallback.rs`, `larp_shader::emit::translate_mesh_as_compute`); `--gpu-selftest` |

Checks: `scripts/calvados-tests.sh` 21/21; `CALVADOS_LOAD_ONLY=1` installs every hook;
`calvados --gpu-selftest` passes (in-process compile, clamp and detile pipelines).

## Still wanted by the user (after the world draws)

- **True 21:9 ultrawide** (3440x1440 display): port larp's settings layer and the
  larp-ultrawide any-resolution patches (not ported: recording_threads, settings/gameplay
  options, upscaler/Reflex, ultrawide).
- **Upscaling and frame generation**: DLSS cannot run on Apple GPUs; the Apple path is
  MetalFX (spatial/temporal upscaler, and MetalFX frame interpolation). The overlay already
  has "real/generated/total" frame fields (generated = 0 for now).

## The run command (always give it in full)

```bash
CALVADOS_WATCHDOG=fed CALVADOS_LOG=info "<clone>/target/x86_64-apple-darwin/release/calvados" "/Volumes/E-SSD/GTA6/Grand Theft Auto VI/game/game_scarlett_master.exe" 2>&1 | tee ~/Games/calvados/last-run.log
```

Claude's clone was `/Users/taha/Library/Application Support/Claude/scratch-workspaces/d9384277-5593-4ddc-af56-14453334bb8a/a95b728c-9c77-4f8b-a851-8f9bcdb85c4f/scratch-2026-12-11-6b3736/vodka`.
Antigravity's is `~/Projects/calvados-gemini`: pull, build there
(`cargo build --release --target x86_64-apple-darwin -p calvados`) and give the command
with that path.
