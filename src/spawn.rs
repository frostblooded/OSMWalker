//! Where the player starts: at his saved place, else on a random street near it or near the middle of
//! the map. Tested without a window; the main loop asks once the tiles around there are in.

use macroquad::rand::ChooseRandom;
use osm_walker::TileId;
use osm_walker::cell::NodeId;
use osm_walker::conditions::Locks;
use osm_walker::graph::StreetGraph;
use osm_walker::route;
use osm_walker::walker::{self, Walker};

/// The widest search for a street to start on.
const MAX_RADIUS_M: f64 = 64_000.0;

/// The saved position, goal and share of the way.
pub type Resume = ((f64, f64), Option<NodeId>, f64);

pub enum Spawn {
    At(Box<Walker>),
    /// No open street this near: look twice as far.
    Widen,
    /// The streets at his saved place failed to load. Starting anywhere else would overwrite it.
    Lost,
    Nowhere,
}

/// Starts him within `radius_m` of `start`, for which `cells` have loaded or `failed`.
pub fn spawn(
    graph: &StreetGraph,
    locks: &Locks,
    resume: Option<Resume>,
    (start, radius_m): ((f64, f64), f64),
    cells: &[TileId],
    failed: impl Fn(&TileId) -> bool,
) -> Spawn {
    if let Some((at, goal, progress)) = resume {
        if let Some(walker) = Walker::resume(graph, at, goal, progress) {
            return Spawn::At(Box::new(walker));
        }
        if route::snap_cells(at, walker::SNAP_M).iter().any(&failed) {
            return Spawn::Lost;
        }
    }
    let mut nodes = graph.nodes_within(start, radius_m);
    let mut connected = walker::largest_part(graph, &nodes, locks);
    // No open street in reach, and not because its tile failed.
    if connected.is_empty() && !cells.iter().any(failed) {
        if radius_m < MAX_RADIUS_M && locks.nearest_open(start).is_some() {
            return Spawn::Widen;
        }
        // There is none at all.
        connected = walker::largest_part(graph, &nodes, &Locks::default());
    }
    nodes.retain(|n| connected.contains(n));
    match nodes.choose() {
        Some(&node) => Spawn::At(Box::new(Walker::new(node))),
        None => Spawn::Nowhere,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osm_walker::cell::build_cell;
    use osm_walker::decode_tile;
    use osm_walker::tile_point_to_world;

    const TILE: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };

    fn graph() -> StreetGraph {
        let tile = std::fs::read("tests/fixtures/14_9253_6039.pbf").expect("fixture tile");
        let mut graph = StreetGraph::default();
        graph.add_cell(build_cell(TILE, &decode_tile(tile).unwrap()));
        graph
    }

    #[test]
    fn he_starts_near_his_place_and_never_elsewhere_when_its_tile_failed() {
        let at = tile_point_to_world(TILE, (0.5, 0.5));
        let (empty, streets, locks) = (StreetGraph::default(), graph(), Locks::default());
        let start = |graph, resume: bool, failed: bool| {
            let resume = resume.then_some((at, None, 0.0));
            spawn(graph, &locks, resume, (at, 1000.0), &[TILE], |_| failed)
        };
        for resume in [false, true] {
            let Spawn::At(walker) = start(&streets, resume, false) else {
                panic!("he has streets there");
            };
            let away = osm_walker::graph::distance_m(walker.position(), at);
            assert!(away <= 1000.0, "{away} m");
        }
        assert!(matches!(start(&empty, true, true), Spawn::Lost));
        assert!(matches!(start(&empty, false, true), Spawn::Nowhere));
        assert!(matches!(start(&empty, true, false), Spawn::Widen));
    }
}
