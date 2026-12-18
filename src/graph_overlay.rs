//! Debug builds only: draws the street graph's edges and nodes over the map, one cached GPU
//! mesh per cell. Meshes hold tile fractions plus pixel offsets, so they never rebuild on zoom.

use std::collections::HashMap;

use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, BufferLayout, Equation, PassAction, Pipeline,
    PipelineParams, ShaderMeta, ShaderSource, UniformBlockLayout, UniformDesc, UniformType,
    UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;
use osm_walker::graph::{StreetGraph, node_world};
use osm_walker::hover::{Hover, card, card_position};
use osm_walker::mesh::{
    GraphFilter, JUNCTION_RADIUS, NODE_RADIUS, OVERLAY_HALF_WIDTH, build_graph_overlay,
};
use osm_walker::route::{Path, Snap, Stop};
use osm_walker::style::{self, hex};
use osm_walker::{TileId, View};

use crate::budget::Budget;
use crate::label_draw::{LabelFont, text_width};
use crate::render::{GpuMesh, TileTransform, Uniforms};

const VERTEX_SHADER: &str = r#"#version 100
attribute vec2 position;
attribute vec2 offset;
attribute vec4 color0;

uniform vec2 origin;
uniform float scale;
uniform vec2 screen;

varying lowp vec4 color;

void main() {
    vec2 at = origin + position * scale + offset;
    gl_Position = vec4(at.x / screen.x * 2.0 - 1.0, 1.0 - at.y / screen.y * 2.0, 0.0, 1.0);
    color = color0 / 255.0;
}"#;

const FRAGMENT_SHADER: &str = r#"#version 100
varying lowp vec4 color;

void main() {
    gl_FragColor = color;
}"#;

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
        let context = unsafe { get_internal_gl() }.quad_context;
        let shader = context
            .new_shader(
                ShaderSource::Glsl {
                    vertex: VERTEX_SHADER,
                    fragment: FRAGMENT_SHADER,
                },
                ShaderMeta {
                    images: Vec::new(),
                    uniforms: UniformBlockLayout {
                        uniforms: vec![
                            UniformDesc::new("origin", UniformType::Float2),
                            UniformDesc::new("scale", UniformType::Float1),
                            UniformDesc::new("screen", UniformType::Float2),
                        ],
                    },
                },
            )
            .expect("graph overlay shader");
        let pipeline = context.new_pipeline(
            &[BufferLayout::default()],
            &[
                VertexAttribute::new("position", VertexFormat::Float2),
                VertexAttribute::new("offset", VertexFormat::Float2),
                VertexAttribute::new("color0", VertexFormat::Byte4),
            ],
            shader,
            PipelineParams {
                color_blend: Some(BlendState::new(
                    Equation::Add,
                    BlendFactor::Value(BlendValue::SourceAlpha),
                    BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                )),
                ..Default::default()
            },
        );

        GraphOverlay {
            pipeline,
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

        let mut gl = unsafe { get_internal_gl() };
        // Whatever macroquad batched so far (labels) goes first.
        gl.flush();
        let context = gl.quad_context;
        context.begin_default_pass(PassAction::Nothing);
        context.apply_pipeline(&self.pipeline);
        let screen = [screen_width(), screen_height()];

        for (tile, transform) in cells {
            let Some((Some(mesh), _)) = self.meshes.get(tile) else {
                continue;
            };

            context.apply_bindings(&mesh.bindings);
            context.apply_uniforms(UniformsSource::table(&Uniforms {
                origin: transform.origin.into(),
                scale: transform.scale,
                screen,
            }));
            context.draw(0, mesh.part_len(0), 1);
        }

        context.end_render_pass();
        all_drawn
    }
}

/// Hover highlight colour.
const AMBER: u32 = 0xffb000;
const CARD_PAD: f32 = 6.0;
const HEADER_HEIGHT: f32 = 20.0;
const ROW_HEIGHT: f32 = 16.0;
/// Title and values, and the smaller keys.
const TEXT_SIZE: u16 = 13;
const KEY_SIZE: u16 = 11;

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
    let pixel = |n| {
        let (x, y) = view.world_to_screen(node_world(n), screen);
        vec2(x as f32, y as f32)
    };

    match *hover {
        Hover::Edge(a, b) => {
            let level = graph.edge(a, b).map_or(0, |e| e.1);
            let color = [
                style::GRAPH_TUNNEL,
                style::GRAPH_GROUND,
                style::GRAPH_BRIDGE,
            ][(level.signum() + 1) as usize];
            let (a, b) = (pixel(a), pixel(b));
            draw_line(a.x, a.y, b.x, b.y, 5.0, hex(AMBER));
            draw_line(a.x, a.y, b.x, b.y, OVERLAY_HALF_WIDTH * 2.0, hex(color));
        }
        Hover::Node(n) => {
            let radius = if graph.links(n).count() >= 3 {
                JUNCTION_RADIUS
            } else {
                NODE_RADIUS
            };
            let at = pixel(n);
            draw_circle_lines(at.x, at.y, radius + 2.0, 2.0, hex(AMBER));
        }
    }

    let card = card(graph, filter, hover);
    let width = |text: &str, size| text_width(text, font, size);
    let key_width = card
        .rows
        .iter()
        .map(|row| width(row.0, KEY_SIZE))
        .fold(0.0, f32::max)
        + 8.0;
    let inner = card
        .rows
        .iter()
        .map(|row| key_width + width(&row.1, TEXT_SIZE))
        .chain(card.lines.iter().map(|line| width(line, TEXT_SIZE)))
        .chain([width(&card.title, TEXT_SIZE)])
        .fold(0.0, f32::max);
    let separator = if card.lines.is_empty() { 0.0 } else { 6.0 };
    let size = vec2(
        inner + 2.0 * CARD_PAD,
        HEADER_HEIGHT
            + CARD_PAD
            + (card.rows.len() + card.lines.len()) as f32 * ROW_HEIGHT
            + separator
            + CARD_PAD,
    );
    let (x, y) = card_position(
        cursor.into(),
        size.into(),
        (screen.0 as f32, screen.1 as f32),
        Some((ui.x, ui.y, ui.w, ui.h)),
    );
    let text = |s: &str, x: f32, y: f32, size: u16, color: Color| {
        draw_text_ex(
            s,
            x,
            y,
            TextParams {
                font: Some(font.for_text(s)),
                font_size: size,
                color,
                ..Default::default()
            },
        );
    };

    draw_rectangle(x, y, size.x, size.y, WHITE);
    draw_rectangle(x, y, size.x, HEADER_HEIGHT, hex(card.header_rgb));
    draw_rectangle_lines(x, y, size.x, size.y, 1.0, GRAY);
    text(&card.title, x + CARD_PAD, y + 14.0, TEXT_SIZE, WHITE);

    // Baseline of the first row.
    let mut line_y = y + HEADER_HEIGHT + CARD_PAD + 11.0;
    for (key, value, rgb) in &card.rows {
        text(key, x + CARD_PAD, line_y, KEY_SIZE, GRAY);
        let color = rgb.map_or(DARKGRAY, hex);
        text(value, x + CARD_PAD + key_width, line_y, TEXT_SIZE, color);
        line_y += ROW_HEIGHT;
    }
    if !card.lines.is_empty() {
        let rule = line_y - 11.0 + separator / 2.0;
        draw_line(
            x + CARD_PAD,
            rule,
            x + size.x - CARD_PAD,
            rule,
            1.0,
            LIGHTGRAY,
        );
        line_y += separator;
    }
    for line in &card.lines {
        text(line, x + CARD_PAD, line_y, TEXT_SIZE, DARKGRAY);
        line_y += ROW_HEIGHT;
    }
}

/// Whether segment `a`-`b`'s bounding box, grown by `pad`, touches the screen.
pub fn segment_on_screen(a: Vec2, b: Vec2, screen: Vec2, pad: f32) -> bool {
    a.x.max(b.x) >= -pad
        && a.y.max(b.y) >= -pad
        && a.x.min(b.x) <= screen.x + pad
        && a.y.min(b.y) <= screen.y + pad
}

/// The debug pathfind: `path` (dark when it arrived, orange when partial), then for start and end
/// a dot on each snap with a thin line from the point it snapped from (`snaps`), and a ring on
/// each clicked point (`points`, which may have moved since).
pub fn draw_pathfind(
    view: &View,
    points: &[Option<(f64, f64)>; 2],
    snaps: &[Option<((f64, f64), Snap)>; 2],
    path: Option<&Path>,
) {
    let size = vec2(screen_width(), screen_height());
    let pixel = |world| {
        let (x, y) = view.world_to_screen(world, (size.x as f64, size.y as f64));
        vec2(x as f32, y as f32)
    };

    if let Some(path) = path {
        let rgb = if path.stop == Stop::Arrived {
            style::PATH_ROUTE
        } else {
            style::PATH_PARTIAL
        };
        let pixels: Vec<Vec2> = path.points.iter().map(|&p| pixel(p)).collect();
        for w in pixels.windows(2) {
            if segment_on_screen(w[0], w[1], size, 4.0) {
                draw_line(w[0].x, w[0].y, w[1].x, w[1].y, 4.0, hex(rgb));
            }
        }
    }

    let colours = [style::PATH_START, style::PATH_END];
    for (snap, rgb) in snaps.iter().zip(colours) {
        if let Some((from, snap)) = snap {
            let (from, on) = (pixel(*from), pixel(snap.at));
            draw_line(from.x, from.y, on.x, on.y, 1.0, hex(rgb));
            draw_circle(on.x, on.y, 4.0, hex(rgb));
        }
    }
    for (point, rgb) in points.iter().zip(colours) {
        if let Some(point) = point {
            let at = pixel(*point);
            draw_circle_lines(at.x, at.y, 6.0, 2.0, hex(rgb));
        }
    }
}
