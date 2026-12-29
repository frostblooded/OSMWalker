//! Exhaustive checks over small hand-built worlds: every cell load order for the graph merge,
//! every road combination and point pair for the route search, every goal pick and tile outcome
//! for the walker, and every point of his walks for resuming from a save. Offline; each test prints how many cases it checked.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::time::Instant;

use osm_walker::cell::{Cell, NodeId, RoadClass, Way, node_id};
use osm_walker::graph::{StreetGraph, closest_point, distance_m, node_world};
use osm_walker::mesh::GraphFilter;
use osm_walker::pathfind::{CellState, PathSettings, run_pathfind};
use osm_walker::route::{
    MAX_SEARCH_NODES, Path, Snap, Stop, find_path, find_path_avoiding, snap, snap_cells,
};
use osm_walker::shops::{Shop, ShopId, Shops};
use osm_walker::walker::{self, Arrival, State, Trip, Walker};
use osm_walker::{TileId, world_fraction, world_lat_lon};

/// The corner shared by the 2x2 block NW, NE, SW, SE, in world grid units.
const X: i64 = 9254 * 4096;
const Y: i64 = 6040 * 4096;
const NW: TileId = TileId {
    z: 14,
    x: 9253,
    y: 6039,
};
const NE: TileId = TileId { x: 9254, ..NW };
const SW: TileId = TileId { y: 6040, ..NW };
const SE: TileId = TileId {
    x: 9254,
    y: 6040,
    ..NW
};
const BLOCK: [TileId; 4] = [NW, NE, SW, SE];

type Attr = (&'static str, i64, RoadClass);
const PLAIN: Attr = ("", 0, RoadClass::Minor);
/// Edge attributes that conflict in every way the merge must resolve.
const VOCAB: [Attr; 6] = [
    ("", 0, RoadClass::Minor),
    ("", 0, RoadClass::Service),
    ("", 0, RoadClass::Rail),
    ("A", 0, RoadClass::Minor),
    ("B", 0, RoadClass::Minor),
    ("", 1, RoadClass::Minor),
];

fn way((name, level, class): Attr, nodes: &[(i64, i64)]) -> Way {
    Way {
        name: name.to_string(),
        level,
        class,
        nodes: nodes.iter().map(|&(x, y)| node_id(x, y)).collect(),
    }
}

// ---------------------------------------------------------------------------------------------
// P1: merging is independent of the order cells arrive in.

#[derive(Debug, PartialEq)]
struct Snapshot {
    edges: BTreeMap<(NodeId, NodeId), (String, i64, usize)>,
    edge_count: usize,
    nodes: Vec<NodeId>,
    complete: Vec<bool>,
    cell_nodes: Vec<Vec<NodeId>>,
    has_cell: Vec<bool>,
}

fn snapshot(graph: &StreetGraph) -> Snapshot {
    let mut nodes: Vec<NodeId> = graph.nodes().collect();
    nodes.sort_unstable();
    let mut edges = BTreeMap::new();
    for &a in &nodes {
        for (b, _, _) in graph.links(a) {
            let (name, level, class) = graph.edge(a, b).unwrap();
            edges.insert((a, b), (name.to_string(), level, class as usize));
        }
    }
    Snapshot {
        edges,
        edge_count: graph.edge_count(),
        complete: nodes.iter().map(|&n| graph.is_complete(n)).collect(),
        nodes,
        cell_nodes: BLOCK
            .iter()
            .map(|&t| graph.cell_nodes(t).to_vec())
            .collect(),
        has_cell: BLOCK.iter().map(|&t| graph.has_cell(t)).collect(),
    }
}

fn permutations(items: &[usize]) -> Vec<Vec<usize>> {
    if items.len() <= 1 {
        return vec![items.to_vec()];
    }
    let mut all = Vec::new();
    for i in 0..items.len() {
        let mut rest = items.to_vec();
        let first = rest.remove(i);
        for mut tail in permutations(&rest) {
            tail.insert(0, first);
            all.push(tail);
        }
    }
    all
}

/// Every arrival order of the 4 cells (then all 4 again) gives the same graph. Returns the
/// number of orders checked.
fn check_orders(cells: &[Vec<Way>; 4], what: &str) -> usize {
    let mut first: Option<Snapshot> = None;
    let mut cases = 0;
    for order in permutations(&[0, 1, 2, 3]) {
        let mut graph = StreetGraph::default();
        let add = |graph: &mut StreetGraph| {
            for &i in &order {
                graph.add_cell(Cell {
                    places: Vec::new(),
                    tile: BLOCK[i],
                    ways: cells[i].clone(),
                });
            }
        };
        add(&mut graph);
        let once = snapshot(&graph);
        add(&mut graph);
        let twice = snapshot(&graph);
        match &first {
            None => first = Some(once),
            Some(f) => assert_eq!(&once, f, "{what}, order {order:?}"),
        }
        assert_eq!(
            first.as_ref(),
            Some(&twice),
            "{what}, order {order:?} re-added"
        );
        cases += 1;
    }
    cases
}

/// Places a point `across` units off a shared edge (positive: into the other cell) and `along`
/// it. Vertical: the NW|NE edge, else the NW/SW edge.
fn place(vertical: bool, across: i64, along: i64) -> (i64, i64) {
    if vertical {
        (X + across, Y - 2000 + along)
    } else {
        (X - 2000 + along, Y + across)
    }
}

/// Ways in NW and in the cell across the edge, as all 4 cells.
fn two_cells(vertical: bool, nw: Vec<Way>, other: Vec<Way>) -> [Vec<Way>; 4] {
    let mut cells: [Vec<Way>; 4] = Default::default();
    cells[0] = nw;
    cells[if vertical { 1 } else { 2 }] = other;
    cells
}

#[test]
fn merge_is_order_independent() {
    let start = Instant::now();
    let mut cases = 0;
    for vertical in [true, false] {
        let p = |a, s| place(vertical, a, s);
        // (a) A two-sided cut, the far copy `d` units along.
        for d in [0, 4, 6, 7] {
            for a1 in VOCAB {
                for a2 in VOCAB {
                    let cells = two_cells(
                        vertical,
                        vec![way(a1, &[p(-500, 0), p(0, 0)])],
                        vec![way(a2, &[p(0, d), p(500, d)])],
                    );
                    cases += check_orders(&cells, &format!("cut d {d} {a1:?} {a2:?}"));
                }
            }
        }
        // (b) A segment along the shared edge, in both cells.
        for a1 in VOCAB {
            for a2 in VOCAB {
                let along = [p(0, -100), p(0, 0)];
                let cells = two_cells(vertical, vec![way(a1, &along)], vec![way(a2, &along)]);
                cases += check_orders(&cells, &format!("along {a1:?} {a2:?}"));
            }
        }
        // (c) Two NW cuts near one cut across the edge.
        let offsets = [-5, -3, 3, 5];
        for i in 0..4 {
            for j in i + 1..4 {
                for names in 0..8 {
                    let name = |bit: usize| if names >> bit & 1 == 1 { "A" } else { "" };
                    let attr = |bit| (name(bit), 0, RoadClass::Minor);
                    let (o1, o2) = (offsets[i], offsets[j]);
                    let cells = two_cells(
                        vertical,
                        vec![
                            way(attr(0), &[p(-500, o1), p(0, o1)]),
                            way(attr(1), &[p(-500, o2), p(0, o2)]),
                        ],
                        vec![way(attr(2), &[p(0, 0), p(500, 0)])],
                    );
                    cases += check_orders(&cells, &format!("three {o1} {o2} names {names}"));
                }
            }
        }
    }
    // (d) The corner: a node on it in NW and SE, and near misses 3 units off it in NE and SW.
    let shapes: [&[(i64, i64)]; 4] = [
        &[(X - 300, Y - 300), (X, Y)],
        &[(X, Y - 3), (X + 300, Y - 300)],
        &[(X - 3, Y), (X - 300, Y + 300)],
        &[(X, Y), (X + 300, Y + 300)],
    ];
    for i in 0..4 {
        for j in i + 1..4 {
            for a1 in VOCAB {
                for a2 in VOCAB {
                    let cells: [Vec<Way>; 4] = std::array::from_fn(|k| {
                        let attr = if k == i {
                            a1
                        } else if k == j {
                            a2
                        } else {
                            PLAIN
                        };
                        vec![way(attr, shapes[k])]
                    });
                    cases += check_orders(&cells, &format!("corner {i} {j} {a1:?} {a2:?}"));
                }
            }
        }
    }
    println!(
        "merge_is_order_independent: {cases} orders in {:.2?}",
        start.elapsed()
    );
}

// ---------------------------------------------------------------------------------------------
// P2: route search over every combination of 7 edges in two cells.

/// The world point of grid units `(x, y)`.
fn world((x, y): (i64, i64)) -> (f64, f64) {
    node_world(node_id(x, y))
}

/// Every directed edge `filter` allows, brute force.
fn allowed_edges(graph: &StreetGraph, filter: &GraphFilter) -> Vec<(NodeId, NodeId)> {
    graph
        .nodes()
        .flat_map(|a| {
            graph
                .links(a)
                .filter(|&(_, level, class)| filter.shows(level, class))
                .map(move |(b, _, _)| (a, b))
        })
        .collect()
}

/// Checks `snap` against a brute-force nearest point and returns it.
fn check_snap(
    graph: &StreetGraph,
    edges: &[(NodeId, NodeId)],
    p: (f64, f64),
    filter: &GraphFilter,
) -> Option<Snap> {
    let best = edges
        .iter()
        .map(|&(a, b)| distance_m(p, closest_point(p, node_world(a), node_world(b))))
        .fold(f64::INFINITY, f64::min);
    let got = snap(graph, p, filter, 1.0);
    assert_eq!(
        got.is_some(),
        best <= 1.0,
        "snap {p:?}: {got:?}, nearest {best}"
    );
    if let Some(s) = got {
        let (a, b) = s.edge;
        assert!(
            edges.contains(&(a, b)),
            "snapped to a disallowed edge {s:?}"
        );
        assert_eq!(s.at, closest_point(p, node_world(a), node_world(b)));
        assert!(
            (distance_m(p, s.at) - best).abs() < 1e-9,
            "{s:?} not nearest"
        );
    }
    got
}

/// Checks one `find_path` result against oracles written from the graph alone: it starts at
/// `seeds` and moves along `edges` only.
fn check_path(
    graph: &StreetGraph,
    edges: &HashSet<(NodeId, NodeId)>,
    seeds: &[NodeId],
    from: &Snap,
    to: &Snap,
    path: &Path,
    full_budget: bool,
) {
    let at_node: HashMap<(u64, u64), NodeId> = graph
        .nodes()
        .map(|n| {
            let w = node_world(n);
            ((w.0.to_bits(), w.1.to_bits()), n)
        })
        .collect();
    let node_of = |p: (f64, f64)| at_node[&(p.0.to_bits(), p.1.to_bits())];
    let (a, b) = from.edge;
    let goals = [to.edge.0, to.edge.1];
    let ctx = format!("from {from:?} to {to:?}: {path:?}");

    if goals == [a, b] || goals == [b, a] {
        assert_eq!(path.stop, Stop::Arrived, "{ctx}");
        assert_eq!(path.points, vec![from.at, to.at], "{ctx}");
        assert_eq!((path.nodes, path.last), (0, None), "{ctx}");
        assert!((path.length_m - distance_m(from.at, to.at)).abs() < 1e-6);
        return;
    }

    let expandable = |n: NodeId| graph.is_complete(n) || seeds.contains(&n);
    // Every node the search can settle, expanding only complete nodes and seeds, never goals.
    let mut reach: HashSet<NodeId> = seeds.iter().copied().collect();
    let mut queue: VecDeque<NodeId> = seeds.iter().copied().collect();
    while let Some(n) = queue.pop_front() {
        if goals.contains(&n) || !expandable(n) {
            continue;
        }
        for &(x, y) in edges {
            if x == n && reach.insert(y) {
                queue.push_back(y);
            }
        }
    }
    let hits_goal = reach.iter().any(|n| goals.contains(n));
    let hits_incomplete = reach.iter().any(|&n| !graph.is_complete(n));

    // The walked nodes, for every stop but NoRoute.
    let walked = |points: &[(f64, f64)]| -> Vec<NodeId> {
        assert_eq!(points.first(), Some(&from.at), "{ctx}");
        let nodes: Vec<NodeId> = points[1..].iter().map(|&p| node_of(p)).collect();
        assert!(!nodes.is_empty(), "{ctx}");
        assert!(seeds.contains(&nodes[0]), "first node is not a seed: {ctx}");
        for w in nodes.windows(2) {
            assert!(edges.contains(&(w[0], w[1])), "not an allowed edge: {ctx}");
            assert!(expandable(w[0]), "walked through an incomplete node: {ctx}");
        }
        assert_eq!(path.nodes, nodes.len(), "{ctx}");
        assert_eq!(path.last, nodes.last().copied(), "{ctx}");
        nodes
    };

    match path.stop {
        Stop::Arrived => {
            assert!(hits_goal, "{ctx}");
            assert_eq!(path.points.last(), Some(&to.at), "{ctx}");
            let nodes = walked(&path.points[..path.points.len() - 1]);
            assert!(goals.contains(nodes.last().unwrap()), "{ctx}");
            // Dijkstra over the same moves, from both seeds to either goal.
            let mut cost: HashMap<NodeId, f64> = HashMap::new();
            for &s in seeds {
                let c = distance_m(from.at, node_world(s));
                if cost.get(&s).is_none_or(|&old| c < old) {
                    cost.insert(s, c);
                }
            }
            let mut done = HashSet::new();
            while let Some((&n, &c)) = cost
                .iter()
                .filter(|(n, _)| !done.contains(*n))
                .min_by(|x, y| x.1.total_cmp(y.1))
            {
                done.insert(n);
                if goals.contains(&n) || !expandable(n) {
                    continue;
                }
                for &(x, y) in edges {
                    let next = c + distance_m(node_world(x), node_world(y));
                    if x == n && cost.get(&y).is_none_or(|&old| next < old) {
                        cost.insert(y, next);
                    }
                }
            }
            let opt = goals
                .iter()
                .filter_map(|g| cost.get(g).map(|c| c + distance_m(node_world(*g), to.at)))
                .fold(f64::INFINITY, f64::min);
            let length: f64 = path.points.windows(2).map(|w| distance_m(w[0], w[1])).sum();
            assert!((path.length_m - length).abs() < 1e-6, "{ctx}");
            assert!(
                (path.length_m - opt).abs() < 1e-6,
                "not shortest ({opt}): {ctx}"
            );
        }
        Stop::Incomplete => {
            assert!(hits_incomplete, "{ctx}");
            let nodes = walked(&path.points);
            let n = path.last.unwrap();
            assert!(!graph.is_complete(n) && !goals.contains(&n), "{ctx}");
            assert_eq!(path.points.last(), Some(&node_world(n)), "{ctx}");
            assert_eq!(nodes.last(), Some(&n));
        }
        Stop::NoRoute => {
            assert!(!hits_goal && !hits_incomplete, "{ctx}");
            assert!(path.points.is_empty() && path.last.is_none(), "{ctx}");
            assert_eq!((path.nodes, path.length_m), (0, 0.0), "{ctx}");
        }
        Stop::Budget => {
            assert!(!full_budget, "budget on a tiny graph: {ctx}");
            walked(&path.points);
        }
    }
    if full_budget {
        assert_eq!(
            path.stop == Stop::NoRoute,
            !hits_goal && !hits_incomplete,
            "{ctx}"
        );
    }
}

/// How many searches ended each way, so a test can show every outcome was reached.
#[derive(Debug, Default)]
struct Outcomes {
    /// Start and end on one edge: the one-edge shortcut.
    shortcut: usize,
    arrived: usize,
    incomplete: usize,
    no_route: usize,
    budget: usize,
    /// Points with no allowed edge within 1 m.
    unsnapped: usize,
}

impl Outcomes {
    fn count(&mut self, from: &Snap, to: &Snap, path: &Path) {
        let (a, b) = from.edge;
        match path.stop {
            Stop::Arrived if to.edge == (a, b) || to.edge == (b, a) => self.shortcut += 1,
            Stop::Arrived => self.arrived += 1,
            Stop::Incomplete => self.incomplete += 1,
            Stop::NoRoute => self.no_route += 1,
            Stop::Budget => self.budget += 1,
        }
    }
}

/// All 3^7 graphs of absent / Minor / Rail edges on the loaded cells, every ordered pair of 8
/// points, then a max_nodes = 2 pass on the Rail-free graphs. Returns the number of searches
/// and how they ended.
fn route_cases(loaded: &[TileId]) -> (usize, Outcomes) {
    let (y0, y1) = (Y - 4096 + 1000, Y - 4096 + 1300);
    let [w0, w1, m0, m1, e0, e1] = [
        (X - 300, y0),
        (X - 300, y1),
        (X, y0),
        (X, y1),
        (X + 300, y0),
        (X + 300, y1),
    ];
    let candidates = [
        (NW, w0, w1),
        (NW, w0, m0),
        (NW, w1, m1),
        (NW, m0, m1),
        (NE, m0, e0),
        (NE, m1, e1),
        (NE, e0, e1),
    ];
    let points: Vec<(f64, f64)> = [w0, w1, m0, m1, e0, e1, (X - 225, y0), (X + 75, y1)]
        .into_iter()
        .map(world)
        .collect();
    let filter = walker::filter();
    let mut cases = 0;
    let mut outcomes = Outcomes::default();

    for mask in 0..3usize.pow(7) {
        let digit = |i: u32| mask / 3usize.pow(i) % 3;
        let mut graph = StreetGraph::default();
        for &tile in loaded {
            let ways = candidates
                .iter()
                .enumerate()
                .filter(|&(i, c)| c.0 == tile && digit(i as u32) != 0)
                .map(|(i, &(_, a, b))| {
                    let class = [RoadClass::Minor, RoadClass::Rail][digit(i as u32) - 1];
                    way(("", 0, class), &[a, b])
                })
                .collect();
            graph.add_cell(Cell {
                places: Vec::new(),
                tile,
                ways,
            });
        }
        let edge_list = allowed_edges(&graph, &filter);
        let edges: HashSet<_> = edge_list.iter().copied().collect();
        let snaps: Vec<Option<Snap>> = points
            .iter()
            .map(|&p| check_snap(&graph, &edge_list, p, &filter))
            .collect();
        let rail_free = (0..7).all(|i| digit(i) != 2);
        outcomes.unsnapped += snaps.iter().filter(|s| s.is_none()).count();

        for from in snaps.iter().flatten() {
            for to in snaps.iter().flatten() {
                let seeds = [from.edge.0, from.edge.1];
                let path = find_path(&graph, from, to, &filter, MAX_SEARCH_NODES);
                check_path(&graph, &edges, &seeds, from, to, &path, true);
                outcomes.count(from, to, &path);
                cases += 1;
                if rail_free {
                    let path = find_path(&graph, from, to, &filter, 2);
                    check_path(&graph, &edges, &seeds, from, to, &path, false);
                    outcomes.count(from, to, &path);
                    cases += 1;
                }
            }
        }
    }
    (cases, outcomes)
}

/// With one cell loaded, the nodes on the shared edge are incomplete: every outcome but
/// NoRoute happens (whether NoRoute can is up to the caller).
fn assert_every_outcome(o: &Outcomes) {
    assert!(
        o.shortcut > 0 && o.arrived > 0 && o.incomplete > 0 && o.budget > 0 && o.unsnapped > 0,
        "an outcome never happened: {o:?}"
    );
}

/// Every set of closed nodes on a 3x3 grid of streets, every start and goal: the route is the
/// shortest that never enters a closed node from an open one, and there is one whenever it can be.
#[test]
fn routes_never_enter_closed_nodes() {
    let at = |i: i64| (X - 1000 + 300 * (i % 3), Y - 3000 + 300 * (i / 3));
    let row = |y: i64| [at(3 * y), at(3 * y + 1), at(3 * y + 2)];
    let column = |x: i64| [at(x), at(x + 3), at(x + 6)];
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: NW,
        ways: (0..3)
            .flat_map(|i| [way(PLAIN, &row(i)), way(PLAIN, &column(i))])
            .collect(),
    });
    let filter = walker::filter();
    let edges = allowed_edges(&graph, &filter);
    let nodes: Vec<NodeId> = (0..9).map(|i| node_id(at(i).0, at(i).1)).collect();
    let snaps: Vec<Snap> = nodes
        .iter()
        .map(|&n| snap(&graph, node_world(n), &filter, 1.0).unwrap())
        .collect();

    let (mut arrived, mut none) = (0, 0);
    for mask in 0..1 << 9 {
        let closed = |n: NodeId| {
            let i = nodes.iter().position(|&other| other == n).unwrap();
            mask >> i & 1 == 1
        };
        let moves: HashSet<_> = edges
            .iter()
            .copied()
            .filter(|&(a, b)| closed(a) || !closed(b))
            .collect();
        for from in &snaps {
            let mut seeds = vec![from.edge.0, from.edge.1];
            // On the border of an area he only leaves it.
            if seeds.iter().any(|&n| !closed(n)) {
                seeds.retain(|&n| !closed(n));
            }
            for to in &snaps {
                let path = find_path_avoiding(&graph, from, to, &filter, MAX_SEARCH_NODES, &closed);
                check_path(&graph, &moves, &seeds, from, to, &path, true);
                match path.stop {
                    Stop::Arrived => arrived += 1,
                    _ => none += 1,
                }
            }
        }
    }
    assert!(arrived > 0 && none > 0);
    println!("closed nodes: {arrived} routes, {none} with none");
}

#[test]
fn routes_are_sound_with_west_loaded() {
    let start = Instant::now();
    let (cases, outcomes) = route_cases(&[NW]);
    assert_every_outcome(&outcomes);
    assert!(outcomes.no_route > 0, "{outcomes:?}");
    println!(
        "routes west: {cases} searches in {:.2?}, {outcomes:?}",
        start.elapsed()
    );
}

#[test]
fn routes_are_sound_with_east_loaded() {
    let start = Instant::now();
    let (cases, outcomes) = route_cases(&[NE]);
    assert_every_outcome(&outcomes);
    // Every NE edge touches m0 or m1 on the unloaded NW side, so a search that misses the goal
    // always stops there, never with no route.
    assert_eq!(outcomes.no_route, 0, "{outcomes:?}");
    println!(
        "routes east: {cases} searches in {:.2?}, {outcomes:?}",
        start.elapsed()
    );
}

#[test]
fn routes_are_sound_with_both_loaded() {
    let start = Instant::now();
    let (cases, outcomes) = route_cases(&[NW, NE]);
    // Every node is complete, so nothing stops at an unloaded tile.
    assert_eq!(outcomes.incomplete, 0, "{outcomes:?}");
    assert!(
        outcomes.shortcut > 0
            && outcomes.arrived > 0
            && outcomes.no_route > 0
            && outcomes.budget > 0,
        "an outcome never happened: {outcomes:?}"
    );
    println!(
        "routes both: {cases} searches in {:.2?}, {outcomes:?}",
        start.elapsed()
    );
}

// ---------------------------------------------------------------------------------------------
// P3: the walker, over every goal he may pick and every way his tiles may load.

/// Replays a branch's choices, then picks 0 for new ones; `next` moves to the next branch.
#[derive(Default)]
struct Choices {
    taken: Vec<usize>,
    arity: Vec<usize>,
    pos: usize,
}

impl Choices {
    fn choose(&mut self, n: usize) -> usize {
        assert!(n > 0);
        if self.pos == self.taken.len() {
            self.taken.push(0);
            self.arity.push(n);
        }
        assert_eq!(self.arity[self.pos], n, "replay diverged");
        self.pos += 1;
        self.taken[self.pos - 1]
    }

    fn next(&mut self) -> bool {
        self.taken.truncate(self.pos);
        self.arity.truncate(self.pos);
        self.pos = 0;
        while let (Some(c), Some(&n)) = (self.taken.last_mut(), self.arity.last()) {
            if *c + 1 < n {
                *c += 1;
                return true;
            }
            self.taken.pop();
            self.arity.pop();
        }
        false
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Fetch {
    Loading { stayed: bool },
    Failed,
}

type World = HashMap<TileId, Vec<Way>>;

enum Picks {
    /// Every walkable node, as `pick_goal` with each `r`.
    Every,
    /// This goal first, then none.
    Fixed(NodeId),
}

/// Segments of edges he may walk: any level, never Rail.
fn walk_segments(graph: &StreetGraph) -> Vec<((f64, f64), (f64, f64))> {
    graph
        .nodes()
        .flat_map(|a| {
            graph
                .links(a)
                .filter(move |&(b, _, class)| class != RoadClass::Rail && a < b)
                .map(move |(b, _, _)| (node_world(a), node_world(b)))
        })
        .collect()
}

fn on_segment(p: (f64, f64), (a, b): ((f64, f64), (f64, f64))) -> bool {
    distance_m(p, closest_point(p, a, b)) < 1e-6
}

/// What the walker's branches reached, so a test can show every outcome was checked.
#[derive(Debug, Default)]
struct WalkStats {
    /// Searches that ended walking an arrived route.
    walks: usize,
    arrivals: usize,
    /// Goals dropped, by why the last search ended.
    no_route: usize,
    budget: usize,
    tile_limit: usize,
    failed_twice: usize,
    /// Cells requested to name a goal.
    name_tiles: usize,
}

/// `world`'s cell of `tile`; empty where the world has no ways.
fn cell_of(world: &World, tile: TileId) -> Cell {
    Cell {
        places: Vec::new(),
        tile,
        ways: world.get(&tile).cloned().unwrap_or_default(),
    }
}

/// The graph of the `init` tiles that start in it.
fn initial_graph(world: &World, init: &[(TileId, CellState)]) -> StreetGraph {
    let mut graph = StreetGraph::default();
    for &(tile, state) in init {
        if state == CellState::InGraph {
            graph.add_cell(cell_of(world, tile));
        }
    }
    graph
}

/// One branch: up to 40 frames of 1.7 s, ending at his second pick. `init` tiles start
/// InGraph or Failed, the rest not requested.
fn walk_branch(
    world: &World,
    init: &[(TileId, CellState)],
    limit: usize,
    start: NodeId,
    picks: &Picks,
    choices: &mut Choices,
    stats: &mut WalkStats,
) -> bool {
    let mut graph = initial_graph(world, init);
    let mut segments = walk_segments(&graph);
    let mut fetch: BTreeMap<(u32, u32), Fetch> = init
        .iter()
        .filter(|(_, s)| *s == CellState::Failed)
        .map(|(t, _)| ((t.x, t.y), Fetch::Failed))
        .collect();
    // Tiles requested for the current goal, and those of them re-requested after failing.
    let mut goal_fetched: HashSet<TileId> = HashSet::new();
    let mut goal_retried: HashSet<TileId> = HashSet::new();
    let mut walker = Walker::new(start);
    walker.tile_limit = limit;
    let settings = PathSettings {
        snap_m: 1.0,
        filter: walker::filter(),
        tile_limit: limit,
    };
    let mut picked_total = 0;
    let mut searching_frames = 0;

    for frame in 0..40 {
        // Each loading tile arrives, fails, or (not twice in a row) keeps loading.
        let loading: Vec<(u32, u32)> = fetch
            .iter()
            .filter(|(_, f)| matches!(f, Fetch::Loading { .. }))
            .map(|(&k, _)| k)
            .collect();
        for key in &loading {
            let stayed = fetch[key] == Fetch::Loading { stayed: true };
            match choices.choose(if stayed { 2 } else { 3 }) {
                0 => {
                    fetch.remove(key);
                    let tile = TileId {
                        z: 14,
                        x: key.0,
                        y: key.1,
                    };
                    graph.add_cell(cell_of(world, tile));
                    segments = walk_segments(&graph);
                }
                1 => {
                    fetch.insert(*key, Fetch::Failed);
                }
                _ => {
                    fetch.insert(*key, Fetch::Loading { stayed: true });
                }
            }
        }
        let any_loading = fetch.values().any(|f| matches!(f, Fetch::Loading { .. }));
        // The states the walker sees this frame, before his requests.
        let seen = fetch.clone();
        let state_of = |t: TileId| {
            if graph.has_cell(t) {
                CellState::InGraph
            } else {
                match seen.get(&(t.x, t.y)) {
                    Some(Fetch::Loading { .. }) => CellState::Loading,
                    Some(Fetch::Failed) => CellState::Failed,
                    None => CellState::NotRequested,
                }
            }
        };

        let was_searching = matches!(walker.state, State::Searching { .. });
        let was_walking = matches!(walker.state, State::Walking { .. });
        let (at_before, goal_before) = (walker.at, walker.goal());
        let mut picked = 0;
        let ctx = format!(
            "frame {frame}, start {start}, limit {limit}, {:?}",
            choices.taken
        );

        let requested = walker.update(&graph, state_of, 1.7, |g, from| {
            picked += 1;
            let count = g
                .nodes()
                .filter(|&n| n != from && walker::walkable(g, n))
                .count();
            match picks {
                _ if count == 0 => None,
                Picks::Every if picked_total == 0 => {
                    walker::pick_goal(g, from, choices.choose(count))
                }
                Picks::Every => walker::pick_goal(g, from, 0),
                Picks::Fixed(goal) => (picked_total == 0).then_some(*goal),
            }
        });
        // He arrives (and earns) exactly when a walk ends in a pick.
        assert_eq!(
            walker.arrived.is_some(),
            was_walking && picked == 1,
            "{ctx}"
        );
        // Walking, he only asks for the cells near his goal that name it, each once.
        let naming = matches!(walker.state, State::Walking { .. });
        for &t in &requested {
            assert!(!graph.has_cell(t), "requested a loaded tile: {ctx}");
            if naming {
                let goal = node_world(walker.goal().unwrap());
                assert!(
                    snap_cells(goal, walker::NAME_RADIUS_M).contains(&t),
                    "name tile off the goal: {ctx}"
                );
                assert!(!fetch.contains_key(&(t.x, t.y)), "name tile again: {ctx}");
                fetch.insert((t.x, t.y), Fetch::Loading { stayed: false });
                stats.name_tiles += 1;
                continue;
            }
            if fetch.get(&(t.x, t.y)) == Some(&Fetch::Failed) {
                goal_retried.insert(t);
            }
            goal_fetched.insert(t);
            fetch.insert((t.x, t.y), Fetch::Loading { stayed: false });
        }
        assert!(goal_fetched.len() <= limit, "over the tile limit: {ctx}");

        assert!(picked <= 1, "{ctx}");
        let searching = matches!(walker.state, State::Searching { .. });
        // (a) Never stuck: with nothing loading, a search asks for tiles or ends.
        if was_searching && !any_loading {
            assert!(
                !requested.is_empty() || picked == 1 || !searching,
                "stuck searching: {ctx}"
            );
        }
        searching_frames = if searching && picked == 0 {
            searching_frames + 1
        } else {
            0
        };
        assert!(searching_frames <= 20, "searching too long: {ctx}");

        // (b) A search ends walking an arrived route, or drops the goal for a new pick.
        if was_searching {
            if picked == 0 {
                assert_eq!(walker.goal(), goal_before, "{ctx}");
                assert!(
                    !matches!(walker.state, State::Idle),
                    "idle, old goal: {ctx}"
                );
            } else {
                assert_eq!(walker.at, at_before, "moved without a route: {ctx}");
                let goal = goal_before.unwrap();
                let run = run_pathfind(
                    &graph,
                    &settings,
                    [Some(node_world(at_before)), Some(node_world(goal))],
                );
                let path = run.path.expect("his own node and goal always snap");
                match path.stop {
                    Stop::Arrived => panic!("dropped a reachable goal: {ctx}"),
                    Stop::NoRoute => stats.no_route += 1,
                    Stop::Budget => stats.budget += 1,
                    Stop::Incomplete => {
                        // Only a tile failing twice or the tile limit may drop it.
                        let missing: Vec<TileId> =
                            osm_walker::graph::node_cells(path.last.unwrap())
                                .into_iter()
                                .filter(|&t| state_of(t) != CellState::InGraph)
                                .collect();
                        if missing
                            .iter()
                            .any(|&t| state_of(t) == CellState::Failed && goal_retried.contains(&t))
                        {
                            stats.failed_twice += 1;
                        } else {
                            let new = missing.iter().filter(|t| !goal_fetched.contains(t)).count();
                            assert!(
                                goal_fetched.len() + new > limit,
                                "dropped a goal under the tile limit: {ctx}"
                            );
                            stats.tile_limit += 1;
                        }
                    }
                }
            }
        }
        if was_searching && picked == 0 && matches!(walker.state, State::Walking { .. }) {
            stats.walks += 1;
        }
        if was_walking {
            if picked == 1 {
                stats.arrivals += 1;
                let goal = goal_before.unwrap();
                assert_eq!(walker.at, goal, "arrived off the goal: {ctx}");
                assert_eq!(walker.position(), node_world(goal), "{ctx}");
            } else {
                assert_eq!(walker.goal(), goal_before, "{ctx}");
                assert!(matches!(walker.state, State::Walking { .. }), "{ctx}");
            }
        }
        if !was_searching && !was_walking {
            assert_eq!(picked, 1, "idle without a pick: {ctx}");
        }

        // (c) He is only ever on a walkable edge or a node, and walks only arrived routes.
        let position = walker.position();
        assert!(
            segments.iter().any(|&s| on_segment(position, s))
                || graph.nodes().any(|n| node_world(n) == position),
            "off the streets at {position:?}: {ctx}"
        );
        if let State::Walking { path, .. } = &walker.state {
            assert_eq!(path.stop, Stop::Arrived, "walking a partial route: {ctx}");
            for w in path.points.windows(2) {
                assert!(
                    segments
                        .iter()
                        .any(|&s| on_segment(w[0], s) && on_segment(w[1], s)),
                    "route leaves walkable edges: {ctx}"
                );
            }
            let end = *path.points.last().unwrap();
            assert!(
                distance_m(end, node_world(walker.goal().unwrap())) < 1e-6,
                "{ctx}"
            );
        }

        if picked == 1 {
            goal_fetched.clear();
            goal_retried.clear();
        }
        picked_total += picked;
        if picked_total >= 2 {
            return true;
        }
    }
    false
}

/// Every branch of every start node in `world`, for each tile limit and each starting state
/// (InGraph, Failed or not requested) of the 4 tiles. Returns the number of branches.
fn walk_world(name: &str, world: &World, stats: &mut WalkStats) -> usize {
    let states = [
        CellState::InGraph,
        CellState::Failed,
        CellState::NotRequested,
    ];
    let (mut branches, mut capped, mut setups) = (0, 0, 0);
    for code in 0..3usize.pow(4) {
        let init: Vec<(TileId, CellState)> = BLOCK
            .iter()
            .enumerate()
            .map(|(i, &t)| (t, states[code / 3usize.pow(i as u32) % 3]))
            .collect();
        let graph = initial_graph(world, &init);
        let mut starts: Vec<NodeId> = graph
            .nodes()
            .filter(|&n| walker::walkable(&graph, n))
            .collect();
        starts.sort_unstable();
        if starts.is_empty() {
            continue;
        }
        setups += 1;
        for limit in [0, 1, 2, 200] {
            for &start in &starts {
                let mut choices = Choices::default();
                loop {
                    let picks = Picks::Every;
                    if !walk_branch(world, &init, limit, start, &picks, &mut choices, stats) {
                        capped += 1;
                    }
                    branches += 1;
                    if !choices.next() {
                        break;
                    }
                }
            }
        }
    }
    println!("  {name}: {setups} tile setups, {branches} branches, {capped} ran 40 frames");
    branches
}

/// The worlds he is checked in.
fn worlds() -> [(&'static str, World); 5] {
    let minor = |nodes: &[(i64, i64)]| way(PLAIN, nodes);
    // Each way has an inner node besides its cut, so cuts and the corner are neither the
    // start's seeds nor the goal's ends from the far side, and must be loaded to walk past.
    let (n0, n1, cut_a, q, cut_b, s0, s1) = (
        (X - 200, Y - 100),
        (X - 100, Y - 100),
        (X, Y - 100),
        (X + 100, Y - 50),
        (X + 100, Y),
        (X + 100, Y + 100),
        (X + 200, Y + 100),
    );
    let (cut_c, cut_d) = ((X - 100, Y), (X, Y + 100));
    let row = |x| (x, Y - 100);
    [
        // W1: around through NE, cut on the NW|NE and NE/SE edges.
        (
            "around",
            HashMap::from([
                (NW, vec![minor(&[n0, n1, cut_a])]),
                (NE, vec![minor(&[cut_a, q, cut_b])]),
                (SE, vec![minor(&[cut_b, s0, s1])]),
            ]),
        ),
        // W2: through a node on the corner, which needs NE and SW loaded.
        (
            "corner",
            HashMap::from([
                (NW, vec![minor(&[n0, n1, (X, Y)])]),
                (SE, vec![minor(&[(X, Y), s0, s1])]),
            ]),
        ),
        // W3: as W1, but the NE piece is rail.
        (
            "rail gap",
            HashMap::from([
                (NW, vec![minor(&[n0, n1, cut_a])]),
                (NE, vec![way(("", 0, RoadClass::Rail), &[cut_a, q, cut_b])]),
                (SE, vec![minor(&[cut_b, s0, s1])]),
            ]),
        ),
        // W4: two ways, through NE and through SW, whose NW/SW cuts miss by 4 units.
        (
            "two ways",
            HashMap::from([
                (NW, vec![minor(&[n0, n1]), minor(&[cut_a, n1, cut_c])]),
                (NE, vec![minor(&[cut_a, q, cut_b])]),
                (SW, vec![minor(&[(X - 96, Y), (X - 50, Y + 50), cut_d])]),
                (SE, vec![minor(&[cut_b, s0, s1]), minor(&[cut_d, s0])]),
            ]),
        ),
        // W5: a rail shortcut inside NW.
        (
            "rail shortcut",
            HashMap::from([
                (
                    NW,
                    vec![
                        way(("", 0, RoadClass::Footway), &[row(X - 400), row(X - 300)]),
                        way(("", 0, RoadClass::Rail), &[row(X - 300), row(X - 200)]),
                        way(("", 0, RoadClass::Footway), &[row(X - 200), row(X - 100)]),
                    ],
                ),
                (SE, vec![minor(&[s0, s1])]),
            ]),
        ),
    ]
}

#[test]
fn the_walker_keeps_his_promises() {
    let begin = Instant::now();
    let mut branches = 0;
    let mut stats = WalkStats::default();
    for (name, world) in worlds() {
        branches += walk_world(name, &world, &mut stats);
    }
    // Every way a search can end was reached; Budget has its own test below.
    assert!(
        stats.walks > 0
            && stats.arrivals > 0
            && stats.no_route > 0
            && stats.tile_limit > 0
            && stats.failed_twice > 0
            && stats.name_tiles > 0,
        "an outcome never happened: {stats:?}"
    );
    println!(
        "the_walker_keeps_his_promises: {branches} branches in {:.2?}, {stats:?}",
        begin.elapsed()
    );
}

#[test]
fn the_walker_drops_a_goal_over_the_search_budget() {
    let begin = Instant::now();
    // A road zigzagging over more than MAX_SEARCH_NODES nodes inside NW.
    let (ox, oy) = (X - 4096, Y - 4096);
    let mut snake = Vec::new();
    for row in 0..200 {
        let xs: Vec<i64> = (0..202).map(|i| ox + 10 + i * 20).collect();
        let y = oy + 10 + row * 20;
        if row % 2 == 0 {
            snake.extend(xs.iter().map(|&x| (x, y)));
        } else {
            snake.extend(xs.iter().rev().map(|&x| (x, y)));
        }
    }
    assert!(snake.len() > MAX_SEARCH_NODES);
    let goal = node_id(snake.last().unwrap().0, snake.last().unwrap().1);
    let start = node_id(snake[0].0, snake[0].1);
    let world = HashMap::from([(NW, vec![way(PLAIN, &snake)])]);

    let mut choices = Choices::default();
    let mut branches = 0;
    let mut stats = WalkStats::default();
    let init = [(NW, CellState::InGraph), (SE, CellState::InGraph)];
    loop {
        assert!(walk_branch(
            &world,
            &init,
            200,
            start,
            &Picks::Fixed(goal),
            &mut choices,
            &mut stats,
        ));
        branches += 1;
        if !choices.next() {
            break;
        }
    }
    assert_eq!(stats.budget, branches, "{stats:?}");
    println!(
        "the_walker_drops_a_goal_over_the_search_budget: {branches} branches in {:.2?}",
        begin.elapsed()
    );
}

/// A queued trip with every way its tiles may load: he reaches the shop or picks another goal, with
/// the trip still queued, and never stands still for good. Without a failed tile he gets there
/// exactly when the whole map has a route.
#[test]
fn a_queued_trip_reaches_the_shop_or_stays_queued() {
    let begin = Instant::now();
    let (mut branches, mut reached, mut unreachable, mut gave_up) = (0, 0, 0, 0);
    for (name, world) in worlds() {
        let whole = part_loaded(&world, 15);
        let world_of = |(x, y)| node_world(node_id(x, y));
        let shop = world_of((X + 210, Y + 110));
        let off = |n: &NodeId| distance_m(node_world(*n), shop);
        let mut near = whole.nodes_within(shop, walker::SHOP_RADIUS_M);
        near.sort_by(|a, b| off(a).total_cmp(&off(b)));
        let part = walker::largest_part(&whole, &near, &Default::default());
        let target = near.into_iter().find(|n| part.contains(n)).unwrap();
        let (lat, lon) = world_lat_lon(shop);
        let shops = Shops::from([(
            ShopId(1),
            Shop {
                position: Some((lat, lon)),
            },
        )]);
        for mask in 1..16 {
            let mut starts: Vec<NodeId> = part_loaded(&world, mask).nodes().collect();
            starts.retain(|&n| walker::walkable(&whole, n));
            starts.sort_unstable();
            for start in starts {
                let has_route = run_pathfind(
                    &whole,
                    &PathSettings {
                        snap_m: walker::SNAP_M,
                        filter: walker::filter(),
                        tile_limit: 0,
                    },
                    [Some(node_world(start)), Some(node_world(target))],
                )
                .path
                .is_some_and(|path| path.stop == Stop::Arrived);
                let mut choices = Choices::default();
                loop {
                    let mut graph = part_loaded(&world, mask);
                    let mut tiles: HashMap<TileId, CellState> = HashMap::new();
                    let mut any_failed = false;
                    let mut walker = Walker::new(start);
                    walker.set_shops(&shops, Trip::Queued);
                    let mut picked = false;
                    for frame in 0.. {
                        let ctx = format!("{name}, {mask:04b}, {start}, {:?}", choices.taken);
                        assert!(frame < 60, "never done: {ctx}");
                        let state = |t| {
                            if graph.has_cell(t) {
                                CellState::InGraph
                            } else {
                                *tiles.get(&t).unwrap_or(&CellState::NotRequested)
                            }
                        };
                        let fetch = walker.update(&graph, state, 1.7, |_, _| {
                            picked = true;
                            None
                        });
                        assert!(fetch.iter().all(|&t| !graph.has_cell(t)), "{ctx}");
                        if walker.arrived.is_some() {
                            assert_eq!(walker.arrived, Some(Arrival::Shop), "{ctx}");
                            assert_eq!((walker.trip(), walker.locks.goals()), (Trip::None, 0));
                            assert!(off(&walker.at) <= walker::SHOP_RADIUS_M, "{ctx}");
                            assert!(any_failed || walker.at == target, "{ctx}");
                            assert!(any_failed || has_route, "{ctx}");
                            reached += 1;
                            break;
                        }
                        if picked {
                            assert_eq!(walker.trip(), Trip::Queued, "{ctx}");
                            assert!(any_failed || !has_route, "gave up: {ctx}");
                            if any_failed {
                                gave_up += 1;
                            } else {
                                unreachable += 1;
                            }
                            break;
                        }
                        // Each arrives or fails by the next frame.
                        for tile in fetch {
                            if choices.choose(2) == 0 {
                                graph.add_cell(cell_of(&world, tile));
                            } else {
                                any_failed = true;
                                tiles.insert(tile, CellState::Failed);
                            }
                        }
                    }
                    branches += 1;
                    if !choices.next() {
                        break;
                    }
                }
            }
        }
    }
    assert!(reached > 0 && unreachable > 0 && gave_up > 0);
    println!(
        "a_queued_trip_reaches_the_shop_or_stays_queued: {branches} branches, {reached} reached, \
         {unreachable} with no route, {gave_up} given up after a failed tile, in {:.2?}",
        begin.elapsed()
    );
}

// ---------------------------------------------------------------------------------------------
// P4: resuming from a save goes on as if the app was never closed.

/// The graph with the cells of `BLOCK` whose bit is set in `mask` loaded.
fn part_loaded(world: &World, mask: usize) -> StreetGraph {
    let mut graph = StreetGraph::default();
    for (i, &tile) in BLOCK.iter().enumerate() {
        if mask >> i & 1 == 1 {
            graph.add_cell(cell_of(world, tile));
        }
    }
    graph
}

/// One frame `dt` seconds long; every tile he asks for loads at once.
fn frame(
    walker: &mut Walker,
    graph: &mut StreetGraph,
    world: &World,
    dt: f64,
    pick: Option<NodeId>,
) {
    let state = |t| {
        if graph.has_cell(t) {
            CellState::InGraph
        } else {
            CellState::NotRequested
        }
    };
    for tile in walker.update(graph, state, dt, |_, _| pick) {
        graph.add_cell(cell_of(world, tile));
    }
}

/// Runs his search: true once he walks, false when he dropped the goal.
fn finds_a_route(walker: &mut Walker, graph: &mut StreetGraph, world: &World) -> bool {
    for _ in 0..20 {
        match walker.state {
            State::Walking { .. } => return true,
            State::Idle => return false,
            State::Searching { .. } => frame(walker, graph, world, 0.0, None),
        }
    }
    panic!("searching too long");
}

/// Whether all cells the ends of the edge under `at` touch are loaded, as the app makes sure
/// (within 1 km) before he spawns: a search runs past the ends of its first edge either way.
fn street_loaded(graph: &StreetGraph, at: (f64, f64)) -> bool {
    snap(graph, at, &walker::filter(), walker::SNAP_M)
        .is_some_and(|s| graph.is_complete(s.edge.0) && graph.is_complete(s.edge.1))
}

#[test]
fn a_resumed_walk_ends_as_the_saved_one_would() {
    let begin = Instant::now();
    const STEP_M: f64 = 17.0;
    const DT: f64 = STEP_M / walker::SPEED_MPS;
    // `distance_m` over a split edge does not add up to the last micrometres.
    const MM: f64 = 1e-3;
    // Resumed with his street loaded, with only some of it, and not at all.
    let (mut walks, mut same, mut partly, mut off) = (0, 0, 0, 0);
    for (name, world) in worlds() {
        for mask in 1..16 {
            let start_graph = part_loaded(&world, mask);
            let nodes: Vec<NodeId> = start_graph
                .nodes()
                .filter(|&n| walker::walkable(&start_graph, n))
                .collect();
            for &start in &nodes {
                if !street_loaded(&start_graph, node_world(start)) {
                    continue;
                }
                for &goal in nodes.iter().filter(|&&n| n != start) {
                    let mut graph = part_loaded(&world, mask);
                    let mut walker = Walker::new(start);
                    frame(&mut walker, &mut graph, &world, 0.0, Some(goal));
                    let searching = walker.position();
                    if !finds_a_route(&mut walker, &mut graph, &world) {
                        continue;
                    }
                    walks += 1;
                    // Where he was and how far he had to go: while searching, then each frame.
                    let mut saves = vec![(searching, walker.remaining_m().unwrap())];
                    while walker.arrived.is_none() {
                        saves.push((walker.position(), walker.remaining_m().unwrap()));
                        frame(&mut walker, &mut graph, &world, DT, None);
                    }

                    for (at, left) in saves {
                        // As the save file keeps it.
                        let (lat, lon) = world_lat_lon(at);
                        let at = world_fraction(lat, lon);
                        for loaded in 0..16 {
                            let ctx = format!(
                                "{name}, loaded {mask:04b}, {start} to {goal}, {left} m left, \
                                 resumed with {loaded:04b}"
                            );
                            let mut graph = part_loaded(&world, loaded);
                            let whole = street_loaded(&graph, at);
                            let Some(mut resumed) = Walker::resume(&graph, at, Some(goal), 0.0)
                            else {
                                let mut cells = snap_cells(at, walker::SNAP_M).into_iter();
                                assert!(cells.any(|t| !graph.has_cell(t)), "lost: {ctx}");
                                off += 1;
                                continue;
                            };
                            // The saved goal's search must not depend on it.
                            resumed.tile_limit = 0;
                            assert_eq!(resumed.position(), at, "{ctx}");
                            assert!(
                                finds_a_route(&mut resumed, &mut graph, &world),
                                "dropped the goal: {ctx}"
                            );
                            assert_eq!(resumed.goal(), Some(goal), "{ctx}");
                            // Without his own cell he may snap onto a street that starts beside him.
                            let off_by = if whole { MM } else { walker::SNAP_M };
                            assert!(distance_m(resumed.position(), at) <= off_by, "{ctx}");
                            let mut now = resumed.remaining_m().unwrap();
                            if whole {
                                assert!((now - left).abs() <= off_by, "{now} m: {ctx}");
                                same += 1;
                            } else {
                                assert!(now >= left - off_by - MM, "{now} m: {ctx}");
                                partly += 1;
                            }
                            while resumed.arrived.is_none() {
                                frame(&mut resumed, &mut graph, &world, DT, None);
                                let next = resumed.remaining_m().unwrap_or(0.0);
                                assert!((now - next - STEP_M).abs() < 1e-6 || next == 0.0, "{ctx}");
                                now = next;
                            }
                            assert_eq!(resumed.at, goal, "{ctx}");
                            assert_eq!(resumed.position(), node_world(goal), "{ctx}");
                        }
                    }
                }
            }
        }
    }
    assert!(same > 0 && partly > 0 && off > 0);
    println!(
        "a_resumed_walk_ends_as_the_saved_one_would: {walks} walks, resumed {same} times with his \
         street loaded, {partly} with part of it, {off} times refused, in {:.2?}",
        begin.elapsed()
    );
}
