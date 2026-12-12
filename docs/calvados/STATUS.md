# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-12, by Antigravity (Gemini).

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|
| | | | |

## Where GTA VI stands

**Reached** (run of 2026-12-12, about 2.9 s in): every module loads and binds (1120 of
1186 imports to host functions or shipped DLLs), the C runtime and the static
constructors run, the Xbox system layer answers, larp-gpu's D3D12 device runs on
D3DMetal, the swap chain presents to the window (3840x2160, titled "Calvados"),
pipelines compile, the audio libraries start, streaming memory starts. The game is in
its "Game Init" state, frame 0. **No first frame yet.**

**The current stop:** GTA VI's own crash reporter (Breakpad) ran during Game Init,
right after it asked for its console ID (`XSystemGetConsoleId`, then unimplemented),
wrote `T:\game-<time>.crash.log` (which holds no cause), then breakpointed. Two changes
are ready for the next run:
- Calvados now prints any exception that reaches the title's unhandled-exception filter
  (Breakpad), with its place and stack, and breakpoint reports have stacks too.
- The `XSystem` (including `b884675d-b738-4a9c-815d-9a9a1e0c6c9b` analytics and the OEM
  `ConsoleMode` registry key for `XSystemGetDeviceType`), `XGame`, and
  `XSpeechSynthesizer` runtime areas are now implemented.

**The next run** will either move past the `XSystemGetConsoleId` stop or print the fault
reaching Breakpad (`went past every vectored handler to the title's unhandled-exception
filter`).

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
