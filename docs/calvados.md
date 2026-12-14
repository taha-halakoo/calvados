# Calvados: running Xbox Series titles natively on macOS

Calvados (apple brandy, after Wine and vodka) ports vodka, a fork of `larp`, from
Windows + Direct3D 12 to macOS, with no Wine and no Windows. The title's own
x86-64 code runs in a native macOS process (translated by Rosetta 2 on Apple
silicon), everything the title asks of the console is answered by macOS code,
and its Direct3D 12 work is drawn by Apple's D3DMetal running inside the same
process (see "The renderer" below).

## Why this is possible at all

An Xbox Series title is an x86-64 PE image. It never talks to Windows' graphics
stack: it creates its GPU device with `D3D12XboxCreateDevice` (from
`d3d12_xs.dll`) and submits console command buffers. larp already reimplements
the Xbox side; what it borrows from Windows is the plumbing underneath:

| Layer | Today (vodka on Windows) | Calvados |
|---|---|---|
| CPU | the title's x86-64 code, native | the same code under Rosetta 2, in an `x86_64-apple-darwin` process |
| Loader | `larp-loader` maps the PE with Win32 (`VirtualAlloc`, `VirtualProtect`) | `mmap`/`mprotect` at the image's preferred base |
| Xbox OS (HLE) | `larp-hle` (xmem, threads, audio, input, storage) | same crate, host calls behind a platform trait |
| Windows kernel imports (144) | bound to real kernel32/ntdll | `larp-macos`: memory, threads, sync, files, time on Mach/POSIX |
| C/C++ runtime imports (308) | Microsoft UCRT/MSVCP DLLs | `ms_abi` shims over libc/libc++ |
| GPU | `larp-gpu` → Direct3D 12 → the GPU driver | `larp-shader` → DXIL → Metal Shader Converter → Metal |
| Audio | XMA decode → WASAPI | XMA decode → Core Audio |
| Input | XInput/SDL | GameController.framework |
| Window | Win32 window + DXGI swap chain | AppKit window + `CAMetalLayer` |

What is portable today (measured on v0.6.2):

| Crate | Lines | Files using Windows APIs |
|---|---:|---:|
| `larp-shader` (console shader → DXIL translator) | 64,654 | 2 / 59 |
| `larp-formats`, `larp-pe`, `larp-ultrawide`, `larp-deflate`, `larp-opus` | 11,463 | 0 |
| `larp-hle` (Xbox OS) | 37,772 | 27 / 54 |
| `larp-loader` | 6,178 | 16 / 19 |
| `larp-gpu` (Direct3D 12 renderer) | 154,711 | 87 / 136 |

The shader translator, the hardest and most valuable part, is portable as is.

## The hard problems, and how each is solved

1. **Windows calling convention.** Title code calls imports with the Microsoft
   x64 ABI. Every host function the title can reach is declared
   `extern "win64"` in Rust, so no thunks are needed.
2. **The TEB through `gs`.** MSVC code reads `gs:[0x30]` (TEB self) and
   `gs:[0x58]` (TLS array). On macOS x86-64, `gs` points at the thread's TSD
   block, and slots 6 (`0x30`) and 11 (`0x58`) are reserved for exactly this
   (Wine uses them on macOS, and Rosetta honours them). Each title thread gets a
   TEB whose address is written to those slots.
3. **Structured exceptions.** The title and larp both rely on SEH and vectored
   handlers (guard pages, commit-on-demand memory, `insertq` patching).
   `SIGSEGV`/`SIGBUS`/`SIGILL` handlers build a Windows `EXCEPTION_RECORD` +
   `CONTEXT` from the `ucontext` and run the vectored handlers, then the
   title's `.pdata` unwind handlers.
4. **Rosetta and AVX2.** Rosetta cannot unwind a fault in the middle of some
   emulated AVX2 instructions (`vpmaskmov*`, `vmaskmov*`, `vcvtps2ph m`). The
   loader rewrites those sites into plain per-lane moves before the title runs
   (proven in the Wine prototype: 1,651 sites in the GTA VI image).
5. **Placeholder memory.** xmem's console memory model needs reserve / commit /
   map-view semantics. On macOS this is `mach_vm_allocate`, `mach_vm_map` of
   memory entries and `mach_vm_protect`, which can express all of it directly.
6. **GPU.** (See "The renderer" above: D3DMetal in-process.) `larp-shader` already lowers console GCN/RDNA code to DXIL.
   Apple's Metal Shader Converter (`libmetalirconverter`) turns DXIL into Metal
   IR, so the translator is reused unchanged. The renderer is rewritten on Metal
   with full control of stage linking, so the D3D12-vs-Metal mismatches seen
   through D3DMetal (unwritten interpolants, mismatched widths) are fixed where
   pipelines are built instead of dropping the pipeline.

## The renderer: D3DMetal in-process (spike result, December 2026)

Apple's D3DMetal (`D3DMetal.framework`, the D3D12-on-Metal translator of the Game
Porting Toolkit, x86-64) runs **inside calvados's own process, without Wine**:

- The framework imports only Apple frameworks and its shader converter
  (`libmetalirconverter`); everything Wine-specific lives in `libd3dshared`, the
  adapter Wine loads. `D3DMetal.framework` exports `D3D12CreateDevice`,
  `CreateDXGIFactory*`, `D3D12SerializeVersionedRootSignature`, IIDs and a host
  hook, `GFXT_Initialize` (`GFXTOSInterface`: Monitor, Event, Paths, Adapter,
  Registry, Libraries, Allocations), through which a host supplies windows.
- Its entry points and **every COM method use the Microsoft x64 convention**
  (`ms_abi`), so title code, the host (`extern "win64"`) and D3DMetal share one ABI.
  Struct-returning methods use MSVC's hidden result pointer.
- `spikes/d3dmetal_device.c`: device, `GetNodeCount`, `CheckFeatureSupport`
  (Enhanced Barriers supported), command queue.
- `spikes/d3dmetal_frame.c`: a full frame (allocator, list, RTV heap, committed
  render target and readback buffer, clear, barrier, `CopyTextureRegion`, fence)
  renders on the Mac's GPU and reads back the exact clear colour.

- `spikes/d3dmetal_window.m`: an AppKit window with a `CAMetalLayer`, a DXGI
  factory, `CreateSwapChainForHwnd`, and an animated clear presented every frame
  (991 frames in 6 s, no errors; the window shows the D3D12 clear colour).

### The host interfaces D3DMetal needs (Itanium C++ objects, SysV calls)

D3DMetal keeps its host in private globals (`GFXTOSInterface::Instance`, `::Monitor`,
`::Event`, ...), which calvados finds through the image's symbol table and fills
directly; `GFXT_Initialize` would demand every interface at once. Each object is
`{vtable}` with slot 0 `Version()` and slots 1-2 destructors.

| Interface | Version | Slots from 3 | calvados backs it with |
|---|---|---|---|
| OS (`Instance`) | 1 | 6: `CreateSwapchainInterface(&ver, x)` (others unused at v1) | — |
| Swapchain | 4 | `InitializeForHWND(hwnd, desc1, D3D12_RESOURCE_DESC&)` (fills Width +0x10, Height +0x18, Format +0x20), `GetViewForHWND`, `GetDrawableForHWND` (`[layer nextDrawable]`), `ResizeWindow`, `ResizeBacking`, `SetFullscreen`, `Present`, `FindBestWindowHWND` | the title window's `CAMetalLayer` |
| Monitor | 2 | `QueryMonitorInfo(i, {u64 handle; u32 hz, w, h, w, h, pad})`, `QueryDisplayMode(mon, devname, mode, {bpp, w, h, hz*1000, 1000})`, `QueryDescription(mon, {top, left, right, bottom, wchar name[32]})`, `ChangeDisplayMode` | the main display (DXGI outputs; without it a swap chain has no containing output) |
| Event | 3 | `CreateEvent`, `SetEvent`, `ClearEvent`, `PulseEvent`, `CloseEvent`, `CreateSemaphore`, `WaitSemaphore`, `SignalSemaphore`, `CloseSemaphore`, `DuplicateEvent`, `DuplicateSemaphore`, `DispatchFunction(fn, async, data, size)` | host::sync kernel objects (fence `SetEventOnCompletion` and the frame-latency semaphore) |

### Built into Calvados (milestone 5, first half)

- `src/gpu/appkit.m` (built by `build.rs`): AppKit runs on the main thread; the
  title runs on its own thread. `CreateWindowExA` opens a real window, titled
  "Calvados" whatever the title calls it, with a `CAMetalLayer` at the title's
  render size.
- `src/gpu/d3dmetal.rs`: finds D3DMetal (`CALVADOS_D3DMETAL`, then
  `~/Games/engines/*`, then the Game Porting Toolkit app), loads it, fills its host
  globals with the four objects above (events are Calvados' own kernel objects, so a
  title's event handles work in `SetEventOnCompletion`), and makes the device, queue
  and DXGI factory.
- `src/host/d3d12x.rs`: `D3D12XboxCreateDevice` brings all of that up, presents
  Calvados' first frame (amber) into the title's window through a swap chain, and
  stops there with the progress panel: the title's own Xbox device comes from
  larp-gpu, which is next.

Next: build larp-gpu for macOS on D3DMetal. It reaches D3D12 through the `windows`
crate, whose COM calls are `extern "system"` (SysV on macOS, but D3DMetal is
`win64`), builds D3D12MA (C++, Windows headers) and uses about fifteen groups of
Win32 calls (memory, threads, events, module lookup). The plan: a patched `windows`
crate with `win64` vtables, Win32 calls routed to Calvados' host, and D3D12MA built
against the D3D12 headers on macOS.

### larp-gpu on macOS

larp-gpu (and larp-shader) now **compile for macOS**, unchanged in substance:

- `third-party/calvados-windows` and `third-party/calvados-windows-sys`: the Direct3D 12,
  DXGI and Win32 items larp-gpu uses (`items.txt` in each), generated by `windows-bindgen`
  0.66 from Microsoft's metadata with every COM method and import in the Microsoft x64
  convention (`scripts/calvados-bindings.sh` regenerates them). The stock `windows`
  crate cannot be used: it does not build on macOS (`windows-future`), and its COM calls
  would be SysV there.
- `third-party/calvados-windows-core`: windows-core 0.62.2 with `win64` vtables and,
  off Windows, the pointer string types (`PCSTR`, `PCWSTR`, `s!`, `w!`).
- In larp-gpu and larp-shader, `extern crate calvados_windows as windows;` (macOS only)
  makes every `windows::…` / `windows_sys::…` path resolve to them; `extern "system"`
  became `extern "win64"` (the same on x64 Windows); `#[link]` attributes, three
  `std::os::windows` uses and the COFF/SEH directives of `safecopy`'s assembly are
  gated to Windows (Mach-O directives otherwise).

Linking larp-gpu into Calvados leaves exactly these 76 symbols to provide (the
platform contract):

- Direct3D (7), forwarded to D3DMetal (D3DCompile has no D3DMetal export): `CreateDXGIFactory1`, `CreateDXGIFactory2`, `D3D12CreateDevice`, `D3D12GetDebugInterface`, `D3D12SerializeRootSignature`, `D3D12SerializeVersionedRootSignature`, `D3DCompile`.
- D3D12 Memory Allocator's shim (7), built only on Windows: on macOS a Rust stand-in
  placing textures as committed resources (cheap on Metal).
- Win32 (62), as `#[no_mangle] extern "win64"` exports of Calvados' host (most
  already implemented for titles): `AddVectoredExceptionHandler`, `AdjustWindowRect`, `CloseHandle`, `CreateEventW`, `CreateWindowExW`, `DefWindowProcW`, `DispatchMessageW`, `EnumWindows`, `GetClientRect`, `GetCurrentProcessId`, `GetCurrentThreadId`, `GetDpiForMonitor`, `GetForegroundWindow`, `GetMessageW`, `GetModuleFileNameW`, `GetModuleHandleA`, `GetModuleHandleExW`, `GetModuleHandleW`, `GetMonitorInfoW`, `GetProcAddress`, `GetStockObject`, `GetThreadDescription`, `GetWindowLongPtrW`, `GetWindowPlacement`, `GetWindowThreadProcessId`, `GetWriteWatch`, `GlobalMemoryStatusEx`, `InternalGetWindowText`, `IsIconic`, `IsWindow`, `IsWindowVisible`, `K32GetMappedFileNameW`, `K32GetProcessMemoryInfo`, `K32QueryWorkingSetEx`, `LoadCursorW`, `LoadLibraryExW`, `LoadLibraryW`, `LocalFree`, `MonitorFromWindow`, `NtWriteVirtualMemory`, `OpenThread`, `PostMessageW`, `QueryPerformanceCounter`, `ReadProcessMemory`, `RegisterClassExW`, `RtlCaptureStackBackTrace`, `SetEvent`, `SetForegroundWindow`, `SetThreadDpiAwarenessContext`, `SetThreadInformation`, `SetThreadPriority`, `SetWindowLongPtrW`, `SetWindowPlacement`, `SetWindowPos`, `SetWindowTextW`, `ShowWindow`, `TranslateMessage`, `VirtualProtect`, `VirtualQuery`, `VirtualUnlock`, `WaitForSingleObject`, `WinVerifyTrust`.

**Linked (December 2026).** Calvados now contains larp-gpu, and `D3D12XboxCreateDevice`
is larp-gpu's own (`src/host/d3d12x.rs`, with the title's XMem allocator and a failure
hook, as larp's runtime sets them up), as are the root-signature exports and the
`IID_ID3D12Device` data import. The 76 symbols are provided by:

- `src/gpu/platform.rs`: the Direct3D entry points (D3DMetal exports all of them,
  `D3DCompile` included, which larp-gpu needs for its own helper shaders), kernel
  functions forwarded to the host, `WaitOnAddress`/`WakeByAddressAll` on `os_sync`,
  larp-gpu's own view of modules (`d3d12.dll` is D3DMetal; vendor libraries such as DLSS,
  Streamline, PIX, FidelityFX, XeSS and NVAPI are absent, so those features stay off),
  window and display calls on the Calvados window and main screen, and fault-free
  memory reads and writes on Mach `vm_read`/`vm_write`. No write watch (`GetWriteWatch`
  fails): larp-gpu reads the memory instead.
- `crates/larp-gpu/src/texheap_committed.rs`: D3D12MA's shim off Windows, each placed
  texture a committed resource.

larp-gpu makes the console device object at once and its host D3D12 device on the
title's later calls; what those do on D3DMetal is the next step.

### GTA VI under Calvados: where it stands (December 2026)

Each stop of a run, and what fixed it (tests in the commit messages):

1. larp-gpu's translator threads called Apple's Carbon `GetCurrentThread`, not ours
   (`scripts/calvados-check-imports.sh` now guards the names).
2. `VirtualFree(MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER)` (placeholder splits) was
   unknown to the host.
3. The 185 MiB of descriptor heaps must lie below 4 GiB: `host/low.rs` reserves
   3 GiB there at startup, before the system's libraries take it apart.
4. `clwb` (Rosetta lacks it) is patched to no-ops the first time it traps.
5. Breakpoints go to the title's own handlers (`seh.rs`).

Now: past the 6.1 GiB GPU pool, the title registers it with device method 0x250
(`RegisterPagePoolX`), which larp-gpu leaves unwritten, and its crash reporter treats
the failed call as fatal. Under larp the title never runs unpatched: `apps/larp`
applies about 25 hooks to this exact build (BLAKE3 `b99f876b…0e93`, the one tested here)
from `larp-game`'s tables, among them `capacities` on this very path
(`rdev_graphics_init`: the alias pool's 2 GiB and its page table, render pools,
write-combined heap, back-buffer budget). **Next: Calvados applies larp's title hooks**,
startup ones first (`capacities`, `descriptor_tables`, `global_tables`, `fence_wait`,
`constant_uploads`), on `larp-game`'s tables and a small code-patch helper.

Since then (all in the commit messages): the stream pager hook, XG, the console's
Zen 2 instructions (`console_insn.rs`), larp-gpu's shader setup, and MSVC's thread-name
exception. GTA VI now reaches its swap chain (3840x2160, presenting to the window) and
larp-gpu compiles its pipelines on D3DMetal. **Known issue:** D3DMetal refuses a few
dozen of those pipelines ("Failed to compile fragment/vertex function", "Shader stage 2
does not match expected stage 1", likely mesh-shader pipelines) and makes them no-ops:
translator work for later (the pipeline-linking fix noted under "The renderer").

Later stops (details in the commit messages): exceptions dispatched for access
violations (larp-gpu's guard pages), D3DMetal's DXC preloaded for `D3DCompile`, the
console's audio (AcpHal, xapu, chad from larp-hle), D3DMetal's converter to Metal
aborting on DXIL's two-output multiply (which larp-shader no longer emits on macOS),
fault reporting before the title's unhandled-exception filter (Breakpad), and the
`XSystem` (including analytics and the OEM `ConsoleMode` registry key), `XGame`, and
`XSpeechSynthesizer` game runtime areas.

**Audio output and M7 imports (`src/host/wasapi.rs`, `spatial.rs`, `xaudio2.rs`, `mf.rs`):**
Titles output through WASAPI (`CoCreateInstance(CLSID_MMDeviceEnumerator)` -> `IMMDevice` ->
`IAudioClient`/`IAudioClient2`/`IAudioClient3` -> `IAudioRenderClient`, `IAudioClock`,
`ISimpleAudioVolume`) or Windows Spatial Audio (`IMMDevice::Activate(IID_ISpatialAudioClient)`
-> `IAudioFormatEnumerator` -> `ISpatialAudioObjectRenderStream` -> `ISpatialAudioObject`,
which GTA VI's RAGE audio driver uses), backed by an AudioToolbox `DefaultOutput` `AudioUnit`
pulling interleaved float32 stereo frames from a lock-free ring buffer (downmixing >2 channels
and spatial beds/dynamic objects to stereo, signaling the client's event handle each quantum,
and falling back to a silent pacer if no CoreAudio output pulls). `XAudio2Create`
(`XAudio2_9.dll` ordinal #1) shares the same CoreAudio output engine with software mixing and
voice callbacks. Media Foundation (`MFPlat.DLL`, `MFReadWrite.dll`) provides real
`IMFAttributes`/`IMFMediaType` property bags, a local-file-only `IMFSourceResolver`, and
`IMFSourceReader`. Checked by PE tests `wasapi`, `spatial`, `xaudio2`, and `mf`.

**The convert check** (`src/gpu/convert_check.rs`): D3DMetal's converter to Metal
(`libmetalirconverter`) aborts the whole process on DXIL it does not take, instead of
failing the one pipeline. Calvados has every new pipeline made first by a helper process
(`calvados --convert-check`) on a D3DMetal device of its own, from a copy of the same
description and root signature: D3DMetal sets converter options per pipeline, so only
D3DMetal itself shows whether it aborts. A pipeline the helper dies on is refused
(`E_INVALIDARG`, which larp-gpu handles like D3DMetal's own refusals) and its shaders are
kept, with the converter's message, in
`~/Games/calvados/cache/convert-check/<D3DMetal build>/aborts`, for a proper fix. Answers
are kept there too, so each pipeline is checked once. Catching the abort inside the title's
process was tried and does not work: the converter holds a lock when it aborts, and the
next pipeline waits on it for good. Each helper runs as a hard link of the executable with a name of its
own (`calvados-convert-check-<n>`, at most six): D3DMetal keeps its disk shader cache in
`<user cache dir>/d3dm/<executable name>/shaders.cache`, open for a process's life, and a
second process of the same name defers converting a pipeline past its making, so a helper
named like the title converted nothing. `CALVADOS_CONVERT_CHECK=0` turns the check off;
`CALVADOS_CONVERT_CHECK_DIR` moves the folder. `calvados --convert-check-test <shader.dxil>...`
tries it on files.

Diagnostics for this loop: `CALVADOS_TRACE=1` (the title's last host calls in a crash
report), `CALVADOS_LOG=info|debug` (larp-gpu's log), symbolised crash reports,
`LARP_SHADER_SAVE=<dir>` (each shader as the title gave it and as translated), and
`scripts/calvados-tests.sh` (the Windows test programs, plus the `metalconvert` and
`convertguard` checks of D3DMetal's converter).

So the renderer milestones take **larp-gpu's existing D3D12 backend** and run it on
D3DMetal instead of rewriting it on Metal. What remains for M5: D3D12 bindings with
`win64` vtables for larp-gpu on macOS, the window host above moved into
calvados (AppKit on the main thread, the title on its own thread), and the
pipeline-linking fix in larp's shader translator (vertex outputs padded to what the
pixel shader reads, matching widths), which D3DMetal needs and which the run under
Wine showed.

## macOS Renderer, Ultrawide, Upscaling, and Input Subsystems

- **Ray tracing on D3DMetal (`crates/larp-gpu/src/sparse.rs`, `rt.rs`):** D3DMetal's
  `CreateReservedResourceCore` does not construct `D3D12AccelerationStructure` objects for
  `D3D12_RESOURCE_STATE_RAYTRACING_ACCELERATION_STRUCTURE`, so macOS allocates acceleration
  structures as whole placed/committed buffers (`Sparse::new` returns `None` for that state).
  `calvados --gpu-selftest` exercises a live BLAS/TLAS build on D3DMetal.
- **Tier-3 `2,097,152`-slot view heap & replacement shaders (`scripts/calvados-shader-replace.sh`, `crates/larp-gpu/src/shader_replace.rs`):**
  D3DMetal supports `UNCAPPED_VIEWS = 2,097,152` shader-visible descriptors (`TITLE_LIMIT = 1,703,934`,
  `HEAP_VIEW_SLOT = 1,703,935`, `NULL_SLOT = 2,097,151`), whereas upstream `shaders/replace/*.hlsl`
  hardcode NVIDIA's `1,000,000`-slot layout (`606782u`, `606783u`, `999999u`). `scripts/calvados-shader-replace.sh`
  stages patched copies for `LARP_VIEW_HEAP_SIZE=2097152`, compiles them with DXC, and writes
  `.view-heap-size`; `shader_replace::check_view_heap_size` verifies at startup that the compiled
  replacements match the host device's view-heap size.
- **Ultrawide & custom resolutions (`crates/larp-ultrawide`, `apps/calvados/src/hooks/ultrawide.rs`, `memory.rs`):**
  Automatically detects ultrawide displays (`aspect > 1.85`, up to 4096 wide) or honours any
  `CALVADOS_RESOLUTION=WxH`, patching GTA VI's aspect/camera/UI tables (115 patches) and
  raising the back-buffer budget to 128 MiB.
- **MetalFX Temporal Upscaler & 2x Frame Generation (`apps/calvados/src/hooks/upscaler.rs`, `gpu/platform.rs`, `crates/larp-gpu/src/dlss.rs`, `fsrfg.rs`, `dlssfg.rs`):**
  Routes `_nvngx.dll` to D3DMetal's native `win64` `NVSDK_NGX_D3D12_*` exports (backed by
  `MTLFXTemporalScaler`), hooking GTA VI's FidelityFX loader so internal rendering runs at
  `CALVADOS_RENDER_SCALE` (default `0.50`) and upscales cleanly to the full output resolution
  with RCAS sharpening (`CALVADOS_SHARPEN`). Frame generation (`CALVADOS_FRAME_GEN`, default `0`
  for minimal input latency; set `1` to enable) prefers D3DMetal's `MTLFXFrameInterpolator` when
  available and falls back to a D3D12 compute Motion-Vector + 5-tap Depth-Dilated Frame Interpolator
  (MVFI 2x) with separate HUD compositing.
- **Full Mouse & Keyboard, 1:1 mouse aiming, and live prompts (`apps/calvados/src/host/mnk.rs`, `hooks/mouselook.rs`, `hooks/prompts.rs`, `crates/larp-game/src/prompts/font.rs`):**
  Live-reloaded `~/Games/calvados/bindings.ini` engine, native `look_pull` 1:1 camera detour
  with automatic menu/gameplay cursor lock (`F6` toggles lock, `[`/`]` adjusts sensitivity),
  and live Scaleform in-game button prompt replacement rendered via CoreText + CoreGraphics.

## Milestones

1. **Loader.** `calvados` (x86_64-apple-darwin) maps the title image at its
   preferred base, applies relocations, binds every import to a logging stub,
   sets up the TEB and calls the entry point. Result: a report of how far the
   title gets and which import it needs next.
2. **Win32 core.** Memory, threads, sync, TLS, time, files, CRT shims until the
   title's startup runs to its first GPU call.
3. **Exceptions.** Signal → SEH dispatch, `.pdata` unwinding, vectored
   handlers; the masked-move rewrite moved into the loader.
4. **Xbox HLE on macOS.** `larp-hle` behind a platform trait; xmem on Mach VM.
5. **Metal renderer, first frame.** Device, queues, command-list replay, swap
   chain on `CAMetalLayer`; the boot/loading screen on screen.
6. **Metal renderer, the world.** Mesh pipelines, ray tracing (Metal RT),
   upscaling (MetalFX), performance.
7. **Audio and input.** Core Audio, GameController.

## Building

The port builds as a normal macOS binary for the x86-64 architecture (the
title's code is x86-64, so the process must be too; it runs under Rosetta 2 on
Apple silicon):

```bash
rustup target add x86_64-apple-darwin
cargo build -p calvados --target x86_64-apple-darwin --release
```

## Legal

calvados is GPL-3.0-or-later like its upstream. It contains no console
firmware, keys or game files; you supply a title you own.
