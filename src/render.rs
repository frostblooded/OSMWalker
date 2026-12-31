//! Turns decoded tiles into GPU meshes and draws areas, waterways and roads.
//!
//! Tile geometry is uploaded once (lines again when the zoom changes) and drawn with a small
//! shader that places it on screen, so a frame costs a few draw calls per tile instead of
//! re-sending every vertex through macroquad's batcher.

use std::collections::HashMap;

use macroquad::miniquad::*;
use macroquad::prelude::*;
use osm_walker::labels::{self, LabelCandidate, Placed, Placement, WidthCache};
use osm_walker::mesh::{
    BRIDGE, GROUND, LineMesh, TUNNEL, WATER_PART, build_areas, build_lines, join, rail_part,
    road_part,
};
use osm_walker::pois::Pois;
use osm_walker::style::RAIL;
use osm_walker::{DecodedTile, TILE_SIZE, TileId, View, tile_point_to_world};

use crate::TileState;
use crate::label_draw::{LabelFont, Weight};

pub struct ReadyTile {
    pub data: DecodedTile,
    /// Areas in tile fractions, in three parts: landcover/landuse/park, water, buildings.
    fills: Option<GpuMesh>,
    /// Lines in pixels from the tile corner at the zoom in `built`, in `LINE_PARTS` parts.
    lines: Option<GpuMesh>,
    /// Label candidates as `built`.
    pub labels: Vec<LabelCandidate>,
    /// The zoom and the parts of POIs that lines and labels are built for.
    built: Option<(f64, Pois)>,
    widths: WidthCache,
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
            built: None,
            widths: WidthCache::default(),
        }
    }

    /// Whether lines and labels are built for `zoom` and `pois`.
    pub fn is_prepared(&self, zoom: f64, pois: Pois) -> bool {
        self.built == Some((zoom, pois))
    }
}

/// Builds line geometry and label candidates for `zoom` and `pois` in each of the
/// `nearby` tiles not built for them yet. A zoom change rebuilds every tile in or near the window in one
/// frame, so the CPU work runs on two threads per tile, lines and labels; the upload stays on this
/// thread.
// shortcut: tiles are never evicted, so each keeps one zoom's caches; free them with the tile if eviction comes.
pub fn prepare(
    tiles: &mut HashMap<TileId, TileState>,
    nearby: &[TileId],
    zoom: f64,
    pois: Pois,
    font: &LabelFont,
) {
    let mut tiles: Vec<_> = tiles
        .iter_mut()
        .filter_map(|(tile, state)| match state {
            TileState::Ready(ready) if nearby.contains(tile) && !ready.is_prepared(zoom, pois) => {
                Some((tile.z, ready.as_mut()))
            }
            _ => None,
        })
        .collect();
    let built: Vec<_> = std::thread::scope(|scope| {
        let workers: Vec<_> = tiles
            .iter_mut()
            .map(|(tile_z, tile)| {
                let scale = (TILE_SIZE * 2f64.powf(zoom - *tile_z as f64)) as f32;
                let ReadyTile { data, widths, .. } = &mut **tile;
                let data = &*data;
                let lines = scope.spawn(move || join(&build_lines(data, zoom, scale)));
                let labels = scope.spawn(move || {
                    labels::collect(data, scale, zoom, pois, &|text, size| {
                        widths.width(text, size, |s, size| font.measure(s, size, Weight::Regular))
                    })
                });

                (lines, labels)
            })
            .collect();

        workers
            .into_iter()
            .map(|(lines, labels)| (lines.join().unwrap(), labels.join().unwrap()))
            .collect()
    });

    for ((_, tile), ((vertices, indices, starts), labels)) in tiles.into_iter().zip(built) {
        tile.lines = GpuMesh::from_buffers(&vertices, &indices, starts);
        tile.labels = labels;
        tile.built = Some((zoom, pois));
    }
}

pub fn ready_tile(tiles: &HashMap<TileId, TileState>, tile: TileId) -> Option<&ReadyTile> {
    match tiles.get(&tile) {
        Some(TileState::Ready(ready)) => Some(ready),
        _ => None,
    }
}

/// The loaded ones of `visible` with their places on screen.
pub fn ready_tiles<'a>(
    tiles: &'a HashMap<TileId, TileState>,
    visible: &[TileId],
    view: &View,
    screen: (f64, f64),
) -> Vec<(&'a ReadyTile, TileTransform)> {
    let ready = |&tile| {
        let ready = ready_tile(tiles, tile)?;
        Some((ready, TileTransform::new(tile, view, screen)))
    };
    visible.iter().filter_map(ready).collect()
}

/// Where the labels go, with the zoom and the parts of POIs it is for.
pub type LabelPlaces = Option<((f64, Pois), Placement)>;

/// Adds the labels of the `nearby` tiles that have loaded, from scratch relative to `reference` when
/// the zoom or `pois` changed.
pub fn place_labels<'a>(
    places: &'a mut LabelPlaces,
    tiles: &HashMap<TileId, TileState>,
    (reference, nearby): (TileId, &[TileId]),
    zoom: f64,
    pois: Pois,
) -> &'a Placement {
    if !matches!(places, Some((of, _)) if *of == (zoom, pois)) {
        let scale = TILE_SIZE * 2f64.powf(zoom - reference.z as f64);
        *places = Some(((zoom, pois), Placement::new(reference, scale as f32)));
    }
    let (_, placement) = places.as_mut().expect("set above");
    let labels = |&tile| Some((tile, ready_tile(tiles, tile)?.labels.as_slice()));
    placement.add(nearby.iter().filter_map(labels));
    placement
}

/// The labels that show in a map of `size`, off `covered`.
pub fn shown_labels<'a>(
    placement: &Placement,
    tiles: &'a HashMap<TileId, TileState>,
    offset: Vec2,
    size: Vec2,
    covered: &[Rect],
) -> Vec<(&'a LabelCandidate, Placed)> {
    // 4 px past the window: letter tails and halos reach about 2 px out of a label's boxes.
    let area = Rect::new(-4.0, -4.0, size.x + 8.0, size.y + 8.0);
    let label = |placed: Placed| {
        let (tile, index) = placed.source();
        Some((ready_tile(tiles, tile)?.labels.get(index)?, placed))
    };
    let shown = placement.visible(offset, area, covered);
    shown.into_iter().filter_map(label).collect()
}

/// Maps tile fractions of one tile to screen pixels.
#[derive(Clone, Copy)]
pub struct TileTransform {
    pub origin: Vec2,
    pub scale: f32,
}

impl TileTransform {
    pub fn new(tile: TileId, view: &View, screen: (f64, f64)) -> Self {
        TileTransform {
            origin: view.pixel(tile_point_to_world(tile, (0.0, 0.0)), screen),
            scale: (TILE_SIZE * 2f64.powf(view.zoom - tile.z as f64)) as f32,
        }
    }
}

/// Meshes joined into one vertex and one index buffer on the GPU, drawn part by part.
pub struct GpuMesh {
    bindings: Bindings,
    /// Where each part's indices start; the last entry is the total.
    starts: Vec<i32>,
}

impl GpuMesh {
    /// `None` when there is nothing to draw.
    fn upload(parts: &[LineMesh]) -> Option<GpuMesh> {
        let (vertices, indices, starts) = join(parts);
        Self::from_buffers(&vertices, &indices, starts)
    }

    /// Any vertex type; `None` when `indices` is empty.
    pub fn from_buffers<V>(vertices: &[V], indices: &[u32], starts: Vec<i32>) -> Option<GpuMesh> {
        if indices.is_empty() {
            return None;
        }

        let context = unsafe { get_internal_gl() }.quad_context;
        let mut buffer = |kind, data| context.new_buffer(kind, BufferUsage::Immutable, data);
        let vertex_buffer = buffer(BufferType::VertexBuffer, BufferSource::slice(vertices));
        let index_buffer = buffer(BufferType::IndexBuffer, BufferSource::slice(indices));

        Some(GpuMesh {
            bindings: Bindings {
                vertex_buffers: vec![vertex_buffer],
                index_buffer,
                images: Vec::new(),
            },
            starts,
        })
    }

    /// The image that the shader of an `image_pipeline` reads.
    pub fn set_image(&mut self, texture: &Texture2D) {
        self.bindings.images = vec![texture.raw_miniquad_id()];
    }
}

impl Drop for GpuMesh {
    fn drop(&mut self) {
        let context = unsafe { get_internal_gl() }.quad_context;
        context.delete_buffer(self.bindings.vertex_buffers[0]);
        context.delete_buffer(self.bindings.index_buffer);
    }
}

#[repr(C)]
struct Uniforms {
    origin: [f32; 2],
    scale: f32,
    screen: [f32; 2],
}

/// `OFFSET` is filled in by `pipeline`.
const VERTEX_SHADER: &str = r#"#version 100
attribute vec2 position;
OFFSET;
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

/// The pipeline for meshes of a position in tile fractions and a colour, with a pixel `offset`
/// between the two or not.
pub fn pipeline(offset: bool) -> Pipeline {
    let mut attributes = vec![
        VertexAttribute::new("position", VertexFormat::Float2),
        VertexAttribute::new("color0", VertexFormat::Byte4),
    ];
    let mut declaration = "const vec2 offset = vec2(0.0)";
    if offset {
        attributes.insert(1, VertexAttribute::new("offset", VertexFormat::Float2));
        declaration = "attribute vec2 offset";
    }
    let vertex = VERTEX_SHADER.replace("OFFSET", declaration);
    new_pipeline(&vertex, FRAGMENT_SHADER, &attributes, Vec::new())
}

/// Places `position` like `VERTEX_SHADER`; `uv` is where that is in a picture of the window.
const IMAGE_VERTEX_SHADER: &str = r#"#version 100
attribute vec2 position;

uniform vec2 origin;
uniform float scale;
uniform vec2 screen;

varying vec2 uv;

void main() {
    vec2 n = (origin + position * scale) / screen;
    gl_Position = vec4(n.x * 2.0 - 1.0, 1.0 - n.y * 2.0, 0.0, 1.0);
    uv = vec2(n.x, 1.0 - n.y);
}"#;

/// The pipeline for meshes of positions alone, whose `fragment` shader reads the image `map` at `uv`.
pub fn image_pipeline(fragment: &str) -> Pipeline {
    let attributes = [VertexAttribute::new("position", VertexFormat::Float2)];
    new_pipeline(
        IMAGE_VERTEX_SHADER,
        fragment,
        &attributes,
        vec!["map".to_string()],
    )
}

fn new_pipeline(
    vertex: &str,
    fragment: &str,
    attributes: &[VertexAttribute],
    images: Vec<String>,
) -> Pipeline {
    let source = ShaderSource::Glsl { vertex, fragment };
    let uniforms = vec![
        UniformDesc::new("origin", UniformType::Float2),
        UniformDesc::new("scale", UniformType::Float1),
        UniformDesc::new("screen", UniformType::Float2),
    ];
    let meta = ShaderMeta {
        images,
        uniforms: UniformBlockLayout { uniforms },
    };
    // The same blending as macroquad's own pipeline.
    let blend = BlendState::new(
        Equation::Add,
        BlendFactor::Value(BlendValue::SourceAlpha),
        BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
    );
    let params = PipelineParams {
        color_blend: Some(blend),
        ..Default::default()
    };
    let context = unsafe { get_internal_gl() }.quad_context;
    let shader = context.new_shader(source, meta).expect("map shader");
    context.new_pipeline(&[BufferLayout::default()], attributes, shader, params)
}

/// Draws a part of a mesh at an origin and scale.
type DrawPart<'a> = &'a mut dyn FnMut(&Option<GpuMesh>, usize, Vec2, f32);

/// One render pass with `pipeline`: `draws` gets the function that draws a mesh part.
pub fn mesh_pass(pipeline: &Pipeline, draws: impl FnOnce(DrawPart)) {
    let mut gl = unsafe { get_internal_gl() };
    // Whatever macroquad batched so far goes first.
    gl.flush();
    let context = gl.quad_context;
    context.begin_default_pass(PassAction::Nothing);
    context.apply_pipeline(pipeline);
    let screen = [screen_width(), screen_height()];
    // These shaders don't see macroquad's model matrix.
    let shift = crate::pixel::layer().unwrap_or_default();

    draws(&mut |mesh, part, origin, scale| {
        let Some(mesh) = mesh else {
            return;
        };
        let (start, end) = (mesh.starts[part], mesh.starts[part + 1]);
        if start == end {
            return;
        }

        context.apply_bindings(&mesh.bindings);
        context.apply_uniforms(UniformsSource::table(&Uniforms {
            origin: (origin + shift).into(),
            scale,
            screen,
        }));
        context.draw(start, end - start, 1);
    });

    context.end_render_pass();
}

/// Draws areas, waterways and roads of every visible tile, in Carto's order.
pub fn draw_tiles(pipeline: &Pipeline, tiles: &[(&ReadyTile, TileTransform)], zoom: f64) {
    mesh_pass(pipeline, |draw| {
        let (fills, lines) = (true, false);
        let mut each_tile = |is_fill: bool, part: usize| {
            for (tile, at) in tiles {
                if is_fill {
                    draw(&tile.fills, part, at.origin, at.scale);
                } else {
                    draw(&tile.lines, part, at.origin, 1.0);
                }
            }
        };

        each_tile(fills, 0);
        each_tile(fills, 1);
        each_tile(lines, WATER_PART);
        if zoom >= 14.0 {
            each_tile(fills, 2);
        }

        // Tunnels, then ground roads, then bridges; casings under fills.
        for brunnel in [TUNNEL, GROUND, BRIDGE] {
            for casing in [true, false] {
                for class in 0..RAIL {
                    each_tile(lines, road_part(brunnel, casing, class));
                }
            }
            each_tile(lines, rail_part(brunnel));
        }
    });
}
