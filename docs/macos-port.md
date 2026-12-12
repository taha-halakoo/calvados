# vodka-macos: running Xbox Series titles natively on macOS

This fork ports vodka (a fork of `larp`) from Windows + Direct3D 12 to macOS +
Metal, with no Wine, no Windows and no D3DMetal in between. The title's own
x86-64 code runs in a native macOS process (translated by Rosetta 2 on Apple
silicon), and everything the title asks of the console is answered by macOS
code.

## Why this is possible at all

An Xbox Series title is an x86-64 PE image. It never talks to Windows' graphics
stack: it creates its GPU device with `D3D12XboxCreateDevice` (from
`d3d12_xs.dll`) and submits console command buffers. larp already reimplements
the Xbox side; what it borrows from Windows is the plumbing underneath:

| Layer | Today (vodka on Windows) | vodka-macos |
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
6. **GPU.** `larp-shader` already lowers console GCN/RDNA code to DXIL.
   Apple's Metal Shader Converter (`libmetalirconverter`) turns DXIL into Metal
   IR, so the translator is reused unchanged. The renderer is rewritten on Metal
   with full control of stage linking, so the D3D12-vs-Metal mismatches seen
   through D3DMetal (unwritten interpolants, mismatched widths) are fixed where
   pipelines are built instead of dropping the pipeline.

## Milestones

1. **Loader.** `vodka-mac` (x86_64-apple-darwin) maps the title image at its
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
cargo build -p vodka-mac --target x86_64-apple-darwin --release
```

## Legal

vodka-macos is GPL-3.0-or-later like its upstream. It contains no console
firmware, keys or game files; you supply a title you own.
