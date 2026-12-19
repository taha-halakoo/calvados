//! The frame figures of the performance overlay (`overlay.m`): presents counted at each
//! present of the title's swap chain (`crate::progress::watch_gpu` hooks larp-gpu's).

use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The last frame times in milliseconds (for the frametime graph & 1% low), oldest first.
static HISTORY: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
const HISTORY_LEN: usize = 240;
/// Present timestamps over the last 10 seconds (always keeping the last 2 so sub-1 FPS works).
static RECENT: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

unsafe extern "C" {
    fn calvados_load_report(per_core: *mut f64, most: i32, cpu_total: *mut f64, gpu_load: *mut f64) -> i32;
}

/// Every 5 s from the first present: the GPU's and CPU's load in the log, beside larp-gpu's
/// frame line (which cannot time the GPU when the title never waits for it), so a run shows
/// which of the two limits the frame.
fn load_reports() {
    let mut cores = [0f64; 64];
    let (mut cpu, mut gpu) = (0f64, 0f64);
    // SAFETY: buffers of the sizes given.
    unsafe { calvados_load_report(cores.as_mut_ptr(), 64, &mut cpu, &mut gpu) };
    let started = Instant::now();
    let mut slow_for = 0u32; // 5 s periods in a row under the profiling threshold
    let mut taken = 0u32;
    let mut last_taken: Option<Instant> = None;
    let mut tuner = super::autotune::Tuner::new();
    let (mut hung_for, mut hang_traced) = (0u32, false);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(5));
        // SAFETY: as above.
        let n = unsafe { calvados_load_report(cores.as_mut_ptr(), 64, &mut cpu, &mut gpu) }.max(0) as usize;
        let list: Vec<String> = cores[..n].iter().map(|c| format!("{c:.0}")).collect();
        let fps = recent_fps();
        tracing::info!("machine load: GPU {gpu:.0}% busy, CPU {cpu:.0}% (each core: {}); {fps:.1} fps", list.join(" "));
        // The automatic CPU profile: in the world (a minute after the first present, the
        // loading screen's steady 60 behind), under 28 fps for 20 s in a row: 10 s of
        // `/usr/bin/sample` on this process, at most twice a run, 4 minutes apart.
        tuner.tick(fps, started.elapsed().as_secs() >= 60);
        // A GPU hang in the making (2026-12-16 and 12-19: the GPU 100% busy, no frame, larp's
        // card wait gives up at 30 s): after 10 s of it, one trace of the hang itself, to see
        // which kind of GPU work never ends.
        hung_for = if started.elapsed().as_secs() >= 60 && fps < 0.5 && gpu >= 90.0 { hung_for + 1 } else { 0 };
        if hung_for == 2 && !hang_traced {
            hang_traced = true;
            gpu_trace(fps, false, "GPU busy with no frame for 10 s (a hang)");
        }
        slow_for = if fps > 1.0 && fps < 28.0 { slow_for + 1 } else { 0 };
        let due = taken < 2
            && !tuner.busy()
            && slow_for >= 4
            && started.elapsed().as_secs() >= 60
            && last_taken.is_none_or(|t| t.elapsed().as_secs() >= 240)
            && std::env::var("CALVADOS_AUTO_PROFILE").as_deref() != Ok("0");
        if due {
            taken += 1;
            last_taken = Some(Instant::now());
            slow_for = 0;
            // The first slow stretch: the GPU's own timeline (Metal System Trace); the second:
            // the CPU's stacks. (One at a time: each costs some of the frame it measures.)
            if taken == 1 && gpu_trace(fps, true, "slow in the world") {
                continue;
            }
            profile(taken, fps);
        }
    }
}

/// Frames a second over the last 5 s of presents.
fn recent_fps() -> f64 {
    // Over the 5 s up to now, not up to the last present: during a hang no present comes,
    // and the window must empty (it read the last 8.4 fps through the hang of 2026-12-19).
    let r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let n = r.iter().filter(|t| now.duration_since(**t).as_secs_f64() <= 5.0).count();
    n as f64 / 5.0
}

/// GPU traces with Xcode's Metal System Trace of the whole machine (an attached trace records
/// no GPU work of a D3DMetal process; `--all-processes` does), in a thread of its own:
/// `gpu-<time>-a.xml`, 3 s as the game runs; then, if live ray tracing is on, it is turned off
/// for a moment and `gpu-<time>-b.xml` is 3 s without it (restored right after): the A/B shows
/// what ray tracing costs on the GPU, which D3DMetal's unnamed intervals cannot say alone.
/// Only the GPU intervals are exported (~50 MB each); the raw traces (~200 MB) are deleted.
/// xctrace runs natively (`arch -arm64`): started from this Rosetta process it would start as
/// x86_64, where it records nothing (the 2026-12-19 run). Its messages go to `gpu-<time>.log`.
/// False if Xcode's `xctrace` is not there.
fn gpu_trace(fps: f64, ab: bool, why: &str) -> bool {
    let dev = std::path::Path::new("/Applications/Xcode.app/Contents/Developer");
    let xctrace = dev.join("usr/bin/xctrace");
    // Opt-in (CALVADOS_GPU_TRACE=1): in the runs of 13:26 and 14:04 (2026-12-19) the
    // all-process Metal System Trace left an empty trace both times, and in the second the
    // game showed no frame for 45 s from 10 s after it began. A trace that fails and may
    // freeze the game is not taken unasked.
    if !xctrace.exists()
        || std::env::var("CALVADOS_GPU_TRACE").as_deref() != Ok("1")
        || std::env::var("CALVADOS_AUTO_PROFILE").as_deref() == Ok("cpu")
    {
        return false;
    }
    let Some(home) = std::env::var_os("HOME") else { return false };
    let dir = std::path::Path::new(&home).join("Games/calvados/profiles");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let log = dir.join(format!("gpu-{stamp}.log"));
    tracing::info!(fps = format!("{fps:.1}"), why, ab, "GPU trace taken automatically (Metal System Trace, 3 s; with ab, then 3 s with live ray tracing off)");
    std::thread::spawn(move || {
        let run = |args: &[&std::ffi::OsStr], out: Option<&std::path::Path>| -> bool {
            let mut c = std::process::Command::new("/usr/bin/arch");
            c.arg("-arm64").arg(&xctrace).args(args).env("DEVELOPER_DIR", dev);
            // No terminal: given the title's terminal as its input and in its foreground
            // group, xctrace waited forever after its 3 s (2026-12-19 06:18, 0% CPU for 4 min).
            c.stdin(std::process::Stdio::null());
            std::os::unix::process::CommandExt::process_group(&mut c, 0);
            let err = std::fs::OpenOptions::new().create(true).append(true).open(&log);
            match err {
                Ok(f) => c.stderr(f),
                Err(_) => c.stderr(std::process::Stdio::null()),
            };
            match out.and_then(|o| std::fs::File::create(o).ok()) {
                Some(f) => c.stdout(f),
                None => c.stdout(std::process::Stdio::null()),
            };
            c.status().map(|s| s.success()).unwrap_or(false)
        };
        let take = |which: &str| -> bool {
            let o = std::ffi::OsStr::new;
            let trace = dir.join(format!("gpu-{stamp}-{which}.trace"));
            let xml = dir.join(format!("gpu-{stamp}-{which}.xml"));
            let recorded = run(
                &[o("record"), o("--template"), o("Metal System Trace"), o("--all-processes"), o("--time-limit"), o("3s"), o("--output"), trace.as_os_str()],
                None,
            );
            let exported = recorded
                && run(
                    &[o("export"), o("--input"), trace.as_os_str(), o("--xpath"), o("/trace-toc/run[@number=\"1\"]/data/table[@schema=\"metal-gpu-intervals\"]")],
                    Some(&xml),
                );
            let _ = std::fs::remove_dir_all(&trace);
            if exported {
                tracing::info!(file = %xml.display(), "GPU trace {which}: intervals exported");
            } else {
                tracing::warn!(recorded, log = %log.display(), "GPU trace {which}: xctrace did not record or export");
            }
            exported
        };
        if !take("a") {
            return;
        }
        let rt_was = crate::settings::snapshot().rt_live_trace;
        if ab && rt_was {
            tracing::info!("GPU trace b: live ray tracing off for ~6 s (restored after)");
            crate::settings::update_and_apply(|s| s.rt_live_trace = false);
            std::thread::sleep(std::time::Duration::from_secs(3));
            take("b");
            crate::settings::update_and_apply(|s| s.rt_live_trace = true);
            tracing::info!("GPU trace b: live ray tracing restored");
        }
    });
    true
}

/// 10 s of macOS's `sample` on this process into `~/Games/calvados/profiles/`.
fn profile(number: u32, fps: f64) {
    let Some(home) = std::env::var_os("HOME") else { return };
    let dir = std::path::Path::new(&home).join("Games/calvados/profiles");
    let _ = std::fs::create_dir_all(&dir);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let file = dir.join(format!("profile-{stamp}-{number}.txt"));
    let child = std::process::Command::new("/usr/bin/sample")
        .args([std::process::id().to_string().as_str(), "10", "-mayDie", "-file"])
        .arg(&file)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match child {
        Ok(mut c) => {
            tracing::info!(file = %file.display(), fps = format!("{fps:.1}"), "CPU profile taken automatically (10 s, {number} of 2)");
            // Reaped in the background so it leaves no zombie.
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
        Err(e) => tracing::warn!(%e, "CPU profile: /usr/bin/sample could not start"),
    }
}

/// A present of the title's (from larp-gpu's present hook).
pub fn presented() {
    static REPORTS: std::sync::Once = std::sync::Once::new();
    REPORTS.call_once(|| {
        let _ = std::thread::Builder::new().name("calvados-load".into()).spawn(load_reports);
    });
    FRAMES.fetch_add(1, Ordering::Relaxed);
    let now = Instant::now();
    let mut r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(last) = r.last() {
        let dt_ms = now.duration_since(*last).as_secs_f32() * 1000.0;
        let mut h = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
        if h.len() == HISTORY_LEN {
            h.pop_front();
        }
        h.push_back(dt_ms);
    }
    r.push(now);
    // Keep up to 10 s of timestamps, always retaining at least the last 2 presents so
    // slow frames (0.2–0.9 FPS) still report exact frame time and FPS instead of 0.0 ms.
    if r.len() > 2 {
        let keep = r
            .iter()
            .position(|t| now.duration_since(*t).as_secs_f64() <= 10.0)
            .unwrap_or(r.len().saturating_sub(2))
            .min(r.len().saturating_sub(2));
        if keep > 0 {
            r.drain(..keep);
        }
    }
}

#[repr(C)]
pub struct Frames {
    fps: f64,
    low1_fps: f64,
    frame_ms: f64,
    last_ms: f64,
    worst_ms: f64,
    frames: u64,
    generated: u64,
    width: u32,
    height: u32,
}

/// Computes `(fps, low1_fps, avg_ms, last_ms, worst_ms)` from recent present timestamps
/// and frame-time history. Smooth and continuous across both 60+ FPS and sub-1 FPS stalls.
fn compute_metrics(recent: &[Instant], history: &VecDeque<f32>, now: Instant) -> (f64, f64, f64, f64, f64) {
    let last_ms = history.back().copied().map(f64::from).unwrap_or(0.0);
    let since_last_ms = recent.last().map(|t| now.duration_since(*t).as_secs_f64() * 1000.0).unwrap_or(0.0);

    // Prefer gaps inside the last 1.0 s for snappy average FPS; fall back to the most recent
    // recorded gap when frame intervals exceed 1.0 s (sub-1 FPS).
    let mut sum_ms = 0.0f64;
    let mut count = 0usize;
    for w in recent.windows(2) {
        if now.duration_since(w[1]).as_secs_f64() <= 1.0 {
            sum_ms += w[1].duration_since(w[0]).as_secs_f64() * 1000.0;
            count += 1;
        }
    }
    let avg_ms = if count > 0 {
        sum_ms / count as f64
    } else if last_ms > 0.0 {
        last_ms
    } else {
        since_last_ms
    };

    // If the in-flight frame is already noticeably longer than our recent average, reflect
    // the live stall rather than freezing at an outdated FPS.
    let live_ms = if avg_ms > 0.0 && since_last_ms > avg_ms.max(500.0) * 1.25 {
        since_last_ms
    } else {
        avg_ms
    };
    let fps = if live_ms > 0.0 { 1000.0 / live_ms } else { 0.0 };

    // 1% low FPS and worst frame time from the last 120 recorded frame times.
    let tail_n = history.len().min(120);
    let (low1_fps, worst_ms) = if tail_n > 0 {
        let mut sorted: Vec<f64> = history.iter().skip(history.len() - tail_n).map(|&v| f64::from(v)).collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let p99_idx = ((tail_n * 99) / 100).min(tail_n - 1);
        let p99_ms = sorted[p99_idx].max(live_ms);
        let worst = sorted[tail_n - 1].max(live_ms);
        let low1 = if p99_ms > 0.0 { 1000.0 / p99_ms } else { 0.0 };
        (low1, worst)
    } else {
        (fps, live_ms)
    };

    (fps, low1_fps, live_ms, if last_ms > 0.0 { last_ms } else { live_ms }, worst_ms)
}

/// The overlay's frame figures: continuous FPS, 1% low FPS, average/last/worst frame time.
#[unsafe(no_mangle)]
pub extern "C" fn calvados_overlay_frames(out: *mut Frames) {
    let now = Instant::now();
    let r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let h = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let (fps, low1_fps, frame_ms, last_ms, worst_ms) = compute_metrics(&r, &h, now);
    drop(h);
    drop(r);
    let (width, height) = super::output_size();
    if out.is_null() {
        return;
    }
    let gen_total = larp_gpu::dlssfg::generated_total();
    let gen_each = larp_gpu::dlssfg::generated_each();
    let mult = 1.0 + f64::from(gen_each);
    // SAFETY: the overlay's out struct.
    unsafe {
        out.write(Frames {
            fps: fps * mult,
            low1_fps: low1_fps * mult,
            frame_ms: if mult > 1.0 { frame_ms / mult } else { frame_ms },
            last_ms: if mult > 1.0 { last_ms / mult } else { last_ms },
            worst_ms,
            frames: FRAMES.load(Ordering::Relaxed),
            generated: gen_total,
            width,
            height,
        });
    }
}

/// The last frame times in milliseconds, oldest first, into `out` (at most `most`): how many.
#[unsafe(no_mangle)]
pub extern "C" fn calvados_overlay_history(out: *mut f32, most: u32) -> u32 {
    let h = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
    let n = h.len().min(most as usize);
    let skip = h.len() - n;
    for (i, v) in h.iter().skip(skip).enumerate() {
        // SAFETY: the overlay's array of `most` floats.
        unsafe { out.add(i).write(*v) };
    }
    n as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn metrics_accurate_at_60fps_and_sub_1fps() {
        let base = Instant::now();
        // 60 FPS with one 50 ms hitch.
        let mut recent = Vec::new();
        let mut hist = VecDeque::new();
        let mut t = base;
        recent.push(t);
        for i in 0..60 {
            let ms = if i == 30 { 50.0 } else { 16.6667 };
            t += Duration::from_secs_f64(ms / 1000.0);
            recent.push(t);
            hist.push_back(ms as f32);
        }
        let (fps, low1, avg_ms, _last_ms, worst_ms) = compute_metrics(&recent, &hist, t + Duration::from_millis(5));
        assert!(fps > 55.0 && fps < 61.0, "fps={fps}");
        assert!(low1 > 18.0 && low1 < 22.0, "low1={low1}");
        assert!(avg_ms > 16.0 && avg_ms < 18.0, "avg_ms={avg_ms}");
        assert!((worst_ms - 50.0).abs() < 0.2, "worst_ms={worst_ms}");

        // Sub-1 FPS (0.4 FPS = 2500 ms/frame): must never collapse to 0.0 ms.
        let slow_recent = vec![base, base + Duration::from_millis(2500)];
        let slow_hist: VecDeque<f32> = [2500.0f32].into_iter().collect();
        let (sfps, slow1, savg, slast, sworst) =
            compute_metrics(&slow_recent, &slow_hist, base + Duration::from_millis(2700));
        assert!((sfps - 0.4).abs() < 0.02, "sfps={sfps}");
        assert!((slow1 - 0.4).abs() < 0.02, "slow1={slow1}");
        assert!((savg - 2500.0).abs() < 1.0, "savg={savg}");
        assert!((slast - 2500.0).abs() < 1.0, "slast={slast}");
        assert!((sworst - 2500.0).abs() < 1.0, "sworst={sworst}");
    }
}
