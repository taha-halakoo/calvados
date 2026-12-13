# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-13 (later), by Claude Code.

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|
| | | | |

## Where GTA VI stands

**Reached** (run of 2026-12-13 03:04, about 20 s in): the game reaches its "Game Running"
state and presents frames, at a steady 30 fps once warm (1 draw a frame so far; tens of
thousands of pipelines still being made, the first run checking each). The convert check
caught the pipeline D3DMetal aborts on and refused it; the game went on. **No picture of
the game yet** (most draws wait for their pipelines).

**The stop of that run:** a soft assert in the game (`int3` at title+0x4dcbc9d, with the
code going on after it), on its main thread, went to its crash reporter (Breakpad), which
ended the game. The asserting function appends a block of data to a buffer (data at +8,
capacity +0x10, used +0x18) and asserts when the block does not fit; the function before
pads the buffer to 16 bytes with a no-op packet: very likely a GPU command buffer of the
title's. On the console this assert does not fire, so a buffer size here differs from the
console's: **open question**. Calvados now steps over breakpoints nothing takes, as an
attached debugger would, and logs each place with its stack (then counts it).

**Fixed for the next run (2026-12-13):**
- The shader D3DMetal aborted on (GTA VI's compute shader 070a5e1b3f1bd670) had five 64-bit
  multiplies, from the multiply fix of 2026-12-12: D3DMetal turns `zext; mul i64; lshr 32`
  back into `UMul`. larp-shader on macOS now makes no 64-bit multiply at all (the high
  word from 16-bit partial products, `v_mad_u64_u32` from 32-bit words).
- XGameSave (saves) is ported from larp-hle (saves in `~/Games/calvados/drives/saves`).
- The convert check's abort message is kept, with the whole pipeline (`<hash>.msg`) to
  replay by hand.

**The next run** translates every shader again (the translator changed) and checks each
new pipeline again: slower to start. Watch for `the title's breakpoint at ... stepped
over` (how often the command-buffer assert fires) and for pipelines refused.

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
