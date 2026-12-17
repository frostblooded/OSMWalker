//! Bench mode: with `OSM_WALKER_BENCH=<file>` set, the app flies a scripted path, then writes frame time stats.
//!
//! Warm phase: steps advance only once every visible tile is drawn, saving screenshots on the way.
//! Measure phase: after some idle frames, one frame per step, timed from loop top to the next loop top.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use macroquad::prelude::get_screen_data;
use osm_walker::{TILE_SIZE, View};

pub const BENCH_ENV: &str = "OSM_WALKER_BENCH";

const FIRST_ZOOM: f64 = 13.0;
const LAST_ZOOM: f64 = 18.0;
/// One mouse wheel step.
const ZOOM_STEP: f64 = 0.25;
const FRAMES_PER_ZOOM: usize = 20;
/// Pan speed in screen pixels per frame, like a mouse drag.
const PAN_PIXELS: f64 = 8.0;
const IDLE_FRAMES: usize = 30;
const SCREENSHOT_ZOOMS: [f64; 4] = [13.0, 14.5, 16.0, 18.0];

/// Views to fly through: every wheel step from 13 to 18, panning back and forth across `centre`
/// in a different direction at each zoom.
pub fn bench_path(centre: (f64, f64)) -> Vec<View> {
    let levels = ((LAST_ZOOM - FIRST_ZOOM) / ZOOM_STEP) as usize;
    let mut path = Vec::new();

    for level in 0..=levels {
        let zoom = FIRST_ZOOM + level as f64 * ZOOM_STEP;
        let angle = level as f64 * 0.7;
        let world_pixels = TILE_SIZE * 2f64.powf(zoom);

        for frame in 0..FRAMES_PER_ZOOM {
            let offset = (frame as f64 - FRAMES_PER_ZOOM as f64 / 2.0) * PAN_PIXELS / world_pixels;
            let center = (
                centre.0 + offset * angle.cos(),
                centre.1 + offset * angle.sin(),
            );
            path.push(View { center, zoom });
        }
    }

    path
}

enum Phase {
    Warm,
    Idle(usize),
    Measure,
}

pub struct Bench {
    out: PathBuf,
    path: Vec<View>,
    step: usize,
    phase: Phase,
    last_top: Option<Instant>,
    frame_ms: Vec<f64>,
    max_tiles: usize,
}

impl Bench {
    pub fn new(out: PathBuf, centre: (f64, f64)) -> Self {
        Bench {
            out,
            path: bench_path(centre),
            step: 0,
            phase: Phase::Warm,
            last_top: None,
            frame_ms: Vec::new(),
            max_tiles: 0,
        }
    }

    /// Call at the top of the loop; returns the view to draw. Exits once every step is measured.
    pub fn frame_started(&mut self) -> View {
        if let Phase::Measure = self.phase {
            let now = Instant::now();

            if let Some(last) = self.last_top {
                self.frame_ms.push((now - last).as_secs_f64() * 1000.0);
            }

            self.last_top = Some(now);

            if self.step == self.path.len() {
                self.finish();
            }
        }

        self.path[self.step.min(self.path.len() - 1)]
    }

    /// Call after drawing, before `next_frame`.
    pub fn frame_drawn(
        &mut self,
        all_ready: bool,
        any_failed: bool,
        tiles: usize,
        started: Instant,
        timeout: Duration,
    ) {
        match self.phase {
            Phase::Warm => {
                if any_failed {
                    eprintln!("bench: a visible tile failed to load");
                    std::process::exit(1);
                }

                if started.elapsed() > timeout {
                    eprintln!("bench: tiles did not load within {timeout:?}");
                    std::process::exit(1);
                }

                if !all_ready {
                    return;
                }

                let zoom = self.path[self.step].zoom;

                if self.step.is_multiple_of(FRAMES_PER_ZOOM) && SCREENSHOT_ZOOMS.contains(&zoom) {
                    get_screen_data()
                        .export_png(&screenshot_path(&self.out, zoom).to_string_lossy());
                }

                self.step += 1;

                if self.step == self.path.len() {
                    self.step = 0;
                    self.phase = Phase::Idle(IDLE_FRAMES);
                }
            }
            Phase::Idle(left) => {
                self.phase = if left > 1 {
                    Phase::Idle(left - 1)
                } else {
                    Phase::Measure
                };
            }
            Phase::Measure => {
                self.max_tiles = self.max_tiles.max(tiles);
                self.step += 1;
            }
        }
    }

    fn finish(&mut self) -> ! {
        let (avg, p95, max) = stats(&mut self.frame_ms);
        let text = format!(
            "frames {} max_tiles {}\navg {avg:.2} p95 {p95:.2} max {max:.2}\n",
            self.frame_ms.len(),
            self.max_tiles
        );
        print!("{text}");

        if let Err(error) = std::fs::write(&self.out, &text) {
            eprintln!("bench: cannot write {}: {error}", self.out.display());
            std::process::exit(1);
        }

        std::process::exit(0);
    }
}

/// `bench.txt` -> `bench_z14.5.png` in the same folder.
pub fn screenshot_path(out: &Path, zoom: f64) -> PathBuf {
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    out.with_file_name(format!("{stem}_z{zoom}.png"))
}

/// Average, 95th percentile and maximum.
fn stats(values: &mut [f64]) -> (f64, f64, f64) {
    values.sort_by(f64::total_cmp);
    let avg = values.iter().sum::<f64>() / values.len() as f64;

    (
        avg,
        values[values.len() * 95 / 100],
        values[values.len() - 1],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use osm_walker::world_fraction;

    #[test]
    fn path_covers_every_wheel_step_with_many_tiles_near_14() {
        let path = bench_path(world_fraction(42.6977, 23.3219));
        let zooms: Vec<f64> = path.iter().map(|view| view.zoom).collect();

        assert!(zooms.iter().all(|zoom| (zoom * 4.0).fract() == 0.0));

        for zoom in [13.0, 14.25, 14.5, 14.75, 18.0] {
            assert!(zooms.contains(&zoom), "{zoom} missing");
        }

        assert!(path.len() >= 21 * 20);

        let most = path
            .iter()
            .filter(|view| (13.5..=14.5).contains(&view.zoom))
            .map(|view| view.visible_tiles((800.0, 600.0)).len())
            .max()
            .unwrap();
        assert!(most >= 16, "at most {most} tiles near z14");
    }

    #[test]
    fn stats_use_the_sorted_95th_entry() {
        let mut values: Vec<f64> = (1..=100).rev().map(f64::from).collect();

        assert_eq!(stats(&mut values), (50.5, 96.0, 100.0));
    }

    #[test]
    fn screenshots_sit_next_to_the_output() {
        let path = screenshot_path(Path::new("out/bench.txt"), 14.5);

        assert_eq!(path, Path::new("out/bench_z14.5.png"));
    }
}
