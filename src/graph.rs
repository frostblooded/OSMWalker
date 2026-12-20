//! The walkable street network, built from cells (one z14 tile each).

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};

use crate::TileId;
use crate::cell::{Cell, NodeId, Place, RoadClass, UNITS, node_units};

/// Equator length in metres.
const EARTH_CIRCUMFERENCE_M: f64 = 40_075_016.7;
/// The zoom of the tiles cells are built from.
pub const CELL_ZOOM: u8 = 14;
/// Neighbouring tiles cut the same line at slightly different points (their geometry
/// differs a little), so unmatched cuts this close on a shared edge are linked.
const EDGE_MATCH: f64 = 6.0;

/// A node on its cell's boundary, with the level, name and class of its way.
type EdgeNode = (NodeId, i64, String, RoadClass);

/// Node ids are already well spread positions, so one multiply hashes them; SipHash made
/// merging a cell and building its debug overlay several ms slower in debug builds.
#[derive(Default)]
struct NodeHasher(u64);

impl Hasher for NodeHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.0 = (self.0.rotate_left(8) ^ byte as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0 ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

type NodeMap<V> = HashMap<NodeId, V, BuildHasherDefault<NodeHasher>>;

#[derive(Default)]
pub struct StreetGraph {
    /// node -> neighbour -> (street name, "" when unnamed; level; class group).
    adjacency: NodeMap<NodeMap<(String, i64, RoadClass)>>,
    cells: HashSet<TileId>,
    /// Loaded cell -> its way nodes, sorted, once each.
    cell_nodes: HashMap<TileId, Vec<NodeId>>,
    /// Entries in `adjacency`, two per edge.
    directed_links: usize,
    /// Loaded cell -> its nodes on the cell boundary.
    edges: HashMap<TileId, Vec<EdgeNode>>,
    /// Every loaded cell's places, once each.
    places: HashSet<Place>,
}

impl StreetGraph {
    /// Adds a cell's ways in both directions and marks the cell loaded. Re-adding is harmless.
    pub fn add_cell(&mut self, cell: Cell) {
        for way in &cell.ways {
            for pair in way.nodes.windows(2) {
                if pair[0] != pair[1] {
                    self.link(pair[0], pair[1], &way.name, way.level, way.class);
                    self.link(pair[1], pair[0], &way.name, way.level, way.class);
                }
            }
        }

        let tile = cell.tile;
        self.places.extend(cell.places);
        let mut nodes: Vec<NodeId> = cell.ways.iter().flat_map(|way| way.nodes.clone()).collect();
        nodes.sort_unstable();
        nodes.dedup();
        self.cell_nodes.insert(tile, nodes);
        let (ox, oy) = (tile.x as i64 * UNITS as i64, tile.y as i64 * UNITS as i64);
        let on_boundary = |(x, y): (i64, i64)| {
            x == ox || y == oy || x == ox + UNITS as i64 || y == oy + UNITS as i64
        };
        let edges: Vec<EdgeNode> = cell
            .ways
            .iter()
            .flat_map(|way| way.nodes.iter().map(move |&n| (n, way)))
            .filter(|&(n, _)| on_boundary(node_units(n)))
            .map(|(n, way)| (n, way.level, way.name.clone(), way.class))
            .collect();

        for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            let next = TileId {
                x: (tile.x as i64 + dx) as u32,
                y: (tile.y as i64 + dy) as u32,
                ..tile
            };
            if let Some(theirs) = self.edges.get(&next).cloned() {
                // Both directions, so the links do not depend on which cell loads first.
                self.link_near_misses(&edges, &theirs);
                self.link_near_misses(&theirs, &edges);
            }
        }

        self.edges.insert(tile, edges);
        self.cells.insert(tile);
    }

    /// Links each node of `ours` with no exact copy in `theirs` to the nearest node of
    /// `theirs` at its level within EDGE_MATCH units. Only nodes on the shared edge are
    /// that close, as the two cells only touch there.
    fn link_near_misses(&mut self, ours: &[EdgeNode], theirs: &[EdgeNode]) {
        let our_ids: HashSet<NodeId> = ours.iter().map(|e| e.0).collect();
        let their_ids: HashSet<NodeId> = theirs.iter().map(|e| e.0).collect();
        // Near misses pair only with near misses: a cut matched exactly is another line.
        let unmatched: Vec<&EdgeNode> = theirs.iter().filter(|e| !our_ids.contains(&e.0)).collect();

        for (n, level, name, class) in ours {
            if their_ids.contains(n) {
                continue;
            }
            let (x, y) = node_units(*n);
            let nearest = unmatched
                .iter()
                .filter(|e| e.1 == *level)
                .map(|e| {
                    let (ex, ey) = node_units(e.0);
                    (((ex - x) as f64).hypot((ey - y) as f64), e)
                })
                .filter(|(d, _)| *d <= EDGE_MATCH)
                // Ties go to the same street name.
                .min_by(|a, b| {
                    a.0.total_cmp(&b.0)
                        .then((a.1.2 != *name).cmp(&(b.1.2 != *name)))
                });

            if let Some((_, (m, _, their_name, _))) = nearest {
                let name = if name == their_name {
                    name.as_str()
                } else {
                    ""
                };
                self.link(*n, *m, name, *level, *class);
                self.link(*m, *n, name, *level, *class);
            }
        }
    }

    fn link(&mut self, a: NodeId, b: NodeId, name: &str, level: i64, class: RoadClass) {
        let new = (name.to_string(), level, class);
        match self.adjacency.entry(a).or_default().entry(b) {
            Entry::Vacant(slot) => {
                slot.insert(new);
                self.directed_links += 1;
            }
            Entry::Occupied(mut slot) => {
                if rank(&new) < rank(slot.get()) {
                    slot.insert(new);
                }
            }
        }
    }

    pub fn neighbors(&self, id: NodeId) -> impl Iterator<Item = (NodeId, &str)> {
        self.adjacency
            .get(&id)
            .into_iter()
            .flatten()
            .map(|(&n, (name, _, _))| (n, name.as_str()))
    }

    /// Neighbours with the level and class group of the edge to each.
    pub fn links(&self, id: NodeId) -> impl Iterator<Item = (NodeId, i64, RoadClass)> + '_ {
        self.adjacency
            .get(&id)
            .into_iter()
            .flatten()
            .map(|(&n, &(_, level, class))| (n, level, class))
    }

    /// The name, level and class of the edge from `a` to `b`, if there is one.
    pub fn edge(&self, a: NodeId, b: NodeId) -> Option<(&str, i64, RoadClass)> {
        let (name, level, class) = self.adjacency.get(&a)?.get(&b)?;
        Some((name.as_str(), *level, *class))
    }

    /// The nodes of a loaded cell's ways, sorted; empty when the cell is not loaded.
    pub fn cell_nodes(&self, tile: TileId) -> &[NodeId] {
        self.cell_nodes.get(&tile).map_or(&[], Vec::as_slice)
    }

    /// Whether `tile`'s cell has been merged in.
    pub fn has_cell(&self, tile: TileId) -> bool {
        self.cells.contains(&tile)
    }

    /// Undirected edges.
    pub fn edge_count(&self) -> usize {
        self.directed_links / 2
    }

    pub fn nodes(&self) -> impl Iterator<Item = NodeId> + '_ {
        self.adjacency.keys().copied()
    }

    /// True when every cell the node touches is loaded, so all its links are known.
    /// A node on a cell edge needs the cells on both sides.
    pub fn is_complete(&self, id: NodeId) -> bool {
        node_cells(id).iter().all(|tile| self.cells.contains(tile))
    }

    /// The node closest to a world fraction, or None in an empty graph.
    pub fn nearest_node(&self, world: (f64, f64)) -> Option<NodeId> {
        self.nodes().min_by(|&a, &b| {
            let d = |id| {
                let p = node_world(id);
                (p.0 - world.0).powi(2) + (p.1 - world.1).powi(2)
            };
            d(a).total_cmp(&d(b))
        })
    }

    /// Every node within `radius_m` metres of `centre` (a world fraction).
    pub fn nodes_within(&self, centre: (f64, f64), radius_m: f64) -> Vec<NodeId> {
        self.nodes()
            .filter(|&id| distance_m(node_world(id), centre) <= radius_m)
            .collect()
    }

    /// The name of the place closest to `world` within `max_m` metres.
    pub fn nearest_place(&self, world: (f64, f64), max_m: f64) -> Option<&str> {
        self.places
            .iter()
            .map(|p| (distance_m(node_world(p.at), world), p.name.as_str()))
            .filter(|&(d, _)| d <= max_m)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(b.1)))
            .map(|(_, name)| name)
    }

    pub fn node_count(&self) -> usize {
        self.adjacency.len()
    }
}

/// Copies of one edge that disagree: the lowest rank wins, whatever order cells load in. A
/// walkable copy beats rail, then a named copy beats an unnamed one.
fn rank((name, level, class): &(String, i64, RoadClass)) -> (bool, bool, &str, i64, usize) {
    (
        *class == RoadClass::Rail,
        name.is_empty(),
        name,
        *level,
        *class as usize,
    )
}

/// The z14 cells a node touches: 1 inside a cell, 2 on a cell edge, 4 on a cell corner.
/// Cells off the world's edge are left out (no wrapping).
pub fn node_cells(id: NodeId) -> Vec<TileId> {
    let (gx, gy) = node_units(id);
    let ys = cells_around(gy);
    cells_around(gx)
        .flat_map(|x| {
            ys.clone().map(move |y| TileId {
                z: CELL_ZOOM,
                x: x as u32,
                y: y as u32,
            })
        })
        .collect()
}

/// The in-world cell indices on both sides of a grid coordinate on a cell edge, else its one
/// cell, in increasing order. No allocation, so Kani can prove it (`src/kani_proofs.rs`).
pub(crate) fn cells_around(g: i64) -> impl Iterator<Item = i64> + Clone {
    let units = UNITS as i64;
    let cell = g.div_euclid(units);
    let first = if g.rem_euclid(units) == 0 {
        cell - 1
    } else {
        cell
    };
    (first..=cell).filter(|c| (0..1i64 << CELL_ZOOM).contains(c))
}

/// A node's position as a world fraction.
pub fn node_world(id: NodeId) -> (f64, f64) {
    let size = 2f64.powi(CELL_ZOOM as i32) * UNITS;
    let (gx, gy) = node_units(id);

    (gx as f64 / size, gy as f64 / size)
}

/// The point on segment `a`-`b` closest to `p`.
pub fn closest_point(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2).clamp(0.0, 1.0)
    };

    (a.0 + t * dx, a.1 + t * dy)
}

/// Metres between two world fractions, at the scale of their middle latitude (fine for city distances).
pub fn distance_m(a: (f64, f64), b: (f64, f64)) -> f64 {
    let mid_y = (a.1 + b.1) / 2.0;
    // cos(latitude) of a Web Mercator y.
    let cos_lat = 1.0 / (std::f64::consts::PI * (1.0 - 2.0 * mid_y)).cosh();

    (a.0 - b.0).hypot(a.1 - b.1) * EARTH_CIRCUMFERENCE_M * cos_lat
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{RoadClass, Way, node_id};
    use crate::world_fraction;

    const WEST: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    const EAST: TileId = TileId { x: 9254, ..WEST };

    fn cell(tile: TileId, nodes: Vec<NodeId>, name: &str) -> Cell {
        Cell {
            places: Vec::new(),
            tile,
            ways: vec![Way {
                name: name.into(),
                level: 0,
                class: RoadClass::Minor,
                nodes,
            }],
        }
    }

    #[test]
    fn is_complete_needs_both_cells_for_an_edge_node() {
        let y = 6039 * 4096 + 100;
        let edge = node_id(9254 * 4096, y);
        let inner = node_id(9253 * 4096 + 5, y);
        let mut graph = StreetGraph::default();
        graph.add_cell(cell(WEST, vec![inner, edge], ""));

        assert!(graph.has_cell(WEST) && !graph.has_cell(EAST));
        assert!(graph.is_complete(inner));
        assert!(!graph.is_complete(edge));

        graph.add_cell(cell(EAST, vec![edge, node_id(9254 * 4096 + 5, y)], ""));
        assert!(graph.is_complete(edge));
    }

    #[test]
    fn node_cells_inside_on_an_edge_and_on_a_corner() {
        let (x0, y0) = (9253 * 4096, 6039 * 4096);
        let south = TileId { y: 6040, ..WEST };
        let south_east = TileId { x: 9254, ..south };
        assert_eq!(node_cells(node_id(x0 + 5, y0 + 5)), vec![WEST]);
        assert_eq!(node_cells(node_id(x0 + 4096, y0 + 5)), vec![WEST, EAST]);
        assert_eq!(node_cells(node_id(x0 + 5, y0 + 4096)), vec![WEST, south]);
        assert_eq!(
            node_cells(node_id(x0 + 4096, y0 + 4096)),
            vec![WEST, south, EAST, south_east]
        );
        // The world's corner has no cells beyond it.
        let origin = TileId { z: 14, x: 0, y: 0 };
        assert_eq!(node_cells(node_id(0, 0)), vec![origin]);
    }

    /// A line from (3000, 2000) in WEST to (1000, 2000) in EAST whose two copies cut the shared
    /// edge at `west_y` and `east_y` (tile units), at the given levels.
    fn near_miss(west_y: i64, west_level: i64, east_y: i64, east_level: i64) -> (Cell, Cell) {
        let (y0, edge) = (6039 * 4096, 9254 * 4096);
        let way = |level, nodes| Way {
            name: String::new(),
            level,
            class: RoadClass::Footway,
            nodes,
        };
        let west = Cell {
            places: Vec::new(),
            tile: WEST,
            ways: vec![way(
                west_level,
                vec![
                    node_id(9253 * 4096 + 3000, y0 + 2000),
                    node_id(edge, y0 + west_y),
                ],
            )],
        };
        let east = Cell {
            places: Vec::new(),
            tile: EAST,
            ways: vec![way(
                east_level,
                vec![node_id(edge, y0 + east_y), node_id(edge + 1000, y0 + 2000)],
            )],
        };
        (west, east)
    }

    fn arrives(graph: &StreetGraph) -> bool {
        let y0 = 6039 * 4096;
        let from = node_id(9253 * 4096 + 3000, y0 + 2000);
        let goal = node_id(9254 * 4096 + 1000, y0 + 2000);
        crate::route::plan_route(graph, from, goal, 100).arrives
    }

    #[test]
    fn near_miss_cuts_on_a_shared_edge_are_linked_in_either_load_order() {
        // The cuts at 2066.11 (west) and 2065.92 (east) snap to 2068 and 2064.
        for west_first in [true, false] {
            let (west, east) = near_miss(2068, 0, 2064, 0);
            let mut graph = StreetGraph::default();
            if west_first {
                graph.add_cell(west);
                graph.add_cell(east);
            } else {
                graph.add_cell(east);
                graph.add_cell(west);
            }

            assert!(arrives(&graph), "west first: {west_first}");
            assert_eq!(graph.node_count(), 4);
        }
    }

    #[test]
    fn exact_cuts_get_no_extra_link() {
        let (west, east) = near_miss(2068, 0, 2068, 0);
        let mut graph = StreetGraph::default();
        graph.add_cell(west);
        graph.add_cell(east);

        assert!(arrives(&graph));
        assert_eq!(graph.node_count(), 3);
    }

    #[test]
    fn nearby_cuts_at_different_levels_or_too_far_apart_are_not_linked() {
        for (west_level, east_y) in [(1, 2064), (0, 2060)] {
            let (west, east) = near_miss(2068, west_level, east_y, 0);
            let mut graph = StreetGraph::default();
            graph.add_cell(west);
            graph.add_cell(east);

            assert!(!arrives(&graph), "level {west_level}, east cut {east_y}");
        }
    }

    #[test]
    fn a_walkable_copy_beats_a_named_rail_copy_in_either_order() {
        let (a, b) = (node_id(10, 10), node_id(20, 10));
        let rail = || Cell {
            places: Vec::new(),
            tile: WEST,
            ways: vec![Way {
                name: "Line 1".into(),
                level: 0,
                class: RoadClass::Rail,
                nodes: vec![a, b],
            }],
        };
        for rail_first in [true, false] {
            let mut graph = StreetGraph::default();
            let road = cell(WEST, vec![a, b], "");
            if rail_first {
                graph.add_cell(rail());
                graph.add_cell(road);
            } else {
                graph.add_cell(road);
                graph.add_cell(rail());
            }
            assert_eq!(
                graph.links(a).collect::<Vec<_>>(),
                vec![(b, 0, RoadClass::Minor)]
            );
            assert_eq!(graph.neighbors(a).collect::<Vec<_>>(), vec![(b, "")]);
        }
    }

    #[test]
    fn named_edge_replaces_unnamed_and_readding_is_harmless() {
        let (a, b) = (node_id(10, 10), node_id(20, 10));
        let mut graph = StreetGraph::default();
        graph.add_cell(cell(WEST, vec![a, b], ""));
        graph.add_cell(cell(WEST, vec![a, b], "Main"));
        graph.add_cell(cell(WEST, vec![a, b], ""));

        assert_eq!(graph.neighbors(a).collect::<Vec<_>>(), vec![(b, "Main")]);
        assert_eq!(graph.neighbors(b).collect::<Vec<_>>(), vec![(a, "Main")]);
        assert_eq!(graph.node_count(), 2);
    }

    #[test]
    fn links_carry_the_level_and_counts_ignore_readding() {
        let (a, b) = (node_id(10, 10), node_id(20, 10));
        let bridge = Cell {
            places: Vec::new(),
            tile: WEST,
            ways: vec![Way {
                name: String::new(),
                level: 1,
                class: RoadClass::Steps,
                nodes: vec![a, b, a],
            }],
        };
        let mut graph = StreetGraph::default();
        assert!(graph.cell_nodes(WEST).is_empty());
        graph.add_cell(bridge);

        assert_eq!(
            graph.links(a).collect::<Vec<_>>(),
            vec![(b, 1, RoadClass::Steps)]
        );
        assert_eq!(
            graph.links(b).collect::<Vec<_>>(),
            vec![(a, 1, RoadClass::Steps)]
        );
        assert_eq!(graph.edge_count(), 1);
        assert_eq!(graph.cell_nodes(WEST), &[a, b]);
        assert!(graph.cell_nodes(EAST).is_empty());
        assert_eq!(graph.edge(b, a), Some(("", 1, RoadClass::Steps)));
        assert_eq!(graph.edge(a, a), None);

        graph.add_cell(cell(WEST, vec![a, b], ""));
        assert_eq!(graph.edge_count(), 1);
        assert_eq!(graph.cell_nodes(WEST), &[a, b]);
    }

    #[test]
    fn near_miss_links_carry_their_level() {
        let (west, east) = near_miss(2068, -1, 2064, -1);
        let mut graph = StreetGraph::default();
        graph.add_cell(west);
        graph.add_cell(east);

        let y0 = 6039 * 4096;
        let west_cut = node_id(9254 * 4096, y0 + 2068);
        let east_cut = node_id(9254 * 4096, y0 + 2064);
        let link = (east_cut, -1, RoadClass::Footway);
        assert!(graph.links(west_cut).any(|l| l == link));
        assert!(
            graph
                .links(east_cut)
                .any(|l| l == (west_cut, -1, RoadClass::Footway))
        );
    }

    #[test]
    fn distance_matches_a_known_span() {
        // 0.01 degrees of longitude at Sofia is about 818 m.
        let a = world_fraction(42.6977, 23.3219);
        let b = world_fraction(42.6977, 23.3319);
        let d = distance_m(a, b);
        assert!((d - 818.0).abs() < 2.0, "{d}");
    }

    #[test]
    fn nearest_node_and_node_world() {
        let (a, b) = (
            node_id(9253 * 4096, 6039 * 4096),
            node_id(9253 * 4096 + 50, 6039 * 4096),
        );
        let mut graph = StreetGraph::default();
        assert_eq!(graph.nearest_node((0.5, 0.5)), None);
        graph.add_cell(cell(WEST, vec![a, b], ""));

        let near_b = node_world(node_id(9253 * 4096 + 40, 6039 * 4096 + 3));
        assert_eq!(graph.nearest_node(near_b), Some(b));
        assert_eq!(node_world(a), (9253.0 / 16384.0, 6039.0 / 16384.0));
    }
}
