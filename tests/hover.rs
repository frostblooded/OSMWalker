//! The debug overlay's hover pick and card, on small hand-made graphs at z18 (one unit per pixel).

use osm_walker::cell::{Cell, NodeId, RoadClass, UNITS, Way, node_id};
use osm_walker::graph::StreetGraph;
use osm_walker::hover::{Hover, YES, card, hit_test};
use osm_walker::mesh::GraphFilter;
use osm_walker::{TileId, View, style};

const SCREEN: (f64, f64) = (800.0, 600.0);
const NW: TileId = TileId {
    z: 14,
    x: 9253,
    y: 6039,
};
const SE: TileId = TileId {
    z: 14,
    x: 9254,
    y: 6040,
};
/// Global units of the corner the four cells around NW/SE share.
const CORNER: (i64, i64) = (9254 * 4096, 6040 * 4096);

fn at(dx: i64, dy: i64) -> NodeId {
    node_id(CORNER.0 + dx, CORNER.1 + dy)
}

fn way(level: i64, class: RoadClass, nodes: Vec<NodeId>) -> Way {
    Way {
        name: String::new(),
        level,
        class,
        nodes,
    }
}

fn world(dx: f64, dy: f64) -> (f64, f64) {
    let size = 2f64.powi(14) * UNITS;
    ((CORNER.0 as f64 + dx) / size, (CORNER.1 as f64 + dy) / size)
}

/// The z18 view centred on the corner.
fn view() -> View {
    View {
        center: world(0.0, 0.0),
        zoom: 18.0,
    }
}

fn hit(graph: &StreetGraph, dx: f64, dy: f64) -> Option<Hover> {
    let cursor = view().world_to_screen(world(dx, dy), SCREEN);
    hit_test(graph, &GraphFilter::default(), &view(), SCREEN, cursor)
}

#[test]
fn a_node_in_the_diagonal_cell_is_picked_across_the_corner() {
    let (n, m) = (at(2, 2), at(100, 100));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: SE,
        ways: vec![way(0, RoadClass::Minor, vec![n, m])],
    });
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: NW,
        ways: vec![way(0, RoadClass::Minor, vec![at(-100, -50), at(-50, -100)])],
    });

    // The cursor sits in the north-west cell, about 6 px from the dot in the south-east one.
    assert_eq!(hit(&graph, -2.0, -2.0), Some(Hover::Node(n)));
}

#[test]
fn a_small_dot_is_picked_within_6_px_of_its_drawn_edge_only() {
    // A dead end: its dot is the small one (1.5 px), its edge runs west.
    let (end, other) = (at(-200, -200), at(-300, -200));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: NW,
        ways: vec![way(0, RoadClass::Minor, vec![other, end])],
    });

    // 7 px east of the dot centre: 5.5 px from the dot.
    assert_eq!(hit(&graph, -193.0, -200.0), Some(Hover::Node(end)));
    // 8.5 px east: 7 px from the dot and 7.75 px from the edge, so nothing.
    assert_eq!(hit(&graph, -191.5, -200.0), None);
}

#[test]
fn headers_take_the_level_colour_of_a_complete_node_and_of_an_edge() {
    // A tunnel node in the middle of the north-west cell, so it is complete.
    let (a, b, c) = (at(-2000, -2000), at(-1900, -2000), at(-2100, -2000));
    let mut graph = StreetGraph::default();
    graph.add_cell(Cell {
        places: Vec::new(),
        tile: NW,
        ways: vec![way(-1, RoadClass::Major, vec![b, a, c])],
    });
    let filter = GraphFilter::default();

    let node = card(&graph, &filter, &Hover::Node(a));
    assert_eq!(node.title, "Node");
    assert_eq!(node.header_rgb, style::GRAPH_TUNNEL);
    assert_eq!(
        node.rows[3],
        ("complete", "yes".to_string(), Some(YES)),
        "{node:?}"
    );
    assert_eq!(node.rows[2].1, "2");

    let edge = card(&graph, &filter, &Hover::Edge(a.min(b), a.max(b)));
    assert_eq!(edge.title, "Road · (unnamed)");
    assert_eq!(edge.header_rgb, style::GRAPH_TUNNEL);
    assert_eq!(edge.rows[1].1, "tunnel, layer -1");
}
