mod bench;
#[cfg(debug_assertions)]
mod debug_ui;
mod label_draw;
mod render;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use macroquad::prelude::*;
use osm_walker::fetch::TileFetcher;
use osm_walker::labels::{LabelCandidate, Placed, Placement};
use osm_walker::style;
use osm_walker::{TILE_SIZE, TileId, View, world_fraction};
use render::{ReadyTile, TileTransform};

/// Sofia centre.
const START_LAT: f64 = 42.6977;
const START_LON: f64 = 23.3219;
const START_ZOOM: f64 = 15.0;
const MIN_ZOOM: f64 = 2.0;
const MAX_ZOOM: f64 = 19.0;
const ZOOM_STEP: f64 = 0.25;
const CACHE_DIR: &str = "cache/tiles";
const ATTRIBUTION: &str = "(c) OpenFreeMap (c) OpenMapTiles (c) OpenStreetMap contributors";

/// Smoke mode: set to a PNG path, the app saves a screenshot there once every
/// visible tile has loaded, then exits (code 1 on a failed tile or timeout).
const SMOKE_ENV: &str = "OSM_WALKER_SMOKE_SCREENSHOT";
const SMOKE_TIMEOUT: Duration = Duration::from_secs(60);

enum TileState {
    Loading,
    Ready(Box<ReadyTile>),
    Failed,
}

fn window_conf() -> Conf {
    Conf {
        window_title: "OSM Walker".to_string(),
        window_width: 800,
        window_height: 600,
        sample_count: 4,
        platform: miniquad::conf::Platform {
            // Bench mode times the drawing, not the display's refresh rate.
            swap_interval: std::env::var_os(bench::BENCH_ENV).map(|_| 0),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let fetcher = TileFetcher::start(PathBuf::from(CACHE_DIR));
    let smoke_screenshot = std::env::var(SMOKE_ENV).ok();
    let started = Instant::now();

    // shortcut: tiles are kept forever once loaded; evict far-away ones if memory grows on long sessions.
    let mut tiles: HashMap<TileId, TileState> = HashMap::new();

    let mut view = View {
        center: world_fraction(START_LAT, START_LON),
        zoom: START_ZOOM,
    };

    let mut last_mouse = mouse_position();
    let font = label_draw::load_font();
    let icons = label_draw::Icons::load();
    let painter = render::Painter::new();
    let mut bench = std::env::var_os(bench::BENCH_ENV)
        .map(|out| bench::Bench::new(out.into(), world_fraction(START_LAT, START_LON)));
    let attribution = measure_text(ATTRIBUTION, None, 16, 1.0);
    // Screenshots stay comparable without the FPS counter.
    let show_fps = smoke_screenshot.is_none() && bench.is_none();
    let fps_size = measure_text("FPS 000", None, 16, 1.0);
    let mut fps = FpsCounter::default();
    #[cfg(debug_assertions)]
    let mut debug_ui = show_fps.then(debug_ui::DebugUi::default);
    // Whether the current left-button drag started on the map, so it may pan.
    let mut dragging = false;
    // Label collision for the zoom it was worked out at.
    let mut placement: Option<(f64, Placement)> = None;

    loop {
        if let Some(bench) = &mut bench {
            view = bench.frame_started();
        }

        let screen = (screen_width() as f64, screen_height() as f64);
        let mouse = mouse_position();
        let mouse_pixel = (mouse.0 as f64, mouse.1 as f64);

        #[cfg(debug_assertions)]
        let over_ui = debug_ui
            .as_ref()
            .is_some_and(|ui| ui.is_mouse_over(mouse.into()));
        #[cfg(not(debug_assertions))]
        let over_ui = false;

        if is_mouse_button_pressed(MouseButton::Left) {
            dragging = !over_ui;
        }

        if dragging && is_mouse_button_down(MouseButton::Left) {
            let scale = view.world_pixels();
            view.center.0 -= (mouse.0 - last_mouse.0) as f64 / scale;
            view.center.1 -= (mouse.1 - last_mouse.1) as f64 / scale;
        }

        last_mouse = mouse;
        let wheel = mouse_wheel().1;

        if wheel != 0.0 && !over_ui {
            let new_zoom = view.zoom + ZOOM_STEP * wheel.signum() as f64;
            let new_zoom = new_zoom.clamp(MIN_ZOOM, MAX_ZOOM);
            view.zoom_at(new_zoom, mouse_pixel, screen);
        }

        for (tile, decoded) in fetcher.finished() {
            let state = match decoded {
                Ok(data) => TileState::Ready(Box::new(ReadyTile::new(data))),
                Err(error) => {
                    eprintln!("tile {tile:?} failed: {error}");
                    TileState::Failed
                }
            };

            tiles.insert(tile, state);
        }

        // Drawn in whole-pixel steps, so panning never changes how lines and text rasterise.
        let draw_view = view.snapped(screen);
        let visible = draw_view.visible_tiles(screen);
        let mut all_ready = true;
        let mut any_failed = false;

        for &tile in &visible {
            let state = tiles.entry(tile).or_insert_with(|| {
                fetcher.request(tile);
                TileState::Loading
            });

            match state {
                TileState::Ready(ready) => ready.prepare(tile.z, draw_view.zoom, &font),
                TileState::Loading => all_ready = false,
                TileState::Failed => any_failed = true,
            }
        }

        if !matches!(&placement, Some((zoom, _)) if *zoom == draw_view.zoom) {
            let reference = visible[0];
            let scale = TILE_SIZE * 2f64.powf(draw_view.zoom - reference.z as f64);
            placement = Some((draw_view.zoom, Placement::new(reference, scale as f32)));
        }

        let Some((_, placement)) = &mut placement else {
            unreachable!("set above");
        };
        let ready_tile = |tile: &TileId| match tiles.get(tile) {
            Some(TileState::Ready(ready)) => Some(ready.as_ref()),
            _ => None,
        };
        // Same frame as drawing, so smoke screenshots include every label.
        placement.add(
            visible
                .iter()
                .filter_map(|&tile| Some((tile, ready_tile(&tile)?.labels.as_slice()))),
        );

        let ready: Vec<(&ReadyTile, TileTransform)> = visible
            .iter()
            .filter_map(|&tile| {
                Some((
                    ready_tile(&tile)?,
                    TileTransform::new(tile, &draw_view, screen),
                ))
            })
            .collect();

        let mut boxes = vec![(
            Rect::new(
                0.0,
                screen.1 as f32 - attribution.height - 8.0,
                attribution.width + 12.0,
                attribution.height + 8.0,
            ),
            ATTRIBUTION.to_string(),
        )];

        if show_fps {
            let rect = Rect::new(0.0, 0.0, fps_size.width + 12.0, fps_size.height + 8.0);
            boxes.push((rect, format!("FPS {}", fps.tick(get_time()))));
        }

        let offset = TileTransform::new(placement.reference(), &draw_view, screen).origin;
        let screen_rect = Rect::new(0.0, 0.0, screen.0 as f32, screen.1 as f32);
        #[allow(unused_mut)]
        let mut blocked: Vec<Rect> = boxes.iter().map(|(rect, _)| *rect).collect();
        #[cfg(debug_assertions)]
        if debug_ui.is_some() {
            blocked.push(debug_ui::button_rect(screen.0 as f32));
        }
        let labels: Vec<(&LabelCandidate, Placed)> = placement
            .visible(offset, screen_rect, &blocked)
            .into_iter()
            .filter_map(|placed| {
                let (tile, index) = placed.source();
                Some((ready_tile(&tile)?.labels.get(index)?, placed))
            })
            .collect();

        draw_map(
            &painter,
            &ready,
            draw_view.zoom,
            &font,
            &icons,
            &labels,
            &boxes,
        );

        #[cfg(debug_assertions)]
        if let Some(debug_ui) = &mut debug_ui {
            debug_ui.draw();
        }

        if let Some(path) = &smoke_screenshot {
            if any_failed {
                eprintln!("smoke: a visible tile failed to load");
                std::process::exit(1);
            }

            if started.elapsed() > SMOKE_TIMEOUT {
                eprintln!("smoke: tiles did not load within {SMOKE_TIMEOUT:?}");
                std::process::exit(1);
            }

            if all_ready {
                get_screen_data().export_png(path);
                std::process::exit(0);
            }
        }

        if let Some(bench) = &mut bench {
            bench.frame_drawn(all_ready, any_failed, ready.len(), started, SMOKE_TIMEOUT);
        }

        next_frame().await;
    }
}

/// Draws the map and `labels`, then `boxes`: white boxes with dark text that labels keep clear of.
fn draw_map(
    painter: &render::Painter,
    tiles: &[(&ReadyTile, TileTransform)],
    zoom: f64,
    font: &Font,
    icons: &label_draw::Icons,
    labels: &[(&LabelCandidate, Placed)],
    boxes: &[(Rect, String)],
) {
    clear_background(style::hex(style::BACKGROUND));

    painter.draw_tiles(tiles, zoom);
    label_draw::draw_labels(labels, font, icons);

    for (rect, text) in boxes {
        draw_rectangle(rect.x, rect.y, rect.w, rect.h, WHITE);
        draw_text(text, rect.x + 6.0, rect.bottom() - 6.0, 16.0, DARKGRAY);
    }
}

/// Frames per second, averaged over half a second so the number stays readable.
#[derive(Default)]
struct FpsCounter {
    frames: u32,
    since: f64,
    shown: u32,
}

impl FpsCounter {
    fn tick(&mut self, now: f64) -> u32 {
        self.frames += 1;
        let elapsed = now - self.since;

        if elapsed >= 0.5 {
            self.shown = (self.frames as f64 / elapsed).round() as u32;
            self.frames = 0;
            self.since = now;
        }

        self.shown
    }
}

#[cfg(test)]
mod tests {
    use super::FpsCounter;

    #[test]
    fn fps_counter_averages_over_half_a_second() {
        let mut fps = FpsCounter::default();
        let shown: Vec<u32> = (1..=30)
            .map(|frame| fps.tick(frame as f64 / 60.0))
            .collect();

        assert_eq!(shown[28], 0);
        assert_eq!(shown[29], 60);
    }
}
