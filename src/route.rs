//! A* route search over the streets loaded so far. A route stops at a node whose cells
//! are not all loaded yet, so the caller can load more and plan again from there.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap, HashSet};

use crate::cell::NodeId;
use crate::graph::{StreetGraph, distance_m, node_world};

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
    let goal_at = node_world(goal);
    let h = |id: NodeId| distance_m(node_world(id), goal_at);
    let mut heap = BinaryHeap::from([Entry(h(from), from)]);
    let mut cost = HashMap::from([(from, 0.0)]);
    let mut came: HashMap<NodeId, NodeId> = HashMap::new();
    let mut done = HashSet::new();
    let (mut best, mut best_h) = (from, h(from));
    let mut end = None;

    while done.len() < max_nodes {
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
        if id == goal {
            end = Some((id, true));
            break;
        }
        if id != from && !graph.is_complete(id) {
            end = Some((id, false));
            break;
        }

        let base = cost[&id];
        let at = node_world(id);

        for (n, _) in graph.neighbors(id) {
            let c = base + distance_m(at, node_world(n));
            if cost.get(&n).is_none_or(|&old| c < old) {
                cost.insert(n, c);
                came.insert(n, id);
                heap.push(Entry(c + h(n), n));
            }
        }
    }

    let (mut at, arrives) = end.unwrap_or((best, false));
    let mut nodes = vec![at];

    while at != from {
        at = came[&at];
        nodes.push(at);
    }

    nodes.reverse();
    Route { nodes, arrives }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TileId;
    use crate::cell::{Cell, Way, build_cell, node_id};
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
}
