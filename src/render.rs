//! Turns decoded tiles into GPU meshes and draws areas, waterways and roads.
//!
//! Tile geometry is uploaded once (lines again when the zoom changes) and drawn with a small
//! shader that places it on screen, so a frame costs a few draw calls per tile instead of
//! re-sending every vertex through macroquad's batcher.

use macroquad::miniquad::{
    Bindings, BufferId, BufferLayout, BufferSource, BufferType, BufferUsage, PassAction, Pipeline,
    PipelineParams, ShaderMeta, ShaderSource, UniformBlockLayout, UniformDesc, UniformType,
    UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation};
use macroquad::prelude::*;
use osm_walker::labels::{self, LabelCandidate};
use osm_walker::mesh::{
    BRIDGE, GROUND, LineMesh, TUNNEL, WATER_PART, build_areas, build_lines, join, rail_part,
    road_part,
};
use osm_walker::style::RAIL;
use osm_walker::{DecodedTile, TILE_SIZE, TileId, View, tile_point_to_world};

use crate::label_draw::text_width;

pub struct ReadyTile {
    pub data: DecodedTile,
    /// Areas in tile fractions, in three parts: landcover/landuse/park, water, buildings.
    fills: Option<GpuMesh>,
    /// Lines in pixels from the tile corner at `zoom`, in `LINE_PARTS` parts.
    lines: Option<GpuMesh>,
    /// Label candidates at `zoom`.
    pub labels: Vec<LabelCandidate>,
    zoom: Option<f64>,
}

impl ReadyTile {
    pub fn new(data: DecodedTile) -> Self {
        let fills = [
            build_areas(&data, &["landcover", "landuse", "park"]),
            build_areas(&data, &["water"]),
            build_areas(&data, &["building"]),
        ];

        ReadyTile {
            fills: GpuMesh::upload(&fills),
            data,
            lines: None,
            labels: Vec::new(),
            zoom: None,
        }
    }

    /// Builds the line geometry and label candidates for `zoom` unless they are already built for it.
    // shortcut: tiles are never evicted, so each keeps one zoom's caches; free them with the tile if eviction comes.
    pub fn prepare(&mut self, tile_z: u8, zoom: f64, font: &Font) {
        if self.zoom == Some(zoom) {
            return;
        }

        let scale = (TILE_SIZE * 2f64.powf(zoom - tile_z as f64)) as f32;
        self.lines = GpuMesh::upload(&build_lines(&self.data, zoom, scale));
        self.labels = labels::collect(&self.data, scale, zoom, &|text, size| {
            text_width(text, font, size)
        });
        self.zoom = Some(zoom);
    }
}

/// Maps tile fractions of one tile to screen pixels.
#[derive(Clone, Copy)]
pub struct TileTransform {
    pub origin: Vec2,
    pub scale: f32,
}

impl TileTransform {
    pub fn new(tile: TileId, view: &View, screen: (f64, f64)) -> Self {
        let corner = view.world_to_screen(tile_point_to_world(tile, (0.0, 0.0)), screen);
        let scale = TILE_SIZE * 2f64.powf(view.zoom - tile.z as f64);

        TileTransform {
            origin: vec2(corner.0 as f32, corner.1 as f32),
            scale: scale as f32,
        }
    }
}

/// Meshes joined into one vertex and one index buffer on the GPU, drawn part by part.
struct GpuMesh {
    bindings: Bindings,
    /// Where each part's indices start; the last entry is the total.
    starts: Vec<i32>,
}

impl GpuMesh {
    /// `None` when there is nothing to draw.
    fn upload(parts: &[LineMesh]) -> Option<GpuMesh> {
        let (vertices, indices, starts) = join(parts);

        if indices.is_empty() {
            return None;
        }

        let context = unsafe { get_internal_gl() }.quad_context;
        let vertex_buffer = context.new_buffer(
            BufferType::VertexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&vertices),
        );
        let index_buffer = context.new_buffer(
            BufferType::IndexBuffer,
            BufferUsage::Immutable,
            BufferSource::slice(&indices),
        );

        Some(GpuMesh {
            bindings: Bindings {
                vertex_buffers: vec![vertex_buffer],
                index_buffer,
                images: Vec::new(),
            },
            starts,
        })
    }

    fn part_len(&self, part: usize) -> i32 {
        self.starts[part + 1] - self.starts[part]
    }
}

impl Drop for GpuMesh {
    fn drop(&mut self) {
        let context = unsafe { get_internal_gl() }.quad_context;
        let buffers: [BufferId; 2] = [self.bindings.vertex_buffers[0], self.bindings.index_buffer];

        for buffer in buffers {
            context.delete_buffer(buffer);
        }
    }
}

#[repr(C)]
struct Uniforms {
    origin: [f32; 2],
    scale: f32,
    screen: [f32; 2],
}

const VERTEX_SHADER: &str = r#"#version 100
attribute vec2 position;
attribute vec4 color0;

uniform vec2 origin;
uniform float scale;
uniform vec2 screen;

varying lowp vec4 color;

void main() {
    vec2 at = origin + position * scale;
    gl_Position = vec4(at.x / screen.x * 2.0 - 1.0, 1.0 - at.y / screen.y * 2.0, 0.0, 1.0);
    color = color0 / 255.0;
}"#;

const FRAGMENT_SHADER: &str = r#"#version 100
varying lowp vec4 color;

void main() {
    gl_FragColor = color;
}"#;

/// Draws tile meshes straight from their GPU buffers.
pub struct Painter {
    pipeline: Pipeline,
}

impl Painter {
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
            .expect("map shader");
        // The same blending as macroquad's own pipeline.
        let pipeline = context.new_pipeline(
            &[BufferLayout::default()],
            &[
                VertexAttribute::new("position", VertexFormat::Float2),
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

        Painter { pipeline }
    }

    /// Draws areas, waterways and roads of every visible tile, in Carto's order.
    pub fn draw_tiles(&self, tiles: &[(&ReadyTile, TileTransform)], zoom: f64) {
        let mut gl = unsafe { get_internal_gl() };
        // Whatever macroquad batched so far goes first.
        gl.flush();
        let context = gl.quad_context;
        context.begin_default_pass(PassAction::Nothing);
        context.apply_pipeline(&self.pipeline);
        let screen = [screen_width(), screen_height()];

        let mut draw = |mesh: &Option<GpuMesh>, part: usize, origin: Vec2, scale: f32| {
            let Some(mesh) = mesh else {
                return;
            };

            let length = mesh.part_len(part);

            if length == 0 {
                return;
            }

            context.apply_bindings(&mesh.bindings);
            context.apply_uniforms(UniformsSource::table(&Uniforms {
                origin: origin.into(),
                scale,
                screen,
            }));
            context.draw(mesh.starts[part], length, 1);
        };

        let fill_passes = if zoom >= 14.0 { 3 } else { 2 };

        for pass in 0..2 {
            for (tile, transform) in tiles {
                draw(&tile.fills, pass, transform.origin, transform.scale);
            }
        }

        for (tile, transform) in tiles {
            draw(&tile.lines, WATER_PART, transform.origin, 1.0);
        }

        for pass in 2..fill_passes {
            for (tile, transform) in tiles {
                draw(&tile.fills, pass, transform.origin, transform.scale);
            }
        }

        // Tunnels, then ground roads, then bridges; casings under fills.
        for brunnel in [TUNNEL, GROUND, BRIDGE] {
            for casing in [true, false] {
                for class in 0..RAIL {
                    for (tile, transform) in tiles {
                        draw(
                            &tile.lines,
                            road_part(brunnel, casing, class),
                            transform.origin,
                            1.0,
                        );
                    }
                }
            }

            for (tile, transform) in tiles {
                draw(&tile.lines, rail_part(brunnel), transform.origin, 1.0);
            }
        }

        context.end_render_pass();
    }
}
