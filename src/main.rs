mod bench;
mod budget;
#[cfg(debug_assertions)]
mod debug_ui;
#[cfg(debug_assertions)]
mod graph_overlay;
mod label_draw;
mod render;
#[cfg(debug_assertions)]
mod tile_overlay;

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

use macroquad::prelude::*;
use macroquad::rand::ChooseRandom;
use osm_walker::cell::NodeId;
use osm_walker::fetch::TileFetcher;
use osm_walker::graph::{StreetGraph, node_world};
use osm_walker::labels::{LabelCandidate, Placed, Placement};
use osm_walker::route;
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
    // The walkable streets of every loaded z14 tile, and cells waiting to be merged in.
    let mut graph = StreetGraph::default();
    let mut pending_cells = VecDeque::new();
    // Decoded tiles not yet taken in.
    let mut arrived = VecDeque::new();

    // The player spawns on a random node within this distance of the start, once every z14 cell
    // in reach has loaded (or failed).
    const SPAWN_RADIUS_M: f64 = 1000.0;
    let start = world_fraction(START_LAT, START_LON);
    // macroquad's default seed is fixed.
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    rand::srand(nanos as u64);
    // The cells to wait for before spawning; None once the player has spawned.
    let mut spawn_cells = Some(route::snap_cells(start, SPAWN_RADIUS_M));
    let mut player: Option<NodeId> = None;
    for &tile in spawn_cells.iter().flatten() {
        request_tile(&mut tiles, &fetcher, tile);
    }

    let mut view = View {
        center: start,
        zoom: START_ZOOM,
    };

    let mut last_mouse = mouse_position();
    let font = label_draw::LabelFont::load();
    let icons = label_draw::Icons::load();
    let painter = render::Painter::new();
    // Bench mode flies around the player, so it starts once he has spawned.
    let bench_out = std::env::var_os(bench::BENCH_ENV);
    let mut bench: Option<bench::Bench> = None;
    let attribution = measure_text(ATTRIBUTION, None, 16, 1.0);
    // Screenshots stay comparable without the FPS counter.
    let show_fps = smoke_screenshot.is_none() && bench_out.is_none();
    let fps_size = measure_text("FPS 000", None, 16, 1.0);
    let mut fps = FpsCounter::default();
    #[cfg(debug_assertions)]
    let mut debug_ui = show_fps.then(debug_ui::DebugUi::load);
    #[cfg(debug_assertions)]
    let force_overlay = bench_out.is_some() && std::env::var_os(bench::BENCH_OVERLAY_ENV).is_some();
    #[cfg(debug_assertions)]
    let mut overlay = (show_fps || force_overlay).then(graph_overlay::GraphOverlay::new);
    // Whether the current left-button drag started on the map, so it may pan.
    let mut dragging = false;
    // Where that press was, to tell a click (debug pathfind picking) from a drag.
    #[cfg(debug_assertions)]
    let mut press_at: Option<Vec2> = None;
    // Label collision for the zoom it was worked out at.
    let mut placement: Option<(f64, Placement)> = None;

    loop {
        // At the loop top, so the bench's first frame is a whole one.
        if bench.is_none()
            && let (Some(out), Some(node)) = (&bench_out, player)
        {
            bench = Some(bench::Bench::new(out.into(), node_world(node)));
        }
        if bench_out.is_some() && player.is_none() && started.elapsed() > bench::WARM_TIMEOUT {
            eprintln!(
                "bench: the player did not spawn within {:?}",
                bench::WARM_TIMEOUT
            );
            std::process::exit(1);
        }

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
            #[cfg(debug_assertions)]
            {
                press_at = dragging.then_some(mouse.into());
            }
        }
        // The click is taken before this frame pans, so it lands where the user saw it.
        #[cfg(debug_assertions)]
        let map_click = if is_mouse_button_released(MouseButton::Left) {
            press_at
                .take()
                .filter(|&press| debug_ui::is_click(press, mouse.into()))
                .map(|_| view.snapped(screen).screen_to_world(mouse_pixel, screen))
        } else {
            None
        };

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

        // Building and uploading a tile's areas costs up to a few ms in debug builds, and merging a
        // cell more: a burst of tiles spreads over frames, arrived tiles first.
        arrived.extend(fetcher.finished());
        let mut budget = budget::Budget::start(budget::FRAME_BUDGET);
        budget::drain(&mut arrived, &mut budget, |(tile, decoded)| {
            let state = match decoded {
                Ok((data, cell)) => {
                    pending_cells.extend(cell);
                    TileState::Ready(Box::new(ReadyTile::new(data)))
                }
                Err(error) => {
                    eprintln!("tile {tile:?} failed: {error}");
                    TileState::Failed
                }
            };

            tiles.insert(tile, state);
        });
        budget::drain(&mut pending_cells, &mut budget, |cell| {
            #[cfg(debug_assertions)]
            if let Some(overlay) = &mut overlay {
                overlay.cell_added(cell.tile);
            }
            graph.add_cell(cell);
        });

        if let Some(cells) = &spawn_cells
            && cells.iter().all(|&tile| {
                graph.has_cell(tile) || matches!(tiles.get(&tile), Some(TileState::Failed))
            })
        {
            spawn_cells = None;
            player = graph.nodes_within(start, SPAWN_RADIUS_M).choose().copied();
            match player {
                Some(node) => view.center = node_world(node),
                None => {
                    eprintln!("no street node within {SPAWN_RADIUS_M} m of the start");
                    if smoke_screenshot.is_some() || bench_out.is_some() {
                        std::process::exit(1);
                    }
                }
            }
        }

        // Drawn in whole-pixel steps, so panning never changes how lines and text rasterise.
        let draw_view = view.snapped(screen);
        let visible = draw_view.visible_tiles(screen);
        let mut all_ready = pending_cells.is_empty();
        let mut any_failed = false;
        let mut unprepared = false;

        // A pathfind run searches once the tiles it waits for are merged, then asks for more.
        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui {
            let fetch = ui.step_pathfind(&graph, |t| tile_overlay::cell_state(&tiles, &graph, t));
            for tile in fetch {
                tiles.insert(tile, TileState::Loading);
                fetcher.request(tile);
            }
        }

        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui
            && ui.take_load_visible()
        {
            let missing = tile_overlay::not_requested(&tiles, &draw_view, screen);
            for tile in missing.unwrap_or_default() {
                request_tile(&mut tiles, &fetcher, tile);
            }
        }

        for &tile in &visible {
            match request_tile(&mut tiles, &fetcher, tile) {
                TileState::Ready(ready) => unprepared |= !ready.is_prepared(draw_view.zoom),
                TileState::Loading => all_ready = false,
                TileState::Failed => any_failed = true,
            }
        }

        if unprepared {
            let visible_ready = tiles.iter_mut().filter_map(|(tile, state)| match state {
                TileState::Ready(ready) if visible.contains(tile) => Some((tile.z, ready.as_mut())),
                _ => None,
            });
            render::prepare(visible_ready, draw_view.zoom, &font);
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

        draw_map(&painter, &ready, draw_view.zoom, &font, &icons, &labels);

        // Under the graph overlay, which flushes macroquad's batch before drawing its own meshes.
        #[cfg(debug_assertions)]
        if debug_ui.as_ref().is_some_and(|ui| ui.show_tiles()) {
            tile_overlay::draw(&tiles, &graph, &draw_view, screen);
        }

        // The hover card to draw on top of the pathfind, with the filter it was picked with.
        #[cfg(debug_assertions)]
        let mut hover_card = None;
        #[cfg(debug_assertions)]
        if let Some(overlay) = &mut overlay {
            let wanted = force_overlay || debug_ui.as_ref().is_some_and(|ui| ui.show_graph());
            // Bench mode has no debug window, so it always draws every edge.
            let filter = debug_ui.as_ref().map(|ui| ui.filter()).unwrap_or_default();
            overlay.set_filter(filter);

            // Below z14 the visible tiles are not cells, and the graph would be a blur.
            if wanted && draw_view.zoom >= 14.0 {
                let cells: Vec<(TileId, TileTransform)> = visible
                    .iter()
                    .filter(|tile| ready_tile(tile).is_some())
                    .map(|&tile| (tile, TileTransform::new(tile, &draw_view, screen)))
                    .collect();
                all_ready &= overlay.draw(&graph, &cells, &mut budget);

                // Only with the debug window (so not in smoke or bench mode), off it and not panning.
                let panning = dragging && is_mouse_button_down(MouseButton::Left);
                if let Some(ui) = debug_ui.as_ref().filter(|_| !over_ui && !panning) {
                    let hover = osm_walker::hover::hit_test(
                        &graph,
                        &filter,
                        &draw_view,
                        screen,
                        mouse_pixel,
                    );
                    hover_card = hover.map(|hover| (hover, filter, ui.rect()));
                }
            }
        }

        // At every zoom, whatever page the debug window shows.
        #[cfg(debug_assertions)]
        if let Some(ui) = &mut debug_ui {
            ui.pick(map_click);
            let pathfind = ui.pathfind();
            let run = pathfind.run.as_ref();
            graph_overlay::draw_pathfind(
                &draw_view,
                &pathfind.points,
                run.map_or(&[None, None], |run| &run.snaps),
                run.and_then(|run| run.path.as_ref()),
            );
        }

        #[cfg(debug_assertions)]
        if let Some((hover, filter, rect)) = hover_card {
            graph_overlay::draw_hover(
                &graph,
                &filter,
                &hover,
                &draw_view,
                mouse.into(),
                &font,
                rect,
            );
        }

        // Above the whole map, under the FPS and attribution boxes.
        if let Some(node) = player {
            draw_player(draw_view.world_to_screen(node_world(node), screen));
        }
        draw_boxes(&boxes);

        #[cfg(debug_assertions)]
        if let Some(debug_ui) = &mut debug_ui {
            let counts = if debug_ui.wants_tile_counts() {
                tile_overlay::counts(&tiles, &graph, &draw_view, screen)
            } else {
                tile_overlay::TileCounts::default()
            };
            debug_ui.draw(&graph, draw_view.zoom, &counts);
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

            // The screenshot shows the player and the view centred on him.
            if all_ready && player.is_some() {
                get_screen_data().export_png(path);
                std::process::exit(0);
            }
        }

        if let Some(bench) = &mut bench {
            bench.frame_drawn(
                all_ready,
                any_failed,
                ready.len(),
                started,
                bench::WARM_TIMEOUT,
            );
        }

        next_frame().await;
    }
}

/// `tile`'s state, requesting it first if it was never seen.
fn request_tile<'a>(
    tiles: &'a mut HashMap<TileId, TileState>,
    fetcher: &TileFetcher,
    tile: TileId,
) -> &'a mut TileState {
    tiles.entry(tile).or_insert_with(|| {
        fetcher.request(tile);
        TileState::Loading
    })
}

/// Draws the map and `labels`.
fn draw_map(
    painter: &render::Painter,
    tiles: &[(&ReadyTile, TileTransform)],
    zoom: f64,
    font: &label_draw::LabelFont,
    icons: &label_draw::Icons,
    labels: &[(&LabelCandidate, Placed)],
) {
    clear_background(style::hex(style::BACKGROUND));

    painter.draw_tiles(tiles, zoom);
    label_draw::draw_labels(labels, font, icons);
}

/// The player marker at a screen pixel, the same size at every zoom.
fn draw_player(at: (f64, f64)) {
    let (x, y) = (at.0 as f32, at.1 as f32);
    draw_circle(x, y, 9.0, style::hex(style::PLAYER_RING));
    draw_circle(x, y, 8.0, WHITE);
    draw_circle(x, y, 6.0, style::hex(style::PLAYER));
}

/// White boxes with dark text that labels keep clear of.
fn draw_boxes(boxes: &[(Rect, String)]) {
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
