//! The street graph built from the two neighbouring Sofia fixture tiles.

use std::collections::{HashMap, HashSet, VecDeque};

use osm_walker::cell::{Cell, NodeId, RoadClass, UNITS, build_cell, node_units};
use osm_walker::graph::{StreetGraph, closest_point, distance_m, node_world};
use osm_walker::mesh::GraphFilter;
use osm_walker::route::{MAX_SEARCH_NODES, Snap, Stop, find_path, snap};
use osm_walker::{Shape, TileId, decode_tile, tile_point_to_world};

const WEST: TileId = TileId {
    z: 14,
    x: 9253,
    y: 6039,
};
const EAST: TileId = TileId { x: 9254, ..WEST };

fn cell(tile: TileId) -> (Cell, osm_walker::DecodedTile) {
    let path = format!("tests/fixtures/{}_{}_{}.pbf", tile.z, tile.x, tile.y);
    let decoded = decode_tile(std::fs::read(path).unwrap()).unwrap();
    (build_cell(tile, &decoded), decoded)
}

fn graph() -> StreetGraph {
    let mut graph = StreetGraph::default();
    graph.add_cell(cell(WEST).0);
    graph.add_cell(cell(EAST).0);
    graph
}

/// Node count of each connected component.
fn components(graph: &StreetGraph) -> Vec<usize> {
    let mut seen = HashSet::new();
    let mut sizes = Vec::new();

    for start in graph.nodes() {
        if !seen.insert(start) {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        let mut size = 0;
        while let Some(id) = queue.pop_front() {
            size += 1;
            for (n, _) in graph.neighbors(id) {
                if seen.insert(n) {
                    queue.push_back(n);
                }
            }
        }
        sizes.push(size);
    }

    sizes
}

#[test]
fn most_nodes_are_in_one_component() {
    let graph = graph();
    assert!(graph.has_cell(WEST) && graph.has_cell(EAST));
    assert!(!graph.has_cell(TileId { x: 9255, ..WEST }));
    let sizes = components(&graph);
    let share = *sizes.iter().max().unwrap() as f64 / graph.node_count() as f64;

    println!(
        "largest component: {:.1}% of {} nodes, {} components",
        share * 100.0,
        graph.node_count(),
        sizes.len()
    );
    // Measured 98.6% of 13987 nodes (55 components); the TypeScript version got 93%.
    assert!(share >= 0.95, "{share}");
}

#[test]
fn crossings_without_a_shared_vertex_get_a_node() {
    let (cell, decoded) = cell(WEST);
    let mut vertices = HashSet::new();

    for feature in &decoded.layers["transportation"] {
        if let Shape::Lines(lines) = &feature.shape {
            for &(x, y) in lines.iter().flatten() {
                vertices.insert((
                    WEST.x as i64 * 4096 + (x as f64 * UNITS).round() as i64,
                    WEST.y as i64 * 4096 + (y as f64 * UNITS).round() as i64,
                ));
            }
        }
    }

    let on_edge = |(gx, gy): (i64, i64)| gx % 4096 == 0 || gy % 4096 == 0;
    let new: HashSet<NodeId> = cell
        .ways
        .iter()
        .flat_map(|way| way.nodes.iter().copied())
        .filter(|&id| !vertices.contains(&node_units(id)) && !on_edge(node_units(id)))
        .collect();

    println!("{} crossing nodes", new.len());
    assert!(!new.is_empty());
}

#[test]
fn a_route_across_both_tiles_arrives_by_a_sane_way() {
    let graph = graph();
    let from = graph
        .nearest_node(tile_point_to_world(WEST, (0.3, 0.5)))
        .unwrap();
    let goal = graph
        .nearest_node(tile_point_to_world(EAST, (0.7, 0.5)))
        .unwrap();
    let (points, arrives) = walk(&graph, from, goal);
    let walked: f64 = points.windows(2).map(|p| distance_m(p[0], p[1])).sum();
    let straight = distance_m(node_world(from), node_world(goal));

    println!(
        "{} nodes, {walked:.0} m walked, {straight:.0} m straight",
        points.len()
    );
    assert!(arrives);
    assert!((1.0..=2.0).contains(&(walked / straight)));
}

#[test]
fn edges_carry_street_names() {
    let graph = graph();
    let mut names: HashMap<&str, usize> = HashMap::new();

    for id in graph.nodes() {
        for (_, name) in graph.neighbors(id) {
            *names.entry(name).or_default() += 1;
        }
    }

    let total: usize = names.values().sum();
    println!("{} of {total} edge directions named", total - names[""]);
    assert!(names.get("бул. Витоша").is_some_and(|&n| n > 0));
}

// ---- Junctions and edges on the real fixture tiles ----

type Pt = (f64, f64);

fn units_of(id: NodeId) -> Pt {
    let (x, y) = node_units(id);
    (x as f64, y as f64)
}

/// Where segments a-b and c-d cross strictly inside both, or None.
fn proper_cross(a: Pt, b: Pt, c: Pt, d: Pt) -> Option<Pt> {
    let r = (b.0 - a.0, b.1 - a.1);
    let s = (d.0 - c.0, d.1 - c.1);
    let den = r.0 * s.1 - r.1 * s.0;
    if den == 0.0 {
        return None;
    }
    let t = ((c.0 - a.0) * s.1 - (c.1 - a.1) * s.0) / den;
    let u = ((c.0 - a.0) * r.1 - (c.1 - a.1) * r.0) / den;
    let e = 1e-9;
    (t > e && t < 1.0 - e && u > e && u < 1.0 - e).then_some((a.0 + r.0 * t, a.1 + r.1 * t))
}

fn dist_to_segment(p: Pt, a: Pt, b: Pt) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / l2).clamp(0.0, 1.0)
    };
    (a.0 + dx * t - p.0).hypot(a.1 + dy * t - p.1)
}

/// (way, level, a, b) for every edge of the cell.
fn edges(cell: &Cell) -> Vec<(usize, i64, NodeId, NodeId)> {
    cell.ways
        .iter()
        .enumerate()
        .flat_map(|(w, way)| {
            way.nodes
                .windows(2)
                .map(move |pair| (w, way.level, pair[0], pair[1]))
        })
        .collect()
}

/// Raw transportation vertices in world units, with the levels of the features that have them.
fn raw_vertices(
    tile: TileId,
    decoded: &osm_walker::DecodedTile,
) -> HashMap<(i64, i64), HashSet<i64>> {
    let mut out: HashMap<(i64, i64), HashSet<i64>> = HashMap::new();
    for feature in &decoded.layers["transportation"] {
        let level = feature.layer.unwrap_or(match feature.brunnel.as_str() {
            "bridge" => 1,
            "tunnel" => -1,
            _ => 0,
        });
        if let Shape::Lines(lines) = &feature.shape {
            for &(x, y) in lines.iter().flatten() {
                out.entry((
                    tile.x as i64 * 4096 + (x as f64 * UNITS).round() as i64,
                    tile.y as i64 * 4096 + (y as f64 * UNITS).round() as i64,
                ))
                .or_default()
                .insert(level);
            }
        }
    }
    out
}

#[test]
fn every_same_level_crossing_in_the_fixtures_is_a_junction() {
    for tile in [WEST, EAST] {
        let (cell, _) = cell(tile);
        let edges = edges(&cell);
        let mut ways_of: HashMap<NodeId, HashSet<usize>> = HashMap::new();
        for &(w, _, a, b) in &edges {
            ways_of.entry(a).or_default().insert(w);
            ways_of.entry(b).or_default().insert(w);
        }
        let mut unjoined = Vec::new();

        for (i, s) in edges.iter().enumerate() {
            for o in &edges[i + 1..] {
                if s.1 != o.1 || s.2 == o.2 || s.2 == o.3 || s.3 == o.2 || s.3 == o.3 {
                    continue;
                }
                let Some(at) =
                    proper_cross(units_of(s.2), units_of(s.3), units_of(o.2), units_of(o.3))
                else {
                    continue;
                };
                // Joined when both ways meet at a node next to the crossing.
                let joined = ways_of.iter().any(|(&n, ways)| {
                    ways.contains(&s.0) && ways.contains(&o.0) && {
                        let p = units_of(n);
                        (p.0 - at.0).hypot(p.1 - at.1) <= 4.0
                    }
                });
                if !joined {
                    unjoined.push(at);
                }
            }
        }

        assert!(
            unjoined.is_empty(),
            "{tile:?}: unjoined crossings at {unjoined:?}"
        );
    }
}

#[test]
fn different_levels_only_share_nodes_the_tile_data_shares() {
    for tile in [WEST, EAST] {
        let (cell, decoded) = cell(tile);
        let raw = raw_vertices(tile, &decoded);
        let mut interior: HashMap<NodeId, HashSet<i64>> = HashMap::new();
        for way in &cell.ways {
            for &n in &way.nodes[1..way.nodes.len() - 1] {
                interior.entry(n).or_default().insert(way.level);
            }
        }
        let mut diff_crossings = 0;
        for (&n, levels) in &interior {
            if levels.len() > 1 {
                diff_crossings += 1;
                let from_data = raw.get(&node_units(n));
                assert!(
                    from_data.is_some_and(|l| levels.is_subset(l)),
                    "{tile:?}: node {:?} runs through levels {levels:?} but the data has {from_data:?}",
                    node_units(n)
                );
            }
        }
        println!("{tile:?}: {diff_crossings} multi-level nodes, all from the data");
    }
}

#[test]
fn no_zero_length_or_repeated_edges() {
    for tile in [WEST, EAST] {
        let (cell, _) = cell(tile);
        for way in &cell.ways {
            assert!(way.nodes.len() >= 2);
            assert!(
                way.nodes.windows(2).all(|pair| pair[0] != pair[1]),
                "{tile:?}: zero-length edge in {:?}",
                way.nodes
            );
        }
        let ox = tile.x as i64 * 4096;
        let oy = tile.y as i64 * 4096;
        for (x, y) in cell
            .ways
            .iter()
            .flat_map(|w| &w.nodes)
            .map(|&n| node_units(n))
        {
            assert!(
                (ox..=ox + 4096).contains(&x) && (oy..=oy + 4096).contains(&y),
                "{tile:?}: node outside the tile"
            );
        }
    }
}

#[test]
fn every_transportation_vertex_inside_the_tile_is_a_node() {
    for tile in [WEST, EAST] {
        let (cell, decoded) = cell(tile);
        let nodes: HashSet<(i64, i64)> = cell
            .ways
            .iter()
            .flat_map(|w| &w.nodes)
            .map(|&n| node_units(n))
            .collect();
        let ox = tile.x as i64 * 4096;
        let oy = tile.y as i64 * 4096;
        let missing: Vec<_> = raw_vertices(tile, &decoded)
            .into_keys()
            .filter(|&(x, y)| x > ox && x < ox + 4096 && y > oy && y < oy + 4096)
            .filter(|v| !nodes.contains(v))
            .collect();
        assert!(
            missing.is_empty(),
            "{tile:?}: {} vertices dropped",
            missing.len()
        );
    }
}

#[test]
fn every_line_crossing_the_shared_edge_meets_in_both_cells() {
    let edge_x = EAST.x as i64 * 4096;
    // Cut points where a way leaves the cell. Raw vertices on the edge are skipped:
    // a line that only touches the edge does not cross it.
    let crossings = |tile: TileId| -> HashSet<NodeId> {
        let (cell, decoded) = cell(tile);
        let raw = raw_vertices(tile, &decoded);
        let mut out = HashSet::new();
        for way in &cell.ways {
            for pair in way.nodes.windows(2) {
                for (a, b) in [(pair[0], pair[1]), (pair[1], pair[0])] {
                    if node_units(a).0 == edge_x
                        && node_units(b).0 != edge_x
                        && !raw.contains_key(&node_units(a))
                    {
                        out.insert(a);
                    }
                }
            }
        }
        out
    };
    let (west, east) = (crossings(WEST), crossings(EAST));
    let graph = graph();
    let y0 = WEST.y as i64 * 4096;
    // The tiles' geometry differs slightly, so some cuts snap apart; the graph links those.
    let unlinked = |ours: &HashSet<NodeId>, theirs: &HashSet<NodeId>| {
        let mut out: Vec<_> = ours
            .difference(theirs)
            .filter(|&&n| !graph.neighbors(n).any(|(m, _)| theirs.contains(&m)))
            .map(|&n| node_units(n).1 - y0)
            .collect();
        out.sort();
        out
    };
    let (only_west, only_east) = (unlinked(&west, &east), unlinked(&east, &west));

    println!(
        "{} shared edge nodes, {} linked near misses",
        west.intersection(&east).count(),
        west.difference(&east).count()
    );
    assert!(
        only_west.is_empty() && only_east.is_empty(),
        "unlinked cuts: only in west at y {only_west:?}, only in east at y {only_east:?}"
    );
}

#[test]
fn edges_on_named_streets_carry_the_name() {
    for tile in [WEST, EAST] {
        let (cell, decoded) = cell(tile);
        let ox = tile.x as f64 * 4096.0;
        let oy = tile.y as f64 * 4096.0;
        let mut named_lines: Vec<(&str, Pt, Pt)> = Vec::new();
        for feature in &decoded.layers["transportation_name"] {
            if let (Shape::Lines(lines), false) = (&feature.shape, feature.name.is_empty()) {
                for line in lines {
                    for pair in line.windows(2) {
                        let p = |(x, y): (f32, f32)| (ox + x as f64 * UNITS, oy + y as f64 * UNITS);
                        named_lines.push((&feature.name, p(pair[0]), p(pair[1])));
                    }
                }
            }
        }
        let (mut on_named, mut named, mut wrong) = (0, 0, 0);
        for way in &cell.ways {
            for pair in way.nodes.windows(2) {
                let (a, b) = (units_of(pair[0]), units_of(pair[1]));
                let names: HashSet<&str> = named_lines
                    .iter()
                    .filter(|(_, c, d)| {
                        dist_to_segment(a, *c, *d) <= 1.0 && dist_to_segment(b, *c, *d) <= 1.0
                    })
                    .map(|(n, _, _)| *n)
                    .collect();
                if names.is_empty() {
                    continue;
                }
                on_named += 1;
                if !way.name.is_empty() {
                    named += 1;
                    // An edge under 1.5 units (0.6 m) sits at a junction, on both streets.
                    let tiny = (a.0 - b.0).hypot(a.1 - b.1) < 1.5;
                    if !names.contains(way.name.as_str()) && !tiny {
                        wrong += 1;
                    }
                }
            }
        }
        let share = named as f64 / on_named as f64;
        println!(
            "{tile:?}: {named} of {on_named} edges on named streets named, {wrong} with another name"
        );
        assert_eq!(wrong, 0, "{tile:?}");
        assert!(
            share >= 0.95,
            "{tile:?}: only {:.0}% of edges on named streets carry the name",
            share * 100.0
        );
    }
}

// ---- Junction edge cases on synthetic tiles ----

fn road(brunnel: &str, layer: Option<i64>, points: &[Pt]) -> osm_walker::Feature {
    osm_walker::Feature {
        class: "minor".into(),
        subclass: String::new(),
        name: String::new(),
        brunnel: brunnel.into(),
        religion: String::new(),
        rank: 0,
        layer,
        shape: Shape::Lines(vec![
            points
                .iter()
                .map(|&(x, y)| ((x / UNITS) as f32, (y / UNITS) as f32))
                .collect(),
        ]),
    }
}

fn synthetic(roads: Vec<osm_walker::Feature>) -> Cell {
    let layers = HashMap::from([("transportation".to_string(), roads)]);
    build_cell(WEST, &osm_walker::DecodedTile { layers })
}

fn at(x: f64, y: f64) -> NodeId {
    osm_walker::cell::node_id(
        WEST.x as i64 * 4096 + x.round() as i64,
        WEST.y as i64 * 4096 + y.round() as i64,
    )
}

/// The points of the way between two nodes, and whether it arrives.
fn walk(graph: &StreetGraph, from: NodeId, to: NodeId) -> (Vec<(f64, f64)>, bool) {
    let on = |n| Snap {
        at: node_world(n),
        edge: (n, n),
    };
    let filter = GraphFilter::default();
    let mut path = find_path(graph, &on(from), &on(to), &filter, MAX_SEARCH_NODES);
    // The ends are both snaps and nodes.
    path.points.dedup();
    (path.points, path.stop == Stop::Arrived)
}

fn routes(cell: Cell, pairs: &[(Pt, Pt)]) -> Vec<bool> {
    let mut graph = StreetGraph::default();
    graph.add_cell(cell);
    pairs
        .iter()
        .map(|&(a, b)| walk(&graph, at(a.0, a.1), at(b.0, b.1)).1)
        .collect()
}

fn assert_clean(cell: &Cell) {
    for way in &cell.ways {
        assert!(
            way.nodes.windows(2).all(|p| p[0] != p[1]),
            "zero-length edge {:?}",
            way.nodes
        );
    }
}

#[test]
fn three_lines_through_one_point_meet_at_one_node() {
    let cell = synthetic(vec![
        road("", None, &[(1000.0, 2000.0), (3000.0, 2000.0)]),
        road("", None, &[(2000.0, 1000.0), (2000.0, 3000.0)]),
        road("", None, &[(1000.0, 1000.0), (3000.0, 3000.0)]),
    ]);
    assert_clean(&cell);
    let mut degree: HashMap<NodeId, HashSet<NodeId>> = HashMap::new();
    for (_, _, a, b) in edges(&cell) {
        degree.entry(a).or_default().insert(b);
        degree.entry(b).or_default().insert(a);
    }
    let junctions: Vec<_> = degree
        .iter()
        .filter(|(_, n)| n.len() > 2)
        .map(|(&id, n)| (node_units(id), n.len()))
        .collect();
    assert_eq!(junctions, vec![(node_units(at(2000.0, 2000.0)), 6)]);
}

#[test]
fn crossing_next_to_a_vertex_makes_no_tiny_edges() {
    // The horizontal road bends 0.6 units from where the vertical one crosses it.
    let cell = synthetic(vec![
        road(
            "",
            None,
            &[(1000.0, 2000.0), (2000.6, 2000.0), (3000.0, 2010.0)],
        ),
        road("", None, &[(2000.0, 1000.0), (2000.0, 3000.0)]),
    ]);
    assert_clean(&cell);
    let short = edges(&cell)
        .iter()
        .filter(|e| {
            let (a, b) = (units_of(e.2), units_of(e.3));
            (a.0 - b.0).hypot(a.1 - b.1) < 1.5
        })
        .count();
    assert_eq!(short, 0, "{:?}", cell.ways);
    assert_eq!(
        routes(
            cell,
            &[
                ((1000.0, 2000.0), (2000.0, 1000.0)),
                ((3000.0, 2010.0), (2000.0, 3000.0))
            ]
        ),
        vec![true, true]
    );
}

#[test]
fn collinear_overlapping_roads_join() {
    let cell = synthetic(vec![
        road("", None, &[(1000.0, 2000.0), (3000.0, 2000.0)]),
        road("", None, &[(2500.0, 2000.0), (3500.0, 2000.0)]),
    ]);
    assert_clean(&cell);
    assert_eq!(
        routes(cell, &[((1000.0, 2000.0), (3500.0, 2000.0))]),
        vec![true]
    );
}

#[test]
fn a_line_crossing_itself_gets_a_junction() {
    // A bow tie: the first and last segments cross at (2000, 2000).
    let cell = synthetic(vec![road(
        "",
        None,
        &[
            (1000.0, 1000.0),
            (3000.0, 3000.0),
            (3000.0, 1000.0),
            (1000.0, 3000.0),
        ],
    )]);
    assert_clean(&cell);
    let mut graph = StreetGraph::default();
    graph.add_cell(cell);
    let route = walk(&graph, at(1000.0, 1000.0), at(1000.0, 3000.0));
    let nodes = [at(1000.0, 1000.0), at(2000.0, 2000.0), at(1000.0, 3000.0)];
    assert_eq!(route, (nodes.map(node_world).to_vec(), true));
}

#[test]
fn lines_crossing_on_the_tile_edge_meet_there() {
    let cell = synthetic(vec![
        road("", None, &[(-100.0, 900.0), (100.0, 1100.0)]),
        road("", None, &[(-100.0, 1100.0), (100.0, 900.0)]),
    ]);
    // Routing through an edge node needs the west cell, so check the ways share it.
    let starts: Vec<NodeId> = cell.ways.iter().map(|w| w.nodes[0]).collect();
    assert_eq!(starts, vec![at(0.0, 1000.0), at(0.0, 1000.0)]);
}

#[test]
fn crossings_in_the_buffer_stay_out_of_the_cell() {
    // The roads cross 50 units west of the tile; inside it they are apart.
    let cell = synthetic(vec![
        road("", None, &[(-150.0, 900.0), (100.0, 1150.0)]),
        road("", None, &[(-150.0, 1100.0), (100.0, 850.0)]),
    ]);
    assert!(
        cell.ways
            .iter()
            .flat_map(|w| &w.nodes)
            .all(|&n| node_units(n).0 >= WEST.x as i64 * 4096)
    );
    assert_eq!(
        routes(cell, &[((100.0, 1150.0), (100.0, 850.0))]),
        vec![false]
    );
}

#[test]
fn a_bridge_over_a_crossing_joins_neither_road() {
    let cell = synthetic(vec![
        road("", None, &[(1000.0, 2000.0), (3000.0, 2000.0)]),
        road("", None, &[(2000.0, 1000.0), (2000.0, 3000.0)]),
        road("bridge", None, &[(1000.0, 1000.0), (3000.0, 3000.0)]),
    ]);
    assert_eq!(
        routes(
            cell,
            &[
                ((1000.0, 2000.0), (2000.0, 1000.0)),
                ((1000.0, 1000.0), (1000.0, 2000.0)),
                ((1000.0, 1000.0), (2000.0, 1000.0)),
            ]
        ),
        vec![true, false, false]
    );
}

#[test]
fn a_ground_dead_end_under_a_tunnel_middle_does_not_join() {
    let cell = synthetic(vec![
        road("tunnel", None, &[(1000.0, 2000.0), (3000.0, 2000.0)]),
        road("", None, &[(2000.0, 2000.5), (2000.0, 3000.0)]),
    ]);
    assert_eq!(
        routes(cell, &[((1000.0, 2000.0), (2000.0, 3000.0))]),
        vec![false]
    );
}

// ---- Joining cells ----

fn cell_in(tile: TileId, roads: Vec<osm_walker::Feature>, names: Vec<osm_walker::Feature>) -> Cell {
    let layers = HashMap::from([
        ("transportation".to_string(), roads),
        ("transportation_name".to_string(), names),
    ]);
    build_cell(tile, &osm_walker::DecodedTile { layers })
}

fn adjacency(graph: &StreetGraph) -> HashMap<NodeId, HashMap<NodeId, String>> {
    graph
        .nodes()
        .map(|n| {
            let links = graph.neighbors(n).map(|(m, name)| (m, name.to_string()));
            (n, links.collect())
        })
        .collect()
}

#[test]
fn cells_join_the_same_whichever_loads_first() {
    let mut west_first = StreetGraph::default();
    west_first.add_cell(cell(WEST).0);
    west_first.add_cell(cell(EAST).0);
    let mut east_first = StreetGraph::default();
    east_first.add_cell(cell(EAST).0);
    east_first.add_cell(cell(WEST).0);
    east_first.add_cell(cell(WEST).0);

    assert!(adjacency(&west_first) == adjacency(&east_first));
}

#[test]
fn a_line_through_a_tile_corner_routes_once_all_four_cells_load() {
    let south_east = TileId {
        x: WEST.x + 1,
        y: WEST.y + 1,
        ..WEST
    };
    let mut graph = StreetGraph::default();
    graph.add_cell(cell_in(
        WEST,
        vec![road("", None, &[(3900.0, 3900.0), (4296.0, 4296.0)])],
        vec![],
    ));
    graph.add_cell(cell_in(
        south_east,
        vec![road("", None, &[(-196.0, -196.0), (200.0, 200.0)])],
        vec![],
    ));
    let from = at(3900.0, 3900.0);
    let goal = at(4096.0 + 200.0, 4096.0 + 200.0);
    let corner = at(4096.0, 4096.0);

    let (points, arrives) = walk(&graph, from, goal);
    assert_eq!((arrives, points.last()), (false, Some(&node_world(corner))));

    for tile in [
        EAST,
        TileId {
            y: WEST.y + 1,
            ..WEST
        },
    ] {
        graph.add_cell(cell_in(tile, vec![], vec![]));
    }
    let nodes = [from, corner, goal].map(node_world);
    assert_eq!(walk(&graph, from, goal), (nodes.to_vec(), true));
}

#[test]
fn a_cut_that_snaps_apart_does_not_link_to_a_parallel_line() {
    // Line A crosses the edge at y 2067 in the west tile but 2065.5 in the east one (the
    // tiles' geometry differs), so its cuts snap to 2068 and 2064. Line B runs 6 units
    // away and matches exactly at 2072. A's cuts must link to each other, not to B.
    let a_west = road("", None, &[(3900.0, 2067.0), (4200.0, 2067.0)]);
    let b_west = road("", None, &[(3900.0, 2073.0), (4200.0, 2073.0)]);
    let a_east = road("", None, &[(-200.0, 2065.5), (100.0, 2065.5)]);
    let b_east = road("", None, &[(-200.0, 2073.0), (100.0, 2073.0)]);
    let mut graph = StreetGraph::default();
    graph.add_cell(cell_in(WEST, vec![a_west, b_west], vec![]));
    graph.add_cell(cell_in(EAST, vec![b_east, a_east], vec![]));

    let (a_cut_west, a_cut_east, b_cut) =
        (at(4096.0, 2068.0), at(4096.0, 2064.0), at(4096.0, 2072.0));
    let links: HashSet<NodeId> = graph.neighbors(a_cut_west).map(|(n, _)| n).collect();
    assert!(links.contains(&a_cut_east), "A's cuts are not linked");
    assert!(
        !links.contains(&b_cut),
        "A is linked to the parallel line B"
    );
}

#[test]
fn a_segment_named_by_two_pieces_of_one_street_keeps_the_name() {
    // The name layer splits one street into two features; the road segment spans both.
    let street = road("", None, &[(1000.0, 2000.0), (3000.0, 2000.0)]);
    let name = |points: &[Pt]| osm_walker::Feature {
        name: "Vitosha".into(),
        ..road("", None, points)
    };
    let names = vec![
        name(&[(1000.0, 2000.0), (2000.0, 2000.0)]),
        name(&[(2000.0, 2000.0), (3000.0, 2000.0)]),
    ];
    let cell = cell_in(WEST, vec![street], names);

    assert_eq!(cell.ways.len(), 1);
    assert_eq!(cell.ways[0].name, "Vitosha");
}

#[test]
fn links_agree_with_neighbors_and_count_edges() {
    let graph = graph();
    let mut directed = 0;
    let mut levels = HashSet::new();

    for id in graph.nodes() {
        let mut links: Vec<NodeId> = graph.links(id).map(|(n, _, _)| n).collect();
        let mut neighbors: Vec<NodeId> = graph.neighbors(id).map(|(n, _)| n).collect();
        links.sort_unstable();
        neighbors.sort_unstable();
        assert_eq!(links, neighbors);
        directed += links.len();
        levels.extend(graph.links(id).map(|(_, level, _)| level));
    }

    assert_eq!(graph.edge_count(), directed / 2);
    assert!(levels.iter().any(|&level| level != 0), "{levels:?}");
}

#[test]
fn overlay_meshes_cover_each_cells_edges_and_nodes() {
    let graph = graph();

    for tile in [WEST, EAST] {
        let nodes = graph.cell_nodes(tile);
        let edges: usize = nodes
            .iter()
            .map(|&n| graph.links(n).filter(|&(m, _, _)| n < m).count())
            .sum();
        let (vertices, indices) =
            osm_walker::mesh::build_graph_overlay(&graph, tile, &GraphFilter::default());

        assert!(nodes.len() > 1000, "{} nodes", nodes.len());
        assert_eq!(vertices.len(), 4 * edges + 7 * nodes.len());
        assert_eq!(indices.len(), 6 * edges + 18 * nodes.len());
    }
}

#[test]
fn only_nodes_on_the_outer_edges_are_incomplete() {
    let graph = graph();
    let units = UNITS as i64;
    let (left, shared, right) = (
        WEST.x as i64 * units,
        EAST.x as i64 * units,
        EAST.x as i64 * units + units,
    );
    let (top, bottom) = (WEST.y as i64 * units, WEST.y as i64 * units + units);
    let (mut shared_nodes, mut outer_nodes) = (0, 0);

    for id in graph.nodes() {
        let (x, y) = node_units(id);
        let outer = x == left || x == right || y == top || y == bottom;

        if outer {
            outer_nodes += 1;
        } else if x == shared {
            shared_nodes += 1;
        }

        assert_eq!(graph.is_complete(id), !outer, "node at {x}, {y}");
    }

    assert!(shared_nodes > 0 && outer_nodes > 0);
}

/// From an overlay mesh: each dot's centre colour and rim radius by position (bits of x, y),
/// and how many edge corners (offset 0.75 px) there are of each colour.
type Dots = HashMap<(u32, u32), ([u8; 4], f32)>;

fn overlay_parts(
    graph: &StreetGraph,
    tile: TileId,
    filter: &GraphFilter,
) -> (Dots, HashMap<[u8; 4], usize>) {
    let (vertices, _) = osm_walker::mesh::build_graph_overlay(graph, tile, filter);
    let mut dots = HashMap::new();
    let mut edge_corners = HashMap::new();

    for (i, v) in vertices.iter().enumerate() {
        let length = v.offset.length();
        if length == 0.0 {
            let rim = vertices[i + 1].offset.length();
            dots.insert(
                (v.position.x.to_bits(), v.position.y.to_bits()),
                (v.color, rim),
            );
        } else if (length - osm_walker::mesh::OVERLAY_HALF_WIDTH).abs() < 1e-4 {
            *edge_corners.entry(v.color).or_default() += 1;
        }
    }

    (dots, edge_corners)
}

fn dot_key(tile: TileId, id: NodeId) -> (u32, u32) {
    let (gx, gy) = node_units(id);
    let x = ((gx as f64 - tile.x as f64 * UNITS) / UNITS) as f32;
    let y = ((gy as f64 - tile.y as f64 * UNITS) / UNITS) as f32;
    (x.to_bits(), y.to_bits())
}

fn rgba(rgb: u32) -> [u8; 4] {
    osm_walker::style::hex(rgb).into()
}

fn level_rgba(level: i64) -> [u8; 4] {
    use osm_walker::style::{GRAPH_BRIDGE, GRAPH_GROUND, GRAPH_TUNNEL};
    rgba(match level {
        ..0 => GRAPH_TUNNEL,
        0 => GRAPH_GROUND,
        _ => GRAPH_BRIDGE,
    })
}

#[test]
fn overlay_colours_and_sizes_follow_the_graph() {
    use osm_walker::mesh::{JUNCTION_RADIUS, NODE_RADIUS};

    let graph = graph();
    let red = rgba(osm_walker::style::GRAPH_INCOMPLETE);
    let (mut junctions, mut incomplete) = (0, 0);

    for tile in [WEST, EAST] {
        let (dots, edge_corners) = overlay_parts(&graph, tile, &GraphFilter::default());
        let mut want_corners: HashMap<[u8; 4], usize> = HashMap::new();

        for &n in graph.cell_nodes(tile) {
            let links: Vec<_> = graph.links(n).collect();
            let (color, radius) = dots[&dot_key(tile, n)];
            let want_radius = if links.len() >= 3 {
                junctions += 1;
                JUNCTION_RADIUS
            } else {
                NODE_RADIUS
            };
            assert!(
                (radius - want_radius).abs() < 1e-4,
                "{n:?}: radius {radius}"
            );

            if graph.is_complete(n) {
                let level = links.iter().map(|l| l.1).min_by_key(|l| l.abs()).unwrap();
                assert_eq!(color, level_rgba(level), "{:?}", node_units(n));
            } else {
                incomplete += 1;
                assert_eq!(color, red, "{:?}", node_units(n));
            }

            for &(m, level, _) in &links {
                if n < m {
                    *want_corners.entry(level_rgba(level)).or_default() += 4;
                }
            }
        }

        assert_eq!(edge_corners, want_corners);
        assert!(
            want_corners.len() >= 2,
            "only ground edges: {want_corners:?}"
        );
    }

    assert!(
        junctions > 100 && incomplete > 10,
        "{junctions} {incomplete}"
    );
}

/// A node on the corner of four cells stays red in the first cell's mesh until the diagonal
/// cell loads too, so a loaded cell must refresh its diagonal neighbours' meshes as well.
#[test]
fn a_corner_node_turns_complete_only_with_all_four_cells() {
    use osm_walker::cell::{Way, node_id};

    let corner = node_id(EAST.x as i64 * 4096, (WEST.y as i64 + 1) * 4096);
    let inner = node_id(WEST.x as i64 * 4096 + 2000, WEST.y as i64 * 4096 + 2000);
    let red = rgba(osm_walker::style::GRAPH_INCOMPLETE);
    let empty = |tile| Cell {
        places: Vec::new(),
        tile,
        ways: Vec::new(),
    };
    let below = |tile: TileId| TileId {
        y: tile.y + 1,
        ..tile
    };

    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: WEST,
        ways: vec![Way {
            name: String::new(),
            level: 0,
            class: RoadClass::Minor,
            nodes: vec![inner, corner],
        }],
    });
    let corner_color = |graph: &StreetGraph| {
        overlay_parts(graph, WEST, &GraphFilter::default()).0[&dot_key(WEST, corner)].0
    };

    for tile in [EAST, below(WEST)] {
        graph.add_cell(empty(tile));
        assert_eq!(corner_color(&graph), red);
    }

    graph.add_cell(empty(below(EAST)));
    assert_eq!(corner_color(&graph), level_rgba(0));
}

#[test]
fn fixture_edges_carry_road_classes() {
    let graph = graph();
    let classes: HashSet<RoadClass> = graph
        .nodes()
        .flat_map(|n| graph.links(n).map(|(_, _, class)| class))
        .collect();

    for want in [RoadClass::Major, RoadClass::Minor, RoadClass::Footway] {
        assert!(classes.contains(&want), "{classes:?}");
    }
}

#[test]
fn filtered_overlays_drop_hidden_edges_and_their_lone_nodes() {
    use osm_walker::style::{GRAPH_BRIDGE, GRAPH_TUNNEL};

    let graph = graph();
    let (all, _) = osm_walker::mesh::build_graph_overlay(&graph, WEST, &GraphFilter::default());
    let ground = GraphFilter {
        levels: [false, true, false],
        ..GraphFilter::default()
    };
    let (only_ground, _) = osm_walker::mesh::build_graph_overlay(&graph, WEST, &ground);
    assert!(only_ground.len() < all.len());
    assert!(
        !only_ground
            .iter()
            .any(|v| v.color == rgba(GRAPH_BRIDGE) || v.color == rgba(GRAPH_TUNNEL))
    );

    let mut footway = GraphFilter {
        classes: [false; RoadClass::ALL.len()],
        ..GraphFilter::default()
    };
    footway.classes[RoadClass::Footway as usize] = true;
    let (dots, _) = overlay_parts(&graph, WEST, &footway);
    let with_footway: HashSet<(u32, u32)> = graph
        .cell_nodes(WEST)
        .iter()
        .filter(|&&n| graph.links(n).any(|(_, _, c)| c == RoadClass::Footway))
        .map(|&n| dot_key(WEST, n))
        .collect();

    assert!(!dots.is_empty());
    assert!(dots.keys().all(|key| with_footway.contains(key)));
    assert_eq!(dots.len(), with_footway.len());
}

#[test]
fn hovering_a_fixture_junction_and_its_longest_link() {
    use osm_walker::View;
    use osm_walker::hover::{Hover, card, hit_test};

    let graph = graph();
    let filter = GraphFilter::default();
    let screen = (800.0, 600.0);
    let junction = graph
        .cell_nodes(WEST)
        .iter()
        .copied()
        .filter(|&n| graph.links(n).count() >= 3)
        .max_by_key(|&n| graph.links(n).count())
        .unwrap();
    let view = View {
        center: node_world(junction),
        zoom: 17.0,
    }
    .snapped(screen, 1.0);
    let pixel = |n| view.world_to_screen(node_world(n), screen);

    assert_eq!(
        hit_test(&graph, &filter, &view, screen, pixel(junction)),
        Some(Hover::Node(junction))
    );

    let longest = graph
        .links(junction)
        .map(|(m, _, _)| m)
        .max_by(|&a, &b| {
            let d = |m| distance_m(node_world(junction), node_world(m));
            d(a).total_cmp(&d(b))
        })
        .unwrap();
    let (a, b) = (pixel(junction), pixel(longest));
    let middle = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    assert_eq!(
        hit_test(&graph, &filter, &view, screen, middle),
        Some(Hover::Edge(junction.min(longest), junction.max(longest)))
    );

    let card = card(&graph, &filter, &Hover::Node(junction));
    assert_eq!(card.lines.len(), graph.links(junction).count());

    // The worst case the app hits per frame: z14, every cell of the window scanned.
    let view = View {
        center: tile_point_to_world(WEST, (1.0, 0.5)),
        zoom: 14.0,
    };
    let started = std::time::Instant::now();
    for _ in 0..10 {
        hit_test(&graph, &filter, &view, screen, (400.0, 300.0));
    }
    println!("hit test at z14: {:?} each", started.elapsed() / 10);
}

/// Points 3 m north of the nodes nearest the two fixture tiles' middles: off road, but near one.
fn pathfind_points() -> ((f64, f64), (f64, f64)) {
    let graph = graph();
    let off_road = |world| {
        let at = node_world(graph.nearest_node(world).unwrap());
        (at.0, at.1 - 3.0 / distance_m(at, (at.0 + 1.0, at.1)))
    };
    (
        off_road(tile_point_to_world(WEST, (0.3, 0.5))),
        off_road(tile_point_to_world(EAST, (0.7, 0.5))),
    )
}

#[test]
fn pathfind_across_both_tiles_with_snapping() {
    let graph = graph();
    let filter = GraphFilter::default();
    let (start, end) = pathfind_points();
    let from = snap(&graph, start, &filter, 25.0).expect("a road near start");
    let to = snap(&graph, end, &filter, 25.0).expect("a road near end");
    assert!(distance_m(start, from.at) <= 25.0 && distance_m(end, to.at) <= 25.0);

    let path = find_path(&graph, &from, &to, &filter, MAX_SEARCH_NODES);
    let straight = distance_m(from.at, to.at);
    println!(
        "{} nodes, {:.0} m, {straight:.0} m straight",
        path.nodes, path.length_m
    );
    assert_eq!(path.stop, Stop::Arrived);
    assert_eq!(path.points.first(), Some(&from.at));
    assert_eq!(path.points.last(), Some(&to.at));
    assert_eq!(path.points.len(), path.nodes + 2);
    assert!((1.0..=2.0).contains(&(path.length_m / straight)));
}

#[test]
fn pathfind_filters_and_reasons() {
    let (start, end) = pathfind_points();
    let all = GraphFilter::default();

    // Only WEST loaded: the search runs into its eastern edge.
    let mut west = StreetGraph::default();
    west.add_cell(cell(WEST).0);
    let full = graph();
    let from = snap(&west, start, &all, 25.0).unwrap();
    let to = snap(&full, end, &all, 25.0).unwrap();
    let partial = find_path(&west, &from, &to, &all, MAX_SEARCH_NODES);
    assert_eq!(partial.stop, Stop::Incomplete);
    assert!(partial.length_m > 0.0 && partial.points[0] == from.at);

    let mut no_levels = all;
    no_levels.levels = [false; 3];
    assert_eq!(snap(&full, start, &no_levels, 25.0), None);

    // Rail only, between a fixture rail network that never leaves the loaded tiles and another
    // rail line: the search runs out of rail without reaching it.
    let mut rail = GraphFilter {
        classes: [false; RoadClass::ALL.len()],
        ..all
    };
    rail.classes[RoadClass::Rail as usize] = true;
    let nets = filtered_components(&full, &rail);
    let closed = nets
        .iter()
        .find(|net| net.iter().all(|&id| full.is_complete(id)))
        .expect("a rail network inside the fixture");
    let other = nets.iter().find(|net| !net.contains(&closed[0])).unwrap();
    let from = snap(&full, node_world(closed[0]), &rail, 25.0).unwrap();
    let to = snap(&full, node_world(other[0]), &rail, 25.0).unwrap();
    assert!(closed.contains(&from.edge.0) && other.contains(&to.edge.0));
    let path = find_path(&full, &from, &to, &rail, MAX_SEARCH_NODES);
    assert_eq!(path.stop, Stop::NoRoute);
    assert!(path.points.is_empty());
    assert_eq!((path.nodes, path.length_m), (0, 0.0));
}

/// The nodes of each connected component over the edges `filter` allows.
fn filtered_components(graph: &StreetGraph, filter: &GraphFilter) -> Vec<Vec<NodeId>> {
    let mut seen = HashSet::new();
    let mut nets = Vec::new();
    let mut starts: Vec<NodeId> = graph.nodes().collect();
    starts.sort_unstable();
    for start in starts {
        if !graph.links(start).any(|(_, l, c)| filter.shows(l, c)) || !seen.insert(start) {
            continue;
        }
        let mut net = vec![start];
        let mut queue = VecDeque::from([start]);
        while let Some(id) = queue.pop_front() {
            for (n, l, c) in graph.links(id) {
                if filter.shows(l, c) && seen.insert(n) {
                    net.push(n);
                    queue.push_back(n);
                }
            }
        }
        nets.push(net);
    }
    nets
}

#[test]
fn pathfind_budget_stops_with_a_partial_path_on_the_fixtures() {
    let graph = graph();
    let all = GraphFilter::default();
    let (start, end) = pathfind_points();
    let from = snap(&graph, start, &all, 25.0).unwrap();
    let to = snap(&graph, end, &all, 25.0).unwrap();

    let path = find_path(&graph, &from, &to, &all, 50);
    assert_eq!(path.stop, Stop::Budget);
    assert_eq!(path.points[0], from.at);
    assert_eq!(path.points.len(), path.nodes + 1);
    assert!(path.length_m > 0.0 && !path.points.contains(&to.at));
}

fn way(class: RoadClass, nodes: &[NodeId]) -> osm_walker::cell::Way {
    osm_walker::cell::Way {
        name: String::new(),
        level: 0,
        class,
        nodes: nodes.to_vec(),
    }
}

/// A WEST node `x`, `y` z18 pixels from the cell's corner.
fn west(x: i64, y: i64) -> NodeId {
    osm_walker::cell::node_id(
        WEST.x as i64 * UNITS as i64 + x,
        WEST.y as i64 * UNITS as i64 + y,
    )
}

#[test]
fn pathfind_leaves_by_the_cheaper_end_of_the_goal_edge() {
    // The goal sits near d on edge c-d. c is reached first, but going on via d is shorter.
    let (s, a) = (west(100, 100), west(200, 100));
    let (c, d) = (west(1200, 100), west(1200, 1100));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: WEST,
        ways: vec![
            way(RoadClass::Minor, &[s, a]),
            way(RoadClass::Minor, &[a, c]),
            way(RoadClass::Minor, &[c, d]),
            way(RoadClass::Minor, &[a, d]),
        ],
    });
    let all = GraphFilter::default();
    let from = snap(&graph, node_world(west(150, 100)), &all, 5.0).unwrap();
    let to = snap(&graph, node_world(west(1200, 1050)), &all, 5.0).unwrap();

    let path = find_path(&graph, &from, &to, &all, MAX_SEARCH_NODES);
    assert_eq!(path.stop, Stop::Arrived);
    assert_eq!(
        path.points,
        vec![from.at, node_world(a), node_world(d), to.at]
    );
    let via_d = distance_m(from.at, node_world(a))
        + distance_m(node_world(a), node_world(d))
        + distance_m(node_world(d), to.at);
    assert!((path.length_m - via_d).abs() < 1e-6);
}

#[test]
fn snap_finds_a_road_in_the_neighbouring_cell() {
    // A road 6 px inside WEST; the point is 20 px into EAST (about 12 m away).
    let (a, b) = (west(4090, 1000), west(4090, 1200));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: WEST,
        ways: vec![way(RoadClass::Minor, &[a, b])],
    });
    let point = node_world(west(4096 + 20, 1100));
    let all = GraphFilter::default();

    let hit = snap(&graph, point, &all, 25.0).expect("the WEST road");
    assert!(distance_m(hit.at, node_world(west(4090, 1100))) < 0.01);
    let gap = distance_m(point, hit.at);
    assert_eq!(snap(&graph, point, &all, gap - 0.5), None);
}

#[test]
fn closest_point_clamps_to_the_segment() {
    let (a, b) = ((0.0, 0.0), (10.0, 0.0));
    assert_eq!(closest_point((4.0, 3.0), a, b), (4.0, 0.0));
    assert_eq!(closest_point((-5.0, 1.0), a, b), a);
    assert_eq!(closest_point((15.0, -1.0), a, b), b);
    assert_eq!(closest_point((3.0, 3.0), a, a), a);
}

#[test]
fn a_start_edge_into_an_unloaded_cell_stops_there_not_no_route() {
    // The start snaps onto a-cut, where cut sits on the edge to EAST, which is not loaded. The end
    // is two cells east, so the only way on is through EAST.
    let (a, cut) = (west(3000, 1000), west(4096, 1000));
    let (e, e2) = (west(8500, 1000), west(8600, 1000));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: WEST,
        ways: vec![way(RoadClass::Minor, &[a, cut])],
    });
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: TileId {
            x: WEST.x + 2,
            ..WEST
        },
        ways: vec![way(RoadClass::Minor, &[e, e2])],
    });
    assert!(!graph.is_complete(cut));
    let all = GraphFilter::default();
    let from = snap(&graph, node_world(west(3500, 1003)), &all, 25.0).unwrap();
    let to = snap(&graph, node_world(e), &all, 25.0).unwrap();

    let path = find_path(&graph, &from, &to, &all, MAX_SEARCH_NODES);
    assert_eq!(path.stop, Stop::Incomplete, "{path:?}");
    assert_eq!(path.points.last(), Some(&node_world(cut)));
}

/// The app's start point, Sofia centre.
fn sofia_start() -> (f64, f64) {
    osm_walker::world_fraction(42.6977, 23.3219)
}

#[test]
fn nodes_within_keeps_only_nodes_in_the_radius() {
    let graph = graph();
    let start = sofia_start();

    let near = graph.nodes_within(start, 1000.0);
    assert!(!near.is_empty());
    assert!(near.len() < graph.node_count());
    for &id in &near {
        assert!(distance_m(node_world(id), start) <= 1000.0);
    }
    assert_eq!(graph.nodes_within(start, 1e9).len(), graph.node_count());
    assert!(graph.nodes_within(start, 0.0).len() <= 1);
}

#[test]
fn spawn_cells_around_the_start_include_the_fixture_tile() {
    let cells = osm_walker::route::snap_cells(sofia_start(), 1000.0);
    assert!(cells.contains(&WEST), "{cells:?}");
    assert!((4..=9).contains(&cells.len()), "{cells:?}");
}

#[test]
fn a_walker_arrives_across_both_fixture_tiles() {
    use osm_walker::pathfind::CellState;
    use osm_walker::walker::{SPEED_MPS, State, Walker, walkable};

    let graph = graph();
    let walkable_near = |world| {
        graph
            .nodes()
            .filter(|&n| walkable(&graph, n))
            .min_by(|&a, &b| {
                let d = |n| distance_m(node_world(n), world);
                d(a).total_cmp(&d(b))
            })
            .unwrap()
    };
    let from = walkable_near(tile_point_to_world(WEST, (0.3, 0.5)));
    let goal = walkable_near(tile_point_to_world(EAST, (0.7, 0.5)));
    // The two fixture cells are in; every other tile fails to load.
    let state = |t| {
        if graph.has_cell(t) {
            CellState::InGraph
        } else {
            CellState::Failed
        }
    };

    let mut walker = Walker::new(from);
    walker.update(&graph, state, 0.0, |_, _| Some(goal));
    assert!(walker.update(&graph, state, 0.0, |_, _| None).is_empty());
    let length = walker.remaining_m().expect("a route that arrives");

    let dt = 0.1;
    let mut elapsed = 0.0;
    while matches!(walker.state, State::Walking { .. }) {
        walker.update(&graph, state, dt, |_, _| None);
        elapsed += dt;
        assert!(elapsed < 1000.0, "never arrived");
    }
    println!("{length:.0} m in {elapsed:.1} s");
    assert_eq!(walker.at, goal);
    assert_eq!(walker.position(), node_world(goal));
    assert!(
        (elapsed - length / SPEED_MPS).abs() <= dt + 1e-9,
        "{elapsed} s for {length} m"
    );
    assert!(length > distance_m(node_world(from), node_world(goal)));
}

/// Where both ends of a rail edge also have a street, the walker routes around the rail (or gives
/// up on the goal), never along it.
#[test]
fn a_walker_never_takes_a_rail_shortcut() {
    use osm_walker::cell::node_id;
    use osm_walker::pathfind::CellState;
    use osm_walker::walker::{State, Walker, walkable};

    let graph = graph();
    let state = |t| {
        if graph.has_cell(t) {
            CellState::InGraph
        } else {
            CellState::Failed
        }
    };
    let rail_pairs: Vec<(NodeId, NodeId)> = graph
        .nodes()
        .flat_map(|a| graph.links(a).map(move |(b, _, class)| (a, b, class)))
        .filter(|&(a, b, class)| {
            a < b && class == RoadClass::Rail && walkable(&graph, a) && walkable(&graph, b)
        })
        .map(|(a, b, _)| (a, b))
        .take(10)
        .collect();
    assert!(!rail_pairs.is_empty(), "no rail edge between two streets");

    let to_node = |(x, y): (f64, f64)| {
        let size = 2f64.powi(14) * UNITS;
        node_id((x * size).round() as i64, (y * size).round() as i64)
    };
    let mut arrived = 0;
    for (a, b) in rail_pairs {
        let mut walker = Walker::new(a);
        walker.update(&graph, state, 0.0, |_, _| Some(b));
        for _ in 0..10 {
            if !matches!(walker.state, State::Searching { .. }) {
                break;
            }
            walker.update(&graph, state, 0.0, |_, _| None);
        }
        let State::Walking { path, .. } = &walker.state else {
            continue;
        };
        arrived += 1;
        let mut nodes: Vec<NodeId> = path.points.iter().map(|&p| to_node(p)).collect();
        // The start snap and the start node are the same point.
        nodes.dedup();
        assert_eq!((nodes[0], *nodes.last().unwrap()), (a, b));
        for w in nodes.windows(2) {
            let units = (node_units(w[0]), node_units(w[1]));
            let edge = graph.edge(w[0], w[1]);
            assert!(edge.is_some(), "no edge {units:?}");
            assert_ne!(edge.unwrap().2, RoadClass::Rail, "walked rail {units:?}");
        }
    }
    assert!(arrived > 0, "no rail pair had a street route to check");
}

#[test]
fn a_cell_keeps_the_places_around_it() {
    let (cell, _) = cell(WEST);
    let names: HashSet<&str> = cell.places.iter().map(|p| p.name.as_str()).collect();
    assert!(
        names.contains("Център") && names.contains("ж.к. Сердика"),
        "{names:?}"
    );
    // The same place from both tiles lands on one grid point.
    let graph = graph();
    let centre = cell.places.iter().find(|p| p.name == "Център").unwrap();
    let (east, _) = self::cell(EAST);
    assert!(east.places.contains(centre));
    assert_eq!(
        graph.nearest_place(node_world(centre.at), 1.0),
        Some("Център")
    );
    assert_eq!(graph.nearest_place((0.0, 0.0), 2000.0), None);
}
