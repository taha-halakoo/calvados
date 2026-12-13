# Calvados: status

The live state of the port: keep it current (see the rule in [`AGENTS.md`](../../AGENTS.md)).
Last updated: 2026-12-13, by Claude Code.

## In progress (claim before you start; remove when done)

| Agent | Task | Files / area | Since |
|---|---|---|---|
| | | | |

## Where GTA VI stands

**Reached** (run of 2026-12-12 23:34, from Antigravity's build, about 4.75 s in): past the
Breakpad stop of the run before. No game runtime area is missing any more (XSystem,
XGame, XSpeechSynthesizer ported). Every module loads, the Xbox system layer answers,
larp-gpu's D3D12 device runs on D3DMetal, the swap chain presents to the window, the
audio libraries and streaming start. **No first frame yet.**

**The current stop:** D3DMetal's converter to Metal aborts the process making a
pipeline (`patchBinaryWith2Outs: need to add support for opcode: 42`, on a larp-gpu
pipeline thread), with the convert check on. The check did not catch it because its
helpers never converted anything: a second process of the same executable name as one
holding a D3DMetal device does not convert a pipeline when it makes it (D3DMetal's disk
shader cache, `<user cache dir>/d3dm/<executable name>/shaders.cache`, is held by the
first). **Fixed on 2026-12-13**: each helper runs as a hard link with a name of its own
(`calvados-convert-check-<n>`) and converts like the title; the answers from before are
not used. Checked with GTA VI's three compute shaders that abort (all refused, 4 threads,
the process lives).

**The next run** checks each new pipeline again (slower first run). A pipeline D3DMetal
would abort on is refused and its shaders kept in
`~/Games/calvados/cache/convert-check/<build>/aborts` with the message: those are the
shaders to fix in larp-shader. Which one aborted in the game is not known yet: the three
found in the translation cache are translations from before the multiply fix of
2026-12-12, which are no longer served.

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
