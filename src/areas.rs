//! Sofia municipality's neighbourhoods, villages, parks and zones: which area a point is in and
//! the outline of several together. An area is known by its index into `AREAS` everywhere.
//! Each is also an entity, whose components hold what the editor decides about it (`conditions`).

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use serde_json::Value;

use crate::entity::EntityId;
use crate::world_fraction;

#[derive(Debug)]
pub struct Area {
    /// The built-in name; `World::area_name` is the one to show.
    pub name: String,
    /// The area's identity, which never changes: `name`, with " (2)" on the second area of the same name.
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
    LazyLock::new(|| parse(include_str!("../assets/data/areas/areas.topojson")));

/// Bounding box corners of all `AREAS`, north-west and south-east.
static BOUNDS: LazyLock<((f64, f64), (f64, f64))> = LazyLock::new(|| {
    let (min, max) = (AREAS[0].min, AREAS[0].max);
    AREAS.iter().fold((min, max), |(min, max), area| {
        let min = (min.0.min(area.min.0), min.1.min(area.min.1));
        (min, (max.0.max(area.max.0), max.1.max(area.max.1)))
    })
});

/// The point nearest to `world` in the box around Sofia municipality.
pub fn clamp_to_sofia(world: (f64, f64)) -> (f64, f64) {
    let (min, max) = *BOUNDS;
    (world.0.clamp(min.0, max.0), world.1.clamp(min.1, max.1))
}

/// For each of `AREAS`, the areas it shares a border line with; a shared corner is not enough.
pub static NEIGHBOURS: LazyLock<Vec<HashSet<usize>>> = LazyLock::new(|| {
    let mut lines: HashMap<_, usize> = HashMap::new();
    let mut neighbours = vec![HashSet::new(); AREAS.len()];
    for (i, area) in AREAS.iter().enumerate() {
        for w in area.rings().flat_map(|ring| ring.windows(2)) {
            let line = line(w[0], w[1]);
            if let Some(&other) = lines.get(&line) {
                if other != i {
                    neighbours[i].insert(other);
                    neighbours[other].insert(i);
                }
            } else {
                lines.insert(line, i);
            }
        }
    }
    neighbours
});

/// The index of the area with this key.
pub fn index_of(key: &str) -> Option<usize> {
    AREAS.iter().position(|area| area.key == key)
}

/// The entity of `AREAS[area]`. Its ID comes from the key, as that never changes: an FNV-1a hash, cut to
/// stay below the IDs of all other entities, which are times.
pub fn id_of(area: usize) -> EntityId {
    let hash = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    let hash = AREAS[area].key.bytes().fold(0xcbf2_9ce4_8422_2325, hash);
    EntityId(hash >> 24)
}

/// The border of one or more areas, in world fractions.
#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    /// Bounding box corners, north-west and south-east.
    pub min: (f64, f64),
    pub max: (f64, f64),
    /// Closed rings, holes and separate parts among them in no order: the inside is even-odd.
    pub rings: Vec<Ring>,
}

impl Outline {
    pub fn contains(&self, world: (f64, f64)) -> bool {
        contains(self.rings.iter(), self.min, self.max, world)
    }

    /// The border's segments.
    pub fn lines(&self) -> impl Iterator<Item = &[(f64, f64)]> {
        self.rings.iter().flat_map(|ring| ring.windows(2))
    }
}

/// The outline of `areas` (indices into `AREAS`, each once) as one shape: no border that two of
/// them share. They may be any areas, also ones that don't touch.
pub fn outline(areas: &[usize]) -> Outline {
    let lines = || {
        let rings = areas.iter().flat_map(|&i| AREAS[i].rings());
        let lines = rings.flat_map(|ring| ring.windows(2));
        lines.map(|w| (w[0], w[1])).filter(|(a, b)| a != b)
    };
    // A line that two areas share is no border, and neither is one that an area walks out and
    // back: only lines walked an odd number of times are, which is even-odd too.
    let mut border = HashSet::new();
    for (a, b) in lines() {
        if !border.remove(&line(a, b)) {
            border.insert(line(a, b));
        }
    }

    let mut next: HashMap<_, Vec<(f64, f64)>> = HashMap::new();
    let mut starts = Vec::new();
    let (mut min, mut max) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for (a, b) in lines().filter(|&(a, b)| border.contains(&line(a, b))) {
        next.entry(bits(a)).or_default().push(b);
        next.entry(bits(b)).or_default().push(a);
        starts.push(a);
        min = (min.0.min(a.0).min(b.0), min.1.min(a.1).min(b.1));
        max = (max.0.max(a.0).max(b.0), max.1.max(a.1).max(b.1));
    }
    // Takes a line from `at` that no ring has yet.
    let mut step = |at: (f64, f64)| {
        let ends = next.get_mut(&bits(at))?;
        while let Some(to) = ends.pop() {
            if border.remove(&line(at, to)) {
                return Some(to);
            }
        }
        None
    };
    let mut rings = Vec::new();
    for start in starts {
        // An even number of lines meet at every point, so every walk ends where it began. Where
        // rings touch, any way on is right.
        while let Some(mut at) = step(start) {
            let mut ring = vec![start, at];
            while at != start {
                at = step(at).expect("areas have closed rings");
                ring.push(at);
            }
            rings.push(ring);
        }
    }
    Outline { min, max, rings }
}

/// Triangles that fill `area`, in world fractions.
pub fn triangles(area: &Area) -> Vec<[(f64, f64); 3]> {
    let size = (area.max.0 - area.min.0, area.max.1 - area.min.1);
    let mut triangles = Vec::new();
    for part in &area.parts {
        let points: Vec<(f64, f64)> = part.iter().flatten().copied().collect();
        // As shares of the box: areas are tiny in world fractions.
        let flat: Vec<f64> = points
            .iter()
            .flat_map(|p| [(p.0 - area.min.0) / size.0, (p.1 - area.min.1) / size.1])
            .collect();
        let mut end = 0;
        let mut holes = Vec::new();
        for ring in part {
            if end > 0 {
                holes.push(end);
            }
            end += ring.len();
        }
        let corners = earcutr::earcut(&flat, &holes, 2).unwrap_or_default();
        triangles.extend(
            corners
                .as_chunks::<3>()
                .0
                .iter()
                .map(|t| [points[t[0]], points[t[1]], points[t[2]]]),
        );
    }
    triangles
}

/// A point as a key: the areas share their border points to the bit.
fn bits(point: (f64, f64)) -> (u64, u64) {
    (point.0.to_bits(), point.1.to_bits())
}

/// The line between two points as a key, the same in both directions.
pub fn line(a: (f64, f64), b: (f64, f64)) -> [(u64, u64); 2] {
    let mut ends = [bits(a), bits(b)];
    ends.sort_unstable();
    ends
}

/// Even-odd over all rings, so holes and separate parts need no special case.
fn contains<'a>(
    rings: impl Iterator<Item = &'a Ring>,
    min: (f64, f64),
    max: (f64, f64),
    (x, y): (f64, f64),
) -> bool {
    if x < min.0 || x > max.0 || y < min.1 || y > max.1 {
        return false;
    }
    let crossings = rings
        .flat_map(|ring| ring.windows(2))
        .filter(|w| {
            let ((x1, y1), (x2, y2)) = (w[0], w[1]);
            (y1 > y) != (y2 > y) && x < x1 + (y - y1) / (y2 - y1) * (x2 - x1)
        })
        .count();
    crossings % 2 == 1
}

impl Area {
    pub fn rings(&self) -> impl Iterator<Item = &Ring> {
        self.parts.iter().flatten()
    }

    pub fn contains(&self, world: (f64, f64)) -> bool {
        contains(self.rings(), self.min, self.max, world)
    }

    /// How much of the map it covers, without its holes; only good for comparing areas.
    pub fn size(&self) -> f64 {
        let ring = |ring: &Ring| {
            let (x, y) = ring[0];
            let twice =
                |w: &[(f64, f64)]| (w[0].0 - x) * (w[1].1 - y) - (w[1].0 - x) * (w[0].1 - y);
            ring.windows(2).map(twice).sum::<f64>().abs() / 2.0
        };
        let part = |rings: &Vec<Ring>| {
            let holes = rings[1..].iter().map(ring).sum::<f64>();
            ring(&rings[0]) - holes
        };
        self.parts.iter().map(part).sum()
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
    list(&file["objects"]["areas"]["geometries"])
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
            let world = world_fraction(lat, lon);
            let area = AREAS.iter().find(|area| area.contains(world));
            assert_eq!(area.map(|a| a.name.as_str()), want, "{place}");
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

    #[test]
    fn a_point_outside_sofia_moves_to_the_edge_of_its_box() {
        for area in AREAS.iter() {
            for &point in area.rings().flatten() {
                assert_eq!(clamp_to_sofia(point), point, "{}", area.name);
            }
        }
        let (min, max) = *BOUNDS;
        let plovdiv = world_fraction(42.1438, 24.7496);
        assert_eq!(clamp_to_sofia(plovdiv), max);
        let pernik = world_fraction(42.6050, 23.0300);
        assert_eq!(clamp_to_sofia(pernik), (min.0, pernik.1));
    }

    /// A repeatable random number under `n`.
    fn random(seed: &mut u64, n: usize) -> usize {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) % n as u64) as usize
    }

    #[test]
    fn an_outline_is_the_border_of_its_areas_as_one_shape() {
        let mut seed = 1;
        let all = || 0..AREAS.len();
        // One area, a few anywhere, many (with enclaves and touching corners), one and everything
        // around it, that ring without its middle, and all.
        let mut sets: Vec<Vec<usize>> = vec![all().collect(), vec![0]];
        for size in [2, 5, 40, 150, 290] {
            let mut left: Vec<usize> = all().collect();
            let set = (0..size).map(|_| left.swap_remove(random(&mut seed, left.len())));
            sets.push(set.collect());
        }
        for _ in 0..4 {
            let middle = random(&mut seed, AREAS.len());
            let corners: HashSet<_> = AREAS[middle].rings().flatten().map(|&p| bits(p)).collect();
            let touches = |&i: &usize| {
                let mut points = AREAS[i].rings().flatten();
                points.any(|&p| corners.contains(&bits(p)))
            };
            let group: Vec<usize> = all().filter(touches).collect();
            sets.push(group.iter().copied().filter(|&i| i != middle).collect());
            sets.push(group);
        }

        let mut touching = 0;
        for set in sets {
            let outline = outline(&set);
            let mut lines = HashSet::new();
            let mut corners = HashSet::new();
            for ring in &outline.rings {
                assert!(ring.len() > 3);
                assert_eq!(ring.first(), ring.last());
            }
            for w in outline.lines() {
                assert!(
                    lines.insert(line(w[0], w[1])),
                    "a line is in twice: {set:?}"
                );
                touching += !corners.insert(bits(w[0])) as usize;
            }

            // The border is exactly the lines walked an odd number of times.
            let mut left = lines;
            for i in &set {
                let rings = AREAS[*i].rings().flat_map(|ring| ring.windows(2));
                for w in rings.filter(|w| w[0] != w[1]) {
                    let line = line(w[0], w[1]);
                    if !left.remove(&line) {
                        left.insert(line);
                    }
                }
            }
            assert!(
                left.is_empty(),
                "a shared line is left or a border is missing: {set:?}"
            );

            let (min, max) = *BOUNDS;
            let mut inside = 0;
            for i in 0..1500 {
                // Everywhere, and close to the set's own border.
                let (min, max) = if i % 2 == 0 {
                    (min, max)
                } else {
                    let area = &AREAS[set[random(&mut seed, set.len())]];
                    (area.min, area.max)
                };
                let mut share = || random(&mut seed, 1 << 24) as f64 / (1 << 24) as f64;
                let x = min.0 + share() * (max.0 - min.0);
                let y = min.1 + share() * (max.1 - min.1);
                let want = set.iter().any(|&i| AREAS[i].contains((x, y)));
                assert_eq!(outline.contains((x, y)), want, "{x}, {y} in {set:?}");
                inside += want as usize;
            }
            assert!(inside > 50 && inside < 1500, "{inside}");
        }
        assert!(touching > 0, "no set has rings that touch");
    }

    #[test]
    fn the_size_leaves_out_the_holes() {
        let square = |x: f64, w: f64| vec![(x, x), (x + w, x), (x + w, x + w), (x, x + w), (x, x)];
        let area = Area {
            name: String::new(),
            key: String::new(),
            min: (0.0, 0.0),
            max: (9.0, 9.0),
            parts: vec![
                vec![square(0.0, 4.0), square(1.0, 2.0)],
                vec![square(8.0, 1.0)],
            ],
        };
        assert_eq!(area.size(), 16.0 - 4.0 + 1.0);
    }
}
