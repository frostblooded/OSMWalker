//! What the debug overlay's hover card picks under the cursor, what it says and where it goes.

use crate::cell::{NodeId, RoadClass, node_units};
use crate::graph::{StreetGraph, distance_m, node_world};
use crate::mesh::{GraphFilter, JUNCTION_RADIUS, NODE_RADIUS, OVERLAY_HALF_WIDTH};
use crate::{TileId, View, style, world_lat_lon};

/// A graph node or one edge (its ends as (min, max)).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hover {
    Node(NodeId),
    Edge(NodeId, NodeId),
}

/// How far (in pixels) outside a drawn edge or dot the cursor may be and still pick it.
pub const HOVER_RADIUS: f64 = 6.0;
/// Value colours of the node card's `complete` row.
pub const YES: u32 = 0x208020;
pub const NO: u32 = 0xd02020;
const CELL_ZOOM: u8 = 14;

/// The shown node or edge nearest the cursor, within HOVER_RADIUS of its drawn shape; nodes win
/// ties. Pass the view the overlay was drawn with, so hits match its pixels.
pub fn hit_test(
    graph: &StreetGraph,
    filter: &GraphFilter,
    view: &View,
    screen: (f64, f64),
    cursor: (f64, f64),
) -> Option<Hover> {
    let reach = HOVER_RADIUS + JUNCTION_RADIUS as f64;
    let top_left = view.screen_to_world((cursor.0 - reach, cursor.1 - reach), screen);
    let bottom_right = view.screen_to_world((cursor.0 + reach, cursor.1 + reach), screen);
    let cells = 2f64.powi(CELL_ZOOM as i32);
    let index = |w: f64| (w * cells).floor().clamp(0.0, cells - 1.0) as u32;
    let pixel = |id| view.world_to_screen(node_world(id), screen);
    // (score, node before edge on ties, what)
    let mut best: Option<(f64, u8, Hover)> = None;
    let mut offer = |score: f64, rank: u8, hover: Hover| {
        if score <= HOVER_RADIUS && best.is_none_or(|(s, r, _)| (score, rank) < (s, r)) {
            best = Some((score, rank, hover));
        }
    };

    for y in index(top_left.1)..=index(bottom_right.1) {
        for x in index(top_left.0)..=index(bottom_right.0) {
            let tile = TileId { z: CELL_ZOOM, x, y };
            for &n in graph.cell_nodes(tile) {
                let a = pixel(n);
                let mut shown = false;
                let mut degree = 0;
                for (m, level, class) in graph.links(n) {
                    degree += 1;
                    if !filter.shows(level, class) {
                        continue;
                    }
                    shown = true;
                    let d = segment_distance(cursor, a, pixel(m));
                    let score = (d - OVERLAY_HALF_WIDTH as f64).max(0.0);
                    offer(score, 1, Hover::Edge(n.min(m), n.max(m)));
                }
                if shown {
                    // The drawn dot's radius: its size counts all links, like the overlay's.
                    let radius = if degree >= 3 {
                        JUNCTION_RADIUS
                    } else {
                        NODE_RADIUS
                    };
                    let d = (cursor.0 - a.0).hypot(cursor.1 - a.1);
                    offer((d - radius as f64).max(0.0), 0, Hover::Node(n));
                }
            }
        }
    }

    best.map(|(_, _, hover)| hover)
}

fn segment_distance(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let length2 = dx * dx + dy * dy;
    let t = if length2 == 0.0 {
        0.0
    } else {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / length2).clamp(0.0, 1.0)
    };

    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// The hover card's text: a title on a coloured header, key/value rows (with an optional value
/// colour), then free lines under a separator.
#[derive(Debug, PartialEq)]
pub struct Card {
    pub title: String,
    pub header_rgb: u32,
    pub rows: Vec<(&'static str, String, Option<u32>)>,
    pub lines: Vec<String>,
}

pub fn level_text(level: i64) -> String {
    match level.signum() {
        0 => "ground".to_string(),
        1 => format!("bridge, layer {level}"),
        _ => format!("tunnel, layer {level}"),
    }
}

fn level_rgb(level: i64) -> u32 {
    [
        style::GRAPH_TUNNEL,
        style::GRAPH_GROUND,
        style::GRAPH_BRIDGE,
    ][(level.signum() + 1) as usize]
}

fn units_text(id: NodeId) -> String {
    let (x, y) = node_units(id);
    format!("{x}, {y}")
}

fn name_text(name: &str) -> &str {
    if name.is_empty() { "(unnamed)" } else { name }
}

/// The card for `hover`. A node's header takes the colour of its dot: red while incomplete,
/// else the level of its lowest shown link.
pub fn card(graph: &StreetGraph, filter: &GraphFilter, hover: &Hover) -> Card {
    match *hover {
        Hover::Node(n) => {
            let mut links: Vec<_> = graph.links(n).collect();
            links.sort_unstable_by_key(|l| l.0);
            let complete = graph.is_complete(n);
            let level = links
                .iter()
                .filter(|&&(_, level, class)| filter.shows(level, class))
                .map(|&(_, level, _)| level)
                .min_by_key(|l| l.abs())
                .unwrap_or(0);
            let (lat, lon) = world_lat_lon(node_world(n));
            let lines = links
                .iter()
                .map(|&(m, level, class)| {
                    let name = graph.edge(n, m).map_or("", |e| e.0);
                    format!(
                        "{} · {} · {}",
                        name_text(name),
                        class.label(),
                        level_text(level)
                    )
                })
                .collect();

            Card {
                title: if links.len() >= 3 {
                    "Node · junction".to_string()
                } else {
                    "Node".to_string()
                },
                header_rgb: if complete {
                    level_rgb(level)
                } else {
                    style::GRAPH_INCOMPLETE
                },
                rows: vec![
                    ("id", units_text(n), None),
                    ("lat/lon", format!("{lat:.5}, {lon:.5}"), None),
                    ("links", links.len().to_string(), None),
                    if complete {
                        ("complete", "yes".to_string(), Some(YES))
                    } else {
                        ("complete", "no".to_string(), Some(NO))
                    },
                ],
                lines,
            }
        }
        Hover::Edge(a, b) => {
            let (name, level, class) = graph.edge(a, b).unwrap_or(("", 0, RoadClass::Other));
            let length = distance_m(node_world(a), node_world(b));

            Card {
                title: format!("Road · {}", name_text(name)),
                header_rgb: level_rgb(level),
                rows: vec![
                    ("class", class.label().to_string(), None),
                    ("level", level_text(level), None),
                    ("length", format!("{length:.1} m"), None),
                    ("from", units_text(a), None),
                    ("to", units_text(b), None),
                ],
                lines: Vec::new(),
            }
        }
    }
}

/// Gap between the cursor and the card.
const CARD_GAP: f32 = 16.0;

/// The card's top left: below right of the cursor, flipped per axis when it would leave the
/// screen, and always inside it. When that spot overlaps `obstacle` (x, y, w, h), the other
/// sides of the cursor are tried in turn.
pub fn card_position(
    cursor: (f32, f32),
    size: (f32, f32),
    screen: (f32, f32),
    obstacle: Option<(f32, f32, f32, f32)>,
) -> (f32, f32) {
    let axis = |cursor: f32, size: f32, screen: f32, after: bool| {
        let at = if after {
            cursor + CARD_GAP
        } else {
            cursor - CARD_GAP - size
        };
        at.min(screen - size).max(0.0)
    };
    let after_x = cursor.0 + CARD_GAP + size.0 <= screen.0;
    let after_y = cursor.1 + CARD_GAP + size.1 <= screen.1;
    let candidates = [
        (after_x, after_y),
        (!after_x, after_y),
        (after_x, !after_y),
        (!after_x, !after_y),
    ]
    .map(|(ax, ay)| {
        (
            axis(cursor.0, size.0, screen.0, ax),
            axis(cursor.1, size.1, screen.1, ay),
        )
    });
    let overlaps = |(x, y): (f32, f32)| {
        obstacle.is_some_and(|(ox, oy, ow, oh)| {
            x < ox + ow && ox < x + size.0 && y < oy + oh && oy < y + size.1
        })
    };

    candidates
        .into_iter()
        .find(|&at| !overlaps(at))
        .unwrap_or(candidates[0])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cell::{Cell, UNITS, Way, node_id};

    const SCREEN: (f64, f64) = (800.0, 600.0);
    const TILE: TileId = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    const X0: i64 = 9253 * 4096;
    const Y0: i64 = 6039 * 4096;

    fn way(class: RoadClass, nodes: Vec<NodeId>) -> Way {
        Way {
            name: String::new(),
            level: 0,
            class,
            nodes,
        }
    }

    fn graph(ways: Vec<Way>) -> StreetGraph {
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell { tile: TILE, ways });
        graph
    }

    /// A z18 view (one unit per pixel) centred on tile units (X0 + 2000, Y0 + 2000).
    fn view() -> View {
        let size = 2f64.powi(14) * UNITS;
        View {
            center: ((X0 + 2000) as f64 / size, (Y0 + 2000) as f64 / size),
            zoom: 18.0,
        }
    }

    fn at(x: i64, y: i64) -> NodeId {
        node_id(X0 + x, Y0 + y)
    }

    fn cursor(x: f64, y: f64) -> (f64, f64) {
        let size = 2f64.powi(14) * UNITS;
        view().world_to_screen(((X0 as f64 + x) / size, (Y0 as f64 + y) / size), SCREEN)
    }

    fn hit(graph: &StreetGraph, filter: &GraphFilter, x: f64, y: f64) -> Option<Hover> {
        hit_test(graph, filter, &view(), SCREEN, cursor(x, y))
    }

    #[test]
    fn edge_middle_picks_the_edge_and_far_picks_nothing() {
        let (a, b) = (at(2000, 2000), at(1900, 2000));
        let graph = graph(vec![way(RoadClass::Minor, vec![a, b])]);
        let filter = GraphFilter::default();

        assert_eq!(
            hit(&graph, &filter, 1950.0, 2003.0),
            Some(Hover::Edge(b, a))
        );
        assert_eq!(hit(&graph, &filter, 1950.0, 2010.0), None);
    }

    #[test]
    fn near_a_junction_picks_the_node_and_the_nearer_edge_wins() {
        let j = at(2000, 2000);
        let graph = graph(vec![
            way(RoadClass::Minor, vec![at(1900, 2000), j, at(2100, 2000)]),
            way(RoadClass::Minor, vec![j, at(2000, 2100)]),
            // Parallel to the first way, 6 px below it.
            way(RoadClass::Minor, vec![at(1900, 2006), at(1990, 2006)]),
        ]);
        let filter = GraphFilter::default();

        assert_eq!(hit(&graph, &filter, 2002.0, 2000.0), Some(Hover::Node(j)));
        // 4 px from the first way, 2 px from the parallel one.
        assert_eq!(
            hit(&graph, &filter, 1950.0, 2004.0),
            Some(Hover::Edge(at(1900, 2006), at(1990, 2006)))
        );
        assert_eq!(
            hit(&graph, &filter, 1950.0, 2002.0),
            Some(Hover::Edge(at(1900, 2000), j))
        );
    }

    #[test]
    fn hidden_edges_and_their_nodes_are_not_hoverable() {
        let (a, b, c) = (at(2000, 2000), at(1900, 2000), at(2000, 1900));
        let graph = graph(vec![
            way(RoadClass::Steps, vec![b, a]),
            way(RoadClass::Minor, vec![a, c]),
        ]);
        let mut filter = GraphFilter::default();
        filter.classes[RoadClass::Steps as usize] = false;

        assert_eq!(hit(&graph, &filter, 1950.0, 2000.0), None);
        assert_eq!(hit(&graph, &filter, 1900.0, 2000.0), None);
        // `a` still has a shown link.
        assert_eq!(hit(&graph, &filter, 2000.0, 2000.0), Some(Hover::Node(a)));
    }

    #[test]
    fn node_card_of_an_incomplete_junction() {
        // On the east edge, whose neighbour cell is not loaded.
        let j = at(4096, 2000);
        let graph = graph(vec![
            way(RoadClass::Minor, vec![at(4000, 2000), j]),
            way(RoadClass::Footway, vec![j, at(4096, 2100)]),
            way(RoadClass::Footway, vec![j, at(4096, 1900)]),
        ]);
        let card = card(&graph, &GraphFilter::default(), &Hover::Node(j));
        let (lat, lon) = world_lat_lon(node_world(j));

        assert_eq!(card.title, "Node · junction");
        assert_eq!(card.header_rgb, style::GRAPH_INCOMPLETE);
        assert_eq!(
            card.rows,
            vec![
                ("id", format!("{}, {}", X0 + 4096, Y0 + 2000), None),
                ("lat/lon", format!("{lat:.5}, {lon:.5}"), None),
                ("links", "3".to_string(), None),
                ("complete", "no".to_string(), Some(NO)),
            ]
        );
        assert!(
            card.rows[1]
                .1
                .split(", ")
                .all(|v| v.split('.').nth(1).unwrap().len() == 5)
        );
        assert_eq!(
            card.lines,
            vec![
                "(unnamed) · Minor · ground",
                "(unnamed) · Footway · ground",
                "(unnamed) · Footway · ground",
            ]
        );
    }

    #[test]
    fn edge_card_and_level_text() {
        let (a, b) = (at(2000, 2000), at(2030, 2040));
        let graph = graph(vec![Way {
            name: "бул. Витоша".into(),
            level: 1,
            class: RoadClass::Major,
            nodes: vec![a, b],
        }]);
        let card = card(&graph, &GraphFilter::default(), &Hover::Edge(a, b));
        let length = distance_m(node_world(a), node_world(b));

        assert_eq!(card.title, "Road · бул. Витоша");
        assert_eq!(card.header_rgb, style::GRAPH_BRIDGE);
        assert_eq!(card.rows[0].1, "Major");
        assert_eq!(card.rows[1].1, "bridge, layer 1");
        assert_eq!(card.rows[2].1, format!("{length:.1} m"));
        assert!(card.lines.is_empty());
        assert_eq!(level_text(0), "ground");
        assert_eq!(level_text(-1), "tunnel, layer -1");
    }

    #[test]
    fn card_position_flips_and_fits() {
        let screen = (800.0, 600.0);
        let size = (200.0, 100.0);

        assert_eq!(
            card_position((100.0, 100.0), size, screen, None),
            (116.0, 116.0)
        );
        assert_eq!(
            card_position((700.0, 100.0), size, screen, None),
            (484.0, 116.0)
        );
        assert_eq!(
            card_position((100.0, 550.0), size, screen, None),
            (116.0, 434.0)
        );
        for cursor in [(0.0, 0.0), (799.0, 599.0), (400.0, 50.0), (10.0, 590.0)] {
            let (x, y) = card_position(cursor, size, screen, None);
            assert!(x >= 0.0 && y >= 0.0 && x + size.0 <= 800.0 && y + size.1 <= 600.0);
        }
    }

    #[test]
    fn card_position_keeps_clear_of_an_obstacle() {
        let screen = (800.0, 600.0);
        let size = (200.0, 100.0);
        // The open debug window: a column at the right.
        let window = Some((490.0, 40.0, 300.0, 560.0));

        // 20 px left of the window: flips to the left of the cursor.
        assert_eq!(
            card_position((470.0, 300.0), size, screen, window),
            (254.0, 316.0)
        );
        // Far from it: unchanged.
        assert_eq!(
            card_position((100.0, 100.0), size, screen, window),
            (116.0, 116.0)
        );
        // Above a band that blocks both spots below the cursor: goes above.
        let short = Some((0.0, 400.0, 800.0, 200.0));
        assert_eq!(
            card_position((150.0, 380.0), size, screen, short),
            (166.0, 264.0)
        );
    }
}
