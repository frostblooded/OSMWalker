use osm_walker::{Shape, TileId, View, decode_tile, tile_point_to_world, world_fraction};

const SOFIA_LAT: f64 = 42.6977;
const SOFIA_LON: f64 = 23.3219;

#[test]
fn decodes_layers_of_a_sofia_tile() {
    let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
    let tile = decode_tile(bytes).unwrap();
    let mut roads = Vec::new();

    for feature in &tile.layers["transportation"] {
        if let Shape::Lines(lines) = &feature.shape {
            roads.extend(lines);
        }
    }

    assert!(roads.len() > 100, "only {} roads", roads.len());

    // Tiles carry a small buffer past their edges, so allow a little outside 0..1.
    for road in &roads {
        assert!(road.len() >= 2);

        for &(x, y) in road.iter() {
            assert!((-0.2..1.2).contains(&x) && (-0.2..1.2).contains(&y));
        }
    }

    let building = tile.layers["building"]
        .iter()
        .find_map(|feature| match &feature.shape {
            Shape::Polygons {
                vertices,
                triangles,
            } if !triangles.is_empty() => Some((vertices, triangles)),
            _ => None,
        });
    let (vertices, triangles) = building.expect("no triangulated building");

    assert_eq!(triangles.len() % 3, 0);
    assert!(
        triangles
            .iter()
            .all(|&index| (index as usize) < vertices.len())
    );

    let names = &tile.layers["transportation_name"];
    assert!(names.iter().any(|feature| !feature.name.is_empty()));
}

#[test]
fn sofia_is_in_the_fixture_tile() {
    let view = View {
        center: world_fraction(SOFIA_LAT, SOFIA_LON),
        zoom: 14.0,
    };

    let tiles = view.visible_tiles((10.0, 10.0));

    assert_eq!(
        tiles,
        vec![TileId {
            z: 14,
            x: 9253,
            y: 6039
        }]
    );
}

#[test]
fn screen_and_world_round_trip_and_zoom_keeps_anchor() {
    let screen = (800.0, 600.0);

    let mut view = View {
        center: world_fraction(SOFIA_LAT, SOFIA_LON),
        zoom: 15.3,
    };

    let pixel = (123.0, 456.0);
    let world = view.screen_to_world(pixel, screen);
    let back = view.world_to_screen(world, screen);

    assert!((back.0 - pixel.0).abs() < 1e-6 && (back.1 - pixel.1).abs() < 1e-6);

    view.zoom_at(17.0, pixel, screen);
    let after_zoom = view.world_to_screen(world, screen);

    assert!((after_zoom.0 - pixel.0).abs() < 1e-6 && (after_zoom.1 - pixel.1).abs() < 1e-6);
}

#[test]
fn tile_corner_maps_to_world_fraction() {
    let tile = TileId { z: 1, x: 1, y: 0 };
    let corner = tile_point_to_world(tile, (1.0, 1.0));

    assert_eq!(corner, (1.0, 0.5));
}

#[test]
fn headless_label_placement_keeps_a_screenful_of_labels_on_screen() {
    use macroquad::math::{Rect, vec2};
    use osm_walker::labels::{self, Placed};

    let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
    let tile = decode_tile(bytes).unwrap();
    // Tile at z17 is 2048 px; centre it in an 800x600 window.
    let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;
    let candidates = labels::collect(&tile, 2048.0, 17.0, &width);
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    let placed = labels::place([(candidates.as_slice(), vec2(-624.0, -724.0))], screen, &[]);

    assert!(candidates.len() > placed.len(), "nothing was dropped");
    assert!(placed.len() > 20, "only {} labels placed", placed.len());

    for label in &placed {
        let at = match label {
            Placed::Point { at, .. } => *at,
            Placed::Line { centre, .. } => *centre,
        };
        assert!(screen.contains(at), "{at} is off screen");
    }
}

#[test]
fn labels_keep_clear_of_blocked_boxes_like_the_fps_counter() {
    use macroquad::math::{Rect, vec2};
    use osm_walker::labels::{self, Anchor, Placed};

    let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
    let tile = decode_tile(bytes).unwrap();
    let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;
    let candidates = labels::collect(&tile, 2048.0, 17.0, &width);
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    let origin = vec2(-624.0, -724.0);
    // A large top-left box, so labels would land there if it were not blocked.
    let blocked = Rect::new(0.0, 0.0, 400.0, 300.0);

    // Every box a placed label covers on screen.
    let boxes = |label: &Placed| -> Vec<Rect> {
        match label {
            Placed::Point {
                candidate,
                icon,
                dot,
                marker_box,
                text_centre,
                ..
            } => {
                let mut boxes = Vec::new();

                if icon.is_some() || *dot {
                    boxes.push(*marker_box);
                }

                if let Some(centre) = text_centre {
                    let size = candidate.size as f32;
                    boxes.push(Rect::new(
                        centre.x - candidate.width / 2.0,
                        centre.y - size / 2.0,
                        candidate.width,
                        size,
                    ));
                }

                boxes
            }
            Placed::Line { candidate, .. } => match &candidate.anchor {
                Anchor::Line { boxes, .. } => boxes
                    .iter()
                    .map(|rect| Rect::new(rect.x + origin.x, rect.y + origin.y, rect.w, rect.h))
                    .collect(),
                Anchor::Point { .. } => panic!("line label with a point anchor"),
            },
        }
    };

    let free = labels::place([(candidates.as_slice(), origin)], screen, &[]);
    let under = free
        .iter()
        .filter(|label| boxes(label).iter().any(|rect| rect.overlaps(&blocked)))
        .count();
    assert!(under > 5, "only {under} labels would sit under the box");

    let placed = labels::place([(candidates.as_slice(), origin)], screen, &[blocked]);
    assert!(placed.len() > 20, "only {} labels placed", placed.len());

    for label in &placed {
        for rect in boxes(label) {
            assert!(
                !rect.overlaps(&blocked),
                "{rect:?} is under the blocked box"
            );
        }
    }
}

#[test]
fn fixture_tile_meshes_cover_the_tile_at_the_requested_scale() {
    use osm_walker::mesh::{GROUND, LINE_PARTS, build_areas, build_lines, road_part};

    let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
    let tile = decode_tile(bytes).unwrap();

    let areas = build_areas(&tile, &["building"]);
    assert!(
        areas.indices.len() > 3000,
        "{} building indices",
        areas.indices.len()
    );
    assert!(
        areas
            .indices
            .iter()
            .all(|&i| (i as usize) < areas.vertices.len())
    );

    // Lines are in pixels: the same tile at twice the scale spans twice as far.
    let extent = |scale: f32| {
        let parts = build_lines(&tile, 16.0, scale);
        assert_eq!(parts.len(), LINE_PARTS);
        let roads: usize = (0..osm_walker::style::RAIL)
            .map(|class| parts[road_part(GROUND, false, class)].indices.len())
            .sum();
        assert!(roads > 1000, "only {roads} road indices");

        parts
            .iter()
            .flat_map(|part| &part.vertices)
            .map(|vertex| vertex.position.x.max(vertex.position.y))
            .fold(0.0f32, f32::max)
    };

    let (small, large) = (extent(1024.0), extent(2048.0));
    assert!((1000.0..1100.0).contains(&small), "extent {small} at 1024");
    assert!((2000.0..2100.0).contains(&large), "extent {large} at 2048");
}
