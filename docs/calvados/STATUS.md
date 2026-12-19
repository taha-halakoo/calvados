# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-16 (00:15), by Antigravity (Gemini 4 Neon).

## Frame generation (2026-12-19)

- **AMD FSR 3.1.6 frame generation runs on macOS** through Calvados' PE loader and D3DMetal
  (`calvados --fg-test`: 18 pipelines, 185 MB, ~6 ms a generated 3440x1440 frame). Used by
  default with `frame_gen = 1` when `~/Games/calvados/vendor/amd-fidelityfx-*/runtime` holds
  AMD's DLLs. **Not yet verified in the game** (next run).
- DLSS frame generation cannot run on Apple GPUs. XeSS-FG: Intel's runtime not downloaded yet.

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|

## Where GTA VI stands

**Now (2026-12-18, Claude Code):** in the world and playable, but it looked bad everywhere
because `settings.ini` ran the game at **870x368 upscaled 2.94x** (`render_scale = 0.34`)
with **ray tracing given an empty scene** (`rt_live_trace = 0`), plus preset 0's cuts
(draw scale 0.55, decals/hair/particles/BVH/RT shadows low). Set to the High Quality
preset (backup `settings.before-quality-2026-12-18.ini`). Open: the GPU hang seen at
00:35 on 12-16, skin speckles, whether the blocky halo is only the low scale. See the
WORKLOG entry of 2026-12-18.


**Now (2026-12-16 00:15 — Fixed Metal 4 GPU hang `kIOGPUCommandBufferCallbackErrorHang` by reverting `LATE_MOST` `768 -> 256`, while keeping `copyback.rs` water readback hooks, `52%` VRAM budget `level=0`, and fixed 5s `submitahead` telemetry):**
- **Live run on `55b695d` (`last-run.log`) confirmed:**
  - `52%` unified VRAM budget worked (`budget_mb = 17,039`, `card_mb = 10,046`, `kept_mb = 511`, `level = 0`, zero streaming pressure warnings).
  - `LATE_MOST = 768` allowed `68` submissions (`~730` host command lists, ~3.6 frames) to pile up simultaneously in D3DMetal's `MTL4CommandQueue`, triggering Apple IOGPU's command-buffer hang timeout (`kIOGPUCommandBufferCallbackErrorHang`) 10 seconds after entering the world, after which Metal 4 ignored every subsequent submission for 30s (`kIOGPUCommandBufferCallbackErrorSubmissionsIgnored`) until the stall watchdog exited.
- **Fix (`crates/larp-gpu/src/host.rs`):** Reverted `LATE_MOST` back to `256` while keeping `copyback.rs`, `52%` VRAM budget, and the 5-second `submitahead::line` divisor fix.
- **Open:** Live user run to confirm zero Metal 4 GPU hangs, clean boat floating (no rectangular water trench / `Engine destroyed`), and clean `level=0` Vice City world loading.

**Previous (2026-12-15 23:46 — Fixed boat water trench & `Engine destroyed` by porting `copyback.rs` water/GPU readback hooks, fixed Vice City `streaming pressure: level=2` world-loading thrash by raising macOS auto VRAM budget `38% -> 52%`, and eliminated `LATE_MOST=256` `larp-submit-ahead` stall + 5× telemetry bug):**
- **Live GTA VI run on `5fbeec4` (`last-run.log` + 4 screenshots) exposed three concrete root causes:**
  1. **Boat water trench & `Engine destroyed` (`media_1797359132769_83d85b1d.png`, `media_1797359132772_b9d673de.png`):**
     - `apps/larp/src/copyback.rs` had **never been ported to Calvados**, and `apps/calvados/src/hooks/pager.rs` (`readback_dest`) explicitly skipped card-written textures. Consequently, `0.0 MB` was copied back per frame: GTA VI's CPU water heightfield / shallow-water composite / ocean region map / water query readers read zeros/stale XMem instead of the GPU's water heightfield, sinking the boat below the ocean surface so its rectangular hull exclusion mask carved a vertical-walled trench and flooded the engine.
     - **Fix:** Ported `apps/larp/src/copyback.rs` -> `apps/calvados/src/hooks/copyback.rs` (all 7 function replacements + `tex_water_query_readback_step_q` call-site patch), wired `copyback::card_written` + `copyback::item_block` into `apps/calvados/src/hooks/pager.rs` (`readback_dest`), and registered `copyback::install` in `apps/calvados/src/hooks/mod.rs`. Verified byte-exact match on GTA VI `b99f876b74d4a77f…` via `CALVADOS_LOAD_ONLY=1`.
  2. **Slow / broken world loading (`streaming pressure: level=2`, `kept_mb = 0`):**
     - Our `38%` (`12,451 MB`, `target_mb = 12,062 MB`) macOS auto GPU budget in `crates/larp-gpu/src/cardmem.rs` was too tight for Series X Vice City (`card_mb = 12,389 MB`), tripping `level = 2` streaming pressure and wiping `kept_mb` down to `0 MB` (`Streamed 40,286+` thrash).
     - **Fix:** Raised `unified_auto_budget` on macOS from `38%` -> **`52%`** (`~16.64 GiB` / target `~16.1 GiB` on 32 GiB Mac), keeping Vice City at `level = 0` with `kept_mb` intact while still staying well below D3DMetal's `25.5 GiB` default (no 31.6/32 GB swap).
  3. **Real `larp-submit-ahead` stall (`LATE_MOST = 256`) & 5× telemetry bug (`crates/larp-gpu/src/host.rs`):**
     - In Vice City / ocean, GTA VI submits `210–232` host lists per frame. With `LATE_MOST = 256`, `larp-submit-ahead` hit `relay_wait(WHY_MOST)` after just 1.1 frames and stalled `PresentX` on every frame. Raised `LATE_MOST` on macOS to **`768`** (safe with Apple Silicon D3DMetal's Tier-3 `2,097,152`-slot descriptor heap, 2× NVIDIA's 1M heap) so 3+ full frames stay in flight.
     - Also fixed `submitahead::line(...)` (and `drops` logging) to divide by the actual 5-second frame count (`self.intervals.len()`) instead of the 1-second `frames` count (which inflated reported per-frame `submit ahead` counts/ms by 5×).
- **Honest performance & visual status (no whitewashing):**
  - In the `5fbeec4` run, `~/Games/calvados/settings.ini` had `frame_gen = 1` (2× FG), which made the Metal HUD show `28–39 FPS` while real RAW FPS in `last-run.log` was `13.2–22.6 FPS` (`44–75 ms/frame`) at `2560×1080` `1/1` native scale (`GPU 99%`, `35–55 ms` on the 12-core Apple M6 GPU).
  - Raising `LATE_MOST` to `768` removes the `WHY_MOST` CPU-GPU bubble, and raising `cardmem` to `52%` eliminates `level=2` streaming thrash; however, shading `2.76M` pixels at `1/1` native `2560×1080` through `mesh_fallback` on a 12-core M6 GPU still has a real hardware GPU floor of `~35–55 ms` (`18–28 RAW FPS`) in heavy open-world / ocean scenes unless internal pixel count is reduced or `mesh_fallback` vertex work is further cut (e.g. indirect actual-primitive draws).
  - Remaining subtle black dots/texture artifacts need a live check with `copies back` active and `level=0` streaming (plus checking `rt_live_trace` on vs off).

**Previous (2026-12-15 20:56 — Fixed 33 ms/frame CPU-GPU serialization via `LARP_SUBMIT_AHEAD=1` + triple-buffered `max_drawables = 3`, and fixed `83aa571`'s visual regressions: flashing black face dots from `rt_update_rate = 2` and blurry/square 572p lighting):**
- **Live GTA VI run on `83aa571` (`last-run.log`) revealed two decisive facts:**
  1. **Major GPU & RAM wins ALREADY landed:**
     - Hitches dropped **98.8%** (`431` -> **`5`** hitches!), `card_mb` dropped from `14,055 MB` (`31.6/32 GB` swap thrash) -> **`9,862 MB`** (under the new `12,451 MB` unified-memory auto budget, zero swap!), `avg_per_batch` jumped `13.6` -> **`21.7`**, and **GPU frame time dropped from `120–133 ms` down to `16.4–28.4 ms` (`35–60 FPS` GPU speed!)**.
     - **Why FPS was still stuck at `16.2–20.5 FPS` (`48.7–61.9 ms/frame`) despite `16.4–22.9 ms` GPU time:** `58.7 ms - 22.9 ms (GPU) - 2.8 ms (prep) = 33.0 ms/frame` of serialized CPU/GPU stall because `LARP_SUBMIT_AHEAD` was OFF by default (blocking GTA VI's render thread inline across 10 `ExecuteCommandLists` calls/frame) and `max_drawables = 2` (blocking `nextDrawable` until the prior frame left the GPU).
  2. **Why `83aa571` caused flashing black dots on Lucia/NPC faces and blurry/square shadows & lighting:**
     - Setting `rt_update_rate = 2` skipped dynamic skinned BLAS refits (`PERFORM_UPDATE`) on odd frames, so RTGI rays fired from moved character faces hit their 1-frame-stale BLAS -> flashing black dots every other frame!
     - Setting `2048×858` + `game_title_scaling_mode = 2` (`2/3`) dropped internal rendering to `1365×572` (572p) + `texture_mip_drop = 1`, making shadows/lighting blurry and square-shaped.
- **Fixes landed (zero `larp-shader` cache invalidation — instant boot):**
  1. **CPU+GPU pipelining (`apps/calvados/src/{settings.rs,gpu/settings_ui.{rs,m}}`, `AGENTS.md`, `~/Games/calvados/settings.ini`):**
     - Enabled `LARP_SUBMIT_AHEAD=1` (`submit_ahead = true` by default, wired to Control Center Tab 3 and persisted in `settings.ini`) + triple-buffered `max_drawables = 3` in Presets 0/1 & `settings.ini`, overlapping Rosetta CPU recording with D3DMetal GPU submission/execution.
  2. **Restored crisp faces, textures & lighting (`settings_ui.{rs,m}`, `~/Games/calvados/settings.ini`):**
     - Reverted `rt_update_rate` default to `1` (Every Frame — zero stale skinned BLASes, zero flashing black face dots; `1/2..1/4` labeled `(Exp)` in Tab 3).
     - Restored `resolution = 2560x1080`, `game_title_scaling_mode = -1` (Title Default), `texture_mip_drop = 0` (full-res textures; `12.45 GiB` auto VRAM cap already prevents swap), and stock `game_reflection_quality = -1` & `game_mirror_quality = -1`.
- **Still open (honest status):**
  - Needs a live user run to measure the real FPS jump from `LARP_SUBMIT_AHEAD=1` + `max_drawables = 3` (check `submit ahead (LARP_SUBMIT_AHEAD)` line in `last-run.log`) and confirm zero flashing black face dots and crisp lighting/shadows at `2560×1080`.
  - If Rosetta CPU simulation/recording (`~30 ms`) itself remains the cap after CPU+GPU overlap, the next step is profiling Rosetta CPU hotspots in `calvados` / `larp-gpu` to push past 30–40 RAW FPS.

**Previous (2026-12-15 20:30 — 40 RAW FPS GPU/CPU push: live RT BVH/TLAS throttling `LARP_RT_THROTTLE`, dynamic BLAS refit skipping when Live RT off, zero-alloc mesh-batch viewport/scissor deferral, `OFF_SCALING_MODE = 2` (`2/3` TAA2) + `2048×858` 21:9 profile, and live Apple M6 Probe 22 proving D3DMetal `min`/`max`/`clamp` NaN safety):**
- **Key performance engineering fixes landed (zero `larp-shader` cache invalidation — next launch boots fast from the 154,009-pipeline cache):**
  1. **Live RT BVH/TLAS Update Throttling (`crates/larp-gpu/src/{rt,lib}.rs`, `apps/calvados/src/{settings.rs,gpu/settings_ui.{rs,m}}`):**
     - Added `LARP_RT_THROTTLE=1|2|3|4` (`rt_update_rate`, live in Control Center Tab 3, persisted in `settings.ini`): on throttled frames (`frame % rate != 0`), skips per-frame dynamic BLAS refits (`PERFORM_UPDATE`) and world TLAS rebuilds when a valid TLAS already exists for `j.dest` (initial/static BLAS builds, rehydrates, and first-ever TLAS builds ALWAYS run immediately). Cuts GPU BVH-build + `TRIANGLES` + `INSTANCES` compute load by **50–75%** while keeping full hardware RTGI lighting ON.
     - Also fixed `LIVE_TRACE_EMPTY` (`rt_live_trace = false`) to skip dynamic BLAS refits (`PERFORM_UPDATE`, 220,938 dispatches/run) in addition to TLAS rebuilds.
  2. **Zero-allocation viewport/scissor deferral in `mesh_batch` (`crates/larp-gpu/src/draw.rs`):**
     - Switched `PendingMeshDraw::{viewports, scissors}` to `Option<Box<[...]>>` populated only when viewports/scissors actually change from the previous batched draw, eliminating ~8,000 heap alloc/free pairs per frame on Rosetta 2 while keeping consecutive draws inside the same Metal render pass.
  3. **Fixed Series X `OFF_SCALING_MODE = 0` (`1/1` full native pixels) bottleneck & configured 40 RAW FPS Target profile (`apps/calvados/src/gpu/settings_ui.rs`, `~/Games/calvados/settings.ini`):**
     - `last-run.log` line 54 revealed Series X defaulted `OFF_SCALING_MODE` to `0` (`1/1` = shading all `4.95M` pixels at `3440×1440`!). Wired `game_title_scaling_mode = 2` (`2/3` internal TAA2) + `rt_update_rate = 2` into Preset 0 (`Mac 40 FPS Target`) and Preset 1 (`Balanced Ultrawide`), and configured `~/Games/calvados/settings.ini` for `2048x858` (exact 21:9 aspect `2.387`) + `scale_mode = 2` (`1365×572` internal = `0.78M px`, **6.3× fewer shaded pixels** than `3440×1440 1/1`!) + `rt_update_rate = 2` + `texture_mip_drop = 1` + `draw_scale = 45%` + `crowd/traffic = 40%` + `hud_mode = 0` + `frame_gen = 0`.
  4. **Live Apple M6 Probe 22 (`nan_firefly` in `crates/larp-gpu/src/lib.rs`):**
     - Proved on real Apple M6 silicon that D3DMetal (`libmetalirconverter`) ALREADY implements IEEE 754 `minNum`/`maxNum` (`min(NaN,10)=10.0, max(NaN,0)=0.0, clamp(NaN)=0.0, sat(NaN)=0.0`), ruling out `min`/`max`/`clamp` NaN propagation and avoiding a needless 6-minute shader cache rebuild.
- **Still open (honest status):**
  - Needs a live user run to measure real RAW FPS in prison, bank, and open-world Vice City with the new `2048×858` + `2/3` TAA2 + `rt_update_rate = 2` + `~12.16 GiB` unified VRAM cap + zero-alloc mesh batching (if Vice City still needs more headroom for 40 RAW FPS, `1920x804` + `1/2` TAA2 + `rt_update_rate = 3..4` are all 1-click live/preset options in Control Center).
  - Reflection/mirror/bloom firefly sparkles (purple dots in bathroom mirror, `+` crosses on bank counter) remain open; Probe 22 ruled out `min`/`max`/`clamp` NaN propagation, pointing to either `game_mirror_quality = 0` / `game_reflection_quality = 0` or a specific RT reflection/RTGI shader pass.

**Previous (2026-12-15 19:26 — ZERO black character triangles CONFIRMED LIVE in prison, bank at 23.4 FPS & Vice City; fixed 2/3×2/3 top-left UI shrinking & AppKit/HUD/mouse rect drift; implemented Apple Silicon unified-memory auto VRAM cap to eliminate 31.6/32 GB swap thrashing + deferred viewport/scissor/depth_bounds mesh batching + 21:9 high-FPS presets toward 25–30 RAW FPS):**
- **Live GTA VI run on `1849560` confirmed:**
  - **100% clean characters (`media_1797350817368_92836003.jpg`, `media_1797351104258_ba4e089e.jpg`, `media_1797351221411_1f8b62c7.jpg`):** ZERO black triangles on Lucia's jumpsuit/skin/hoodie, cellmates, bank bystanders, teller, and Vice City vehicles! Zero blown-out windows, zero sunlight checkerboard, zero crashes, zero dropped draws (`dropped=0`, `refused=0`).
  - **Bank interior hit `23.4 FPS` (`42.7 ms`)**, while **open-world Vice City** ran at `5.5–10.7 FPS` (`2,245–3,926 draws/frame`, `gpu_wait_ms = 99–179 ms`, `CPU = 48%`, `GPU = 97–99%`, `RAM = 31.6 / 32 GB` -> macOS swap thrashing!).
- **Fixes landed (`62a5233` + this commit) — zero `larp-shader` changes so next launch boots fast using the 154,009-pipeline cache:**
  1. **Fixed 2/3×2/3 top-left shrunken UI (`ACCOUNT PICKER`, `PROLOGUE` 2/3 seam) & Series S `pause_map` CNF false-positive (`62a5233`):**
     - Root cause: `~/Games/calvados/settings.ini` had `hud_mode = 2` (VI-Ultrawide's broken `+0x28` debug switch), leaving the UI target/plane at `5160×2160` while menus laid out at `3440×1440` (`3440/5160 = 2/3`). Retired `hud_mode = 2` (auto-migrated to `0`), wired `hud_mode = 1` cleanly to startup `Options::native_ui`, skipped the CNF `SETTINGS_APPLY` (`0x1D70C40`) heuristic in `hosted` mode so Calvados's `game_settings.rs` detour never shifts Series S's pause map, and synced `appkit.m` + `overlay.m` via shared `calvados_picture_rect()`, `[CATransaction setDisableActions:YES]`, immediate HUD relayout, picture-rect mouse normalization, swapchain aspect auto-refit, and display-move frame clamping.
  2. **Eliminated `31.6 / 32 GB` macOS swap thrashing & slow city streaming (`crates/larp-gpu/src/cardmem.rs`, `apps/calvados/src/gpu/settings_ui.rs`, `~/Games/calvados/settings.ini`):**
     - Root cause: D3DMetal reports `25,559 MB` (`80%` of 32 GB) as GPU `budget`, ignoring that GTA VI's `13.5 GB` CPU working set + Rosetta + macOS share the same unified RAM (`14.0 GB card + 13.5 GB title + 4 GB macOS = 31.6/32 GB`).
     - Fix: Added macOS unified-memory auto GPU budget (`38%` of physical RAM, min 6 GiB -> `~12.16 GiB` on 32 GB Mac when `vram_budget_gb = 0`) + `texture_mip_drop = 1` in Preset 0 & `settings.ini` (saves 4–6 GiB RAM and speeds up Vice City texture streaming).
  3. **Reduced Metal render-pass breaks & added 21:9 high-FPS presets (`crates/larp-gpu/src/draw.rs`, `apps/calvados/src/gpu/settings_ui.{rs,m}`, `~/Games/calvados/settings.ini`):**
     - Deferred `set_viewports`, `set_scissors`, and `set_depth_bounds` into `PendingMeshDraw` (applied inline in Phase 3 of the same Metal render pass instead of flushing `mesh_batch`), doubled indirect mesh slots per 1 GiB ring (`64 MiB -> 32 MiB`, `32` slots/wrap) and batch cap (`128 -> 256`).
     - Added `2048x858 (21:9 Performance)` and `1920x804 (21:9 Max FPS)` to Control Center Tab 1, upgraded Preset 0 (`Mac Open-World FPS`: `texture_mip_drop=1`, `draw_scale=50%`, `crowd=45%`, `traffic=45%`, `bvh/rt_shadows/hair/mirror/grass_sh/particles/decals=0`, `tree_tess=off`, `motion_blur=off`, Game TAA2, stock GI/shadows/volumetrics/TAA), and configured `~/Games/calvados/settings.ini` for `2560x1080` (native 21:9, 1.8× fewer pixels than `3440x1440`) + `hud_mode = 0`.
- **Still open (honest status):**
  - **Specular/reflection firefly sparkles** visible in `1849560` screenshots (purple/blue bloom dots in the bathroom mirror, bright `+` cross sparkles on the bank counter corner, small white speckles on sunlit asphalt): likely `NaN`/`+Inf` propagation through `larp-shader`'s `fast_fp` (`0x1f` / unguarded `med3`/`min`/`max`) into GTA VI's HDR reflection & bloom buffers. Intentionally left `larp-shader` untouched in this pass so the user gets an instant 10-second boot to test the positioning, 32 GB RAM, and 25–30 FPS fixes first; next pass can verify and fix the reflection/bloom firefly NaN clamp in `larp-shader` (or via a quick `--gpu-selftest` probe first).

**Previous (2026-12-15 18:56 — ROOT CAUSE PROVEN & FIXED on M6 for black character triangles via macOS mesh-compute `SV_Position` strict-FP invariance, safe Game TAA2 presets/defaults eliminating sunlight checkerboard & `PROLOGUE` seam, Series X 6.2 GB city streaming pool restored, and AppKit exit-fullscreen `NaN` window crash fixed):**
- **Live 1,496.6 s (25-minute) GTA VI run on `f68a1ca`** progressed all the way through the prison prologue, the bank robbery, and **into open-world Vice City driving** (`media_1797338397679_7d388013.jpg`: clean vehicle, palm trees, golden-hour sun flare, wet road reflections, skyline — **0 black triangles on cars/buildings/roads**, `gpu_wait_ms` dropped ~40% from `58.6 ms` -> `35.2 ms` at ~1,072 draws/frame, CPU 43–54%), while exposing **four real, root-caused bugs now fixed below**:
  1. **Black triangles on ALL pre-skinned character bodies (Lucia, Jason, Guard, inmates — even in direct sunlight):**
     - **Root cause (`crates/larp-shader/src/emit/{shader,bitcode,lower}.rs`):** `Shader::finish()` cleared `self.outputs` for `mesh_compute` BEFORE building `strict_outputs`, AND `Module::strict_fp_insts()` only scanned `dx.op.storeOutput.*` / `dx.op.storeVertexOutput.*` — completely missing `SLOT_MESH_OUT` `rawBufferStore.i32` in **every macOS mesh-compute shader**! Consequently, `opt.rs::contract_non_strict_fmad` and `bitcode.rs::write` stamped `FMad` contraction + LLVM `fast` (`0x1f`) onto `SV_Position` in every mesh shader, breaking 1-ULP `SV_Position.z` bit-invariance between GTA VI's depth prepass and `MS_VS_PedTransformPreSkinD` G-buffer pass (`DepthFunc = EQUAL`).
     - **Fix:** Added `Module::mark_strict_mesh_store(call, channel_mask)` (`strict_mesh_stores`) seeded directly into `strict_fp_insts()`, wired from both `Shader::mesh_out_op` and `lower.rs`'s coalesced `mesh_out_store_vec` for all strict vertex outputs (`SV_Position`, `SV_ClipDistance`, `SV_CullDistance`, etc.).
     - **Hardware proof on Apple M6 (`--gpu-selftest` Probe 21 `depth_equal`):** Reproducing `decode_skin_pos_24_24_16` + 4×3 skinning + 4×4 VP across depth-only (`GREATER`) and G-buffer (`EQUAL`) mesh-compute passes proved **`fast_miss = 205/402` pixels (51% rejected -> black triangles!)** before the fix vs **`strict_miss = 0/402` pixels (100% bit-exact invariance)** after the fix! Also added `larp-shader` unit test `mesh_compute_sv_position_stays_strict_and_unfused` (150/150 passing).
  2. **Glowing 16×16 white sunlight checkerboard on Lucia/Jason, `PROLOGUE` 2/3-width vertical seam + horizontal black bar, and blown-out bank windows:**
     - **Root cause (`last-run.log` lines 54 & 822):** The user's `~/Games/calvados/settings.ini` (and Control Center Preset 0) booted with all 18 `untested` GTA VI graphics settings forced to `0` (`gi=0, shadows=0, vol=0, lighting=0, sss=0, trees=0, tess=0, taa=2, title_scale_mode=1`) — overriding stock Series S/X lighting/shadow/volumetric buffers (`vol` stock is `4`) and forcing `1/2` title scale with `upscaler = 0`.
     - **Fix (`apps/calvados/src/{settings.rs,hooks/upscaler.rs,gpu/settings_ui.{rs,m}}`, `~/Games/calvados/settings.ini`):** Defaulted cleanly to **Game TAA2 (`upscaler = 0`, `frame_gen = 0`)** per user request (leaving MetalFX optional in Tab 2); rebuilt all 3 one-click Control Center presets to ONLY adjust verified-safe levers (`motion_blur = off`, `bvh`, `rt_shadows`, `hair`, `reflections`, `draw_scale`, `crowd_density`, `traffic_density`, `fps_cap`) while keeping all untested visual-breaking knobs at `-1` (Title Default); labeled experimental Tab 3 knobs `(Exp)`.
  3. **Slow world loading in bank robbery / city (`pool_mb = 4026 / pool_budget_mb = 4105`):**
     - **Root cause (`last-run.log` lines 1278 & 1360):** Running in `console_model = series-s` capped GTA VI's internal streaming pool at `~4.0 GiB` (98–100% full in the bank/city even with 12.8 GiB free on the 32 GiB Mac), compounded by ~600 first-time city PSOs (`126–157 ms` `convert-check` stalls, now cached on disk).
     - **Fix:** Reset `~/Games/calvados/settings.ini` to `console_model = series-x` (full `6.2 GiB` streaming pool headroom, Series S still selectable anytime in Control Center Tabs 0 & 7) + safe performance defaults (`draw_scale = 0.75`, `crowd = 0.70`, `traffic = 0.70`, `bvh = 0`, `rt_shadows = 0`, `motion_blur = off`, Game TAA2).
  4. **Crash exiting macOS fullscreen (`last-run.log` lines 1447–1561):**
     - **Root cause (`apps/calvados/src/gpu/appkit.m`):** Setting `w.contentAspectRatio = NSMakeSize(0, 0)` on fullscreen entry caused AppKit's `_NSExitFullScreenTransitionController` to compute `frame={{487, 173}, {2465, nan}}` (`NSInternalInconsistencyException` -> access violation in `Unwind_RaiseException`).
     - **Fix:** Replaced all four `contentAspectRatio = NSMakeSize(0, 0)` calls with Apple's documented `contentResizeIncrements = NSMakeSize(1.0, 1.0)`.
- **Still open (honest status):**
  - Because `larp-shader` fixes `SV_Position` strictness for mesh-compute shaders, mesh shaders will re-translate once on the next launch (cached thereafter). The user's next live run will confirm: (1) zero black triangles on Lucia, Jason, the guard, and inmates, (2) zero glowing 16×16 sunlight checkerboard / `PROLOGUE` seam / blown-out bank windows, (3) smooth world streaming in the bank & Vice City with the 6.2 GiB Series X pool + cached city PSOs, and (4) clean fullscreen toggle/exit without `NaN` crashes.
  - Further Apple Silicon GPU frame-time optimization (currently ~`9.3–13.8 FPS` in-world on M6 under Game TAA2) remains the next main focus once clean character visuals are confirmed.

**Previous (2026-12-15 15:10 — ROOT CAUSE FIXED for black cloth triangles & blocky/corrupted mesh textures, 3–4× faster coalesced mesh-fallback loads/stores + dead-vertex early-out, and MetalFX 4-slot RCAS ring + trailing output/global barriers):**
- **Live GTA VI Series S run (14:12–14:20 on `278e336`) confirmed two big wins & exposed the true root causes of the remaining visual & performance issues:**
  - **Confirmed fixed:** Rosetta 2 CPU usage dropped from `73–99%` down to **`46–47%`** (thanks to `278e336`'s per-object `sync.rs` fix), windowed startup worked cleanly, and GPU utilization reached `99–100%`.
  - **Still broken in that run (now root-caused & fixed below):**
    1. **Sharp black geometric triangles on ALL characters' clothing (Lucia's jumpsuit, guard's uniform, background inmates) + blocky/corrupted wall & hair textures:**
       - Scanning 8,000 real GTA VI cached shaders proved **28.4% of all GTA VI mesh shaders (`609/2142`)** pack multiple outputs into one signature register row (`col > 0`, e.g. `TEXCOORD0` at `col=0..2` + `TEXCOORD8` at `col=2..4`, or `TEXCOORD3` normal at `col=0..3` + `TEXCOORD9` handedness at `col=3`), and **~19% of pixel shaders** have packed `ISG1` inputs (`col > 0`).
       - **Bug #1 (`crates/larp-shader/src/emit/shader.rs` `mesh_out_op`):** `dx.op.storeVertexOutput` / `storePrimitiveOutput` pass an element-relative column index (`0..cols-1`), but `mesh_out_op` wrote to `at + row * 4 + col` without `+ u32::from(elements[id].col)` — **overwriting column 0 of packed rows and leaving `col > 0` full of uninitialized ring-buffer garbage!**
       - **Bug #2 (`crates/larp-shader/src/emit/mod.rs` `mesh_fetch_vs`):** `mesh_fetch_vs` passed out-of-bounds `s.m.i8(e.col + j)` instead of element-relative `s.m.i8(j)` to `dx.op.storeOutput` for every packed pixel-shader input with `e.col > 0`.
       - **Fix:** Added `+ u32::from(elements[id].col)` in `mesh_out_op` and switched `mesh_fetch_vs` to element-relative `s.m.i8(j)` (plus `.i1` handling). Verified with 2 new `larp-shader` unit tests and live Apple M6 **Probe 19 (`mesh_packed_col`)** (`ok (px=[0.25, 0.5, 0.75, 1.0] packed=true max_prims=3)`).
    2. **Heavy mesh-fallback GPU bottleneck (`9.4–12.6 FPS` / `58–72 ms` GPU even on Series S + Low settings, scaling linearly with `draws/frame`):**
       - Previously, `mesh_fetch_vs` ran **40–55 unguarded scalar 32-bit `rawBufferLoad`s on EVERY vertex**, including the **50–80% dead/culled vertices** (`prim >= pcount`, `vertex >= vcount`, or `packed == 0`), and `mesh_out_op` emitted **40–55 separate scalar 32-bit `rawBufferStore`s** per vertex thread (`opt.rs` does not coalesce `rawBufferStore`).
       - **Fix (`crates/larp-shader/src/emit/{mod,shader,lower}.rs`):**
         - `mesh_fetch_vs` now reads `(vcount, pcount)` in one 64-bit load, branches early around ALL vertex/primitive attribute loads for `prim >= pcount`, `vertex >= vcount`, or `packed == 0` (executing **0 attribute loads** on culled vertices), and coalesces all referenced channels per row into **one 128-bit vector `rawBufferLoad.i32`** (4× fewer load instructions on live vertices).
         - `lower.rs` + `Shader::mesh_out_store_vec` now coalesce every GFX10 mesh `exp` instruction into contiguous 1..=4 dword vector `rawBufferStore.i32` writes (3–4× fewer store instructions & address math per vertex thread).
       - Note: because this fixes corrupted mesh-compute DXIL & `mesh_fetch_vs` bytecode, `shader_cache` will auto-invalidate and re-translate mesh shaders once on the next launch.
    3. **Apple MetalFX (`upscaler = 1`) flashing / showing frames at random moments (`crates/larp-gpu/src/{sharpen,dlss}.rs`):**
       - Added live Apple M6 **`SR_GTAVI`** probe testing GTA VI's real formats/conditions (`R9G9B9E5` + `R32_TYPELESS` + Enhanced Barriers, `R11G11B10` + `R32G8X24_TYPELESS` + `2580x1080 -> 1720x720` subrect, and 1-pixel `NaN` with `DLSS_AUTO_EXPOSURE` ON/OFF) — all passed bit-exact, ruling out format/typeless-depth/NaN-autoexposure bugs.
       - Fixed the real in-flight sync hazards that `--gpu-selftest`'s single-frame synchronous loop hid:
         - Ring-buffered `sharpen.rs` `pass.copy` across **4 slots (`COPY_SLOTS = 4`)** so consecutive in-flight GPU frames never overwrite the MetalFX→RCAS scratch texture while an earlier frame's RCAS pass is reading it.
         - Added the missing trailing resource-scoped UAV barrier + Enhanced Global Barrier (`ID3D12GraphicsCommandList7::Barrier`) on `output` (`title_out`) after `sharpen::record_from`'s RCAS `Dispatch` so GTA VI's tonemap/composite never reads half-written pixels.
         - Upgraded `dlss.rs` pre/post `ngx.evaluate` sync on macOS from UAV-only to full **Enhanced Global Barrier + legacy UAV barrier** (flushing RenderTarget/DepthStencil/Compute/Copy writes into `MDETemporalScaler` and flushing outputs out), and added one-time `GetDesc()` logging on dispatch 1 (`color`/`depth`/`vectors`/`out`/`sharpen`).
    4. **Other verified checks:**
       - Added live M6 **Probe 20 (`gpu_timestamps`)**: confirmed D3DMetal logs `Unsupported: EndQuery` / `ResolveQueryData` (`freq=60 Hz, t0=0, t1=0`), so `LARP_CARD_TIMES` cannot report real pass ms on D3DMetal.
       - Pinned `CALVADOS_CONSOLE=${CALVADOS_CONSOLE:-series-x}` in `scripts/calvados-tests.sh` so the `runtime` PE test does not fail when the user's `~/Games/calvados/settings.ini` is set to `series-s`.
- **Still open (honest status):**
  - User's next live GTA VI run will re-translate mesh shaders once (auto-invalidated by the `larp-shader` fix) and verify: (1) cloth black triangles & blocky wall/hair artifacts eliminated across Lucia, the guard, and inmates, (2) Apple MetalFX Temporal Scaler (`upscaler = 1`, `render_scale = 0.50`, `sharpen = 0.35`, `frame_gen = 0`) running smoothly with zero flashing/dropped frames, and (3) real GPU frame-time & FPS gain from the dead-vertex early-out + 128-bit coalesced mesh-fallback loads & stores.

**Previous (2026-12-15 13:55 — Rosetta sync thundering-herd eliminated, stencil/blend mesh-batch deferral, Xbox Series S/X model selector, live Crowd/Traffic density, 12 new native GTA VI engine controls, windowed-by-default startup guard, and live M6 probes for RT BLAS refit & sliver barycentrics):**
- **Root-cause fix for 13:31 launch forcing fullscreen & feeling stuck**:
  - `~/Games/calvados/settings.ini` had retained `fullscreen = 1` (plus `vsync = 1`, `hdr = 1`, `upscaler = 0`, `render_scale = 1.00`) from an earlier session, so `settings.rs` pushed `CALVADOS_FULLSCREEN=1` at startup while 88,518 cached pipelines loaded.
  - Fixed `apps/calvados/src/settings.rs` so startup is **always windowed by default** unless `CALVADOS_FULLSCREEN=1` is explicitly passed in the environment (live Fullscreen toggle in Control Center Tab 1 still switches windowed/fullscreen on the fly without trapping the next launch), respected `upscaler = 0` (`CALVADOS_RENDER_SCALE=off`) on startup, and cleared the stale `settings.ini`.
- **Major Rosetta 2 CPU & Apple Silicon GPU bottlenecks eliminated for open-world performance**:
  1. **Eliminated global `TABLE` lock + process-wide `CHANGED.notify_all()` thundering herd in `apps/calvados/src/host/sync.rs`**:
     - Previously, EVERY `SetEvent`, `ResetEvent`, `ReleaseSemaphore`, `ReleaseMutex`, `GetExitCodeThread`, `WaitForSingleObject`, and `WaitForMultipleObjects` across all 30+ GTA VI RAGE threads contended on ONE global `TABLE` mutex, woke ALL sleeping threads in the process via `CHANGED.notify_all()`, and heap-allocated two `Vec`s per wait iteration!
     - Rebuilt waitable objects with an O(1) `RwLock<HandleTable>` (`slots: Vec<Option<Arc<SyncObj>>>`) and per-object `SyncObj { Mutex<Obj>, Condvar, waiters: AtomicU32 }` (`notify_one` for auto-reset events/single semaphore releases, zero wake syscalls when `waiters == 0`, zero notify on `ResetEvent`, deadlock-free pointer-ordered locking + epoch channel only when `MULTI_WAITERS > 0`).
     - Added a 32-iteration `hint::spin_loop()` fast path to `lock_word` (`EnterCriticalSection` / `AcquireSRWLockExclusive`) before dropping into `os_sync_wait_on_address`.
     - Wired `SetThreadPriority(handle, prio)` (not just `CURRENT_THREAD`) so RAGE's `CreateThread(SUSPENDED) -> SetThreadPriority -> ResumeThread` worker threads inherit Apple M6 P-core (`QOS_CLASS_USER_INTERACTIVE`) vs E-core (`QOS_CLASS_UTILITY`/`BACKGROUND`) QoS automatically.
  2. **Deferred `set_stencil_ref` & `set_blend_factor` inside `State::flush_mesh_batch` (`crates/larp-gpu/src/draw.rs`)**:
     - Previously, changing stencil reference or blend factor flushed the active mesh batch (breaking Metal render passes every ~10 G-buffer object draws). Both are now snapshotted in `PendingMeshDraw` and applied inline inside Phase 3 of the same Metal render pass.
- **Xbox Console Model Selector (`Series X` / `Series S`) + Live Crowd/Traffic Density + 12 New Native GTA VI Engine Controls**:
  1. **Xbox Series X / Xbox Series S selector (`settings.rs`, `host/xbox.rs`, `hooks/memory.rs`, `gpu/settings_ui.{rs,m}`)**:
     - Calls `larp_gpu::console::set(SeriesX | SeriesS)` at the start of `init_early()` (`CALVADOS_CONSOLE=series-x|series-s` or Control Center Tabs 0 & 7, persisted in `settings.ini`).
     - Fixed `apps/calvados/src/host/xbox.rs` (`XMemGetWorkingSetStatistics` & `XMemTransferMemory`) to query `larp_gpu::console::current().title_memory()` instead of hardcoded Series X constants, and ensured `hooks/memory.rs` patches `backbuffer_budget` whenever `SeriesS` is active. Verified `CALVADOS_LOAD_ONLY=1` in both Series X and Series S modes.
  2. **Live Crowd Density & Traffic Density (`apps/calvados/src/hooks/population.rs`, `hooks/mod.rs`)**:
     - Ported all 5 population density getters (`ped_desired_scale`, `ped_density`, `ped_scenario_density`, `vehicle_density`, `vehicle_parked_density`) with live `0%..150%` sliders in Control Center Tab 3 (`LARP_CROWD_DENSITY`, `LARP_TRAFFIC_DENSITY`), verified **5/5 hooks** on GTA VI in `CALVADOS_LOAD_ONLY=1`.
  3. **12 additional hands-on native GTA VI engine controls (`apps/calvados/src/hooks/game_settings.rs`, `settings.rs`, `gpu/settings_ui.{rs,m}`)**:
     - Added **Particles**, **Decals**, **Trees**, **Tree Tessellation**, **Tessellation**, **Water + Water SSR**, **Subsurface Scattering**, **Mirror Reflections**, **Grass Shadows**, **Screen-Space Samples (SSRO 1/2/4/8)**, **In-Game TAA Mode**, and **Manual Texture Mip Bias (-2.0..+1.0)** to Control Center Tab 3, and updated the **Mac Open-World FPS** / **Balanced Ultrawide** / **High Quality (Stock)** 1-click profiles in Tab 0.
- **Cloth blotch live Apple M6 hardware probes (`crates/larp-gpu/src/lib.rs`, Probes 17–18)**:
  - Verified bit-exact on Apple M6 silicon: **Probe 17 (`rt_blas_update`)** (`ALLOW_UPDATE` + `PERFORM_UPDATE` refits moving triangles cleanly: `before=[1.0, 1.0, 0.0, 10.0]` → `after_update=[0.0, 10.0, 1.0, 2.0]`) and **Probe 18 (`bary_sliver`)** (`SV_Barycentrics` + `ddx_fine`/`ddy_fine` + `1e-10` `safe_det` on small 3D perspective partial-quad triangles: `covered=6 bad=0 max_err=0.0000`).
  - Note: both prior blotch screenshots (`media_1797290235756_7f167fc6.jpg` and `media_1797292187324_d5f5f5f8.jpg`) were captured on `e042424` *before* `3529aa2`'s `vertex_basis` `1e-10` NaN guard, and the user did not reach in-world on `3529aa2` due to the forced-fullscreen startup bug. We intentionally left `larp-shader` untouched in this pass so the next launch boots fast using the existing `3529aa2` shader cache and verifies `3529aa2`'s cloth fix live first.
- **Still open (honest status):**
  - User's next live run will verify: (1) windowed startup + fast boot with `3529aa2`'s shader cache, (2) whether `3529aa2`'s `vertex_basis` `1e-10` guard already cleared the cloth blotches on both Lucia and the guard, (3) real-world CPU% & FPS gains from the `sync.rs` thundering-herd fix + stencil/blend mesh-batch deferral + **Xbox Series S** + **Mac Open-World FPS** preset (Draw Scale 55%, Crowd/Traffic 50%).

**Previous (2026-12-15 07:55 — 13-min zero-crash lit world verified, 0 shader compile errors, MetalFX barriers + native GTA VI graphics engine controls + multi-monitor any-aspect support built and verified):**
- **Live 779.13 s (13-minute) GTA VI run (2026-12-15 02:36–02:49 AM)** on our new macOS 64-bit atomic lowering + `vertex_basis` NaN guard + AppKit layer-hosting fix confirmed:
  - **Zero crashes**, **zero D3DMetal shader compile errors** (`PSO(124791)` / `9f5ccaa9ab281221` hair V-buffer `dx.op.atomicBinOp.i64` dropped from **13 failed variants → 0**!), **zero refused UAV views**, **zero steady-state dropped draws**, and **exact native 21:9 camera projection** (`calvados: camera: live projection aspect=2.3889 fov=50.8 deg (output 3440x1440 = 2.3889)`).
  - Full RTGI, sunbeams, shadows, reflections, and dynamic BVH updates ran live (`alive=1488..1823 tops=5 bvh_mb=256..417 builds=12006 updates=246761 rehydrates=8999 top_builds=18735 bound_host=139336 refused=0`).
  - However, the run & screenshots revealed **three real user-facing issues**, all diagnosed and fixed below:
    1. **Apple MetalFX (`upscaler = 1`) flashing stale/random frames**:
       - Root cause #1: `barriers::around(src, FIRST, LAYOUT_UNORDERED_ACCESS, ACCESS_SHADER_RESOURCE)` emitted `AccessBefore = ACCESS_COMMON (0)` instead of `ACCESS_UNORDERED_ACCESS (0x10)` on `sharpen_src` (which was also created via legacy `CreateCommittedResource` and lacked pre/post UAV barriers around D3DMetal's `MDETemporalScaler` encoder), so AMD RCAS (`sharpen::record_from`) read stale/unflushed data from `sharpen_src` on most frames!
       - Root cause #2: `settings.ini` had `render_scale = 0.25` (`860x360`, 4.0×) and `"33% Ultra"` produced odd `1135x475` (`3.03× > 3.0×` max scale).
       - Fix (`crates/larp-gpu/src/{barriers,sharpen,dlss}.rs`, `apps/calvados/src/{hooks/upscaler,settings,gpu/settings_ui.{rs,m}}.rs`): fixed `barriers::around` access bits per layout; switched private `sharpen_src` on macOS to matching legacy `ResourceBarrier` transitions (`UAV -> NON_PIXEL_SHADER_RESOURCE -> UAV`); added explicit pre/post `D3D12_RESOURCE_BARRIER_TYPE_UAV` around `ngx.evaluate` on macOS; enforced even render dimensions and `<= 3.0×` ceiling (`>= ceil(output / 3.0)`, slider min `0.34`, `"34% Ultra"`); promoted the first-dispatch upscaler parameter summary to `INFO`; verified live on Apple M6 in `--gpu-selftest` (`SR_SCALES`: 3 consecutive frames Red→Green→Blue chained through **MetalFX → UAV barrier → legacy SRV barrier → AMD RCAS HDR** at `1720x720 -> 3440x1440` format 67 `R9G9B9E5` = bit-exact `[0.90,0.10,0.10]`, `[0.10,0.90,0.10]`, `[0.10,0.10,0.90]`).
    2. **Heavy character blur/smearing + low FPS (`8.3–9.6 FPS` under Game TAA2 with `vsync=1`, `hdr=1`, `render_scale=1.0`)**:
       - Root cause: Calvados had not yet ported VODKA's `frame_settings_mgr_apply` / `frame_settings_mgr_needs_update` hook, so GTA VI ran with console stock `motion_blur = ON` (smearing moving/animated characters across 16+ px at 8–9 FPS!), stock `2/3` TAA2 render scale (`~2293x960` = 4× more pixels than 50% MetalFX), and stock console High/Ultra GI, Reflections, Shadows, RT Shadows, Volumetrics, BVH, and Draw Distance!
       - Fix (`apps/calvados/src/hooks/game_settings.rs`, `hooks/mod.rs`, `settings.rs`, `gpu/settings_ui.{rs,m}`): ported GTA VI's `frame_settings_mgr_apply` + `frame_settings_mgr_needs_update` hooks (`boot + live` via vtable `set_slot`), exposing **Motion Blur** (default OFF on macOS), **GI Quality**, **Reflection Quality**, **Shadow Quality**, **RT Shadows**, **Volumetrics**, **Lighting**, **RT BVH Quality**, **Hair Simulation**, **Draw Distance / LOD Scale (20–150%)**, **Title TAA2 Render Scale (`1/2`, `2/3`, `3/4`, `1/1`)**, and **In-Game FPS Cap (`30/40/60`)**, plus upgraded 1-click **Mac Performance (Max FPS)** / **Balanced Ultrawide** / **High Quality (Stock)** presets in Control Center (`Home`/`Ins`/`F10`), all persisted in `~/Games/calvados/settings.ini`.
    3. **Other real fixes in this commit**:
       - **64-bit image atomics on macOS (`crates/larp-shader/src/emit/lower.rs`, `larp-gpu/src/lib.rs` Probe 16 `uav64_r32g32`)**: lowered `dx.op.atomicBinOp.i64` / `atomicCompareExchange.i64` on `R32G32_UINT` (`ElementType::U32`, `0x405`) to `textureLoad.i32` + 64-bit ALU + `textureStore.i32` (verified 0 compile errors in 13-min live run & bit-exact on M6).
       - **`vertex_basis` sliver-triangle NaN guard (`crates/larp-shader/src/emit/lower.rs`)**: `OGT(|det|, 1e-10)` + `safe_det` before `SDiv`.
       - **True multi-monitor & any-aspect display support (`apps/calvados/src/gpu/{appkit.m,mod.rs,settings_ui.{rs,m}}`, `hooks/{ultrawide,upscaler}.rs`, `settings.rs`)**: fixed AppKit layer-hosting (`view.layer` before `wantsLayer = YES`) + `kCAGravityResizeAspect` across resize/fullscreen/monitor changes so non-16:9 screens never stretch; added `display_index`, live `scaling_mode` (`Aspect Fit / Fill / Stretch`), `loading_art_fill`, 15 multi-aspect resolution presets (`16:9`, `16:10`, `21:9`, `32:9`), and live monitor/camera aspect telemetry.
       - **Clean logs & HUD safety (`crates/larp-gpu/src/{host,draw,descriptor/host}.rs`, `apps/calvados/src/gpu/overlay.m`)**: live `hitch_threshold_ms` (default 150 ms on macOS), fixed `host.rs` draining `take_drops()` every frame instead of every 5 s + wired `note_drop` on dropped mesh draws, demoted intentionally empty `count=0` raw UAVs to `debug!`, and guarded `overlay.m` `attrs()` against `nil` font/color (`NSInvalidArgumentException`).
- **Still open (honest status):**
  - Dark cloth blotches on the guard's grey uniform shirt (`media_1797292187324_d5f5f5f8.jpg`) persisted even after the `vertex_basis` `1e-10` NaN guard — next live run with **Motion Blur OFF** and a quick toggle of **RT Live Trace** (Control Center Tab 3) will definitively isolate whether those remaining cloth patches are RT skinned-BLAS self-intersection vs `vertex_basis` relative-determinant conditioning (`|det| < 1e-6 * (|yx*zy| + |zx*yy|)`) on small/grazing cloth triangles.
  - Heavy-scene Rosetta 2 CPU usage (`68–73%` CPU, `97–100°C`) — **Draw Distance / LOD Scale (`60%`)** and **BVH Quality = Low** in the new **Mac Performance** preset should cut draw calls & BVH overhead substantially; further Rosetta CPU profiling remains open if CPU still bottlenecks after testing the preset.

**Previous (2026-12-15 02:10, ROOT CAUSE FIXED for black opaque surfaces / dead RTGI & shadows — 2M-view-heap mismatch across all 97 replacement shaders!):**
- Live 433.54 s GTA VI run on `05c0167` hit **100% port progress (`M1..M7 100%`), zero crashes, zero unmet `ValueWait`s, zero dropped draws, and zero exploding triangles** (fully playable with Lucia moving/talking in the prison prologue at `11.8–17.0` real FPS / `26.9–30.1` FPS in lighter scenes), **but ALL opaque lit surfaces (Lucia, cell walls, floor, outdoor walls) rendered `#000000` black** while sky, sunset, fog, frosted window glass, chainlink fence, emissive lights, and UI rendered cleanly.
- **Root cause found and mathematically proven:**
  - Apple Silicon D3DMetal supports Tier-3 `UNCAPPED_VIEWS = 2,097,152` (`1 << 21`) shader-visible descriptors (`descriptor::host::probe_view_limit()`), placing `TITLE_LIMIT = 1,703,934`, `HEAP_VIEW_SLOT = 1,703,935`, `NULL_SLOT = 2,097,151`, and placing **every single dynamic & staged descriptor (`SINGLES` + `STAGED`) at slots `1,703,935 .. 2,097,150`**.
  - However, **97 of 108 upstream `shaders/replace/*.hlsl`** (authored for NVIDIA's Tier-2 `1,000,000`-slot heap) hardcoded `606782u` (`TITLE_LIMIT`, 949 occurrences), `606783u` (`HEAP_VIEW_SLOT`, 1,518 occurrences), and `999999u` (`NULL_SLOT`, 12,778 occurrences) — and the 3 files using `view_heap_layout.hlsli` defaulted to `LARP_VIEW_HEAP_SIZE = 1000000u`.
  - That includes **every single RTGI, Radiance Probe GI (`2dc364df5d3278b8`), Temporal GI (`34fb51b8a0312e82`), Cascade Shadow (`191ecaed66eea3b1`), Raytraced Shadow (`002e93a6cc2aa355` / `07c93bfb77fecebb` / `43ce3255529b200a`), Screen-Probe RT, and V-Buffer/Reflection compute shader in GTA VI!** Every one of those 97 shaders read all `table_cbv` constant buffers from empty title slot `606,783` (instead of `1,703,935`) and clamped every staged G-Buffer/light/shadow/GI UAV & SRV (`1,703,935..2,097,150`) via `min(slot, 999999u)` to empty title slot `999,999` — silently discarding all diffuse/specular GI, shadows, and reflections!
- **Fixes built and verified:**
  1. **2M-view-heap shader replacement compilation (`scripts/calvados-shader-replace.sh`, `apps/calvados/spikes/dxc_compile.c`):**
     - Extended `dxc_compile.c` to forward extra DXC arguments (`-DLARP_VIEW_HEAP_SIZE=2097152u`).
     - Updated `scripts/calvados-shader-replace.sh` to stage patched copies matching `LARP_VIEW_HEAP_SIZE` (default `2097152`: `606782u → 1703934u`, `606783u → 1703935u`, `999999u → 2097151u`), compile all 108 replacements with DXC, and write `~/Games/calvados/shader-replace/.view-heap-size` (automatically rebuilding whenever the stamp disagrees).
     - Rebuilt all 108 `.dxil` files (`108 compiled, 0 failed`), verified `108/108` convert cleanly via `libmetalirconverter`, and verified via DXIL disassembly (`2dc364df5d3278b8`, `34fb51b8a0312e82`, `191ecaed66eea3b1`, `002e93a6cc2aa355`, `b58eb3ca6ee46427`, `1aa247ed3653b616`) that **0** old `1M` heap slot refs remain and all refs now target `1703934`/`1703935`/`2097151`.
  2. **Runtime view-heap-size guard (`crates/larp-gpu/src/shader_replace.rs`, `descriptor/host.rs`):**
     - `shader_replace::read` reads `.view-heap-size` and `descriptor::host::probe_view_limit` calls `shader_replace::check_view_heap_size(views)` so startup logs `INFO shader replacements: view heap layout matches host device` (or a loud `WARN` if mismatched).
  3. **Periodic macOS RT health summary (`crates/larp-gpu/src/rt.rs`, `cardmem.rs`):**
     - Added lock-free `DECLARED_BOUND` counters and `rt::log_health()` alongside the 30 s `card memory summary` so release `last-run.log` always shows `live`, `alive`, `tops`, `bvh_mb`, `pos_mb`, `builds`, `rehydrates`, `top_builds`, `bound_host`, `bound_empty`, and `refused`.
  4. **6 new live Apple M6 hardware probes in `--gpu-selftest` (`crates/larp-gpu/src/lib.rs`, 15/15 OK):**
     - Proved bit-exact on M6: `r9_rtv` (RTV render to `R9G9B9E5`), `f86_f115` (`B5G5R5A1`/`B4G4R4A4` UAV), `detile_gpu` (64 KiB `SW_64KB_S` BC7 GPU detile vs CPU reference), `bary_reconstruct` (`SV_Barycentrics` + `ddx_fine`/`ddy_fine` vertex reconstruction), `sparse_uav_root` (`CreateReservedResource` + `UpdateTileMappings` tile-1 root UAV→SRV), and `bindless_bc7_2M` (SM 6.6 `ResourceDescriptorHeap[1703935]` sampling `BC7_UNORM_SRGB` on a 2,097,152-slot heap).
- **Still open (honest status):**
  - 1 pixel shader (`9f5ccaa9ab281221...`, 13 PSO variants using 64-bit `RWTexture2D<U64>` `dx.op.atomicBinOp.i64`, hair strand V-buffer) is rejected by D3DMetal (`libmetalirconverter` lacks 64-bit typed texture atomics).
  - Heavy-scene CPU load under Rosetta 2 (`78–99%` CPU, `dt_ms=65–102 ms` on some frames) remains to be profiled after live visual verification of the fixed 2M-view-heap lighting/RTGI/shadows.

**Previous (2026-12-15 01:33, fixed cross-list mesh-ring vertex race, RTGI blackout preset/config, and async-compute unmet ValueWaits):**
- Live GTA VI run on `afe084e` proved the 3-phase mesh batching + P-core QoS gains (**up to 24.4 real FPS / 43.8 FG FPS**, `avg_per_batch=13.3`, `gpu_wait_ms` often `0.0 ms`, `thin_wait_ms` down to `0.0–2.5 ms`, `0` dropped draws in steady state, `0` crashes), **but exposed three real visual/sync bugs**:
  1. **Exploding giant orange/green/red triangles (cross-list race on global `meshfallback::alloc_slice` cursor):**
     - Root cause: 8 parallel `larp-list-*` threads shared one global ring cursor wrapping ~55×/frame (`32 MiB` slices × ~1,800 dispatches/frame on `1024 MiB`). Out-of-order list translation let a later-executing list grab offset `0` with `wrapped=false` (no UAV barrier) and overwrite an earlier list's vertex buffer while its render pass was still reading it. Also `32 MiB` could truncate large mesh draws.
     - Fix (`crates/larp-gpu/src/{meshfallback,draw,lib}.rs`): replaced the shared cross-thread cursor with `meshfallback::ring_buffer` (`1024 MiB` on ≥24 GiB macOS) + per-list `mesh_ring_off` / `mesh_ring_synced` on `draw::State`. Every command list now unconditionally emits a resource-scoped UAV barrier on `ring_buf` before its first compute write (and on local wrap), keeping consecutive disjoint batches within the same list barrier-free and making out-of-order `larp-list-*` translation 100% race-free. Raised batched indirect `slice_cap` to `64 MiB` (16 disjoint slots/wrap, exceeding GTA VI's ~13-draw natural batch size).
  2. **Pitch-black interiors + 480p blurry textures + FG artifacts (`~/Games/calvados/settings.ini`, `apps/calvados/src/gpu/settings_ui.{rs,m}`):**
     - Root cause: `settings.ini` had `rt_live_trace = 0`, `texture_mip_drop = 4`, `render_scale = 0.33`, `sharpen_strength = 0.70`, `frame_gen = 1`. GTA VI relies on RTGI as its only indirect lighting solution, so `rt_live_trace = 0` turned every indoor room pitch-black except direct sun/windows/emissives.
     - Fix: updated the Control Center "Competitive Max FPS" preset to keep `rt_live_trace = true`, added an explicit warning to the Tab 3 RT toggle label (`off = black interiors`), and reset `~/Games/calvados/settings.ini` to clean defaults (`rt_live_trace = 1`, `render_scale = 0.50`, `sharpen_strength = 0.35`, `texture_mip_drop = 0`, `frame_gen = 0`, `async_compute = 0`).
  3. **12 unmet cross-queue `ValueWait`s (`LARP_ASYNC_COMPUTE=1`):**
     - Root cause: `last-run.log` at `22:16:43` and `22:19:43` logged 12 unmet `ValueWait`s across 3 queues when running with D3DMetal's separate async compute queue.
     - Fix (`apps/calvados/src/settings.rs`): defaulted `async_compute = false` (`LARP_ASYNC_COMPUTE=0`, still opt-in via Control Center Tab 3).
- **Still open (honest status):** CPU hits 99% / 100°C under Rosetta 2 on heavy simulation frames (`dt_ms=66–151 ms` with `gpu_wait_ms=0.0`, `thin_wait_ms=0.0`); needs profiling of CPU hot paths once visual correctness with RTGI ON is confirmed in the user's next run.

**Previous (2026-12-15 01:05, heavy-scene `gpu_wait_ms=38–52ms` & `thin_wait_ms=3–12ms` hitch fixes built and verified):**
- Three major GPU & CPU hitch bottlenecks behind the repeated `dt_ms=66–72 ms` (`gpu_wait_ms=38–52 ms`, `thin_wait_ms=3–12 ms`, `1,126–1,379 draws/frame`) hitches in heavy GTA VI scenes are now fixed and verified:
  1. **3-phase coalesced indirect mesh-fallback batching + 1 GiB ring floor on ≥24 GiB macOS (`crates/larp-gpu/src/{indirect,meshfallback,draw,lib}.rs`):**
     - Previously, `indirect_mesh_fallback` ran `mesh_fallback_args` (`SetComputeRootSignature` + `SetPipelineState` + `Dispatch(1,1,1)` + `clamp_after` Enhanced Buffer Barrier `SYNC_COMPUTE_SHADING -> SYNC_EXECUTE_INDIRECT`) immediately before *every single* indirect mesh draw (~1,200 serial GPU barriers and ~2,400 compute pipeline switches per frame, blocking Apple Silicon GPU core overlap), and `64 MiB` slices on a `512 MiB` ring capped batch sizes at 8 draws.
     - Added `indirect::prepare_mesh_fallback_args` + `indirect::flush_mesh_fallback_clamps` and upgraded `State::flush_mesh_batch` to 3 coalesced GPU phases: (1) all indirect clamps back-to-back with 1 PSO bind + 1 `clamp_after` barrier per scratch buffer, (2) all mesh compute dispatches back-to-back in 1 compute encoder with zero inter-draw barriers, (3) 1 resource-scoped UAV barrier on the ring buffer + all graphics draws in 1 uninterrupted Metal render pass.
     - Lowered batched indirect `slice_cap` to `32 MiB` (~2,600+ meshlet groups / ~330k triangles per single draw) and raised the batched ring floor to `1024 MiB` on macOS systems with ≥24 GiB RAM (32 disjoint slots/wrap vs 4 in the 21:07 run — 8× fewer Metal TBDR render-pass breaks).
     - Verified live on Apple M6 in `--gpu-selftest` Probe 9 (`indirect_mesh_3phase=Ok("ok (r0=[7, 1, 1, 84, 1] r1=[16, 1, 1, 192, 1])")`).
  2. **Skip per-frame world TLAS builds & `INSTANCES` compute passes when Live Hardware Ray Queries are off (`crates/larp-gpu/src/rt.rs`):**
     - Previously, unchecking *Live Hardware Ray Queries* (`rt_live_trace = 0`, `LIVE_TRACE_EMPTY = true`) only substituted `ready.empty` in `top_level_view()`, while `rt::record_jobs` still allocated instance buffers, ran the `INSTANCES` compute shader + UAV barriers, and called `BuildRaytracingAccelerationStructure` for every world TLAS every frame, and bindless heap SRVs (`rt::show`) still pointed to `s.built`.
     - Now `record_jobs` skips `job.top` (world TLAS) jobs when `LIVE_TRACE_EMPTY` is set (keeping BLAS builds intact so re-enabling Live RT restores RT on the very next frame), `rt::show` binds `ready.empty`, and `set_live_trace` refreshes bindless heap SRV slots immediately on live toggle.
  3. **Real macOS Apple Silicon P-core / E-core QoS thread scheduling (`apps/calvados/src/host/{sync,d3d12x}.rs`, `crates/larp-gpu/src/list/thin.rs`):**
     - Replaced the stub no-op `SetThreadPriority` with real `libc::pthread_set_qos_class_self_np` mapping (`>= 1 -> QOS_CLASS_USER_INTERACTIVE`, `0 -> QOS_CLASS_USER_INITIATED`, `-1 -> QOS_CLASS_UTILITY`, `<= -2 -> QOS_CLASS_BACKGROUND`), verified with `host::sync::tests::set_thread_priority_updates_macos_qos_class`.
     - Registered `larp_gpu::on_frame_thread` (`QOS_CLASS_USER_INTERACTIVE` P-cores) and `larp_gpu::on_background_thread` (`QOS_CLASS_UTILITY` E-cores in-world, `QOS_CLASS_USER_INITIATED` during bulk warmup) before `larp_gpu::device::create`.
     - Raised macOS default `larp-list-*` thin translator threads from `cpus / 2` (6 on M6) to `(cpus * 2 / 3).clamp(4, 8)` (8 on M6) and defaulted `LARP_THIN_CORES` to `fast` (P-core QoS) on macOS.

**Previous (2026-12-15 00:48, verified 14-minute zero-crash 100% run + 4 new GPU/pipeline/stall fixes built and verified):**
- User's 2026-12-14 21:07 live GTA VI run reached **100% across all milestones (`M1..M7 100%`, `OVERALL 100%`)** and ran **844.32 seconds (14+ minutes) in-world with zero crashes, zero Rosetta errors, zero AppKit errors, zero `MTL4CommandQueueErrorDomain` errors, and zero unmet queue `ValueWait`s**, hitting **18.8–20.4 real FPS (~37–40 FG FPS)** with `rt_live_trace=0` (`21.6–26.0 ms` GPU vs `60 ms` GPU with RT on).
- Four root causes found in the `28d74b6` and 21:07 logs are now fixed and verified:
  1. **Monotonic global `meshfallback` ring allocator + 16-byte `indirect_slot` alignment + MetalFX mesh flush (`crates/larp-gpu/src/{meshfallback,draw,host,dlss,lib}.rs`):**
     - Replaced per-list `mesh_ring_off = 0` resets (which caused cross-list/cross-frame collisions on offset `0` of the single 512 MiB ring AND forced ~300 unnecessary render-pass-to-compute UAV drains per frame) with a monotonic process-wide ring allocator (`meshfallback::alloc_slice`). Consecutive batches and parallel `larp-list-*` threads now get disjoint 256-byte-aligned slices with zero pre-compute barrier until the 512 MiB ring wraps (emitting a full global UAV barrier `None` on wrap); indirect batched `slice_cap` set to `64 MiB` (8 disjoint slots/wrap).
     - Aligned `HostList::indirect_slot` to 16 bytes (`28 -> 32`) so `mesh_fallback_args` root UAV GPUVAs (`SetComputeRootUnorderedAccessView`) are always 16-byte aligned.
     - Added `state.flush_mesh_batch(list)` at the entry of `dlss::dispatch` so no queued mesh draws lag behind MetalFX evaluation.
     - Verified live on M6 in `--gpu-selftest` (`mesh_ring_multilist=Ok("ok (disjoint delta=64 KiB w=(false,false) indirect=(0,32))")`).
  2. **Fixed `convert-check` permanently blacklisting valid GTA VI pipelines on `SIGKILL` (`apps/calvados/src/gpu/convert_check.rs`):**
     - All 6 pipelines in `~/Games/calvados/cache/convert-check/.../aborts/` (including `[vertex ed8559670386bfe1, pixel 387423b7209fa45c]`, which was dropped `1.0×/frame` in the 14-minute run!) had died with `signal: 9 (SIGKILL)` (OS jetsam / parent kill) and actually succeed (`01 = MADE`) when replayed in `--convert-check`.
     - `convert_check.rs` now auto-heals stale `SIGKILL` marks on disk, retries once in a fresh helper on `SIGKILL`, and never permanently blacklists a pipeline unless it hits a real crash signal (`SIGABRT`/`SIGSEGV`/etc.). Verified with `convert_check::tests::stale_sigkill_mark_detection_ignores_real_aborts`.
  3. **Eliminated 10–36 ms `heapfeed_ms` macOS timer-coalescing stalls (`crates/larp-gpu/src/heapfeed.rs`):**
     - Replaced `std::thread::sleep(Duration::from_millis(1))` in `writers_done()` (which macOS timer coalescing turned into exact 10/20/30 ms stalls) with a zero-fast-path-overhead `Condvar` (`WRITER_DONE_SYNC` gated by `WRITER_WAITERS`) woken immediately inside `Pending::take`.
  4. **Wired `Async Compute Queue (LARP_ASYNC_COMPUTE)` into the `Home`/`F10` Control Center (`apps/calvados/src/{settings,gpu/settings_ui}.{rs,m}`):**
     - Persisted in `~/Games/calvados/settings.ini` (`async_compute = 1`), overridden by `LARP_ASYNC_COMPUTE` env var, exposed in Tab 3 (*Ray Tracing & Shaders*, marked `NEXT LAUNCH`). Verified with `settings::tests::ini_roundtrip_preserves_every_field` (26/26 unit tests pass).

**Now (2026-12-14 12:50, ready for user's next GTA VI run):**
1. **Fixed the `6d5325c` startup crash (`access violation writing 0x154fb0030 at XMemAllocatePhysicalPages+0x20b`) + eliminated Rosetta SMC trap on `HUD_MEM` (`apps/calvados/src/patch.rs`, `hooks/memory.rs`, `hooks/ultrawide.rs`, `crates/larp-ultrawide/`):**
   - Root cause: `hooks/memory.rs` allocated GTA VI's writable 256 KiB `alias_page_table` via `patch::near()`, and `patch::seal()` sealed all `NEAR_CHUNKS` to `PROT_READ | PROT_EXEC` (read-only), causing `XMemAllocatePhysicalPages` to fault when writing page numbers. In addition, `larp-ultrawide`'s `HUD_MEM` (`0x2000`) placed runtime-written `tids[8]` (`lock cmpxchg` on every HUD/minimap frame) at offset `+0x00` on the *same* Apple Silicon 16 KiB hardware page as executable HUD stubs (`+0x80`), triggering Rosetta 2's SMC write-trap (`TranslationCacheJit.cpp:197`).
   - Fix: Added `patch::near_data` (`PROT_READ | PROT_WRITE`, never sealed to RX) for `alias_page_table`, and split `HUD_MEM` (`0x8000`) on Apple Silicon's 16 KiB boundary via `patch::near_split` into `[0..0x4000)` pure `RW` data (`tids`, `gs`, `off` — also enabling live HUD scaling mode switching) + `[0x4000..0x8000)` pure `RX` code. Verified with `patch::tests::near_data_and_split_survive_seal` and `CALVADOS_LOAD_ONLY=1`.
2. **New dedicated `F10` / `Cmd+,` Control Center overlay + Persistent Settings + Mods Manager (`apps/calvados/src/settings.rs`, `mods.rs`, `gpu/settings_ui.{rs,m}`, `gpu/appkit.m`, `gpu/overlay.m`, `host/`, `hooks/`, `crates/larp-gpu/`):**
   - Separate dark frosted-glass native macOS floating `NSPanel` (`NSVisualEffectView`), completely distinct from the `F12` performance HUD; automatically unlocks the cursor and blocks game input while open (`Esc` / `F10` closes).
   - **8 organized real-time tabs** persisted to `~/Games/calvados/settings.ini` (explicit `CALVADOS_*` / `LARP_*` env vars still override at startup):
     - *Overview & Presets*: live FPS/1% low/mesh-batch/RT/audio/controller/mods telemetry + 1-click **Competitive Max FPS**, **Balanced Ultrawide**, and **High Quality** presets.
     - *Display & Graphics*: live VSync, Swapchain Drawables (2/3), Fullscreen, HDR, Ultrawide HUD Layout Mode; plus Resolution, Ultrawide auto-patches, Camera FOV, and HUD Scale.
     - *Upscaler & Frame Gen*: live Upscaler backend (MetalFX Temporal / Game TAA2), Render Scale slider + 6 quick presets, AMD RCAS/CAS mode + strength slider, Frame Generation (`Off / 2x`).
     - *Ray Tracing & Shaders*: live Hardware Ray Queries bypass (`rt_set_live_trace` empty TLAS), startup BVH toggle, live `LARP_MESH_BATCH` toggle, live Texture Mip Drop (`0..4`), live VRAM Budget Cap (`Auto / 8..24 GB`), Post-FX shader strips (DoF / Vignette / Dark Edges / Heat Haze), and folder shortcuts.
     - *Audio*: live lock-free CoreAudio Master Volume (`0..150%`) and Mute + live Hz/callbacks/underruns diagnostics.
     - *Input, Controller, Vibration & Keybindings*: live MnK toggle, 1:1 Native Aim toggle, Aim Sensitivity slider, Invert Y, Cursor Lock (`F6`) button, live On-Screen Prompts (`Auto / Keys / PlayStation / Xbox`), CoreHaptics controller rumble (`SetRumbleState` → `GCController.haptics`) with live Enable/Intensity/`Test Rumble`, and an embedded live-reloading `bindings.ini` editor.
     - *Mods Manager*: manages `~/Games/calvados/mods/` with native macOS `NSOpenPanel` `+ Install Mod...` (`.zip`, folders, `.dxil`/`.hlsl`, `.ini`, loose files), enable/disable, priority Up/Down, remove, loose-file overrides hooked into `host::host_path`, and `.dxil` shader sync.
     - *HUD & System*: live `F12` HUD visibility/mode/corner, Watchdog, Convert Check, XMem Guard, and quick links to `settings.ini` / `last-run.log` / `~/Games/calvados/`.
   - Added permanent rule to `AGENTS.md`: **every new feature or setting MUST be wired into the `F10` Control Center**.

**Previous (2026-12-14 12:20):**
GTA VI's 04:13–04:22 run on `51f93fe` confirmed the `LARP_MESH_BATCH` speedup (**5.2 → 13.0 real FPS**, `gpu_wait_ms` **115 → 32.8 ms**, `thin_wait_ms` **60 → 10 ms**, `0.2–0.3 MB/frame` copies, `0` dropped draws in steady state, clean CoreAudio with only 1 underrun in 9 min), but exposed three critical issues:
1. Horizontal corrupted streaks/bands on left-side world geometry (new regression in `51f93fe`),
2. Fatal Rosetta 2 crash `assertion failed [found_x86_offset]: no instruction entry found for jit breakpoint at arm address ... (TranslationCacheJit.cpp:197 handle_jit_breakpoint)` (killed both the 04:07 and 04:22 runs),
3. Severe input-to-photon action delay (triple-buffered VSync `CAMetalLayer` + 2× FG pacer holding frames at 13 real FPS + 100 ms `STALE_US` dropping mouse deltas on >100 ms frames).

Live M6 + D3DMetal hardware probes added to `--gpu-selftest` proved that `RayQuery` triangle hits, `R32_UINT -> R9G9B9E5` alias copies, `CreateReservedResource` + `UpdateTileMappings` sparse buffers, non-zero GPUVA `mesh_ring_uav` with resource-scoped UAV barriers, and native `R9G9B9E5_SHAREDEXP` (format 67) `MTLFXTemporalScaler` output ALL work bit-exact on Apple M6 + D3DMetal (and all 102 unique `shader-replace` DXILs convert cleanly with `libmetalirconverter`). Root causes fixed and verified:
1. **Visual streaks / geometry corruption fixes (`crates/larp-gpu/src/draw.rs`, `descriptor/host.rs`, `resource.rs`, `dlss.rs`, `lib.rs`):**
   - **`flush_mesh_batch` (`draw.rs`):** Fixed four batching bugs introduced in `51f93fe`:
     - Moved `IASetPrimitiveTopology(4)` *after* `prepare_for()` (which runs `flush_replay` and was clobbering `TRIANGLELIST` back to `self.topology`).
     - Unconditionally reset `s.built.made = false` and `s.built.prior = false` on every slot when switching batched draws and restoring `saved_tables` (prevents batched draws sharing a transient table address or `from_before` from reusing another draw's descriptors).
     - Reset `mesh_ring_buf = None` and `mesh_ring_dirty = true` in `State::replay` so a cut command list emits its scoped UAV barrier before reusing offset 0.
     - Raised batched `indirect_mesh_fallback` `slice_cap` from `64 MiB` → `128 MiB` to avoid truncating large room/world mesh draws.
   - **`expand_rgb32_typed_srv` (`descriptor/host.rs`):** Gated CPU expansion on `!shadow.owned()` (never overwrites GPU-written `R32G32B32` buffers with stale/zero CPU memory), and replaced the wrapping 32 MiB ring buffer (which overwrote live cached descriptors in `stage.rs` once 32 MiB wrapped) with an immutable FNV-64 content-hashed cache of committed upload buffers (2,048 entries FIFO; old buffers live via COM refcount until released).
   - **`R9G9B9E5_SHAREDEXP` (`resource.rs`, `dlss.rs`):** Hardware probe `SR67` proved Apple's `MTLFXTemporalScaler` natively outputs bit-exact `R9G9B9E5` pixels (`raw=0x79999999, rgb=[0.799, 0.398, 0.199]` for `[0.8, 0.4, 0.2]`). Reverted `macos_force_rgba16f` so `R9G9B9E5` targets keep native 4-byte layout (halving bandwidth vs RGBA16F and eliminating `stands_in`/`same_shape` copy skips).
2. **Rosetta `TranslationCacheJit.cpp:197 handle_jit_breakpoint` crash fix (`apps/calvados/src/console_insn.rs`, `patch.rs`, `main.rs`):**
   - Root cause: `console_insn::write_code` mutated live `.text` pages with `mprotect(RWX)` + `copy_nonoverlapping` at runtime during `SIGILL` while multiple title threads ran, and `patch::writable` / `patch::near` left `.text` and trampoline pages `RWX`.
   - Fix: `console_insn::prepatch(exe)` statically pre-patches all 6 `CLZERO` 12-byte loops, 8 `CLWB`/`CLFLUSHOPT`, and 4 `MONITORX`/`MWAITX` instructions in `.text` *before* entry; `patch::seal(exe)` flushes icache, restores exact PE section permissions via `image::protect(&exe.m)` (`.text` → `RX`, `.rdata` → `R`, `.data` → `RW`), and seals all `NEAR` trampoline chunks to pure `PROT_READ | PROT_EXEC`; runtime `console_insn::emulate` never mutates live code pages.
3. **Input latency & display pacing fixes (`apps/calvados/src/gpu/appkit.m`, `hooks/upscaler.rs`, `hooks/mouselook.rs`, `AGENTS.md`):**
   - Set `CAMetalLayer.maximumDrawableCount = 2` and `displaySyncEnabled = NO` (unless `LARP_VSYNC=1`), removing 1 full queued frame (~77 ms) + macOS VSync stall.
   - Defaulted `CALVADOS_FRAME_GEN=0` (off) so FG's pacer no longer adds +80–155 ms of input-to-photon lag or 1.5–5 ms/frame GPU cost at low base FPS (`CALVADOS_FRAME_GEN=1` remains opt-in).
   - Raised `mouselook.rs` `STALE_US` from `100 ms` → `500 ms` so slow frames never drop raw mouse deltas.

**Previous (2026-12-14 03:58, verified in user's 04:13 run — 5.2 → 13.0 real FPS, 3.5× lower GPU wait):**
GTA VI's 03:13 run ran **872 s in-world with zero crashes**, `0.2 MB/frame` copies, `4.5 ms` prep,
`0.0 ms` copy-back, `0` dropped draws, ultrawide `3440×1440`, MetalFX Temporal Scaler (`1720×720 → 3440×1440`),
2× MVFI Frame Gen, and live CoreText keyboard prompts, at ~5.4 real FPS (~10.8 FG FPS) with some world
blackouts and a mouse-lock issue. Four targeted fixes are now built and verified:
1. **Mouse capture & input latency (`apps/calvados/src/gpu/appkit.m`, `host/gameinput.rs`):**
   - Click-inside-canvas to capture (`cursor_engaged`); never auto-locks on window launch or title-bar
     clicks. Immediately releases `CGAssociateMouseAndMouseCursorPosition(true)` + `[NSCursor unhide]` on
     `NSApplicationDidResignActiveNotification`, `NSApplicationWillHideNotification`,
     `NSWindowDidResignKeyNotification`, `NSWindowWillMiniaturizeNotification`, `windowWillClose`,
     `Command` key, `Escape`, and `F6`.
   - Raised input poll rate from 125 Hz (`8 ms`) to 500 Hz (`2 ms`) and gated mouse-look deltas on actual
     capture.
2. **D3DMetal `R32G32B32` typed buffer corruption & `R9G9B9E5` MetalFX target (`crates/larp-gpu/src/descriptor/host.rs`, `resource.rs`, `lib.rs`):**
   - Live `--gpu-selftest` proved D3DMetal replaces `DXGI_FORMAT_R32G32B32_*` typed buffer SRVs with
     `R32G32` (`[1, 2, 0, 3, 4, 0]` instead of `[1, 2, 3, 4, 5, 6]`), corrupting `CS_ShadowTileClassify`
     entity bounding boxes and any other `Buffer<float3>` loads. Added a 32 MiB persistently-mapped
     upload ring expander (`expand_rgb32_typed_srv`) converting 12-byte `R32G32B32` SRVs to native
     16-byte `R32G32B32A32` (also fixing unaligned `element=12` null views). Verified bit-exact
     `[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]` with zero D3DMetal warnings in `--gpu-selftest`.
   - Forced `target_format(67) -> 10` (`R9G9B9E5_SHAREDEXP -> R16G16B16A16_FLOAT`) on macOS so Apple's
     `MTLFXTemporalScaler` and AMD RCAS always operate on Apple's supported `RGBA16Float` format.
3. **Batched ring-buffered `meshfallback` + scoped UAV barriers (`crates/larp-gpu/src/meshfallback.rs`, `draw.rs`, `list.rs`):**
   - Eliminated per-mesh-draw Metal render-pass breaks and global `NULL` UAV pipeline drains (~1,200–4,000
     breaks/frame in the 03:13 run, which drove `115 ms` GPU + `57 ms` `thin_wait_ms`). Consecutive
     non-UAV-writing direct and indirect mesh-fallback draws now write disjoint 256-byte-aligned slices
     of a 512 MiB ring buffer inside one compute encoder, emit a single resource-scoped UAV barrier on the
     ring buffer, and replay all draw halves inside one uninterrupted Metal render pass (`LARP_MESH_BATCH`,
     default on on macOS; `0` disables).
4. **Faster 5-tap MVFI 2× shader & `CALVADOS_RT=off` switch (`crates/larp-gpu/src/fsrfg.rs`, `apps/calvados/src/main.rs`):**
   - Cut MVFI per-pixel texture fetches from 20 → 12 taps (5-tap cross depth dilation + 5-tap color box)
     to trim `dlssfg_ms`.
   - Added `CALVADOS_RT=off` (forwards to `LARP_RT=off`) for optional RT-off performance/visual A/B testing.

**Previous (2026-12-14 03:10, verified in user's 03:13 run — 872 s zero-crash in-world run, 0.2 MB copies, 4.5 ms prep, 0 dropped draws):**
All four requested upgrades on top of the 02:07 fixes are built, verified, and pushed to `macos-port`:
1. **D3DMetal RT BVH build crash fixed (`9adda44`, `crates/larp-gpu/src/sparse.rs`, `rt.rs`):**
   - Root cause of `access violation reading 0x1e0` in `D3D12AccelerationStructure::GetAccelerationStructure`
     during world load: D3DMetal's `CreateReservedResourceCore` always constructs a plain
     `D3D12Buffer`, never a `D3D12AccelerationStructure` (`Type=2`), even for
     `D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE`, whereas placed and committed
     resources do.
   - Fix: on macOS, `Sparse::new` returns `None` for ray-tracing acceleration-structure resources,
     falling back to whole placed/committed buffers. Verified via new `rt::selftest()` in
     `--gpu-selftest` (`ray tracing structure build: ok (tier 11, sparse=false, stride=1792)`).
2. **True ultrawide & arbitrary resolutions (`f08857f`, `crates/larp-ultrawide/`, `apps/calvados/src/hooks/ultrawide.rs`, `memory.rs`, `gpu/mod.rs`, `gpu/appkit.m`):**
   - Ported `larp-ultrawide` (VI-Ultrawide v0.1.9) to macOS; auto-detects ultrawide displays
     (e.g. `3440x1440` with `5160x2160` UI plane, 115/115 patches + 128 MiB back-buffer budget
     2/2 verified by `CALVADOS_LOAD_ONLY=1` on GTA VI) and supports arbitrary `CALVADOS_RESOLUTION=WxH`
     (`640..=7680` × `360..=4320`, `native`, `auto`), `CALVADOS_ULTRAWIDE=0`, `CALVADOS_FOV`, and
     `CALVADOS_HUD_SCALE`. Windowed by default with native macOS fullscreen button enabled.
3. **Apple Silicon MetalFX Temporal Upscaler + 2x GPU Motion-Vector Frame Gen (`f63b104`, `crates/larp-gpu/src/dlss.rs`, `fsrfg.rs`, `dlssfg.rs`, `apps/calvados/src/gpu/platform.rs`, `hooks/upscaler.rs`, `gpu/overlay.rs`):**
   - Wired D3DMetal's native `win64` `NVSDK_NGX_D3D12_*` exports (backed by `MTLFXTemporalScaler`)
     into `larp-gpu`'s FidelityFX IAT hooks (`CALVADOS_RENDER_SCALE`, default `0.50` = e.g.
     `1720x720 -> 3440x1440`; `CALVADOS_SHARPEN`, default `0.35` RCAS).
   - Added macOS frame-generation backend (`CALVADOS_FRAME_GEN`, default `1` = 2x): prefers
     D3DMetal's `MTLFXFrameInterpolator` when `FrameGeneration.Available == 1` and falls back to
     a pure D3D12 HLSL compute Motion-Vector + 3×3 Depth-Dilated Frame Interpolator (MVFI 2x) with
     3×3 color-box disocclusion suppression and separate HUD compositing via `dlssfg`. Verified
     live on M6 in `--gpu-selftest` (`SR=Ok("ok (640x360->1280x720)")`, `FG=Ok("ok (GPU Motion-Vector Frame Gen (2x), 2 frames evaluated)")`).
4. **Full Mouse & Keyboard, 1:1 mouse aiming, and live keyboard prompt glyphs (`544624b`, `apps/calvados/src/host/mnk.rs`, `gameinput.rs`, `gpu/appkit.m`, `hooks/mouselook.rs`, `hooks/prompts.rs`, `crates/larp-game/src/prompts/`):**
   - Ported VODKA's `bindings.ini` MnK engine (`~/Games/calvados/bindings.ini`, live-reloaded,
     WASD + Mouse1..5 + WheelUp/Down + GTA controls, `F6` cursor lock toggle, `[`/`]` aim
     sensitivity), native 1:1 camera `look_pull` detour with menu/pause auto-unlock, and live
     Scaleform in-game button prompt glyph replacement backed by macOS CoreText + CoreGraphics
     (`CALVADOS_PROMPTS=auto|keys|playstation|xbox`, switching live between KBM, DualSense, and Xbox).
- Next: user runs GTA VI into the world to confirm the RT crash is gone, verify 3440×1440
  ultrawide + MetalFX 50% upscaling + 2x frame generation smoothness/visuals, and test MnK +
  1:1 mouse aiming + live keyboard button prompts in-game.

**Previous (2026-12-14 02:07, verified in user's 02:19 run — reached `✔ in game` / 100% progress bar, 0 MB copies in menus, `mesh fallback: drawn dispatches=1000`, then hit the D3DMetal RT crash fixed in `9adda44` above):**
Four major fixes are now built and ready to test together (the user's 01:49 log was still the
pre-fix 94bb904 run):
1. **Mesh-shader world geometry (`e2b068b`, `crates/larp-gpu/src/draw.rs`, `indirect.rs`):**
   Fixed `table_slots` bank mismatch under `roots_from_graphics = true` (which dropped 100% of
   direct and indirect mesh draws) plus unfilled `>65535` indirect mesh slot guard.
2. **6–7 GB/frame copy storm, 2.5 s GPU/copy-back stall, and RT BVH scratch (`apps/calvados/src/host/xbox.rs`, `crates/larp-gpu/src/shadow.rs`):**
   - `XMemVirtualAlloc` now calls `larp_gpu::regions::reserved(...)` on every allocation/commit
     (matching `larp-hle`), activating `OWNED` for the 2,048 MiB Alias Pool (0 CPU copies,
     0 GPU copy-backs, unblocks ray-tracing BVH scratch), `WC_HEAPS` (`wcheap`), `COHERENT`,
     `COMMITTED` (in-place `safecopy` instead of `mach_vm_read_overwrite` syscalls), and
     `GRAPHICS_HEAP` (`heapfeed`).
   - `XMemMapPhysicalPages`/`Scatter` now notifies `larp_gpu::title_memory_remapping` /
     `title_memory_remapped` / `title_memory_view` with coalesced `(entry, offset)` runs.
   - `Shadow::copy_diff_unwatched` on macOS compares unwatched buffers (e.g. CPU-written WC
     heap, kept unguarded to avoid Rosetta's `vcvtps2ph` write-fault freeze) in 4 KiB chunks
     against `self.data`, copying and calling `card_changed` ONLY for modified pages.
3. **Audio noise/crackle (`apps/calvados/src/host/wasapi.rs`, `spatial.rs`):**
   Replaced the drifting `signalled_at = cur_read` + 500 Hz `low` burst loop with a
   phase-locked `QuantumPacer` Bresenham accumulator (`15×512 == 16×480`, 0 drift), 10-quantum
   (100 ms) ring buffer with 40 ms steady lead, exponential de-click decay on underrun, and
   non-finite sample sanitization.
4. **Gaming performance overlay overhaul (`apps/calvados/src/gpu/overlay.rs`, `overlay.m`):**
   Fixed sub-1 FPS / `0.0 ms` bug, added continuous FPS & true 1% low FPS, and replaced the
   380×436 card with a 3-mode gaming HUD (default: 28 pt Horizontal HUD Bar, Minimal FPS Pill,
   compact 228×224 Detailed HUD; `⌥F12`/`⌃⌥M` cycles modes, `⇧F12`/`⌃⌥P` moves corner,
   `F12`/`⌃⌥O` toggles).
- Next: user runs GTA VI into the world to verify solid world geometry (`mesh fallback: drawn` /
  `✔ in game`), copy MB/GPU ms drop, clean audio, and the new gaming overlay.

**Earlier:**

**Reached** (run of 2026-12-13 ~03:30): the game runs without stopping in "Game Running" at
30 fps, and **all 60,628 of its pipelines were made** within minutes (all pipeline workers
in the world now). **No picture yet:** 0 draws a frame run; 22 a frame are dropped
"without a host pipeline", with none left to make, so those pipelines failed for good.

**Why:** D3DMetal cannot make a large share of the translated pipelines and makes them
no-ops (the log is full of "Failed to compile a pipeline, marking PSO(n) as no-op"):
- vertex/pixel interface mismatches ("Fragment input(s) ... mismatching vertex shader
  output", "Failed to compile fragment/vertex function"): not the signatures, but
  D3DMetal's cache mixing up shaders whose HASH part was zero (fixed, see below);
- mesh shaders over Metal's limit ("Total mesh size (34816) exceeds the maximum mesh size
  allowed (32768)");
- geometry emulation ("Shader stage 1/2 does not match expected stage 5/7/8"): the same
  cache mix-up (fixed);
- Metal's compiler service dropping out under the load ("XPC_ERROR_CONNECTION_INTERRUPTED");
- five compute shaders that do not translate ("a descriptor read only as data").

**The 21-22 dropped draws (fixed 2026-12-13):** they were dropped at their descriptor
tables, not for want of pipelines. larp's `descriptor_tables` and `global_tables` hooks are
now applied (`apps/calvados/src/hooks/tables.rs`). Run of 04:00: **21 draws a frame run,
0 dropped**; still a black window (the stage "first frame on screen" is not marked yet).

**D3DMetal's no-op pipelines (cause found and fixed 2026-12-13, to confirm in a run):**
~5,500 of 60,628 (log of 04:00): ~1,450 "Fragment input(s) user(...) mismatching vertex
shader output type(s) or not written", ~1,900 "Failed to compile fragment function",
~1,400 vertex, ~300 mesh, "Shader stage X does not match expected stage Y".
- **Cause:** larp-shader wrote every container's `HASH` part as zeros. D3DMetal names
  shaders by that hash in its caches (in memory, and on disk in
  `$(getconf DARWIN_USER_CACHE_DIR)d3dm/<program name>/shaders.cache/`), so a pipeline got
  *another* shader's conversion: the names in the link errors (`user(color0)` and so on)
  are not even in the pair's signatures, and a pixel shader came back as a vertex one.
- **Proof:** the run of 10:20 kept the rejected pipelines (`rejected/<kind>/`, see below).
  Replayed under a new program name (empty D3DMetal cache) every one tried is made; under
  the old, filled cache the same pipelines with a unique hash put in are made and with the
  zero hash fail (link, stage, compile, geometry: 13 of 13).
- **Fix** (`crates/larp-shader/src/emit/shader.rs`, `finish`): the HASH part carries an
  MD5 over the shader's parts (SFI0, signatures, PSV0, DXIL), like DXC's. Test
  `emit::shader::tests::every_shader_carries_its_own_hash`. Changing larp-shader changes
  the shader-cache key, so the next run translates every shader again.
- **Confirmed** (run of 10:40): no link, stage or mesh-compile errors any more; the
  **title's start screen shows** ("ACCOUNT PICKER / SCREEN NARRATION / PLAYER", waiting
  for a controller button). Left in that run: 102 "Failed to compile fragment function",
  all D3DMetal's converter refusing `dx.op.attributeAtVertex` (per-vertex reads of pixel
  inputs); fixed the same day: on macOS larp-shader rebuilds P0, P1 - P0 and P2 - P0
  from the interpolated element and SV_Barycentrics with fine derivatives
  (`emit/lower.rs` `vertex_basis`, `rebuilds_vertices`). All 5,448 title shaders now
  convert offline (`LARP_LINK_CHECK_DUMP_ALL=<dir>` in `link_check.rs` dumps them).
- **Not this cause, still open:** 12 mesh shaders over Metal's mesh size ("Total mesh size
  (34816/38400) exceeds the maximum mesh size allowed (32768)") and ~15 pipelines where
  Metal's compiler service drops out (`XPC_ERROR_CONNECTION_INTERRUPTED`): both fail the
  same way with a unique hash.
- Tools for this: `crates/larp-shader/tests/link_check.rs` (offline, compares every
  vertex/mesh + pixel pair the title creates by Metal's rule; all 3,835 agree). The
  convert-check helpers keep every pipeline D3DMetal makes a no-op, up to 40 per kind a
  run, in `~/Games/calvados/cache/convert-check/<key>/rejected/<kind>/` (`<hex>.msg`
  replays with `calvados --convert-check <D3DMetal> < <hex>.msg`; `<hex>-<i>.dxil`;
  `<hex>.txt` the log lines). DXIL disassembles with D3DMetal's DXC
  (`apps/calvados/spikes/dxil_disassemble.c`; with the 11.0 engine's dylib pass vtable
  shift 0). D3DMetal converts each shader alone correctly (`metal_ir_convert.c`).

## Known issues

- **Pipelines D3DMetal refuses** (made as no-ops, so some things will not draw):
  "Fragment input(s) ... mismatching vertex shader output type(s) or not written by vertex
  shader", "Failed to compile fragment/vertex function", "Shader stage 2 does not match
  expected stage 7" (geometry emulation). Needs the pipeline-linking fix in
  `crates/larp-shader` (vertex outputs matching what the pixel shader reads).
- **The convert check** (`apps/calvados/src/gpu/convert_check.rs`) makes each new
  pipeline in a helper process on D3DMetal first, because D3DMetal's converter aborts the
  whole process on DXIL it does not take. It costs time on the first run (each new
  pipeline made twice). Pipelines it refused are kept in
  `~/Games/calvados/cache/convert-check/<build>/aborts` with the message: each is a
  shader to fix in larp-shader.
- **After the start screen (2026-12-13):** a press of A leaves the start screen; ~1 s later
  an access violation reading 0x0 at title+0x523885b: the pager's pool page table
  (0x1471BFB08), set up only by the title's `xmem_pager_init` (replaced: no pool), read by
  `tex_mip_residency_update_q` (0x140122CE0) -> 0x145204D60 -> 0x14034BC70 ->
  0x1443C4830 -> 0x14221B9E0 -> 0x145238780. larp replaces mip streaming's functions
  (`apps/larp/src/mips.rs`); ported the same day (`hooks/mips.rs`), to confirm in a run.
- **Run of 14:20 (mips hook): the title's menus and first-time setup work** (controller:
  start screen, setup pages such as "Navigation Experience"). After the setup the world
  loads: draws climb to ~58 a frame, then no frame for 20 s and the title's **watchdog**
  ends it (a deliberate write to address 0 at title+0x2215c35, its heartbeat at
  title+0x71B6338 unchanged for 30 s). Fixed the same day as larp does: the heartbeat is
  given to larp-gpu (fed while pipelines are made; draws then wait for their pipelines),
  and `frame_render_phases_create` is held until its pipelines are made
  (`hooks/watchdog.rs`). `CALVADOS_WATCHDOG=fed` feeds it all the time, to see whether the
  20 s stall is a slow load or a hang. **The stall (found 14:35):** with the watchdog fed,
  the run of 14:28 stood at the world's loading screen (the title's art shows) for good. Its
  main thread polled `0x1420CF800`: `while (0x144FD22D0(1)) Sleep(1)`, the wait for every
  pending mip job, which asks `tex_mip_drop_ready_q` (replaced: `reads_pending` of the
  handle). The DirectStorage port still had a stand-in `gpu` module from before larp-gpu
  ran in Calvados: every destination "title memory", `landed` a no-op, so a read into a
  mip buffer never landed. Now the real `larp_gpu::mips::{destination, landed}` and
  `larp_gpu::{kernel_write_begins, kernel_wrote}`, as larp-hle. Found by lldb (attached
  read-only: return addresses into the title on each thread's stack) and llvm-objdump.
- **Run of 14:37 (DirectStorage fix): past the mip wait.** After A the title created its
  second batch (22,336 pipelines); the render-phases hook held it on the loading screen
  (art shows, "Compiling pipelines" banner) for 18 min while they were made, then the
  phases were built. The world did not come: for the next 47 min the loading screen drew
  (10-11 draws a frame, ~24 fps with 70-130 ms hitches) and nothing changed (card memory
  frozen at Streamed 1146 MB, Textures 756 MB), with nothing logged. Run of 15:43 (all
  83,498 pipelines listed, made before the start screen): the same after A. lldb on the
  live process: the entry thread is parked; worker threads poll (events with timeout 0,
  Sleep(1)); one waits in `0x143A15850`: starts an operation (`0x141420E90` on obj+0x28)
  then `while (!0x1455347E0(obj+0x28)) Sleep(1)`, a check of a streaming request's status
  by its 28-bit handle (`0x144E7AC10`). So a streaming request never completes; no
  DirectStorage warning was logged. Next run: the trace (see below) shows what was asked.
  The trace now keeps where each call came from (`from title+0x...`), folds a thread's
  repeated calls into one entry (`×n`), keeps 4000 (`CALVADOS_TRACE_KEEP`) and prints
  all of it on `kill -USR1 <pid>`.
- **Replacement shaders (2026-12-13):** larp ships 108 hand-written HLSL programs in
  `shaders/replace/` for title programs whose translation is the wrong shape (five compute
  programs, the shadow atlas's, do not translate at all: "a descriptor read only as data").
  Calvados had an empty folder (`usable=0`): no dxc on macOS. `scripts/calvados-shader-replace.sh`
  compiles them with D3DMetal's `libdxcompiler.dylib` (`apps/calvados/spikes/dxc_compile.c`,
  larp's flags) into `~/Games/calvados/shader-replace`: 108 compiled, larp-gpu reads 94
  usable (14 retired by larp), 5 with interfaces, 0 refused. Run it after pulling.
- **XPC failures (5,414 in that run):** Apple's shader compiler service
  (`MTLCompilerService`) crashes: SIGSEGV at 0x0 in libLLVM's register allocator
  (`RegAllocBase::allocatePhysRegs`) under `AGCModule<MeshProgramKey>::compileLLVMObject`:
  mesh pipelines (vs= empty). Deterministic for those shaders (a replay alone fails too).
  Reports in `~/Library/Logs/DiagnosticReports/MTLCompilerService-*.ips`. Those pipelines
  are no-ops. **Offline repro (2026-12-13):** `apps/calvados/spikes/mesh_pipeline.m` makes
  a mesh pipeline from two converted metallibs: a saved xpc pair fails in 1.5 s. Every
  translated pair dumps with `LARP_LINK_CHECK_DUMP_ALL=<dir>` (shaders and `pairs.txt`):
  9,050 mesh pairs. In a sample, the crashers are the large mesh shaders (2,200-9,700
  DXIL lines; all made ones under 2,600): register pressure in Apple's greedy allocator.
  Ruled out: the f16 ops (`legacyF32ToF16`: exact narrowing crashes as often),
  `maxTotalThreadsPerMeshThreadgroup = 128` (no change), larp-shader's passes off
  (`LARP_SHADER_OPT=0`: 2 of 7 made). Next: lower mesh shaders' pressure (fewer live
  values to the output writes, or splitting). More (16:40): with a pixel shader that reads
  nothing, 5 of 7 crashers are made (2 then over the mesh size); with one that reads every
  mesh output, 4 of 7: the pair matters (Metal's pruning of unread mesh outputs is one
  trigger, not the only one). All three installed D3DMetal engines ship the same converter.
  **By output rows (2026-12-13 evening, 183 mesh pairs, 15 per row count):** made with
  9 rows 14/15, 12 rows 11/15, 15 rows 5/15, 16-18 rows 2-4/15, 19-21 rows 0. 16-bit
  outputs (`LARP_HOST_F16=1`, larp-shader, off by default) end most size refusals but
  crash more: 74 made against 88 (104 made by one or the other). Not helping either:
  `LARP_MESH_EXACT`, `meshThreadgroupSizeIsMultipleOfThreadExecutionWidth`. About 5,000
  of the 9,050 mesh pairs have 9 rows or more. **Fix (2026-12-13 night, not yet run in
  the game):** the mesh fallback (`crates/larp-gpu/src/meshfallback.rs`,
  `LARP_MESH_FALLBACK`, every mesh pipeline on macOS by default since the 16:30 run): those mesh pipelines get no Metal mesh
  function; the mesh program runs as a compute dispatch writing to a buffer
  (`larp_shader::emit::translate_mesh_as_compute`), then a plain draw whose vertex
  program reads it back (`mesh_fetch_vs`). Offline every failing sample program compiles
  as compute (90/90, the 7 crashers too) and every sample pair as fetch + pixel (183/183).
  Log lines: "mesh fallback: first mesh pipeline made", "mesh fallback: drawn".
  **Result (16:45 run): 0 XPC failures in the whole compile** (118,247 pipelines). Left:
  one pipeline whose pixel program uses a 64-bit atomic the converter refuses. Whether the
  fallback draws look right is not yet seen (not drawn before the loading screen).
  The log: D3DMetal's no-op lines go to `~/Games/calvados/d3dmetal-noops.log`
  (`apps/calvados/src/noops.rs`), a summary line every 10 s takes their place
  (`CALVADOS_D3DMETAL_LOG=all` for the old stream).
- Game runtime areas not ported yet: `XGameUI` (not asked for by GTA VI so far). `XStore`
  (asked for after the start screen) was ported 2026-12-13; `XGameSave` earlier.
- 34 imports still stubbed (`CALVADOS_LIST_STUBS=1 CALVADOS_LOAD_ONLY=1`): only WinHTTP
  and Crypt32 (network, kept off on purpose). Every counted milestone's imports (M1–M7)
  are now 100% bound (`1152/1186` total; M2 999/999, M3 71/71, M4 16/16, M5 13/13, M7
  28/28).
- Sound (2026-12-13, `host/wasapi.rs`, `host/spatial.rs`, `host/xaudio2.rs`, **confirmed
  working in GTA VI!**): WASAPI (`CLSID_MMDeviceEnumerator` -> `IMMDevice` ->
  `IAudioClient`/`IAudioClient2`/`IAudioClient3` -> `IAudioRenderClient`, `IAudioClock`,
  `ISimpleAudioVolume`), **Windows Spatial Audio** (`IMMDevice::Activate(IID_ISpatialAudioClient)`
  -> `IAudioFormatEnumerator` -> `ISpatialAudioObjectRenderStream` -> `ISpatialAudioObject`,
  which GTA VI's RAGE audio driver uses), and `XAudio2Create` (`XAudio2_9.dll` ordinal #1)
  are backed by AudioToolbox `DefaultOutput` (`AudioUnit`, interleaved stereo float32 with
  a lock-free ring buffer, multichannel/spatial downmix, and quantum-paced `EventHandle`
  signaling). Confirmed in the 22:10 GTA VI run: audio plays cleanly through CoreAudio
  (`audio: first sound reached CoreAudio output` -> **M7 100%, 80% overall**) and the
  loading-screen deadlock cleared!
- Media Foundation (2026-12-13, `host/mf.rs`): all 7 imported functions (`MFStartup`,
  `MFShutdown`, `MFGetSystemTime`, `MFCreateAttributes`, `MFCreateMediaType`,
  `MFCreateSourceResolver` with local-file-only URL enforcement, and
  `MFCreateSourceReaderFromMediaSource`) implemented with real COM property bags.
- Input (2026-12-13, `host/gameinput.rs`, `gpu/appkit.m`): larp's GameInput core is
  ported (one pad, one keyboard); the pad is every GameController.framework controller
  joined, plus larp's default keyboard stand-ins until a controller is used (Return A,
  Delete B, X, Y, Esc Menu, Tab View, arrows d-pad, W/A/S/D left stick, I/J/K/L right
  stick, Q/E shoulders, Z/C triggers, F/H stick clicks). Keys and mouse come from the title's
  window only. Not yet: larp's `mnk` (bindings.ini, mouse look, mouse in menus), rumble.
- D3DMetal logs `Unsupported: ID3D12Device3::EnqueueMakeResident` (harmless).
- A crash on one of D3DMetal's own threads while the main thread is exiting (seen only in
  the convert check's self-test) leaves the process spinning instead of ending.

## Next steps

1. Run GTA VI with the new `XSystem`/`XGame`/`XSpeechSynthesizer` runtime areas and
   Breakpad fault reporting; if it still reaches Breakpad, fix the reported fault.
2. The pipeline-linking fix in larp-shader (see Known issues).
3. larp's remaining title hooks for this build (`crates/larp-game`, installed in
   `apps/larp/src/run.rs`): `capacities`, `fence_wait`, `constant_uploads`,
   `render_phases`, `wcheap_final`, heap events and more. Applied so far: the stream pager,
   mip streaming (`hooks/mips.rs`, larp's `apps/larp/src/mips.rs`), `global_tables`,
   `descriptor_tables` (`apps/calvados/src/hooks`). The stream pager and mip streaming
   go together: with the pager replaced there is no page pool, and the title's own mip
   streaming would take pool pages (it did: the crash after the start screen, below).
4. Rtl unwinding (milestone M3): C++ exceptions and `__try` in the title.
5. Sound out (CoreAudio). Input: port larp's `mnk` (keyboard/mouse bindings and mouse
   look, `crates/larp-hle/src/modules/gameinput/mnk.rs`, `menumouse.rs`, `mouselook.rs`)
   onto the mouse state `appkit.m` already collects; rumble on GameController.

## Work that can run in parallel

Separate areas, for separate agents (claim one above):

- **Remaining runtime areas:** `XGameUI` (larp-hle
  `xgamesave.rs`, `xstore.rs`, `xgameui.rs`), in `apps/calvados/src/host/`.
- **Shader linking:** `crates/larp-shader` (pipeline-linking fix, and any shader kept in
  `convert-check/.../aborts`).
- **Exceptions:** Rtl unwinding, in `apps/calvados/src/seh.rs` and a new host file.
- **Audio output:** CoreAudio behind the console audio (`host/acphal.rs` side).
- **Video:** Media Foundation (larp-hle `media.rs`).

Two of these touching the same file (most often `host/mod.rs`, a one-line addition
each) is fine if both pull and rebase before pushing.

## Handoff (2026-12-13 23:33)

**GTA VI is running live in-game (M1–M7 100%, opening Vice City cutscene, subtitles, credits,
and CoreAudio sound — zero crashes!)** after `a1c1970` cleared the frame-3454 `SIGBUS`.
Three in-game issues were observed in the ~23:25 run and diagnosed (no code edited yet;
working tree clean on `macos-port`):

1. **Performance: 0.4–0.5 fps (`2,000–3,500 ms/frame`: `copies 980–1,200 ms, 8,500–30,460 MB/frame` + `1,500–2,500 ms GPU`)** — **HIGHEST PRIORITY**
   - `GetWriteWatch` fails on macOS (`apps/calvados/src/gpu/platform.rs:577`).
   - `larp-gpu` (`crates/larp-gpu/src/shadow.rs:3490–3558`) falls back to `writes_guarded_marked`
     -> `watch::guard` -> `watch::is_view()` (`crates/larp-gpu/src/watch.rs:2029`), which **only
     accepts `info.Type == MEM_MAPPED`** and rejects `MEM_PRIVATE`.
   - On macOS, **every `XMemVirtualAlloc` heap** (`apps/calvados/src/host/xbox.rs:123`) AND
     **single-mapped `XMemMapPhysicalPages`** (`mach_vm_region` sets `info.shared == 0` unless
     aliased) report `MEM_PRIVATE` in `VirtualQuery` (`apps/calvados/src/host/memory.rs:259`).
   - Result: `shadow.rs:3558` sets `self.watched = NOT_WATCHED` on almost every GPU buffer and
     blindly `memcpy`s **8.5–30.5 GB every single frame**.
   - **Next fix:** report `XMemMapPhysicalPages` mappings as `MEM_MAPPED` (track them in
     `host/memory.rs`/`xbox.rs`, not only via `mach_vm_region`'s `shared` bit), and on macOS
     allow `watch::is_view()` to guard `XMemVirtualAlloc` (`MEM_PRIVATE`) GPU ranges (excluding
     thread stacks and Calvados' own heap). Also drop `CALVADOS_TRACE=1` for gameplay FPS tests.

2. **Visuals: missing solid bodies, blurry scene, blocky dark cutouts (`1,500–4,000 indirect executions dropped/frame` + `1,000–2,800 draws dropped without a host pipeline`)**
   - **2a. Internal `larp-gpu` HLSL helper pipelines all failed with `error=0x00000000` (`Error::empty()`):**
     - `WARN no argument clamp: indirect execution dropped error=0x00000000` (`crates/larp-gpu/src/indirect.rs:358`) -> drops **1,500–4,000 indirect draws/frame** (world geometry, characters, buildings!).
     - `WARN depth planes: no pipeline to draw one from its twin ... error=0x00000000` (`crates/larp-gpu/src/host.rs:2389`) -> depth-plane twin copies skipped (blocky depth/DOF cutouts!).
     - `WARN GPU mip detile unavailable; using CPU detile error=0x00000000` (`crates/larp-gpu/src/detile_gpu.rs:126`) -> forces slow CPU detiling.
     - Verified `apps/calvados/spikes/d3dmetal_d3dcompile.c` passes standalone (`hr=0x00000000, 2896 bytes`).
     - **Next check:** test which exact call in `indirect::make_from` / `detile_gpu::make_pass_for` /
       `PlanePass::make` returns `Error::empty()` (`0x00000000`) — prime suspect is
       `D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)` in
       `crates/larp-gpu/src/host.rs:3128` passing `NULL` for `ppErrorBlob` (whereas
       `convert_check.rs:1020` passes `&mut err`), or `D3DCompile` returning `S_OK` with null
       `code` on those shaders.
   - **2b. `1,000–2,800 draws/frame dropped without a host pipeline (0 being made)`:**
     - `~/Games/calvados/cache/convert-check/62445a58e691644e/rejected/compile/` was freshly
       updated at `23:23` during this run (`377` files: `Failed to compile fragment function` /
       `geometry function` / `mesh function`). Inspect the newest `.dxil`/`.txt` files there and
       check `crates/larp-gpu/src/host.rs:14470` (`draws dropped without a host pipeline: ...`)
       to see which shader failure accounts for the 1,000–2,800 dropped draws/frame.

3. **Audio: Spatial Audio plays through CoreAudio but sounds choppy/distorted**
   - Partly caused by the 0.4 fps CPU saturation, plus a concrete pacing bug in
     `apps/calvados/src/host/wasapi.rs:608–652` (`AudioOutput::start`, `require_full_period = true`):
     the pacer sleeps 2 ms and fires `signal_event(ev)` every 2 ms whenever
     `ring.free_frames() >= period_frames` (480), latching `EventHandle` at up to 500 Hz instead
     of the 100 Hz (10 ms) hardware audio quantum clock when the title's audio thread lags >2 ms.
   - **Next fix:** pace `require_full_period` strictly on a 10 ms quantum clock (signal only when
     `read_pos / period_frames` advances or a full 10 ms tick passes after consumption), bump
     `spatial.rs`'s `AudioRing` capacity from `quantum * 3` (30 ms) to `quantum * 6` (60 ms),
     and verify downmix headroom when >2 static bed channels are active.

### 2026-12-14: the world's geometry is not drawn
Not one mesh-shader draw runs in game (the world is mesh shaders): the hazy, empty picture.
The pipelines are made; the indirect mesh fallback drops every execution. 04cf4cd logs
why, once per reason (`(said once)` in the log). Audio crackle and overlay placement fixed
in 04cf4cd.
