//! Turns the `transportation` lines of one z14 tile into one street graph cell.
//!
//! Tiles carry no OSM node ids, so a node's id is its position on a world grid of
//! 4096 units per z14 tile (z18 pixels): the same point gets the same id in every
//! tile. Lines are clipped at the tile's edge and the cut point is snapped along the
//! edge, so both neighbours agree on it. Tiles drop the shared vertex where streets
//! cross without bending, so crossings and near misses at the same level are joined here.

use std::collections::HashMap;

use crate::tile::{DecodedTile, Shape};
use crate::{TileId, tile::Point};

/// Units per z14 tile: z18 pixels, about 0.4 m in Sofia.
pub const UNITS: f64 = 4096.0;
/// Edge cuts are rounded to this many units along the edge (about 2 m), so neighbours meet.
const SNAP: f64 = 4.0;
/// How close (in units, about 0.6 m) a node must be to a segment to be joined onto it.
const JOIN_TOL: f64 = 1.5;
/// Bucket size of the segment grid used to find nearby pairs.
const GRID: f64 = 64.0;

pub type NodeId = u64;

/// A node at world grid units `(gx, gy)`; both stay below 2^26.
pub fn node_id(gx: i64, gy: i64) -> NodeId {
    ((gx as u64) << 32) | (gy as u64 & 0xffff_ffff)
}

pub fn node_units(id: NodeId) -> (i64, i64) {
    ((id >> 32) as i64, (id & 0xffff_ffff) as i64)
}

/// The debug overlay's road groups: OpenMapTiles `class` values, with paths split by `subclass`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RoadClass {
    Major,
    Minor,
    Service,
    Track,
    Rail,
    Other,
    Footway,
    Steps,
    Cycleway,
    Pedestrian,
    Bridleway,
    Corridor,
    Platform,
    Path,
}

impl RoadClass {
    /// Every group, in UI order; a group's index here is its `as usize`.
    pub const ALL: [RoadClass; 14] = [
        RoadClass::Major,
        RoadClass::Minor,
        RoadClass::Service,
        RoadClass::Track,
        RoadClass::Rail,
        RoadClass::Other,
        RoadClass::Footway,
        RoadClass::Steps,
        RoadClass::Cycleway,
        RoadClass::Pedestrian,
        RoadClass::Bridleway,
        RoadClass::Corridor,
        RoadClass::Platform,
        RoadClass::Path,
    ];

    /// UI text, also the group's key in the debug config file.
    pub fn label(self) -> &'static str {
        match self {
            RoadClass::Major => "Major",
            RoadClass::Minor => "Minor",
            RoadClass::Service => "Service",
            RoadClass::Track => "Track",
            RoadClass::Rail => "Rail/transit",
            RoadClass::Other => "Other",
            RoadClass::Footway => "Footway",
            RoadClass::Steps => "Steps",
            RoadClass::Cycleway => "Cycleway",
            RoadClass::Pedestrian => "Pedestrian",
            RoadClass::Bridleway => "Bridleway",
            RoadClass::Corridor => "Corridor",
            RoadClass::Platform => "Platform",
            RoadClass::Path => "Path",
        }
    }

    /// The group of a `transportation` feature; ramps (`_link`) and `_construction` go with their road.
    pub fn of(class: &str, subclass: &str) -> RoadClass {
        let class = class.strip_suffix("_construction").unwrap_or(class);
        let class = class.strip_suffix("_link").unwrap_or(class);
        match class {
            "motorway" | "trunk" | "primary" | "secondary" | "tertiary" => RoadClass::Major,
            "minor" => RoadClass::Minor,
            "service" => RoadClass::Service,
            "track" => RoadClass::Track,
            "rail" | "transit" => RoadClass::Rail,
            "path" => match subclass {
                "footway" => RoadClass::Footway,
                "steps" => RoadClass::Steps,
                "cycleway" => RoadClass::Cycleway,
                "pedestrian" => RoadClass::Pedestrian,
                "bridleway" => RoadClass::Bridleway,
                "corridor" => RoadClass::Corridor,
                "platform" => RoadClass::Platform,
                _ => RoadClass::Path,
            },
            _ => RoadClass::Other,
        }
    }
}

/// A run of street with one name at one level, as consecutive node ids.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    pub name: String,
    pub level: i64,
    pub class: RoadClass,
    pub nodes: Vec<NodeId>,
}

/// A named area point (OpenMapTiles `place`: neighbourhood, suburb, town…) on the node grid.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Place {
    pub name: String,
    pub at: NodeId,
}

pub struct Cell {
    pub tile: TileId,
    pub ways: Vec<Way>,
    /// The tile's places, with those in its buffer up to about a tile past its edges.
    pub places: Vec<Place>,
}

/// The tile's named `place` points of the area classes, buffer included.
fn places(tile: TileId, decoded: &DecodedTile) -> Vec<Place> {
    const AREAS: [&str; 7] = [
        "neighbourhood",
        "quarter",
        "suburb",
        "hamlet",
        "village",
        "town",
        "city",
    ];
    let mut out = Vec::new();
    for feature in decoded.layers.get("place").into_iter().flatten() {
        let Shape::Points(points) = &feature.shape else {
            continue;
        };
        if feature.name.is_empty() || !AREAS.contains(&feature.class.as_str()) {
            continue;
        }
        for &(x, y) in points {
            let gx = tile.x as i64 * UNITS as i64 + (x as f64 * UNITS).round() as i64;
            let gy = tile.y as i64 * UNITS as i64 + (y as f64 * UNITS).round() as i64;
            if gx >= 0 && gy >= 0 {
                out.push(Place {
                    name: feature.name.clone(),
                    at: node_id(gx, gy),
                });
            }
        }
    }
    out
}

type Pt = (f64, f64);
/// (way index, segment index) -> the points (t along it, node) it is cut at.
type Splits = HashMap<(usize, usize), Vec<(f64, NodeId)>>;

pub fn build_cell(tile: TileId, decoded: &DecodedTile) -> Cell {
    let names = Names::new(decoded);
    let mut ways = Vec::new();

    for feature in decoded.layers.get("transportation").into_iter().flatten() {
        let Shape::Lines(lines) = &feature.shape else {
            continue;
        };
        // shortcut: ways of different levels that share a vertex (or round onto the same unit) join there, rarely a false junction; upgrade by keying nodes on level too.
        let level = feature.layer.unwrap_or(match feature.brunnel.as_str() {
            "bridge" => 1,
            "tunnel" => -1,
            _ => 0,
        });

        let class = RoadClass::of(&feature.class, &feature.subclass);

        for line in lines {
            add_line(line, tile, level, class, &names, &mut ways);
        }
    }

    let ways = join_crossings(ways, tile);
    let ways = join_dead_ends(ways, tile);

    Cell {
        tile,
        ways,
        places: places(tile, decoded),
    }
}

fn units(point: Point) -> Pt {
    (point.0 as f64 * UNITS, point.1 as f64 * UNITS)
}

fn origin(tile: TileId) -> (i64, i64) {
    (tile.x as i64 * UNITS as i64, tile.y as i64 * UNITS as i64)
}

fn id_at(tile: TileId, p: Pt) -> NodeId {
    let (ox, oy) = origin(tile);
    node_id(ox + p.0.round() as i64, oy + p.1.round() as i64)
}

fn local(tile: TileId, id: NodeId) -> Pt {
    let (ox, oy) = origin(tile);
    let (gx, gy) = node_units(id);
    ((gx - ox) as f64, (gy - oy) as f64)
}

/// Named `transportation_name` segments in tile units, bucketed by GRID for nearby lookups.
struct Names {
    /// (name, a, b) per segment.
    segments: Vec<(String, Pt, Pt)>,
    grid: HashMap<(i64, i64), Vec<usize>>,
}

impl Names {
    fn new(decoded: &DecodedTile) -> Names {
        let mut names = Names {
            segments: Vec::new(),
            grid: HashMap::new(),
        };
        let features = decoded.layers.get("transportation_name");

        for feature in features.into_iter().flatten() {
            let Shape::Lines(lines) = &feature.shape else {
                continue;
            };
            if feature.name.is_empty() {
                continue;
            }

            for line in lines {
                for pair in line.windows(2) {
                    let (a, b) = (units(pair[0]), units(pair[1]));
                    let bbox = (
                        a.0.min(b.0) - JOIN_TOL,
                        a.1.min(b.1) - JOIN_TOL,
                        a.0.max(b.0) + JOIN_TOL,
                        a.1.max(b.1) + JOIN_TOL,
                    );
                    for cell in buckets(bbox) {
                        names
                            .grid
                            .entry(cell)
                            .or_default()
                            .push(names.segments.len());
                    }
                    names.segments.push((feature.name.clone(), a, b));
                }
            }
        }

        names
    }

    /// Street names with a line within JOIN_TOL of `p`, and how close.
    fn near(&self, p: Pt) -> HashMap<&str, f64> {
        let mut out: HashMap<&str, f64> = HashMap::new();

        for &s in self
            .grid
            .get(&(bucket(p.0), bucket(p.1)))
            .into_iter()
            .flatten()
        {
            let (name, a, b) = &self.segments[s];
            let d = dist(foot(p, *a, *b).1, p);
            if d <= JOIN_TOL && out.get(name.as_str()).is_none_or(|&old| d < old) {
                out.insert(name, d);
            }
        }

        out
    }

    /// The closest street name segment a-b runs along (lines with that name lie on both
    /// ends and the middle), or "". Names, not lines, are matched because the name layer
    /// splits one street into several lines. The middle keeps a street that crosses a
    /// segment's ends out.
    fn of(&self, a: Pt, b: Pt) -> &str {
        let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
        let (near_a, near_b, near_mid) = (self.near(a), self.near(b), self.near(mid));

        near_a
            .iter()
            .filter_map(|(&name, da)| Some((da + near_b.get(name)? + near_mid.get(name)?, name)))
            .min_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(y.1)))
            .map_or("", |(_, name)| name)
    }
}

/// Adds the parts of `line` inside the tile as ways, one per run of same-named segments.
fn add_line(
    line: &[Point],
    tile: TileId,
    level: i64,
    class: RoadClass,
    names: &Names,
    ways: &mut Vec<Way>,
) {
    let mut run: Vec<NodeId> = Vec::new();
    let mut run_name = String::new();
    let mut flush = |run: &mut Vec<NodeId>, name: &str| {
        if run.len() >= 2 {
            ways.push(Way {
                name: name.to_string(),
                level,
                class,
                nodes: std::mem::take(run),
            });
        }
        run.clear();
    };

    for pair in line.windows(2) {
        let (p, q) = (units(pair[0]), units(pair[1]));
        let Some((c, d)) = clip(p, q) else {
            flush(&mut run, &run_name);
            continue;
        };
        let node = |cut: Pt, end: Pt| id_at(tile, if cut == end { cut } else { snap_to_edge(cut) });
        let (a, b) = (node(c, p), node(d, q));

        if a == b {
            continue;
        }

        let name = names.of(c, d);

        if run.last() != Some(&a) || name != run_name {
            flush(&mut run, &run_name);
            run.push(a);
            run_name = name.to_string();
        }

        run.push(b);
    }

    flush(&mut run, &run_name);
}

/// The part of segment p-q inside the tile square 0..UNITS (Liang-Barsky), or None.
fn clip(p: Pt, q: Pt) -> Option<(Pt, Pt)> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);

    for (den, num) in [(-dx, p.0), (dx, UNITS - p.0), (-dy, p.1), (dy, UNITS - p.1)] {
        if den == 0.0 {
            if num < 0.0 {
                return None;
            }
            continue;
        }

        let t = num / den;

        if den < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }

        if t0 > t1 {
            return None;
        }
    }

    let at = |t: f64| (p.0 + dx * t, p.1 + dy * t);

    Some((
        if t0 > 0.0 { at(t0) } else { p },
        if t1 < 1.0 { at(t1) } else { q },
    ))
}

/// A point moved onto the nearest tile edge, its position along the edge rounded to SNAP.
fn snap_to_edge(p: Pt) -> Pt {
    let side = |v: f64| {
        if v.abs() < (v - UNITS).abs() {
            0.0
        } else {
            UNITS
        }
    };
    let along = |v: f64| (v / SNAP).round() * SNAP;
    let dx = p.0.abs().min((p.0 - UNITS).abs());
    let dy = p.1.abs().min((p.1 - UNITS).abs());

    if dx <= dy {
        (side(p.0), along(p.1))
    } else {
        (along(p.0), side(p.1))
    }
}

/// How far along segment a-b (0..1, clamped) the point closest to p is, and that point.
fn foot(p: Pt, a: Pt, b: Pt) -> (f64, Pt) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;

    if l2 == 0.0 {
        return (0.0, a);
    }

    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0);

    (t, (a.0 + dx * t, a.1 + dy * t))
}

fn dist(a: Pt, b: Pt) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn bucket(v: f64) -> i64 {
    (v / GRID).floor() as i64
}

/// Where segments a-b and c-d cross strictly between their ends, or None (parallel too).
fn cross(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let r = (b.0 - a.0, b.1 - a.1);
    let s = (d.0 - c.0, d.1 - c.1);
    let den = r.0 * s.1 - r.1 * s.0;

    if den == 0.0 {
        return None;
    }

    let t = ((c.0 - a.0) * s.1 - (c.1 - a.1) * s.0) / den;
    let u = ((c.0 - a.0) * r.1 - (c.1 - a.1) * r.0) / den;

    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then_some((a.0 + r.0 * t, a.1 + r.1 * t))
}

struct Segment {
    way: usize,
    index: usize,
    level: i64,
    ends: (NodeId, NodeId),
    a: Pt,
    b: Pt,
    /// Bounding box widened by JOIN_TOL: min x, min y, max x, max y.
    bbox: (f64, f64, f64, f64),
}

fn segments(ways: &[Way], tile: TileId) -> Vec<Segment> {
    let mut out = Vec::new();

    for (way, w) in ways.iter().enumerate() {
        for (index, pair) in w.nodes.windows(2).enumerate() {
            let (a, b) = (local(tile, pair[0]), local(tile, pair[1]));
            out.push(Segment {
                way,
                index,
                level: w.level,
                ends: (pair[0], pair[1]),
                a,
                b,
                bbox: (
                    a.0.min(b.0) - JOIN_TOL,
                    a.1.min(b.1) - JOIN_TOL,
                    a.0.max(b.0) + JOIN_TOL,
                    a.1.max(b.1) + JOIN_TOL,
                ),
            });
        }
    }

    out
}

fn buckets(bbox: (f64, f64, f64, f64)) -> impl Iterator<Item = (i64, i64)> {
    (bucket(bbox.0)..=bucket(bbox.2))
        .flat_map(move |x| (bucket(bbox.1)..=bucket(bbox.3)).map(move |y| (x, y)))
}

/// Joins same-level segments that cross, or where one's vertex lies on the other, with no shared node.
fn join_crossings(ways: Vec<Way>, tile: TileId) -> Vec<Way> {
    let segs = segments(&ways, tile);
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();

    for (s, seg) in segs.iter().enumerate() {
        for cell in buckets(seg.bbox) {
            grid.entry(cell).or_default().push(s);
        }
    }

    let mut splits = Splits::new();
    // Cuts segment `s` at vertex `p` (node `id`) when the vertex lies on its inside.
    let onto = |splits: &mut Splits, p: Pt, id: NodeId, s: &Segment| {
        let (t, f) = foot(p, s.a, s.b);
        let hit = t > 0.0 && t < 1.0 && dist(f, p) <= JOIN_TOL;
        if hit {
            splits.entry((s.way, s.index)).or_default().push((t, id));
        }
        hit
    };

    for (&cell, list) in &grid {
        for (x, &i) in list.iter().enumerate() {
            for &j in &list[x + 1..] {
                let (s, o) = (&segs[i], &segs[j]);
                let lx = s.bbox.0.max(o.bbox.0);
                let ly = s.bbox.1.max(o.bbox.1);

                // Boxes apart, or the pair is tried in the bucket where their overlap starts.
                if lx > s.bbox.2.min(o.bbox.2) || ly > s.bbox.3.min(o.bbox.3) {
                    continue;
                }
                if (bucket(lx), bucket(ly)) != cell || s.level != o.level {
                    continue;
                }
                let (ia, ib) = s.ends;
                let (ic, id) = o.ends;
                if ia == ic || ia == id || ib == ic || ib == id {
                    continue;
                }
                if onto(&mut splits, s.a, ia, o)
                    || onto(&mut splits, s.b, ib, o)
                    || onto(&mut splits, o.a, ic, s)
                    || onto(&mut splits, o.b, id, s)
                {
                    continue;
                }
                let Some(at) = cross(s.a, s.b, o.a, o.b) else {
                    continue;
                };
                let node = id_at(tile, at);
                let m = local(tile, node);
                splits
                    .entry((s.way, s.index))
                    .or_default()
                    .push((foot(m, s.a, s.b).0, node));
                splits
                    .entry((o.way, o.index))
                    .or_default()
                    .push((foot(m, o.a, o.b).0, node));
            }
        }
    }

    split(ways, splits)
}

/// Joins dead ends that stop within JOIN_TOL of another segment onto it. Bridge and
/// tunnel ends may touch down on any level; a ground dead end only joins its own level
/// or the end of another way. Tile-edge cut points are not dead ends.
fn join_dead_ends(ways: Vec<Way>, tile: TileId) -> Vec<Way> {
    let mut degree: HashMap<NodeId, usize> = HashMap::new();
    let mut level_of: HashMap<NodeId, i64> = HashMap::new();
    let mut class_of: HashMap<NodeId, RoadClass> = HashMap::new();

    for way in &ways {
        for pair in way.nodes.windows(2) {
            for &n in pair {
                *degree.entry(n).or_default() += 1;
                level_of.insert(n, way.level);
                class_of.insert(n, way.class);
            }
        }
    }

    let on_edge = |p: Pt| p.0 == 0.0 || p.1 == 0.0 || p.0 == UNITS || p.1 == UNITS;
    let mut grid: HashMap<(i64, i64), Vec<NodeId>> = HashMap::new();

    for (&n, &d) in &degree {
        let p = local(tile, n);
        if d == 1 && !on_edge(p) {
            grid.entry((bucket(p.0), bucket(p.1))).or_default().push(n);
        }
    }

    // dead end -> (distance, way, segment, t)
    let mut best: HashMap<NodeId, (f64, usize, usize, f64)> = HashMap::new();

    for seg in segments(&ways, tile) {
        let last = ways[seg.way].nodes.len() - 2;

        for cell in buckets(seg.bbox) {
            for &n in grid.get(&cell).into_iter().flatten() {
                if n == seg.ends.0 || n == seg.ends.1 {
                    continue;
                }
                let p = local(tile, n);
                let (t, f) = foot(p, seg.a, seg.b);
                let d = dist(f, p);
                let way_end = (t < 0.01 && seg.index == 0) || (t > 0.99 && seg.index == last);
                let level = level_of[&n];
                let allowed = level == seg.level || level != 0 || way_end;

                if allowed && d <= JOIN_TOL && best.get(&n).is_none_or(|b| d < b.0) {
                    best.insert(n, (d, seg.way, seg.index, t));
                }
            }
        }
    }

    let mut splits = Splits::new();
    let mut links = Vec::new();

    for (n, (_, way, index, t)) in best {
        if t < 0.01 || t > 0.99 {
            // Next to the segment's end: just link to it.
            let end = ways[way].nodes[if t < 0.5 { index } else { index + 1 }];
            links.push(Way {
                name: String::new(),
                level: level_of[&n],
                class: class_of[&n],
                nodes: vec![n, end],
            });
        } else {
            splits.entry((way, index)).or_default().push((t, n));
        }
    }

    let mut ways = split(ways, splits);
    ways.extend(links);
    ways
}

/// The ways with each segment cut at its splits, in order along it.
fn split(ways: Vec<Way>, mut splits: Splits) -> Vec<Way> {
    if splits.is_empty() {
        return ways;
    }

    ways.into_iter()
        .enumerate()
        .map(|(w, way)| {
            let mut nodes = vec![way.nodes[0]];

            for (i, &end) in way.nodes[1..].iter().enumerate() {
                if let Some(cuts) = splits.get_mut(&(w, i)) {
                    cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
                    for &(_, id) in cuts.iter() {
                        if Some(&id) != nodes.last() && id != end {
                            nodes.push(id);
                        }
                    }
                }
                nodes.push(end);
            }

            Way { nodes, ..way }
        })
        .collect()
}

/// Each node's neighbours in the cell.
#[cfg(test)]
fn degrees(cell: &Cell) -> HashMap<NodeId, std::collections::HashSet<NodeId>> {
    let mut out: HashMap<NodeId, std::collections::HashSet<NodeId>> = HashMap::new();
    for way in &cell.ways {
        for pair in way.nodes.windows(2) {
            out.entry(pair[0]).or_default().insert(pair[1]);
            out.entry(pair[1]).or_default().insert(pair[0]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::StreetGraph;
    use crate::route::plan_route;
    use crate::tile::Feature;

    const TILE: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    fn road(class: &str, brunnel: &str, layer: Option<i64>, points: &[(f64, f64)]) -> Feature {
        named(class, brunnel, layer, "", points)
    }

    fn named(
        class: &str,
        brunnel: &str,
        layer: Option<i64>,
        name: &str,
        points: &[(f64, f64)],
    ) -> Feature {
        let line = points
            .iter()
            .map(|&(x, y)| ((x / UNITS) as f32, (y / UNITS) as f32))
            .collect();
        Feature {
            class: class.into(),
            subclass: String::new(),
            name: name.into(),
            brunnel: brunnel.into(),
            religion: String::new(),
            rank: 0,
            layer,
            shape: Shape::Lines(vec![line]),
        }
    }

    fn cell_of(roads: Vec<Feature>) -> Cell {
        cell_with_names(roads, Vec::new())
    }

    fn cell_with_names(roads: Vec<Feature>, names: Vec<Feature>) -> Cell {
        let layers = HashMap::from([
            ("transportation".to_string(), roads),
            ("transportation_name".to_string(), names),
        ]);
        build_cell(TILE, &DecodedTile { layers })
    }

    fn at(x: f64, y: f64) -> NodeId {
        id_at(TILE, (x, y))
    }

    fn connected(cell: Cell, from: (f64, f64), to: (f64, f64)) -> bool {
        let mut graph = StreetGraph::default();
        graph.add_cell(cell);
        plan_route(&graph, at(from.0, from.1), at(to.0, to.1), 1000).arrives
    }

    /// Two roads crossing at (2000, 2000) with no shared vertex.
    fn plus(a: Feature, b: Feature) -> Cell {
        cell_of(vec![a, b])
    }

    const H: [(f64, f64); 2] = [(1000.0, 2000.0), (3000.0, 2000.0)];
    const V: [(f64, f64); 2] = [(2000.0, 1000.0), (2000.0, 3000.0)];

    #[test]
    fn plus_without_shared_node_gets_one_junction() {
        let cell = plus(road("minor", "", None, &H), road("minor", "", None, &V));
        let degrees = degrees(&cell);
        let junctions: Vec<_> = degrees.iter().filter(|(_, n)| n.len() == 4).collect();

        assert_eq!(junctions.len(), 1);
        assert_eq!(*junctions[0].0, at(2000.0, 2000.0));

        let mut graph = StreetGraph::default();
        graph.add_cell(cell);
        let route = plan_route(&graph, at(1000.0, 2000.0), at(2000.0, 1000.0), 1000);
        assert!(route.arrives);
        assert_eq!(
            route.nodes,
            vec![at(1000.0, 2000.0), at(2000.0, 2000.0), at(2000.0, 1000.0)]
        );
    }

    #[test]
    fn levels_decide_whether_crossings_join() {
        let cases = [
            // (horizontal, vertical, joined)
            ((None, ""), (None, "bridge"), false),
            ((Some(1), "bridge"), (Some(1), "bridge"), true),
            ((Some(1), ""), (None, "bridge"), true),
            ((Some(2), "bridge"), (Some(1), "bridge"), false),
            ((None, "tunnel"), (Some(-1), ""), true),
        ];

        for ((hl, hb), (vl, vb), joined) in cases {
            let cell = plus(road("minor", hb, hl, &H), road("minor", vb, vl, &V));
            assert_eq!(
                connected(cell, H[0], V[0]),
                joined,
                "{hl:?} {hb} vs {vl:?} {vb}"
            );
        }
    }

    #[test]
    fn rail_crossing_a_road_at_ground_joins() {
        let cell = plus(road("minor", "", None, &H), road("rail", "", None, &V));
        assert!(connected(cell, H[0], V[0]));
    }

    #[test]
    fn t_junction_just_off_a_segment_joins() {
        let stem = road("minor", "", None, &[(2000.0, 2001.2), (2000.0, 3000.0)]);
        let cell = cell_of(vec![road("minor", "", None, &H), stem]);
        let degrees = degrees(&cell);

        assert_eq!(degrees[&at(2000.0, 2001.2)].len(), 3);
        assert!(connected(cell, H[0], (2000.0, 3000.0)));
    }

    #[test]
    fn t_junction_at_another_ways_end_links() {
        // Ground dead end 1 unit from the far end of a bridge: its end, so they link.
        let bridge = road(
            "minor",
            "bridge",
            None,
            &[(1000.0, 2000.0), (2000.0, 2000.0)],
        );
        let stem = road("minor", "", None, &[(2001.0, 2000.0), (2001.0, 3000.0)]);
        assert!(connected(
            cell_of(vec![bridge, stem]),
            (1000.0, 2000.0),
            (2001.0, 3000.0)
        ));
    }

    #[test]
    fn polyline_corner_on_another_segment_joins() {
        let corner = road(
            "minor",
            "",
            None,
            &[(1500.0, 1000.0), (2000.0, 2000.0), (2500.0, 1000.0)],
        );
        let cell = cell_of(vec![road("minor", "", None, &H), corner]);
        assert!(connected(cell, H[0], (1500.0, 1000.0)));
    }

    #[test]
    fn bridge_end_landing_mid_segment_joins() {
        let bridge = road(
            "minor",
            "bridge",
            None,
            &[(2000.0, 1000.0), (2000.0, 2000.5)],
        );
        let cell = cell_of(vec![road("minor", "", None, &H), bridge]);
        assert!(connected(cell, H[0], (2000.0, 1000.0)));
    }

    #[test]
    fn ground_dead_end_under_a_bridge_middle_does_not_join() {
        let bridge = road("minor", "bridge", None, &H);
        let stem = road("minor", "", None, &[(2000.0, 2000.5), (2000.0, 3000.0)]);
        assert!(!connected(
            cell_of(vec![bridge, stem]),
            H[0],
            (2000.0, 3000.0)
        ));
    }

    #[test]
    fn tile_edge_cut_points_are_not_dead_ends() {
        // A road ending on the west edge 1 unit from another one crossing the edge: not joined.
        let a = road("minor", "", None, &[(-100.0, 1000.0), (100.0, 1000.0)]);
        let b = road(
            "minor",
            "",
            None,
            &[(0.0, 1001.0), (0.0, 1400.0), (100.0, 1400.0)],
        );
        let cell = cell_of(vec![a, b]);
        assert!(!degrees(&cell).values().any(|n| n.len() > 2));
    }

    #[test]
    fn names_reach_edges() {
        let roads = vec![road("minor", "", None, &H), road("minor", "", None, &V)];
        let names = vec![named("minor", "", None, "Vitosha", &H)];
        let cell = cell_with_names(roads, names);
        let mut graph = StreetGraph::default();
        graph.add_cell(cell);
        let names: Vec<_> = graph
            .neighbors(at(2000.0, 2000.0))
            .map(|(_, n)| n)
            .collect();

        assert_eq!(names.iter().filter(|n| **n == "Vitosha").count(), 2);
        assert_eq!(names.iter().filter(|n| n.is_empty()).count(), 2);
    }

    #[test]
    fn clip_keeps_inside_and_cuts_at_edges() {
        assert_eq!(clip((1.0, 2.0), (3.0, 4.0)), Some(((1.0, 2.0), (3.0, 4.0))));
        assert_eq!(clip((-10.0, 5.0), (-1.0, 5.0)), None);
        assert_eq!(
            clip((-100.0, 100.0), (100.0, 100.0)),
            Some(((0.0, 100.0), (100.0, 100.0)))
        );
        assert_eq!(
            clip((4000.0, 0.0), (4200.0, 200.0)),
            Some(((4000.0, 0.0), (4096.0, 96.0)))
        );
        // Diagonal through the corner region misses the tile.
        assert_eq!(clip((-10.0, 5.0), (5.0, -10.0)), None);
        // Along an edge stays.
        assert_eq!(
            clip((0.0, -5.0), (0.0, 5.0)),
            Some(((0.0, 0.0), (0.0, 5.0)))
        );
    }

    #[test]
    fn snap_to_edge_picks_nearest_edge_and_rounds_along_it() {
        assert_eq!(snap_to_edge((0.0, 101.3)), (0.0, 100.0));
        assert_eq!(snap_to_edge((4095.9, 2002.1)), (4096.0, 2004.0));
        assert_eq!(snap_to_edge((1001.0, 0.2)), (1000.0, 0.0));
        assert_eq!(snap_to_edge((3.0, 4096.0)), (4.0, 4096.0));
    }

    #[test]
    fn road_class_groups_every_class() {
        use RoadClass::*;
        let cases = [
            ("motorway", "", Major),
            ("trunk_link", "", Major),
            ("primary", "", Major),
            ("secondary_construction", "", Major),
            ("tertiary_link", "", Major),
            ("minor", "", Minor),
            ("minor_construction", "", Minor),
            ("service", "", Service),
            ("track", "", Track),
            ("rail", "", Rail),
            ("transit", "", Rail),
            ("path", "footway", Footway),
            ("path", "steps", Steps),
            ("path", "cycleway", Cycleway),
            ("path", "pedestrian", Pedestrian),
            ("path", "bridleway", Bridleway),
            ("path", "corridor", Corridor),
            ("path", "platform", Platform),
            ("path", "path", Path),
            ("path", "", Path),
            ("path_construction", "steps", Steps),
            ("ferry", "", Other),
            ("busway", "", Other),
            ("raceway", "", Other),
        ];
        for (class, subclass, want) in cases {
            assert_eq!(RoadClass::of(class, subclass), want, "{class} {subclass}");
        }

        let labels: std::collections::HashSet<_> = RoadClass::ALL.map(RoadClass::label).into();
        assert_eq!(labels.len(), RoadClass::ALL.len());
        for (i, class) in RoadClass::ALL.into_iter().enumerate() {
            assert_eq!(class as usize, i);
        }
    }

    #[test]
    fn ways_and_dead_end_links_carry_their_class() {
        let mut steps = road("path", "", None, &[(2000.0, 2001.0), (2000.0, 3000.0)]);
        steps.subclass = "steps".into();
        // A ground dead end 1 unit past the end of a bridge links to its end.
        let bridge = road(
            "primary",
            "bridge",
            None,
            &[(1000.0, 2000.0), (2000.0, 2000.0)],
        );
        let stem = road("track", "", None, &[(2001.0, 2500.0), (2001.0, 2000.0)]);
        let cell = cell_of(vec![bridge, stem]);
        let link = cell
            .ways
            .iter()
            .find(|w| w.nodes == [at(2001.0, 2000.0), at(2000.0, 2000.0)]);
        assert_eq!(link.map(|w| w.class), Some(RoadClass::Track));
        assert!(cell.ways.iter().any(|w| w.class == RoadClass::Major));

        let cell = cell_of(vec![road("minor", "", None, &H), steps]);
        let classes: Vec<_> = cell.ways.iter().map(|w| w.class).collect();
        assert!(classes.contains(&RoadClass::Minor) && classes.contains(&RoadClass::Steps));
    }

    #[test]
    fn node_id_round_trips() {
        let (gx, gy) = (9253 * 4096 + 17, 6039 * 4096 + 4096);
        assert_eq!(node_units(node_id(gx, gy)), (gx, gy));
    }
}
