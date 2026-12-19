# Working on Calvados (for every AI agent: read this first)

This file is the entry point for any agent working in this repository: Claude Code,
Antigravity/Gemini, or anything else. Several agents may work on the project **at the
same time**, so the documentation is how they stay in step. Read this file, then
[`docs/calvados/STATUS.md`](docs/calvados/STATUS.md) (where things stand, who is doing
what), then the latest entries of [`docs/calvados/WORKLOG.md`](docs/calvados/WORKLOG.md).

## The rule: document everything you do

Every piece of work leaves a written trace, so the next agent (or one working in
parallel) can pick it up without asking:

1. **Before you start**, claim the task in the *In progress* table of
   `docs/calvados/STATUS.md` (agent, task, files or area, date), and commit and push that
   claim, so others see it.
2. **Every commit** says what changed, *why*, and how it was checked (the test, the
   run, the numbers). Commit messages are the detailed record; keep them that way.
3. **When you finish a task or a session**, append an entry to
   `docs/calvados/WORKLOG.md` (format at the top of that file), update `STATUS.md`
   (where GTA VI stops now, known issues, next steps; remove your claim), and push.
4. Design changes that outlive a task (a new subsystem, a new environment variable, a
   new test) also go into [`docs/calvados.md`](docs/calvados.md) (architecture) and, for
   variables, the table below.

If it is not written down and pushed, the other agents do not know it happened.

## The user's rules (every agent, always)

- **Never suggest or mention Just Cause 4.** The target is GTA VI only.
- **Always give the full, absolute-path run command** (binary and game path), ready to paste.
- **Agents never run the game.** Only the user does. Allowed: `CALVADOS_LOAD_ONLY=1`,
  `calvados --gpu-selftest`, `scripts/calvados-tests.sh`, spikes.
- **No downloads without the user's OK; networking stays off.**
- **Windowed by default**: the user must be able to reach the rest of the desktop
  (`CALVADOS_FULLSCREEN=1` only on request).
- **Fix real causes; never hide a problem** (no silencing warnings or skipping work to
  make numbers look good), and say plainly what is not fixed or not verified.
- **IMPORTANT — Every new feature or setting MUST be wired into the Control Center overlay (`F10`)**:
  Whenever you add a new subsystem, toggle, graphic/shader/RT/audio/input/display/performance
  option, environment variable, or mod hook to Calvados, you MUST connect a direct, real-time
  (or clearly marked restart-required) control for it in the Control Center overlay
  (`apps/calvados/src/settings.rs` + `apps/calvados/src/gpu/settings_ui.rs` / `settings_ui.m`),
  persisted in `~/Games/calvados/settings.ini`. Do not leave new capabilities hidden behind
  env vars only.
- Don't waste the user's runs: add the logging a run needs *before* asking for it, and
  read `~/Games/calvados/last-run.log` yourself instead of asking for pastes.
- Commit and push every step; Claude's commits end with its Co-Authored-By line.
- Handoffs between agents go in [`docs/calvados/HANDOFF.md`](docs/calvados/HANDOFF.md).

## What the project is

Calvados runs **Xbox Series titles natively on macOS**: the title's x86-64 code runs in
a native macOS process (Rosetta 2 on Apple silicon), the console's system layer is
reimplemented in Rust, and Direct3D 12 is drawn by Apple's **D3DMetal** inside the same
process (no Wine). It is a fork of VODKA (itself a fork of `larp`, a Windows
compatibility layer for one Xbox title); the larp crates are reused on macOS.

**The goal is GTA VI** (an Xbox Series dump the user owns). Work only toward that; do
not propose switching to another game. Where it stands is in `STATUS.md`.

- Repository: <https://github.com/taha-halakoo/calvados>, branch **`macos-port`** (all
  work goes here).
- The user's Mac: Apple M6, 32 GB, macOS 27.2, Rosetta installed.

## The working loop

1. **Only the user runs the game.** The title is untrusted code: an agent never runs
   `game_scarlett_master.exe` (or any title) itself. `CALVADOS_LOAD_ONLY=1` is fine (it
   loads and binds, and stops before any title code runs); so are the test programs.
   The user's command:

   ```sh
   CALVADOS_TRACE=1 CALVADOS_LOG=info target/x86_64-apple-darwin/release/calvados \
     "/Volumes/E-SSD/GTA6/Grand Theft Auto VI/game/game_scarlett_master.exe"
   ```

2. The user pastes the output. Its end has the **progress panel** (`stopped at ...`) and,
   for a crash, a **report**: where, the code addresses on the stack (host code named from
   symbol tables), and the title's last 60 host calls (`CALVADOS_TRACE`).
3. Find the cause, fix it, and **add or extend a test** in `apps/calvados/tests/pe`
   (Windows programs built with MinGW, run through Calvados) when the fix can be tested
   that way.
4. Build, run the checks (below), commit, push, document, and ask the user to run again.

## Setup and build

- Rust as pinned in `rust-toolchain.toml`, plus the target:
  `rustup target add x86_64-apple-darwin`. Xcode command line tools (`clang`).
- **D3DMetal**: found by `apps/calvados/src/gpu/d3dmetal.rs` from `CALVADOS_D3DMETAL`, then
  `~/Games/engines/*/(renderer/)d3dmetal/external/D3DMetal.framework` (newest first; on
  the user's Mac: `WS12WineSikarugir11.0_1`), then the Game Porting Toolkit app.
- For the tests: MinGW-w64 (`x86_64-w64-mingw32-gcc`, `x86_64-w64-mingw32-dlltool`).

```sh
cargo build --release -p calvados --target x86_64-apple-darwin
scripts/calvados-tests.sh            # every test program, plus metalconvert and convertguard
CALVADOS_TRACE=1 scripts/calvados-tests.sh   # the same, with call tracing
scripts/calvados-check-imports.sh    # no Windows API name may bind to a macOS library
```

All three must pass before a commit. Crates that link Windows bindings build only for
`--target x86_64-apple-darwin` on the Mac (not the host's aarch64 default).

## Where things are

| Path | What |
|---|---|
| `apps/calvados/src/main.rs` | Entry: loads the title, starts it, also the helper modes (`--convert-check`) |
| `apps/calvados/src/image.rs`, `modules.rs` | PE loading, imports, shipped DLLs |
| `apps/calvados/src/host/` | The Windows and Xbox system layer, one file per area (`kernel.rs`, `files.rs`, `memory.rs`, `sync.rs`, `ucrt.rs`, `xbox.rs`, XMem, game runtime areas, audio: `acphal.rs`, `xapu.rs`, `chad.rs`, XG, DirectStorage...). Exports are registered in `host/mod.rs` |
| `apps/calvados/src/stubs.rs` | Imports not provided yet: a call reports "the next function to implement" |
| `apps/calvados/src/seh.rs` | Exception dispatch to the title's handlers (breakpoints, access violations) |
| `apps/calvados/src/crash.rs`, `symbols.rs`, `trace.rs` | Crash reports, symbol names, the call trace |
| `apps/calvados/src/console_insn.rs` | The console's Zen 2 instructions Rosetta lacks |
| `apps/calvados/src/hooks/`, `patch.rs` | larp's per-build title hooks (`larp-game` tables) |
| `apps/calvados/src/gpu/` | AppKit window, D3DMetal loading (`d3dmetal.rs`), larp-gpu's platform functions (`platform.rs`), the convert check (`convert_check.rs`) |
| `apps/calvados/src/progress.rs` | The progress panel and milestones |
| `apps/calvados/tests/pe/` | Test programs (`<name>.c`, each prints `<NAME> TEST PASSED`), import `.def` files |
| `crates/larp-gpu` | The title's Xbox D3D12 device, on the host's D3D12 (D3DMetal here) |
| `crates/larp-shader` | Translates the console GPU's shaders (GFX10) to DXIL |
| `crates/larp-hle` | larp's Windows HLE modules: **the source to port from** for missing areas |
| `crates/larp-game` | Per-build title hook tables |
| `third-party/calvados-windows*` | Windows bindings with the Microsoft x64 ABI, for larp on macOS |
| `apps/calvados/spikes/` | Small native tools: convert DXIL with D3DMetal's converter (`metal_ir_convert.c`), disassemble DXIL (`dxil_disassemble.c`), D3DMetal experiments |
| `docs/calvados.md` | Architecture and the history of GTA VI's stops |
| `docs/calvados/STATUS.md`, `WORKLOG.md` | The live state and the log |

Runtime data lives outside the repository, in `~/Games/calvados/`: `drives/` (the
title's drives, e.g. `T:`), `cache/shaders` (translations), `cache/convert-check`
(pipelines D3DMetal aborts on, kept for fixing), `shader-replace/`.

## Conventions

- Host functions the title calls are `extern "win64"`; D3DMetal's COM methods too.
  D3DMetal's own host interfaces (GFXTOSInterface) are Itanium C++ objects called SysV.
- Porting from `crates/larp-hle`: copy the module to `apps/calvados/src/host/`, keep a
  first line `// Ported from larp-hle (crates/larp-hle/src/modules/<file>) ...`, change
  `extern "system"` to `extern "win64"`, replace Windows-only calls (thread priority,
  events) with Calvados' own or macOS ones, register the exports in `host/mod.rs`.
- No downloads (crates, tools, files) without the user's OK; prefer what is in the
  repository (e.g. libopus is built from `third-party/opus-1.5.2`).
- Comments say why. Tests reproduce the real failure first (check the test fails
  without the fix) and then pass.
- Commits: one logical change each; message as above; end with your agent's trailer
  (Claude uses `Co-Authored-By: Claude ... <noreply@anthropic.com>`). Push to
  `macos-port`.

## Several agents at once

- **Each agent works in its own clone** (or `git worktree`) of the repository, never in
  the same folder as another agent: two agents editing one working tree overwrite each
  other.
- `git pull --rebase` before starting and before pushing. Never force-push, never
  rewrite pushed history.
- Pick tasks in different areas (STATUS.md lists ones that can run in parallel) and
  claim them. If you need a file another agent claimed, write a note under their claim
  and wait, or pick something else.
- Only the user runs the game, so changes from several agents meet in one run: say in
  your WORKLOG entry what output would show your change working.

## Environment variables

| Variable | Effect |
|---|---|
| `CALVADOS_TRACE=1` | Record the title's host calls; the last 60 go in crash reports |
| `CALVADOS_LOG=info\|debug\|larp_gpu=trace` | larp-gpu's log (tracing filter) |
| `CALVADOS_LOAD_ONLY=1` | Load and bind, then stop before any title code (safe for agents) |
| `CALVADOS_LIST_STUBS=1` | List the imports still stubbed |
| `CALVADOS_D3DMETAL=<.../D3DMetal.framework/D3DMetal>` | Which D3DMetal to load |
| `CALVADOS_LANGUAGE=en-US` | The language reported to the title instead of the system's |
| `CALVADOS_HOST_FRAME=1` | A diagnostic frame of Calvados' own in the window (amber) |
| `CALVADOS_CONVERT_CHECK=0` | Turn off the convert check (each new pipeline made first by a helper) |
| `CALVADOS_CONVERT_CHECK_DIR=<dir>` | Where the convert check keeps its answers |
| `CALVADOS_CONVERT_CHECK_DEBUG=1` | Helpers log each pipeline they make (result, time) |
| `CALVADOS_BREAKPOINTS=stop` | Give the title's unhandled breakpoints to its crash reporter instead of stepping over them |
| `LARP_SHADER_SAVE=<dir>` | Save every shader as the title gave it and as translated |
| `LARP_IN_WORLD_PIPELINE_WORKERS=<n>` | Pipeline workers while in the world (Calvados sets all cores unless set; larp's default is cores / 6) |
| `LARP_MESH_FALLBACK=<rows>\|all\|0` | Mesh pipelines with this many vertex output rows or more run as a compute dispatch and a plain draw (`crates/larp-gpu/src/meshfallback.rs`); `all` on macOS by default, with `LARP_MESH_BATCH=1` batching consecutive draws into one compute encoder + one scoped buffer barrier + one render pass |
| `LARP_LATE_MOST=<n>` | Host lists in the air before the submitting thread waits (macOS default 384, 64-1024; GTA VI sends ~208 a frame) |
| `LARP_DEFER_LISTS=auto\|1\|0` | Who translates the title's list calls: measured live (macOS default `auto`), larp-gpu's threads (one per fast core), or the title's own threads; Control Center "Draw-Call Translation" |
| `CALVADOS_GPU_TRACE=1` | Turns on the automatic Metal System Trace (slow in the world, or a hang). Off by default since 2026-12-19: twice an empty trace, and once the game froze 45 s while it ran |
| `CALVADOS_AUTO_PROFILE=0` | Turns off the automatic CPU profile (10 s of `/usr/bin/sample` when in-world fps stays under 28; `~/Games/calvados/profiles/`) |
| `auto_tune_fps` (settings.ini) | In-world graphics auto-tuner's raw-fps target (default 0 = off: the user wants console quality; opt-in in Control Center, System; it sets itself to 0 when done) |
| `calvados --gpu-bench splits` / `loop <s>` | Cost of render-pass splits on this GPU; a steady load for profilers |
| GPU traces | Xcode's `xctrace` with `DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer` (xcode-select points at the CLT); record `--all-processes` (attach sees no D3DMetal GPU work) |
| `calvados --gpu-bench timestamps` | Whether D3DMetal's timestamp queries work (they return 0 on D3DMetal as of 2026-12) |
| `calvados --check-dll <dll> [title folder]` | Loads a Windows DLL as the title's `LoadLibrary` would (imports bound, no code run) and lists every import still a stub: what a vendor runtime would call into nothing. AMD's FidelityFX 2.3.0 DLLs: 0 stubs |
| `calvados --fg-test [title folder]` | Frame generation with no title: AMD's FSR 3.1 runtime when `LARP_FSR_PATH` names it (else the built-in one), a context at 3440x1440 from 2304x964 and 6 generated frames; says the provider, its card memory and each frame's time. `LARP_FG_TEST_WAIT_MS` waits between making and the first frame |
| `calvados --fsr-test [title folder]` | AMD's FSR upscaler with no title (`LARP_FSR_PATH`): a context for 2304x964 to 3440x1440 and 6 upscales; says the runtime's versions and each frame's time (FSR 3.1.5: ~3.9 ms) |
| `upscaler = 0\|1\|2` (settings.ini) | 0 the game's TAA2 (frame generation gets no inputs then), 1 MetalFX, 2 AMD FSR 3.1 (readied on the title's thread after its DLLs start) |
| `CALVADOS_AMD_FG=0` | Do not point larp at AMD's FidelityFX runtime. By default Calvados sets `LARP_FSR_PATH` to the newest `~/Games/calvados/vendor/amd-fidelityfx-*/runtime` holding `amd_fidelityfx_loader_dx12.dll` (FSR 3.1 frame generation with `frame_gen = 1`) |
| `CALVADOS_PIPELINE_LOG=1` | Logs every root signature and pipeline D3DMetal makes (refusals are always logged, the first 32) |
| `LARP_PRELOAD_NO_DEPTH=all\|auto\|drawn\|off` | Which pipelines stay loaded after startup (macOS default `all`: no in-world reloads, ~1.5 GB more RAM, stops under 4 GiB free) |
| `LARP_DSTORAGE_WORKERS=<n>` | DirectStorage decoding threads (macOS default: one per efficiency core, utility QoS) |
| `calvados --gpu-bench [wait <s>]` | D3DMetal CPU cost of a GTA VI-shaped frame (record/close/submit/GPU); `wait` tests whether a long GPU fence wait hangs |
| `CALVADOS_RT=off` | Forwarded to `LARP_RT=off`: traces rays against an empty TLAS (optional FPS/diagnostic toggle; hardware RT stays on by default) |
| `LARP_RT_THROTTLE=1\|2\|3\|4` | Live RT dynamic BLAS/TLAS update rate (`1` = every frame, `2` = half rate, `3` = third, `4` = quarter; also live in Control Center Tab 3) |
| `LARP_SUBMIT_AHEAD=0\|1` | Offload queue submissions onto `larp-submit-ahead` thread to overlap Rosetta CPU recording with D3DMetal GPU execution (default `1` on macOS; also in Control Center Tab 3) |
| `CALVADOS_RESOLUTION=WxH` | Output resolution (`WxH` from `640x360` to `7680x4320`, `native`, or `auto`); default auto-detects any monitor aspect (`16:9`, `16:10`, `21:9`, `32:9`) |
| `CALVADOS_DISPLAY=<n>` | Target monitor index (`0` = primary display, `1..N` = 1-based macOS display index; also live-movable in Control Center) |
| `CALVADOS_ULTRAWIDE=0` | Force 16:9 instead of auto-detecting a non-16:9 display |
| `CALVADOS_LOADING_ART=fill` | Zoom 16:9 loading-screen art to fill non-16:9 monitors (default: pillarboxed fit, no distortion) |
| `CALVADOS_FOV=<scale>` | Ultrawide camera FOV multiplier (default `1.0`) |
| `CALVADOS_HUD_SCALE=<scale>` | Ultrawide HUD scale multiplier (default `1.0`) |
| `CALVADOS_RENDER_SCALE=<0.50..1.0\|quality\|balanced\|performance\|off>` | Internal render scale before larp's upscaler (default `0.50`, even dims & `<= 3.0x` ceiling; `off` = `upscaler = 0`: the title's own upscaler at its own scale, larp scales nothing) |
| `CALVADOS_SHARPEN=<0.0..1.0>` | AMD RCAS sharpening strength after MetalFX upscaling (default `0.35`) |
| `CALVADOS_FRAME_GEN=0\|1\|off` | 2x frame generation via D3DMetal MetalFX Frame Interpolator or GPU Motion-Vector Frame Gen (default `0` for minimum input latency; set `1` to enable 2x FG) |
| `CALVADOS_MOTION_BLUR=0\|1` | Override GTA VI's native per-object Motion Blur via `frame_settings_mgr_apply` (default `0` off to avoid low-FPS character smearing; live-togglable in Control Center) |
| `CALVADOS_CONSOLE=series-x\|series-s` | Emulated Xbox console tier (`series-x` default 13.5 GB; `series-s` switches GTA VI to Rockstar's official lightweight Xbox Series S open-world profile; also selectable in Control Center Tabs 0 & 7) |
| `LARP_DRAW_SCALE=<0.20..1.50>` | Live GTA VI draw distance / LOD scale (`lod_scale`, `grass_lod`, `small_cull_threshold`) via `frame_settings_mgr_apply` (also live in Control Center) |
| `LARP_CROWD_DENSITY=<0.0..1.50>` | Live GTA VI ambient & scenario pedestrian crowd density multiplier (`hooks/population.rs`; also live in Control Center) |
| `LARP_TRAFFIC_DENSITY=<0.0..1.50>` | Live GTA VI road & parked vehicle traffic density multiplier (`hooks/population.rs`; also live in Control Center) |
| `LARP_FRAME_RATE=<20..120>` | GTA VI native frame-rate cap (`0` = title default; also live in Control Center) |
| `LARP_HITCH_MS=<ms>` | Frame-interval hitch `WARN` threshold in ms (`0` disables; macOS default `150`; also live in Control Center) |
| `CALVADOS_MNK=0` | Disable Mouse & Keyboard emulation and 1:1 mouse aiming |
| `CALVADOS_MNK_BINDINGS=<path>` | Custom `bindings.ini` path (default `~/Games/calvados/bindings.ini`, live-reloaded; `F6` unlocks cursor, `[`/`]` adjusts sensitivity) |
| `CALVADOS_PROMPTS=auto\|keys\|playstation\|xbox` | In-game Scaleform button prompt style (default `auto`: live-switches between keyboard key caps, DualSense, and Xbox) |
| `CALVADOS_FULLSCREEN=1` | Open the title's window fullscreen |
| `CALVADOS_OVERLAY=0` | Start with the performance overlay hidden (F12 toggles it) |
| `CALVADOS_GUARD=arena\|all\|off` | Which XMem memory larp-gpu guards instead of copying whole (default `arena`; `all` froze GTA VI under Rosetta) |
| `LARP_HOST_F16=1` | 16-bit interstage values declared 16-bit on the host (off: more XPC crashes, not fewer) |
| `LARP_*` | larp-gpu's own switches (see its log lines and `crates/larp-gpu`) |

## Calvados: replacement shaders

After pulling, run `scripts/calvados-shader-replace.sh`: it compiles larp's `shaders/replace/*.hlsl`
with D3DMetal's DXC into `~/Games/calvados/shader-replace`, patched for Apple Silicon D3DMetal's
Tier-3 `2,097,152`-slot view heap (`TITLE_LIMIT=1703934`, `HEAP_VIEW_SLOT=1703935`, `NULL_SLOT=2097151`,
stamped in `.view-heap-size` and checked at startup by `shader_replace::check_view_heap_size`), which
Calvados gives larp-gpu. Without it (or if compiled for the 1,000,000-slot NVIDIA layout), five compute
programs do not translate and the 97 lighting/RTGI/shadow replacements clamp staged descriptors to null.
