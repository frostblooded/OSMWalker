//! Debug builds only: draws the street graph's edges and nodes over the map, one cached GPU
//! mesh per cell. Meshes hold tile fractions plus pixel offsets, so they never rebuild on zoom.

use std::collections::HashMap;

use macroquad::miniquad::Pipeline;
use macroquad::prelude::*;
use osm_walker::graph::{StreetGraph, node_world};
use osm_walker::hover::{Hover, card, card_position};
use osm_walker::mesh::{GraphFilter, OVERLAY_HALF_WIDTH, build_graph_overlay, node_radius};
use osm_walker::route::{Path, Snap, Stop};
use osm_walker::style::{self, hex};
use osm_walker::{TileId, View};

use crate::budget::Budget;
use crate::label_draw::{LabelFont, Weight};
use crate::render::{GpuMesh, TileTransform, mesh_pass, pipeline};
use crate::ui::{self, BODY, CAPTION, PAD};

pub struct GraphOverlay {
    pipeline: Pipeline,
    /// Cell -> its mesh (`None` when the cell has nothing to draw) and whether it is stale.
    /// Stale meshes stay drawn until rebuilt, so a neighbour loading never blanks a cell.
    meshes: HashMap<TileId, (Option<GpuMesh>, bool)>,
    /// Which edges the meshes show.
    filter: GraphFilter,
}

impl GraphOverlay {
    pub fn new() -> Self {
        GraphOverlay {
            pipeline: pipeline(true),
            meshes: HashMap::new(),
            filter: GraphFilter::default(),
        }
    }

    /// A cell was added: its mesh and its neighbours' (links and completeness changed) are stale.
    pub fn cell_added(&mut self, tile: TileId) {
        for dx in -1..=1 {
            for dy in -1..=1 {
                let next = TileId {
                    x: tile.x.wrapping_add_signed(dx),
                    y: tile.y.wrapping_add_signed(dy),
                    ..tile
                };
                if let Some((_, stale)) = self.meshes.get_mut(&next) {
                    *stale = true;
                }
            }
        }
    }

    /// A changed filter marks every mesh stale; they rebuild over the next frames like any stale mesh.
    pub fn set_filter(&mut self, filter: GraphFilter) {
        if filter != self.filter {
            self.filter = filter;
            for (_, stale) in self.meshes.values_mut() {
                *stale = true;
            }
        }
    }

    /// Draws the graph of `cells`, first building missing or stale meshes while `budget` allows.
    /// True when every cell was drawn up to date.
    pub fn draw(
        &mut self,
        graph: &StreetGraph,
        cells: &[(TileId, TileTransform)],
        budget: &mut Budget,
    ) -> bool {
        let mut all_drawn = true;

        for (tile, _) in cells {
            if matches!(self.meshes.get(tile), Some((_, false))) {
                continue;
            }

            if !budget.try_spend() {
                all_drawn = false;
                continue;
            }

            let (vertices, indices) = build_graph_overlay(graph, *tile, &self.filter);
            let starts = vec![0, indices.len() as i32];
            let mesh = GpuMesh::from_buffers(&vertices, &indices, starts);
            self.meshes.insert(*tile, (mesh, false));
        }

        mesh_pass(&self.pipeline, |draw| {
            for (tile, at) in cells {
                if let Some((mesh, _)) = self.meshes.get(tile) {
                    draw(mesh, 0, at.origin, at.scale);
                }
            }
        });
        all_drawn
    }
}

/// Hover highlight colour.
const AMBER: u32 = 0xffb000;
const TITLE_HEIGHT: f32 = 24.0;
const ROW_HEIGHT: f32 = 18.0;
/// Room for the status dot before the title.
const DOT_INDENT: f32 = 16.0;

/// Highlights `hover` on the overlay drawn with `view` and shows its card by the cursor, clear
/// of `ui` (drawn later, on top).
pub fn draw_hover(
    graph: &StreetGraph,
    filter: &GraphFilter,
    hover: &Hover,
    view: &View,
    cursor: Vec2,
    font: &LabelFont,
    ui: Rect,
) {
    let screen = (screen_width() as f64, screen_height() as f64);
    let pixel = |n| view.pixel(node_world(n), screen);

    match *hover {
        Hover::Edge(a, b) => {
            let level = graph.edge(a, b).map_or(0, |e| e.1);
            let (a, b, color) = (pixel(a), pixel(b), hex(style::level_rgb(level)));
            draw_line(a.x, a.y, b.x, b.y, 5.0, hex(AMBER));
            draw_line(a.x, a.y, b.x, b.y, OVERLAY_HALF_WIDTH * 2.0, color);
        }
        Hover::Node(n) => {
            let (at, radius) = (pixel(n), node_radius(graph.links(n).count()));
            draw_circle_lines(at.x, at.y, radius + 2.0, 2.0, hex(AMBER));
        }
    }

    let card = card(graph, filter, hover);
    let width = |text: &str, size| font.measure(text, size, Weight::Regular);
    let keys = card.rows.iter().map(|row| width(row.0, CAPTION));
    let key_width = keys.fold(0.0, f32::max) + 8.0;
    let values = card.rows.iter().map(|row| key_width + width(&row.1, BODY));
    let lines = card.lines.iter().map(|line| width(line, BODY));
    let title = DOT_INDENT + font.measure(&card.title, BODY, Weight::SemiBold);
    let inner = values.chain(lines).fold(title, f32::max);
    let separator = if card.lines.is_empty() { 0.0 } else { 9.0 };
    let rows_h = (card.rows.len() + card.lines.len()) as f32 * ROW_HEIGHT;
    let height = PAD + TITLE_HEIGHT + rows_h + separator + PAD;
    let size = vec2(inner + 2.0 * PAD, height);
    let (x, y) = card_position(
        cursor.into(),
        size.into(),
        (screen.0 as f32, screen.1 as f32),
        Some((ui.x, ui.y, ui.w, ui.h)),
    );

    ui::card(Rect::new(x, y, size.x, size.y));
    let (left, mut row_y) = (x + PAD, y + PAD);
    // The level (or incomplete) colour as a status dot before the title.
    ui::status_dot(vec2(left + 4.0, row_y + 10.0), card.header_rgb);
    let (title_x, title) = (left + DOT_INDENT, ui::strong(style::TEXT));
    ui::text(font, &card.title, title_x, row_y + 10.0, title);
    row_y += TITLE_HEIGHT;
    for (key, value, rgb) in &card.rows {
        let centre = row_y + ROW_HEIGHT / 2.0;
        ui::text(font, key, left, centre, ui::caption(style::TEXT_SUBTLE));
        let look = ui::body(rgb.unwrap_or(style::TEXT_MUTED));
        ui::text(font, value, left + key_width, centre, look);
        row_y += ROW_HEIGHT;
    }
    if !card.lines.is_empty() {
        ui::divider(left, row_y + 4.0, size.x - 2.0 * PAD);
        row_y += separator;
    }
    for line in &card.lines {
        let centre = row_y + ROW_HEIGHT / 2.0;
        ui::text(font, line, left, centre, ui::body(style::TEXT_MUTED));
        row_y += ROW_HEIGHT;
    }
}

/// The debug pathfind: `path` (teal when it arrived, orange when partial), then for start and end
/// a dot on each snap with a thin line from the point it snapped from (`snaps`), and a ringed dot
/// on each clicked point (`points`, which may have moved since).
pub fn draw_pathfind(
    view: &View,
    points: &[Option<(f64, f64)>; 2],
    snaps: &[Option<((f64, f64), Snap)>; 2],
    path: Option<&Path>,
) {
    let size = vec2(screen_width(), screen_height());
    let pixel = |world| view.pixel(world, (size.x as f64, size.y as f64));

    if let Some(path) = path {
        let partial = path.stop != Stop::Arrived;
        let rgb = if partial {
            style::PATH_PARTIAL
        } else {
            style::PATH_ROUTE
        };
        let pixels: Vec<Vec2> = path.points.iter().map(|&p| pixel(p)).collect();
        crate::route_line(&pixels, size, 7.0, 4.0, hex(rgb));
    }

    let colours = [style::PATH_START, style::PATH_END];
    let white = hex(style::SURFACE);
    for (snap, rgb) in snaps.iter().zip(colours) {
        if let Some((from, snap)) = snap {
            let (from, on) = (pixel(*from), pixel(snap.at));
            draw_line(from.x, from.y, on.x, on.y, 1.0, hex(rgb));
            draw_circle(on.x, on.y, 4.0, white);
            draw_circle(on.x, on.y, 3.0, hex(rgb));
        }
    }
    for (point, rgb) in points.iter().zip(colours) {
        if let Some(point) = point {
            let at = pixel(*point);
            draw_circle(at.x, at.y, 7.0, hex(rgb));
            draw_circle(at.x, at.y, 4.0, white);
        }
    }
}
