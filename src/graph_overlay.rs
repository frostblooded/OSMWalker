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
use crate::label_draw::{LabelFont, Weight};
use crate::render::{GpuMesh, TileTransform, Uniforms};
use crate::ui::{self, BODY, CAPTION, PAD};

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
    let width = |text: &str, size, weight| font.measure(text, size, weight);
    let key_width = card
        .rows
        .iter()
        .map(|row| width(row.0, CAPTION, Weight::Regular))
        .fold(0.0, f32::max)
        + 8.0;
    let inner = card
        .rows
        .iter()
        .map(|row| key_width + width(&row.1, BODY, Weight::Regular))
        .chain(
            card.lines
                .iter()
                .map(|line| width(line, BODY, Weight::Regular)),
        )
        .chain([DOT_INDENT + width(&card.title, BODY, Weight::SemiBold)])
        .fold(0.0, f32::max);
    let separator = if card.lines.is_empty() { 0.0 } else { 9.0 };
    let size = vec2(
        inner + 2.0 * PAD,
        PAD + TITLE_HEIGHT
            + (card.rows.len() + card.lines.len()) as f32 * ROW_HEIGHT
            + separator
            + PAD,
    );
    let (x, y) = card_position(
        cursor.into(),
        size.into(),
        (screen.0 as f32, screen.1 as f32),
        Some((ui.x, ui.y, ui.w, ui.h)),
    );
    let text = |s: &str, x: f32, centre: f32, size: u16, weight: Weight, rgb: u32| {
        ui::text(
            font,
            s,
            x,
            ui::baseline(centre, size),
            size,
            weight,
            hex(rgb),
        );
    };

    ui::card(Rect::new(x, y, size.x, size.y));
    let (left, mut row_y) = (x + PAD, y + PAD);
    // The level (or incomplete) colour as a status dot before the title.
    ui::status_dot(vec2(left + 4.0, row_y + 10.0), card.header_rgb);
    text(
        &card.title,
        left + DOT_INDENT,
        row_y + 10.0,
        BODY,
        Weight::SemiBold,
        style::TEXT,
    );
    row_y += TITLE_HEIGHT;
    for (key, value, rgb) in &card.rows {
        let centre = row_y + ROW_HEIGHT / 2.0;
        text(
            key,
            left,
            centre,
            CAPTION,
            Weight::Regular,
            style::TEXT_SUBTLE,
        );
        let rgb = rgb.unwrap_or(style::TEXT_MUTED);
        text(value, left + key_width, centre, BODY, Weight::Regular, rgb);
        row_y += ROW_HEIGHT;
    }
    if !card.lines.is_empty() {
        ui::divider(left, row_y + 4.0, size.x - 2.0 * PAD);
        row_y += separator;
    }
    for line in &card.lines {
        text(
            line,
            left,
            row_y + ROW_HEIGHT / 2.0,
            BODY,
            Weight::Regular,
            style::TEXT_MUTED,
        );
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
