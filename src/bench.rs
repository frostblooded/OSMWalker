//! Bench mode: with `OSM_WALKER_BENCH=<file>` set, the app flies a scripted path, then writes frame time stats.
//!
//! Warm phase: steps advance only once every tile in or near the window is ready, saving screenshots on the way.
//! Measure phase: after some idle frames, one frame per step.
//! Every frame is timed whole, loop top to the next loop top. Warm and idle frames (tiles
//! arriving, the first frame at a zoom) are reported by their worst, on its own line; screenshots
//! are saved on extra frames that are not timed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use macroquad::prelude::get_screen_data;
use osm_walker::View;

use crate::fail;

pub const BENCH_ENV: &str = "OSM_WALKER_BENCH";
/// Debug builds: set too (to anything) to draw the street graph overlay during the bench.
#[cfg(debug_assertions)]
pub const BENCH_OVERLAY_ENV: &str = "OSM_WALKER_BENCH_OVERLAY";

const FIRST_ZOOM: f64 = 2.0;
const LAST_ZOOM: f64 = 19.0;
/// One mouse wheel step.
const ZOOM_STEP: f64 = 0.25;
const FRAMES_PER_ZOOM: usize = 20;
/// Frames per zoom step instead of `FRAMES_PER_ZOOM`, for the tests: a renderer without a graphics
/// card can't draw the whole path within `WARM_TIMEOUT`. Its frame times are no benchmark.
const BENCH_FRAMES_ENV: &str = "OSM_WALKER_BENCH_FRAMES";
/// Pan speed in screen pixels per frame, like a mouse drag.
const PAN_PIXELS: f64 = 8.0;
const IDLE_FRAMES: usize = 30;
/// The warm phase, downloading low-zoom tiles on a cold cache included, must end by then.
pub const WARM_TIMEOUT: Duration = Duration::from_secs(180);
const SCREENSHOT_ZOOMS: [f64; 4] = [13.0, 14.5, 16.0, 18.0];

/// Views to fly through: every wheel step from 2 to 19, panning back and forth across `centre`
/// in a different direction at each zoom.
fn bench_path(centre: (f64, f64), frames: usize) -> Vec<View> {
    let levels = ((LAST_ZOOM - FIRST_ZOOM) / ZOOM_STEP) as usize;
    let mut path = Vec::new();

    for level in 0..=levels {
        let zoom = FIRST_ZOOM + level as f64 * ZOOM_STEP;
        let (sin, cos) = (level as f64 * 0.7).sin_cos();
        let mut view = View {
            center: centre,
            zoom,
        };
        let world_pixels = view.world_pixels();

        for frame in 0..frames {
            let offset = (frame as f64 - frames as f64 / 2.0) * PAN_PIXELS / world_pixels;
            view.center = (centre.0 + offset * cos, centre.1 + offset * sin);
            path.push(view);
        }
    }

    path
}

enum Phase {
    Warm,
    Idle(usize),
    Measure,
}

/// How the frame that just ended counts.
#[derive(Clone, Copy)]
enum Kind {
    /// One measure phase step.
    Measured,
    /// A warm or idle frame at this zoom: tiles arriving, zoom changes.
    Loading(f64),
    /// The extra frame that saves a screenshot.
    Untimed,
}

pub struct Bench {
    out: PathBuf,
    path: Vec<View>,
    frames_per_zoom: usize,
    step: usize,
    phase: Phase,
    /// The top of the previous loop, and how that frame counts.
    last: Option<(Instant, Kind)>,
    kind: Kind,
    /// Warm phase: the current step is drawn and ready, and the next frame saves its screenshot.
    shoot: bool,
    frame_ms: Vec<f64>,
    max_tiles: usize,
    /// The slowest loading frame: ms and zoom.
    worst_loading: (f64, f64),
}

impl Bench {
    pub fn new(out: PathBuf, centre: (f64, f64)) -> Self {
        let frames_per_zoom = std::env::var(BENCH_FRAMES_ENV).map_or(FRAMES_PER_ZOOM, |text| {
            let frames = text.parse().ok().filter(|&frames| frames > 0);
            frames.unwrap_or_else(|| fail(&format!("{BENCH_FRAMES_ENV} is no frame count: {text}")))
        });
        Bench {
            out,
            path: bench_path(centre, frames_per_zoom),
            frames_per_zoom,
            step: 0,
            phase: Phase::Warm,
            last: None,
            kind: Kind::Untimed,
            shoot: false,
            frame_ms: Vec::new(),
            max_tiles: 0,
            worst_loading: (0.0, 0.0),
        }
    }

    /// Call at the top of the loop; returns the view to draw. Exits once every step is measured.
    /// Every frame is timed whole, loop top to the next loop top, so `next_frame` (GPU flush and
    /// swap) counts.
    pub fn frame_started(&mut self) -> View {
        let now = Instant::now();

        if let Some((last, kind)) = self.last {
            let ms = (now - last).as_secs_f64() * 1000.0;

            match kind {
                Kind::Measured => self.frame_ms.push(ms),
                Kind::Loading(zoom) if ms > self.worst_loading.0 => self.worst_loading = (ms, zoom),
                _ => {}
            }
        }

        if let Phase::Measure = self.phase
            && self.step == self.path.len()
        {
            self.finish();
        }

        self.kind = match self.phase {
            Phase::Measure => Kind::Measured,
            _ if self.shoot => Kind::Untimed,
            _ => Kind::Loading(self.view().zoom),
        };
        self.last = Some((now, self.kind));
        self.view()
    }

    fn view(&self) -> View {
        self.path[self.step.min(self.path.len() - 1)]
    }

    /// Call after drawing, before `next_frame`.
    pub fn frame_drawn(
        &mut self,
        all_ready: bool,
        any_failed: bool,
        tiles: usize,
        started: Instant,
    ) {
        match self.phase {
            Phase::Warm => {
                if any_failed {
                    fail("bench: a visible tile failed to load");
                }

                if started.elapsed() > WARM_TIMEOUT {
                    fail(&format!(
                        "bench: tiles did not load within {WARM_TIMEOUT:?}"
                    ));
                }

                if !all_ready {
                    return;
                }

                let zoom = self.view().zoom;
                let screenshot_step = self.step.is_multiple_of(self.frames_per_zoom)
                    && SCREENSHOT_ZOOMS.contains(&zoom);

                if let Kind::Untimed = self.kind {
                    get_screen_data()
                        .export_png(&screenshot_path(&self.out, zoom).to_string_lossy());
                    self.shoot = false;
                } else if screenshot_step {
                    // Saved on one more frame of this step, untimed: saving is bench work.
                    self.shoot = true;
                    return;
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
        let per_zoom = zoom_lines(&self.frame_ms, &self.path, self.frames_per_zoom);
        let (avg, p95, max) = stats(&mut self.frame_ms);
        let (loading, loading_zoom) = self.worst_loading;
        // After the per-zoom lines, so `cargo frames` still reads the overall `max` first.
        let text = format!(
            "frames {} max_tiles {}\navg {avg:.2} p95 {p95:.2} max {max:.2}\n{per_zoom}\
             loading max {loading:.2} at z{loading_zoom}\n",
            self.frame_ms.len(),
            self.max_tiles
        );
        print!("{text}");

        if let Err(error) = std::fs::write(&self.out, &text) {
            fail(&format!(
                "bench: cannot write {}: {error}",
                self.out.display()
            ));
        }

        std::process::exit(0);
    }
}

/// `bench.txt` -> `bench_z14.5.png` in the same folder.
pub fn screenshot_path(out: &Path, zoom: f64) -> PathBuf {
    let stem = out.file_stem().unwrap_or_default().to_string_lossy();
    out.with_file_name(format!("{stem}_z{zoom}.png"))
}

/// One `z<zoom> avg .. p95 .. max ..` line per zoom step; `frame_ms` is in `path` order.
fn zoom_lines(frame_ms: &[f64], path: &[View], frames_per_zoom: usize) -> String {
    frame_ms
        .chunks(frames_per_zoom)
        .zip(path.iter().step_by(frames_per_zoom))
        .map(|(frames, view)| {
            let (avg, p95, max) = stats(&mut frames.to_vec());
            format!("z{} avg {avg:.2} p95 {p95:.2} max {max:.2}\n", view.zoom)
        })
        .collect()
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
        let path = bench_path(world_fraction(42.6977, 23.3219), FRAMES_PER_ZOOM);
        let zooms: Vec<f64> = path.iter().map(|view| view.zoom).collect();

        assert!(zooms.iter().all(|zoom| (zoom * 4.0).fract() == 0.0));

        for zoom in [13.0, 14.25, 14.5, 14.75, 18.0] {
            assert!(zooms.contains(&zoom), "{zoom} missing");
        }

        assert_eq!(zooms[0], 2.0);
        assert_eq!(zooms[zooms.len() - 1], 19.0);
        assert!(path.len() >= 69 * 20);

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
    fn zoom_lines_group_frames_by_step() {
        let path = bench_path((0.5, 0.5), FRAMES_PER_ZOOM);
        let mut frame_ms = vec![1.0; path.len()];
        frame_ms[FRAMES_PER_ZOOM] = 30.0;
        let text = zoom_lines(&frame_ms, &path, FRAMES_PER_ZOOM);
        let lines: Vec<&str> = text.lines().collect();

        assert_eq!(lines.len(), 69);
        assert_eq!(lines[0], "z2 avg 1.00 p95 1.00 max 1.00");
        assert_eq!(lines[1], "z2.25 avg 2.45 p95 30.00 max 30.00");
        assert!(lines[68].starts_with("z19 "));
    }

    #[test]
    fn screenshots_sit_next_to_the_output() {
        let path = screenshot_path(Path::new("out/bench.txt"), 14.5);

        assert_eq!(path, Path::new("out/bench_z14.5.png"));
    }
}
