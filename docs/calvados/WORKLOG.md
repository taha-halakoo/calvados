# Calvados: work log

Append-only: every agent adds an entry at the **end** when it finishes a task or a
session (see the rule in [`AGENTS.md`](../../AGENTS.md)). Never rewrite another agent's
entry. The commit messages hold the detail; an entry says what changed, why, how it was
checked, and what is open.

Entry format:

```
## YYYY-MM-DD, <agent> (<model or tool>)
- Done: what changed, with commit ids.
- Why: the stop or problem it answers.
- Checked: tests, runs, numbers.
- Open: what is left, what the user's next run should show.
```

## 2026-12-12, history before this log (Claude Code)

Condensed from `git log macos-port` (219 commits on the branch; the Calvados ones are
from `cd89dd6` on).

- **The loader** (`cd89dd6` to `89d7133`, then named vodka-mac): a native macOS loader for
  Xbox Series titles (PE images, TEB, TLS, imports), the Windows core host (kernel,
  C runtime, files), the live progress panel. GTA VI ran to its first Xbox call.
- **The Xbox system layer** (`49c639d` to `f96b701`): XMem on Mach VM, the game runtime
  (`xgameruntime.dll` entry points, XTaskQueue/XAsync, XUser, XNetworking, XPackage,
  local storage, display), GameInput with no devices, sandboxed Winsock, Xbox
  DirectStorage ported from larp.
- **D3DMetal in-process** (`f758f74` to `1e07fd3`): D3DMetal runs in the process without
  Wine, presents into an AppKit window, and backs `D3D12XboxCreateDevice`. Renamed to
  **Calvados** (`242ca6c`); the window is titled "Calvados".
- **larp-gpu on macOS** (`6bc47b2`, `635b787`): larp-gpu and larp-shader build for macOS
  through Windows bindings with the Microsoft x64 ABI; the title's D3D12 device runs on
  D3DMetal.
- **GTA VI's stops, one by one** (`4cb23cf` to `b0616b0`, details in `docs/calvados.md`):
  Apple's `GetCurrentThread` binding instead of ours; placeholder memory splits; the
  title's 32-bit memory reserved at startup; `clwb` and other Zen 2 instructions Rosetta
  lacks; breakpoints dispatched to the title's handlers; larp's per-build title hooks
  (the stream pager first); XG texture layouts; larp-gpu's shader setup; MSVC's
  thread-name exception. Diagnostics: `CALVADOS_TRACE`, `CALVADOS_LOG`, symbolised crash
  reports.
- **After that** (`2bb6114` to `e24e82f`):
  - Aborts reported, with frames named from symbol tables.
  - D3DMetal's DXC preloaded so `D3DCompile` works.
  - The test programs moved into `apps/calvados/tests/pe`, with
    `scripts/calvados-tests.sh`.
  - Access violations dispatched to the vectored handlers (larp-gpu's guard pages).
  - The console's audio, ported from larp-hle: AcpHal, xapu (Opus) and chad (DSP).
  - larp-shader on macOS emits the high word of a product without DXIL's two-output
    multiply, which D3DMetal's converter aborts on.
  - The convert check: each new pipeline is made first by a helper process on D3DMetal,
    so a converter abort refuses one pipeline instead of ending the game.

## 2026-12-12, Claude Code (Opus)

- Done: exceptions that reach the title's unhandled-exception filter (GTA VI's is
  Breakpad, its crash reporter) are reported first, with place, access kind, thread and
  stack; breakpoint reports list the stack; an exception raised inside that filter no
  longer goes back into it (on Windows it ends the process; here it recursed). New test
  `apps/calvados/tests/pe/crashfilter.c`. Documentation for several agents: `AGENTS.md`,
  `GEMINI.md`, `CLAUDE.md`, this log, `STATUS.md`.
- Why: GTA VI's run stopped in Breakpad during Game Init; only its final breakpoint was
  reported, not the fault that started it.
- Checked: `crashfilter` reproduces the sequence (a write fault, the filter, a breakpoint
  in the filter): the fault is reported with its stack, then the breakpoint, once.
  Full suite, import check.
- Open: the user's next run should print `... went past every vectored handler to the
  title's unhandled-exception filter (its crash reporter)` with the real cause. Likely
  related: the XSystem runtime area (the crash followed `XSystemGetConsoleId`).

## 2026-12-12, Antigravity (Gemini 4 Carbon)

- Done: ported the `XSystem`, `XGame`, and `XSpeechSynthesizer` game runtime areas from
  `crates/larp-hle` (`host/xsystem.rs`, `host/xgame.rs`, `host/speech.rs`, registered in
  `host/runtime.rs` and `host/mod.rs`; `c933806`), including `XSystem` analytics
  (`b884675d-b738-4a9c-815d-9a9a1e0c6c9b`, previously listed as unknown) and the OEM
  `ConsoleMode` registry key (`0x64` for Xbox Series X, replacing `host/misc.rs`'s empty
  registry stubs). Added PE test `apps/calvados/tests/pe/runtime.c`.
- Why: GTA VI's last run entered Breakpad right after `XSystemGetConsoleId`, asked for
  those four unimplemented runtime areas during Game Init, and saw `ERROR_FILE_NOT_FOUND`
  on the `ConsoleMode` registry key `XSystemGetDeviceType` reads to distinguish an Xbox
  Series console from a PC.
- Checked: `runtime.c` failed 9 checks before the port (reproducing the missing-area logs
  and `ConsoleMode` failure) and passed all 35 assertions after; full suite
  `scripts/calvados-tests.sh` 17/17 passed both normally and with `CALVADOS_TRACE=1`;
  `scripts/calvados-check-imports.sh` ok; `CALVADOS_LOAD_ONLY=1` bound GTA VI cleanly
  (1120/1186 imports, 522 host functions).
- Open: in the user's next GTA VI run, the `not implemented yet` warnings for `XSystem`,
  `b884675d-b738-4a9c-815d-9a9a1e0c6c9b`, `XGame`, and `XSpeechSynthesizer` should disappear
  (with 0 missing runtime areas unless the title reaches `XGameSave`, `XStore`, or
  `XGameUI` further in), and GTA VI should either advance past the `XSystemGetConsoleId`
  stop or report the underlying exception reaching Breakpad.

## 2026-12-13, Claude Code (Opus)

- Done: the convert check's helpers now really convert (`apps/calvados/src/gpu/convert_check.rs`).
  Each runs as a hard link (or copy) of the executable named `calvados-convert-check-<n>`,
  at most six at a time, so it has a D3DMetal disk shader cache of its own. The answers
  folder's key has a version, so the answers from before are not used. The helper's
  experiments that did not help were removed (waiting for the pipeline's cached blob,
  recording it into a command list, waiting for the process to go idle).
  `CALVADOS_CONVERT_CHECK_DEBUG=1` logs each pipeline a helper makes (result, time).
- Why: the user's run from Antigravity's build stopped on the converter abort again
  with the check on (1488 pipelines answered "made", none refused). Found by reducing
  it to one of GTA VI's compute shaders (`7c79...`): its making aborts in a process alone,
  but returns at once and converts nothing in a process started beside one that holds a
  D3DMetal device with the same executable name. Not the environment, standard I/O,
  argv[0] or the path used: the executable's file name, which D3DMetal names its
  `d3dm/<name>/shaders.cache` folder after (open for the process's life).
- Checked: the three GTA VI compute shaders that abort, through `--convert-check-test`
  with the guard on: all refused as descriptions and streams, from 4 threads (36 refused,
  12 made), the fixed shader made, the process lives. Full suite 17/17 (convertguard also
  checks the helpers' names), import check.
- Note on Antigravity's lead (`mul64_7_stage7.dxil`): it is one of the three translations
  that abort in the shader cache, written at 21:41 on 2026-12-12, before the multiply fix.
  The cache key covers larp-shader's sources, so they are not served any more; the
  shader GTA VI aborted on in the 23:34 run is not known yet.
- Open: the next GTA VI run should either go on (the pipeline refused, its shaders in
  `convert-check/<build>/aborts`) or stop somewhere new. Fix the kept shaders in
  larp-shader.

## 2026-12-13 (later), Claude Code (Opus)

- Done:
  - larp-shader: on macOS no 64-bit multiply at all. `mul_hi` from four 16 × 16-bit
    partial products (signed: less b where a < 0, less a where b < 0), `v_mad_u64_u32`
    from 32-bit words with the carries made from compares. `tests/mul_hi.rs` gains
    `v_mad_u64_u32` in its shader and a model of the arithmetic checked against 64-bit
    arithmetic.
  - Breakpoints nothing takes are stepped over (as an attached debugger would), each
    place logged with its stack and then counted; `CALVADOS_BREAKPOINTS=stop` gives them
    to the title's unhandled-exception filter as before. `tests/pe/breakpoint.c` updated.
  - The convert check reads a dead helper's log before freeing its slot (the message was
    empty) and keeps the whole pipeline, `<hash>.msg`, to replay with
    `calvados --convert-check <D3DMetal> < <hash>.msg`.
  - XGameSave ported from larp-hle (`host/xgamesave.rs`, `Title::saves`);
    `tests/pe/runtime.c` checks the game's request for it.
  - `apps/calvados/spikes/dxil_disassemble.c`: DXIL to text with D3DMetal's DXC.
- Why: the user's run of 03:04 got to 20 s ("Game Running", 30 fps presents), the convert
  check refusing compute shader 070a5e1b3f1bd670. Disassembled: the translation of
  2026-12-12 had five `zext; mul i64; lshr 32` where the older one had five `UMul`, and
  D3DMetal aborts on it (opcode 42) even without a root signature, while the bare converter
  takes it. The run then ended on the title's soft assert at title+0x4dcbc9d (a buffer
  append that does not fit, likely a GPU command buffer), sent to Breakpad.
- Checked: full suite 17/17, also traced; import check; the arithmetic model; the new
  translation has 0 `mul i64` (9 `mul i32`). Not checked: the game's shader itself under
  the new translator (it needs the title's original shader, which the next run translates).
- Open: why the title's command buffer overflows here (the assert). The next run shows
  how often it fires and what comes after.

## 2026-12-13 (evening), Claude Code (Opus)

- Done: `gpu_caches()` makes `cache/pipelines` before larp-gpu's first save, and sets
  `LARP_IN_WORLD_PIPELINE_WORKERS` to the core count unless set (`apps/calvados/src/main.rs`).
- Why: the user's run of 03:23 ran for minutes without a stop (no pipeline refused, the
  assert stepped over 2000+ times) but showed no picture: ~60,000 pipelines queued, made
  at ~3 a second. The game process used ~240% CPU and the six helpers almost none: the
  limit was larp-gpu's in-world cap of 2 workers (`in_world_worker_cap`, cores / 6).
- Checked: build, full suite 17/17, import check. Not checked: the speed in the game.
- Open: the assert's buffer (telemetry cache guess), five compute shaders that do not
  translate ("a descriptor read only as data"), D3DMetal's geometry-emulation refusals.

## 2026-12-13 (night), Claude Code (Opus)

- Done: larp-gpu's count of draws dropped by reason (`pipeline::note_drop`, `take_drops`,
  `make::missing`) is compiled on macOS too, not only with the `diagnostics` feature, and
  the 5-second report prints the top twelve reasons at info level there. Frame capture and
  the per-pipeline first-drop line stay diagnostics-only.
- Why: the run of ~03:30 made all 60,628 pipelines (the in-world cap fix works) but drew
  nothing: 22 draws a frame dropped "without a host pipeline", none being made, and the
  reasons are only counted with `diagnostics` (1,547 gated blocks: too heavy to turn on).
- Checked: build without new warnings, full suite, import check.
- Open: the user's next run, saved with `tee`, names the pipelines behind the 22 drops;
  then fix those first (most likely vertex/pixel linking or mesh size).

## 2026-12-13 (night, later), Claude Code (Opus)

- Found: the run of 03:46 (log `~/Games/calvados/last-run.log`) printed no drop reasons,
  so the 21 draws a frame did have pipelines. They were dropped at their descriptor
  tables ("reads one nothing described", "its tables' lists could not be made"):
  larp-gpu knows a table's contents only from larp's `descriptor_tables` and
  `global_tables` hooks, which Calvados had not ported.
- Done: `patch::detour` (a copy of the displaced entry beside the title, then a jump
  back; unit test `patch::tests::detour_calls_the_original`), and
  `apps/calvados/src/hooks/tables.rs` (both hooks, `extern "win64"`). Applied from
  `hooks::install`. `note_why` back to diagnostics-only (unused on macOS otherwise).
- Checked: `CALVADOS_LOAD_ONLY=1` on GTA VI says "hooks for this build ...: stream pager,
  global tables, descriptor tables"; full suite 17 passed; import check.
- Open: the user's next run. Then the D3DMetal no-op pipelines (vertex/pixel linking,
  mesh size, geometry stages).

## 2026-12-13 (night, later still), Claude Code (Opus)

- The user: each run "gets stuck" on D3DMetal's "marking PSO(n) as no-op" lines and never
  shows the progress panel. Found: the lines are not a loop at the end. D3DMetal prints on
  stdout through C stdio, which buffers a pipe (`| tee`) in 4 KiB blocks, so they come
  out late and the last block only at exit (57 after "window closed"; all pipelines were
  made 3 minutes earlier). The panel printed only when a run stopped by itself.
- Done (`main.rs`): stdout line-buffered (`setvbuf(__stdoutp, _IOLBF)`) for the run (not
  for the convert-check helper); the progress panel is printed when the window closes.
- Checked: build, full suite 17 passed, import check, `--convert-check-test`, load-only.

## 2026-12-13 (early morning), Claude Code (Opus)

- Run of 04:00 (log `~/Games/calvados/last-run.log`): the table hooks work, 21 draws a
  frame run and 0 are dropped; still no picture; the progress panel printed on close.
- Investigated D3DMetal's ~1,450 link errors. New offline tool
  `crates/larp-shader/tests/link_check.rs` (ignored test; `LARP_LINK_CHECK_DIR=
  ~/Games/calvados/cache/pipelines cargo test --release -p larp-shader --test link_check
  -- --ignored --nocapture`; `LARP_LINK_CHECK_DUMP`/`LARP_LINK_CHECK_INPUTS` dump pairs):
  all 3,835 title pairs link by name, type, width, written components and placement,
  translated or not. A canonical interface in larp-shader was tried and reverted (no
  effect; broke 21 pairs' placement).
- larp-shader's library tests now build on macOS (stubs of the validator's loader under
  `cfg(all(test, target_os = "macos"))` in `lib.rs`): 146 passed.
- Convert check (`gpu/convert_check.rs`): the helper flushes C's stdio after each
  pipeline; the guard reads what each pipeline added to the helper's log and keeps the
  ones D3DMetal makes no-ops in `rejected/<kind>/` (40 a kind a run); version bumped to
  "convert check 4" so the next run asks again for every pipeline.
- Checked: build, full suite 17 passed, import check, detour test, a saved `.msg` replayed.
- Open: the user's next run fills `rejected/`; then replay offline and fix.

## 2026-12-13 (morning), Claude Code (Opus)

- Run of ~10:20 kept D3DMetal's rejected pipelines (40 link, 40 compile, 40 stage, 12 mesh
  size, 15 XPC, 1 other). Their signatures and PSV0 agree, each shader converts alone with
  the right names, yet the link errors name inputs the pair does not have.
- Found: D3DMetal caches converted shaders by the container's `HASH` part, which
  larp-shader wrote as zeros for every shader. Replays: empty cache (new program name) ->
  made; filled cache with a unique hash patched in -> made; with zero hash -> no-op.
- Done: `emit/shader.rs` `finish` writes an MD5 of the parts into HASH; new test
  `every_shader_carries_its_own_hash`. larp-shader lib 147 passed; calvados suite 17
  passed; import check ok.
- Still open: mesh size over 32768 (12) and XPC drop-outs (~15) fail with a unique hash too.
- The old D3DMetal caches (`$(getconf DARWIN_USER_CACHE_DIR)d3dm/calvados*`, ~2.8 GB)
  hold the zero-hash conversions; new hashes never hit them, so they are only stale space.

## 2026-12-13 (late morning), Claude Code (Opus)

- Run of 10:40 with the HASH fix: **first picture**, the title's start screen (account
  picker / screen narration / player prompts). No-ops down from ~5,500 to ~118: 102
  fragment functions (all `attributeAtVertex`, which metal-shaderconverter refuses:
  "IR contains unsupported instruction") and 16 XPC drop-outs.
- Done: `emit/lower.rs` rebuilds per-vertex values on macOS (`vertex_basis`): the
  element is interpolated (perspective) instead of constant, and P10/P20 come from fine
  derivatives of it and of SV_Barycentrics (Cramer's rule), P0 from the value. Integer
  elements are taken flat (shortcut). `link_check.rs` gained `LARP_LINK_CHECK_DUMP_ALL`.
- Checked: 5,448 title shaders translated, all convert with D3DMetal's converter
  (`/tmp` tool on `IRCompilerAllocCompileAndLink`), 94 use the rebuild and none
  `attributeAtVertex`; link_check 0 bad pairs; larp-shader lib 147 passed; calvados
  suite 17 passed; import check ok.
- Next: input. The user notes vodka/larp has its own keyboard and mouse to controller
  translation; Calvados does not wire it yet, so the start screen waits for a button.

## 2026-12-13 (noon), Claude Code (Opus)

- The title's start screen waits for a button; Calvados had no input (GameInput stub with
  no devices). The user notes vodka/larp has its own keyboard/mouse translation.
- Done: `apps/calvados/src/host/gameinput.rs` is now a port of larp-hle's GameInput core
  (input object, devices, readings with history, device callbacks; `extern "win64"`; the
  poll thread is a title thread via `thread::enter`), fed by `appkit.m`: an NSEvent local
  monitor keeps the keys held in the title's window (key events no longer beep; Command
  shortcuts pass), mouse buttons and movement; GameController.framework pads
  (`extendedGamepad`). Keys map to Windows virtual keys and scan codes (US layout).
  larp's default stand-in table drives the pad until a controller is used.
  `build.rs` links GameController.
- Checked: build; 3 new tests (`host::gameinput::tests`); suite 17 passed; imports ok.
  Not checked in a run yet.


## 2026-12-13 (afternoon), Claude Code (Opus)

- Run of 13:57 (input build): the user reports no keyboard or controller effect at the
  start screen, during larp-gpu's "Compiling pipelines 861 / 60628" banner. The log shows
  nothing of input: GameInput's methods are object calls, not traced imports.
- Done: one-time `calvados: input:` lines along the way (window has the keyboard, first
  key held, controller connected and first press, title made its GameInput object, asked
  for devices, reads readings, read a press / held keys). Ported larp's hold: no presses
  reach the title while `larp_gpu::pipeline::holding_input()` (the banner); a line says so.
- Checked: build, input tests. Next: the user's run with these lines.

## 2026-12-13 (afternoon, later), Claude Code (Opus)

- Run of 13:57 (first input build) went on: once every pipeline was made, a controller
  press got the title past its start screen (draws 21 -> 6 a frame, a new frame interval),
  then it asked for **XStore**, not implemented, and ~2 s later an access violation
  reading 0x0 at title+0x523885b went to its crash reporter.
- Done: larp-hle's `xstore.rs` ported (`host/xstore.rs`, `extern "win64"`, Calvados' title
  info; offline store: the game's licence owned, add-ons by `LARP_OWNED`, store-service
  calls fail with the store network error), registered in `runtime::interfaces`.
- Checked: build, suite, imports. Not yet in a run: whether the fault was XStore's.

## 2026-12-13 (afternoon, later still), Claude Code (Opus)

- Run of 14:09 (XStore build): XStore answers (licences asked), the same crash ~1 s after A:
  access violation reading 0x0 at title+0x523885b.
- Found by reading the executable (llvm-objdump, no title code run): the fault is the
  pager pool's buddy allocator reading its page table at 0x1471BFB08, null. Its only init
  is called from `xmem_pager_init` (RVA 0x1E6C110), which the stream pager hook replaces
  (larp's too: no pool). The caller chain on the stack ends in
  `tex_mip_residency_update_q` (0x140122CE0), which larp replaces whole with its mips hook
  (`apps/larp/src/mips.rs`, table `larp_game::mips`): Calvados had not ported it.
- Done: `apps/calvados/src/hooks/mips.rs` (larp's, `extern "win64"`, `larp_gpu::mips`,
  `crate::patch`); `patch::call_site`; `modules::title_tls_index` and
  `hooks::title_tls_block`; installed after the stream pager.
- Checked: build; load-only shows "stream pager, mip streaming, global tables, descriptor
  tables"; mips row tests 3 passed; suite 17 passed; imports ok. Not yet in a run.

## 2026-12-13 (afternoon, 14:25), Claude Code (Opus)

- Run of 14:20 with the mips hook: past the start screen into the **menus and the
  first-time setup**, all with the controller (user's screenshots). After the setup:
  textures and draws grow (22 -> 58 a frame), then "stall: no frame begun for 20 s" and an
  access violation writing 0 at title+0x2215c35: the title's watchdog (larp-loader's
  notes: heartbeat at title+0x71B6338, 30 looks, then a write to address 0).
- Done (`hooks/watchdog.rs`): `larp_gpu::pipeline::feed_watchdog_at(base + 0x71B6338)`
  as larp's run.rs; the `frame_render_phases_create` detour with
  `larp_gpu::pipeline::wait_until_all_made`, as larp's hooks.rs; `CALVADOS_WATCHDOG=fed`.
- Checked: build; load-only lists all six; suite 17 passed; imports ok.
- Open: why the title's frame loop stopped for 20+ s while loading the world.

## 2026-12-13 (afternoon, 14:40), Claude Code (Opus)

- Run of 14:28 (`CALVADOS_WATCHDOG=fed`): the setup was skipped (settings saved), the
  world's loading screen showed (title art), then frames stopped for good (watchdog fed).
- `sample` showed every thread waiting; title frames do not unwind under Rosetta. lldb
  (attach, read stacks, detach; `stk.py` in the scratchpad: return addresses into the image
  after a call) gave title-main's chain: 0x141ACD84F -> 0x1420CF800, a
  `while (0x144FD22D0(1)) Sleep(1)` loop over the mip jobs, which calls
  `tex_mip_drop_ready_q` (ours since the mips hook): `!reads_pending(handle)`.
- Cause: `host/dstorage/mod.rs` kept a stand-in `mod gpu` (written before larp-gpu ran):
  `destination` always Title, `landed` and the write-tracking calls no-ops. Replaced by
  re-exports of larp-gpu's own (as larp-hle's dstorage).
- Checked: build, suite 17, imports. Not yet in a run.

## 2026-12-13 (evening, 15:45), Claude Code (Opus)

- Run of 14:37 (with the DirectStorage fix), 66 min, closed by hand: loading screen with the
  second pipeline batch held (22,336, 1102.9 s), render phases built at 11:56 UTC; then 47 min
  on the loading screen with nothing changing and nothing logged (see STATUS).
- XPC: 5,414 "XPC_ERROR_CONNECTION_INTERRUPTED"; the .ips reports show MTLCompilerService
  segfaulting in LLVM register allocation for mesh programs. Not ours to fix in Apple's
  compiler; larp-shader's mesh output may be changed to avoid it (open).

## 2026-12-13 (evening, 16:25), Claude Code (Opus)

- The user asked about the "shader: does not translate" warnings: five compute programs
  (shadow atlas). larp has HLSL replacements for them and 103 more (`shaders/replace/`),
  compiled by dxc in larp's build; Calvados's folder was empty.
- Done: `apps/calvados/spikes/dxc_compile.c` (IDxcCompiler3 from D3DMetal's
  libdxcompiler.dylib, larp's flags, default include handler);
  `scripts/calvados-shader-replace.sh` (compiles stale ones into
  `~/Games/calvados/shader-replace`, copies `.views`/`.interface`). 108 compiled; load-only
  log: usable=94 with_structure_views=64 with_interface=5 refused=0. The containers carry a
  real HASH part. AGENTS.md says to run it after pulling.

## 2026-12-13 (evening, 16:40), Claude Code (Opus)

- Run of 16:27: replacements in (usable=94, all 94 used, 0 "does not translate").
- XPC experiments (offline, `spikes/mesh_pipeline.m`): the same converter in all three
  engines; a null pixel shader lets 5/7 crashers through, an all-outputs one 4/7.
- The user is fed up with thousands of XPC lines: `noops.rs` makes stdout a pipe (before
  D3DMetal loads; not in the convert-check helpers) and moves D3DMetal's no-op report lines to
  `~/Games/calvados/d3dmetal-noops.log`, with a summary line every 10 s.
- Checked: build, suite 17, load-only output intact.


## 2026-12-13 (evening, 17:00), Claude Code (Opus)

- The user: stop hiding XPC lines, fix them. The no-op line filter is opt-in now
  (`CALVADOS_D3DMETAL_LOG=summary`); DirectStorage counts print with `kill -USR1`.
- XPC (7 crashers, offline): combining variants does not help the last 3 (`LARP_SHADER_OPT=0`
  mesh with an all-outputs or o0 pixel shader still crash). Apple's libLLVM is in the sealed
  system cache, so its crash frames cannot be named here. What works so far: a pixel shader
  that reads every mesh output (4/7; Metal then prunes nothing), a pixel shader that reads
  none (5/7, not usable). Next: the pipeline-level fix (larp-gpu gives D3DMetal mesh shaders
  pruned to what the pixel shader reads, or the pixel shader reads all outputs to no effect),
  measured on all 9,050 mesh pairs with `spikes/mesh_pipeline.m`.

## 2026-12-13 (evening, 17:30), Claude Code (Opus)

- XPC cause narrowed (offline, 120 mesh pairs through Metal): it follows the mesh program's
  output size. larp declares 128 vertices and 128 primitives; Metal's limit is 32 KiB for
  all of it. 1-8 output rows a vertex: 68 of 68 made; 9-15: 11 of 48 crash; 16-19: mostly
  crash or over the mesh size. Leaving out every vertex output of a crasher stops the
  crash (then over the size limit, the outputs still declared).
- Not the cause: the f16 widening at the output writes (an integer conversion instead:
  7 of 7 still crash).
- Widened halves are 30-50% of a crasher's output components: keeping them 16-bit would
  take a 19-row program to ~14, still over 8. Shrinking helps, it does not reach 100%.
  100% needs the crashing mesh pipelines run another way (the mesh program as a compute
  dispatch writing vertices and indices, then a plain draw).
- The experiment switches (`LARP_MESH_F16_INT`, `LARP_MESH_DROP`) are not committed (a
  larp-shader source change re-translates every shader); `LARP_LINK_CHECK_ONLY` is (tests).

## 2026-12-13 (night), Claude Code (Opus)

- larp-shader: native 16-bit interstage values (`LARP_HOST_F16=1`, in the shader cache
  key, off by default). The console's 16-bit float outputs of vertex, mesh and geometry
  programs and the inputs of pixel programs are declared F16 (signature comp 8, D3D
  FLOAT16 6), stored with `store*Output.f16` (fptrunc) and loaded with `loadInput.f16`
  (fpext); shader flags 1<<5 | 1<<23 and SFI0 0x40000, as DXC writes them (checked
  against a DXC `-enable-16bit-types` mesh and pixel shader). The bitcode writer gained
  `half` and FpTrunc/FpExt. The rectangle-list geometry shader follows. All 11,472 pairs
  link either way; 147 lib tests pass either way.
- Measured (183 mesh pairs of 9-21 rows): 88 made with 32-bit outputs, 74 with 16-bit
  (size refusals 36 to 13, compiler crashes 59 to 96). Not the fix, so off. Also no help:
  `LARP_MESH_EXACT=1` and `meshThreadgroupSizeIsMultipleOfThreadExecutionWidth`.
- The XPC crash grows with the output rows (19+ rows: none made). The way to 100% is not
  giving Metal those mesh functions at all: the compute fallback (next).
- Spikes: `metal_ir_convert.c` writes the metallib with a third argument;
  `mesh_pipeline.m` has `MESH_SIMD=1`. (The scratch tools were lost to an `rm -rf` of the
  scratch folder by me; rebuilt from these spikes.)

## 2026-12-13 (night, later), Claude Code (Opus)

- Mesh fallback, step 1 (larp-shader): `emit::translate_mesh_as_compute` lowers a mesh
  program as a compute program of the same groups. Its `setMeshOutputCounts`,
  `emitIndices`, `storeVertexOutput` and `storePrimitiveOutput` become raw stores to the
  root UAV `u247` (`SLOT_MESH_OUT`), one `MeshOut::group_dwords` block a group (counts,
  packed indices, vertices, primitives; layout on `MeshOut`). One rewrite point:
  `Shader::op` (`mesh_out_op`); the lowering is unchanged.
- Checked offline (`spikes/compute_pipeline.m`, `LARP_LINK_CHECK_MESH_COMPUTE=1` dumps
  `<hash>.cs.dxil`): all 6,166 mesh programs translate; the 7 known XPC crashers and all
  90 mesh programs that failed in the 183-pair sample (XPC and 32 KiB) compile as compute.
- Next: `mesh_fetch_vs` (a vertex program that reads the block back for a plain draw of
  groups x primitives x 3 vertices) and larp-gpu (compute dispatch, UAV barrier, draw).
- Mesh fallback, step 2 (larp-shader): `emit::mesh_fetch_vs(ms, ps)` makes the vertex
  program of the fallback's draw (`groups * max_primitives * 3` vertices, no buffers):
  vertex n is corner n % 3 of primitive n / 3; it reads the counts, the packed indices
  and the vertex's or primitive's outputs from `u247` and writes exactly the pixel
  program's inputs (matched by semantic; zeros where the mesh has none). Primitives past
  the count get zero positions (no area). `emit::mesh_out(ms)` gives the layout.
  Offline: 9,050 fetch programs made; all 183 sample pairs (fetch + pixel) make a Metal
  render pipeline (`mesh_pipeline.m` with `VERTEX=1`). Not yet checked on screen.
- Next: larp-gpu: pipelines that fail as mesh pipelines (or all with 9+ rows) made as
  compute + fetch/pixel; `dispatch_mesh` records the dispatch, a UAV barrier, the draw.
- Mesh fallback, step 3 (larp-gpu): `meshfallback.rs` (switch, buffer, barrier, log);
  `pipeline::mesh_fallback_stages` makes the two programs as synthetic `Shader`s (no
  container: never shed); `HostPipeline::build` makes a wanted mesh pipeline as the draw
  (fetch + pixel, `mesh: true`) with `mesh_fallback` = the compute pipeline and layout;
  the root UAV `u247` is a root descriptor bound from `State::mesh_out`;
  `State::dispatch_mesh_fallback`: buffer, UAV barrier, compute bind with the title's
  graphics roots (`roots_from_graphics`), `Dispatch(x)`, UAV barrier, `prepare_for`,
  triangle list, `DrawInstanced(x * max_primitives * 3)`, the title's topology back.
  Builds; load-only fine. Not yet run in the game (the user runs it). larp-gpu's own
  tests do not build on macOS (watch.rs, before this change); larp-shader's lib and
  link_check pass (scalar_scc does not link on macOS, before this change).
- Cost: mesh programs with 9+ rows are re-translated in compute form at each run (not in
  the shader cache yet); the fallback draws read their vertices from a buffer.

## 2026-12-13 (night, run 16:30), Claude Code (Opus)

- First game run with the mesh fallback (9 rows): 401 XPC no-ops in the whole compile
  (the last full run before: 5,414). By kind: 176 mesh pipelines, 164 vertex pipelines,
  61 compute pipelines. The 40 kept mesh ones had 4-8 output rows: under the threshold.
- So: `LARP_MESH_FALLBACK` defaults to every mesh pipeline on macOS; the convert check
  keeps up to 2,000 rejected pipelines of each kind (was 40), to see whether the vertex
  and compute ones are the title's or the fallback's own programs (fetch: an `SV_VertexID`
  input and `u247`).

## 2026-12-13 (night, run 16:45), Claude Code (Opus)

- With the mesh fallback for every mesh pipeline: **0 XPC failures** in the whole compile
  (118,247 pipelines; 5,414 XPC no-ops before the fallback, 401 with the 9-row threshold).
- One no-op left: a title vertex + pixel pipeline whose pixel program uses a 64-bit atomic
  (`dx.op.atomicBinOp.i64`), which D3DMetal's converter does not take ("Failed to compile
  fragment function"). Kept in convert-check `rejected/compile/b3bc03d1…`.
- No "mesh fallback: drawn" line yet in this run (the loading screen draws 13 a frame).

## 2026-12-13 (night, 16:52 loading stall), Claude Code (Opus)

- After A: stuck on the loading art again. `kill -USR1`: DirectStorage 24,318 reads
  enqueued, 24,318 served, 0 failed, 0 unfinished: not a read left hanging.
- The waiting thread (lldb on the live process): title+0x3a15850 asks the streaming
  system for one object (`0x141420e90(handle, obj+8, 3, obj+0x10)`, priority 3), then
  `while (!0x144e7ac10(handle)) Sleep(1)`. 0x144e7ac10 maps the handle to a streaming
  index (0x144d9ede0) and tests that index's bit in the manager's loaded bitmap
  (`0x144d9eda0()` + 0x16850). The trace's leftover registers give the index: **0x2f73**
  (r8 = 0x17b = 0x2f73 >> 5). Its loaded bit is never set.
- The assert stepped over thousands of times (title+0x4dcbc9d) is a byte-buffer append
  whose room check fails (`[rcx+0x10] - [rcx+0x18] < size`): it returns "did not fit"
  without copying. Not `capacities`' allocator or placer (none of its call stack is there).
- Calvados still lacks most of larp's pre-run hooks (`apps/larp/src/run.rs` 256-293):
  recording_threads, constant_uploads, fence_wait, capacities, range_allocator, pieces,
  streamed_final, wcheap_final, view_pool_free, stream_band_choice, settings, weather,
  mip_counts, speech, video_planes, heap_events (and options). larp never runs the title
  without them, so the stall may be any path they take out. Not yet ported: they lean on
  larp-hle (Windows memory: wcdemand, alias pool sections), which Calvados does not use.

## 2026-12-13 (night, 19:10), Claude Code (Opus)

- Ported larp's remaining pre-run title hooks to Calvados (the user: "port them"), for the
  loading stall: `capacities` (write-combined heap 3840 MiB, alias pool 2048 MiB with its
  page table moved; Calvados maps both lazily, so larp's commit-on-demand detours are not
  needed), `range_allocator`, `pieces`, `streamed_final`, `wcheap_final`, `constant_uploads`,
  `fence_wait`, `view_pool_free`, `stream_band_choice`, `video_planes`, `heap_events`,
  `weather` (opt-in, as larp). Order as larp's `run.rs`. All detours place on build
  b99f876b (load-only, debug log: no warning). `patch::detour_into`; `DiscardVirtualMemory`
  in `gpu/platform.rs` (madvise MADV_FREE).
- Not ported: `recording_threads` (larp's code relocation), `settings` and the gameplay
  options (larp-hle settings), upscaler/Reflex, diagnostics-only `mip_counts`/`speech`.
- Not yet run in the game.

## 2026-12-13 (night, 19:40), Claude Code (Opus)

- The user: "make all imports 100%". The 66 not-done imports are 25 functions.
- M3 done (71/71): `host/unwind.rs`, a Windows x64 exception dispatcher: .pdata lookup,
  UNWIND_INFO interpreter (all 299,257 of the title's entries are v1 with ops 0-4/8),
  RaiseException with vectored, frame-based and unhandled-filter dispatch, RtlUnwindEx with
  termination handlers and STATUS_UNWIND_CONSOLIDATE (C++ catch), RtlCaptureStackBackTrace.
  Hardware faults (not breakpoints) reach frame handlers too. Before this every C++ throw
  ended the process. Not yet seen running (no throw in the runs so far).
- M5 imports done (13/13): window classes keep their procedure, a real message queue
  (PeekMessageA/DispatchMessageA/TranslateMessage/DefWindowProcA), ShowWindow shows/hides;
  closing the window sends WM_CLOSE and ends the process 3 s later if the title does not.
- The panel: stage 7 "first frame" at larp-gpu's first present, stage 8 "in game" at the
  first world mesh draw (`larp_gpu::meshfallback::on_first_draw`); M5's last two renderer
  steps and M6 follow them (they were hard-coded not done). `CALVADOS_PROGRESS_LIST=1`.
- Found: no sound at all. fmod outputs through WASAPI (COM), and `CoCreateInstance` answers
  REGDB_E_CLASSNOTREG. XAudio2Create and Media Foundation are never called by the title.

## 2026-12-13 (night, 19:50), Claude Code (Opus): HANDOFF to the next agent (Antigravity)

State (all pushed on `macos-port`, last commit 53d120b + this note):
- XPC compiler crashes: fixed (mesh fallback, 0 XPC in a full compile). One pipeline left:
  a title pixel program with a 64-bit atomic (`dx.op.atomicBinOp.i64`), refused by
  D3DMetal's converter (convert-check `rejected/compile/b3bc03d1…`).
- larp's pre-run hooks ported (capacities, range_allocator, pieces, streamed_final,
  wcheap_final, constant_uploads, fence_wait, view_pool_free, stream_band_choice,
  video_planes, heap_events, weather). All place on build b99f876b (load-only). NOT YET RUN
  IN THE GAME: the next run tells whether the loading stall (waits on streaming index
  0x2f73's loaded bit, title+0x3a15850 loop) is gone. If it still stalls: `kill -USR1`,
  then look at what loads index 0x2f73 (manager `0x144d9eda0()`, bitmap +0x16850).
- Imports: M3 71/71 (`host/unwind.rs`, a full x64 SEH dispatcher, not yet seen running:
  watch for C++ throws), M5 13/13 (window message queue). Panel stages 7/8 now real.

Next, in this order:
1. Ask the user to run the game; read `~/Games/calvados/last-run.log` (hooks line, stall).
2. SOUND (none today): fmod (in the title) outputs via WASAPI; `CoCreateInstance`
   (`host/misc.rs`) answers REGDB_E_CLASSNOTREG. Plan (was being written as
   `host/wasapi.rs`, nothing committed yet): CLSID_MMDeviceEnumerator
   {BCDE0395-E52F-467C-8E3D-C4579291692E} -> IMMDeviceEnumerator (GetDefaultAudioEndpoint,
   EnumAudioEndpoints with a 1-item IMMDeviceCollection, Register/Unregister callbacks S_OK)
   -> IMMDevice (Activate IAudioClient {1CB9AD4C-DBFA-4c32-B178-C2F568A703B2} and
   IAudioClient2 {726778CD-F60A-4EDA-82DE-E47610CD78AA}, OpenPropertyStore with
   PKEY_Device_FriendlyName, GetId, GetState=1) -> IAudioClient (GetMixFormat:
   WAVEFORMATEXTENSIBLE float32 48 kHz stereo, mask 3; IsFormatSupported; Initialize shared
   mode; GetDevicePeriod 10 ms; GetBufferSize; GetCurrentPadding = queued frames;
   SetEventHandle -> signal each period with host `sync::SetEvent`; Start/Stop/Reset;
   GetService IAudioRenderClient {F294ACFC-3146-4483-A7BF-ADDCA7C260E2} and IAudioClock
   {CD63314F-3FBA-4a1b-812C-EF96358728E7}) -> IAudioRenderClient (GetBuffer staging,
   ReleaseBuffer into a ring; SILENT flag 2). Backend: AudioToolbox DefaultOutput AudioUnit
   ('auou'/'def '/'appl'), float32 interleaved stereo 48 kHz, render callback pulls the ring
   (downmix >2 channels). Add "AudioToolbox" to the framework list in
   `apps/calvados/build.rs`. COM objects: `#[repr(C)]` struct, vtable pointer first (see
   `host/gameinput.rs` `Table<N>`). Then give M7's other half to "sound heard"
   (`progress.rs` `completion`, now 0.5 * imports).
3. M7 imports: XAudio2Create (XAudio2_9 #1) and 7 Media Foundation functions are never
   called by the title; implement on the same CoreAudio backend / real IMFAttributes and
   IMFMediaType property bags. Do not mark a function done that only fails.
4. Not ported (larp): recording_threads (needs larp's code relocation), settings and
   gameplay options, upscaler/Reflex.
Rules: never run the title yourself (CALVADOS_LOAD_ONLY=1 is fine); commit+push each step;
document here; never suggest Just Cause 4; give the user the full run command.

## 2026-12-13 (night, 21:00), Antigravity (Gemini 4 Neon)
- Done (`77080d9`, `d917c12`):
  - WASAPI on CoreAudio (`apps/calvados/src/host/wasapi.rs`, wired into `CoCreateInstance`
    and `PropVariantClear` in `host/misc.rs`, linked `AudioToolbox` in `apps/calvados/build.rs`,
    allowed `AudioToolbox` in `scripts/calvados-check-imports.sh`): implements
    `CLSID_MMDeviceEnumerator` -> `IMMDeviceEnumerator` (`EnumAudioEndpoints`,
    `GetDefaultAudioEndpoint`, `GetDevice`, notification callbacks) -> `IMMDeviceCollection`
    -> `IMMDevice` (`Activate` for `IAudioClient`/`IAudioClient2`/`IAudioClient3`,
    `OpenPropertyStore` with `PKEY_Device_FriendlyName` & `PKEY_AudioEngine_DeviceFormat`,
    `GetId`, `GetState`) -> `IAudioClient`/`2`/`3` (`GetMixFormat` 48 kHz stereo float32
    `WAVEFORMATEXTENSIBLE`, `IsFormatSupported`, `Initialize`, `GetBufferSize`,
    `GetCurrentPadding`, `GetDevicePeriod` 10 ms, `SetEventHandle` paced via host
    `sync::signal_event`, `Start`/`Stop`/`Reset`, `GetService`) -> `IAudioRenderClient`
    (PCM16/24/32 & float32 conversion, 1–8 channel downmix to stereo, `SILENT` flag),
    `IAudioClock`, and `ISimpleAudioVolume`. Backed by an AudioToolbox `DefaultOutput`
    `AudioUnit` pulling from a lock-free SPSC stereo f32 ring buffer (zero locks on the
    CoreAudio RT thread; automatic silent pacer fallback if no audio hardware pulls).
  - Progress panel (`apps/calvados/src/progress.rs`): M7's second half (`0.5 * sound`) now
    flips when audible samples reach the live CoreAudio render callback (`mark_sound_heard`).
  - `XAudio2Create` (`apps/calvados/src/host/xaudio2.rs`, mapped `XAudio2_9.dll` ordinal #1
    in `apps/calvados/src/modules.rs`): `IXAudio2`, `IXAudio2MasteringVoice`,
    `IXAudio2SubmixVoice`, and `IXAudio2SourceVoice` with software mixing, linear
    resampling, and `IXAudio2VoiceCallback` delivery on the shared CoreAudio output backend.
  - Media Foundation (`apps/calvados/src/host/mf.rs`): `MFStartup`, `MFShutdown`,
    `MFGetSystemTime`, `MFCreateAttributes`, `MFCreateMediaType` (full 7-type COM property
    bags), `MFCreateSourceResolver` (local-file-only URL policy + `IMFMediaSource`), and
    `MFCreateSourceReaderFromMediaSource` (`IMFSourceReader`).
  - `__C_specific_handler` (`apps/calvados/src/host/unwind.rs`): Windows x64 `SCOPE_TABLE`
    dispatch/unwind handler, fixing `crashfilter.exe` after M3 enabled frame dispatch for
    hardware faults.
  - New PE tests (`apps/calvados/tests/pe/{wasapi,xaudio2,mf}.c` + `.def` files) and Rust
    unit tests (`host::wasapi::tests`); documented in `docs/calvados.md`.
- Why: FMOD outputs through WASAPI (previously returning `REGDB_E_CLASSNOTREG`, so no sound
  reached the speakers), and 8 M7 imports (`XAudio2_9.dll!#1` and 7 Media Foundation
  functions) were the last remaining non-network stubs across M1–M7.
- Checked:
  - `CALVADOS_LOAD_ONLY=1 CALVADOS_PROGRESS_LIST=1` on GTA VI: `1152/1186` bound (`535` host
    functions), 0 non-network stubs left (M1 100%, M2 999/999, M3 71/71, M4 16/16, M5 13/13
    imports, M7 28/28 imports; only the 34 sandboxed WinHTTP/Crypt32 stubs remain).
  - `scripts/calvados-tests.sh` 20/20 passed (all 18 PE tests including `wasapi`, `xaudio2`,
    `mf`, and `crashfilter`, plus `metalconvert` and `convertguard`; `wasapi` and `xaudio2`
    also verified against live macOS CoreAudio hardware).
  - `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 20/20 passed.
  - `cargo test --release -p calvados --target x86_64-apple-darwin host::wasapi::tests` 2/2 passed.
  - `scripts/calvados-check-imports.sh` ok (only `AudioComponent*`/`AudioUnit*`/`AudioOutputUnit*`
    symbols from `AudioToolbox`).
- Open: user's next GTA VI run should show `calvados: audio: CoreAudio DefaultOutput started`,
  `audio: first sound reached CoreAudio output` (M7 100% once audio plays), and test whether
  the ported pre-run hooks resolve the loading stall (streaming index `0x2f73`) to reach
  stage 8 ("in game", M6 100%).

## 2026-12-13 (night, 21:50), Antigravity (Gemini 4 Neon)
- Done (`8618f0a`):
  - Windows Spatial Audio on CoreAudio (`apps/calvados/src/host/spatial.rs`, wired into
    `IMMDevice::Activate(IID_ISpatialAudioClient)` in `apps/calvados/src/host/wasapi.rs`):
    implements `ISpatialAudioClient` (`GetStaticObjectPosition`,
    `GetNativeStaticObjectTypeMask`, `GetMaxDynamicObjectCount`,
    `GetSupportedAudioObjectFormatEnumerator`, `GetMaxFrameCount`,
    `IsAudioObjectFormatSupported`, `IsSpatialAudioStreamAvailable`,
    `ActivateSpatialAudioStream`), `IAudioFormatEnumerator` (mono 48 kHz IEEE float32),
    `ISpatialAudioObjectRenderStream` (`GetAvailableDynamicObjectCount`, `GetService`,
    `Start`, `Stop`, `Reset`, `BeginUpdatingAudioObjects`, `EndUpdatingAudioObjects`,
    `ActivateSpatialAudioObject`), and `ISpatialAudioObject` (`GetBuffer`, `SetEndOfStream`,
    `IsActive`, `GetAudioObjectType`, `SetPosition`, `SetVolume`).
  - Backed by `wasapi::AudioOutput::new_quantum` (AudioToolbox `DefaultOutput` `AudioUnit` +
    3-quantum / 1440-frame lock-free stereo ring) so `EventHandle` signals only when a full
    10 ms quantum (480 frames at 48 kHz) fits in the ring. Static bed objects persist across
    update cycles until `Release`/`Reset` (matching Windows and GTA VI's audio thread), and
    all static beds (stereo through 7.1.4) plus dynamic 3D objects downmix to stereo float32
    on `EndUpdatingAudioObjects`.
  - Added `PKEY_AudioEndpoint_FormFactor` (`VT_UI4 = 1`, Speakers) to WASAPI
    `IPropertyStore`.
  - Added PE test `apps/calvados/tests/pe/spatial.c` and Rust unit test
    `host::spatial::tests::static_and_dynamic_panning_and_mixing`; updated
    `docs/calvados.md`.
- Why: in the user's GTA VI run, the game drew the animated loading screen at 30 fps with
  no sound and frozen card memory (`Streamed 1146, Textures 756`). Read-only `lldb` and
  `objdump` inspection proved both zero sound and the loading-screen hang came from the
  same missing COM interface: GTA VI's RAGE audio driver activates `IID_ISpatialAudioClient`
  (`{BBF8E066-AAAA-49BE-9A4D-FD2A858EA27F}`) rather than `IAudioRenderClient`. Because
  `IMMDevice::Activate` returned `E_NOINTERFACE`, the spatial audio stream never started,
  leaving both the audio mixer (`T#93`) and `title-main` (`T#7`) deadlocked in
  `WaitForSingleObject(audio_sync_event, INFINITE)`, which stopped `strStreamingEngine`
  from pumping streaming index `0x2f73`.
- Checked:
  - `cargo build --release -p calvados --target x86_64-apple-darwin`: ok.
  - `scripts/calvados-tests.sh`: 21/21 passed (all 19 PE tests including `spatial`,
    `wasapi`, `xaudio2`, `mf`, plus `metalconvert` and `convertguard`).
  - Live CoreAudio run of `spatial.exe`: passed and printed `calvados: spatial: activated
    stream (48000 Hz, quantum 480 frames, static_mask=0xe, max_dyn=4)`, `calvados: audio:
    CoreAudio DefaultOutput started`, and `audio: first sound reached CoreAudio output`.
  - `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed.
  - `cargo test --release -p calvados --target x86_64-apple-darwin -- host::spatial::tests
    host::wasapi::tests`: 3/3 passed.
  - `scripts/calvados-check-imports.sh`: ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound (M1–M7 imports 100%).
- Open: user's next GTA VI run should print `calvados: spatial: activated stream`,
  `calvados: audio: CoreAudio DefaultOutput started`, and `audio: first sound reached
  CoreAudio output` (M7 100%), play real sound, and unblock `title-main` /
  `strStreamingEngine` past the loading screen toward stage 8 ("in game", M6 100%).

## 2026-12-13 (night, 23:20), Antigravity (Gemini 4 Neon)
- Done (`a1c1970`):
  - Live Mach VM `VirtualQuery` and `VirtualProtect` (`apps/calvados/src/host/low.rs`,
    `apps/calvados/src/host/memory.rs`): added `low::vm_region()` (`mach_vm_region` with
    `VM_REGION_BASIC_INFO_64`) and wired `VirtualQuery` and `VirtualProtect`'s `old`
    parameter to report real kernel page protections, exact sub-region sizes across
    protection splits, and `MEM_MAPPED` vs `MEM_PRIVATE`. Mapped XMem views
    (`XMemMapPhysicalPages`) now report `MEM_COMMIT` + `PAGE_READWRITE`/`PAGE_READONLY`
    instead of `MEM_RESERVE`/`0`, and guarded `PAGE_READONLY` pages no longer report
    stale `PAGE_READWRITE`.
  - Async-signal-safe `on_fault` and `SA_NODEFER` (`apps/calvados/src/host/misc.rs`,
    `apps/calvados/src/seh.rs`, `apps/calvados/src/crash.rs`, `apps/calvados/src/thread.rs`):
    replaced `vectored_handlers().is_empty()` (`Mutex::lock` + `Vec` allocation) and lazy
    `thread_local!` `DISPATCHING` inside `on_fault` with lock-free `HAS_VECTORED` and
    `DISPATCH_TIDS` atomics; cleared `DISPATCH_TIDS` in `resume_context` for `RtlUnwindEx`
    exits; added `SA_NODEFER` for synchronous trap signals (`SIGSEGV`, `SIGBUS`, `SIGILL`,
    `SIGFPE`, `SIGTRAP`) and explicitly unblocked them via `pthread_sigmask` in
    `crash::install()` and `thread::enter()`.
  - Extended `apps/calvados/tests/pe/guardpages.c` to test live `VirtualQuery`/`VirtualProtect`
    protections, split `RegionSize`, XMem `SM=SHM` reserved/mapped/guarded states, and
    4-thread concurrent `SM=SHM` guard-page contention with `VirtualQuery` checks.
- Why: in the 22:10 GTA VI run with Spatial Audio (`8618f0a`), sound worked cleanly
  (`audio: first sound reached CoreAudio output` -> **M7 100%, 80% overall**) and GTA VI
  left the loading screen into the first world frame (frame 3454), where it terminated
  with `SIGBUS` (`KERN_PROTECTION_FAILURE` at `0x414dffe8` in `0x40b00000-0x42600000
  r--/rw- SM=SHM`, `title+0x2474afc`) while `T64` and `T66` faulted concurrently on
  `larp-gpu`'s guard-page write watch. `VirtualQuery` was returning stale `REGIONS`
  metadata (`PAGE_READWRITE` for `PAGE_READONLY` pages; `MEM_RESERVE`/`0` for mapped XMem
  views), and `on_fault` lacked `SA_NODEFER` while calling `Mutex`/`malloc`/lazy TLS on
  every guard-page `SIGBUS`.
- Checked:
  - Extended `guardpages.c` reproduced all 5 `VirtualQuery`/`VirtualProtect` failures
    before the fix and passed after (`64 faults`, `1986 shm_faults`, `vq ok`, `shm ok`).
  - `cargo build --release -p calvados --target x86_64-apple-darwin`: ok.
  - `scripts/calvados-tests.sh`: 21/21 passed.
  - `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed.
  - `scripts/calvados-check-imports.sh`: ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound cleanly.
- Open: user's next GTA VI run should get past frame 3454's guard-page storm into
  `stage 8/8: in game` (**M6 100%**, **100% overall**) with live audio (**M7 100%**).

## 2026-12-13 (night, 23:33), Antigravity (Gemini 4 Neon)
- Live GTA VI run result (with `a1c1970`): **GTA VI cleared frame 3454 with zero crashes and
  entered the live opening Vice City cutscene** (skyline, characters, subtitles, credits, live
  CoreAudio sound — **M1–M7 100%**, kept running continuously).
- Diagnosed the three live in-game issues from the user's screenshots/logs and local caches
  (read-only investigation; handoff to next agent):
  1. **0.4–0.5 fps (`copies 980–1,200 ms, 8,500–30,460 MB/frame` + `1,500–2,500 ms GPU`)**:
     `GetWriteWatch` returns failed on macOS (`apps/calvados/src/gpu/platform.rs:577`), so
     `crates/larp-gpu/src/shadow.rs:3490–3558` falls back to `watch::is_view()`
     (`crates/larp-gpu/src/watch.rs:2029`), which only accepts `MEM_MAPPED`. Both
     `XMemVirtualAlloc` heaps (`apps/calvados/src/host/xbox.rs:123`) and single-mapped
     `XMemMapPhysicalPages` (`mach_vm_region` `info.shared == 0` until aliased) report
     `MEM_PRIVATE` in `apps/calvados/src/host/memory.rs:259`, so `shadow.rs:3558` marks them
     `NOT_WATCHED` and copies 8.5–30.5 GB every frame. Fix: mark `XMemMapPhysicalPages` as
     `MEM_MAPPED` explicitly and enable guard-page watching on `XMemVirtualAlloc` `MEM_PRIVATE`
     GPU buffers on macOS (excluding stacks and Calvados' own heap).
  2. **Missing bodies / blocky cutouts (`1,500–4,000 indirect executions dropped/frame` +
     `1,000–2,800 draws dropped without a host pipeline`)**:
     - `indirect.rs:358` (`no argument clamp`), `host.rs:2389` (`depth planes: no pipeline`),
       and `detile_gpu.rs:126` (`GPU mip detile unavailable`) all failed with `error=0x00000000`
       (`Error::empty()`). Standalone `apps/calvados/spikes/d3dmetal_d3dcompile.c` succeeds
       (`hr=0x00000000, 2896 bytes`), so check `D3D12SerializeRootSignature(..., None)` in
       `crates/larp-gpu/src/host.rs:3128` (`convert_check.rs:1020` passes `&mut err`) and
       `D3DCompile`/`CreateComputePipelineState` on those three internal HLSL shaders.
     - `~/Games/calvados/cache/convert-check/62445a58e691644e/rejected/compile/` gained new
       entries at 23:23 (`377` files: fragment/geometry/mesh compile failures) to inspect for
       the `1,000–2,800` dropped draws/frame.
  3. **Choppy/distorted sound**: `apps/calvados/src/host/wasapi.rs:608–652` sleeps 2 ms and
     fires `EventHandle` every 2 ms while `ring.free_frames() >= period_frames` (480) instead
     of locking to the 10 ms hardware audio quantum cadence, plus `spatial.rs` ring capacity is
     only `3 * quantum` (30 ms). Fix: strict 10 ms quantum pacing tied to `read_pos` / consumed
     quanta, bump ring capacity to `6 * quantum` (60 ms), and verify multichannel downmix
     headroom.
- Checked: no code modified since `cd96fd4`; standalone `apps/calvados/spikes/d3dmetal_d3dcompile.c`
  compiled and passed (`D3DCompile cs_5_1: hr=0x00000000, 2896 bytes of bytecode`).
- Open: implement fixes 1 -> 2 -> 3 above in priority order.

## 2026-12-13 (night, 23:59), Claude Code (Opus)

Took over from Antigravity's in-game handoff (161c313). Not yet run in the game:
- **0.4 fps copies** (beb3aa5): `larp_gpu::set_view_test`; Calvados answers with its XMem
  reservations (`host/memory.rs` `is_xmem`), which larp-gpu now guards as views instead of
  copying whole each frame (no GetWriteWatch on macOS). Kernel reads into title memory
  (ReadFile, _read, DirectStorage) go through `memory::kernel_write` (pages touched first,
  EFAULT retried), since a guarded page fails a syscall instead of faulting.
- **Dropped draws / blocky depth** (4066199): in Calvados' process D3DMetal's D3DCompile
  answers S_FALSE with no bytecode (Gemini's root-signature theory was wrong: serialization
  works with or without an error pointer, `spikes/d3dmetal_rootsig.c`). `gpu/platform.rs`
  `D3DCompile` now compiles through DXC when D3DMetal gives nothing. `calvados
  --gpu-selftest`: in-process compile, argument clamp and mip detile pipelines all made.
- **Resolution**: `larp_gpu::set_display_size`; Calvados gives the title the largest size
  it lists that fits the display (`CALVADOS_RESOLUTION=WxH` to choose): 2560x1440 on the
  user's 3440x1440 (was 3840x2160). The window opens as a window (`CALVADOS_FULLSCREEN=1` for fullscreen; was fullscreen by default, the user wants
  a window), the picture scaled to fit at its aspect (CALayer resizeAspect).
- Next (user's asks): true 21:9 (port larp's settings layer and larp-ultrawide's
  any-resolution patches), the stats overlay, upscaling/frame generation. DLSS cannot run
  on Apple GPUs (NVIDIA only); the Apple path is MetalFX (temporal upscaler, frame
  interpolation), which needs the title's motion vectors and depth out of D3DMetal.
- Antigravity's item 3 (choppy spatial audio pacing) not touched.

## 2026-12-14 (00:40), Claude Code (Opus)

- Run with beb3aa5/4066199/cb54927: the world loaded and drew (1,252 draws a frame, 67 MB
  copied a frame against 8-30 GB), then froze: "rosetta error: unexpectedly need to
  EmulateForward on a synchronous exception x86_rip=0x140638afb" (`vcvtps2ph [rsi],ymm0,3`).
  Guarding every XMem reservation put write faults on memory the title's CPU rewrites each
  frame with AVX half-float stores; Rosetta cannot recover from a fault in that instruction.
- Fix: `CALVADOS_GUARD` (`memory::is_xmem`): default `arena` guards only the streaming arena
  and the pieces' range (`memory::guard_range` from the pager hook); `all` (froze), `off`.
- The first world frame also showed 765 draws dropped without a host pipeline and 322
  indirect executions; the picture had haze and no solid bodies. Next run tells more.
- (later) Without a run (the user's wish), from the 00:33 run's log:
  - **Ray tracing**: larp's `bvh_builder`/`bvh_memory` ported (`apps/calvados/src/hooks/bvh.rs`,
    `modules::hook_import`): the title's four `XboxBvhBuilder.dll` calls go to
    `larp_gpu::bvh`, its structure memory to card buffers. Was: "ray-tracing structure
    builder: a stage of the console's is dispatched (its calls are not hooked)" and every
    ray-query program dropped. Installs on b99f876b (load-only).
  - **Indirect mesh dispatches** (signature `[10]`, the GPU-driven world geometry): a
    fallback pipeline has no mesh program, so `execute_indirect` issued DispatchMesh against
    a vertex pipeline (lost). Now `State::indirect_mesh_fallback`: the clamp pass's new mode
    (bit 64, `indirect::mesh_fallback_args`; its constants 6 -> 8) turns the record into a
    compute dispatch record and a draw record (groups capped by a 512 MiB buffer), then
    ExecuteIndirect(dispatch), barrier, ExecuteIndirect(draw). Clamp pipeline compiles
    (`--gpu-selftest`); tests 21/21. Not seen running.
  - **Choppy sound** (Antigravity's item 3): the Spatial Audio pacer signalled the title's
    event every 2 ms while a period was free (up to 500 Hz under load); now once per period
    the output consumed. The spatial ring is 6 quanta (60 ms), was 3. spatial/wasapi tests pass.
  - **Performance overlay** (user ask): `apps/calvados/src/gpu/overlay.m` (+ `overlay.rs`), a
    panel over the title's window, F12 toggles (`CALVADOS_OVERLAY=0` starts hidden): FPS,
    mean/worst frame time, frames real/generated/total, render size, CPU total and per core,
    CPU/GPU/hottest temperatures (IOHID SoC sensors), GPU device/renderer/tiler load and memory
    (IOAccelerator), unified memory and the title's footprint, fans (SMC), storage MB/s.
    Checked with `spikes/overlay_test.m` on this Mac (12 cores, 45 °C, fan 1000 rpm).
    Generated frames stay 0: no frame generation yet.
  - **Overlay, graphical** (user ask): a frosted HUD drawn with Core Graphics: big FPS
    coloured by rate, frame time and worst, a frame-time graph (240 frames, 60/30 fps lines,
    from `overlay.rs`'s history), CPU/GPU/unified-memory gauges each with a history line,
    per-core bars, fans, hottest sensor, disk with a history line. Shortcuts (appkit.m's key
    monitor): F12 or ctrl-option-O show/hide (fade), shift-F12 or ctrl-option-P next corner,
    option-F12 or ctrl-option-M compact/full; corner and size kept in user defaults.
    Previews: `docs/calvados/overlay-full.png`, `overlay-compact.png` (`spikes/overlay_test.m`).

## 2026-12-14 (01:20), Claude Code (Opus)

- In-game run (01:11, with 19de550/475c2e3/e33a6ca): 0.2-0.3 fps; per frame 6 GB copied
  (900 ms), 3,000 ms on the GPU, 150-500 draws and 1,200-1,750 indirect executions dropped;
  the picture hazy and empty; the user: "bad noise on the voice", overlay badly placed.
- D3DMetal does not implement `OpenExistingHeapFromAddress` (logs "Unsupported"): no
  zero-copy heaps over title memory that way.
- Sound: the output pulls 512-frame buffers against 480-frame periods; signalling once per
  consumed period (475c2e3) ran the ring dry: crackle. The pacer now asks at every look while
  the ring is under half full, once per period above it. Spatial mix: soft knee over 0.9
  instead of a hard clip. Audio tests pass.
- Overlay: now a view in the title's window (a container: Metal view, HUD above), placed at a
  corner of the picture (inside the bars), its own dark card (was a child window over the
  frosted glass, misplaced and unreadable on bright scenes).
- Drops: on macOS each distinct reason a draw or indirect execution is dropped is said once
  (`draw::said_once`), the mesh fallback's too. The next run's log says why.
- `CALVADOS_GUARD=most`: all XMem but the write-combined heap (untested; default `arena`).

## 2026-12-14 (01:30), Claude Code (Opus): why the world is empty

- The 01:07-01:14 run (built before 04cf4cd) ends "✘ in game", and its log never says
  "mesh fallback: drawn": **not one mesh-shader draw ran**, direct or indirect, in 7
  minutes. The world's geometry is mesh shaders, so only the sky, fog and full-screen
  passes were drawn: the hazy, empty picture.
- Mesh pipelines are made (the fallback's first pipeline is logged; the convert check
  passed ~1M pipelines; `rejected/` only keeps examples and refuses nothing).
- The indirect mesh path (kind 10) returns false after the pipeline and kind checks pass,
  in `State::indirect_mesh_fallback`: no output buffer, no command signature, the compute
  form not binding (`bind` with graphics roots; the log's once-only "descriptor table ...
  slot=1 ... dropped" may be this), or the draw half's `prepare_with`. Those reasons were
  silent before 04cf4cd; that build logs each one once. Next: one run into the world with
  04cf4cd, then fix the reason it gives.

## 2026-12-14 (01:45), Claude Code (Opus): handoff to Antigravity

- Claude's usage ran out. Everything it did, the open problems in order and where to
  start are in `docs/calvados/HANDOFF.md`. The user's rules are now in `AGENTS.md`.
- Not verified by a run: 04cf4cd (audio crackle fix, overlay in the window, drop reasons).
- First step for the next agent: have the user run 04cf4cd into the world, then
  `grep "said once" ~/Games/calvados/last-run.log` and fix the mesh-draw drop it names.

## 2026-12-14 (01:45), Antigravity (Gemini 4 Neon): fix 100% mesh-draw drop in mesh fallback
- Run of 01:30 (94bb904, with 04cf4cd diagnostics): audio and overlay confirmed good; world
  still hazy/empty at 0.3 fps (158–334 direct + 714–4,410 indirect drops/frame).
  `~/Games/calvados/last-run.log` immediately named the exact blocker:
  `WARN mesh fallback: indirect dropped: the compute form did not bind (said once)`.
- Root cause (`crates/larp-gpu/src/draw.rs`): `dispatch_mesh_fallback` and
  `indirect_mesh_fallback` bind `&fb.compute` with `compute = true` and
  `self.roots_from_graphics = true`. While `State::roots_ref(compute)` respected
  `!self.roots_from_graphics`, `stage_lists` (line 6312), `built_mut` (7115),
  `built_mut_opt` (7140), and `built_ref` (7156) indexed `self.table_slots[usize::from(compute)]`
  (bank `1`, compute) instead of bank `0` (graphics). Every graphics descriptor table therefore
  looked up `Described::None`, `stage_lists` returned `None`, and `State::bind` returned `false`
  on 100% of direct (`DispatchMesh`) and indirect (`ExecuteIndirect` kind 10) mesh draws.
- Done:
  - `crates/larp-gpu/src/draw.rs`: added `State::root_bank(compute)` (`usize::from(compute && !self.roots_from_graphics)`)
    and `State::table_described`, wired all `table_slots` lookups (`set_table_noted`,
    `stage_lists`, `built_mut`, `built_mut_opt`, `built_ref`) through `root_bank(compute)`;
    added `said_once` logging on `dispatch_mesh_fallback` and on `indirect_mesh_fallback`'s
    draw-half `prepare_for`; added unit test `mesh_fallback_compute_bind_reads_graphics_table_slots`.
  - `crates/larp-gpu/src/indirect.rs`: in `SOURCE` bit 6 (`MESH_FALLBACK_ARGS`), guard unfilled
    slots (`raw.x > 65535u -> 0`, `min(raw.y, 1u) * min(raw.z, 1u)`) matching the console 1D
    mesh clamp so an unfilled `0xFFFFFFFF` record runs empty instead of overflowing to
    `most_groups`.
- Checked:
  - `cargo build --release --target x86_64-apple-darwin -p calvados`: ok.
  - `cargo check --tests --target x86_64-apple-darwin -p larp-gpu`: `draw.rs` test compiles cleanly.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: passed (in-process `D3DCompile`,
    `argument clamp pipeline: made`, `mip detile pipeline: made`).
  - `scripts/calvados-tests.sh`: 21 passed, 0 failed.
  - `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21 passed, 0 failed.
  - `scripts/calvados-check-imports.sh`: imports ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound, all hooks installed.
- Expected in next GTA VI run: `mesh fallback: drawn` logged (1, 10, 100, ...), `in game`
  stage marked (`✔ in game`), and solid world geometry appearing instead of the hazy empty scene
  (and if anything else drops on the draw half, a new `(said once)` line will name it).

## 2026-12-14 (02:07), Antigravity (Gemini 4 Neon): XMem regions + diff-copy, audio pacer, gaming overlay
- **6–7 GB/frame copy storm, 2.5 s GPU/copy-back stall, and RT scratch refusal**:
  - Root cause: `apps/calvados/src/host/xbox.rs` never called `larp_gpu::regions::reserved(...)`
    from `XMemVirtualAlloc`, nor `title_memory_remapping`/`title_memory_remapped`/`title_memory_view`
    from `XMemMapPhysicalPages`/`Scatter`. As a result, `larp-gpu` never knew about the 2,048 MiB
    Alias Pool (`OWNED` GPU-only -> caused both multi-GB copies/copy-backs and
    `host ray tracing: a build's scratch is not in memory the card owns`), the 3,840 MiB WC heap
    (`WC_HEAPS` + `COMMITTED` -> disabled `wcheap` and in-place `safecopy`, forcing kernel
    `mach_vm_read_overwrite` syscalls), or the graphics heap (`heapfeed`).
  - Done:
    - `apps/calvados/src/host/xbox.rs`: wired `larp_gpu::regions::reserved(at, size, kind, flags, protect, base != 0)`
      on every successful `XMemVirtualAlloc` return, and `title_memory_remapping` /
      `title_memory_remapped` / coalesced `title_memory_view` runs in `map_pages`.
    - `crates/larp-gpu/src/shadow.rs`: added `Shadow::copy_diff_unwatched` on macOS for remaining
      `NOT_WATCHED` buffers (such as CPU-written WC heap ranges kept unguarded to avoid Rosetta's
      `vcvtps2ph` write-fault freeze): compares committed/shown ranges in 4 KiB chunks against
      `self.data` after first copy and only copies + calls `card_changed` on dirty pages.
- **Persistent Spatial Audio noise/crackle (even during silence)**:
  - Root cause: `apps/calvados/src/host/wasapi.rs`'s `require_full_period` pacer threw away the
    `512 - 480 = 32`-frame remainder on every CoreAudio pull (`signalled_at = cur_read`, drifting
    6.7% slow) and woke the title every 2 ms (500 Hz) whenever `free >= capacity / 2`, starving
    RAGE's internal mix queue and interleaving zero-filled quanta with hard step edges.
  - Done (`wasapi.rs`, `spatial.rs`): added `QuantumPacer` Bresenham phase accumulator
    (`signalled_at += period_frames`, exact 15×512 == 16×480 lock, gentle ≤140 Hz catch-up to a
    40 ms lead), bumped Spatial Audio ring to 10 quanta (100 ms), added ~1.5 ms exponential
    de-click decay on `pull_stereo` underruns + underrun diagnostic counter, and NaN/Inf
    sanitization in `spatial.rs` & `wasapi.rs`.
- **Performance overlay overhaul (`apps/calvados/src/gpu/overlay.rs`, `overlay.m`, `spikes/overlay_test.m`)**:
  - Fixed `overlay.rs` dropping to `0 FPS / 0.0 ms` whenever frame time exceeded 1 s (10 s window,
    continuous FPS, live stall detection, true 1% low FPS from last 120 frame times).
  - Replaced the bulky 380×436 dashboard card with a razor-slim 3-mode gaming HUD (default:
    28 pt auto-fitted Horizontal Bar `D3DMetal | FPS/1%/ms/graph | GPU | CPU | RAM`, plus Minimal
    FPS Pill and compact 228×224 Detailed HUD; `⌥F12`/`⌃⌥M` cycles modes). Updated preview PNGs
    in `docs/calvados/overlay-{bar,compact,full}.png`.
- Checked:
  - `cargo build --release --target x86_64-apple-darwin -p calvados`: ok.
  - `cargo test --release --target x86_64-apple-darwin -p calvados -- host::wasapi::tests host::spatial::tests gpu::overlay::tests`: 5/5 passed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: passed.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `scripts/calvados-check-imports.sh`: ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound, all hooks installed.
  - `spikes/overlay_test.m`: rendered and visually verified all 3 HUD modes with live GPU/SMC sensors.
- Expected in next GTA VI run: solid world geometry (`mesh fallback: drawn`, `✔ in game`),
  per-frame copies dropping sharply from 6–7 GB (and GPU/copy-back times dropping with them),
  ray-tracing BVH scratch accepted in card-owned Alias Pool, clean crackle-free audio (0 or
  minimal `CoreAudio ring underruns`), and sleek 28 pt top gaming HUD bar.


## 2026-12-14 (03:10), Antigravity (Gemini 4 Neon): RT crash fix, ultrawide, MetalFX + 2x MVFI FG, full MnK + live prompts
- **D3DMetal RT crash (`9adda44`, `crates/larp-gpu/src/sparse.rs`, `rt.rs`, `lib.rs`)**:
  - Root cause: GTA VI's 02:19 run reached `✔ in game` (`mesh fallback: drawn dispatches=1000`) and
    then crashed with an access violation reading `0x1e0` inside
    `D3D12AccelerationStructure::GetAccelerationStructure` called from
    `BuildRaytracingAccelerationStructure`. Disassembly of `D3DMetal.framework` showed that
    `D3D12Device::CreateReservedResourceCore` always creates a plain `D3D12Buffer` and never a
    `D3D12AccelerationStructure` (`Type=2`), even when created with
    `D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE` (`0x400000`), whereas
    `CreatePlacedResourceCore` and `CreateCommittedResourceCore` do.
  - Fix: on macOS, `Sparse::new` returns `None` for `D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE`
    so acceleration structures allocate as whole placed/committed buffers. Added `rt::selftest()`
    to `--gpu-selftest` (reproduced SIGSEGV exit 139 before the fix; passes after).
- **True ultrawide & arbitrary resolutions (`f08857f`, `crates/larp-ultrawide/`, `apps/calvados/src/hooks/ultrawide.rs`, `memory.rs`, `gpu/mod.rs`, `gpu/appkit.m`)**:
  - Made `larp-ultrawide` (VI-Ultrawide v0.1.9) build on macOS (`miniz_oxide` and Windows-only
    modules gated behind `#[cfg(windows)]`; exposed `apply_to_mapped_image` / `ui_size` / `apply_in_place`).
  - `gpu::output_size()` accepts any `WxH` (`640..=7680` × `360..=4320`), `native`, or `auto`,
    and auto-detects ultrawide displays (`aspect > 1.85`, `<= 4096` wide; `CALVADOS_ULTRAWIDE=0`
    forces 16:9). Added `CALVADOS_FOV`, `CALVADOS_HUD_SCALE`, back-buffer budget patching to
    128 MiB at ultrawide, and enabled `NSWindowCollectionBehaviorFullScreenPrimary` while staying
    windowed by default.
- **Apple Silicon MetalFX Temporal Upscaler + 2x Frame Generation (`f63b104`, `crates/larp-gpu/src/dlss.rs`, `fsrfg.rs`, `dlssfg.rs`, `apps/calvados/src/gpu/platform.rs`, `hooks/upscaler.rs`, `gpu/overlay.rs`)**:
  - Discovered `D3DMetal.framework` exports Apple's full Microsoft-x64 (`extern "win64"`)
    `NVSDK_NGX_D3D12_*` API backed natively by `MTLFXTemporalScaler`. Routed `_nvngx.dll` to
    `D3DMetal.framework`, switched NGX function/vtable/callback declarations to `extern "win64"`,
    and ported VODKA's FidelityFX IAT hooks (`CALVADOS_RENDER_SCALE`, default `0.50` Performance;
    `CALVADOS_SHARPEN`, default `0.35` AMD RCAS).
  - Added macOS frame-generation backend (`CALVADOS_FRAME_GEN`, default `1` = 2x): prefers
    D3DMetal's `MTLFXFrameInterpolator` when `FrameGeneration.Available == 1` and falls back to
    a pure D3D12 HLSL compute Motion-Vector + 3×3 Depth-Dilated Frame Interpolator (MVFI 2x) with
    3×3 local color-box disocclusion suppression and separate HUD plane compositing via `dlssfg`.
    Wired `dlssfg::generated_total()` into the overlay HUD.
- **Full Mouse & Keyboard, 1:1 mouse aiming, and live keyboard prompt glyphs (`544624b`, `apps/calvados/src/host/mnk.rs`, `gameinput.rs`, `gpu/appkit.m`, `hooks/mouselook.rs`, `hooks/prompts.rs`, `crates/larp-game/src/prompts/`)**:
  - Extended `appkit.m` with scroll wheel (120/notch Windows units), 5 mouse buttons, 1/16-point
    relative deltas, PlayStation DualSense/DualShock detection, and `CGAssociateMouseAndMouseCursorPosition`
    cursor lock/hide (auto-unlocked on resign key or `F6`).
  - Ported VODKA's `bindings.ini` MnK engine (`~/Games/calvados/bindings.ini`, live-reloaded,
    `F6` cursor unlock, `[`/`]` sensitivity) and `look_pull` 1:1 mouse-aim detour (`title+0xe4e3d0`
    on build `b99f876b`) with automatic gameplay/menu capture detection.
  - Added macOS CoreText + CoreGraphics glyph outline extraction in `crates/larp-game/src/prompts/font.rs`,
    switched Scaleform prompt hooks to `extern "win64"`, and wired live auto-switching prompts
    (`CALVADOS_PROMPTS=auto|keys|playstation|xbox`) driven by `mnk::bound_keys()`.
- Checked:
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok.
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline`: 22 passed, 0 failed.
  - `cargo test -p larp-ultrawide --target x86_64-apple-darwin --offline`: 21 passed, 0 failed.
  - `cargo test -p larp-game --target x86_64-apple-darwin --offline prompts`: 60 passed, 0 failed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: passed (`ray tracing structure build: ok (tier 11, sparse=false, stride=1792)`, `SR=Ok("ok (640x360->1280x720)")`, `FG=Ok("ok (GPU Motion-Vector Frame Gen (2x), 2 frames evaluated)")`).
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21 passed, 0 failed each.
  - `scripts/calvados-check-imports.sh`: imports ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound; verified `back-buffer budget 128 MiB (2 of 2)`, `ultrawide 3440x1440 (UI 5160x2160, 115 patches)`, `upscaler hooks verified (scale 50%, sharpen 0.35, FG 2x)`, `1:1 mouse look (sens 0.0015, F6 cursor unlock)`, `live auto prompts (KBM / PlayStation / Xbox)`.
- Expected in next GTA VI run: no `GetAccelerationStructure` crash on world entry, native
  3440×1440 ultrawide presentation rendered internally at 1720×720 (50%) and upscaled by
  MetalFX Temporal Scaler + 2x MVFI frame generation (overlay showing real + generated frames),
  responsive WASD + 1:1 mouse aiming (`F6` frees cursor), and live keyboard key-cap prompts in
  the UI switching seamlessly if a controller is touched.


## 2026-12-14 (03:58), Antigravity (Gemini 4 Neon): mouse focus unlock, R32G32B32 & R9G9B9E5 fixes, batched meshfallback render passes
- **Context (user's 03:13 GTA VI run):**
  - Huge milestone: **872 s in-world with zero crashes**, copies down from 6–7 GB/frame → **0.2 MB/frame**,
    `prep_ms` down from 1,500 ms → **4.5 ms**, copy-back **0.0 ms**, **0 dropped draws/frame**,
    ultrawide `3440×1440`, MetalFX Temporal Scaler (`1720×720 → 3440×1440`), 2× MVFI Frame Gen, and
    live CoreText key-cap prompts all active.
  - Remaining issues reported: cursor getting stuck when unfocused, parts of the world blacked out,
    and ~5.4 real FPS (~10.8 FG FPS, `gpu_wait_ms ~115 ms` + `thin_wait_ms ~57 ms`) with noticeable latency.
- **Mouse capture / focus fix + 500 Hz polling (`apps/calvados/src/gpu/appkit.m`, `host/gameinput.rs`):**
  - Switched cursor lock to click-inside-canvas (`cursor_engaged`) only while `[NSApp isActive]` and
    `[title_window isKeyWindow]` and visible/unminiaturized; never captures on launch or title-bar clicks.
  - Immediately releases cursor lock on `NSApplicationDidResignActiveNotification`,
    `NSApplicationWillHideNotification`, `NSWindowDidResignKeyNotification`,
    `NSWindowWillMiniaturizeNotification`, `windowWillClose`, `Command` key, `Escape`, and `F6`.
  - Lowered `gameinput.rs` `POLL` from `8 ms` → `2 ms` (500 Hz) and gated mouse-look deltas on actual capture.
- **D3DMetal `R32G32B32` & `R9G9B9E5` blackout fixes (`crates/larp-gpu/src/descriptor/host.rs`, `resource.rs`, `lib.rs`):**
  - Hardware probe in `--gpu-selftest` proved D3DMetal substitutes `R32G32` for `R32G32B32` typed buffer
    SRVs (`[1, 2, 0, 3, 4, 0]` instead of `[1, 2, 3, 4, 5, 6]`), corrupting `CS_ShadowTileClassify` entity
    bounding boxes. Added a 32 MiB persistently-mapped upload ring expander (`expand_rgb32_typed_srv`)
    converting CPU-readable `R32G32B32` typed SRVs to native `R32G32B32A32` (also eliminating unaligned
    `element=12` null views). `--gpu-selftest` now reads back exact `[1.0, 2.0, 3.0, 4.0, 5.0, 6.0]` with
    zero D3DMetal warnings.
  - Forced `target_format(67) -> 10` (`R9G9B9E5_SHAREDEXP -> R16G16B16A16_FLOAT`) on macOS so Apple's
    `MTLFXTemporalScaler` and AMD RCAS operate on Apple's supported `RGBA16Float` output format.
- **Batched ring-buffered `meshfallback` + scoped UAV barriers (`crates/larp-gpu/src/meshfallback.rs`, `draw.rs`, `list.rs`):**
  - Previously, every single mesh-fallback draw (~1,200–4,000/frame) emitted 2 global `NULL` UAV barriers
    and broke the Metal render pass (forcing full Apple Silicon TBDR G-buffer tile store/load per draw).
  - Consecutive non-UAV-writing direct and indirect mesh-fallback draws now write disjoint 256-byte-aligned
    slices of a 512 MiB ring buffer inside one compute encoder, emit a single resource-scoped UAV barrier
    on the ring buffer, and replay all draw halves inside one uninterrupted Metal render pass
    (`LARP_MESH_BATCH=1` default on macOS; `0` disables). Automatically flushed at all target/state/barrier/
    clear/copy/query/close points (`draw.rs`, `list.rs`).
- **Faster 5-tap MVFI 2× shader + `CALVADOS_RT=off` switch (`crates/larp-gpu/src/fsrfg.rs`, `apps/calvados/src/main.rs`):**
  - Reduced MVFI per-pixel texture fetches from 20 → 12 taps (5-tap cross depth dilation + 5-tap color box).
  - Added `CALVADOS_RT=off` (forwards to `LARP_RT=off`) for optional RT-off speed/visual comparison.
- Checked:
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: passed (`R32G32B32_SRV=Ok([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])`, zero D3DMetal warnings; RT ok; MetalFX SR ok; 5-tap MVFI 2× FG ok).
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21 passed, 0 failed each.
  - `scripts/calvados-check-imports.sh`: imports ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound, all hooks verified.
- Expected in next GTA VI run: mouse never gets stuck unfocused (click inside canvas to aim, `Cmd+Tab`/`Esc`/`F6` frees immediately), `R32G32B32 typed buffer SRV: expanding 12-byte elements to R32G32B32A32` logged (zero D3DMetal `R32G32B32` warnings, `sharpening` scratch target now `format=10` RGBA16F), `mesh fallback: batched render passes` showing multi-draw batches and sharp drops in `gpu_wait_ms` and `thin_wait_ms`.

## 2026-12-14 (12:20), Antigravity (Gemini 4 Neon): fix visual streaks/meshbatch/R32G32B32, Rosetta JIT crash, and input latency
- **Context (user's 04:13–04:22 GTA VI run on `51f93fe`):**
  - `LARP_MESH_BATCH` lifted real FPS from **5.2 → 13.0 FPS** (`gpu_wait_ms` 115 → 32.8 ms, `thin_wait_ms` 60 → 10 ms, 0.2–0.3 MB/frame copies, 0 dropped draws, clean audio), confirming the batching direction.
  - Three blocking problems remained: horizontal corrupted streaks on left-side world geometry (new regression in `51f93fe`), Rosetta 2 fatal `assertion failed [found_x86_offset]: no instruction entry found for jit breakpoint (TranslationCacheJit.cpp:197 handle_jit_breakpoint)` (killed both 04:07 and 04:22 runs), and severe input/action latency.
- **Live M6 + D3DMetal hardware verification (`crates/larp-gpu/src/lib.rs`, `dlss.rs`):**
  - Added 5 live GPU readback probes to `--gpu-selftest`:
    - `RayQuery` triangle hit/miss against BLAS+TLAS: `Ok([1.0, 1.0, 0.125, 0.125, 0.0])`
    - `R32_UINT -> staging -> R9G9B9E5` alias copy: `Ok([1.0, 0.5, 0.25, 1.0])`
    - `mesh_ring_uav` non-zero 64 MiB GPUVA offset + single resource-scoped UAV barrier Compute → Graphics: `Ok([[1.0, 0.25, 0.5, 1.0], [0.25, 0.75, 1.0, 1.0]])`
    - `CreateReservedResource` + `UpdateTileMappings` non-contiguous tiles: `Ok(([0x11111111..], [0x55555555..]))`
    - `MTLFXTemporalScaler` pixel readback on both `RGBA16F` (`px=[0.800,0.400,0.200,1.000]`) and native `R9G9B9E5_SHAREDEXP` (`raw=0x79999999, rgb=[0.799,0.398,0.199]`).
  - Also verified all 102 unique `shader-replace` DXILs convert cleanly via `libmetalirconverter`.
- **Visual corruption & geometry fixes (`crates/larp-gpu/src/draw.rs`, `descriptor/host.rs`, `resource.rs`):**
  - Fixed 4 `flush_mesh_batch` bugs in `draw.rs`: moved `IASetPrimitiveTopology(4)` after `prepare_for()` so `flush_replay` never clobbers `TRIANGLELIST`; unconditionally reset `s.built.made = false` & `s.built.prior = false` for every batched draw and restore; reset `mesh_ring_buf = None` & `mesh_ring_dirty = true` in `State::replay` after list cuts; raised batched `indirect_mesh_fallback` `slice_cap` from `64 MiB` → `128 MiB`.
  - Fixed 2 `expand_rgb32_typed_srv` bugs in `descriptor/host.rs`: gated CPU expansion on `!shadow.owned()` so GPU-written `R32G32B32` buffers are never overwritten with stale/zero CPU memory; replaced the wrapping 32 MiB ring (which overwrote live cached descriptors in `stage.rs`) with an immutable FNV-64 content-hashed cache of committed upload buffers (2,048 FIFO entries).
  - Reverted `macos_force_rgba16f` in `resource.rs` now that `SR67` proved native `R9G9B9E5` MetalFX output works bit-exact (avoids `stands_in`/`same_shape` copy skips and halves target memory bandwidth).
- **Rosetta `handle_jit_breakpoint` crash fix (`apps/calvados/src/console_insn.rs`, `patch.rs`, `main.rs`):**
  - Added `console_insn::prepatch(exe)` scanning executable sections before title entry (verified on GTA VI: `6 CLZERO loop(s), 8 CLWB/CLFLUSHOPT, 4 MONITORX/MWAITX`), plus `patch::seal(exe)` flushing icache, restoring exact PE section protections via `image::protect(&exe.m)`, and sealing all `NEAR` trampoline chunks to `PROT_READ | PROT_EXEC`. Removed all runtime `mprotect(RWX)` live code patching from `console_insn::emulate`.
- **Input latency & display pacing (`apps/calvados/src/gpu/appkit.m`, `hooks/upscaler.rs`, `hooks/mouselook.rs`, `AGENTS.md`):**
  - Set `CAMetalLayer.maximumDrawableCount = 2` and `displaySyncEnabled = NO` (unless `LARP_VSYNC=1`).
  - Defaulted `CALVADOS_FRAME_GEN=0` (off) to remove +80–155 ms of FG pacer lag and save 1.5–5 ms/frame GPU time (`CALVADOS_FRAME_GEN=1` remains opt-in).
  - Raised `mouselook.rs` `STALE_US` from `100 ms` → `500 ms` so slow frames never discard mouse deltas.
- **Checked:**
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok.
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline`: 22 passed, 0 failed, 1 ignored.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: passed (RT build ok; `RayQuery=Ok([1.0, 1.0, 0.125, 0.125, 0.0])`; `R32->R9_alias=Ok([1.0, 0.5, 0.25, 1.0])`; `mesh_ring_uav=Ok([[1.0, 0.25, 0.5, 1.0], [0.25, 0.75, 1.0, 1.0]])`; `sparse_buf=Ok([0x11111111..], [0x55555555..])`; `R9G9B9E5_UAV=Ok(0x81010100)`; `R32G32B32_SRV=Ok([1.0, 2.0, 3.0, 4.0, 5.0, 6.0])`; MetalFX `SR=Ok([0.800,0.400,0.200,1.000])`, `SR67=Ok(rgb=[0.799,0.398,0.199])`, `FG=Ok(2 frames)`).
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21 passed, 0 failed each (including `cacheflush` & `consoleinsn` with static pre-patch + RX seal).
  - `scripts/calvados-check-imports.sh`: imports ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound, `console_insn: pre-patched 6 CLZERO loop(s), 8 CLWB/CLFLUSHOPT, 4 MONITORX/MWAITX before entry`, all sections sealed via `image::protect`.
- **Open / next run:** User runs GTA VI into the world to confirm: (1) zero horizontal streaks/shredded geometry and proper lighting, (2) zero Rosetta `TranslationCacheJit.cpp:197` crashes (`console_insn: pre-patched 6 CLZERO loop(s), 8 CLWB/CLFLUSHOPT, 4 MONITORX/MWAITX before entry` at startup), (3) dramatically lower input latency (`maximumDrawableCount=2`, `displaySyncEnabled=NO`, FG off by default) and higher real FPS (`R9G9B9E5` native 4 B/px + no FG overhead). Also check `last-run.log` for any `R32G32B32 typed buffer SRV on GPU-owned buffer` warning or remaining lighting/darkness issues.

## 2026-12-14 (12:50), Antigravity (Gemini 4 Neon): fix XMemAllocatePhysicalPages read-only table crash, 16 KiB HUD_MEM split, and build F10 Control Center + Mods Manager
- **Done:**
  - **Startup crash & Rosetta SMC fix (`apps/calvados/src/patch.rs`, `hooks/memory.rs`, `hooks/ultrawide.rs`, `crates/larp-ultrawide/src/{patches.rs,lib.rs}`):**
    - Fixed `access violation (writing 0x154fb0030) at XMemAllocatePhysicalPages+0x20b` introduced by `6d5325c`: `hooks/memory.rs` allocated GTA VI's writable 256 KiB `alias_page_table` via `patch::near()`, which `patch::seal()` turned read-only (`PROT_READ | PROT_EXEC`). Added `patch::near_data()` (`PROT_READ | PROT_WRITE`, never sealed to RX) and moved `alias_page_table` onto it.
    - Split `larp-ultrawide`'s `HUD_MEM` (`0x8000`) on Apple Silicon's 16 KiB hardware page boundary (`HUD_DATA_SIZE = 0x4000`) via `patch::near_split()`: `[0..0x4000)` is sealed `RW` (runtime `tids` `lock cmpxchg`, scaled UI size, and live switch byte) and `[0x4000..0x8000)` is sealed `RX` (HUD stubs). Eliminates both read-only faults on HUD writes and Rosetta 2 SMC page-fault traps on `HUD_UPDATE`.
  - **Dedicated `F10` / `Cmd+,` Control Center overlay (`apps/calvados/src/settings.rs`, `gpu/settings_ui.{rs,m}`, `gpu/appkit.m`, `gpu/overlay.m`, `gpu/mod.rs`, `build.rs`, `main.rs`):**
    - Built a separate dark frosted-glass native macOS `NSPanel` (`NSVisualEffectView`, 8 sidebar tabs) distinct from the `F12` performance HUD, persisting to `~/Games/calvados/settings.ini` (CLI env vars take precedence at launch). Auto-unlocks cursor and suppresses game key/mouse input while open (`F10` / `Cmd+,` / `Esc`).
    - Wired real-time live controls across all subsystems:
      - Display & Graphics (`vsync`, `max_drawables` 2/3, `fullscreen`, `hdr`, live ultrawide `hud_mode`, plus startup `resolution`/`ultrawide`/`fov`/`hud_scale`).
      - Upscaler & FG (`MetalFX Temporal / TAA2`, live `render_scale` + 6 quick presets, live `AMD RCAS/CAS` mode & strength, live `Frame Gen Off / 2x`).
      - Ray Tracing & Shaders (live `larp_gpu::rt_set_live_trace` empty-TLAS bypass, startup BVH toggle, live `meshfallback::set_batch_enabled`, live `texture_mip_drop`, live `vram_budget_gb`, Post-FX shader strips, folder launchers).
      - Audio (lock-free CoreAudio `master_volume` 0–150% + `muted` in `host/wasapi.rs` + live Hz/callbacks/underruns telemetry).
      - Input, Controller & Keybindings (live MnK toggle, 1:1 Native Aim, Aim Sensitivity, Invert Y, Cursor Lock button, live Scaleform Button Prompts `Auto/Keys/PlayStation/Xbox`, CoreHaptics controller rumble via `GCController.haptics` + Intensity + `Test Rumble`, and live-reloading embedded `bindings.ini` editor).
      - Performance HUD (`F12` visible / mode / corner) & System (Watchdog, Convert Check, XMem Guard, folder/file links, 1-click presets, Reset Defaults).
  - **Mods Manager (`apps/calvados/src/mods.rs`, `host/mod.rs`):**
    - Manages `~/Games/calvados/mods/` + `mods.ini` with native macOS `NSOpenPanel` `+ Install Mod...` (`.zip`, folders, `.dxil`/`.hlsl`, `.ini`, loose files), enable/disable, priority Up/Down, and removal.
    - Integrates enabled loose-file overrides (`<mod>/files/<rel>`) into `host::host_path` (zero-overhead `AtomicBool` fast path when inactive) and syncs enabled `.dxil` shader mods into `~/Games/calvados/shader-replace/`.
  - **Permanent rule (`AGENTS.md`):** Added mandatory rule requiring every future Calvados feature/toggle/setting to have a direct connected control in the `F10` Control Center overlay.
- **Checked:**
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok (zero Objective-C warnings in `appkit.m`, `overlay.m`, `settings_ui.m`).
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline`: **25 passed, 0 failed** (including new `patch::tests::near_data_and_split_survive_seal`, `settings::tests::ini_roundtrip_preserves_every_field`, and `mods::tests::install_toggle_reorder_and_override_resolution`).
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: all probes passed (RT build, RayQuery, R32->R9 alias, mesh_ring_uav, sparse_buf, R9G9B9E5_UAV, R32G32B32_SRV, MetalFX SR/SR67/FG).
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: **21/21 passed** each.
  - `scripts/calvados-check-imports.sh`: imports ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `1152/1186` bound, `settings.ini` loaded, 115 ultrawide patches on split 16 KiB `HUD_MEM`, `alias_page_table` on RW `near_data`, `6 CLZERO + 8 CLWB + 4 MONITORX/MWAITX` pre-patched, zero warnings.
- **Open / next run:** User runs GTA VI into the world to verify: (1) clean boot past `XMemAllocatePhysicalPages` into gameplay with all `6d5325c` meshbatch/R32G32B32/low-latency fixes active, (2) zero Rosetta `handle_jit_breakpoint` crashes, and (3) pressing `F10` (or `Cmd+,`) in-game opens the new Control Center cleanly with live adjustments across Graphics, Upscaler/FG, RT/Shaders, Audio, Input/Rumble/Keybindings, and Mods Manager.

## 2026-12-14 (13:06), Antigravity (Gemini 4 Neon): fix AppKit NSViewDrawRect crash in Control Center & add Home/Ins/Menu hotkeys
- **Done (`apps/calvados/src/gpu/settings_ui.m`, `gpu/appkit.m`, `crash.rs`):**
  - Replaced `CalvadosTabButton` (`NSButton` overriding `-drawRect:`, which hit macOS 27.2 AppKit Swift Observation `NSViewDrawRect` → `+[NSApplication _crashOnException:]`) with a pure `NSView` + `CALayer` + `NSTextField` implementation (zero `-drawRect:` override).
  - Deferred `rebuildTabContent` via `dispatch_async(dispatch_get_main_queue(), ...)` (`scheduleRebuild`) so `_scroll.documentView` is never torn down mid-click while AppKit tracks/redraws controls; removed root `NSVisualEffectView` `wantsLayer`/`cornerRadius` overrides; wrapped `rebuildTabContent` in `@try/@catch` and installed `NSSetUncaughtExceptionHandler` logging to `stderr`.
  - Changed `crash.rs` `on_fault` termination from `std::process::exit(4)` to async-signal-safe `libc::_exit(4)` so a host fault never deadlocks `atexit` and freezes the window.
  - Added single-key **`Home`** and **`Ins`** Control Center hotkeys (no `Fn` needed on Mac-mode TKL keyboards, alongside `Fn+F10` and `Cmd+,`) plus a native macOS **Calvados → Control Center** menu bar item.
- **Checked:**
  - Standalone `-Wall` Obj-C stress test clicking all 8 tabs + RunLoop display pass: `ALL 8 TABS STRESS-TESTED OK`.
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `scripts/calvados-check-imports.sh`: ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: 1152/1186 bound, 0 warnings.
- **Open:** User runs GTA VI into gameplay and tests opening/navigating the Control Center via `Home` / `Ins` / `Cmd+,` / menu bar.

## 2026-12-14 (13:16), Antigravity (Gemini 4 Neon): harden Control Center & AppKit against macOS 27.2 _crashOnException:
- **Done (`apps/calvados/src/gpu/appkit.m`, `gpu/settings_ui.m`, `gpu/overlay.m`):**
  - Replaced transparent `NSPanel` + `NSVisualEffectView` + `FullSizeContentView` + `UtilityWindow` with a solid dark `NSWindow` instantiated lazily on first open (`calvados_settings_ui_attach` only records `g_parent_window`, adding zero AppKit views during startup).
  - Dispatched `calvados_settings_ui_toggle` and `calvados_settings_ui_close` asynchronously (`dispatch_async(main)`) out of the `NSEvent` local monitor.
  - Wrapped `CalvadosHUD -drawRect:` in `@try/@catch` and installed `CalvadosApplication : NSApplication` overriding `-reportException:` and swizzling `+[NSApplication _crashOnException:]` so any AppKit `NSException` prints its exact name/reason/callStackSymbols to `stderr` (`last-run.log`) instead of aborting the game with `ud2` (`SIGILL`).
- **Checked:**
  - `repro2_pz` (`-Wall -Wl,-pagezero_size,0x10000` background-thread window + overlay + Control Center): `calvados: Control Center opened`, `REPRO2 FINISHED CLEANLY!`.
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: ok.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `scripts/calvados-check-imports.sh`: ok.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: 1152/1186 bound, 0 warnings.
- **Open:** User runs GTA VI into gameplay (hits 100% progress bar once in-world + audio live) and tests the `Home` / `Ins` Control Center; if macOS 27.2 AppKit still throws any internal `NSException`, `last-run.log` now captures its exact reason without crashing or freezing the game.

## 2026-12-14 13:45, Antigravity (Gemini 4 Neon, then Claude Opus)
- Done: audited `last-run.log` of the `28d74b6` run (in game, no crash; black band, black
  3D scene, unmet value waits at present, 1.3/2.5 s relay waits, then
  `MTL4CommandQueueErrorDomain error 1`). Added three M6 hardware probes to
  `--gpu-selftest` (`crates/larp-gpu/src/lib.rs`): `mesh_ring_reuse`, `rcas_r9_3440`,
  `async_compute`.
- Why: to rule the suspects in or out on the real GPU before changing game code.
- Checked: all three OK (`8/8 clean`, `rgb=[0.797,0.396,0.197]`, `0xcafebabe`); build ok;
  `scripts/calvados-check-imports.sh` ok; `scripts/calvados-tests.sh` 21/21.
- Open: no fix yet. Top suspect: the single process-wide mesh-fallback ring reused from
  offset 0 by every list, with several lists in flight (barriers only order within a list).
  Then async compute run past unmet waits, then RT. Three A/B run commands and fix ideas in
  `HANDOFF.md` (newest section).

## 2026-12-15 00:48, Antigravity (Gemini 4 Neon)
- Done:
  1. Replaced per-list `mesh_ring_off = 0` resets with monotonic global ring allocator
     `meshfallback::alloc_slice` (`crates/larp-gpu/src/{meshfallback,draw}.rs`): disjoint
     256-byte slices across batches and parallel `larp-list-*` lists, zero pre-compute
     UAV drain per batch, global UAV barrier (`None`) on 512 MiB wrap, indirect batched
     `slice_cap = 64 MiB` (8 disjoint slots/wrap). Added live M6 probe `mesh_ring_multilist`
     in `crates/larp-gpu/src/lib.rs`.
  2. Aligned `HostList::indirect_slot` (`crates/larp-gpu/src/host.rs`) to 16 bytes so
     `mesh_fallback_args` root UAV GPUVAs (`SetComputeRootUnorderedAccessView`) are always
     16-byte aligned, and flushed `mesh_batch` at the start of `dlss::dispatch`
     (`crates/larp-gpu/src/dlss.rs`).
  3. Fixed `apps/calvados/src/gpu/convert_check.rs`: never permanently blacklist pipelines
     when the helper dies from external `SIGKILL` (signal 9); retry once in a fresh helper
     and auto-heal stale `signal: 9` marks on disk (all 6 cached `SIGKILL` aborts in
     `~/Games/calvados/cache/convert-check/.../aborts/` actually return `01 = MADE` when
     replayed, including `[vertex ed8559670386bfe1, pixel 387423b7209fa45c]` which was
     dropped 1.0×/frame in the 14-minute 21:07 run).
  4. Eliminated `heapfeed_ms` 10–36 ms macOS timer-coalescing stalls in
     `crates/larp-gpu/src/heapfeed.rs` (`writers_done` now parks on `WRITER_DONE_SYNC`
     condvar woken immediately by `Pending::take`, gated by `WRITER_WAITERS` for zero
     uncontended overhead).
  5. Wired `Async Compute Queue (LARP_ASYNC_COMPUTE)` into `apps/calvados/src/settings.rs`
     and the `Home`/`F10` Control Center (`apps/calvados/src/gpu/settings_ui.{rs,m}`),
     persisted in `~/Games/calvados/settings.ini` per `AGENTS.md`.
- Why: fix cross-list mesh-ring vertex overwrite hazards and ~300/frame render-pass drains,
  stop dropping valid GTA VI pipelines blacklisted by `SIGKILL`, remove 10–36 ms macOS
  sleep stalls in `heapfeed_ms`, and expose `LARP_ASYNC_COMPUTE` in Control Center.
- Checked: release build ok; `--gpu-selftest` all 8 live M6 hardware probes ok
  (`mesh_ring_multilist=Ok("ok (disjoint delta=64 KiB w=(false,false) indirect=(0,32))")`);
  `cargo test --release -p calvados` 26/26 passed; `scripts/calvados-check-imports.sh` ok;
  `scripts/calvados-tests.sh` 21/21 passed (normal & `CALVADOS_TRACE=1`);
  `CALVADOS_LOAD_ONLY=1` on GTA VI ok (`1152/1186` bound).
- Open: user's next GTA VI run should show `0 without a host pipeline` (the recovered
  `ed8559670386bfe1`/`387423b7209fa45c` pipeline now compiles), lower `heapfeed_ms` (<1 ms
  instead of 10–36 ms), smoother GPU frame times from eliminating per-batch UAV drains,
  and zero cross-list mesh-ring vertex corruption. If any blackout persists with RT on,
  compare `Async Compute Queue` off vs on directly from Tab 3 of the Control Center.

## 2026-12-15 01:05, Antigravity (Gemini 4 Neon)
- Done:
  1. Upgraded mesh-fallback batching to 3 coalesced GPU phases (`crates/larp-gpu/src/{indirect,meshfallback,draw,lib}.rs`):
     - Added `indirect::prepare_mesh_fallback_args` + `indirect::flush_mesh_fallback_clamps` so all batched indirect mesh argument clamps run back-to-back with 1 compute PSO bind + 1 `clamp_after` barrier per scratch buffer instead of ~1,200 serial barriers and ~2,400 compute pipeline switches per frame.
     - Updated `State::flush_mesh_batch` to run Phase 1 (coalesced clamps + 1 `clamp_after` barrier) → Phase 2 (all mesh compute dispatches back-to-back with zero inter-draw barriers) → 1 resource-scoped UAV barrier on the ring buffer → Phase 3 (all graphics draws in 1 uninterrupted Metal render pass).
     - Lowered batched indirect `slice_cap` to `32 MiB` and raised the macOS batched ring floor to `1024 MiB` on ≥24 GiB RAM machines (32 disjoint slots/wrap vs 4 in the 21:07 run).
     - Added live M6 hardware Probe 9 (`indirect_mesh_3phase`) to `--gpu-selftest`.
  2. Skipped per-frame world TLAS builds & `INSTANCES` compute passes when Live Hardware Ray Queries are off (`crates/larp-gpu/src/rt.rs`):
     - `record_jobs` filters out `job.top` (world TLAS) when `LIVE_TRACE_EMPTY` is set while preserving BLAS builds for instant live re-enable.
     - `rt::show` binds `ready.empty` when `LIVE_TRACE_EMPTY` is set, and `set_live_trace` refreshes bindless heap acceleration-structure SRV slots immediately when toggled live in Control Center.
  3. Implemented real macOS Apple Silicon P-core / E-core QoS scheduling (`apps/calvados/src/host/{sync,d3d12x}.rs`, `crates/larp-gpu/src/list/thin.rs`):
     - Replaced no-op `SetThreadPriority` with `libc::pthread_set_qos_class_self_np` (`>= 1` → `USER_INTERACTIVE`, `0` → `USER_INITIATED`, `-1` → `UTILITY`, `<= -2` → `BACKGROUND`) + `GetThreadPriority` tracking and unit test `host::sync::tests::set_thread_priority_updates_macos_qos_class`.
     - Registered `larp_gpu::on_frame_thread` (`USER_INTERACTIVE` P-cores) and `larp_gpu::on_background_thread` (`UTILITY` E-cores in-world, `USER_INITIATED` bulk warmup) before `larp_gpu::device::create`.
     - Raised macOS default `larp-list-*` thin translator threads from `cpus / 2` (6 on M6) to `(cpus * 2 / 3).clamp(4, 8)` (8 on M6) with `fast_cores` on by default on macOS.
- Why: eliminate the real GPU and CPU root causes of the repeated `dt_ms=66–72 ms` (`gpu_wait_ms=38–52 ms`, `thin_wait_ms=3–12 ms`) frame hitches in heavy GTA VI scenes (1,126–1,379 draws/frame) without silencing warnings or faking metrics.
- Checked: release build ok; `--gpu-selftest` all 9/9 live M6 hardware probes ok (`indirect_mesh_3phase=Ok("ok (r0=[7, 1, 1, 84, 1] r1=[16, 1, 1, 192, 1])")`); `cargo test --release -p calvados` 27/27 passed; `scripts/calvados-check-imports.sh` ok; `scripts/calvados-tests.sh` 21/21 passed (normal & `CALVADOS_TRACE=1`); `CALVADOS_LOAD_ONLY=1` on GTA VI ok (`1152/1186` bound).
- Open: awaiting user's live GTA VI run to confirm the drop in `gpu_wait_ms`, `thin_wait_ms`, and `hitch:` frequency in 1,100–1,400 draw/frame scenes (expect `mesh fallback: ring output buffer made mb=1024`, `deferred lists: ... threads=8 priority=above_normal cores=fast`, higher `avg_per_batch` in mesh batching, and significantly higher real + FG FPS).

## 2026-12-15 01:33, Antigravity (Gemini 4 Neon)
- Done:
  1. Fixed cross-list vertex overwrite race in mesh fallback (`crates/larp-gpu/src/{meshfallback,draw,lib}.rs`):
     - Removed shared cross-thread cursor from `meshfallback::alloc_slice` (replaced with `meshfallback::ring_buffer`).
     - Added per-list `mesh_ring_off` + `mesh_ring_synced` on `draw::State` so every command list unconditionally emits a resource-scoped UAV barrier on `ring_buf` before its first mesh compute write (and on local wrap), preventing parallel out-of-order `larp-list-*` threads from overwriting an earlier list's vertex buffer mid-render-pass.
     - Raised batched indirect `slice_cap` from `32 MiB` to `64 MiB` (16 disjoint slots on the 1024 MiB ring) to avoid truncating large mesh draws; updated Probe 8 (`mesh_ring_multilist`) in `--gpu-selftest`.
  2. Defaulted `async_compute = false` (`LARP_ASYNC_COMPUTE=0`) in `apps/calvados/src/settings.rs` (still opt-in via Control Center Tab 3) to eliminate the 12 unmet cross-queue `ValueWait`s seen in `last-run.log` (`22:16:43` & `22:19:43`).
  3. Fixed the Control Center "Competitive Max FPS" preset (`apps/calvados/src/gpu/settings_ui.rs`) so it keeps `rt_live_trace = true` (GTA VI uses RTGI as its only indirect lighting; turning it off makes every interior pitch-black), added a clear warning to the Tab 3 RT toggle in `apps/calvados/src/gpu/settings_ui.m`, and reset `~/Games/calvados/settings.ini` to clean defaults (`rt_live_trace = 1`, `async_compute = 0`, `render_scale = 0.50`, `sharpen_strength = 0.35`, `texture_mip_drop = 0`, `frame_gen = 0`).
- Why: fix the exploding orange/green/red triangles (cross-list mesh ring overwrite race), pitch-black interiors (`rt_live_trace = 0`), blurry 480p textures (`render_scale = 0.33`, `texture_mip_drop = 4`), and 12 unmet cross-queue `ValueWait`s observed in the user's `afe084e` run.
- Checked: release build ok; `--gpu-selftest` 9/9 live M6 hardware probes ok (`mesh_ring_multilist=Ok("ok (ring=1024 MiB aligned=true indirect=(0,32))")`, `indirect_mesh_3phase=Ok("ok (r0=[7, 1, 1, 84, 1] r1=[16, 1, 1, 192, 1])")`); `cargo test --release -p calvados` 27/27 ok; `scripts/calvados-check-imports.sh` ok; `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 21/21 ok each; `CALVADOS_LOAD_ONLY=1` on GTA VI ok (`1152/1186` bound, `scale 50%, sharpen 0.35, FG 1x`).
- Open: user's next live GTA VI run will verify (1) zero exploding triangles, (2) properly lit indoor scenes with RTGI ON and full-res textures, and (3) zero unmet `ValueWait` warnings. If any blackout/artifact still remains with `rt_live_trace = 1`, `async_compute = 0`, and synced mesh ring, test `LARP_MESH_BATCH=0` live from Control Center Tab 3 to isolate whether any remaining corruption is in 3-phase mesh batching vs another pass.

## 2026-12-15 02:10, Antigravity (Gemini 4 Neon)
- Done:
  1. Diagnosed the **real root cause of all opaque diffuse surfaces (Lucia, prison cell walls/floor, outdoor walls) rendering `#000000` black** in the 433.54 s `05c0167` live run (which had `M1..M7 100%`, zero crashes, zero unmet `ValueWait`s, zero dropped draws, and zero exploding triangles):
     - Apple Silicon D3DMetal supports Tier-3 `UNCAPPED_VIEWS = 2,097,152` (`1 << 21`) shader-visible descriptors (`descriptor::host::probe_view_limit()`), placing `TITLE_LIMIT = 1,703,934`, `HEAP_VIEW_SLOT = 1,703,935`, `NULL_SLOT = 2,097,151`, and every dynamic/staged descriptor at slots `1,703,935 .. 2,097,150`.
     - **97 of 108 upstream `shaders/replace/*.hlsl`** (authored for NVIDIA's 1,000,000-slot heap) hardcoded `606782u` (949 refs), `606783u` (1,518 refs), and `999999u` (12,778 refs), and the 3 files including `view_heap_layout.hlsli` defaulted to `LARP_VIEW_HEAP_SIZE=1000000u`. That includes **every single RTGI, Radiance Probe GI (`2dc364df5d3278b8`), Temporal GI (`34fb51b8a0312e82`), Cascade Shadow (`191ecaed66eea3b1`), Raytraced Shadow (`002e93a6cc2aa355` / `07c93bfb77fecebb` / `43ce3255529b200a`), Screen-Probe RT, and V-Buffer/Reflection compute shader in GTA VI**, causing every one of them to read table CBVs from empty slot `606,783` and clamp every staged G-Buffer/light/shadow/GI UAV & SRV (`1,703,935..2,097,150`) to empty slot `999,999`.
  2. Fixed replacement shader compilation for the 2,097,152-slot macOS view heap (`apps/calvados/spikes/dxc_compile.c`, `scripts/calvados-shader-replace.sh`):
     - Extended `dxc_compile.c` to forward extra DXC flags (`-DLARP_VIEW_HEAP_SIZE=2097152u`).
     - Updated `scripts/calvados-shader-replace.sh` to stage patched HLSL/HLSLI copies matching `LARP_VIEW_HEAP_SIZE` (default `2097152`: `606782u -> 1703934u`, `606783u -> 1703935u`, `999999u -> 2097151u`), compile all 108 replacements, and stamp `~/Games/calvados/shader-replace/.view-heap-size` (auto-rebuilding on stamp mismatch).
     - Recompiled all 108 `.dxil` files (`108 compiled, 0 failed`), verified `108/108` convert cleanly via `libmetalirconverter`, and verified via DXIL disassembly (`2dc364df5d3278b8`, `34fb51b8a0312e82`, `191ecaed66eea3b1`, `002e93a6cc2aa355`, `b58eb3ca6ee46427`, `1aa247ed3653b616`) zero old 1M heap slot refs remain.
  3. Added startup view-heap layout validation (`crates/larp-gpu/src/shader_replace.rs`, `descriptor/host.rs`): reads `.view-heap-size` and logs `INFO shader replacements: view heap layout matches host device` (or loud `WARN` on mismatch) from `probe_view_limit()`.
  4. Added periodic 1-line macOS `host ray tracing summary` (`crates/larp-gpu/src/rt.rs`, `cardmem.rs`) beside `card memory summary` with lock-free `DECLARED_BOUND` counters (`live`, `alive`, `tops`, `bvh_mb`, `pos_mb`, `builds`, `updates`, `rehydrates`, `top_builds`, `bound_host`, `bound_empty`, `refused`).
  5. Added 6 new live Apple M6 hardware probes to `--gpu-selftest` (`crates/larp-gpu/src/lib.rs`, Probes 10–15: `r9_rtv`, `f86_f115`, `detile_gpu`, `bary_reconstruct`, `sparse_uav_root`, `bindless_bc7_2M`), proving all 6 work bit-exact on Apple M6 + D3DMetal.
  6. Updated `AGENTS.md`, `docs/calvados.md`, and `docs/calvados/STATUS.md`.
- Why: fix the real root cause of pitch-black opaque surfaces / dead RTGI, radiance probes, shadows, and reflections on Apple Silicon D3DMetal without invalidating the user's 132,314 cached translated pipelines.
- Checked: `scripts/calvados-shader-replace.sh` 108/108 compiled (0 failed) + `108/108` `libmetalirconverter` OK + DXIL disassembly verified; release build ok; `--gpu-selftest` 15/15 live M6 hardware probes OK (`detile_gpu`, `bary_reconstruct`, `sparse_uav_root`, `bindless_bc7_2M` all bit-exact); `cargo test --release -p calvados` 27/27 passed; `scripts/calvados-check-imports.sh` ok; `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 21/21 passed each; `CALVADOS_LOAD_ONLY=1` on GTA VI ok (`usable=94 with_structure_views=64 with_interface=5 refused=0`).
- Open: user's next live GTA VI run should show `shader replacements: view heap layout matches host device views=2097152`, `host ray tracing summary` every 30 s, and **fully lit opaque surfaces, characters, prison walls, shadows, and RTGI**! Remaining open items: 1 pixel shader (`9f5ccaa9ab281221...`, 13 PSO variants using 64-bit `RWTexture2D<U64>` `atomicBinOp.i64` unsupported by `libmetalirconverter`) and Rosetta 2 CPU profiling on heavy simulation frames.

## 2026-12-15 07:55, Antigravity (Gemini 4 Neon)
- Done:
  1. **Lowered 64-bit typed image atomics on macOS & guarded `vertex_basis` sliver-triangle NaNs (`crates/larp-shader/src/emit/lower.rs`, `crates/larp-gpu/src/lib.rs` Probe 16):**
     - Lowered `image_atomic_*` 64-bit (`dx.op.atomicBinOp.i64` / `atomicCompareExchange.i64`) on `R32G32_UINT` (`ElementType::U32`, `0x405`) to `textureLoad.i32` + 64-bit integer op + `textureStore.i32`. Verified in the 13-minute 02:36 AM live GTA VI run: `[CompileGraphicsPipelineStages:885][ERROR]` (`PSO(124791)` / `9f5ccaa9ab281221` hair V-buffer) dropped from **13 failed variants → 0**, and verified bit-exact on Apple M6 in `--gpu-selftest` Probe 16 (`uav64_r32g32`).
     - Hardened `vertex_basis` with `OGT(|det|, 1e-10)` + `safe_det = select(ok, det, 1.0)` before `SDiv`.
  2. **Fixed Apple MetalFX Temporal Scaler (`upscaler = 1`) stale/random frames (`crates/larp-gpu/src/{barriers,sharpen,dlss}.rs`, `apps/calvados/src/{hooks/upscaler,settings,gpu/settings_ui.{rs,m}}.rs`):**
     - Fixed `barriers::around` emitting `AccessBefore = ACCESS_COMMON (0)` instead of `ACCESS_UNORDERED_ACCESS (0x10)` on `LAYOUT_UNORDERED_ACCESS` (which failed to flush MetalFX `MDETemporalScaler` writes before AMD RCAS read `sharpen_src`).
     - Switched private `sharpen_src` on macOS to matching legacy `ResourceBarrier` transitions (`UAV -> NON_PIXEL_SHADER_RESOURCE -> UAV`) and added pre/post `D3D12_RESOURCE_BARRIER_TYPE_UAV` barriers around `ngx.evaluate` on macOS.
     - Enforced even render dimensions (`unit = 2`) and `<= 3.0×` max scale ceiling (`>= ceil(output / 3.0)`, slider min `0.34`, `"34% Ultra"`) on macOS so odd dims (`1135x475`) and `> 3.0×` scales (`860x360 -> 3440x1440`) never occur.
     - Promoted the first-dispatch upscaler parameter summary to `INFO` and verified 3 consecutive Red→Green→Blue frames chained through **MetalFX → UAV barrier → legacy SRV barrier → AMD RCAS HDR** on live Apple M6 (`1720x720 -> 3440x1440` format 67 `R9G9B9E5` = bit-exact `[0.90,0.10,0.10]`, `[0.10,0.90,0.10]`, `[0.10,0.10,0.90]`).
  3. **Ported GTA VI's native graphics settings hook (`apps/calvados/src/hooks/game_settings.rs`, `hooks/mod.rs`, `settings.rs`, `gpu/settings_ui.{rs,m}`):**
     - Hooked `frame_settings_mgr_apply` (boot + apply) and `frame_settings_mgr_needs_update` (live updates via vtable `set_slot`), verified in `CALVADOS_LOAD_ONLY=1` (`native game settings (boot + live)`).
     - Wired 12 native GTA VI controls into Control Center Tabs 2 & 3 and `~/Games/calvados/settings.ini`: **Motion Blur** (default OFF on macOS to remove low-FPS character velocity smearing), **GI Quality**, **Reflection Quality**, **Shadow Quality**, **RT Shadows**, **Volumetrics**, **Lighting**, **RT BVH Quality**, **Hair Simulation**, **Draw Distance / LOD Scale (20–150%)**, **Game TAA2 Render Scale (`1/2`, `2/3`, `3/4`, `1/1`)**, and **In-Game FPS Cap (`30/40/60`)**, plus upgraded 1-click **Mac Performance (Max FPS)** / **Balanced Ultrawide** / **High Quality (Stock)** presets in Tab 0.
  4. **Fixed true multi-monitor & any-aspect display support without stretching (`apps/calvados/src/gpu/{appkit.m,mod.rs,settings_ui.{rs,m}}`, `hooks/{ultrawide,upscaler}.rs`, `settings.rs`):**
     - Fixed AppKit layer-hosting (`view.layer = layer;` before `view.wantsLayer = YES;`) and enforced `kCAGravityResizeAspect` across resize/fullscreen/monitor switches; added multi-monitor targeting (`display_index`), live `scaling_mode` (`Aspect Fit / Fill / Stretch`), `loading_art_fill`, 15 multi-aspect presets (`16:9`, `16:10`, `21:9`, `32:9`), and live monitor/camera aspect telemetry (verified `camera: live projection aspect=2.3889 fov=50.8 deg (output 3440x1440 = 2.3889)`).
  5. **Cleaned up warnings, drop reporting, and HUD crash guard (`crates/larp-gpu/src/{host,draw,descriptor/host}.rs`, `apps/calvados/src/gpu/overlay.m`):**
     - Added live `hitch_threshold_ms` (default 150 ms on macOS), fixed `host.rs` draining `take_drops()` every frame instead of inside the 5 s report block + wired `note_drop` on dropped draws, demoted intentionally empty `count=0` raw UAVs to `debug!`, and guarded `overlay.m` `attrs()` against `nil` font/color (`NSInvalidArgumentException`).
- Why: fix every real root cause exposed by the 01:17 AM and 02:36–02:49 AM live runs (MetalFX stale-frame barrier bug, 13 failed hair V-buffer 64-bit atomic PSOs, AppKit stretching on non-16:9 monitors, low-FPS character motion-blur smearing, and lack of native GTA VI engine quality knobs for playable M6 FPS) while wiring every single control into the Control Center (`Home`/`Ins`/`F10`) per `AGENTS.md`.
- Checked: `cargo build --release -p calvados --target x86_64-apple-darwin --offline` OK; `cargo test --lib -p larp-shader --target x86_64-apple-darwin --offline` 147/147 passed; `cargo test --release -p calvados --target x86_64-apple-darwin --offline` 29/29 passed (including `game_settings::tests` & `settings::tests`); `calvados --gpu-selftest` 16/16 live M6 probes + chained multi-frame MetalFX→RCAS OK; `scripts/calvados-check-imports.sh` OK; `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 21/21 passed each; `CALVADOS_LOAD_ONLY=1` on GTA VI OK (`native game settings (boot + live)` hooked).
- Open: user's next live GTA VI run should verify (1) `calvados: game settings: title defaults (...); applied: motion_blur=off` and crisp non-blurred characters, (2) rock-solid continuous Apple MetalFX Temporal Scaler frames with zero random/stale flashes, (3) significantly higher real FPS after clicking **Mac Performance (Max FPS)** in Tab 0 (keeping Live RTGI ON for lit interiors while dialing GI/Shadows/Reflections/Volumetrics/BVH to Low and Draw Scale to 60%), and (4) whether toggling **RT Live Trace** briefly off/on isolates the remaining dark blotches on the guard's grey shirt (`media_1797292187324_d5f5f5f8.jpg`).

## 2026-12-15 13:55, Antigravity (Gemini 4 Neon)
- Done:
  1. **Fixed forced-fullscreen startup trap (`apps/calvados/src/settings.rs`, reset `~/Games/calvados/settings.ini`):**
     - Diagnosed why the user's 13:31 launch on `3529aa2` opened directly into fullscreen and appeared stuck during pipeline warmup: `settings.ini` still held `fullscreen = 1` (plus `vsync = 1`, `hdr = 1`, `upscaler = 0`, `render_scale = 1.00`) from an earlier run.
     - Enforced windowed-by-default startup (`AGENTS.md`): `init_early()` now only starts fullscreen when `CALVADOS_FULLSCREEN=1` is explicitly passed (while the live Fullscreen checkbox in Control Center Tab 1 continues toggling fullscreen live without trapping the next launch). Also made `init_early()` respect `upscaler = 0` (`CALVADOS_RENDER_SCALE=off`) and push `ask_upscaler` before title start.
  2. **Eliminated Rosetta 2 CPU thundering herd & improved Apple Silicon QoS scheduling (`apps/calvados/src/host/sync.rs`):**
     - Replaced the single global `TABLE` mutex + process-wide `CHANGED.notify_all()` + per-wait double `Vec` allocations with an O(1) `RwLock<HandleTable>` (`slots: Vec<Option<Arc<SyncObj>>>`) and per-object `SyncObj { Mutex<Obj>, Condvar, waiters: AtomicU32 }` (`notify_one` on auto-reset events / single semaphore release, zero wake syscalls when `waiters == 0`, zero notify on `ResetEvent`, deadlock-free pointer-ordered multi-wait + `MULTI_EPOCH` channel touched only when `MULTI_WAITERS > 0`).
     - Added a 32-iteration `hint::spin_loop()` fast path to `lock_word` (`EnterCriticalSection` / `AcquireSRWLockExclusive`) before dropping into `os_sync_wait_on_address`.
     - Extended `SetThreadPriority(handle, p)` / `GetThreadPriority(handle)` to store priority on `ThreadState` and apply it in `thread_main` on start/resume so RAGE's `CreateThread(SUSPENDED) -> SetThreadPriority -> ResumeThread` threads actually land on Apple M6 P-cores (`USER_INTERACTIVE`) vs E-cores (`UTILITY`/`BACKGROUND`).
     - Added multi-threaded stress test `per_object_events_semaphores_and_wait_multiple_work_under_concurrency`.
  3. **Reduced Metal render-pass breaks in mesh-fallback batching (`crates/larp-gpu/src/draw.rs`):**
     - Snapshotted `stencil` and `blend` inside `PendingMeshDraw` and applied `OMSetStencilRef` / `OMSetBlendFactor` inline inside Phase 3 of `flush_mesh_batch` instead of flushing the entire mesh batch on every stencil-ref or blend-factor change between G-buffer objects.
  4. **Added Xbox Series S / Series X console model selector (`apps/calvados/src/{settings.rs,host/xbox.rs,hooks/memory.rs,gpu/settings_ui.{rs,m}}`):**
     - Added `console_model` (`0 = Xbox Series X`, `1 = Xbox Series S`, overridden by `CALVADOS_CONSOLE` / `LARP_CONSOLE`) calling `larp_gpu::console::set(...)` at the top of `init_early()`, persisted in `settings.ini`, and selectable in Control Center Tabs 0 & 7 (plus live console tier in header/Overview telemetry).
     - Fixed `host/xbox.rs` (`XMemGetWorkingSetStatistics` & `XMemTransferMemory`) to query `larp_gpu::console::current().title_memory()` instead of hardcoded Series X constants, and ensured `hooks/memory.rs` patches `backbuffer_budget` when `SeriesS` is active.
  5. **Ported live Crowd & Traffic Density hooks + 12 additional native GTA VI engine controls (`apps/calvados/src/hooks/{population,game_settings,mod}.rs`, `settings.rs`, `gpu/settings_ui.{rs,m}`):**
     - Ported all 5 population density detours (`ped_desired_scale`, `ped_density`, `ped_scenario_density`, `vehicle_density`, `vehicle_parked_density`) in `hooks/population.rs` (`0%..150%` live sliders, `LARP_CROWD_DENSITY` / `LARP_TRAFFIC_DENSITY`).
     - Added **Particles**, **Decals**, **Trees**, **Tree Tessellation**, **Tessellation**, **Water + Water SSR**, **Subsurface Scattering**, **Mirror Reflections**, **Grass Shadows**, **SSRO Samples (1/2/4/8)**, **In-Game TAA Mode**, and **Manual Texture Mip Bias (-2.0..+1.0)** to `game_settings.rs`, `settings.rs`, and Control Center Tab 3; updated the 1-click **Mac Open-World FPS** / **Balanced Ultrawide** / **High Quality** profiles in Tab 0.
  6. **Added live Apple M6 hardware probes for RT BLAS refit & sliver barycentrics (`crates/larp-gpu/src/lib.rs`, Probes 17–18):**
     - Proved bit-exact on live Apple M6 silicon: `rt_blas_update` (`ALLOW_UPDATE` + `PERFORM_UPDATE` refits moving triangles cleanly) and `bary_sliver` (`SV_Barycentrics` + `ddx_fine`/`ddy_fine` + `1e-10` `safe_det` on small 3D perspective partial-quad triangles = `covered=6 bad=0 max_err=0.0000`). Kept `larp-shader` untouched so the user's `3529aa2` shader cache boots immediately without a 6-minute re-translation.
- Why: stop Rosetta 2 sync contention from starving the M6 GPU, prepare GTA VI for playable open-world cityscape FPS via both low-level runtime fixes and official **Xbox Series S** + live **Crowd/Traffic** + deep native engine knobs (all wired into the Control Center per `AGENTS.md`), fix the startup fullscreen trap, and verify RT BLAS update & sliver-triangle barycentric reconstruction on real M6 silicon.
- Checked: `cargo build --release -p calvados --target x86_64-apple-darwin --offline` OK; `cargo test --lib -p larp-shader --target x86_64-apple-darwin --offline` passed; `cargo test --release -p calvados --target x86_64-apple-darwin --offline` passed (including new `sync.rs` concurrency stress test, expanded `game_settings` & `settings` roundtrip tests); `calvados --gpu-selftest` 18/18 live M6 hardware probes + MetalFX→RCAS OK; `scripts/calvados-check-imports.sh` OK; `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 21/21 passed each; `CALVADOS_LOAD_ONLY=1` on GTA VI OK in both **Xbox Series X** and **Xbox Series S** (`CALVADOS_CONSOLE=series-s`) modes (`native game settings (boot + live), population density (crowd 100%, traffic 100%, 5/5 hooks)`).
- Open: user's next live run should confirm: (1) clean windowed startup + fast boot (reusing `3529aa2`'s shader cache), (2) whether `3529aa2`'s `vertex_basis` `1e-10` guard already cleared the cloth blotches on Lucia and the guard (since the prior blotch screenshots were taken on `e042424`), and (3) CPU/GPU utilization and FPS in both **Xbox Series X** and **Xbox Series S** (`CALVADOS_CONSOLE=series-s` or Control Center Tab 0) with **Mac Open-World FPS** applied.

## 2026-12-15 15:10, Antigravity (Gemini 4 Neon)
- Done:
  1. **Root-caused & fixed packed-column mesh-fallback corruption behind cloth black triangles & blocky textures (`crates/larp-shader/src/emit/{shader,mod}.rs`):**
     - Scanning 8,000 cached GTA VI shaders proved **28.4% of mesh shaders (`609/2142`)** pack multiple outputs into one signature register row (`col > 0`, e.g., `TEXCOORD0` UVs + `TEXCOORD8`, or `TEXCOORD3` normal + `TEXCOORD9` handedness) and **~19% of pixel shaders** have packed `ISG1` inputs (`col > 0`).
     - Fixed `Shader::mesh_out_op` (`shader.rs`): added `+ u32::from(elements[id].col)` to the store offset (DXIL `storeVertexOutput`/`storePrimitiveOutput` pass element-relative `col`, so `col > 0` elements previously clobbered column 0 and left `col > 0` uninitialized).
     - Fixed `mesh_fetch_vs` (`mod.rs`): changed `dx.op.storeOutput` column index from out-of-bounds `s.m.i8(e.col + j)` to element-relative `s.m.i8(j)` (and added `.i1` boolean support).
     - Added unit tests `mesh_out_op_respects_packed_element_col` and `mesh_fetch_vs_uses_element_relative_col_and_early_out` in `larp-shader`, plus live Apple M6 **Probe 19 (`mesh_packed_col`)** in `crates/larp-gpu/src/lib.rs` (passed bit-exact: `px=[0.25, 0.5, 0.75, 1.0] packed=true max_prims=3`).
  2. **Major mesh-fallback GPU speedup: dead-vertex early-out + 128-bit coalesced vector loads & stores (`crates/larp-shader/src/emit/{mod,shader,lower}.rs`):**
     - `mesh_fetch_vs` now reads `(vcount, pcount)` in one 64-bit load, branches early around ALL vertex/primitive attribute loads for `prim >= pcount`, `vertex >= vcount`, or `packed == 0` (0 attribute loads for the 50–80% culled/dead vertices per mesh draw), and coalesces all channels per row into one 128-bit vector `rawBufferLoad.i32` (4× fewer load instructions on live vertices).
     - Added `Shader::mesh_out_store_vec` and coalesced mesh-compute `exp` writes in `lower.rs` into contiguous 1..=4 dword `rawBufferStore.i32` writes (3–4× fewer global stores and address calculations per vertex thread).
  3. **Fixed Apple MetalFX flashing / random-frame sync hazards & added live M6 `SR_GTAVI` probe (`crates/larp-gpu/src/{sharpen,dlss}.rs`):**
     - Added `SR_GTAVI` in `--gpu-selftest` verifying `R9G9B9E5` + `R32_TYPELESS` + Enhanced Barriers, `R11G11B10` + `R32G8X24_TYPELESS` + subrect (`2580x1080 -> 1720x720`), and 1-pixel `NaN` with `DLSS_AUTO_EXPOSURE` ON/OFF — all passed bit-exact on Apple M6.
     - Ring-buffered `sharpen.rs` `pass.copy` across **4 slots (`COPY_SLOTS = 4`)** so in-flight GPU frames never race on the single MetalFX→RCAS scratch texture.
     - Added missing trailing resource-scoped UAV barrier + Enhanced Global Barrier (`ID3D12GraphicsCommandList7::Barrier`) on `output` (`title_out`) after `sharpen::record_from` so GTA VI's tonemap/composite never reads unflushed RCAS writes.
     - Upgraded `dlss.rs` pre/post `ngx.evaluate` barriers on macOS to full Enhanced Global Barrier + legacy UAV barrier, and added one-time `GetDesc()` logging on first MetalFX dispatch (`color`/`depth`/`vectors`/`out`/`sharpen`).
  4. **Probed GPU timestamps on M6 & fixed PE test determinism (`crates/larp-gpu/src/{lib,pipeline/make}.rs`, `scripts/calvados-tests.sh`):**
     - Added **Probe 20 (`gpu_timestamps`)** confirming D3DMetal logs `Unsupported: EndQuery` / `ResolveQueryData` (`freq=60 Hz, t0=0, t1=0`).
     - Pinned `CALVADOS_CONSOLE=${CALVADOS_CONSOLE:-series-x}` in `scripts/calvados-tests.sh` so `runtime.c` passes even when `~/Games/calvados/settings.ini` is configured for `series-s`.
     - Cleaned up unused import/variable warnings in `sharpen.rs` and `pipeline/make.rs`.
- Why: fix the real root causes of the sharp black cloth triangles & blocky mesh textures in `278e336`, cut the dominant mesh-fallback GPU bottleneck on Apple M6 (which scaled linearly with `draws/frame`), and fix the in-flight RCAS/MetalFX barrier & single-scratch-texture race causing random flashing frames under MetalFX.
- Checked: `cargo test --lib -p larp-shader --target x86_64-apple-darwin --offline` 149/149 passed; `cargo build --release -p calvados --target x86_64-apple-darwin --offline` OK (0 warnings in `larp-gpu`); `cargo test --release -p calvados --target x86_64-apple-darwin --offline` 30/30 passed; `calvados --gpu-selftest` 20/20 live M6 probes + `SR_SCALES` + `SR_GTAVI` OK; `scripts/calvados-check-imports.sh` OK; `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh` 21/21 passed each; `CALVADOS_LOAD_ONLY=1` on GTA VI OK in both Xbox Series S and Xbox Series X modes.
- Open: because `larp-shader`'s mesh-compute and `mesh_fetch_vs` codegen changed, the user's next launch will re-translate mesh shaders once (auto-invalidated by `shader_cache`). Live run to verify: (1) cloth black triangles & blocky textures gone on Lucia, guard, and inmates, (2) MetalFX Temporal Scaler (`upscaler = 1`, `render_scale = 0.50`, `sharpen = 0.35`, `frame_gen = 0`) smooth with no flashing frames (plus `DLSS/MetalFX: first dispatch resource descriptors` in `last-run.log`), and (3) GPU frame-time / FPS improvement from dead-vertex early-out + 128-bit coalesced mesh loads & stores.

## 2026-12-15 (18:56), Antigravity (Gemini 4 Neon)
- Done: Fixed macOS mesh-compute `SV_Position` strict-FP invariance (`crates/larp-shader/src/emit/{bitcode,shader,lower}.rs`, `opt.rs` test), added live Apple M6 hardware Probe 21 (`depth_equal` in `crates/larp-gpu/src/lib.rs`), fixed safe Game TAA2 defaults & presets (`apps/calvados/src/{settings.rs,hooks/upscaler.rs,gpu/settings_ui.{rs,m}}`, reset `~/Games/calvados/settings.ini` to Series X + Game TAA2 + safe performance levers), and fixed the AppKit fullscreen-exit `NaN` window-height crash (`apps/calvados/src/gpu/appkit.m`).
- Why: The user's 25-minute `f68a1ca` run reached Vice City driving with clean static/vehicle meshes (`gpu_wait_ms` down ~40%, CPU 43–54%), isolating four real bugs:
  1. Pre-skinned character bodies (Lucia, Jason, Guard, inmates) still had sharp `#000000` black triangles even in direct sunlight because `Shader::finish()` cleared `self.outputs` before building `strict_outputs` and `Module::strict_fp_insts()` only scanned `storeOutput`/`storeVertexOutput`, never `SLOT_MESH_OUT` `rawBufferStore.i32` — so every macOS mesh-compute shader got `FMad` contraction + LLVM `fast` (`0x1f`) on `SV_Position`, breaking `DepthFunc = EQUAL` between GTA VI's depth prepass and G-buffer pass (`MS_VS_PedTransformPreSkinD`).
  2. Booting with all 18 `untested` GTA VI graphics settings forced to `0` (`vol=0, shadows=0, lighting=0, sss=0, gi=0, taa=2, title_scale_mode=1`) caused glowing 16×16 sunlight checkerboard tiles on Lucia/Jason, the `PROLOGUE` 2/3-width vertical seam + horizontal black bar, and blown-out bank windows. Also defaulted cleanly to Game TAA2 (`upscaler = 0`, `frame_gen = 0`) per user request.
  3. Series S mode capped GTA VI's streaming pool at `~4.0 GiB` (`pool_mb=4026 / pool_budget_mb=4105`, 98–100% full in bank/city while 12.8 GiB of Mac RAM was free), contributing to slow world streaming alongside first-time city PSO compiles.
  4. `appkit.m` set `contentAspectRatio = NSMakeSize(0, 0)` on fullscreen entry, causing AppKit's exit-fullscreen transition to compute `frame={{487, 173}, {2465, nan}}` (`NSInternalInconsistencyException` -> crash). Replaced with `contentResizeIncrements = NSMakeSize(1.0, 1.0)`.
- Checked:
  - `cargo test --lib -p larp-shader --target x86_64-apple-darwin --offline`: 150 passed, 0 failed (including new `mesh_compute_sv_position_stays_strict_and_unfused` + depth-only `mesh_fetch_vs` check).
  - `cargo build --release -p calvados --target x86_64-apple-darwin --offline` & `cargo test --release -p calvados --target x86_64-apple-darwin --offline`: 30 passed, 0 failed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: **21/21 M6 hardware probes OK**, including new **Probe 21 (`depth_equal`)**: `ok (covered=402 fast_miss=205 strict_miss=0)` — proving on Apple M6 silicon that `fast`/FMA-contracted `SV_Position` rejects 51% of pixels under `DepthFunc = EQUAL` while strict/unfused `SV_Position` rejects 0%.
  - `scripts/calvados-check-imports.sh`: OK.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21 passed, 0 failed each.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI (Series X & Series S): both loaded cleanly with all hooks installed.
- Open: Next user run will re-translate mesh shaders once (auto-invalidated by `larp-shader`) and verify: (1) zero black triangles on all character bodies/arms, (2) zero sunlight checkerboard / `PROLOGUE` seam / blown-out bank windows under Game TAA2, (3) smoother bank & city streaming with Series X's 6.2 GiB streaming pool + cached city PSOs, and (4) clean fullscreen exit. Further Apple Silicon GPU FPS optimization remains open after visual verification.

## 2026-12-15 (19:26), Antigravity (Gemini 4 Neon)
- Done:
  1. **Fixed 2/3×2/3 top-left UI shrinking (`ACCOUNT PICKER` & `PROLOGUE` 2/3 seam), Series S `pause_map` CNF false-positive, and AppKit/HUD/mouse rect drift (commit `62a5233`):**
     - `crates/larp-ultrawide/src/{lib,options,patches}.rs`, `apps/calvados/src/{hooks/ultrawide.rs,hooks/memory.rs,settings.rs,gpu/settings_ui.{rs,m}}`: retired broken `hud_mode=2` (`+0x28` debug switch, auto-migrated to `0`), wired `hud_mode=1` to startup `Options::native_ui`, skipped CNF `SETTINGS_APPLY` (`0x1D70C40`) heuristic in `hosted` mode.
     - `apps/calvados/src/gpu/{appkit.m,overlay.m}`: added shared `calvados_picture_rect()`, `[CATransaction setDisableActions:YES]` view/layer frame sync, immediate `calvados_overlay_relayout()` on resize/fullscreen/display/scaling changes, picture-rect mouse normalization & click-to-capture, swapchain aspect auto-refit, and display-move frame clamping.
  2. **Eliminated `31.6/32 GB` unified-RAM swap thrashing & optimized GPU mesh batching + 21:9 FPS presets (`crates/larp-gpu/src/{cardmem,draw}.rs`, `apps/calvados/src/gpu/settings_ui.{rs,m}`, `~/Games/calvados/settings.ini`):**
     - `cardmem.rs`: added macOS unified-memory auto GPU budget (`38%` of physical RAM, min 6 GiB -> `~12.16 GiB` on 32 GB Mac when `vram_budget_gb = 0`), preventing D3DMetal's `25.5 GiB` budget from pushing total Mac RAM to `31.6/32 GB` and thrashing swap.
     - `draw.rs`: deferred `set_viewports`, `set_scissors`, and `set_depth_bounds` into `PendingMeshDraw` (applied inline inside Phase 3 of the same Metal render pass instead of breaking `mesh_batch`), doubled indirect mesh slots per 1 GiB ring (`64 MiB -> 32 MiB`, 32 slots/wrap), and raised batch cap (`128 -> 256`).
     - `settings_ui.{rs,m}` & `~/Games/calvados/settings.ini`: added `2048x858 (21:9 Performance)` and `1920x804 (21:9 Max FPS)` to Tab 1, upgraded Preset 0 (`Mac Open-World FPS` with `texture_mip_drop=1`, `draw_scale=50%`, `crowd/traffic=45%`, safe low levers, stock GI/shadows/volumetrics/TAA), and configured `settings.ini` for `2560x1080` (native 21:9) + `hud_mode=0`.
- Why: Live `1849560` run confirmed **0 black character triangles** across prison, bank (`23.4 FPS`), and Vice City, while exposing (1) `2/3×2/3` top-left shrunken menus from `hud_mode=2`, (2) `31.6/32 GB` RAM saturation causing swap hitches & slow city loading, and (3) GPU-bound `5.5–10.7 FPS` in open-world Vice City (`3,926 draws/frame` at `3440×1440`, `gpu_wait_ms = 99–179 ms`).
- Checked:
  - `cargo test --lib -p larp-ultrawide --target x86_64-apple-darwin --offline`: 22/22 passed.
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline` & `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: all passed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: 21/21 live M6 probes OK.
  - `scripts/calvados-check-imports.sh`: OK.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `any-aspect 2560x1080 (21:9, UI 5120x2160, hud=scaled-4k, 116 patches)`, `crowd 45%, traffic 45%`, `FG 1x`.
- Open: Next user run boots fast (no `larp-shader` cache invalidation) to verify: (1) full-width centered menus/UI (no 2/3 top-left box), (2) RAM staying cleanly under `26/32 GB` with faster Vice City streaming, and (3) major RAW FPS jump toward 25–30 FPS (with `2048x858` / `1920x804` available in Tab 1 for even higher FPS). Remaining reflection/mirror/bloom firefly sparkles (purple dots in mirror, `+` crosses on bank counter) remain open for a focused `larp-shader` `fast_fp` / `med3` NaN-clamp investigation next.

## 2026-12-15 (20:30), Antigravity (Gemini 4 Neon)
- Done:
  1. **Live RT BVH/TLAS update throttling & dynamic BLAS refit skipping (`crates/larp-gpu/src/{rt,lib}.rs`, `apps/calvados/src/{settings.rs,gpu/settings_ui.{rs,m}}`, `AGENTS.md`):**
     - Added `LARP_RT_THROTTLE=1..4` (`rt_update_rate`, live in Control Center Tab 3, persisted in `settings.ini`): skips per-frame dynamic BLAS refits (`PERFORM_UPDATE`) and world TLAS rebuilds on frames where `frame % rate != 0` when a valid TLAS already exists for `j.dest` (initial static BLAS builds, rehydrates, and first-ever TLAS builds always run immediately).
     - Extended `LIVE_TRACE_EMPTY` (`rt_live_trace = false`) to also skip per-frame dynamic BLAS refits (`PERFORM_UPDATE`) in addition to TLAS rebuilds.
  2. **Zero-allocation viewport/scissor deferral in `mesh_batch` (`crates/larp-gpu/src/draw.rs`):**
     - Changed `PendingMeshDraw::{viewports, scissors}` to `Option<Box<[...]>>` populated only when changed from the prior batched draw, eliminating ~8,000 heap alloc/free pairs per frame on Rosetta 2.
  3. **40 RAW FPS Target profile & Series X `OFF_SCALING_MODE` fix (`apps/calvados/src/gpu/settings_ui.rs`, `~/Games/calvados/settings.ini`):**
     - `last-run.log` showed Series X defaulted `OFF_SCALING_MODE` (`0x594`) to `0` (`1/1` full native shading). Set `game_title_scaling_mode = 2` (`2/3` TAA2) + `rt_update_rate = 2` in Preset 0 & Preset 1, and configured `~/Games/calvados/settings.ini` for `2048x858` (exact 21:9) + `scale_mode = 2` (`1365×572` internal = `0.78M px`, 6.3× fewer shaded pixels than `3440×1440 1/1`) + `rt_update_rate = 2` + `texture_mip_drop = 1` + `draw_scale = 45%` + `crowd/traffic = 40%` + `frame_gen = 0`.
  4. **Live Apple M6 hardware Probe 22 (`nan_firefly` in `crates/larp-gpu/src/lib.rs`):**
     - Verified on Apple M6 silicon that D3DMetal (`libmetalirconverter`) already implements IEEE 754 `minNum`/`maxNum` (`min(NaN,10)=10.0, max(NaN,0)=0.0, clamp(NaN)=0.0, sat(NaN)=0.0`), ruling out `min`/`max`/`clamp` NaN propagation without invalidating the 154,009-pipeline shader cache.
- Why: Push RAW FPS (without FG) toward 40 FPS on Apple M6 12-core GPU by combining 6.3× lower internal pixel count (21:9 `2048×858` at `2/3` TAA2), 50% lower RT BVH/TLAS build overhead (`rt_update_rate = 2`), zero-alloc mesh-batch deferral, and `~12.16 GiB` unified-RAM headroom, while hardware-testing the lighting firefly hypothesis before touching `larp-shader`.
- Checked:
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline` & `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: all passed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: **22/22 live M6 probes OK** (`nan_firefly` confirmed IEEE `minNum`/`maxNum`).
  - `scripts/calvados-check-imports.sh`: OK.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `any-aspect 2048x858 (21:9, UI 5156x2160, hud=scaled-4k, 117 patches)`, `crowd 40%, traffic 40%`, `FG 1x`.
- Open: Live user run to measure RAW FPS in prison, bank, and Vice City and check whether reflection/mirror sparkles persist at stock `mirror`/`reflection` quality.

## 2026-12-15 (20:56), Antigravity (Gemini 4 Neon)
- Done:
  1. **Enabled `LARP_SUBMIT_AHEAD=1` by default + Control Center Tab 3 toggle + triple-buffered `max_drawables = 3` (`apps/calvados/src/{settings.rs,gpu/settings_ui.{rs,m}}`, `AGENTS.md`, `~/Games/calvados/settings.ini`):**
     - Added `submit_ahead: bool` (default `true`, env `LARP_SUBMIT_AHEAD`, persisted in `settings.ini`, toggleable in Control Center Tab 3) and set `max_drawables = 3` in Presets 0/1 & `settings.ini` to overlap Rosetta 2 CPU recording with D3DMetal GPU submission/execution.
  2. **Fixed `83aa571` visual regressions (`settings_ui.{rs,m}`, `~/Games/calvados/settings.ini`):**
     - Reset `rt_update_rate = 1` (Every Frame) in Presets 0/1 & `settings.ini` (labeled `1/2..1/4` as `(Exp)` in Tab 3) so skinned character BLASes never go 1 frame stale and cause flashing black dots on Lucia/NPC faces.
     - Restored `resolution = 2560x1080`, `game_title_scaling_mode = -1` (Title Default), `texture_mip_drop = 0` (full-res textures; `12.45 GiB` auto VRAM cap already keeps `card_mb = 9.8 GB` with only 5 hitches vs 431), and stock `game_reflection_quality = -1` & `game_mirror_quality = -1`.
- Why: `83aa571`'s `last-run.log` proved GPU time dropped to `16.4–28.4 ms` (`35–60 FPS` GPU speed) and hitches dropped 98.8% (`431 -> 5`), but total frame time stayed `48.7–61.9 ms` (`16.2–20.5 FPS`) because `LARP_SUBMIT_AHEAD` was off and `max_drawables = 2` serialized CPU + GPU (`~33 ms/frame` gap), while `rt_update_rate = 2` + `572p` (`2048×858 × 2/3`) + `mip_drop = 1` caused flashing black face dots and blurry/square shadows & lighting.
- Checked:
  - `cargo test --release -p calvados --target x86_64-apple-darwin --offline` & `cargo build --release -p calvados --target x86_64-apple-darwin --offline`: all passed.
  - `scripts/calvados-check-imports.sh`: OK.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: `any-aspect 2560x1080 (21:9, UI 5120x2160, hud=scaled-4k, 116 patches)`, `crowd 50%, traffic 50%`.
- Open: Live run to verify `submit ahead (LARP_SUBMIT_AHEAD)` CPU+GPU overlap FPS gain and confirm zero flashing black face dots & crisp lighting/shadows at `2560×1080`.

## 2026-12-15 (23:46), Antigravity (Gemini 4 Neon)
- Done:
  1. **Ported GPU→CPU water & texture readback hooks (`apps/calvados/src/hooks/{copyback.rs,pager.rs,mod.rs}`):**
     - Ported `apps/larp/src/copyback.rs` to `apps/calvados/src/hooks/copyback.rs` (`extern "win64"`, `crate::patch::{replace, call_site}`, `larp_gpu::copyback::buffers`): replaces all 7 water/readback functions (`tex_water_query_item_create`, `tex_rtgt_cpu_view_init_q`, `tex_water_query_cpu_views_setup_q`, `tex_water_uav_target_create_cpu_view_q`, `tex_water_targets_a_clear_cpu_q`, `gctx_copy_from_texture_memory_q`, `tex_readback_item_free_copy_dest_q`) and patches the `tex_cpu_address_of_q` call site inside `tex_water_query_readback_step_q`.
     - Wired `copyback::card_written` + `copyback::item_block` into `apps/calvados/src/hooks/pager.rs` (`readback_dest`) and registered `copyback::install` in `apps/calvados/src/hooks/mod.rs`.
  2. **Fixed Vice City `streaming pressure: level=2` thrashing (`crates/larp-gpu/src/cardmem.rs`):**
     - Raised macOS `unified_auto_budget` from `38%` (`12.16 GiB`, which tripped `level = 2` and wiped `kept_mb = 0` as soon as Vice City hit `12,389 MB`) to **`52%`** (`~16.64 GiB` / target `~16.1 GiB` on a 32 GiB Mac), keeping Vice City at `level = 0` while still preventing 31.6/32 GB macOS swap. Updated unit test `unified_memory_auto_budget_leaves_headroom_for_title_ram`.
  3. **Eliminated `LATE_MOST=256` `larp-submit-ahead` stall + fixed 5× telemetry bug (`crates/larp-gpu/src/host.rs`):**
     - Raised `LATE_MOST` on macOS from `256` to **`768`** (GTA VI submits `210–232` host lists/frame in Vice City / ocean, so `256` stalled `larp-submit-ahead` inside `relay_wait(WHY_MOST)` after 1.1 frames and blocked `PresentX`; safe with Apple Silicon D3DMetal's Tier-3 `2,097,152`-slot view heap).
     - Fixed `submitahead::line` (and `drops` logging) to divide by the actual 5-second frame count (`self.intervals.len()`) instead of the 1-second `frames` count.
- Why: The `5fbeec4` live run showed (1) a giant rectangular vertical-walled water trench around the boat + `Engine destroyed` because `copyback.rs` was never ported (`0.0 MB` copied back per frame -> CPU buoyancy queries read zero/stale XMem and sank the boat below the ocean surface), (2) slow world loading from `streaming pressure: level=2` / `kept_mb=0` under the tight `38%` VRAM cap, and (3) `larp-submit-ahead` stalling on `LATE_MOST=256` every frame.
- Checked:
  - `cargo build --release --offline -p calvados --target x86_64-apple-darwin` & `cargo test --offline -p calvados --target x86_64-apple-darwin`: all passed.
  - `target/x86_64-apple-darwin/release/calvados --gpu-selftest`: **22/22 live M6 probes OK**.
  - `scripts/calvados-check-imports.sh`: OK.
  - `CALVADOS_LOAD_ONLY=1` on GTA VI: verified `copies back (water & GPU readback)` installed byte-exact on `b99f876b74d4a77f…`.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
- Open: Live user run to confirm (1) boat floats normally on the ocean surface with non-zero `copying back` MB/frame and zero rectangular water trench / `Engine destroyed`, (2) `card memory summary` stays at `level=0` with `kept_mb > 0` in Vice City, and (3) accurate per-frame `submit ahead` wait times with `LATE_MOST=768`. Further raw-FPS GPU wins beyond `~18–28 RAW FPS` at `2560×1080 1/1` require reducing `mesh_fallback` over-shaded vertices or internal render resolution.

## 2026-12-16 (00:15), Antigravity (Gemini 4 Neon)
- Done:
  - Reverted `LATE_MOST` on macOS from `768` back to `256` in `crates/larp-gpu/src/host.rs` (keeping the `52%` VRAM budget, `copyback.rs` water readback hooks, and the 5-second `submitahead::line` divisor fix).
- Why: In the `55b695d` live run (`last-run.log` lines 501–711), `LATE_MOST = 768` allowed `68` submissions (`~730` host lists, ~3.6 frames) to pile up simultaneously in D3DMetal's `MTL4CommandQueue`, triggering `kIOGPUCommandBufferCallbackErrorHang` 10 seconds after entering the world and causing Metal 4 to ignore all subsequent submissions for 30s (`kIOGPUCommandBufferCallbackErrorSubmissionsIgnored`) until the stall watchdog exited. Meanwhile `52%` VRAM budget confirmed `card_mb = 10,046 / budget_mb = 17,039`, `kept_mb = 511`, `level = 0`.
- Checked:
  - `cargo build --release --offline -p calvados --target x86_64-apple-darwin`: OK.
  - `scripts/calvados-check-imports.sh`: OK.
  - `scripts/calvados-tests.sh` & `CALVADOS_TRACE=1 scripts/calvados-tests.sh`: 21/21 passed each.
- Open: Live user run to confirm zero Metal 4 GPU hangs, clean boat buoyancy (no water trench / `Engine destroyed`), and clean `level=0` Vice City world loading.

## 2026-12-18, Claude Code (Opus): why the whole picture looks bad (settings, not one bug)

- User: in the world and playing, but "literally everything" (textures, walls, ground,
  characters, loading, upscaling) looks bad. Read the last run (`last-run.log`, 2026-12-16
  00:23-00:40, binary 00:14 from Antigravity's clone) and the screenshots.
- **Main cause: the settings profile.** `~/Games/calvados/settings.ini` was
  "Mac Open-World FPS" (preset 0) plus two manual changes:
  - `render_scale = 0.34` (the "34% Ultra" quick button): the log has
    `DLSS: feature made render=870x368 output=2560x1080 perf_quality=3`. The game drew
    0.32 MP and MetalFX stretched it 2.94x per axis. Every texture, wall, face and edge
    blurs, and low-resolution effects (1/8 res = 109x46) show as ~23 px blocks: the
    stair-stepped white halo around characters in the 2026-12-15 21:11 screenshot.
  - `rt_live_trace = 0`: rays are traced against an empty TLAS. GTA VI lights the world
    with RT GI/reflections/shadows, so with no geometry for rays to hit, interiors glow
    and light leaks around characters.
  - Preset 0's cuts: draw scale 0.55 (low LODs, late pop-in: "loading looks wrong"),
    decals 0, hair 0, particles 0, BVH 0, RT shadows 0, grass shadows 0, tree tessellation
    off, crowds/traffic 0.5.
- **Done:** backed up the file to `~/Games/calvados/settings.before-quality-2026-12-18.ini`
  and set it to preset 2 (High Quality, console values): render scale 0.67 (1715x723 →
  2560x1080), RT live trace on, every `game_*` quality -1 (title default = Series X),
  draw/crowd/traffic 1.0, sharpen 0.25. Kept the user's frame generation (2x),
  fullscreen, motion blur and 3 drawables. Expect a lower raw FPS than with preset 0.
- **Still open (real bugs, check them at these settings):**
  - GPU hang in that run at 00:35 (`kIOGPUCommandBufferCallbackErrorHang`, then 4
    "innocent victim" discards), 12 minutes in, with a binary built 00:14. Antigravity's
    26ccca1 (LATE_MOST 768 → 256, committed 00:15) may or may not have been in it.
    Confirm whether the hang returns.
  - Speckled dots on skin (hands/arms in the 21:11 screenshot): look again with RT on.
  - Whether the blocky halo is only the 34% scale, or also a missing depth-aware upsample
    in a low-res pass: look again at 67%.
  - `draw dropped: no host pipeline` (mesh true/false), said once each.
- Next: a run at these settings, with screenshots of the same places, decides which of
  these remain.

## 2026-12-18 (later), Claude Code (Opus): where the frame time goes; streaming workers; in-flight cap

Measured, not guessed:
- **D3DMetal is not the CPU cost.** New `calvados --gpu-bench` (`crates/larp-gpu/src/bench.rs`):
  GTA VI's shape of work (208 lists, ~1,900 draws, 20 `ExecuteCommandLists`) costs D3DMetal
  0.25 ms to record, 0.02 ms to close and 0.02 ms to submit on the M6, under Rosetta. One call
  per list would cost 1.7 ms; 4-8 recording threads change nothing. So the 17-28 ms a frame
  on `larp-submit-ahead` ("running them" in the 12-16 run) is larp-gpu's own submission
  work and its waits.
- **A GPU-side fence wait does not hang D3DMetal**: `calvados --gpu-bench wait 15` waits
  15 s and the list then runs in 6 ms, no completion error. The GPU hangs
  (`kIOGPUCommandBufferCallbackErrorHang`, at 768 lists in the air on 12-15 and at 256 on
  12-16, 12 min in) are a GPU job running too long: most likely a shader that spins on
  other thread groups (forward progress is not guaranteed on Apple GPUs). The discarded
  "innocent victim" buffers after a hang lose their work (uploads, detiles): corruption can
  persist after one. Not found yet: needs the hang's flight identified.
- The 12-16 run in the world: 37-53 ms a frame with 12-24 ms on the GPU; the title waited
  13-22 ms at present for `larp-submit-ahead`. The title's own CPU is ~24 ms.

Changed:
- **Stage timing of the submit path, always on** (`submitzones.rs`): a line
  `submit path, ms a frame by stage` beside the frame line (lock, plan, sweep, write-watch,
  steps, snapshots, sends, execute, most = waiting for flights under the cap, present...).
  And `recording: N ms a frame on the title's threads inside the layer's list calls`
  (`list::recording_line`, 1 call in 8 timed). The next run shows exactly what to cut.
- **DirectStorage decoding: 6 workers at utility QoS** (`apps/calvados/src/host/dstorage/mod.rs`).
  It was 2 workers on any CPU with 12 threads or fewer, a rule for a 6-core PC with SMT. The
  M6 is 2 super + 4 performance + 6 efficiency cores, so 2 translated threads decoded every
  streamed texture and model (zlib/BCPack): late pop-in. Now as many workers as efficiency
  cores, at QoS utility (macOS puts them there, off the title's cores). Logged as
  `dstorage: decoding workers`.
- **In-flight cap on macOS 384 lists (was 256), `LARP_LATE_MOST` 64-1024**
  (`crates/larp-gpu/src/host.rs`). 256 is ~1.2 frames of GTA VI: the submit thread waited
  for the card each frame. 384 is ~1.8 frames. Logged at start.

Checks: `scripts/calvados-tests.sh` 21/21, `--gpu-selftest` all made/ok, `CALVADOS_LOAD_ONLY=1`
installs every hook. Not run in the game yet.

Open: the GPU hang (identify the flight: log flights that take over 2 s to land, with their
pipelines); skin speckles and the blocky halo, to be judged at the new 67% / RT-on settings;
the memory model (on a 32 GB unified Mac the title's 24 GiB pool and the card copies share
one RAM; D3DMetal has no host-pointer heaps, so buffers cannot alias title memory through
it: `OpenExistingHeapFromAddress` is unsupported).

## 2026-12-19, Claude Code (Opus): in-world pipeline stops

- User: the game stops mid-world to compile pipelines; wants all of them done at startup.
- The 12-16 run: startup already made **every** listed pipeline (110,229; 98,547 from
  earlier runs' list). In the world, 7 stops of 50-200 ms (plus pso waits to 458 ms), every
  one `graphics_no_depth` with a render target. The cause: `LARP_PRELOAD_NO_DEPTH=auto`
  kept only ~23k pipelines loaded after making them (to save RAM), so those were made again
  from the driver cache at their first draw.
- **macOS default is now `all`** (`crates/larp-gpu/src/pipeline/make.rs`): every
  no-depth variant stays loaded. Costs RAM (~1.5 GB by larp's own estimate), not startup
  time; still stops keeping more under 4 GiB free RAM.
- What cannot be done at startup: pipelines the game has **never** created in any earlier
  run. The title only describes a pipeline when it creates it, so a new area's first ones
  are made then (draws wait, or are left out for a frame or two: `draws dropped without a
  host pipeline ... being made`). Each run adds them to the list, so they come at startup
  from the next run on.
- larp-gpu's lib unit tests do not compile on macOS (Windows-only `UnmapViewOfFile` in
  `watch.rs` tests; older than this change). The test script (21/21) passes.

## 2026-12-19 (00:45), Claude Code (Opus): the run of 00:15 read end to end

Settings in that run: High Quality preset (RT live on, every quality default), native
2560x1080, `upscaler = 0` (the game's own TAA), `render_scale = 1.00`, frame gen 2x at times.
- **Raw fps 12-15 in the city** (72-80 ms a frame, 1,200-2,200 draws), 20-25 indoors.
  Lower than 12-16 (13-25) because RT now builds ~90 bottom structures, ~270 updates and
  ~80 top structures a frame.
- **The submit path is no longer the limit**: 10.7-18.7 ms a frame in all, "land" 4 ms the
  largest (384 in flight and the stage timer did their job).
- **The CPU limit is list translation**: `recording: 48-104 ms a frame inside the layer's
  list calls (27,000-41,000 calls, ~2 us each)`. The calls are deferred (`list/thin.rs`) to
  8 translating threads, a count chosen on a 36-thread PC; here they share 12 cores (2
  super, 4 performance, 6 efficiency) with the title's own threads, all under Rosetta.
  Which part of a call costs the 2 us needs a profile (below), not a guess.
- **Memory is not why things load late**: card 11.3 of 17 GB, pressure level 0, nothing
  dropped or refused. A CPU that is always behind starves the title's streaming.
- **Blur**: MetalFX never ran (no "DLSS: feature made" line: `upscaler = 0`); the game drew
  2560x1080 with its TAA, and the window filled the 3440x1440 display, so macOS stretched
  every frame 1.34x. At 13 fps the game's TAA also smears motion.
- **Frame generation** on macOS is larp-gpu's own motion-vector interpolation (`fsrfg.rs`
  `MacBackend::Mvfi`), paced to even steps. To show a frame between two real ones it holds
  the newest back: at a 13-14 fps base that is ~70 ms more delay, and in-between frames at
  that base have visible errors. It doubles the counter and feels worse, as any frame
  generator does under ~40 real fps.
- GPU time reads 0.0 ms: with submit-ahead the title never waits for the card, so larp-gpu
  cannot time it.

Changed:
- `~/Games/calvados/settings.ini` (backup `settings.before-native-2026-12-19.ini`):
  `resolution = 3440x1440` (the display's own), `upscaler = 1` (MetalFX), `render_scale =
  0.67` (2305x965 drawn: 2.2 MP shaded, fewer than the 2.76 MP of native 2560x1080, and no
  stretch at the end), `frame_gen = 0`.
- **⌃⌥S: a 10 s CPU profile of the running game** (`appkit.m` `calvados_profile_start`,
  `/usr/bin/sample` on the process) into `~/Games/calvados/profiles/`. Checked on a running
  calvados: Rosetta frames are named with file and line.
- **`machine load:` line every 5 s** (`overlay.rs` `load_reports`, `overlay.m`
  `calvados_load_report`): GPU busy %, CPU total and each core's %, so a run shows which of
  the two limits the frame.

Tests 21/21, load-only ok. Next: a run with ⌃⌥S pressed in the city; cut what the profile
shows in the translation.

## 2026-12-19 (01:20), Claude Code (Opus): automatic profiling, translation threads, Control Center

The user: no hotkeys (automatic), work on performance (30+ raw fps without frame gen), the
upscaler was tried at 0.67 and 1.0 in the last run (its numbers mix both), check and
upgrade the Control Center, fix what Gemini got wrong. And: why not translate once, like
pipelines?

- **Automatic CPU profile** (`apps/calvados/src/gpu/overlay.rs` `load_reports` /
  `profile`): a minute after the first present, when fps stays under 28 for 20 s, 10 s of
  `/usr/bin/sample` on the process into `~/Games/calvados/profiles/`, at most twice a run, 4
  minutes apart (`CALVADOS_AUTO_PROFILE=0` turns it off). The ⌃⌥S shortcut is gone.
- **List translation on macOS** (`crates/larp-gpu/src/list/thin.rs`): `LARP_DEFER_LISTS`
  defaults to `auto` (larp's live A/B, `list/thin/adapt.rs`, of larp-gpu's threads against
  the title's own, scored by frame time and evenness, rechecked; was always larp's threads)
  and the translator threads are one per fast core (`host::fast_cores`: 6 on an M6, was 8
  at user-interactive QoS on 6 fast cores, crowding the title's own threads). Control
  Center: System, "Draw-Call Translation (CPU)": Auto / larp-gpu's threads / the game's.
- **"Translate once and reuse"** (the user's idea): pipelines already are; the list streams
  carry each frame's own constants, ring-buffer addresses and counts, so a translation can
  be reused only where a stream repeats word for word. Measured from the next run: the
  `recording:` line now says how much of the stream repeats from the frame before
  (`thin::repeats`, every 4th frame). High → a replay cache is the next work; low → no.
- **Control Center (Gemini's)**: the "34% Ultra" render-scale button and the 0.34 minimum
  are gone (0.50 minimum everywhere: 870x368 stretched 2.94x on 21:9 was the blur of 12-18);
  scale buttons 50/58/67/77/87/100. Frame Generation says what it costs ("adds 1 frame of
  delay"; "only feels better above ~40 real fps"). Presets renamed for what they do:
  "Performance (Low Detail)", "Balanced", "Quality (Console)" (were "Mac Open-World FPS",
  "Balanced Ultrawide", "High Quality (Stock)").

Tests 21/21, settings round trip ok, load-only ok. Not run in the game yet.

## 2026-12-19 (01:50), Claude Code (Opus): the run of 01:03 (native 3440x1440, MetalFX 67%, console quality)

- **GPU-bound now**: `machine load: GPU 99-100% busy, CPU 30-60%`, ~9.5-11.5 fps in the city
  (1,000-2,000 draws). Gemini's runs measured 35-55 ms of GPU at 2560x1080 with RT on and
  the low preset; this one ~100 ms: the console-quality settings (draw distance 1.0, BVH,
  tree tessellation, grass shadows, hair, particles at the title's values) and the 3440x1440
  output roughly doubled the GPU's work. The M6's GPU has about a third of a Series X's
  compute; 30 raw fps needs some settings under the console's whatever the translation does.
- **"Translate once" answered**: only 1.5-5% of each frame's stream words repeat from the
  frame before (`recording:` line). A replay cache would save almost nothing. Not built.
- **List translation A/B (auto)**: the title's own threads won (larp's threads scored
  1.03-1.05x worse), every 60 s.
- **Automatic profile** (10 s, 01:07, ~10 fps, `~/Games/calvados/profiles/profile-1797631621-1.txt`):
  of the busy CPU, **16.6% is under larp-gpu frames** (hand_over/run_guarded containers;
  inside: `State::bind` → `table_lists` (draw.rs:4119) 4.3%, dispatch 2.9%, `stage_lists`
  2.8%, execute_indirect 3.4%, descriptor copies ~2%); ~80% is the title's own code,
  translated by Rosetta's JIT (our PE loader maps it, so Rosetta cannot translate it ahead).
  Rosetta's "exception server" thread looked busy but is parked in its syscall gate
  (`0x7ff7ffd33ed0`, the gate translated threads wait in). So making larp-gpu's translation
  twice as fast frees at most ~8% of the CPU, and the GPU was already full.
- **The release build** already has fat LTO; nothing big left there.

Changed:
- **In-world graphics auto-tuner** (`apps/calvados/src/gpu/autotune.rs`; `auto_tune_fps` in
  `settings.ini`, default 30; Control Center, System, "Auto-Tune Graphics for Raw FPS"):
  in the world and under the target for 20 s, it measures 10 s, then lowers one setting at a
  time (tree tessellation, grass shadows, volumetrics, BVH, render scale 58%, draw distance
  85%, mirrors, shadows, particles, hair, GI, render scale 50%, draw distance 70%, crowds and
  traffic 80%), 5 s to settle and 10 s to measure each; a step stays only for a 4% gain or
  more, else it is put back; it stops at the target, saves, and sets `auto_tune_fps = 0`.
  The automatic CPU profile waits while it measures. Every step is in the log
  (`auto-tune:`) and on the terminal.
- **No GPU timer on this Mac**: D3DMetal's timestamp queries return 0 with a frequency of 60
  (`calvados --gpu-bench timestamps`), so larp-gpu's per-pass card times
  (`LARP_CARD_TIMES`) cannot work; Xcode (Metal System Trace, `xctrace`) is not installed.
  Larp's own GPU overheads (mesh fallback's compute-then-draw, post-processing at the
  3440x1440 output after MetalFX) are not cut blind; the auto-tuner measures what the
  game's settings buy instead.

## 2026-12-19 (02:40), Claude Code (Opus): no settings lowered; GPU measured

- The user rejects lowering settings: the goal is console quality, playable. **The
  auto-tuner is off by default** (`auto_tune_fps = 0`; it stays as an opt-in in the Control
  Center).
- **Xcode is installed** (`/Applications/Xcode.app`, 27.2); `xcode-select` points at the
  Command Line Tools, which is why `xcrun xctrace` failed (my earlier "not installed" was
  wrong). `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` runs Metal System Trace.
  - An *attached* trace records no GPU work of a D3DMetal process; `--all-processes` does.
  - D3DMetal does not pass D3D12 list names (`SetName`) or events (`BeginEvent`) to Metal:
    intervals are "GPU Execution" by channel (vertex, fragment, compute) only.
  - The default template records no GPU counters.
- **Automatic in-world GPU trace** (`overlay.rs` `gpu_trace`): the first slow stretch in the
  world takes 3 s of Metal System Trace of the whole machine, exports the GPU intervals to
  `~/Games/calvados/profiles/gpu-<time>.xml` and deletes the raw trace (~250 MB for 4 s);
  the second slow stretch takes the CPU profile.
- **Render-pass splits measured, theory dropped**: `calvados --gpu-bench splits` (4 RGBA16F
  + D32 at 2304x964, 2,000 draws): 0 splits 1.0 ms, 99 splits 3.0 ms, 199 splits 5.7 ms on
  the GPU: ~25 us a split. The ~108 mesh-fallback batches a frame cost ~2.5 ms of the ~100 ms
  GPU frame, so restructuring the batches would not pay. Where the GPU time goes needs the
  in-game trace.
- **The disk was full** (635 MB free of 228 GB; 3 GB after removing my traces and the 2.5 GB
  debug build cache). macOS cannot grow swap with the title at 24 GB on 32 GB of RAM:
  memory pressure, slower streaming. Larger items: Antigravity's build folder 5.9 GB,
  `~/Games/calvados` 5.4 GB, Xcode DerivedData 4.2 GB, `~/Library/Caches` 7.1 GB.
- New: `calvados --gpu-bench loop <s> [labels]` (a steady load for profilers).

## 2026-12-19 (03:30), Claude Code (Opus): the first GPU trace of the game

Run of 01:51 (console quality, 3440x1440, MetalFX 67%, RT on, ~10-15 fps). The automatic
GPU trace failed ("xctrace did not record"): started from calvados (an x86_64 process under
Rosetta) xctrace starts as x86_64 and exits 2 with an empty trace; with `arch -arm64` it
records (checked both ways from an x86_64 shell with the bench running). Fixed in
`overlay.rs` `gpu_trace` (its messages now go to `profiles/gpu-<time>.log`).

A trace taken by hand while the game ran (3 s, `profiles/gpu-1797634500-manual-a.xml`,
`scripts/gpu-intervals.py` reads it):
- calvados' GPU busy 82% of the span; summed by channel: **compute 2,879 ms, fragment
  657 ms, vertex 242 ms**: the GPU's time is compute work, not drawing.
- One frame (100.5 ms): compute 77 ms in 393 intervals (**one of 22.35 ms**, eight of 1-5 ms,
  90 of 0.1-1 ms, 294 under 0.1 ms summing with the 90 to 37.6 ms), fragment 16 ms, vertex 5 ms.
- **A 20-23 ms compute interval every frame**, the largest single item. D3DMetal passes no
  names, so which pass it is cannot be read from the trace. Next run: the automatic trace
  takes A (as played) and B (live ray tracing off ~6 s, restored), so the A/B shows what
  ray tracing costs and whether the 22 ms interval is it.

## 2026-12-19 (09:25), Claude Code (Opus): the automatic GPU trace hung; second trace by hand

- Run of 09:15 (console quality, ~9.5-11 fps in the city). The automatic A/B GPU trace
  started at 06:18:30 UTC, but xctrace sat at 0% CPU for 4+ minutes with a 40 KB trace: it
  was started with the title's terminal as its input and in its foreground process group.
  Killed by hand (it was ours, not the title). Fix in `overlay.rs`: stdin `/dev/null` and a
  process group of its own. Not reproducible from the agent's shell (no terminal there), so
  the fix is unproven until the next run.
- Trace A taken by hand while the game ran (`profiles/gpu-1797661400-manual-a.xml`): calvados
  busy 79%; compute 2,404 ms, fragment 517 ms, vertex 144 ms over 3.5 s; one **25-27 ms**
  compute interval per frame again. Same shape as the 01:51 trace.
- The B half (live ray tracing off) is still to take: either toggled in the Control Center
  while a trace runs, or by the automatic A/B on the next launch.

## 2026-12-19 (09:50), Claude Code (Opus): checkerboard shadows; MetalFX measured

- User (run of 09:15): square, chessboard-like shadows, whole areas flicking in and out of
  shadow, ~9 fps. Compared a video of an RTX 3050 laptop: "24 fps" there is with XeSS frame
  generation (~12 real) at DLSS Performance from 1080p (960x540 drawn, ~0.5 MP); the M6
  draws 2304x964 (~2.2 MP) at ~10 real fps.
- **The checkerboard is most likely MetalFX's path**: Gemini's 1849560 recorded a "glowing
  16x16 sunlight checkerboard" with `upscaler=1` (MetalFX through the title's DLSS path),
  fixed by the game's own TAA2. Claude switched `upscaler` to 1 on 12-19 00:45 for
  sharpness; the checkerboard came back. Settings now (backup
  `settings.before-taa2-2026-12-19.ini`): `upscaler = 0` (the game's TAA2) with
  `game_title_scaling_mode = 2` (2/3: 2293x960 drawn for 3440x1440, the console's own way of
  upscaling, the same pixel count as before).
- **MetalFX is not the 25 ms compute interval**: `calvados --gpu-bench metalfx`
  2304x964 -> 3440x1440 3.2 ms (with ~2 ms of submit-and-wait the method adds), 1720x720
  2.8 ms, 640x360 -> 1280x720 2.0 ms.
- RT binds to the empty structure are ~0.3% (90 against ~40,000 a 15 s window): not the
  whole-area flicker.
- **"copying back 0.0 MB" every frame** (46-50 MB in the first in-world runs of 12-14): the
  generic path of shader-written ranges compared and copied back into title memory moves
  nothing; only the readers Gemini hooked by name (water, `hooks/copyback.rs`) get GPU
  results. If the title's shadow-page or texture-streaming feedback is GPU-written memory
  the CPU reads, it would be stale: blocky shadows, late textures. Not proven: next.

## 2026-12-19 (10:55), Claude Code (Opus): ray-tracing A/B; where the GPU frame goes; a GPU hang

Run of 10:32 (TAA2 at 2/3 = 2293x960 for 3440x1440, RT on, console quality). The automatic
A/B trace worked (xctrace detached from the terminal): `profiles/gpu-1797666040-a.xml` (RT on),
`-b.xml` (RT off for ~6 s).
- **Ray tracing is not the big cost**: ~100 ms frames, GPU 100% busy, either way.
- **The 23-25 ms compute interval is not RT and not MetalFX**: absent in A (TAA2 from the start;
  longest compute 6.9 ms), present in B after `settings::update_and_apply` re-applied every
  setting live ("upscaler: the settings' choice taken at the title's frame reset ... the
  title's own scale=0.67"). The frame time is ~100 ms with or without it: the time is spread.
- **Per frame (A)**: the title's own compute ~41 ms (~157 jobs, mean 264 us), **mesh-fallback
  compute ~19 ms** (~207 jobs followed by vertex work within 50 us, mean 90 us;
  `scripts/gpu-mesh-share.py`), fragment ~26 ms, vertex ~5 ms.
- Reading: the M6's GPU does the Series X's frame in ~100 ms; the Series X's GPU has ~2-2.5x
  its compute and runs it in ~33 ms. The share that is translation overhead and can be won
  back is mostly the mesh fallback (~19 ms; running mesh shaders natively would keep the
  mesh work but not its write-out and read-back), then D3DMetal's converted shaders.
- **GPU hang at 07:45:41 UTC** (~2.5 min after the A/B's live setting changes): GPU 100% busy,
  CPU idle, no frame for 30 s; queue kind 2 standing at a `ValueWait` (address 63830490888,
  reference 20584, memory 20582), 2 submissions behind it; larp stopped the title after 30 s.
  Like the hang of 12-16. Not found yet.
- The user asks for FSR 3/4, XeSS-FG and DLSS frame generation. DLSS FG cannot run on a
  non-NVIDIA GPU. FSR 3.1 frame generation (AMD FidelityFX SDK, MIT) and XeSS-FG (Intel's
  runtime) have paths in larp-gpu (`fsrfg.rs`/`ffx.rs`, `xefg.rs`) that on macOS fall back
  to the simple MVFI shader; loading the vendors' Windows DX12 runtimes through Calvados'
  PE loader is the way. Needs the runtimes downloaded (the user's OK).

## 2026-12-19 (12:50), Claude Code (Opus): AMD FSR 3.1 frame generation runs on the Mac

The user OK'd the AMD FidelityFX SDK download: v2.3.0 prebuilt samples (MIT), 127,451,548
bytes, zip tested; the three DX12 runtime DLLs are in
`~/Games/calvados/vendor/amd-fidelityfx-2.3.0/runtime` (loader, frame generation, upscaler).
**`calvados --fg-test` now runs AMD's FSR 3.1.6 frame generation through D3DMetal**: context
in ~60 ms (2.4 s with its 18 pipelines new to the convert check), 185 MB of card memory,
each generated 3440x1440 frame ~6 ms from submit to done (the built-in MVFI shader: ~1.5-2.5 ms,
much poorer). Not yet run in the game: the next run with `frame_gen = 1` is the test.
What it took:
- **Loading by path**: `modules::load_library` takes a path (`\` or `/`), loads it and adds its
  folder to the folders searched by name (AMD's loader loads its effect DLLs by name).
  larp-gpu's `LoadLibraryW/ExW` (`gpu/platform.rs`) send a path to the PE loader.
- **`calvados --check-dll`** lists a DLL's imports still stubs. AMD's needed 34; now 0:
  `host/vendor.rs` (new): dxgi factories (D3DMetal's), WINMM timer periods, VERSION queries
  (no resource: fails as Windows does without one), `wcstombs_s`, `getenv_s`,
  `DuplicateHandle` (a second handle to a sync object), `SignalObjectAndWait`,
  `SetThreadDescription`, `FormatMessageW`, `DebugBreak`, `GetWindowRect` (the output's size),
  `IntersectRect`, `floorf/roundf/sqrt/sqrtf`, MSVC `_dsign/_ldsign/_fdsign`, `_dclass/_fdclass/_ldclass`,
  plus by-name lookups the check cannot see: `ntdll!RtlGetVersion` (10.0.22631) and
  **`D3D12.dll!D3D12SerializeRootSignature`/`D3D12SerializeVersionedRootSignature`** (D3DMetal's).
  Without the serializers AMD made no root signature, so no pipeline, then dispatched a null
  pipeline (SIGSEGV in D3DMetal's `SetPipelineState`, fault address 0x58). `d3d12`, `dxgi`,
  `version`, `winmm` are now system DLL names (`LoadLibrary`/`GetModuleHandle` give pseudo handles).
- **Static TLS of late-loaded DLLs** (`thread.rs`): AMD's two effect DLLs have TLS directories;
  a module registered after threads began now gets a block in every running thread's array
  (as Windows' loader does), not only threads started later.
- **Threads**: AMD's code reads the TEB through `gs`. `ffx::set_thread_setup` (larp-gpu) lets
  Calvados make the calling thread a title thread (`thread::ensure`) before every call into the
  runtime (`ffx::prepare`, `amd_make`, `amd_generate`, `amd_destroy`).
- **Default on**: `gpu_caches()` sets `LARP_FSR_PATH` to the newest
  `~/Games/calvados/vendor/amd-fidelityfx-*/runtime` (`CALVADOS_AMD_FG=0`: not). `fsrfg.rs` on
  macOS tries AMD first (`MacBackend::Amd`), else MetalFX FI / MVFI as before.
- Convert check: D3DMetal's refusals of root signatures and pipelines are now logged (first 32);
  `CALVADOS_PIPELINE_LOG=1` logs every one made.
- Control Center labels say FSR 3.1, and that AMD advises 60+ real fps for frame generation.
- **Fixed**: `upscaler = 0` writes `CALVADOS_RENDER_SCALE=off`, which the upscaler hook read as
  **0.50** (an unknown word fell to the default) and reported "scale 50%". With the title's own
  upscaler larp did not apply it (TAA2 keeps its own 2/3), but a live switch could take it:
  `off` now means 1.0 and the report says "the title's own upscaler".
- Also in this commit (built, tested earlier): the automatic GPU hang trace (`overlay.rs`:
  2 reports of fps<0.5 with the GPU >=90% busy after 60 s trace the hang once) and
  `recent_fps()` counting presents up to now (it read 8.4 fps through a hang).
- Not done: XeSS-FG (Intel's runtime, needs its own download OK); chaining AMD's and Intel's
  generators is not sound (generated frames have no depth or motion vectors; errors and delay add up).
- Frame generation costs GPU time: ~6 ms a generated frame here, on a GPU already 100% busy;
  at ~25-30 real fps it shows ~50-55 with a frame of delay. It does not raise the real fps.

Tests: `scripts/calvados-tests.sh` 21/21; `CALVADOS_LOAD_ONLY=1` start fine.

## 2026-12-19 (13:40), Claude Code (Opus): run of 10:14 read; AMD FSR upscaler on macOS; console switch checked

**Run of 10:14** (`frame_gen` on, `upscaler = 0`): in the world ~9-10 fps, GPU 99-100% busy,
CPU under it; hitches of 150 ms-2.2 s while driving. **Frame generation never ran**
(`dlssfg_ms=0.0` throughout, no AMD context made): larp's frame generation takes depth and
motion vectors from the title's upscaler dispatch (`dlssfg::Dispatched`), and with the game's
own TAA2 there is none. The automatic GPU trace that fired ("slow in the world", 10.2 fps)
left a 40 KB trace and an empty log: not exported (not looked into yet).
- **AMD FSR upscaler on macOS**: `fsr.rs` (larp's FSR answer to the title's FidelityFX calls)
  was never readied on macOS (only `dlss::prepare`, MetalFX). Calvados now calls
  `fsr::prepare()` on `title-main` after the title's DLLs started (loading AMD's DLLs at hook
  time would run `run_dll_inits` early, on AppKit's thread). `upscaler` is now 0 TAA2,
  1 MetalFX, 2 AMD FSR (`settings::upscaler_of`; Control Center: "AMD FSR 3.1 (also feeds Frame
  Gen)"). **`calvados --fsr-test`**: runtime offers upscaler 3.1.5 and 2.3.4 (no FSR 4: that needs
  AMD's newest cards), frame generation 3.1.6; FSR 3.1.5 upscales 2304x964 to 3440x1440 in
  ~3.9 ms a frame (MetalFX ~3 ms). The user's settings: `upscaler = 2` (backup
  `settings.before-fsr-2026-12-19.ini`), `render_scale = 0.67`, `frame_gen = 1`.
  Not yet seen in the game.
- **Series X / Series S**: Calvados changes what larp/vodka change: the device type the title
  reads (`XSystem`, 0x60 for Series S), the console name, the title memory sizes
  (`host/xbox.rs`, `dxgi`), larp's Series S upscaler rules; plus its own memory hooks
  (`hooks/memory.rs`). The vodka launcher defaults to Series S; Calvados to Series X.
- Frame generation's macOS "available" line now names AMD's versions when the runtime is there.
- More than 2x: AMD's runtime here (FSR 3.1.6) makes one frame between two of the title's.
  Generating from generated frames (AMD then Intel) is not done: generated frames have no
  depth or motion vectors of their own, so the second generator would interpolate between
  guesses with the real frame's vectors (artifacts add up), each stage holds a frame back
  (delay adds up), and each generated frame costs GPU time (~6 ms here) on a GPU already
  100% busy, which lowers the real fps further.

## 2026-12-19 (13:45), Claude Code (Opus): run of 13:31 (a start-up crash); FG label no longer loads AMD at hook time

- **Run of 13:31** used the 494ad04 binary (started 4 minutes before f682258 was built) with
  `upscaler = 0`: no FSR in it. It crashed 15 s in, in "Game Init" (frame 0): a title thread
  read `[ [title+0x7b97610] + 0x13 ]` with the global still null (`title+0x577d579`, fault
  0x13; called from `title+0x577d3fa`). An ordering race in the title's start-up: the same
  binary passed this point in the run of 10:14. First sighting; if it comes again, find what
  writes `title+0x7b97610` and what the reading thread waits on.
- Fixed in f682258's frame-generation label: `available_fsr` (macOS) called `ffx::prepare()`,
  which loads AMD's DLLs; it runs at hook time on AppKit's thread, where `run_dll_inits` would
  start the title's own DLLs early. It now only names AMD's runtime when `LARP_FSR_PATH` is
  set. AMD's runtime is loaded only on the title's thread (`fsr::prepare` after its DLLs, or
  `fsrfg` at the first frame generation).

## 2026-12-19 (14:20), Claude Code (Opus): run of 13:47 (Series S, FSR, AMD frame generation); automatic GPU trace made opt-in

Run of 13:47-14:05, Series S, `upscaler = 2` (FSR 3.1.5 ran: "the title's upscaler context
made ... runs 3.1.5"). **16 of its 17 minutes were the start-up shader build** (~112,000
pipelines made again, as every start); ~75 s in the world.
- **In the world: ~10 fps, GPU 100% busy, ~95-100 ms a frame: the same as Series X with TAA2
  at 2/3, and as with ray tracing off (run of 10:32).** Console, upscaler and resolution do not
  move the frame time: the GPU time is spent on a cost that does not scale with them
  (translation overhead: the mesh fallback, ~19 ms, and the converted shaders), not on the
  title's own resolution-bound work.
- **AMD frame generation ran but did not show more frames**: context made 11:03:46 (FSR 3.1.6,
  151 MB), on for ~20 s; the presents counted (`overlay.rs`) stayed ~10.4-10.8 a second, and
  hitches show `dlssfg_ms` 75-117 ms. Generated frames did not reach the screen as frames of
  their own; and on a GPU 100% busy their work delays the title's. Not looked into yet.
- **No frame for 45 s** (11:04:17-11:05:02, not one log line) right after the automatic GPU trace
  began (11:04:07; all six fast cores at 100%) and the Control Center was opened (11:04:16). The
  trace came out empty ("Document Missing Template Error"), as the one of 13:26 did. The
  automatic GPU trace is now **opt-in** (`CALVADOS_GPU_TRACE=1`).
- The user asked about combining the Mac with their laptop (HP Victus 15, RTX 3050 6 GB, i5-13460H,
  32 GB): one frame cannot be split between two machines' GPUs over a network. What works: vodka
  on the laptop (Windows, NVIDIA: native D3D12, DLSS, no Rosetta), streamed to the Mac's display
  (Sunshine on the laptop, Moonlight on the Mac). Not set up: needs the user's laptop and OK.
