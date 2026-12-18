//! The in-world graphics auto-tuner (`auto_tune_fps` in `settings.ini`, Control Center
//! System card): once in the world and under the target raw fps, it lowers one setting at a
//! time, measures, keeps a step only if it gained at least [`KEEP_GAIN`], puts it back
//! otherwise, and stops at the target. Then it saves the settings and turns itself off
//! (`auto_tune_fps = 0`), so a later run starts from the result; the Control Center turns it
//! on again.
//!
//! Why measured and not a fixed preset: which settings cost the most frame time depends on
//! the machine and the scene (on the M6 of 2026-12-19 the GPU was 100% busy at ~10 fps with
//! every setting at the console's; on 12-16 with the low preset the CPU was the limit). The
//! frames themselves tell. Driven by `overlay::load_reports` every 5 s with that tick's fps.

use crate::settings::{self, Settings};

/// A step stays only if fps rose by this much (noise between 10 s windows is a few per cent).
const KEEP_GAIN: f64 = 1.04;
/// Ticks of 5 s: one to settle after a change, two to measure.
const SETTLE: u32 = 1;
const MEASURE: u32 = 2;

struct Step {
    name: &'static str,
    /// Whether the step still changes anything (a setting already at or below it is skipped).
    applies: fn(&Settings) -> bool,
    apply: fn(&mut Settings),
}

/// Cheapest losses for the GPU time they save first, as far as the game's own options go.
const STEPS: &[Step] = &[
    Step { name: "tree tessellation off", applies: |s| s.game_tree_tessellation != 0, apply: |s| s.game_tree_tessellation = 0 },
    Step { name: "grass shadows off", applies: |s| s.game_grass_shadows != 0, apply: |s| s.game_grass_shadows = 0 },
    Step { name: "volumetrics medium", applies: |s| s.game_volumetrics_quality < 0 || s.game_volumetrics_quality > 1, apply: |s| s.game_volumetrics_quality = 1 },
    Step { name: "ray-tracing structures medium", applies: |s| s.game_bvh_quality < 0 || s.game_bvh_quality > 1, apply: |s| s.game_bvh_quality = 1 },
    Step { name: "render scale 58%", applies: |s| s.upscaler != 0 && s.render_scale > 0.59, apply: |s| s.render_scale = 0.58 },
    Step { name: "draw distance 85%", applies: |s| s.game_draw_scale > 0.86, apply: |s| s.game_draw_scale = 0.85 },
    Step { name: "mirrors low", applies: |s| s.game_mirror_quality != 0, apply: |s| s.game_mirror_quality = 0 },
    Step { name: "shadows medium", applies: |s| s.game_shadow_quality < 0 || s.game_shadow_quality > 1, apply: |s| s.game_shadow_quality = 1 },
    Step { name: "particles medium", applies: |s| s.game_particles_quality < 0 || s.game_particles_quality > 1, apply: |s| s.game_particles_quality = 1 },
    Step { name: "hair medium", applies: |s| s.game_hair_quality < 0 || s.game_hair_quality > 1, apply: |s| s.game_hair_quality = 1 },
    Step { name: "global illumination low", applies: |s| s.game_gi_quality != 0, apply: |s| s.game_gi_quality = 0 },
    Step { name: "render scale 50%", applies: |s| s.upscaler != 0 && s.render_scale > 0.51, apply: |s| s.render_scale = 0.50 },
    Step { name: "draw distance 70%", applies: |s| s.game_draw_scale > 0.71, apply: |s| s.game_draw_scale = 0.70 },
    Step { name: "crowds and traffic 80%", applies: |s| s.game_crowd_density > 0.81 || s.game_traffic_density > 0.81, apply: |s| {
        s.game_crowd_density = s.game_crowd_density.min(0.8);
        s.game_traffic_density = s.game_traffic_density.min(0.8);
    } },
];

enum Phase {
    /// Not started: waiting to be in the world and under the target.
    Waiting,
    /// Measuring the settings as they are (before any step).
    Baseline { ticks: u32, sum: f64 },
    /// After applying `STEPS[step]` (on top of `before`): settling, then measuring.
    Trying { step: usize, before: Box<Settings>, base_fps: f64, ticks: u32, sum: f64 },
    Done,
}

pub struct Tuner {
    phase: Phase,
    under: u32,
}

impl Tuner {
    pub fn new() -> Tuner {
        Tuner { phase: Phase::Waiting, under: 0 }
    }

    /// Whether it is measuring (other work that would skew fps waits, the CPU profile).
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Baseline { .. } | Phase::Trying { .. })
    }

    /// Every 5 s: `fps` over the last 5 s, `in_world` once the warm-up minute is over.
    pub fn tick(&mut self, fps: f64, in_world: bool) {
        let target = settings::snapshot().auto_tune_fps as f64;
        if target <= 0.0 {
            if !matches!(self.phase, Phase::Waiting | Phase::Done) {
                say("turned off in the Control Center; settings left as they are now".into());
            }
            self.phase = Phase::Waiting;
            return;
        }
        match &mut self.phase {
            Phase::Done => {}
            Phase::Waiting => {
                // In the world, below the target for 20 s in a row (not a menu or loading
                // screen at a steady 60).
                self.under = if in_world && fps > 1.0 && fps < target { self.under + 1 } else { 0 };
                if self.under >= 4 {
                    say(format!("in the world at {fps:.1} fps, aiming for {target:.0} raw fps: measuring the current settings"));
                    self.phase = Phase::Baseline { ticks: 0, sum: 0.0 };
                }
            }
            Phase::Baseline { ticks, sum } => {
                *ticks += 1;
                *sum += fps;
                if *ticks >= MEASURE {
                    let base = *sum / *ticks as f64;
                    say(format!("current settings: {base:.1} fps"));
                    self.next(0, base, target);
                }
            }
            Phase::Trying { step, before, base_fps, ticks, sum } => {
                *ticks += 1;
                if *ticks <= SETTLE {
                    return;
                }
                *sum += fps;
                if *ticks < SETTLE + MEASURE {
                    return;
                }
                let got = *sum / MEASURE as f64;
                let (step, base) = (*step, *base_fps);
                let name = STEPS[step].name;
                if got >= base * KEEP_GAIN {
                    say(format!("{name}: {base:.1} -> {got:.1} fps, kept"));
                    if got >= target {
                        self.finish(got, target);
                        return;
                    }
                    self.next(step + 1, got, target);
                } else {
                    let back = (**before).clone();
                    settings::update_and_apply(|s| *s = back);
                    say(format!("{name}: {base:.1} -> {got:.1} fps, under {:.0}% gain: put back", (KEEP_GAIN - 1.0) * 100.0));
                    self.next(step + 1, base, target);
                }
            }
        }
    }

    /// Applies the next step from `from` that still changes something, or finishes.
    fn next(&mut self, from: usize, base: f64, target: f64) {
        if base >= target {
            self.finish(base, target);
            return;
        }
        let now = settings::snapshot();
        let Some(step) = (from..STEPS.len()).find(|&i| (STEPS[i].applies)(&now)) else {
            say(format!(
                "every step tried: {base:.1} fps with what was kept. The rest is not in the game's settings \
                 (the CPU's translation of draw calls, or the GPU's base cost)"
            ));
            self.finish(base, target);
            return;
        };
        say(format!("trying: {}", STEPS[step].name));
        settings::update_and_apply(|s| (STEPS[step].apply)(s));
        self.phase = Phase::Trying { step, before: Box::new(now), base_fps: base, ticks: 0, sum: 0.0 };
    }

    fn finish(&mut self, fps: f64, target: f64) {
        say(format!(
            "done at {fps:.1} fps (target {target:.0}); settings saved, auto-tune turned off (Control Center, System, to run it again)"
        ));
        settings::update_and_apply(|s| s.auto_tune_fps = 0);
        self.phase = Phase::Done;
    }
}

fn say(what: String) {
    tracing::info!("auto-tune: {what}");
    eprintln!("calvados: auto-tune: {what}");
}
