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
