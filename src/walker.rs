//! The player walking on his own: he picks a random walkable node as his goal, finds a route there
//! (loading the z14 tiles the search stops at, like the debug Pathfind), walks it at `SPEED_MPS`,
//! and on arrival picks the next goal. Rail edges are never walked.

use crate::cell::{NodeId, RoadClass};
use crate::graph::{StreetGraph, distance_m, node_world};
use crate::mesh::GraphFilter;
use crate::pathfind::{CellState, Loader, PathSettings, Run, Step};
use crate::route::{Path, Stop};
use crate::{TileId, world_lat_lon};

pub const SPEED_MPS: f64 = 10.0;
/// Most z14 tiles one goal's search may request before he gives up on it.
pub const TILE_LIMIT: usize = 200;
/// He starts and ends on nodes, so the snaps only need to find that node's own edges.
const SNAP_M: f64 = 1.0;

/// Every road but rail.
pub fn filter() -> GraphFilter {
    let mut filter = GraphFilter::default();
    filter.classes[RoadClass::Rail as usize] = false;
    filter
}

/// Whether `n` has a link he may walk.
pub fn walkable(graph: &StreetGraph, n: NodeId) -> bool {
    graph.links(n).any(|(_, _, class)| class != RoadClass::Rail)
}

/// The `r`-th (wrapping) walkable node other than `from`, or None when there is none.
pub fn pick_goal(graph: &StreetGraph, from: NodeId, r: usize) -> Option<NodeId> {
    let nodes: Vec<NodeId> = graph
        .nodes()
        .filter(|&n| n != from && walkable(graph, n))
        .collect();
    (!nodes.is_empty()).then(|| nodes[r % nodes.len()])
}

#[derive(Debug)]
pub enum State {
    /// No goal he can reach yet.
    Idle,
    /// Standing still while the route to the goal is searched and its tiles load.
    Searching { loader: Box<Loader>, run: Run },
    /// On `path`, `walked_m` metres along it.
    Walking { path: Path, walked_m: f64 },
}

#[derive(Debug)]
pub struct Walker {
    /// The node he last stood on.
    pub at: NodeId,
    pub goal: Option<NodeId>,
    pub state: State,
    /// Most tiles one goal's search may request.
    pub tile_limit: usize,
}

impl Walker {
    pub fn new(at: NodeId) -> Self {
        Walker {
            at,
            goal: None,
            state: State::Idle,
            tile_limit: TILE_LIMIT,
        }
    }

    /// One frame `dt` seconds long: steps the search or walks on. Once idle (at the start, on
    /// arrival, or when a goal could not be reached) it asks `pick` for the next goal. `state`
    /// gives any z14 tile's state; returns the tiles to request now.
    pub fn update(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        dt: f64,
        pick: impl FnOnce(&StreetGraph, NodeId) -> Option<NodeId>,
    ) -> Vec<TileId> {
        let mut fetch = Vec::new();
        match &mut self.state {
            State::Idle => {}
            State::Searching { loader, run } => match loader.step(graph, state, run) {
                Step::Wait => {}
                Step::Fetch(tiles) => fetch = tiles,
                Step::Done => {
                    self.state = match run.path.take() {
                        Some(path) if path.stop == Stop::Arrived => State::Walking {
                            path,
                            walked_m: 0.0,
                        },
                        // No route, budget, tile limit or a tile that failed twice.
                        _ => State::Idle,
                    };
                }
            },
            State::Walking { path, walked_m } => {
                *walked_m += SPEED_MPS * dt;
                if *walked_m >= path.length_m {
                    self.at = self.goal.unwrap_or(self.at);
                    self.state = State::Idle;
                }
            }
        }

        if matches!(self.state, State::Idle) {
            self.goal = pick(graph, self.at);
            if let Some(goal) = self.goal {
                let settings = PathSettings {
                    snap_m: SNAP_M,
                    filter: filter(),
                    tile_limit: self.tile_limit,
                };
                let loader = Box::new(Loader::new(
                    settings,
                    [node_world(self.at), node_world(goal)],
                ));
                let run = Run {
                    snaps: [None, None],
                    path: None,
                    message: String::new(),
                };
                self.state = State::Searching { loader, run };
            }
        }
        fetch
    }

    /// Where he is now, as a world fraction.
    pub fn position(&self) -> (f64, f64) {
        match &self.state {
            State::Walking { path, walked_m } => point_along(&path.points, *walked_m).0,
            _ => node_world(self.at),
        }
    }

    /// The rest of the route, from where he is to the goal; empty when not walking.
    pub fn remaining(&self) -> Vec<(f64, f64)> {
        match &self.state {
            State::Walking { path, walked_m } => {
                let (at, i) = point_along(&path.points, *walked_m);
                std::iter::once(at)
                    .chain(path.points.iter().skip(i + 1).copied())
                    .collect()
            }
            _ => Vec::new(),
        }
    }

    /// Metres of route left; None when not walking.
    pub fn remaining_m(&self) -> Option<f64> {
        match &self.state {
            State::Walking { path, walked_m } => Some((path.length_m - walked_m).max(0.0)),
            _ => None,
        }
    }
}

/// The point `m` metres along `points`, and the index of the segment it is on (past the end:
/// the last point and index).
pub fn point_along(points: &[(f64, f64)], m: f64) -> ((f64, f64), usize) {
    let mut left = m.max(0.0);
    for (i, w) in points.windows(2).enumerate() {
        let d = distance_m(w[0], w[1]);
        if left < d {
            let t = left / d;
            let at = (
                w[0].0 + t * (w[1].0 - w[0].0),
                w[0].1 + t * (w[1].1 - w[0].1),
            );
            return (at, i);
        }
        left -= d;
    }
    (
        points.last().copied().unwrap_or_default(),
        points.len().saturating_sub(1),
    )
}

/// The name of a walkable street at `goal`, else its latitude and longitude.
pub fn goal_text(graph: &StreetGraph, goal: NodeId) -> String {
    let name = graph
        .neighbors(goal)
        .filter(|&(n, name)| {
            !name.is_empty() && graph.edge(goal, n).is_some_and(|e| e.2 != RoadClass::Rail)
        })
        .map(|(_, name)| name)
        .min();
    match name {
        Some(name) => name.to_string(),
        None => {
            let (lat, lon) = world_lat_lon(node_world(goal));
            format!("{lat:.5}, {lon:.5}")
        }
    }
}

/// Whole metres under a kilometre, else kilometres with 2 decimals.
pub fn distance_text(m: f64) -> String {
    if m.round() < 1000.0 {
        format!("{m:.0} m")
    } else {
        format!("{:.2} km", m / 1000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Cell, Way, node_id};

    const CELL: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    /// The node `x`, `y` z18 pixels from `CELL`'s corner.
    fn at(x: i64, y: i64) -> NodeId {
        node_id(CELL.x as i64 * 4096 + x, CELL.y as i64 * 4096 + y)
    }

    fn way(class: RoadClass, name: &str, nodes: Vec<NodeId>) -> Way {
        Way {
            name: name.to_string(),
            level: 0,
            class,
            nodes,
        }
    }

    fn graph_of(cells: Vec<(TileId, Vec<Way>)>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        for (tile, ways) in cells {
            graph.add_cell(Cell { tile, ways });
        }
        graph
    }

    /// Only `CELL` loaded; every other tile not requested.
    fn only_cell(t: TileId) -> CellState {
        if t == CELL {
            CellState::InGraph
        } else {
            CellState::NotRequested
        }
    }

    #[test]
    fn point_along_walks_segments() {
        let (a, b, c) = (
            node_world(at(0, 0)),
            node_world(at(100, 0)),
            node_world(at(100, 100)),
        );
        let points = [a, b, c];
        let ab = distance_m(a, b);
        let bc = distance_m(b, c);
        assert_eq!(point_along(&points, 0.0), (a, 0));
        let (mid, i) = point_along(&points, ab / 2.0);
        assert_eq!(i, 0);
        assert!((distance_m(a, mid) - ab / 2.0).abs() < 1e-6);
        // At the joint it is on the next segment.
        let (joint, i) = point_along(&points, ab);
        assert_eq!(i, 1);
        assert!(distance_m(joint, b) < 1e-6);
        assert_eq!(point_along(&points, ab + bc + 5.0), (c, 2));
        assert_eq!(point_along(&[], 3.0), ((0.0, 0.0), 0));
    }

    #[test]
    fn pick_goal_skips_from_and_rail_only_nodes() {
        let (a, b, c, d) = (at(0, 0), at(100, 0), at(200, 0), at(300, 0));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Footway, "", vec![a, b]),
                way(RoadClass::Rail, "", vec![c, d]),
            ],
        )]);
        assert!(walkable(&graph, a) && !walkable(&graph, c));
        for r in 0..10 {
            assert_eq!(pick_goal(&graph, a, r), Some(b));
        }
        let alone = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "", vec![a, b])])]);
        let lone = graph_of(vec![(CELL, vec![way(RoadClass::Rail, "", vec![a, b])])]);
        assert_eq!(pick_goal(&alone, b, 3), Some(a));
        assert_eq!(pick_goal(&lone, a, 0), None);
    }

    #[test]
    fn he_searches_then_walks_at_ten_metres_a_second_and_arrives() {
        let (a, b, c) = (at(100, 100), at(600, 100), at(600, 600));
        let graph = graph_of(vec![(CELL, vec![way(RoadClass::Minor, "", vec![a, b, c])])]);
        let mut walker = Walker::new(a);

        // Idle: picks the goal and stands still.
        assert!(
            walker
                .update(&graph, only_cell, 1.0, |_, _| Some(c))
                .is_empty()
        );
        assert!(matches!(walker.state, State::Searching { .. }));
        assert_eq!((walker.goal, walker.position()), (Some(c), node_world(a)));
        assert_eq!(walker.remaining_m(), None);

        // The search arrives: walking, not yet moved.
        walker.update(&graph, only_cell, 1.0, |_, _| None);
        let length = walker.remaining_m().expect("walking");
        let want =
            distance_m(node_world(a), node_world(b)) + distance_m(node_world(b), node_world(c));
        assert!((length - want).abs() < 1e-6, "{length} vs {want}");
        assert_eq!(walker.position(), node_world(a));

        walker.update(&graph, only_cell, 0.5, |_, _| None);
        assert!((distance_m(node_world(a), walker.position()) - 5.0).abs() < 1e-6);
        assert!((walker.remaining_m().unwrap() - (length - 5.0)).abs() < 1e-6);
        let rest = walker.remaining();
        assert_eq!(rest[0], walker.position());
        assert_eq!(rest.last(), Some(&node_world(c)));

        // Arrives exactly on the goal, and picks the next one.
        let mut picked = None;
        walker.update(&graph, only_cell, length, |_, from| {
            picked = Some(from);
            Some(a)
        });
        assert_eq!(picked, Some(c));
        assert_eq!(walker.at, c);
        assert_eq!(walker.goal, Some(a));
        assert_eq!(walker.position(), node_world(c));
        assert!(matches!(walker.state, State::Searching { .. }));
    }

    #[test]
    fn he_waits_for_the_cells_an_incomplete_search_stops_at() {
        let east = |dx| TileId {
            x: CELL.x + dx,
            ..CELL
        };
        let (a, b, cut) = (at(3000, 1000), at(3500, 1000), at(4096, 1000));
        let (cut2, e) = (at(8192, 1000), at(8500, 1000));
        let graph = graph_of(vec![
            (CELL, vec![way(RoadClass::Minor, "", vec![a, b, cut])]),
            (east(2), vec![way(RoadClass::Minor, "", vec![cut2, e])]),
        ]);
        let state = |t| {
            if graph.has_cell(t) {
                CellState::InGraph
            } else {
                CellState::NotRequested
            }
        };
        let mut walker = Walker::new(a);
        walker.update(&graph, state, 1.0, |_, _| Some(e));
        assert_eq!(
            walker.update(&graph, state, 1.0, |_, _| None),
            vec![east(1)]
        );
        assert!(matches!(walker.state, State::Searching { .. }));
        assert_eq!(walker.position(), node_world(a));

        // Over the tile limit he gives up and picks again.
        let mut walker = Walker::new(a);
        walker.tile_limit = 0;
        walker.update(&graph, state, 1.0, |_, _| Some(e));
        let fetch = walker.update(&graph, state, 1.0, |_, _| None);
        assert!(fetch.is_empty());
        assert!(matches!(walker.state, State::Idle) && walker.goal.is_none());
        assert_eq!(walker.at, a);
    }

    #[test]
    fn he_never_walks_rail() {
        let (a, b, c, d) = (at(100, 100), at(300, 100), at(500, 100), at(700, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Footway, "", vec![a, b]),
                way(RoadClass::Rail, "", vec![b, c]),
                way(RoadClass::Footway, "", vec![c, d]),
            ],
        )]);
        let mut walker = Walker::new(a);
        walker.update(&graph, only_cell, 1.0, |_, _| Some(d));
        let mut again = false;
        walker.update(&graph, only_cell, 1.0, |_, _| {
            again = true;
            None
        });
        assert!(again, "a goal with no route is dropped");
        assert!(matches!(walker.state, State::Idle));
        assert_eq!(walker.at, a);
    }

    #[test]
    fn goal_text_prefers_a_walkable_name() {
        let (a, b, c, d) = (at(100, 100), at(300, 100), at(500, 100), at(700, 100));
        let graph = graph_of(vec![(
            CELL,
            vec![
                way(RoadClass::Rail, "Tram 5", vec![a, b]),
                way(RoadClass::Footway, "ул. Граф Игнатиев", vec![b, c]),
                way(RoadClass::Minor, "", vec![c, d]),
            ],
        )]);
        assert_eq!(goal_text(&graph, b), "ул. Граф Игнатиев");
        let (lat, lon) = world_lat_lon(node_world(a));
        assert_eq!(goal_text(&graph, a), format!("{lat:.5}, {lon:.5}"));
        let text = goal_text(&graph, d);
        assert!(text.starts_with("42.") && text.contains(", 23."), "{text}");
        assert_eq!(text.split(", ").next().unwrap().len(), "42.12345".len());
    }

    #[test]
    fn distances_switch_to_km_at_1000_m() {
        assert_eq!(distance_text(830.0), "830 m");
        assert_eq!(distance_text(999.0), "999 m");
        assert_eq!(distance_text(1000.0), "1.00 km");
        assert_eq!(distance_text(1234.0), "1.23 km");
    }
}
