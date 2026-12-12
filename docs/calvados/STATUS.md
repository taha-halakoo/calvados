# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-12, by Antigravity (Gemini).

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|
| Antigravity (Gemini) | Runtime areas: port XSystem, XGame, and XSpeechSynthesizer from larp-hle | `apps/calvados/src/host/{xsystem,xgame,speech,runtime,misc,mod}.rs`, `apps/calvados/tests/pe/` | 2026-12-12 |

## Where GTA VI stands

**Reached** (run of 2026-12-12, about 2.9 s in): every module loads and binds (1120 of
1186 imports to host functions or shipped DLLs), the C runtime and the static
constructors run, the Xbox system layer answers, larp-gpu's D3D12 device runs on
D3DMetal, the swap chain presents to the window (3840x2160, titled "Calvados"),
pipelines compile, the audio libraries start, streaming memory starts. The game is in
its "Game Init" state, frame 0. **No first frame yet.**

**The current stop:** GTA VI's own crash reporter (Breakpad) runs during Game Init,
right after it asks for its console ID (`XSystemGetConsoleId`, the XSystem runtime area
is not implemented), writes `T:\game-<time>.crash.log` (which holds no cause), then
breakpoints. The original fault was not reported: an exception reaching the title's
unhandled-exception filter (Breakpad) was not logged. Calvados now prints any exception
that reaches that filter, with its place and stack, and breakpoint reports have stacks
too. **The next run shows the cause**: look for `went past every vectored handler to the
title's unhandled-exception filter` in the output.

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
- Game runtime areas not implemented: XSpeechSynthesizer, XGame, XSystem, and
  `b884675d-b738-4a9c-815d-9a9a1e0c6c9b` (unknown).
- 66 imports still stubbed (`CALVADOS_LIST_STUBS=1 CALVADOS_LOAD_ONLY=1`): Rtl unwinding
  (`RtlVirtualUnwind`, `RtlLookupFunctionEntry`, `RtlCaptureContext`, `RtlUnwindEx`),
  Media Foundation (7, video), WinHTTP and Crypt32 (network, kept off on purpose),
  `XAudio2Create`.
- No sound reaches the speakers (the console's audio pipeline runs; no CoreAudio output
  yet). No input yet.
- D3DMetal logs `Unsupported: ID3D12Device3::EnqueueMakeResident` (harmless).

## Next steps

1. Read the next run's report of the exception that reaches Breakpad, and fix its cause.
2. The XSystem and XGame runtime areas (console ID, title ID, features): port
   `crates/larp-hle/src/modules/xsystem.rs` and `xgame.rs` to `apps/calvados/src/host`.
   The crash came right after `XSystemGetConsoleId`.
3. The pipeline-linking fix in larp-shader (see Known issues).
4. larp's remaining title hooks for this build (`crates/larp-game`): `capacities`,
   `descriptor_tables`, `global_tables`, `fence_wait`, `constant_uploads`; only the
   stream pager is applied (`apps/calvados/src/hooks`).
5. Rtl unwinding (milestone M3): C++ exceptions and `__try` in the title.
6. Sound out (CoreAudio) and input (GameInput on macOS's GameController).

## Work that can run in parallel

Separate areas, for separate agents (claim one above):

- **Runtime areas:** XSystem, XGame, XSpeechSynthesizer (larp-hle `speech.rs`), in
  `apps/calvados/src/host/` (new files plus a line in `host/mod.rs`).
- **Shader linking:** `crates/larp-shader` (pipeline-linking fix, and any shader kept in
  `convert-check/.../aborts`).
- **Exceptions:** Rtl unwinding, in `apps/calvados/src/seh.rs` and a new host file.
- **Audio output:** CoreAudio behind the console audio (`host/acphal.rs` side).
- **Video:** Media Foundation (larp-hle `media.rs`).

Two of these touching the same file (most often `host/mod.rs`, a one-line addition
each) is fine if both pull and rebase before pushing.
