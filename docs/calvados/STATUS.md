# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-13 (later), by Claude Code.

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|
| | | | |

## Where GTA VI stands

**Reached** (run of 2026-12-13 03:23, minutes long, still running when read): the game no
longer stops. It is in its "Game Running" state presenting at a steady 30 fps. The convert
check refused **no** pipeline (the no-64-bit-multiply fix holds). The soft assert at
title+0x4dcbc9d fires about 7 times a second and is stepped over (2000+ times, no harm
seen). **No picture yet:** about 60,000 pipelines are queued (the title makes them at its
start) and they came at about 3 a second; 21 draws a frame wait for theirs.

**Why so slow:** larp-gpu lets only (cores / 6) = 2 of its 8 pipeline workers run while the
title is "in the world" (to spare gameplay stutter); the guard's helpers were nearly idle.
**Changed for the next run (2026-12-13):** Calvados sets `LARP_IN_WORLD_PIPELINE_WORKERS`
to the core count unless set. Also, this run saved the title's pipeline list
(`~/Games/calvados/cache/pipelines/created-pipelines.bin`, 38 MB), so the next start queues
them from the beginning (the folder is now made up front: the first save of the run failed
before larp-gpu made it).

**Open:**
- The soft assert: a buffer append that does not fit (data +8, capacity +0x10, used
  +0x18; 16-byte padding records `0x1000007 | pad << 22`). A guess to check: the title's
  telemetry cache (`T:\telemetrycache.dat` is 2 MiB), never drained with the network off.
- Five compute shaders do not translate: "a descriptor read only as data is not
  supported" (larp-shader; 07c93bfb77fecebb, 96ccb14ef981fd85, 0e64f14fae060d04,
  002e93a6cc2aa355, dbdbf36298727135).
- D3DMetal refuses some pipelines as no-ops: "Shader stage 1/2 does not match expected stage
  7/8" (geometry emulation), and the vertex/fragment linking mismatches below.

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
- Later game runtime areas not ported yet (none asked for by GTA VI so far): `XGameSave`,
  `XStore`, `XGameUI`.
- 66 imports still stubbed (`CALVADOS_LIST_STUBS=1 CALVADOS_LOAD_ONLY=1`): Rtl unwinding
  (`RtlVirtualUnwind`, `RtlLookupFunctionEntry`, `RtlCaptureContext`, `RtlUnwindEx`),
  Media Foundation (7, video), WinHTTP and Crypt32 (network, kept off on purpose),
  `XAudio2Create`.
- No sound reaches the speakers (the console's audio pipeline runs; no CoreAudio output
  yet). No input yet.
- D3DMetal logs `Unsupported: ID3D12Device3::EnqueueMakeResident` (harmless).
- A crash on one of D3DMetal's own threads while the main thread is exiting (seen only in
  the convert check's self-test) leaves the process spinning instead of ending.

## Next steps

1. Run GTA VI with the new `XSystem`/`XGame`/`XSpeechSynthesizer` runtime areas and
   Breakpad fault reporting; if it still reaches Breakpad, fix the reported fault.
2. The pipeline-linking fix in larp-shader (see Known issues).
3. larp's remaining title hooks for this build (`crates/larp-game`): `capacities`,
   `descriptor_tables`, `global_tables`, `fence_wait`, `constant_uploads`; only the
   stream pager is applied (`apps/calvados/src/hooks`).
4. Rtl unwinding (milestone M3): C++ exceptions and `__try` in the title.
5. Sound out (CoreAudio) and input (GameInput on macOS's GameController).

## Work that can run in parallel

Separate areas, for separate agents (claim one above):

- **Remaining runtime areas:** `XGameSave`, `XStore`, `XGameUI` (larp-hle
  `xgamesave.rs`, `xstore.rs`, `xgameui.rs`), in `apps/calvados/src/host/`.
- **Shader linking:** `crates/larp-shader` (pipeline-linking fix, and any shader kept in
  `convert-check/.../aborts`).
- **Exceptions:** Rtl unwinding, in `apps/calvados/src/seh.rs` and a new host file.
- **Audio output:** CoreAudio behind the console audio (`host/acphal.rs` side).
- **Video:** Media Foundation (larp-hle `media.rs`).

Two of these touching the same file (most often `host/mod.rs`, a one-line addition
each) is fine if both pull and rebase before pushing.
