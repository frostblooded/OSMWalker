//! Sofia municipality's neighbourhoods, villages, parks and zones: which named area a point is in.

use std::collections::HashMap;
use std::sync::LazyLock;

use serde_json::Value;

use crate::world_fraction;

#[derive(Debug)]
pub struct Area {
    pub name: String,
    /// `name`, with " (2)" on the second area of the same name.
    pub key: String,
    /// Bounding box corners, north-west and south-east.
    pub min: (f64, f64),
    pub max: (f64, f64),
    /// Separate polygons, each a closed outline and then its holes, as world fractions.
    pub parts: Vec<Vec<Ring>>,
}

pub type Ring = Vec<(f64, f64)>;

/// Every area, parsed on first use; `main` forces it at startup. They cover the municipality with
/// no gaps or overlaps.
pub static AREAS: LazyLock<Vec<Area>> =
    LazyLock::new(|| parse(include_str!("../assets/data/neighbourhoods/areas.topojson")));

/// The name of the area that contains `world`; `None` outside Sofia municipality.
pub fn area_name(world: (f64, f64)) -> Option<&'static str> {
    AREAS
        .iter()
        .find(|a| a.contains(world))
        .map(|a| a.name.as_str())
}

impl Area {
    pub fn rings(&self) -> impl Iterator<Item = &Ring> {
        self.parts.iter().flatten()
    }

    /// Even-odd over all rings, so holes and separate parts need no special case.
    pub fn contains(&self, (x, y): (f64, f64)) -> bool {
        if x < self.min.0 || x > self.max.0 || y < self.min.1 || y > self.max.1 {
            return false;
        }
        let crossings = self
            .rings()
            .flat_map(|ring| ring.windows(2))
            .filter(|w| {
                let ((x1, y1), (x2, y2)) = (w[0], w[1]);
                (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1)
            })
            .count();
        crossings % 2 == 1
    }
}

/// Reads quantised TopoJSON. The file is built in, so a malformed one panics.
fn parse(text: &str) -> Vec<Area> {
    fn list(v: &Value) -> &[Value] {
        v.as_array().expect("an array")
    }
    let pair = |v: &Value| [0, 1].map(|i| v[i].as_f64().expect("a number"));

    let file: Value = serde_json::from_str(text).expect("valid JSON");
    let scale = pair(&file["transform"]["scale"]);
    let translate = pair(&file["transform"]["translate"]);
    let arcs: Vec<Vec<(f64, f64)>> = list(&file["arcs"])
        .iter()
        .map(|arc| {
            // Each point is the step from the one before.
            let (mut x, mut y) = (0.0, 0.0);
            list(arc)
                .iter()
                .map(|step| {
                    let [dx, dy] = pair(step);
                    x += dx;
                    y += dy;
                    world_fraction(y * scale[1] + translate[1], x * scale[0] + translate[0])
                })
                .collect()
        })
        .collect();
    // Arc `!i` is arc `i` walked backwards.
    let ring = |indices: &Value| {
        let mut points = Vec::new();
        for index in list(indices) {
            let i = index.as_i64().expect("an arc index");
            if i < 0 {
                points.extend(arcs[!i as usize].iter().rev());
            } else {
                points.extend(&arcs[i as usize]);
            }
        }
        points
    };

    let mut seen = HashMap::new();
    list(&file["objects"]["neighbourhoods"]["geometries"])
        .iter()
        .map(|geometry| {
            let arcs = list(&geometry["arcs"]);
            let part = |rings: &[Value]| rings.iter().map(ring).collect();
            let parts: Vec<Vec<Ring>> = match geometry["type"].as_str() {
                Some("Polygon") => vec![part(arcs)],
                Some("MultiPolygon") => arcs.iter().map(|p| part(list(p))).collect(),
                other => panic!("unexpected geometry {other:?}"),
            };
            let (mut min, mut max) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
            for &(x, y) in parts.iter().flatten().flatten() {
                min = (min.0.min(x), min.1.min(y));
                max = (max.0.max(x), max.1.max(y));
            }
            let name = geometry["properties"]["name"].as_str().expect("a name");
            let nth = seen.entry(name).and_modify(|n| *n += 1).or_insert(1);
            Area {
                name: name.to_string(),
                key: if *nth == 1 {
                    name.to_string()
                } else {
                    format!("{name} ({nth})")
                },
                min,
                max,
                parts,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_holds_312_named_closed_areas() {
        assert_eq!(AREAS.len(), 312);
        for area in AREAS.iter() {
            assert!(!area.name.trim().is_empty());
            assert!(area.rings().next().is_some(), "{}", area.name);
            for ring in area.rings() {
                assert!(ring.len() > 3, "{}", area.name);
                assert_eq!(ring.first(), ring.last(), "{}", area.name);
            }
        }
    }

    #[test]
    fn known_places_are_in_their_area() {
        for (place, lat, lon, want) in [
            ("Alexander Nevsky", 42.6958, 23.3329, Some("Център")),
            ("the airport", 42.6952, 23.4062, Some("Летище София")),
            ("Boyana church", 42.6446, 23.2662, Some("кв. Бояна")),
            (
                "Borisova gradina",
                42.6800,
                23.3430,
                Some("Парк Борисова Градина"),
            ),
            (
                "Studentski grad",
                42.6500,
                23.3450,
                Some("ж.к. Студентски град"),
            ),
            ("Bankya", 42.7069, 23.1470, Some("гр. Банкя")),
            ("Pernik", 42.6050, 23.0300, None),
            ("Plovdiv", 42.1438, 24.7496, None),
        ] {
            assert_eq!(area_name(world_fraction(lat, lon)), want, "{place}");
        }
    }

    #[test]
    fn every_spot_in_the_city_has_exactly_one_area() {
        const STEPS: u32 = 100;
        let at = |from: f64, to: f64, i: u32| from + (to - from) * i as f64 / STEPS as f64;
        for i in 0..=STEPS {
            for j in 0..=STEPS {
                let (lat, lon) = (at(42.62, 42.76, i), at(23.22, 23.42, j));
                let world = world_fraction(lat, lon);
                let names: Vec<&str> = AREAS
                    .iter()
                    .filter(|a| a.contains(world))
                    .map(|a| a.name.as_str())
                    .collect();
                assert_eq!(names.len(), 1, "{lat}, {lon}: {names:?}");
            }
        }
    }
}
