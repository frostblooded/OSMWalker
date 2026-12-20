//! Builds a tile's area and line triangles on the CPU; the app uploads them to the GPU.

use macroquad::prelude::*;

use crate::cell::{NodeId, RoadClass, UNITS, node_units};
use crate::graph::StreetGraph;
use crate::style::{self, RAIL, RAIL_WIDTHS, hex};
use crate::{DecodedTile, Feature, Shape, TileId};

/// Brunnel layers in drawing order.
pub const TUNNEL: usize = 0;
pub const GROUND: usize = 1;
pub const BRIDGE: usize = 2;

/// Line parts of a tile in drawing order: waterways, then per brunnel road casings, road fills and railways.
pub const WATER_PART: usize = 0;
const PARTS_PER_BRUNNEL: usize = 2 * RAIL + 1;
pub const LINE_PARTS: usize = 1 + 3 * PARTS_PER_BRUNNEL;

pub fn road_part(brunnel: usize, casing: bool, class: usize) -> usize {
    1 + brunnel * PARTS_PER_BRUNNEL + if casing { 0 } else { RAIL } + class
}

pub fn rail_part(brunnel: usize) -> usize {
    1 + brunnel * PARTS_PER_BRUNNEL + 2 * RAIL
}

pub fn layer<'a>(data: &'a DecodedTile, name: &str) -> &'a [Feature] {
    data.layers.get(name).map(Vec::as_slice).unwrap_or(&[])
}

/// Area triangles of `layers` in tile fractions.
pub fn build_areas(data: &DecodedTile, layers: &[&str]) -> LineMesh {
    let mut mesh = LineMesh::default();

    for &name in layers {
        for feature in layer(data, name) {
            let Shape::Polygons {
                vertices,
                triangles,
            } = &feature.shape
            else {
                continue;
            };

            let Some(color) = style::area_color(name, feature) else {
                continue;
            };

            let points: Vec<Vec2> = vertices.iter().map(|&(x, y)| vec2(x, y)).collect();
            mesh.add(&points, triangles, color);
        }
    }

    mesh
}

/// Waterway, road and railway lines in pixels from the tile corner, in `LINE_PARTS` parts.
pub fn build_lines(data: &DecodedTile, zoom: f64, scale: f32) -> Vec<LineMesh> {
    let mut parts: Vec<LineMesh> = (0..LINE_PARTS).map(|_| LineMesh::default()).collect();
    let ramp =
        |low: f32, high: f32| low + (high - low) * ((zoom as f32 - 13.0) / 5.0).clamp(0.0, 1.0);

    for feature in layer(data, "waterway") {
        let Shape::Lines(lines) = &feature.shape else {
            continue;
        };

        // shortcut: culverts and underground rivers are not drawn; Carto dashes them.
        if feature.brunnel == "tunnel" {
            continue;
        }

        let width = match feature.class.as_str() {
            "river" => ramp(2.0, 6.0),
            "stream" | "canal" => ramp(1.0, 3.0),
            _ => 1.0,
        };

        for line in lines {
            parts[WATER_PART].push_polyline(line, width, scale, hex(style::WATER));
        }
    }

    for feature in layer(data, "transportation") {
        let (Some(class), Shape::Lines(lines)) = (style::road_class(feature), &feature.shape)
        else {
            continue;
        };

        let brunnel = match feature.brunnel.as_str() {
            "tunnel" => TUNNEL,
            "bridge" => BRIDGE,
            _ => GROUND,
        };

        if class == RAIL {
            push_rail(&mut parts[rail_part(brunnel)], feature, lines, zoom, scale);
            continue;
        }

        let Some(road) = style::road_style(class, feature, zoom) else {
            continue;
        };

        for line in lines {
            let casing = match (brunnel, road.casing) {
                (BRIDGE, _) => Some(BLACK),
                // Paths and tracks have no casing off bridges.
                (_, color) => color,
            };

            if let Some(color) = casing {
                let mesh = &mut parts[road_part(brunnel, true, class)];

                if brunnel == TUNNEL {
                    mesh.push_dashed(line, road.casing_width, 4.0, 3.0, scale, color);
                } else {
                    mesh.push_polyline(line, road.casing_width, scale, color);
                }
            }

            let fill = if brunnel == TUNNEL {
                mix_white(road.fill)
            } else {
                road.fill
            };
            let mesh = &mut parts[road_part(brunnel, false, class)];

            match road.dash {
                Some((on, off)) => {
                    let unit = road.width.max(1.0);
                    mesh.push_dashed(line, road.width, on * unit, off * unit, scale, fill);
                }
                None => mesh.push_polyline(line, road.width, scale, fill),
            }
        }
    }

    parts
}

fn mix_white(color: Color) -> Color {
    Color::new(
        (color.r + 1.0) / 2.0,
        (color.g + 1.0) / 2.0,
        (color.b + 1.0) / 2.0,
        color.a,
    )
}

fn push_rail(
    mesh: &mut LineMesh,
    feature: &Feature,
    lines: &[Vec<(f32, f32)>],
    zoom: f64,
    scale: f32,
) {
    let width = width_or_hidden(zoom);

    if width == 0.0 || feature.brunnel == "tunnel" && feature.subclass != "subway" {
        return;
    }

    for line in lines {
        match feature.subclass.as_str() {
            "rail" | "narrow_gauge" | "preserved" => {
                mesh.push_polyline(line, width, scale, hex(0x707070));
                mesh.push_dashed(line, width / 2.0, 6.0, 6.0, scale, WHITE);
            }
            "tram" | "light_rail" | "monorail" | "funicular" => {
                let thin = if zoom < 17.0 { 1.0 } else { 2.0 };
                mesh.push_polyline(line, thin, scale, hex(0x444444));
            }
            "subway" => {
                let thin = (width / 2.0).max(1.0);
                mesh.push_dashed(line, thin, 4.0, 3.0, scale, hex(0x999999));
            }
            _ => {}
        }
    }
}

fn width_or_hidden(zoom: f64) -> f32 {
    if zoom < 12.0 {
        0.0
    } else {
        style::width_at(&RAIL_WIDTHS, zoom)
    }
}

/// A corner of a triangle: pixels or tile fractions, and an RGBA colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: Vec2,
    pub color: [u8; 4],
}

/// Triangles on the CPU, built the way macroquad's `draw_line` and `draw_poly` build them
/// so the cached look matches immediate drawing.
#[derive(Default)]
pub struct LineMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
}

impl LineMesh {
    /// A solid line `width` pixels wide through points in tile fractions, round joints at bends when wide.
    pub fn push_polyline(&mut self, line: &[(f32, f32)], width: f32, scale: f32, color: Color) {
        let points = pixels(line, scale);

        for (index, pair) in points.windows(2).enumerate() {
            self.segment(pair[0], pair[1], width, color);

            // Round joints only where the gap at a bend would show.
            if width >= 4.0 && index > 0 {
                self.joint(pair[0], width / 2.0, color);
            }
        }
    }

    /// Dashed line whose dash pattern runs on across vertices; lengths in pixels.
    pub fn push_dashed(
        &mut self,
        line: &[(f32, f32)],
        width: f32,
        on: f32,
        off: f32,
        scale: f32,
        color: Color,
    ) {
        let points = pixels(line, scale);
        let period = on + off;
        let mut phase = 0.0;

        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let length = a.distance(b);
            let direction = (b - a) / length.max(f32::EPSILON);
            // Dashes start every `period` from where the pattern left off; stepping by whole periods always ends.
            let mut dash = -phase;

            while dash < length {
                let start = a + direction * dash.max(0.0);
                let stop = a + direction * (dash + on).min(length);

                if dash + on > 0.0 {
                    self.segment(start, stop, width, color);
                }

                dash += period;
            }

            phase = (phase + length) % period;
        }
    }

    /// The quad macroquad's `draw_line` draws.
    fn segment(&mut self, a: Vec2, b: Vec2, width: f32, color: Color) {
        let normal = vec2(a.y - b.y, b.x - a.x);
        let length = normal.length() / (width * 0.5);

        if length < f32::EPSILON {
            return;
        }

        let side = normal / length;
        self.add(
            &[a + side, a - side, b + side, b - side],
            &[0, 1, 2, 2, 1, 3],
            color,
        );
    }

    /// The octagon macroquad's `draw_poly(x, y, 8, radius, 0.0, color)` draws.
    fn joint(&mut self, centre: Vec2, radius: f32, color: Color) {
        const SIDES: usize = 8;
        let mut points = [centre; SIDES + 2];
        let mut indices = [0u32; SIDES * 3];

        for i in 0..=SIDES {
            let angle = i as f32 / SIDES as f32 * std::f32::consts::PI * 2.0;
            points[i + 1] = centre + vec2(angle.cos(), angle.sin()) * radius;
        }

        for i in 0..SIDES {
            indices[i * 3..i * 3 + 3].copy_from_slice(&[0, i as u32 + 1, i as u32 + 2]);
        }

        self.add(&points, &indices, color);
    }

    /// Triangles over `points`, `indices` counted from the first of them.
    fn add(&mut self, points: &[Vec2], indices: &[u32], color: Color) {
        let base = self.vertices.len() as u32;
        self.indices
            .extend(indices.iter().map(|index| base + index));
        self.vertices.extend(points.iter().map(|&position| Vertex {
            position,
            color: color.into(),
        }));
    }
}

fn pixels(line: &[(f32, f32)], scale: f32) -> Vec<Vec2> {
    line.iter().map(|&(x, y)| vec2(x, y) * scale).collect()
}

/// A debug overlay corner: a point in tile fractions moved by a constant offset in pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OverlayVertex {
    pub position: Vec2,
    pub offset: Vec2,
    pub color: [u8; 4],
}

/// Half the overlay edge width, and node dot radii, in pixels.
pub const OVERLAY_HALF_WIDTH: f32 = 0.75;
pub const JUNCTION_RADIUS: f32 = 3.0;
pub const NODE_RADIUS: f32 = 1.5;
const DOT_SIDES: usize = 6;

/// Which edges the debug overlay draws: an edge shows when both its level and its class are on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphFilter {
    /// By brunnel layer index (`TUNNEL`, `GROUND`, `BRIDGE`), that is `level.signum() + 1`.
    pub levels: [bool; 3],
    /// By `RoadClass as usize`.
    pub classes: [bool; RoadClass::ALL.len()],
}

impl Default for GraphFilter {
    fn default() -> Self {
        GraphFilter {
            levels: [true; 3],
            classes: [true; RoadClass::ALL.len()],
        }
    }
}

impl GraphFilter {
    pub fn shows(&self, level: i64, class: RoadClass) -> bool {
        self.levels[(level.signum() + 1) as usize] && self.classes[class as usize]
    }
}

/// The graph edges and nodes of one cell for the debug overlay, in `tile` fractions with pixel
/// offsets, so the mesh holds at every zoom: edges (tunnels, ground, bridges, coloured by level)
/// then node dots (bigger at junctions, red while incomplete). Edges to other cells reach outside 0..1.
/// Only edges `filter` shows are drawn, and only nodes with one of those; dot size counts all links.
pub fn build_graph_overlay(
    graph: &StreetGraph,
    tile: TileId,
    filter: &GraphFilter,
) -> (Vec<OverlayVertex>, Vec<u32>) {
    let rgba = |rgb: u32| [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255];
    let colors = [
        rgba(style::GRAPH_TUNNEL),
        rgba(style::GRAPH_GROUND),
        rgba(style::GRAPH_BRIDGE),
    ];
    let incomplete = rgba(style::GRAPH_INCOMPLETE);
    let circle: [Vec2; DOT_SIDES] = std::array::from_fn(|i| {
        let angle = i as f32 / DOT_SIDES as f32 * std::f32::consts::TAU;
        vec2(angle.cos(), angle.sin())
    });
    let fraction = |id| {
        let (gx, gy) = node_units(id);
        vec2(
            ((gx as f64 - tile.x as f64 * UNITS) / UNITS) as f32,
            ((gy as f64 - tile.y as f64 * UNITS) / UNITS) as f32,
        )
    };
    let level_color = |level: i64| colors[(level.signum() + 1) as usize];
    let nodes = graph.cell_nodes(tile);
    // Each node's links, looked up once, in one list.
    let mut flat: Vec<(NodeId, i64, RoadClass)> = Vec::new();
    let mut bounds = vec![0];
    for &n in nodes {
        flat.extend(graph.links(n));
        bounds.push(flat.len());
    }
    let links: Vec<&[(NodeId, i64, RoadClass)]> =
        bounds.windows(2).map(|w| &flat[w[0]..w[1]]).collect();
    let edges = flat.len();
    let mut vertices = Vec::with_capacity(edges * 2 + nodes.len() * (DOT_SIDES + 1));
    let mut indices = Vec::with_capacity(edges * 3 + nodes.len() * DOT_SIDES * 3);

    for pass in [-1, 0, 1] {
        for (&n, links) in nodes.iter().zip(&links) {
            for &(m, level, class) in *links {
                if n > m || level.signum() != pass || !filter.shows(level, class) {
                    continue;
                }

                let (a, b) = (fraction(n), fraction(m));
                let normal = (b - a).normalize().perp() * OVERLAY_HALF_WIDTH;
                let color = level_color(level);
                let base = vertices.len() as u32;
                vertices.extend([(a, normal), (a, -normal), (b, normal), (b, -normal)].map(
                    |(position, offset)| OverlayVertex {
                        position,
                        offset,
                        color,
                    },
                ));
                indices.extend([0, 1, 2, 2, 1, 3].map(|i| base + i));
            }
        }
    }

    for (&n, links) in nodes.iter().zip(&links) {
        // Ground wins when a node has links at several levels.
        let Some(level) = links
            .iter()
            .filter(|&&(_, level, class)| filter.shows(level, class))
            .map(|&(_, level, _)| level)
            .min_by_key(|l| l.abs())
        else {
            continue;
        };
        let degree = links.len();
        let radius = if degree >= 3 {
            JUNCTION_RADIUS
        } else {
            NODE_RADIUS
        };
        let (gx, gy) = node_units(n);
        let on_edge = gx % UNITS as i64 == 0 || gy % UNITS as i64 == 0;
        // Cell nodes lie in the cell, so only those on its edge can miss a neighbour.
        let color = if !on_edge || graph.is_complete(n) {
            level_color(level)
        } else {
            incomplete
        };
        let position = fraction(n);
        let base = vertices.len() as u32;
        vertices.push(OverlayVertex {
            position,
            offset: Vec2::ZERO,
            color,
        });

        for (i, &unit) in circle.iter().enumerate() {
            vertices.push(OverlayVertex {
                position,
                offset: unit * radius,
                color,
            });
            let next = (i as u32 + 1) % DOT_SIDES as u32;
            indices.extend([base, base + 1 + i as u32, base + 1 + next]);
        }
    }

    (vertices, indices)
}

/// One vertex list and one index list for all parts, and where each part's indices start.
pub fn join(parts: &[LineMesh]) -> (Vec<Vertex>, Vec<u32>, Vec<i32>) {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut starts = vec![0];

    for part in parts {
        let base = vertices.len() as u32;
        vertices.extend_from_slice(&part.vertices);
        indices.extend(part.indices.iter().map(|index| base + index));
        starts.push(indices.len() as i32);
    }

    (vertices, indices, starts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polyline_builds_quads_and_round_joints_like_macroquad() {
        let mut mesh = LineMesh::default();
        let line = [(0.0, 0.0), (0.5, 0.0), (0.5, 0.5)];
        mesh.push_polyline(&line, 6.0, 256.0, WHITE);

        // Two quads and one joint (centre and nine rim points).
        assert_eq!(mesh.vertices.len(), 4 + 4 + 10);
        assert_eq!(mesh.indices.len(), 6 + 6 + 24);
        // The first quad's corners sit width / 2 off the line, in pixels.
        assert_eq!(mesh.vertices[0].position, vec2(0.0, 3.0));
        assert_eq!(mesh.vertices[1].position, vec2(0.0, -3.0));
        assert_eq!(mesh.vertices[3].position, vec2(128.0, -3.0));
        // The joint's centre is the bend.
        assert_eq!(mesh.vertices[8].position, vec2(128.0, 0.0));

        let mut thin = LineMesh::default();
        thin.push_polyline(&line, 3.0, 256.0, WHITE);
        assert_eq!(thin.vertices.len(), 8);
    }

    #[test]
    fn dashes_carry_their_phase_across_vertices() {
        // 10 px with 2 on / 2 off: dashes at 0, 4 and 8.
        let mut straight = LineMesh::default();
        straight.push_dashed(&[(0.0, 0.0), (10.0, 0.0)], 1.0, 2.0, 2.0, 1.0, WHITE);
        assert_eq!(straight.vertices.len(), 3 * 4);

        // Bent at 3 px: the gap 2..4 runs on past the bend, so the next dash starts 1 px after it.
        let mut bent = LineMesh::default();
        bent.push_dashed(
            &[(0.0, 0.0), (3.0, 0.0), (3.0, 7.0)],
            1.0,
            2.0,
            2.0,
            1.0,
            WHITE,
        );
        let starts: Vec<Vec2> = bent
            .vertices
            .chunks(4)
            .map(|quad| (quad[0].position + quad[1].position) / 2.0)
            .collect();
        assert_eq!(starts, [vec2(0.0, 0.0), vec2(3.0, 1.0), vec2(3.0, 5.0)]);
    }

    #[test]
    fn parts_join_with_shifted_indices_and_start_offsets() {
        let mut first = LineMesh::default();
        first.push_polyline(&[(0.0, 0.0), (1.0, 0.0)], 2.0, 1.0, WHITE);
        let empty = LineMesh::default();
        let mut last = LineMesh::default();
        last.push_polyline(&[(0.0, 1.0), (1.0, 1.0)], 2.0, 1.0, WHITE);

        let (vertices, indices, starts) = join(&[first, empty, last]);

        assert_eq!(vertices.len(), 8);
        assert_eq!(starts, [0, 6, 6, 12]);
        assert_eq!(&indices[6..], &[4, 5, 6, 6, 5, 7]);
    }

    #[test]
    fn line_parts_are_distinct_and_in_drawing_order() {
        let mut order = vec![WATER_PART];

        for brunnel in [TUNNEL, GROUND, BRIDGE] {
            for casing in [true, false] {
                order.extend((0..RAIL).map(|class| road_part(brunnel, casing, class)));
            }

            order.push(rail_part(brunnel));
        }

        assert_eq!(order, (0..LINE_PARTS).collect::<Vec<_>>());
    }

    #[test]
    fn graph_overlay_draws_edges_by_level_and_nodes_by_degree() {
        use crate::cell::{Cell, Way, node_id};

        let west = TileId {
            z: 14,
            x: 9253,
            y: 6039,
        };
        let east = TileId { x: 9254, ..west };
        let (x0, y0) = (9253 * 4096, 6039 * 4096);
        // A T junction at `centre`, plus a bridge from the top arm's end to the east edge.
        let centre = node_id(x0 + 2048, y0 + 2048);
        let (left, right, top) = (
            node_id(x0 + 1024, y0 + 2048),
            node_id(x0 + 3072, y0 + 2048),
            node_id(x0 + 2048, y0 + 1024),
        );
        let edge = node_id(x0 + 4096, y0 + 1024);
        let way = |level, class, nodes| Way {
            name: String::new(),
            level,
            class,
            nodes,
        };
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            places: Vec::new(),
            tile: west,
            ways: vec![
                way(0, RoadClass::Steps, vec![left, centre]),
                way(0, RoadClass::Major, vec![centre, right]),
                way(0, RoadClass::Major, vec![centre, top]),
                way(1, RoadClass::Major, vec![top, edge]),
            ],
        });

        let (vertices, indices) = build_graph_overlay(&graph, west, &GraphFilter::default());
        // 4 edges of 4 corners, 5 nodes of centre + 6 rim points.
        assert_eq!(vertices.len(), 4 * 4 + 5 * 7);
        assert_eq!(indices.len(), 4 * 6 + 5 * 18);

        // Ground edges first, the bridge last, in tile fractions.
        let bridge = &vertices[12..16];
        assert!(
            bridge
                .iter()
                .all(|v| v.color == <[u8; 4]>::from(hex(style::GRAPH_BRIDGE)))
        );
        assert_eq!(bridge[0].position, vec2(0.5, 0.25));
        assert_eq!(bridge[2].position, vec2(1.0, 0.25));
        assert_eq!(bridge[0].offset.length(), OVERLAY_HALF_WIDTH);
        assert!(
            vertices[..12]
                .iter()
                .all(|v| v.color == <[u8; 4]>::from(hex(style::GRAPH_GROUND)))
        );

        let dot = |at: Vec2| {
            let start = 16
                + vertices[16..]
                    .iter()
                    .position(|v| v.position == at)
                    .unwrap();
            &vertices[start..start + 7]
        };
        let radius = |at| dot(at)[1].offset.length();
        assert!((radius(vec2(0.5, 0.5)) - JUNCTION_RADIUS).abs() < 1e-5);
        assert!((radius(vec2(0.25, 0.5)) - NODE_RADIUS).abs() < 1e-5);

        let incomplete: [u8; 4] = hex(style::GRAPH_INCOMPLETE).into();
        assert_eq!(dot(vec2(1.0, 0.25))[0].color, incomplete);
        assert_ne!(dot(vec2(0.5, 0.5))[0].color, incomplete);

        graph.add_cell(Cell {
            places: Vec::new(),
            tile: east,
            ways: vec![way(
                1,
                RoadClass::Major,
                vec![edge, node_id(x0 + 5000, y0 + 1024)],
            )],
        });
        let (vertices, _) = build_graph_overlay(&graph, west, &GraphFilter::default());
        assert_ne!(dot_color(&vertices, vec2(1.0, 0.25)), incomplete);

        // No bridges: the bridge and the dot only it reaches go, `top` keeps its ground arm.
        let mut no_bridges = GraphFilter::default();
        no_bridges.levels[BRIDGE] = false;
        let (vertices, _) = build_graph_overlay(&graph, west, &no_bridges);
        assert_eq!(vertices.len(), 3 * 4 + 4 * 7);
        let ground: [u8; 4] = hex(style::GRAPH_GROUND).into();
        assert!(vertices.iter().all(|v| v.color == ground));
        assert!(!vertices.iter().any(|v| v.position == vec2(1.0, 0.25)));

        // No steps: the left arm and its end dot go, the centre stays a junction (all links count).
        let mut no_steps = GraphFilter::default();
        no_steps.classes[RoadClass::Steps as usize] = false;
        let (vertices, _) = build_graph_overlay(&graph, west, &no_steps);
        assert_eq!(vertices.len(), 4 * 4 + 4 * 7);
        assert!(!vertices.iter().any(|v| v.position == vec2(0.25, 0.5)));
        let centre = vertices
            .iter()
            .position(|v| v.position == vec2(0.5, 0.5) && v.offset == Vec2::ZERO)
            .unwrap();
        assert!((vertices[centre + 1].offset.length() - JUNCTION_RADIUS).abs() < 1e-5);

        let nothing = GraphFilter {
            levels: [false; 3],
            ..GraphFilter::default()
        };
        assert!(build_graph_overlay(&graph, west, &nothing).0.is_empty());
    }

    #[test]
    fn graph_filter_needs_level_and_class() {
        let mut filter = GraphFilter::default();
        assert!(filter.shows(-2, RoadClass::Rail) && filter.shows(0, RoadClass::Path));
        filter.levels[TUNNEL] = false;
        filter.classes[RoadClass::Major as usize] = false;
        assert!(!filter.shows(-1, RoadClass::Minor));
        assert!(!filter.shows(0, RoadClass::Major));
        assert!(!filter.shows(-3, RoadClass::Major));
        assert!(filter.shows(0, RoadClass::Minor));
        assert!(filter.shows(2, RoadClass::Minor));
    }

    fn dot_color(vertices: &[OverlayVertex], at: Vec2) -> [u8; 4] {
        vertices
            .iter()
            .find(|v| v.position == at && v.offset == Vec2::ZERO)
            .unwrap()
            .color
    }
}
