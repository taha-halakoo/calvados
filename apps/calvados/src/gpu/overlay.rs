//! The frame figures of the performance overlay (`overlay.m`): presents counted at each
//! present of the title's swap chain (`crate::progress::watch_gpu` hooks larp-gpu's).

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The last frame times in milliseconds (the overlay's graph), oldest first.
static HISTORY: Mutex<std::collections::VecDeque<f32>> = Mutex::new(std::collections::VecDeque::new());
const HISTORY_LEN: usize = 240;
/// Present times of the last second.
static RECENT: Mutex<Vec<Instant>> = Mutex::new(Vec::new());

/// A present of the title's (from larp-gpu's present hook).
pub fn presented() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
    let now = Instant::now();
    let mut r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(last) = r.last() {
        let mut h = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
        if h.len() == HISTORY_LEN {
            h.pop_front();
        }
        h.push_back(now.duration_since(*last).as_secs_f32() * 1000.0);
    }
    r.push(now);
    let keep = r.iter().position(|t| now.duration_since(*t).as_secs_f64() <= 1.0).unwrap_or(r.len());
    r.drain(..keep);
}

#[repr(C)]
pub struct Frames {
    fps: f64,
    frame_ms: f64,
    worst_ms: f64,
    frames: u64,
    generated: u64,
    width: u32,
    height: u32,
}

/// The overlay's frame figures: presents over the last half second, mean and longest gap.
#[unsafe(no_mangle)]
pub extern "C" fn calvados_overlay_frames(out: *mut Frames) {
    let now = Instant::now();
    let r = RECENT.lock().unwrap_or_else(|e| e.into_inner());
    let half: Vec<&Instant> = r.iter().filter(|t| now.duration_since(**t).as_secs_f64() <= 0.5).collect();
    let fps = half.len() as f64 * 2.0;
    let gaps: Vec<f64> = r.windows(2).map(|w| w[1].duration_since(w[0]).as_secs_f64() * 1000.0).collect();
    let frame_ms = if gaps.is_empty() { 0.0 } else { gaps.iter().sum::<f64>() / gaps.len() as f64 };
    let worst_ms = gaps.iter().copied().fold(0.0, f64::max);
    let (width, height) = super::output_size();
    if out.is_null() {
        return;
    }
    // SAFETY: the overlay's out struct.
    unsafe {
        out.write(Frames { fps, frame_ms, worst_ms, frames: FRAMES.load(Ordering::Relaxed), generated: 0, width, height });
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
