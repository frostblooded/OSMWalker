use osm_walker::pois::Pois;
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

/// The fixture tile's labels at z17 (2048 px), placed, with its corner where an 800x600
/// window centred on it puts it.
fn fixture_placement() -> (
    Vec<osm_walker::labels::LabelCandidate>,
    osm_walker::labels::Placement,
) {
    use osm_walker::labels::{self, Placement};

    let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
    let tile = decode_tile(bytes).unwrap();
    let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;
    let candidates = labels::collect(&tile, 2048.0, 17.0, Pois::ALL, &width);
    let id = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    let mut placement = Placement::new(id, 2048.0);
    placement.add([(id, candidates.as_slice())]);

    (candidates, placement)
}

/// Every box a label covers, in pixels from the placement's reference corner.
fn label_boxes(
    candidates: &[osm_walker::labels::LabelCandidate],
    label: &osm_walker::labels::Placed,
) -> Vec<macroquad::math::Rect> {
    use macroquad::math::Rect;
    use osm_walker::labels::{Anchor, Placed};

    match *label {
        Placed::Point {
            index,
            icon,
            dot,
            marker_box,
            text_centre,
            ..
        } => {
            let candidate = &candidates[index];
            let mut boxes = Vec::new();

            if icon.is_some() || dot {
                boxes.push(marker_box);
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
        Placed::Line { index, centre, .. } => match &candidates[index].anchor {
            // Anchor boxes are from the tile corner; the label's centre says where that went.
            Anchor::Line {
                centre: from_corner,
                boxes,
                ..
            } => boxes
                .iter()
                .map(|rect| rect.offset(centre - *from_corner))
                .collect(),
            Anchor::Point { .. } => panic!("line label with a point anchor"),
        },
    }
}

#[test]
fn headless_label_placement_keeps_a_screenful_of_labels_on_screen() {
    use macroquad::math::{Rect, vec2};

    let (candidates, placement) = fixture_placement();
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    let offset = vec2(-624.0, -724.0);
    let visible = placement.visible(offset, screen, &[]);

    assert!(candidates.len() > visible.len(), "nothing was dropped");
    assert!(visible.len() > 20, "only {} labels visible", visible.len());

    for label in &visible {
        let boxes = label_boxes(&candidates, label);
        assert!(
            boxes
                .iter()
                .any(|rect| rect.offset(offset).overlaps(&screen)),
            "{boxes:?} is off screen"
        );
    }
}

/// Each switch takes its own part of the POIs away and nothing else, and what is hidden takes no room.
#[test]
fn poi_switches_hide_only_their_part_of_pois() {
    use osm_walker::labels::{self, Anchor, Placed, Placement};

    let tile = decode_tile(std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap()).unwrap();
    let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;
    let collect = |zoom: f64, pois| {
        let scale = (osm_walker::TILE_SIZE * 2f64.powf(zoom - 14.0)) as f32;
        labels::collect(&tile, scale, zoom, pois, &width)
    };

    for zoom in [14.0, 15.0, 16.0, 17.0, 18.0] {
        let all = collect(zoom, Pois::ALL);

        for bits in 0..8 {
            let pois = Pois {
                icons: bits & 1 > 0,
                names: bits & 2 > 0,
                dots: bits & 4 > 0,
            };
            // Every label with all on, less what is off; only POIs have an icon or a dot.
            let expected = all.iter().filter_map(|label| match label.anchor {
                Anchor::Point {
                    at,
                    icon,
                    dot,
                    text,
                } if icon.is_some() || dot => {
                    let icon = icon.filter(|_| pois.icons);
                    let (dot, text) = (dot && pois.dots, text && pois.names);
                    let width = if text { label.width } else { 0.0 };
                    let some = icon.is_some() || dot || text;
                    some.then(|| format!("{} {width} {at} {icon:?} {dot} {text}", label.text))
                }
                _ => Some(describe(label)),
            });
            let got = collect(zoom, pois);
            let got: Vec<_> = got.iter().map(describe).collect();
            assert_eq!(got, expected.collect::<Vec<_>>(), "{pois:?} at z{zoom}");
        }
    }

    // The fixture has POIs of both kinds, and nothing of them is left when all are off.
    let marks = |pois| {
        let labels = collect(18.0, pois);
        let has = |mark: fn(&Anchor) -> bool| labels.iter().filter(|l| mark(&l.anchor)).count();
        (
            has(|anchor| matches!(anchor, Anchor::Point { icon: Some(_), .. })),
            has(|anchor| matches!(anchor, Anchor::Point { dot: true, .. })),
        )
    };
    let (icons, dots) = marks(Pois::ALL);
    assert!(icons > 50 && dots > 50, "{icons} icons, {dots} dots");
    assert_eq!(marks(Pois::default()), (0, 0));

    // A name without its mark stands on the point itself.
    let names = Pois {
        names: true,
        ..Pois::default()
    };
    let (names, none) = (collect(18.0, names), collect(18.0, Pois::default()));
    assert!(names.len() > none.len() + 50);
    let id = TileId {
        z: 14,
        x: 9253,
        y: 6039,
    };
    let mut placement = Placement::new(id, 8192.0);
    placement.add([(id, names.as_slice())]);
    let everywhere = macroquad::math::Rect::new(-1e9, -1e9, 2e9, 2e9);
    for label in placement.visible(macroquad::math::Vec2::ZERO, everywhere, &[]) {
        if let Placed::Point {
            at, text_centre, ..
        } = label
        {
            assert!(text_centre.is_some_and(|centre| centre.distance(at) < 1e-3));
        }
    }
}

/// All that `collect` says of a label.
fn describe(label: &osm_walker::labels::LabelCandidate) -> String {
    use osm_walker::labels::Anchor;

    let (text, width) = (&label.text, label.width);
    match &label.anchor {
        Anchor::Point {
            at,
            icon,
            dot,
            text: shown,
        } => format!("{text} {width} {at} {icon:?} {dot} {shown}"),
        Anchor::Line { centre, angle, .. } => format!("{text} {width} {centre} {angle}"),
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

/// What the app shows each frame of a pan, mirroring `main.rs`: a `Placement` made at the
/// first frame's zoom with the first visible tile as reference, tiles added `delay` frames
/// after they first come within `TILE_MARGIN` of the window (all tiles carry the fixture's
/// labels), and labels culled with the reference corner of the snapped view as offset.
struct PanSim {
    candidates: Vec<osm_walker::labels::LabelCandidate>,
    placement: osm_walker::labels::Placement,
    first_seen: std::collections::HashMap<TileId, usize>,
}

const SCREEN: (f64, f64) = (800.0, 600.0);

impl PanSim {
    fn new(view: &View) -> Self {
        let bytes = std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap();
        let tile = decode_tile(bytes).unwrap();
        let width = |text: &str, size: u16| text.chars().count() as f32 * size as f32 * 0.55;
        let draw_view = view.snapped(SCREEN, 1.0);
        let reference = draw_view.visible_tiles(SCREEN)[0];
        let scale = osm_walker::TILE_SIZE * 2f64.powf(view.zoom - reference.z as f64);

        PanSim {
            candidates: osm_walker::labels::collect(
                &tile,
                scale as f32,
                view.zoom,
                Pois::ALL,
                &width,
            ),
            placement: osm_walker::labels::Placement::new(reference, scale as f32),
            first_seen: Default::default(),
        }
    }

    /// Screen position of a tile's corner in the snapped view, as `TileTransform` computes it.
    fn corner(draw_view: &View, tile: TileId) -> macroquad::math::Vec2 {
        let at = draw_view.world_to_screen(tile_point_to_world(tile, (0.0, 0.0)), SCREEN);
        macroquad::math::vec2(at.0 as f32, at.1 as f32)
    }

    /// One frame: returns the shown labels and the reference corner on screen.
    fn frame(
        &mut self,
        frame: usize,
        view: &View,
        delay: usize,
    ) -> (Vec<osm_walker::labels::Placed>, macroquad::math::Vec2) {
        let draw_view = view.snapped(SCREEN, 1.0);
        let margin = 2.0 * osm_walker::labels::TILE_MARGIN;
        let ready: Vec<TileId> = draw_view
            .visible_tiles((SCREEN.0 + margin, SCREEN.1 + margin))
            .into_iter()
            .filter(|tile| frame >= *self.first_seen.entry(*tile).or_insert(frame) + delay)
            .collect();
        let candidates = self.candidates.as_slice();
        self.placement
            .add(ready.iter().map(|&tile| (tile, candidates)));
        let offset = Self::corner(&draw_view, self.placement.reference());
        let screen = macroquad::math::Rect::new(0.0, 0.0, SCREEN.0 as f32, SCREEN.1 as f32);

        (self.placement.visible(offset, screen, &[]), offset)
    }
}

fn placed_position(label: &osm_walker::labels::Placed) -> macroquad::math::Vec2 {
    use osm_walker::labels::Placed;

    match *label {
        Placed::Point { at, .. } => at,
        Placed::Line { centre, .. } => centre,
    }
}

#[test]
fn panning_with_tiles_arriving_never_moves_or_drops_a_label_on_screen() {
    use macroquad::math::{Rect, vec2};
    use std::collections::HashMap;

    // A fractional zoom, so tile corners are not on whole pixels; the pan is not whole pixels either.
    let mut view = View {
        center: world_fraction(SOFIA_LAT, SOFIA_LON),
        zoom: 16.5,
    };
    let step = (13.3, -7.7);
    /// Frames from a tile's request to its labels.
    const DELAY: usize = 4;
    let mut sim = PanSim::new(&view);
    let screen = Rect::new(0.0, 0.0, 800.0, 600.0);
    /// Each shown label's position from the reference corner and its sub-pixel phase on screen.
    type Shown = HashMap<(TileId, usize), (macroquad::math::Vec2, macroquad::math::Vec2)>;
    let mut previous: Option<(Shown, macroquad::math::Vec2)> = None;
    let mut most = 0;

    for frame in 0..300 {
        let (shown, offset) = sim.frame(frame, &view, DELAY);
        most = most.max(shown.len());
        let now: Shown = shown
            .iter()
            .map(|label| {
                let map_at = placed_position(label);
                let at = map_at + offset;
                (
                    label.source(),
                    (map_at, vec2(at.x.rem_euclid(1.0), at.y.rem_euclid(1.0))),
                )
            })
            .collect();

        if let Some((before, before_offset)) = &previous {
            let moved = offset - *before_offset;
            // Whole pixels, up to f32 noise.
            assert!(
                moved.distance(moved.round()) < 1e-3,
                "frame {frame}: moved {moved} px"
            );

            for (source, (map_at, phase)) in &now {
                if let Some((old_at, old_phase)) = before.get(source) {
                    assert!(
                        map_at.distance(*old_at) < 1e-3,
                        "frame {frame}: {source:?} moved"
                    );
                    // Phases near 0 and 1 are the same.
                    let d = (*phase - *old_phase).abs();
                    let d = d.min(vec2(1.0, 1.0) - d);
                    assert!(d.x < 1e-3 && d.y < 1e-3, "frame {frame}: {source:?} phase");
                }
            }

            // Every label shown last frame is still placed, and stays while a box of it is on
            // screen.
            let everything: HashMap<_, _> = sim
                .placement
                .visible(offset, Rect::new(-1e9, -1e9, 2e9, 2e9), &[])
                .into_iter()
                .map(|label| (label.source(), label))
                .collect();

            for source in before.keys() {
                let label = everything
                    .get(source)
                    .unwrap_or_else(|| panic!("frame {frame}: {source:?} was removed"));
                let boxes = label_boxes(&sim.candidates, label);
                let on = boxes
                    .iter()
                    .any(|rect| rect.offset(offset).overlaps(&screen));
                assert!(
                    !on || now.contains_key(source),
                    "frame {frame}: {source:?} disappeared"
                );
            }

            // A label comes in over the window edge, never already on screen. The first frames
            // wait for their tiles.
            for source in now.keys().filter(|source| !before.contains_key(source)) {
                let was_on = label_boxes(&sim.candidates, &everything[source])
                    .iter()
                    .any(|rect| rect.offset(*before_offset).overlaps(&screen));
                assert!(
                    frame <= DELAY || !was_on,
                    "frame {frame}: {source:?} popped in"
                );
            }
        }

        previous = Some((now, offset));
        view.center.0 += step.0 / view.world_pixels();
        view.center.1 += step.1 / view.world_pixels();
    }

    assert!(most > 20, "at most {most} labels shown");
    // The pan crossed into tiles that arrived later.
    assert!(
        sim.first_seen.len() > 6,
        "only {} tiles seen",
        sim.first_seen.len()
    );
}

#[test]
fn labels_stay_on_their_features_after_a_long_pan_at_z19() {
    // At z19 a z14 tile is 8192 px, so pixels from the reference corner grow fast while panning.
    let start = View {
        center: world_fraction(SOFIA_LAT, SOFIA_LON),
        zoom: 19.0,
    };
    let mut sim = PanSim::new(&start);
    sim.frame(0, &start, 0);

    for pan in [20_000.0, 200_000.0, 1_000_000.0] {
        let mut view = start;
        view.center.0 += pan / view.world_pixels();
        view.center.1 += 0.6 * pan / view.world_pixels();
        let (shown, offset) = sim.frame(1, &view, 0);
        let draw_view = view.snapped(SCREEN, 1.0);
        assert!(shown.len() > 5, "only {} shown after {pan} px", shown.len());

        let mut worst = 0.0f32;

        for label in &shown {
            let (tile, index) = label.source();
            let from_corner = match &sim.candidates[index].anchor {
                osm_walker::labels::Anchor::Point { at, .. } => *at,
                osm_walker::labels::Anchor::Line { centre, .. } => *centre,
            };
            // Where the tile's own geometry puts that point.
            let exact = PanSim::corner(&draw_view, tile) + from_corner;
            worst = worst.max((placed_position(label) + offset).distance(exact));
        }

        // A quarter pixel is invisible; a label off its street by pixels is not.
        assert!(worst < 0.25, "labels {worst} px off after a {pan} px pan");
    }
}

/// "Load visible z14" below z14 must cover exactly the drawn tiles: the z14 range's parents are the visible tiles.
#[test]
fn z14_tile_range_lies_under_the_visible_tiles() {
    use std::collections::HashSet;

    for zoom in [9.7, 12.0, 12.3, 13.9] {
        let view = View {
            center: world_fraction(SOFIA_LAT, SOFIA_LON),
            zoom,
        }
        .snapped((800.0, 600.0), 1.0);
        let z = view.tile_zoom();
        let visible: HashSet<TileId> = view.visible_tiles((800.0, 600.0)).into_iter().collect();
        let (xs, ys) = view.tile_range(14, (800.0, 600.0));
        let shift = 14 - z;
        let parents: HashSet<TileId> = ys
            .flat_map(|y| {
                xs.clone().map(move |x| TileId {
                    z,
                    x: x >> shift,
                    y: y >> shift,
                })
            })
            .collect();
        assert_eq!(parents, visible, "zoom {zoom}");
    }
}

#[test]
fn buffer_places_decode_but_only_the_tiles_own_are_labelled() {
    let (candidates, _) = fixture_placement();
    let has = |name: &str| candidates.iter().any(|c| c.text == name);
    // Център sits in the tile, ж.к. Сердика in the buffer west of it.
    assert!(has("Център") && !has("ж.к. Сердика"));
    let tile = decode_tile(std::fs::read("tests/fixtures/14_9253_6039.pbf").unwrap()).unwrap();
    assert!(
        tile.layers["place"]
            .iter()
            .any(|f| f.name == "ж.к. Сердика")
    );
}
