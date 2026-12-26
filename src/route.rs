//! A* route search over the streets loaded so far. A route stops at a node whose cells
//! are not all loaded yet, so the caller can load more and plan again from there.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::cell::NodeId;
use crate::graph::{CELL_ZOOM, StreetGraph, closest_point, distance_m, node_world};
use crate::mesh::GraphFilter;
use crate::{TileId, tile_ranges, tiles_in};

/// Searches stop after settling this many nodes, to keep frames short.
pub const MAX_SEARCH_NODES: usize = 40_000;

#[derive(Debug, PartialEq)]
pub struct Route {
    /// Nodes to walk, starting with `from`.
    pub nodes: Vec<NodeId>,
    /// True when the route ends at the goal.
    pub arrives: bool,
}

/// Heap entry, ordered so the lowest estimate pops first.
struct Entry(f64, NodeId);

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}

impl Eq for Entry {}

impl PartialOrd for Entry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Entry {
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0)
    }
}

/// Shortest walk from `from` to `goal`. Ends early (arrives = false) at the first incomplete
/// node, or, when the goal is unreachable or `max_nodes` are settled, at the node closest to it.
pub fn plan_route(graph: &StreetGraph, from: NodeId, goal: NodeId, max_nodes: usize) -> Route {
    let (nodes, stop) = search(
        graph,
        &[(from, 0.0)],
        node_world(goal),
        &[goal],
        &GraphFilter::default(),
        max_nodes,
        false,
        &|_| false,
    );
    Route {
        nodes,
        arrives: stop == Stop::Arrived,
    }
}

/// Why a search ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stop {
    Arrived,
    /// Every reachable node was searched.
    NoRoute,
    /// It reached a node whose cells are not all loaded.
    Incomplete,
    /// It settled `max_nodes` nodes.
    Budget,
}

/// A world point moved onto the nearest allowed edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub at: (f64, f64),
    pub edge: (NodeId, NodeId),
}

/// A path between two snapped points, as world fractions.
#[derive(Clone, Debug, PartialEq)]
pub struct Path {
    /// Starts at the start snap; ends at the end snap only when it arrives. Empty for NoRoute.
    pub points: Vec<(f64, f64)>,
    /// Graph nodes on the path.
    pub nodes: usize,
    pub length_m: f64,
    pub stop: Stop,
    /// The last graph node walked (the incomplete one on Incomplete); None on a one-edge
    /// shortcut and on NoRoute.
    pub last: Option<NodeId>,
}

/// The z14 cells within `max_m` metres of `world`, which `snap` searches.
pub fn snap_cells(world: (f64, f64), max_m: f64) -> Vec<TileId> {
    let reach = max_m / distance_m(world, (world.0 + 1.0, world.1));
    let top_left = (world.0 - reach, world.1 - reach);
    let bottom_right = (world.0 + reach, world.1 + reach);
    tiles_in(CELL_ZOOM, tile_ranges(CELL_ZOOM, top_left, bottom_right))
}

/// The nearest point on an edge `filter` allows within `max_m` metres of `world`.
pub fn snap(
    graph: &StreetGraph,
    world: (f64, f64),
    filter: &GraphFilter,
    max_m: f64,
) -> Option<Snap> {
    snap_cells(world, max_m)
        .into_iter()
        .flat_map(|tile| graph.cell_nodes(tile))
        .flat_map(|&n| graph.links(n).map(move |link| (n, link)))
        .filter(|(_, (_, level, class))| filter.shows(*level, *class))
        .map(|(n, (m, ..))| {
            let at = closest_point(world, node_world(n), node_world(m));
            (distance_m(world, at), Snap { at, edge: (n, m) })
        })
        .filter(|(d, _)| *d <= max_m)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, snap)| snap)
}

/// Shortest path from `from` to `to` over edges `filter` allows, entering and leaving the graph
/// at the ends of their edges.
pub fn find_path(
    graph: &StreetGraph,
    from: &Snap,
    to: &Snap,
    filter: &GraphFilter,
    max_nodes: usize,
) -> Path {
    find_path_avoiding(graph, from, to, filter, max_nodes, &|_| false)
}

/// `find_path` that never enters a node `closed` holds for; from inside such nodes it may walk on
/// and out.
pub fn find_path_avoiding(
    graph: &StreetGraph,
    from: &Snap,
    to: &Snap,
    filter: &GraphFilter,
    max_nodes: usize,
    closed: &dyn Fn(NodeId) -> bool,
) -> Path {
    let (a, b) = from.edge;
    if to.edge == (a, b) || to.edge == (b, a) {
        return Path {
            points: vec![from.at, to.at],
            nodes: 0,
            length_m: distance_m(from.at, to.at),
            stop: Stop::Arrived,
            last: None,
        };
    }

    let mut seeds = vec![a, b];
    if closed(a) != closed(b) {
        seeds.retain(|&n| !closed(n));
    }
    let seed = |n| (n, distance_m(from.at, node_world(n)));
    let seeds: Vec<_> = seeds.into_iter().map(seed).collect();
    let goals = [to.edge.0, to.edge.1];
    let (nodes, stop) = search(
        graph, &seeds, to.at, &goals, filter, max_nodes, true, closed,
    );
    let mut points = Vec::new();
    if stop != Stop::NoRoute {
        points.push(from.at);
        points.extend(nodes.iter().map(|&n| node_world(n)));
        if stop == Stop::Arrived {
            points.push(to.at);
        }
    }
    let length_m = points.windows(2).map(|w| distance_m(w[0], w[1])).sum();

    let walked = !points.is_empty();
    Path {
        nodes: if walked { nodes.len() } else { 0 },
        points,
        length_m,
        stop,
        last: nodes.last().copied().filter(|_| walked),
    }
}

/// A* from `seeds` (node, starting cost) to the first of `goals`, aiming at `goal_at`, over edges
/// `filter` allows. Returns the nodes walked and why it stopped: at the goal, at the first
/// incomplete node (seeds excepted), or at the node closest to `goal_at` when the reachable graph
/// or `max_nodes` runs out. With `seed_stops`, running dry after settling an incomplete seed
/// ends there as Incomplete, since the way on may lie in its unloaded cells.
#[allow(clippy::too_many_arguments)]
fn search(
    graph: &StreetGraph,
    seeds: &[(NodeId, f64)],
    goal_at: (f64, f64),
    goals: &[NodeId],
    filter: &GraphFilter,
    max_nodes: usize,
    seed_stops: bool,
    closed: &dyn Fn(NodeId) -> bool,
) -> (Vec<NodeId>, Stop) {
    let h = |id: NodeId| distance_m(node_world(id), goal_at);
    let mut heap = BinaryHeap::new();
    let mut cost = HashMap::new();
    for &(id, c) in seeds {
        if cost.get(&id).is_none_or(|&old| c < old) {
            cost.insert(id, c);
            heap.push(Entry(c + h(id), id));
        }
    }
    let mut came: HashMap<NodeId, NodeId> = HashMap::new();
    let mut done = HashSet::new();
    let first = seeds[0].0;
    let (mut best, mut best_h) = (first, h(first));
    let mut end = None;
    // The first incomplete seed settled, for `seed_stops`.
    let mut open_seed = None;

    loop {
        if done.len() >= max_nodes {
            end = Some((best, Stop::Budget));
            break;
        }
        let Some(Entry(_, id)) = heap.pop() else {
            break;
        };
        if !done.insert(id) {
            continue;
        }

        let hid = h(id);
        if hid < best_h {
            (best, best_h) = (id, hid);
        }
        if goals.contains(&id) {
            end = Some((id, Stop::Arrived));
            break;
        }
        if !graph.is_complete(id) {
            if !seeds.iter().any(|s| s.0 == id) {
                end = Some((id, Stop::Incomplete));
                break;
            }
            if seed_stops {
                open_seed = open_seed.or(Some(id));
            }
        }

        let base = cost[&id];
        let at = node_world(id);

        for (n, level, class) in graph.links(id) {
            if !filter.shows(level, class) || (closed(n) && !closed(id)) {
                continue;
            }
            let c = base + distance_m(at, node_world(n));
            if cost.get(&n).is_none_or(|&old| c < old) {
                cost.insert(n, c);
                came.insert(n, id);
                heap.push(Entry(c + h(n), n));
            }
        }
    }

    let dry = open_seed.map_or((best, Stop::NoRoute), |seed| (seed, Stop::Incomplete));
    let (mut at, stop) = end.unwrap_or(dry);
    let mut nodes = vec![at];

    while let Some(&prev) = came.get(&at) {
        at = prev;
        nodes.push(at);
    }

    nodes.reverse();
    (nodes, stop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TileId;
    use crate::cell::{Cell, RoadClass, Way, build_cell, node_id};
    use crate::tile::{DecodedTile, Feature, Shape};

    const WEST: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    const EAST: TileId = TileId { x: 9254, ..WEST };
    const OX: i64 = 9253 * 4096;
    const OY: i64 = 6039 * 4096;

    fn n(x: i64, y: i64) -> NodeId {
        node_id(OX + x, OY + y)
    }

    fn ways(tile: TileId, list: &[&[NodeId]]) -> Cell {
        Cell {
            places: Vec::new(),
            tile,
            ways: list
                .iter()
                .map(|nodes| Way {
                    name: String::new(),
                    level: 0,
                    class: crate::cell::RoadClass::Minor,
                    nodes: nodes.to_vec(),
                })
                .collect(),
        }
    }

    fn diagonal(tile: TileId, points: [(f64, f64); 2]) -> Cell {
        let line = points
            .iter()
            .map(|&(x, y)| ((x / 4096.0) as f32, (y / 4096.0) as f32))
            .collect();
        let road = Feature {
            class: "minor".into(),
            subclass: String::new(),
            name: String::new(),
            brunnel: String::new(),
            religion: String::new(),
            rank: 0,
            layer: None,
            shape: Shape::Lines(vec![line]),
        };
        let layers = [("transportation".to_string(), vec![road])].into();
        build_cell(tile, &DecodedTile { layers })
    }

    #[test]
    fn a_line_over_the_tile_edge_shares_its_cut_node_and_routes_across() {
        // One world line from (3000, 1000) in WEST to (1000, 2000) in EAST, in each tile's units.
        let west = diagonal(WEST, [(3000.0, 1000.0), (5096.0, 2000.0)]);
        let east = diagonal(EAST, [(-1096.0, 1000.0), (1000.0, 2000.0)]);
        let west_end = *west.ways[0].nodes.last().unwrap();
        let east_start = east.ways[0].nodes[0];

        assert_eq!(west_end, east_start);
        assert_eq!(west_end, n(4096, 1524));

        let (from, goal) = (west.ways[0].nodes[0], *east.ways[0].nodes.last().unwrap());
        let mut graph = StreetGraph::default();
        graph.add_cell(west);

        let stopped = plan_route(&graph, from, goal, MAX_SEARCH_NODES);
        assert_eq!(
            stopped,
            Route {
                nodes: vec![from, west_end],
                arrives: false
            }
        );

        graph.add_cell(east);
        let route = plan_route(&graph, from, goal, MAX_SEARCH_NODES);
        assert_eq!(
            route,
            Route {
                nodes: vec![from, west_end, goal],
                arrives: true
            }
        );
    }

    #[test]
    fn picks_the_shorter_of_two_paths() {
        let (a, b) = (n(100, 100), n(300, 100));
        let (near, far) = (n(200, 120), n(200, 600));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, far, b], &[a, near, b]]));

        assert_eq!(
            plan_route(&graph, a, b, MAX_SEARCH_NODES),
            Route {
                nodes: vec![a, near, b],
                arrives: true
            }
        );
    }

    #[test]
    fn respects_the_node_budget() {
        let chain: Vec<NodeId> = (0..20).map(|i| n(100 + i * 10, 100)).collect();
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&chain]));

        let route = plan_route(&graph, chain[0], chain[19], 5);
        assert!(!route.arrives);
        assert_eq!(route.nodes, chain[..5].to_vec());
    }

    #[test]
    fn unreachable_goal_ends_at_the_closest_node() {
        let (a, b, c) = (n(100, 100), n(200, 100), n(900, 100));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, b], &[c, n(900, 200)]]));

        let route = plan_route(&graph, a, c, MAX_SEARCH_NODES);
        assert_eq!(
            route,
            Route {
                nodes: vec![a, b],
                arrives: false
            }
        );
    }

    fn classed(tile: TileId, list: &[(RoadClass, &[NodeId])]) -> Cell {
        Cell {
            places: Vec::new(),
            tile,
            ways: list
                .iter()
                .map(|&(class, nodes)| Way {
                    name: String::new(),
                    level: 0,
                    class,
                    nodes: nodes.to_vec(),
                })
                .collect(),
        }
    }

    /// `metres` north of the middle of `a`-`b`.
    fn above(a: NodeId, b: NodeId, metres: f64) -> (f64, f64) {
        let (pa, pb) = (node_world(a), node_world(b));
        let mid = ((pa.0 + pb.0) / 2.0, (pa.1 + pb.1) / 2.0);
        let per_world = distance_m(mid, (mid.0 + 1.0, mid.1));
        (mid.0, mid.1 - metres / per_world)
    }

    fn snap_all(graph: &StreetGraph, world: (f64, f64)) -> Snap {
        snap(graph, world, &GraphFilter::default(), 10.0).expect("a road in range")
    }

    fn close(a: (f64, f64), b: (f64, f64)) -> bool {
        distance_m(a, b) < 0.01
    }

    #[test]
    fn snap_picks_the_nearest_point_mid_edge() {
        let (a, b) = (n(100, 100), n(300, 100));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, b]]));
        let p = above(a, b, 5.0);

        let hit = snap(&graph, p, &GraphFilter::default(), 10.0).unwrap();
        assert!(close(hit.at, node_world(n(200, 100))), "{hit:?}");
        assert!(hit.edge == (a, b) || hit.edge == (b, a));
        assert_eq!(snap(&graph, p, &GraphFilter::default(), 3.0), None);
    }

    #[test]
    fn snap_ignores_filtered_edges() {
        let (a, b) = (n(100, 100), n(300, 100));
        let (c, d) = (n(100, 105), n(300, 105));
        let mut graph = StreetGraph::default();
        graph.add_cell(classed(
            WEST,
            &[(RoadClass::Minor, &[a, b]), (RoadClass::Footway, &[c, d])],
        ));
        let p = above(c, d, 0.5);

        let all = snap(&graph, p, &GraphFilter::default(), 10.0).unwrap();
        assert!(all.edge == (c, d) || all.edge == (d, c));

        let mut filter = GraphFilter::default();
        filter.classes[RoadClass::Footway as usize] = false;
        let minor = snap(&graph, p, &filter, 10.0).unwrap();
        assert!(minor.edge == (a, b) || minor.edge == (b, a));
        filter.classes[RoadClass::Minor as usize] = false;
        assert_eq!(snap(&graph, p, &filter, 10.0), None);
    }

    #[test]
    fn find_path_starts_and_ends_mid_edge() {
        let (a, b, c) = (n(100, 100), n(200, 100), n(300, 100));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, b, c]]));
        let from = snap_all(&graph, above(a, b, 2.0));
        let to = snap_all(&graph, above(b, c, 2.0));

        let path = find_path(
            &graph,
            &from,
            &to,
            &GraphFilter::default(),
            MAX_SEARCH_NODES,
        );
        assert_eq!(path.stop, Stop::Arrived);
        assert_eq!(path.points, vec![from.at, node_world(b), to.at]);
        assert_eq!(path.nodes, 1);
        let want = distance_m(from.at, node_world(b)) + distance_m(node_world(b), to.at);
        assert!((path.length_m - want).abs() < 1e-9);
    }

    #[test]
    fn find_path_on_one_edge_is_straight() {
        let (a, b) = (n(100, 100), n(300, 100));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, b]]));
        let from = snap_all(&graph, node_world(n(140, 102)));
        let to = snap_all(&graph, node_world(n(260, 98)));

        let path = find_path(
            &graph,
            &from,
            &to,
            &GraphFilter::default(),
            MAX_SEARCH_NODES,
        );
        assert_eq!(path.points, vec![from.at, to.at]);
        assert_eq!((path.nodes, path.stop, path.last), (0, Stop::Arrived, None));
        assert!((path.length_m - distance_m(from.at, to.at)).abs() < 1e-9);
    }

    #[test]
    fn filter_blocks_a_shortcut() {
        let (s, a, b, e) = (n(50, 100), n(100, 100), n(300, 100), n(350, 100));
        let (near, far) = (n(200, 110), n(200, 600));
        let mut graph = StreetGraph::default();
        graph.add_cell(classed(
            WEST,
            &[
                (RoadClass::Minor, &[s, a]),
                (RoadClass::Minor, &[b, e]),
                (RoadClass::Footway, &[a, near, b]),
                (RoadClass::Minor, &[a, far, b]),
            ],
        ));
        let from = snap_all(&graph, node_world(n(70, 101)));
        let to = snap_all(&graph, node_world(n(330, 101)));

        let short = find_path(
            &graph,
            &from,
            &to,
            &GraphFilter::default(),
            MAX_SEARCH_NODES,
        );
        assert_eq!(short.stop, Stop::Arrived);
        assert!(short.points.contains(&node_world(near)));

        let mut filter = GraphFilter::default();
        filter.classes[RoadClass::Footway as usize] = false;
        let long = find_path(&graph, &from, &to, &filter, MAX_SEARCH_NODES);
        assert_eq!(long.stop, Stop::Arrived);
        assert!(long.points.contains(&node_world(far)));
        assert!(long.length_m > short.length_m);

        // Without the minor detour too, nothing joins the two ends.
        filter.classes[RoadClass::Minor as usize] = false;
        let none = find_path(&graph, &from, &to, &filter, MAX_SEARCH_NODES);
        assert_eq!(none.stop, Stop::NoRoute);
        assert!(none.points.is_empty());
        assert_eq!((none.nodes, none.length_m, none.last), (0, 0.0, None));
    }

    #[test]
    fn stop_reasons() {
        let chain: Vec<NodeId> = (0..20).map(|i| n(100 + i * 10, 100)).collect();
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&chain]));
        let from = snap_all(&graph, above(chain[0], chain[1], 1.0));
        let to = snap_all(&graph, above(chain[18], chain[19], 1.0));
        let budget = find_path(&graph, &from, &to, &GraphFilter::default(), 5);
        assert_eq!(budget.stop, Stop::Budget);
        assert_eq!(budget.points[0], from.at);
        assert!(budget.points.len() > 1 && !budget.points.contains(&to.at));

        // A road over the WEST/EAST edge with only WEST loaded stops at its cut node.
        let (a, b, cut) = (n(3000, 1000), n(3500, 1000), n(4096, 1000));
        let (e, e2) = (n(4500, 1000), n(4600, 1000));
        let mut graph = StreetGraph::default();
        graph.add_cell(ways(WEST, &[&[a, b, cut]]));
        let from = snap_all(&graph, above(a, b, 1.0));
        let to = Snap {
            at: node_world(e),
            edge: (e, e2),
        };
        let path = find_path(
            &graph,
            &from,
            &to,
            &GraphFilter::default(),
            MAX_SEARCH_NODES,
        );
        assert_eq!(path.stop, Stop::Incomplete);
        assert_eq!(path.points, vec![from.at, node_world(b), node_world(cut)]);
        assert_eq!(path.nodes, 2);
        assert_eq!(path.last, Some(cut));
        assert_eq!(budget.last.map(node_world), budget.points.last().copied());
    }

    #[test]
    fn snap_cells_cross_a_cell_edge() {
        // 5 m west of WEST's east edge: 10 m reaches into EAST, 3 m does not.
        let edge = node_world(n(4096, 1000));
        let per_world = distance_m(edge, (edge.0 + 1.0, edge.1));
        let p = (edge.0 - 5.0 / per_world, edge.1);
        assert_eq!(snap_cells(p, 3.0), vec![WEST]);
        assert_eq!(snap_cells(p, 10.0), vec![WEST, EAST]);
        // The world's corner clamps instead of wrapping.
        let corner = TileId { z: 14, x: 0, y: 0 };
        assert_eq!(snap_cells((0.0, 0.0), 10.0), vec![corner]);
    }
}
