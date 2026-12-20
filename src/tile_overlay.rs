//! Debug builds only: colours every z14 tile (one street-graph cell each) by how far it got
//! towards pathfinding: in the graph, loading, failed, or on screen but never requested.

use std::collections::HashMap;

use macroquad::prelude::*;
use osm_walker::graph::StreetGraph;
use osm_walker::pathfind::CellState;
use osm_walker::{MAX_TILE_ZOOM, TileId, View, style, tile_point_to_world};

use crate::{TileState, state_of};

/// Above this many z14 tiles on screen, not-requested tiles are neither tinted nor loadable.
pub const MAX_ON_SCREEN: usize = 4096;
const FILL_ALPHA: f32 = 0.25;
const OUTLINE_ALPHA: f32 = 0.8;
/// Tiles smaller than this (pixels) get no outline, which would hide the fill.
const MIN_OUTLINE: f32 = 4.0;

/// What the Tiles page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TileCounts {
    /// Over every z14 tile ever requested.
    pub in_graph: usize,
    pub loading: usize,
    pub failed: usize,
    /// On screen only; `None` over `MAX_ON_SCREEN`.
    pub not_requested: Option<usize>,
    /// z14 tiles covering the screen.
    pub on_screen: usize,
}

fn on_screen(view: &View, screen: (f64, f64)) -> usize {
    let (xs, ys) = view.tile_range(MAX_TILE_ZOOM, screen);
    xs.count() * ys.count()
}

pub fn counts(
    tiles: &HashMap<TileId, TileState>,
    graph: &StreetGraph,
    view: &View,
    screen: (f64, f64),
) -> TileCounts {
    let mut counts = TileCounts {
        not_requested: not_requested(tiles, view, screen).map(|t| t.len()),
        on_screen: on_screen(view, screen),
        ..TileCounts::default()
    };
    for (&tile, state) in tiles.iter().filter(|(t, _)| t.z == MAX_TILE_ZOOM) {
        match state_of(graph, tile, state) {
            CellState::InGraph => counts.in_graph += 1,
            CellState::Loading => counts.loading += 1,
            CellState::Failed => counts.failed += 1,
            CellState::NotRequested => {}
        }
    }
    counts
}

/// The z14 tiles on screen that were never requested, or `None` when over `MAX_ON_SCREEN` are on screen.
pub fn not_requested(
    tiles: &HashMap<TileId, TileState>,
    view: &View,
    screen: (f64, f64),
) -> Option<Vec<TileId>> {
    if on_screen(view, screen) > MAX_ON_SCREEN {
        return None;
    }
    let (xs, ys) = view.tile_range(MAX_TILE_ZOOM, screen);
    let z = MAX_TILE_ZOOM;
    Some(
        ys.flat_map(|y| xs.clone().map(move |x| TileId { z, x, y }))
            .filter(|tile| !tiles.contains_key(tile))
            .collect(),
    )
}

/// Draws a translucent fill and an outline in its state's colour over each z14 tile on screen.
pub fn draw(
    tiles: &HashMap<TileId, TileState>,
    graph: &StreetGraph,
    view: &View,
    screen: (f64, f64),
) {
    let (xs, ys) = view.tile_range(MAX_TILE_ZOOM, screen);
    let size = (view.world_pixels() / 2f64.powi(MAX_TILE_ZOOM as i32)) as f32;
    let size = size.max(1.0);
    let draw_tile = |tile: TileId, state: CellState| {
        let (x, y) = view.world_to_screen(tile_point_to_world(tile, (0.0, 0.0)), screen);
        let (x, y) = (x as f32, y as f32);
        let color = style::hex(state.rgb());
        draw_rectangle(
            x,
            y,
            size,
            size,
            Color::new(color.r, color.g, color.b, FILL_ALPHA),
        );
        if size >= MIN_OUTLINE {
            let outline = Color::new(color.r, color.g, color.b, OUTLINE_ALPHA);
            draw_rectangle_lines(x, y, size, size, 1.0, outline);
        }
    };

    for (&tile, state) in tiles {
        if tile.z == MAX_TILE_ZOOM && xs.contains(&tile.x) && ys.contains(&tile.y) {
            draw_tile(tile, state_of(graph, tile, state));
        }
    }
    for tile in not_requested(tiles, view, screen).unwrap_or_default() {
        draw_tile(tile, CellState::NotRequested);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell_state;
    use osm_walker::world_fraction;

    const SCREEN: (f64, f64) = (800.0, 600.0);

    fn sofia(zoom: f64) -> View {
        View {
            center: world_fraction(42.6977, 23.3219),
            zoom,
        }
    }

    #[test]
    fn not_requested_skips_known_tiles_and_caps() {
        let view = sofia(14.5);
        let visible = view.visible_tiles(SCREEN);
        let mut tiles = HashMap::new();
        tiles.insert(visible[0], TileState::Loading);
        tiles.insert(visible[1], TileState::Failed);

        let missing = not_requested(&tiles, &view, SCREEN).unwrap();
        assert_eq!(missing.len(), visible.len() - 2);
        assert!(!missing.contains(&visible[0]) && !missing.contains(&visible[1]));

        assert_eq!(not_requested(&tiles, &sofia(2.0), SCREEN), None);
    }

    /// Exactly `MAX_ON_SCREEN` z14 tiles on screen still tint and load; a wider screen does not.
    #[test]
    fn the_cap_allows_exactly_max_on_screen() {
        // Centred on a z14 tile corner, at z14 a 63.5-tile-wide screen spans 64 columns.
        let view = View {
            center: (9253.0 / 16384.0, 6039.0 / 16384.0),
            zoom: 14.0,
        };
        let side = 63.5 * 256.0;
        let tiles = HashMap::new();

        let at_cap = counts(&tiles, &StreetGraph::default(), &view, (side, side));
        assert_eq!(at_cap.on_screen, MAX_ON_SCREEN);
        assert_eq!(at_cap.not_requested, Some(MAX_ON_SCREEN));

        let over = (side + 256.0, side);
        assert_eq!(not_requested(&tiles, &view, over), None);
        let over = counts(&tiles, &StreetGraph::default(), &view, over);
        assert!(over.on_screen > MAX_ON_SCREEN && over.not_requested.is_none());
    }

    #[test]
    fn counts_ignore_other_zooms_and_cap_not_requested() {
        let view = sofia(14.5);
        let visible = view.visible_tiles(SCREEN);
        let mut tiles = HashMap::new();
        tiles.insert(visible[0], TileState::Loading);
        tiles.insert(visible[1], TileState::Failed);
        // Off screen, still counted.
        tiles.insert(TileId { z: 14, x: 0, y: 0 }, TileState::Loading);
        tiles.insert(TileId { z: 13, x: 1, y: 1 }, TileState::Failed);
        let mut graph = StreetGraph::default();
        graph.add_cell(osm_walker::cell::Cell {
            places: Vec::new(),
            tile: visible[0],
            ways: Vec::new(),
        });

        let counts = counts(&tiles, &graph, &view, SCREEN);
        assert_eq!(
            counts,
            TileCounts {
                in_graph: 1,
                loading: 1,
                failed: 1,
                not_requested: Some(visible.len() - 2),
                on_screen: visible.len(),
            }
        );

        let state = |tile| cell_state(&tiles, &graph, tile);
        assert_eq!(state(visible[0]), CellState::InGraph);
        assert_eq!(state(visible[1]), CellState::Failed);
        assert_eq!(state(TileId { z: 14, x: 0, y: 0 }), CellState::Loading);
        assert_eq!(state(TileId { z: 14, x: 1, y: 1 }), CellState::NotRequested);

        let far = super::counts(&tiles, &graph, &sofia(2.0), SCREEN);
        assert_eq!(far.not_requested, None);
        assert!(far.on_screen > MAX_ON_SCREEN);
        assert_eq!((far.in_graph, far.loading, far.failed), (1, 1, 1));
    }
}
