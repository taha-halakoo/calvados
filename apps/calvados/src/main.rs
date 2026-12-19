//! calvados: runs an Xbox Series title in a native macOS process.
//!
//! The title's x86-64 code runs under Rosetta 2. The loader maps the title
//! and the DLLs it ships (the MSVC runtime, Bink, ...), binds their imports
//! to host functions implemented on macOS (`host`), runs the DLLs' `DllMain`
//! and the title's entry point on a thread with a Windows TEB, and reports
//! the first import the host does not provide yet. See `docs/calvados.md`.

#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
compile_error!("calvados builds for x86_64-apple-darwin (the title's code is x86-64; it runs under Rosetta 2)");

mod console_insn;
mod crash;
mod gpu;
mod hooks;
mod host;
mod image;
mod mods;
mod modules;
mod noops;
mod patch;
mod progress;
mod seh;
mod settings;
mod stubs;
mod symbols;
mod thread;
mod trace;

use std::sync::atomic::{AtomicUsize, Ordering};

use anyhow::{Context, Result};

static INITIALISED: AtomicUsize = AtomicUsize::new(0);

/// Runs `DllMain(DLL_PROCESS_ATTACH)` (and TLS callbacks) of every loaded DLL
/// not initialised yet, dependencies first. Re-entrant: a `DllMain` may load
/// further DLLs.
pub fn run_dll_inits() {
    loop {
        let order = modules::init_order();
        let i = INITIALISED.load(Ordering::Acquire);
        if i >= order.len() {
            return;
        }
        if INITIALISED.compare_exchange(i, i + 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
            continue;
        }
        let m = order[i];
        let base = m.m.base;
        for &cb in m.m.info.tls.as_ref().map(|t| t.callback_rvas.as_slice()).unwrap_or_default() {
            // SAFETY: a TLS callback of the DLL, called as Windows does (DLL_PROCESS_ATTACH).
            let f: extern "win64" fn(usize, u32, usize) = unsafe { std::mem::transmute(m.m.at(cb)) };
            f(base, 1, 0);
        }
        if let Some(entry) = m.entry() {
            // SAFETY: the DLL's entry point, DllMain(hinst, DLL_PROCESS_ATTACH, NULL).
            let f: extern "win64" fn(usize, u32, usize) -> i32 = unsafe { std::mem::transmute(entry) };
            if f(base, 1, 0) == 0 {
                eprintln!("calvados: {} refused to initialise (DllMain returned FALSE)", m.name);
            }
        }
    }
}

fn main() -> Result<()> {
    // The convert check's helper (`gpu::convert_check`) and its test: no title.
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--convert-check") => gpu::convert_check::serve(args.get(2).map_or("", String::as_str)),
        Some("--convert-check-test") => std::process::exit(gpu::convert_check::self_test(&args[2..])),
        Some("--check-dll") => std::process::exit(modules::check_dll(
            args.get(2).map_or("", String::as_str),
            args.get(3).map(String::as_str),
        )),
        Some("--fg-test") => {
            // Frame generation with no title: AMD's runtime when LARP_FSR_PATH names it (loaded
            // by the PE loader on a thread made a title thread, the game's folder giving the
            // C++ runtime DLLs it imports), else the built-in interpolation.
            if let Some(dir) = args.get(2) {
                modules::set_title_dir(dir);
            }
            // No title image: a PEB of its own (the C runtime's start reads it).
            thread::init_peb(0);
            // Windows exceptions (SEH, C++ throws) and crash reports, as in a game run.
            crash::install();
            larp_gpu::set_vendor_thread_setup(thread::ensure);
            let line = larp_gpu::fg_selftest([3440, 1440], [2304, 964], 6);
            println!("fg-test: {line}");
            std::process::exit(0)
        }
        Some("--fsr-test") => {
            // AMD's FSR upscaler with no title (LARP_FSR_PATH names the runtime), set up as
            // `--fg-test` is: 2304x964 to 3440x1440, six frames.
            if let Some(dir) = args.get(2) {
                modules::set_title_dir(dir);
            }
            thread::init_peb(0);
            crash::install();
            larp_gpu::set_vendor_thread_setup(thread::ensure);
            let line = larp_gpu::fsr::selftest([3440, 1440], [2304, 964], 6);
            println!("fsr-test: {line}");
            std::process::exit(0)
        }
        Some("--gpu-bench") => {
            // Where a frame's command lists spend CPU time on D3DMetal, with no title.
            match args.get(2).map(String::as_str) {
                Some("timestamps") => larp_gpu::bench::timestamp_test(),
                Some("splits") => larp_gpu::bench::splits_test(),
                Some("metalfx") => {
                    let n = |i: usize, d: u32| args.get(i).and_then(|s| s.parse().ok()).unwrap_or(d);
                    larp_gpu::dlss::metalfx_bench(n(3, 2304), n(4, 964), n(5, 3440), n(6, 1440))
                }
                Some("loop") => {
                    larp_gpu::bench::set_labels(args.get(4).map(String::as_str) == Some("labels"));
                    larp_gpu::bench::loop_frames(args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10))
                }
                Some("wait") => larp_gpu::bench::wait_test(args.get(3).and_then(|s| s.parse().ok()).unwrap_or(15)),
                _ => larp_gpu::bench::run(),
            }
            std::process::exit(0)
        }
        Some("--gpu-selftest") => {
            // larp-gpu's own pipelines on D3DMetal, with no title.
            larp_gpu::selftest();
            std::process::exit(0)
        }
        _ => {}
    }
    // D3DMetal reports on stdout through C's stdio, which holds a pipe's output (`| tee`) in
    // 4 KiB blocks: its messages came out minutes late, the last only at exit. A line at a
    // time, like a terminal.
    unsafe extern "C" {
        static __stdoutp: *mut libc::FILE;
    }
    // SAFETY: the process's stdout stream, before anything writes to it.
    unsafe { libc::setvbuf(__stdoutp, std::ptr::null_mut(), libc::_IOLBF, 0) };
    // D3DMetal's thousands of no-op pipeline lines to a file of their own, a summary here.
    noops::start();
    // First, before any library maps memory there: the title's 32-bit address space.
    host::low::reserve();
    let path = std::env::args().nth(1).context("usage: calvados <title.exe>")?;
    let path = std::path::PathBuf::from(path);
    progress::start();
    // larp-gpu reports through `tracing`: warnings and errors by default, more with
    // CALVADOS_LOG (e.g. `info`, `debug`, `larp_gpu=trace`).
    let filter = tracing_subscriber::EnvFilter::try_from_env("CALVADOS_LOG")
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn"));
    tracing_subscriber::fmt().with_env_filter(filter).with_writer(std::io::stderr).with_target(false).init();
    eprintln!("calvados: loading {}", path.display());
    let (low, _) = host::low::sizes();
    eprintln!("  32-bit memory: {} MiB reserved below 4 GiB for the title", low >> 20);

    trace::init();
    trace::dump_on_signal();
    let exe = modules::load_exe(&path)?;
    thread::init_peb(exe.m.base);
    host::kernel::set_command_line(&exe.name);
    for m in modules::all() {
        eprintln!(
            "  {:<34} {:#11x} bytes at {:#x}{}",
            m.name,
            m.m.size,
            m.m.base,
            if m.m.base as u64 == m.m.info.image_base { "" } else { " (relocated)" }
        );
    }
    let total: usize = modules::all().iter().map(|m| m.m.info.imports.iter().map(|i| i.entries.len()).sum::<usize>()).sum();
    let stubs = stubs::count();
    eprintln!(
        "  imports   {total} bound: {} to host functions or shipped DLLs, {stubs} still stubs ({} host functions available)",
        total - stubs,
        host::implemented()
    );
    progress::stage(progress::LOADED);
    settings::init_early();
    mods::init_early();
    gpu_caches();
    // larp's title hooks and static Zen-2 console-instruction pre-patches, before any title code
    // runs; then seal all patched `.text` and trampoline pages back to `PROT_READ | PROT_EXEC`
    // so Rosetta 2 never tracks them as self-modifying code.
    hooks::install(&path, exe);
    console_insn::prepatch(exe);
    patch::seal(exe);
    if std::env::var_os("CALVADOS_LIST_STUBS").is_some() {
        for n in stubs::names() {
            eprintln!("    stub  {n}");
        }
    }
    if std::env::var_os("CALVADOS_LOAD_ONLY").is_some() {
        eprintln!("calvados: CALVADOS_LOAD_ONLY set: stopping before any title code runs");
        progress::panel("CALVADOS_LOAD_ONLY (nothing run)");
        return Ok(());
    }
    crash::install();
    larp_gpu::set_vendor_thread_setup(thread::ensure);

    let entry = exe.entry().context("the title has no entry point")?;
    let callbacks: Vec<usize> =
        exe.m.info.tls.as_ref().map(|t| t.callback_rvas.iter().map(|&r| exe.m.at(r)).collect()).unwrap_or_default();
    let base = exe.m.base;
    let stack = (exe.m.info.stack_reserve as usize).max(64 << 20);
    eprintln!("calvados: starting the title (entry title+{:#x})", exe.m.info.entry_rva);

    // AppKit lives on the main thread; the title runs on its own thread and ends the process.
    gpu::init(|| {
        eprintln!("calvados: window closed");
        host::ucrt::flush_all();
        progress::panel("the window closed (stopped by hand)");
    });
    std::thread::Builder::new().name("title-main".into()).stack_size(stack).spawn(move || {
        thread::enter();
        run_dll_inits();
        progress::stage(progress::DLLS);
        // AMD's FidelityFX runtime for FSR upscaling (and frame generation), loaded here: on the
        // title's thread, after its DLLs started and before its first upscaler call. Loaded at
        // hook time it would start the title's DLLs early, on AppKit's thread.
        if std::env::var_os("LARP_FSR_PATH").is_some() {
            match larp_gpu::fsr::prepare() {
                Ok(line) => eprintln!("calvados: upscaler: AMD FSR ready ({line})"),
                Err(why) => {
                    eprintln!("calvados: upscaler: AMD FSR not there: {why}");
                    larp_gpu::dlss::missing(larp_gpu::dlss::FSR, &why);
                }
            }
        }
        for cb in callbacks {
            // SAFETY: a TLS callback of the title, DLL_PROCESS_ATTACH.
            let f: extern "win64" fn(usize, u32, usize) = unsafe { std::mem::transmute(cb) };
            f(base, 1, 0);
        }
        // SAFETY: the title's entry point (an EXE's: no arguments).
        let f: extern "win64" fn() -> u32 = unsafe { std::mem::transmute(entry) };
        let code = f();
        eprintln!("calvados: the title's entry point returned {code}");
        progress::panel(&format!("the title's entry point returning {code}"));
        host::ucrt::flush_all();
        std::process::exit(code as i32)
    })?;
    gpu::run()
}

/// larp-gpu's shader setup before the title runs: its replacement shaders (a folder of
/// compiled `.dxil`, `LARP_SHADER_REPLACE`, by default `~/Games/calvados/shader-replace`,
/// which `scripts/calvados-shader-replace.sh` fills from larp's `shaders/replace/` with
/// D3DMetal's DXC; empty, the translations are used, and five compute programs that do not
/// translate have their dispatches dropped) and its caches of translated shaders and compiled pipelines,
/// kept across runs under `~/Games/calvados/cache`.
/// The newest `amd-fidelityfx-*/runtime` folder under `vendor` that holds AMD's loader.
fn amd_runtime(vendor: &std::path::Path) -> Option<std::path::PathBuf> {
    let mut found: Vec<_> = std::fs::read_dir(vendor)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("amd-fidelityfx-"))
        .map(|e| e.path().join("runtime"))
        .filter(|d| d.join("amd_fidelityfx_loader_dx12.dll").is_file())
        .collect();
    found.sort();
    found.pop()
}

fn gpu_caches() {
    let data = host::drives_root().parent().map(std::path::Path::to_path_buf).unwrap_or_default();
    if std::env::var_os("LARP_SHADER_REPLACE").is_none() {
        let replace = data.join("shader-replace");
        let _ = std::fs::create_dir_all(&replace);
        // SAFETY: set before any other thread of ours starts.
        unsafe { std::env::set_var("LARP_SHADER_REPLACE", &replace) };
    }
    if let Err(e) = larp_gpu::shader_replace::open() {
        eprintln!("calvados: replacement shaders: {e}");
    }
    let cache = data.join("cache");
    // Made here: larp-gpu's first save of the pipelines the title made (the list for the
    // next start) came before the folder existed.
    let _ = std::fs::create_dir_all(cache.join("pipelines"));
    // All of larp-gpu's pipeline workers in the world too, not (cores / 6) of them: GTA VI
    // makes some 60,000 pipelines at its start, and with 2 workers they came at about 3 a
    // second while nothing could be drawn without them. LARP_IN_WORLD_PIPELINE_WORKERS
    // still decides when set.
    if std::env::var_os("LARP_IN_WORLD_PIPELINE_WORKERS").is_none() {
        let all = std::thread::available_parallelism().map_or(8, std::num::NonZero::get);
        // SAFETY: set before any other thread of ours starts.
        unsafe { std::env::set_var("LARP_IN_WORLD_PIPELINE_WORKERS", all.to_string()) };
    }
    if std::env::var_os("LARP_RT").is_none()
        && let Ok(rt) = std::env::var("CALVADOS_RT")
    {
        // SAFETY: set before any other thread of ours starts.
        unsafe { std::env::set_var("LARP_RT", rt) };
    }
    // AMD's FidelityFX DX12 runtime (FSR 3.1 frame generation), where it was put under
    // ~/Games/calvados/vendor/amd-fidelityfx-<version>/runtime: larp-gpu's frame generation
    // uses it before its own (LARP_FSR_PATH still decides when set; CALVADOS_AMD_FG=0: not used).
    if std::env::var_os("LARP_FSR_PATH").is_none()
        && std::env::var("CALVADOS_AMD_FG").map_or(true, |v| v != "0")
        && let Some(dir) = amd_runtime(&data.join("vendor"))
    {
        eprintln!("calvados: AMD FidelityFX runtime for frame generation: {}", dir.display());
        // SAFETY: set before any other thread of ours starts.
        unsafe { std::env::set_var("LARP_FSR_PATH", &dir) };
    }
    larp_gpu::pipeline::use_pipeline_cache(cache.join("pipelines"));
    larp_gpu::shader_cache::use_shader_cache(cache.join("shaders"));
}
