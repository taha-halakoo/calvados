//! The port's progress, measured on the title being run: how far this run
//! got (stages, printed live as they are reached) and how much of each
//! milestone is done (from what the title imports and what the host
//! really implements), with a panel printed when the run stops.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use crate::modules::{BINDINGS, Binding};

/// Startup stages, in the order a title reaches them.
pub const STAGES: [&str; 8] = [
    "modules mapped and bound",
    "shipped DLLs initialised (DllMain)",
    "C runtime started",
    "static constructors finished: game code running",
    "Xbox system layer reached",
    "GPU device created",
    "first frame on screen",
    "in game",
];

pub const LOADED: usize = 0;
pub const DLLS: usize = 1;
pub const CRT: usize = 2;
pub const GAME: usize = 3;
pub const XBOX: usize = 4;
pub const GPU: usize = 5;
pub const FRAME: usize = 6;
pub const IN_GAME: usize = 7;

static REACHED: AtomicUsize = AtomicUsize::new(usize::MAX);
static SOUND_HEARD: AtomicBool = AtomicBool::new(false);
static START: Mutex<Option<Instant>> = Mutex::new(None);

/// Marks that audible audio frames reached the Mac's CoreAudio output.
pub fn mark_sound_heard() {
    if !SOUND_HEARD.swap(true, Ordering::AcqRel) {
        eprintln!("  ▸ [{:7.2}s] audio: first sound reached CoreAudio output  ({}% of the port)", elapsed(), overall());
    }
}

/// Whether audio has reached the Mac's CoreAudio output in this run.
pub fn sound_heard() -> bool {
    SOUND_HEARD.load(Ordering::Acquire)
}

fn elapsed() -> f64 {
    START.lock().ok().and_then(|s| s.map(|t| t.elapsed().as_secs_f64())).unwrap_or(0.0)
}

/// Starts the clock.
pub fn start() {
    if let Ok(mut s) = START.lock() {
        *s = Some(Instant::now());
    }
}

/// Marks `stage` as reached (printed live the first time).
pub fn stage(stage: usize) {
    let prev = REACHED.load(Ordering::Acquire);
    if prev != usize::MAX && prev >= stage {
        return;
    }
    if REACHED.compare_exchange(prev, stage, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return;
    }
    eprintln!("  ▸ [{:7.2}s] stage {}/{}: {}  ({}% of the port)", elapsed(), stage + 1, STAGES.len(), STAGES[stage], overall());
}

/// The highest stage reached.
pub fn reached() -> Option<usize> {
    let r = REACHED.load(Ordering::Acquire);
    (r != usize::MAX).then_some(r)
}

// ---- milestones ----

struct Milestone {
    name: &'static str,
    /// Share of the whole port, in percent.
    weight: f64,
}

const MILESTONES: [Milestone; 7] = [
    Milestone { name: "M1 loader (PE, TEB, TLS, imports)", weight: 5.0 },
    Milestone { name: "M2 Windows core (kernel, CRT, files)", weight: 15.0 },
    Milestone { name: "M3 exceptions (SEH, C++ throw, unwind)", weight: 10.0 },
    Milestone { name: "M4 Xbox system (xmem, storage)", weight: 15.0 },
    Milestone { name: "M5 renderer (D3DMetal): first frame", weight: 25.0 },
    Milestone { name: "M6 renderer (D3DMetal): the world", weight: 20.0 },
    Milestone { name: "M7 audio and input", weight: 10.0 },
];

const NETWORK: usize = usize::MAX;

/// Imports that are bound to host code which only stands in for now.
const PLACEHOLDERS: &[&str] = &[
    "signal",
];

const EXCEPTIONS: &[&str] = &[
    "RtlCaptureContext", "RtlLookupFunctionEntry", "RtlVirtualUnwind", "RtlUnwind", "RtlUnwindEx", "RtlPcToFileHeader",
    "RaiseException", "__C_specific_handler", "AddVectoredExceptionHandler", "RemoveVectoredExceptionHandler",
    "SetUnhandledExceptionFilter", "UnhandledExceptionFilter", "RtlCaptureStackBackTrace", "_CxxThrowException",
    "__CxxFrameHandler3", "__CxxFrameHandler4", "_seh_filter_exe", "_seh_filter_dll",
];

/// Which milestone an import belongs to.
fn milestone_of(dll: &str, name: &str) -> usize {
    let d = dll.to_ascii_lowercase();
    let d = d.trim_end_matches(".dll");
    if EXCEPTIONS.contains(&name) {
        return 2;
    }
    match d {
        "ws2_32" | "winhttp" | "crypt32" | "xnetworking" => NETWORK,
        "d3d12_xs" | "xg_xs" | "dxgi" => 4,
        _ if d.starts_with("ext-ms-win-rtcore-ntuser") => 4,
        "xapu" | "acphal" | "chad" | "xaudio2_9" | "gameinput" | "mfplat" | "mfreadwrite" => 6,
        "xmem" | "xcrdapi" | "kernelx" | "xgameruntime" => 3,
        _ => 1,
    }
}

/// (done, total) imports per milestone, and for the network group.
fn counts() -> ([(usize, usize); 7], (usize, usize)) {
    let mut c = [(0usize, 0usize); 7];
    let mut net = (0, 0);
    for (dll, name, b) in BINDINGS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        let done = match b {
            Binding::Stub => false,
            Binding::Shipped => true,
            Binding::Host => !PLACEHOLDERS.contains(&name.as_str()),
        };
        let m = milestone_of(dll, name);
        let slot = if m == NETWORK { &mut net } else { &mut c[m] };
        slot.1 += 1;
        if done {
            slot.0 += 1;
        }
    }
    (c, net)
}

fn ratio((done, total): (usize, usize)) -> f64 {
    if total == 0 { 0.0 } else { done as f64 / total as f64 }
}

/// The renderer's steps (milestone 5), and whether each is done: the last two by the stages
/// this run reached (a frame presented through the title's device).
fn renderer() -> [(&'static str, bool); 6] {
    let framed = reached().is_some_and(|s| s >= FRAME);
    [
        ("D3DMetal in calvados' process", true),
        ("window, display and event host for D3DMetal", true),
        ("larp-gpu compiles for macOS", true),
        ("larp-gpu linked into calvados (76 platform symbols)", true),
        ("the title's Xbox D3D12 device drawing on D3DMetal", framed),
        ("the title's first frame", framed),
    ]
}

/// Marks the stages larp-gpu sees: a present (the first frame), the first draw of the
/// world's mesh geometry (in game). Before the title runs.
pub fn watch_gpu() {
    larp_gpu::queue::on_present(|| {
        stage(FRAME);
        crate::gpu::overlay::presented();
    });
    larp_gpu::meshfallback::on_first_draw(|| stage(IN_GAME));
}

/// Completion of each milestone, 0..1.
fn completion() -> [f64; 7] {
    let (c, _) = counts();
    // Renderer milestones also need the renderer itself: their imports are only a small
    // part of that work.
    let r = renderer();
    let renderer_ready = r.iter().filter(|s| s.1).count() as f64 / r.len() as f64;
    // The world: drawn (its mesh geometry) once the title is in game.
    let world = if reached().is_some_and(|s| s >= IN_GAME) { 1.0 } else { 0.0 };
    // Audio & input: half imports, half real sound reaching CoreAudio.
    let sound = if sound_heard() { 1.0 } else { 0.0 };
    [
        1.0,
        ratio(c[1]),
        ratio(c[2]),
        ratio(c[3]),
        0.2 * ratio(c[4]) + 0.8 * renderer_ready,
        world,
        0.5 * ratio(c[6]) + 0.5 * sound,
    ]
}

/// The whole port, in percent.
pub fn overall() -> u32 {
    let done: f64 = completion().iter().zip(MILESTONES.iter()).map(|(c, m)| c * m.weight).sum();
    done.round() as u32
}

fn bar(f: f64) -> String {
    let n = (f * 24.0).round() as usize;
    format!("{}{}", "█".repeat(n), "░".repeat(24 - n.min(24)))
}

/// The progress panel, printed when the run stops.
pub fn panel(stopped_by: &str) {
    let (c, net) = counts();
    let comp = completion();
    let rule = "─".repeat(78);
    eprintln!();
    eprintln!("── calvados port progress {}", &rule[..rule.len() - 27 * 3]);
    eprintln!("   {:<40} {}  {:3}%", "OVERALL", bar(f64::from(overall()) / 100.0), overall());
    for (i, m) in MILESTONES.iter().enumerate() {
        let detail = match i {
            0 => "loader works".to_owned(),
            5 => if comp[5] >= 1.0 { "the world drawn".to_owned() } else { "next: the world drawn (in game)".to_owned() },
            4 => {
                let r = renderer();
                let done = r.iter().filter(|s| s.1).count();
                let next = r.iter().find(|s| !s.1).map_or("done", |s| s.0);
                format!("{}/{} imports; renderer {done}/{}, next: {next}", c[i].0, c[i].1, r.len())
            }
            6 => format!(
                "{}/{} imports; {}",
                c[i].0,
                c[i].1,
                if sound_heard() { "sound heard" } else { "next: sound heard (CoreAudio)" }
            ),
            _ => format!("{}/{} imports", c[i].0, c[i].1),
        };
        eprintln!("   {:<40} {}  {:3}%  {}", m.name, bar(comp[i]), (comp[i] * 100.0).round() as u32, detail);
    }
    eprintln!("   network: {}/{} imports (sandboxed off, like MiniXS; not counted)", net.0, net.1);
    // `CALVADOS_PROGRESS_LIST=1`: the imports not done yet, by milestone.
    if std::env::var("CALVADOS_PROGRESS_LIST").is_ok_and(|v| v == "1") {
        for (dll, name, b) in BINDINGS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let done = match b {
                Binding::Stub => false,
                Binding::Shipped => true,
                Binding::Host => !PLACEHOLDERS.contains(&name.as_str()),
            };
            if !done {
                let m = milestone_of(dll, name);
                let which = if m == NETWORK { "net".to_owned() } else { format!("M{}", m + 1) };
                let kind = if matches!(b, Binding::Stub) { "stub" } else { "placeholder" };
                eprintln!("     not done: {which} {dll}!{name} ({kind})");
            }
        }
    }
    let missing = crate::host::runtime::MISSING.lock().map(|m| m.clone()).unwrap_or_default();
    if !missing.is_empty() {
        eprintln!("   game runtime areas asked for, not implemented yet: {}", missing.len());
        for m in missing.iter().take(12) {
            eprintln!("     - {m}");
        }
    }
    eprintln!("   ── this run ──");
    let r = reached().unwrap_or(0);
    for (i, s) in STAGES.iter().enumerate() {
        let mark = if i <= r { "✔" } else if i == r + 1 { "✘" } else { "·" };
        eprintln!("   {mark} {s}");
    }
    eprintln!("   stopped at {stopped_by}, after {:.2}s", elapsed());
    eprintln!("{rule}");
}

/// Whether `dll` is part of the Xbox system (reaching it marks the XBOX stage).
pub fn is_xbox_dll(dll: &str) -> bool {
    matches!(milestone_of(dll, ""), 3 | 4 | 6)
}
