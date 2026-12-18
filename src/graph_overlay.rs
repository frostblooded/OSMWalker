//! Debug builds only: draws the street graph's edges and nodes over the map, one cached GPU
//! mesh per cell. Meshes hold tile fractions plus pixel offsets, so they never rebuild on zoom.

use std::collections::HashMap;

use macroquad::miniquad::{
    BlendFactor, BlendState, BlendValue, BufferLayout, Equation, PassAction, Pipeline,
    PipelineParams, ShaderMeta, ShaderSource, UniformBlockLayout, UniformDesc, UniformType,
    UniformsSource, VertexAttribute, VertexFormat,
};
use macroquad::prelude::*;
use osm_walker::TileId;
use osm_walker::graph::StreetGraph;
use osm_walker::mesh::{GraphFilter, build_graph_overlay};

use crate::budget::Budget;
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
