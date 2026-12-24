//! The game panel, a card bottom left, always the same size: a heading ("GOAL", "GOAL NEAR" or
//! "GOAL IN") with the route's distance and time left, the walker's goal, then one row with the
//! Follow | Free camera control and the "Path" switch. Drawn by hand with the label font (Cyrillic
//! street names). The settings are saved to `settings.json` in the working directory whenever they
//! change.

use macroquad::prelude::*;
use osm_walker::style::{self, hex};
use osm_walker::walker::{GoalKind, Walker, distance_text, time_text};
use serde_json::Value;

use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, BODY, MARGIN, PAD, SEGMENTED_H, TITLE};

const SETTINGS_PATH: &str = "settings.json";
const WIDTH: f32 = 248.0;
/// The camera control's track and the "Path" switch's hit area, on the panel's last row.
const CAMERA_W: f32 = 128.0;
const PATH_W: f32 = 88.0;
const CAMERAS: [Camera; 2] = [Camera::Follow, Camera::Free];
const STATUS_H: f32 = 16.0;
const GOAL_H: f32 = 24.0;

/// What the camera does once the player has spawned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Camera {
    /// Centred on the player; drag does not pan, the wheel zooms around him.
    Follow,
    /// Stays put; drag pans, the wheel zooms around the cursor.
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub show_path: bool,
    pub camera: Camera,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_path: true,
            camera: Camera::Follow,
        }
    }
}

/// The settings file's text; each missing or bad key falls back to its default.
pub fn parse_settings(text: &str) -> Settings {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    Settings {
        show_path: json["show_path"].as_bool().unwrap_or(true),
        camera: if json["camera"] == "free" {
            Camera::Free
        } else {
            Camera::Follow
        },
    }
}

pub fn settings_json(settings: Settings) -> String {
    let camera = match settings.camera {
        Camera::Follow => "follow",
        Camera::Free => "free",
    };
    let json = serde_json::json!({ "camera": camera, "show_path": settings.show_path });
    serde_json::to_string_pretty(&json).expect("plain JSON") + "\n"
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelText {
    /// How the goal's name relates to it; `ui::heading` draws it in capitals.
    pub heading: &'static str,
    /// The goal's street, place or lat/lon; `None` with no goal.
    pub goal: Option<String>,
    /// The distance and time left; `None` while searching (or with no goal).
    pub route: Option<(String, String)>,
}

fn heading(kind: GoalKind) -> &'static str {
    match kind {
        GoalKind::At => "Goal",
        GoalKind::Near => "Goal near",
        GoalKind::In => "Goal in",
    }
}

pub fn text(walker: &Walker) -> PanelText {
    let goal = walker.goal_name.as_ref();
    PanelText {
        heading: heading(goal.map_or(GoalKind::At, |g| g.kind)),
        goal: goal.map(|g| g.name.clone()),
        route: walker
            .remaining_m()
            .map(|m| (distance_text(m), format!(" · {}", time_text(m)))),
    }
}

/// Where the panel's parts go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelLayout {
    pub card: Rect,
    /// The heading left; the distance and time (or "Finding route…") right.
    pub status: Rect,
    /// The goal row (name or "No goal").
    pub goal: Rect,
    /// The Follow | Free track, left on the last row.
    pub camera: Rect,
    /// The "Path" switch's hit area (label and switch), right on the last row.
    pub path: Rect,
}

/// The panel bottom left, 12 in; when it shares columns with `attribution` (small windows) its
/// bottom sits 8 above it instead.
pub fn layout(screen: Vec2, attribution: Rect) -> PanelLayout {
    let x = MARGIN;
    let shares_x = attribution.x < x + WIDTH;
    let bottom = if shares_x {
        (attribution.y - 8.0).min(screen.y - MARGIN)
    } else {
        screen.y - MARGIN
    };
    let inner = WIDTH - 2.0 * PAD;
    let row = Rect::new(x + PAD, bottom - PAD - SEGMENTED_H, inner, SEGMENTED_H);
    let goal = Rect::new(row.x, row.y - 8.0 - GOAL_H, inner, GOAL_H);
    let status = Rect::new(row.x, goal.y - 4.0 - STATUS_H, inner, STATUS_H);
    let top = status.y - PAD;
    PanelLayout {
        card: Rect::new(x, top, WIDTH, bottom - top),
        status,
        goal,
        camera: Rect::new(row.x, row.y, CAMERA_W, row.h),
        path: Rect::new(row.right() - PATH_W, row.y, PATH_W, row.h),
    }
}

pub struct GamePanel {
    pub settings: Settings,
    /// The settings last read from or written to the settings file.
    saved: Settings,
    /// Where the panel was last laid out; `None` while hidden.
    layout: Option<PanelLayout>,
}

impl GamePanel {
    pub fn load() -> Self {
        let settings = std::fs::read_to_string(SETTINGS_PATH)
            .map(|text| parse_settings(&text))
            .unwrap_or_default();
        GamePanel {
            settings,
            saved: settings,
            layout: None,
        }
    }

    /// Over the panel as last laid out, so the map should ignore the mouse.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        self.layout.is_some_and(|l| l.card.contains(mouse))
    }

    /// The card as last laid out; `None` while hidden.
    #[cfg(debug_assertions)]
    pub fn card(&self) -> Option<Rect> {
        self.layout.map(|l| l.card)
    }

    /// A left press on a camera cell selects it; one on the "Path" hit area toggles the path.
    pub fn input(&mut self, press: Vec2) {
        let Some(l) = self.layout else {
            return;
        };
        if l.path.contains(press) {
            self.settings.show_path = !self.settings.show_path;
        }
        if let Some(i) = cell_at(l.camera, press) {
            self.settings.camera = CAMERAS[i];
        }
    }

    /// Lays the panel out (or hides it unless `shown`); returns its card.
    pub fn layout(&mut self, screen: Vec2, shown: bool, attribution: Rect) -> Option<Rect> {
        self.layout = shown.then(|| layout(screen, attribution));
        self.layout.map(|l| l.card)
    }

    /// Draws at the last layout (`mouse` for hover), then saves the settings if they changed.
    pub fn draw(&mut self, text: &PanelText, font: &LabelFont, mouse: Vec2) {
        if let Some(l) = self.layout {
            draw(l, text, self.settings, font, mouse);
        }
        if self.settings != self.saved {
            self.saved = self.settings;
            if let Err(error) = std::fs::write(SETTINGS_PATH, settings_json(self.settings)) {
                eprintln!("could not save {SETTINGS_PATH}: {error}");
            }
        }
    }
}

/// The camera cell under `at`, if any.
fn cell_at(track: Rect, at: Vec2) -> Option<usize> {
    ui::segment_rects(track, CAMERAS.len())
        .iter()
        .position(|cell| cell.contains(at))
}

fn draw(l: PanelLayout, t: &PanelText, settings: Settings, font: &LabelFont, mouse: Vec2) {
    ui::card(l.card);
    let x = l.goal.x;
    // One baseline for the whole row, so the heading lines up with the distance.
    let status_line = ui::baseline(l.status.center().y, BODY);
    ui::heading(font, t.heading, x, status_line);
    let status = |s: &str, right: f32, weight, rgb| {
        ui::text_right(font, s, right, status_line, BODY, weight, hex(rgb));
    };
    let right = l.status.right();
    match (&t.goal, &t.route) {
        (_, Some((distance, time))) => {
            status(time, right, Weight::Regular, style::TEXT_SUBTLE);
            let time_w = font.measure(time, BODY, Weight::Regular);
            status(distance, right - time_w, Weight::SemiBold, style::TEXT);
        }
        (Some(_), None) => status("Finding route…", right, Weight::Regular, style::TEXT_MUTED),
        (None, None) => {}
    }

    let goal_y = l.goal.center().y;
    if let Some(goal) = &t.goal {
        let measure = |s: &str| font.measure(s, TITLE, Weight::SemiBold);
        ui::text(
            font,
            &ui::ellipsize(goal, l.goal.w, &measure),
            x,
            ui::baseline(goal_y, TITLE),
            TITLE,
            Weight::SemiBold,
            hex(style::TEXT),
        );
    } else {
        ui::text(
            font,
            "No goal",
            x,
            ui::baseline(goal_y, BODY),
            BODY,
            Weight::Regular,
            hex(style::TEXT_MUTED),
        );
    }

    ui::segmented(
        font,
        l.camera,
        &["Follow", "Free"],
        settings.camera as usize,
        cell_at(l.camera, mouse),
    );

    let r = l.path;
    let track = Rect::new(
        r.right() - ui::SWITCH_W,
        r.y + (r.h - ui::SWITCH_H) / 2.0,
        ui::SWITCH_W,
        ui::SWITCH_H,
    );
    let line = ui::baseline(r.y + r.h / 2.0, BODY);
    ui::text_right(
        font,
        "Path",
        track.x - 8.0,
        line,
        BODY,
        Weight::Regular,
        hex(style::TEXT),
    );
    ui::switch(track, settings.show_path);

    // Above the card, so it never covers the goal name.
    if l.camera.contains(mouse) {
        let at = vec2(l.camera.center().x, l.card.y - 48.0);
        ui::tooltip(font, at, "Camera");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, tests::fake_measure};
    use osm_walker::cell::{Cell, RoadClass, Way, node_id};
    use osm_walker::graph::{StreetGraph, distance_m, node_world};
    use osm_walker::pathfind::CellState;

    fn settings(show_path: bool, camera: Camera) -> Settings {
        Settings { show_path, camera }
    }

    #[test]
    fn settings_round_trip_with_both_keys() {
        for show_path in [true, false] {
            for camera in CAMERAS {
                let s = settings(show_path, camera);
                assert_eq!(parse_settings(&settings_json(s)), s);
            }
        }
        assert_eq!(
            settings_json(settings(false, Camera::Free)),
            "{\n  \"camera\": \"free\",\n  \"show_path\": false\n}\n"
        );
        assert_eq!(
            settings_json(Settings::default()),
            "{\n  \"camera\": \"follow\",\n  \"show_path\": true\n}\n"
        );
    }

    #[test]
    fn each_settings_key_falls_back_on_its_own() {
        let default = Settings::default();
        assert_eq!(default, settings(true, Camera::Follow));
        for bad in ["", "{", "[]", "null", "{}", r#"{"other":false}"#] {
            assert_eq!(parse_settings(bad), default, "{bad}");
        }
        // The old file, with only `show_path`.
        assert_eq!(
            parse_settings(r#"{"show_path":false}"#),
            settings(false, Camera::Follow)
        );
        // A bad key keeps the good one.
        assert_eq!(
            parse_settings(r#"{"camera":"free","show_path":0}"#),
            settings(true, Camera::Free)
        );
        for camera in [r#""Free""#, r#""orbit""#, "1", "null", "true"] {
            let text = format!(r#"{{"camera":{camera},"show_path":false}}"#);
            assert_eq!(
                parse_settings(&text),
                settings(false, Camera::Follow),
                "{text}"
            );
        }
    }

    #[test]
    fn layout_at_800x600_is_pinned() {
        let screen = vec2(800.0, 600.0);
        let c = corners(screen, &fake_measure);
        let l = layout(screen, c.attribution);
        assert_eq!(l.card, Rect::new(12.0, 480.0, 248.0, 108.0));
        assert_eq!(l.status, Rect::new(24.0, 492.0, 224.0, 16.0));
        assert_eq!(l.goal, Rect::new(24.0, 512.0, 224.0, 24.0));
        assert_eq!(l.camera, Rect::new(24.0, 544.0, 128.0, 32.0));
        assert_eq!(l.path, Rect::new(160.0, 544.0, 88.0, 32.0));
        assert_eq!(
            ui::segment_rects(l.camera, 2),
            [
                Rect::new(27.0, 547.0, 61.0, 26.0),
                Rect::new(88.0, 547.0, 61.0, 26.0)
            ]
        );
        assert!(l.camera.right() + 8.0 <= l.path.x);
        // The live click test's landmarks.
        assert!(l.path.contains(vec2(220.0, 560.0)));
        assert_eq!(cell_at(l.camera, vec2(118.0, 560.0)), Some(1));
        assert_eq!(cell_at(l.camera, vec2(57.0, 560.0)), Some(0));
        assert!(l.goal.contains(vec2(40.0, 524.0)));
        // At 480x360 it shares columns with the attribution and sits 8 above it.
        let screen = vec2(480.0, 360.0);
        let small = layout(screen, corners(screen, &fake_measure).attribution);
        assert_eq!(small.card, Rect::new(12.0, 226.0, 248.0, 108.0));
    }

    #[test]
    fn panel_and_corners_stay_on_screen_and_apart() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let c = corners(screen, &fake_measure);
            let l = layout(screen, c.attribution);
            let rects = [c.fps, c.debug, c.attribution, l.card];
            for (i, a) in rects.iter().enumerate() {
                assert!(
                    a.x >= 0.0 && a.y >= 0.0 && a.right() <= screen.x && a.bottom() <= screen.y,
                    "{a:?}"
                );
                for b in &rects[i + 1..] {
                    assert!(!a.overlaps(b), "{a:?} {b:?} at {screen}");
                }
            }
            assert!(l.camera.h >= 24.0 && l.path.h >= 24.0);
            assert!(l.camera.right() + 8.0 <= l.path.x);
            for part in [l.status, l.goal, l.camera, l.path] {
                assert!(l.card.contains(part.point()) && part.right() <= l.card.right() - PAD);
                assert!(part.x >= l.card.x + PAD && part.bottom() <= l.card.bottom() - PAD);
                assert!(part.right() <= screen.x && part.bottom() <= screen.y);
            }
            // The rows stay 4 px or more apart.
            assert!(l.status.bottom() + 4.0 <= l.goal.y);
            assert!(l.goal.bottom() + 4.0 <= l.camera.y);
        }
    }

    #[test]
    fn a_press_changes_only_its_own_setting() {
        let (path, free, follow, goal) = (
            vec2(220.0, 560.0),
            vec2(118.0, 560.0),
            vec2(57.0, 560.0),
            vec2(40.0, 524.0),
        );
        let mut panel = GamePanel {
            settings: Settings::default(),
            saved: Settings::default(),
            layout: None,
        };
        // Hidden: nothing to press.
        for at in [path, free, follow, goal] {
            panel.input(at);
            assert_eq!(panel.settings, Settings::default());
        }
        let screen = vec2(800.0, 600.0);
        let attribution = corners(screen, &fake_measure).attribution;
        panel.layout(screen, true, attribution);
        let mut press = |at, want| {
            panel.input(at);
            assert_eq!(panel.settings, want, "{at}");
        };
        press(free, settings(true, Camera::Free));
        // Selecting the selected cell keeps it.
        press(free, settings(true, Camera::Free));
        press(path, settings(false, Camera::Free));
        press(follow, settings(false, Camera::Follow));
        press(path, settings(true, Camera::Follow));
        // The goal row, the gap between the controls and the track's inset do nothing.
        for at in [goal, vec2(156.0, 560.0), vec2(25.0, 560.0)] {
            press(at, settings(true, Camera::Follow));
        }
        // The input never saves; only `draw` does.
        assert_eq!(panel.saved, Settings::default());
        assert!(panel.is_mouse_over(goal) && !panel.is_mouse_over(vec2(40.0, 472.0)));
        panel.layout(screen, false, attribution);
        assert!(!panel.is_mouse_over(goal));
    }

    #[test]
    fn text_with_no_goal_while_searching_and_walking() {
        let tile = osm_walker::TileId {
            z: 14,
            x: 9253,
            y: 6039,
        };
        let at = |x: i64, y: i64| node_id(tile.x as i64 * 4096 + x, tile.y as i64 * 4096 + y);
        let (a, b, c) = (at(100, 100), at(4000, 100), at(4000, 2000));
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            places: Vec::new(),
            tile,
            ways: vec![
                Way {
                    name: "бул. Витоша".to_string(),
                    level: 0,
                    class: RoadClass::Major,
                    nodes: vec![a, b],
                },
                Way {
                    name: String::new(),
                    level: 0,
                    class: RoadClass::Minor,
                    nodes: vec![b, c],
                },
            ],
        });
        let state = |_| CellState::InGraph;
        let mut walker = Walker::new(a);
        let mut want = PanelText {
            heading: "Goal",
            goal: None,
            route: None,
        };
        assert_eq!(text(&walker), want);

        walker.update(&graph, state, 0.0, |_, _| Some(b));
        want.goal = Some("бул. Витоша".to_string());
        assert_eq!(text(&walker), want);

        walker.update(&graph, state, 0.0, |_, _| None);
        let m = distance_m(node_world(a), node_world(b));
        assert!((1500.0..2100.0).contains(&m), "{m}");
        want.route = Some((distance_text(m), " · 3 min".to_string()));
        assert_eq!(text(&walker), want);

        // The heading says how the name relates to the goal; the name stays bare.
        for (kind, heading) in [
            (GoalKind::At, "Goal"),
            (GoalKind::Near, "Goal near"),
            (GoalKind::In, "Goal in"),
        ] {
            walker.goal_name.as_mut().unwrap().kind = kind;
            want.heading = heading;
            assert_eq!(text(&walker), want);
        }

        // A goal with no street name within 100 m shows its coordinates.
        let mut walker = Walker::new(b);
        walker.update(&graph, state, 0.0, |_, _| Some(c));
        let PanelText { heading, goal, .. } = text(&walker);
        let goal = goal.unwrap();
        assert_eq!(heading, "Goal");
        assert!(
            goal.contains(", ")
                && goal
                    .split(", ")
                    .all(|n| n.split('.').nth(1).map(str::len) == Some(5)),
            "{goal}"
        );
    }
}
