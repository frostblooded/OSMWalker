//! Decodes the OpenMapTiles layers the map draws into plain shapes in tile fractions.

use std::collections::HashMap;

use geo_types::{Geometry, LineString, Polygon};
use mvt_reader::Reader;
use mvt_reader::feature::Value;

/// A point in tile fractions: (0, 0) is the tile's north-west corner, (1, 1) its south-east.
pub type Point = (f32, f32);

pub enum Shape {
    Points(Vec<Point>),
    Lines(Vec<Vec<Point>>),
    /// Triangulated polygons: every three `triangles` entries index one triangle of `vertices`.
    Polygons {
        vertices: Vec<Point>,
        triangles: Vec<u32>,
    },
}

/// One feature with the OpenMapTiles properties the map uses; missing ones are empty or 0.
pub struct Feature {
    pub class: String,
    pub subclass: String,
    pub name: String,
    pub brunnel: String,
    pub religion: String,
    pub rank: i64,
    /// OSM `layer`, when the feature has one (bridges and tunnels mostly).
    pub layer: Option<i64>,
    pub shape: Shape,
}

pub struct DecodedTile {
    pub layers: HashMap<String, Vec<Feature>>,
}

const LAYERS: [&str; 11] = [
    "water",
    "waterway",
    "landcover",
    "landuse",
    "park",
    "building",
    "transportation",
    "transportation_name",
    "place",
    "water_name",
    "poi",
];

pub fn decode_tile(bytes: Vec<u8>) -> Result<DecodedTile, String> {
    let reader = Reader::new(bytes).map_err(|error| format!("{error:?}"))?;
    let metadata = reader
        .get_layer_metadata()
        .map_err(|error| format!("{error:?}"))?;
    let mut layers = HashMap::new();

    for layer in metadata {
        if !LAYERS.contains(&layer.name.as_str()) {
            continue;
        }

        let extent = layer.extent as f32;
        let features = reader.get_features(layer.layer_index);
        let features = features.map_err(|error| format!("{error:?}"))?;
        let mut decoded = Vec::new();

        for feature in features {
            let Some(shape) = to_shape(feature.geometry, extent) else {
                continue;
            };

            let properties = feature.properties.unwrap_or_default();
            let text = |key: &str| match properties.get(key) {
                Some(Value::String(value)) => value.clone(),
                _ => String::new(),
            };
            let int = |key: &str| match properties.get(key) {
                Some(Value::Int(value) | Value::SInt(value)) => Some(*value),
                Some(Value::UInt(value)) => Some(*value as i64),
                Some(Value::Float(value)) => Some(*value as i64),
                Some(Value::Double(value)) => Some(*value as i64),
                _ => None,
            };

            decoded.push(Feature {
                class: text("class"),
                subclass: text("subclass"),
                name: text("name"),
                brunnel: text("brunnel"),
                religion: text("religion"),
                rank: int("rank").unwrap_or(0),
                layer: int("layer"),
                shape,
            });
        }

        layers.insert(layer.name, decoded);
    }

    Ok(DecodedTile { layers })
}

fn to_shape(geometry: Geometry<f32>, extent: f32) -> Option<Shape> {
    let scale = |x: f32, y: f32| (x / extent, y / extent);
    // Tiles repeat points that sit in the buffer past their edges; keep only this tile's own.
    let inside = |&(x, y): &Point| (0.0..1.0).contains(&x) && (0.0..1.0).contains(&y);
    let line = |line: &LineString<f32>| line.coords().map(|c| scale(c.x, c.y)).collect();

    let shape = match geometry {
        Geometry::Point(point) => Shape::Points(
            Some(scale(point.x(), point.y()))
                .filter(inside)
                .into_iter()
                .collect(),
        ),
        Geometry::MultiPoint(points) => Shape::Points(
            points
                .iter()
                .map(|point| scale(point.x(), point.y()))
                .filter(inside)
                .collect(),
        ),
        Geometry::LineString(single) => Shape::Lines(vec![line(&single)]),
        Geometry::MultiLineString(lines) => Shape::Lines(lines.iter().map(line).collect()),
        Geometry::Polygon(polygon) => triangulate(&[polygon], extent),
        Geometry::MultiPolygon(polygons) => triangulate(&polygons.0, extent),
        _ => return None,
    };

    Some(shape)
}

fn triangulate(polygons: &[Polygon<f32>], extent: f32) -> Shape {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();

    for polygon in polygons {
        let mut flat = Vec::new();
        let mut holes = Vec::new();

        for (index, ring) in std::iter::once(polygon.exterior())
            .chain(polygon.interiors())
            .enumerate()
        {
            if index > 0 {
                holes.push(flat.len() / 2);
            }

            // Rings repeat their first point at the end; earcut wants it once.
            let coords = ring.0.len().saturating_sub(1);

            for coord in &ring.0[..coords] {
                flat.push(coord.x as f64);
                flat.push(coord.y as f64);
            }
        }

        let Ok(indices) = earcutr::earcut(&flat, &holes, 2) else {
            continue;
        };

        let offset = vertices.len() as u32;
        triangles.extend(indices.iter().map(|&index| offset + index as u32));

        for pair in flat.chunks(2) {
            vertices.push((pair[0] as f32 / extent, pair[1] as f32 / extent));
        }
    }

    Shape::Polygons {
        vertices,
        triangles,
    }
}
