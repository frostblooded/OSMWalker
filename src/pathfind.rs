//! The debug Pathfind run: snaps two points onto allowed roads, searches between them, and keeps
//! loading the z14 tiles the search stops at, up to a tile limit. The walker uses it too.

use std::collections::HashSet;

use crate::cell::NodeId;
use crate::graph::{self, StreetGraph};
use crate::mesh::GraphFilter;
use crate::route::{self, MAX_SEARCH_NODES, Path, Snap, Stop};
use crate::{TileId, style};

/// A z14 tile's state as far as the street graph goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CellState {
    InGraph,
    Loading,
    Failed,
    NotRequested,
}

impl CellState {
    pub fn rgb(self) -> u32 {
        match self {
            CellState::InGraph => style::TILE_IN_GRAPH,
            CellState::Loading => style::TILE_LOADING,
            CellState::Failed => style::TILE_FAILED,
            CellState::NotRequested => style::TILE_NOT_REQUESTED,
        }
    }
}

/// The settings a pathfind run searches and loads with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PathSettings {
    /// How far (metres) a clicked point may be from the road it snaps to.
    pub snap_m: f64,
    /// Which edges the search may use.
    pub filter: GraphFilter,
    /// Most z14 tiles one Start pathfind press may request.
    pub tile_limit: usize,
}

/// Most z14 tiles one search may request before it gives up.
pub const TILE_LIMIT: usize = 200;

impl Default for PathSettings {
    fn default() -> Self {
        PathSettings {
            snap_m: 25.0,
            filter: GraphFilter::default(),
            tile_limit: TILE_LIMIT,
        }
    }
}

/// The result of the last Start pathfind press.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    /// Start and end as clicked for this run, and where they snapped, when they did.
    pub snaps: [Option<((f64, f64), Snap)>; 2],
    pub path: Option<Path>,
    /// Why there is no (whole) path; empty when it arrived.
    pub message: String,
}

/// What the run needs next.
#[derive(Debug, PartialEq)]
pub enum Step {
    /// Tiles it waits for are still loading.
    Wait,
    /// Request these tiles, then wait for them.
    Fetch(Vec<TileId>),
    /// The run is over; its message says why.
    Done,
}

/// A Start pathfind press that keeps loading the z14 tiles its search stops at, with the
/// settings and points it was started with.
#[derive(Debug)]
pub struct Loader {
    settings: PathSettings,
    points: [(f64, f64); 2],
    /// Tiles this run requested or re-requested; counted against the tile limit.
    fetched: HashSet<TileId>,
    /// Failed tiles already re-requested once.
    retried: HashSet<TileId>,
    /// Tiles the next search needs; it runs once none of them is loading.
    waiting: Vec<TileId>,
}

/// " (partial path)" when `run` has a path to show, else "".
pub fn partial(run: &Run) -> &'static str {
    if run.path.as_ref().is_some_and(|p| !p.points.is_empty()) {
        " (partial path)"
    } else {
        ""
    }
}

pub const LOADING: &str = "Loading tiles";

impl Loader {
    pub fn new(settings: PathSettings, points: [(f64, f64); 2]) -> Self {
        Loader {
            settings,
            points,
            fetched: HashSet::new(),
            retried: HashSet::new(),
            waiting: Vec::new(),
        }
    }

    /// Tiles this run requested, counted against its tile limit.
    pub fn fetched(&self) -> usize {
        self.fetched.len()
    }

    pub fn settings(&self) -> PathSettings {
        self.settings
    }

    /// Searches again once nothing it waits for is loading, then works out which tiles the
    /// search lacks: those under the snap radius of a point that found no road, else the cells
    /// around the incomplete node it stopped at. A failed tile it waits for is re-requested once
    /// (on the next search that needs it). `run` gets the latest path and message.
    /// It ignores closed areas on purpose: they bind only the player, not the debug page.
    pub fn step(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        run: &mut Run,
    ) -> Step {
        self.step_avoiding(graph, state, run, &|_| false)
    }

    /// `step` with a route that never enters a node `closed` holds for.
    pub fn step_avoiding(
        &mut self,
        graph: &StreetGraph,
        state: impl Fn(TileId) -> CellState,
        run: &mut Run,
        closed: &dyn Fn(NodeId) -> bool,
    ) -> Step {
        if self.waiting.iter().any(|&t| state(t) == CellState::Loading) {
            return Step::Wait;
        }
        *run = run_avoiding(graph, &self.settings, self.points.map(Some), closed);

        let mut missing: Vec<TileId> = match &run.path {
            None => {
                let unsnapped = self.points.iter().zip(&run.snaps);
                let mut cells: Vec<TileId> = unsnapped
                    .filter(|(_, snap)| snap.is_none())
                    .flat_map(|(&p, _)| route::snap_cells(p, self.settings.snap_m))
                    .collect();
                cells.sort_unstable_by_key(|t| (t.x, t.y));
                cells.dedup();
                cells
            }
            Some(path) if path.stop == Stop::Incomplete => {
                path.last.map(graph::node_cells).unwrap_or_default()
            }
            Some(_) => Vec::new(),
        };
        missing.retain(|&t| state(t) != CellState::InGraph);
        if missing.is_empty() {
            return Step::Done;
        }

        let failed_twice = missing
            .iter()
            .find(|&&t| state(t) == CellState::Failed && self.retried.contains(&t));
        if let Some(t) = failed_twice {
            run.message = format!(
                "Tile {}/{}/{} failed to load{}",
                t.z,
                t.x,
                t.y,
                partial(run)
            );
            return Step::Done;
        }

        let to_fetch: Vec<TileId> = missing
            .iter()
            .copied()
            .filter(|&t| matches!(state(t), CellState::NotRequested | CellState::Failed))
            .collect();
        let new = to_fetch
            .iter()
            .filter(|t| !self.fetched.contains(t))
            .count();
        let limit = self.settings.tile_limit;
        if self.fetched.len() + new > limit {
            run.message = format!("Tile limit of {limit} reached{}", partial(run));
            return Step::Done;
        }

        for &t in &to_fetch {
            if state(t) == CellState::Failed {
                self.retried.insert(t);
            }
            self.fetched.insert(t);
        }
        self.waiting = missing;
        run.message = LOADING.to_string();
        if to_fetch.is_empty() {
            Step::Wait
        } else {
            Step::Fetch(to_fetch)
        }
    }
}

/// Snaps `points` onto roads `settings` allows and searches between them.
pub fn run_pathfind(
    graph: &StreetGraph,
    settings: &PathSettings,
    points: [Option<(f64, f64)>; 2],
) -> Run {
    run_avoiding(graph, settings, points, &|_| false)
}

fn run_avoiding(
    graph: &StreetGraph,
    settings: &PathSettings,
    points: [Option<(f64, f64)>; 2],
    closed: &dyn Fn(NodeId) -> bool,
) -> Run {
    let [Some(start), Some(end)] = points else {
        return Run {
            message: "Set start and end first".to_string(),
            ..Run::default()
        };
    };
    let snap = |p| route::snap(graph, p, &settings.filter, settings.snap_m).map(|s| (p, s));
    let snaps = [snap(start), snap(end)];
    let [Some((_, from)), Some((_, to))] = snaps else {
        let which = if snaps[0].is_none() { "start" } else { "end" };
        let message = format!("No road within {} m of {which}", settings.snap_m);
        return Run {
            snaps,
            message,
            path: None,
        };
    };

    let path = route::find_path_avoiding(
        graph,
        &from,
        &to,
        &settings.filter,
        MAX_SEARCH_NODES,
        closed,
    );
    let message = match path.stop {
        Stop::Arrived => String::new(),
        Stop::NoRoute => "No route between these points with the selected road types".to_string(),
        Stop::Incomplete => "Stopped at tiles not loaded yet (partial path)".to_string(),
        Stop::Budget => format!("Search budget of {MAX_SEARCH_NODES} nodes reached (partial path)"),
    };
    Run {
        snaps,
        path: Some(path),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::RoadClass;
    use std::collections::HashMap;

    #[test]
    fn pathfind_explains_missing_points_and_roads() {
        let graph = StreetGraph::default();
        let settings = PathSettings::default();
        let run = run_pathfind(&graph, &settings, [Some((0.5, 0.5)), None]);
        assert_eq!(run.message, "Set start and end first");
        assert_eq!(run.path, None);

        let run = run_pathfind(&graph, &settings, [Some((0.5, 0.5)), Some((0.6, 0.5))]);
        assert_eq!(run.message, "No road within 25 m of start");
        assert_eq!(run.snaps, [None, None]);
    }

    const CELL: crate::TileId = crate::TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    /// A node `x`, `y` z18 pixels from `CELL`'s corner, and its world point.
    fn at(x: i64, y: i64) -> (crate::cell::NodeId, (f64, f64)) {
        let id = crate::cell::node_id(CELL.x as i64 * 4096 + x, CELL.y as i64 * 4096 + y);
        (id, crate::graph::node_world(id))
    }

    type Ways = Vec<(RoadClass, Vec<crate::cell::NodeId>)>;

    fn cell_of(tile: TileId, ways: Ways) -> crate::cell::Cell {
        let ways = ways
            .into_iter()
            .map(|(class, nodes)| crate::cell::Way {
                name: String::new(),
                level: 0,
                class,
                nodes,
            })
            .collect();
        crate::cell::Cell {
            places: Vec::new(),
            tile,
            ways,
        }
    }

    /// A graph of one cell per entry (adding a tile twice would replace it).
    fn graph_of(cells: Vec<(crate::TileId, Ways)>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        for (tile, ways) in cells {
            graph.add_cell(cell_of(tile, ways));
        }
        graph
    }

    #[test]
    fn pathfind_messages_for_each_outcome() {
        let (a, pa) = at(100, 100);
        let (b, _) = at(300, 100);
        let (c, pc) = at(100, 300);
        let (d, _) = at(300, 300);
        let (_, far) = at(2000, 2000);
        let graph = graph_of(vec![(
            CELL,
            vec![
                (RoadClass::Minor, vec![a, b]),
                (RoadClass::Footway, vec![c, d]),
            ],
        )]);
        let mut settings = PathSettings {
            snap_m: 12.5,
            ..PathSettings::default()
        };

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(far)]);
        assert_eq!(run.message, "No road within 12.5 m of end");
        assert!(run.snaps[0].is_some() && run.snaps[1].is_none() && run.path.is_none());

        let run = run_pathfind(&graph, &settings, [None, Some(pa)]);
        assert_eq!(run.message, "Set start and end first");

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(pc)]);
        assert_eq!(
            run.message,
            "No route between these points with the selected road types"
        );
        assert_eq!(run.path.as_ref().map(|p| p.points.len()), Some(0));
        assert_eq!(run.snaps[0].map(|(clicked, _)| clicked), Some(pa));

        // Without footways the end has nothing to snap to.
        settings.filter.classes[RoadClass::Footway as usize] = false;
        let run = run_pathfind(&graph, &settings, [Some(pa), Some(pc)]);
        assert_eq!(run.message, "No road within 12.5 m of end");

        let run = run_pathfind(&graph, &settings, [Some(pa), Some(at(250, 102).1)]);
        assert_eq!(run.message, "");
        assert_eq!(run.path.map(|p| p.stop), Some(Stop::Arrived));
    }

    #[test]
    fn pathfind_messages_for_partial_paths() {
        // A road running off the east edge of CELL, with the next cell not loaded.
        let (a, pa) = at(3000, 1000);
        let (b, _) = at(3500, 1000);
        let (cut, _) = at(4096, 1000);
        // The end is two cells east; the cell between is not loaded, so `cut` stays incomplete.
        let (e, pe) = at(8500, 1000);
        let (e2, _) = at(8600, 1000);
        let further = crate::TileId {
            x: CELL.x + 2,
            ..CELL
        };
        let graph = graph_of(vec![
            (CELL, vec![(RoadClass::Minor, vec![a, b, cut])]),
            (further, vec![(RoadClass::Minor, vec![e, e2])]),
        ]);
        let run = run_pathfind(&graph, &PathSettings::default(), [Some(pa), Some(pe)]);
        assert_eq!(
            run.message,
            "Stopped at tiles not loaded yet (partial path)"
        );
        let path = run.path.unwrap();
        assert_eq!(path.stop, Stop::Incomplete);
        assert_eq!(path.points.last(), Some(&crate::graph::node_world(cut)));
        assert!(path.length_m > 0.0);

        // A snake over MAX_SEARCH_NODES nodes in one cell: the search runs out of budget.
        let snake = snake();
        let end = crate::graph::node_world(*snake.last().unwrap());
        let start = crate::graph::node_world(snake[0]);
        let graph = graph_of(vec![(CELL, vec![(RoadClass::Minor, snake)])]);
        let run = run_pathfind(&graph, &PathSettings::default(), [Some(start), Some(end)]);
        assert_eq!(
            run.message,
            "Search budget of 40000 nodes reached (partial path)"
        );
        let path = run.path.unwrap();
        assert_eq!(path.stop, Stop::Budget);
        assert!(path.length_m > 0.0);
    }

    /// A road zigzagging over more than MAX_SEARCH_NODES nodes inside `CELL`.
    fn snake() -> Vec<crate::cell::NodeId> {
        let mut snake = Vec::new();
        for row in 0..200 {
            let xs: Vec<i64> = (0..202).map(|i| 10 + i * 20).collect();
            let y = 10 + row * 20;
            if row % 2 == 0 {
                snake.extend(xs.iter().map(|&x| at(x, y).0));
            } else {
                snake.extend(xs.iter().rev().map(|&x| at(x, y).0));
            }
        }
        assert!(snake.len() > MAX_SEARCH_NODES);
        snake
    }

    /// The cell `dx` cells east of `CELL`.
    fn east(dx: u32) -> TileId {
        TileId {
            x: CELL.x + dx,
            ..CELL
        }
    }

    /// Tile states as main.rs sees them: in the graph, else as `fetch` says, else not requested.
    fn states<'a>(
        graph: &'a StreetGraph,
        fetch: &'a HashMap<TileId, CellState>,
    ) -> impl Fn(TileId) -> CellState + 'a {
        |t| match fetch.get(&t) {
            _ if graph.has_cell(t) => CellState::InGraph,
            Some(&state) => state,
            None => CellState::NotRequested,
        }
    }

    fn empty_run() -> Run {
        Run {
            snaps: [None, None],
            path: None,
            message: String::new(),
        }
    }

    /// A road east along y = 1000 from `CELL` (3000) to its edge with `east(1)`, and on from the
    /// `east(1)`/`east(2)` edge to 8600 in `east(2)`; start and end on it.
    struct Road {
        west: Ways,
        middle: Ways,
        far: Ways,
        start: (f64, f64),
        end: (f64, f64),
    }

    fn sample_road() -> Road {
        let (a, start) = at(3000, 1000);
        let (b, _) = at(3500, 1000);
        let (cut, _) = at(4096, 1000);
        let (cut2, _) = at(8192, 1000);
        let (e, end) = at(8500, 1000);
        let (e2, _) = at(8600, 1000);
        Road {
            west: vec![(RoadClass::Minor, vec![a, b, cut])],
            middle: vec![(RoadClass::Minor, vec![cut, cut2])],
            far: vec![(RoadClass::Minor, vec![cut2, e, e2])],
            start,
            end,
        }
    }

    #[test]
    fn loader_requests_incomplete_cells_and_waits_for_them() {
        let road = sample_road();
        let mut graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::new();
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        assert_eq!(run.message, LOADING);
        let path = run.path.as_ref().unwrap();
        assert_eq!((path.stop, path.points.len()), (Stop::Incomplete, 3));
        assert_eq!(loader.fetched.len(), 1);

        // While it loads, no search: the run stays as it was left.
        fetch.insert(east(1), CellState::Loading);
        run.message = "untouched".to_string();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Wait, "untouched"));

        graph.add_cell(cell_of(east(1), road.middle));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(run.path.unwrap().stop, Stop::Arrived);
        assert_eq!(loader.fetched.len(), 1);
    }

    #[test]
    fn loader_loads_snap_tiles_and_counts_only_its_requests_against_the_limit() {
        // Limit 1: the end's tile uses it up, so the cell between cannot be requested.
        let road = sample_road();
        let settings = PathSettings {
            tile_limit: 1,
            ..PathSettings::default()
        };
        let mut graph = graph_of(vec![(CELL, road.west.clone())]);
        let fetch = HashMap::new();
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let mut run = empty_run();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(2)]));
        assert_eq!(run.message, LOADING);
        assert!(run.snaps[0].is_some() && run.snaps[1].is_none());

        graph.add_cell(cell_of(east(2), road.far.clone()));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "Tile limit of 1 reached (partial path)");

        // The same, but the map already requested the cell between: waiting for it is free.
        let mut graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::from([(east(1), CellState::Loading)]);
        let mut loader = Loader::new(settings, [road.start, road.end]);
        loader.fetched.insert(east(2));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Wait, LOADING));
        graph.add_cell(cell_of(east(1), road.middle));
        fetch.clear();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(loader.fetched.len(), 1);

        // Limit 0 stops before the first request, with nothing to show yet.
        let graph = graph_of(vec![(CELL, sample_road().west)]);
        let settings = PathSettings {
            tile_limit: 0,
            ..settings
        };
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "Tile limit of 0 reached");
    }

    #[test]
    fn loader_retries_a_failed_tile_once() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        // Failed before the run, e.g. by Load visible z14.
        let mut fetch = HashMap::from([(east(1), CellState::Failed)]);
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        fetch.insert(east(1), CellState::Loading);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Wait);

        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(
            run.message,
            format!("Tile 14/{}/6039 failed to load (partial path)", CELL.x + 1)
        );
        assert_eq!(run.path.unwrap().stop, Stop::Incomplete);
        assert_eq!(loader.fetched.len(), 1);
    }

    #[test]
    fn loader_retries_a_tile_that_fails_during_the_run_once() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west), (east(2), road.far)]);
        let mut fetch = HashMap::new();
        let mut loader = Loader::new(PathSettings::default(), [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        // First attempt fails: requested again, still one tile against the limit.
        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        assert_eq!(loader.fetched.len(), 1);
        // Second attempt fails: the run ends and keeps its partial path.
        fetch.insert(east(1), CellState::Failed);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(
            run.message,
            format!("Tile 14/{}/6039 failed to load (partial path)", CELL.x + 1)
        );
        assert!(!run.path.unwrap().points.is_empty());
    }

    #[test]
    fn loader_may_use_exactly_the_tile_limit() {
        let road = sample_road();
        let settings = PathSettings {
            tile_limit: 2,
            ..PathSettings::default()
        };
        let mut graph = graph_of(vec![(CELL, road.west)]);
        let fetch = HashMap::new();
        let mut loader = Loader::new(settings, [road.start, road.end]);
        let mut run = empty_run();

        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(2)]));
        graph.add_cell(cell_of(east(2), road.far));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Fetch(vec![east(1)]));
        graph.add_cell(cell_of(east(1), road.middle));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!((step, run.message.as_str()), (Step::Done, ""));
        assert_eq!(run.path.unwrap().stop, Stop::Arrived);
    }

    #[test]
    fn loader_says_no_road_only_once_the_snap_tiles_are_in() {
        let road = sample_road();
        let graph = graph_of(vec![(CELL, road.west.clone())]);
        let mut loader = Loader::new(PathSettings::default(), [road.start, at(6000, 2000).1]);
        let mut run = empty_run();
        let fetch = HashMap::new();
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(
            (step, run.message.as_str()),
            (Step::Fetch(vec![east(1)]), LOADING)
        );

        let mut graph = graph;
        graph.add_cell(cell_of(east(1), Vec::new()));
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.message, "No road within 25 m of end");
    }

    #[test]
    fn loader_stops_at_no_route_and_budget_without_fetching() {
        let (a, pa) = at(100, 100);
        let (b, _) = at(300, 100);
        let (c, pc) = at(100, 300);
        let (d, _) = at(300, 300);
        let graph = graph_of(vec![(
            CELL,
            vec![
                (RoadClass::Minor, vec![a, b]),
                (RoadClass::Minor, vec![c, d]),
            ],
        )]);
        let fetch = HashMap::new();
        let mut run = empty_run();
        let mut loader = Loader::new(PathSettings::default(), [pa, pc]);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.path.as_ref().unwrap().stop, Stop::NoRoute);

        let snake = snake();
        let ends = [snake[0], *snake.last().unwrap()].map(crate::graph::node_world);
        let graph = graph_of(vec![(CELL, vec![(RoadClass::Minor, snake)])]);
        let mut loader = Loader::new(PathSettings::default(), ends);
        let step = loader.step(&graph, states(&graph, &fetch), &mut run);
        assert_eq!(step, Step::Done);
        assert_eq!(run.path.unwrap().stop, Stop::Budget);
        assert!(loader.fetched.is_empty());
    }
}
