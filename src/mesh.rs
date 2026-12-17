//! Builds a tile's area and line triangles on the CPU; the app uploads them to the GPU.

use macroquad::prelude::*;

use crate::style::{self, RAIL, RAIL_WIDTHS, hex};
use crate::{DecodedTile, Feature, Shape};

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
}
