//! The game panel, two cards shown once the player has spawned: the goal card, one row right of the
//! score pill (ring, "near" or "in", the goal's name, the route's distance and time left), and the
//! controls card bottom left, always the same size (the Follow | Free camera control and the "Path"
//! switch). Drawn by hand with the label font (Cyrillic street names). The settings are saved to
//! `settings.json` in the working directory whenever they change.

use macroquad::prelude::*;
use osm_walker::style::{self, hex};
use osm_walker::walker::{GoalKind, Walker, distance_text, time_text};
use serde_json::Value;

use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, BODY, Look, MARGIN, Measure, PAD, PILL_H, SEGMENTED_H, TITLE};

const SETTINGS_PATH: &str = "settings.json";
const WIDTH: f32 = 248.0;
/// The camera control's track and the "Path" switch's hit area, on the controls card.
const CAMERA_W: f32 = 128.0;
const PATH_W: f32 = 88.0;
const CAMERAS: [Camera; 2] = [Camera::Follow, Camera::Free];

/// From the goal card's left edge to its text: the ring and the gaps around it.
const GOAL_TEXT_X: f32 = 32.0;
/// With less room than this beside the money, the goal card drops to a second row.
const GOAL_MIN_W: f32 = 272.0;
/// With less room than this on the second row, there is no goal card.
const GOAL_HIDE_W: f32 = 100.0;
/// A name cut shorter than this pushes the distance and time out.
const NAME_MIN_W: f32 = 64.0;
const NO_GOAL: &str = "No goal";
const FINDING: &str = "Finding route…";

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
    format!("{json:#}\n")
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelText {
    /// How the goal's name relates to it: "near", "in", or empty when it is the goal's own.
    pub word: &'static str,
    /// The goal's street, place or lat/lon; `None` with no goal.
    pub goal: Option<String>,
    /// The distance and time left; `None` while searching (or with no goal).
    pub route: Option<(String, String)>,
}

pub fn text(walker: &Walker) -> PanelText {
    let goal = walker.goal_name.as_ref();
    PanelText {
        word: match goal.map(|g| g.kind) {
            None | Some(GoalKind::At) => "",
            Some(GoalKind::Near) => "near",
            Some(GoalKind::In) => "in",
        },
        goal: goal.map(|g| g.name.clone()),
        route: walker
            .remaining_m()
            .map(|m| (distance_text(m), format!(" · {}", time_text(m)))),
    }
}

/// The goal card and what fits in it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GoalLayout {
    card: Rect,
    /// The width the goal's name is cut to.
    name_w: f32,
    /// Whether the distance and time (or "Finding route…") show.
    figures: bool,
}

/// How far the word before the name pushes it right.
fn word_width(word: &str, measure: Measure) -> f32 {
    if word.is_empty() {
        0.0
    } else {
        measure(word, BODY, Weight::Regular) + 8.0
    }
}

/// The goal card, right of `money` or, without room there, under it. It ends 8 before `top_right`
/// (the Debug pill or window) when they share rows, else `MARGIN` from the window's edge. Its width
/// changes only with the goal, not while he walks or searches. `None` when nothing useful fits.
fn goal_layout(
    screen: Vec2,
    money: Rect,
    top_right: Option<Rect>,
    t: &PanelText,
    measure: Measure,
) -> Option<GoalLayout> {
    let room_at = |x: f32, y: f32| {
        let beside = top_right.filter(|r| r.bottom() + 8.0 > y);
        beside.map_or(screen.x - MARGIN, |r| r.x - 8.0) - x
    };
    let (mut x, mut y) = (money.right() + 8.0, money.y);
    let mut room = room_at(x, y);
    if room < GOAL_MIN_W {
        (x, y) = (money.x, money.bottom() + 8.0);
        room = room_at(x, y);
        if room < GOAL_HIDE_W {
            return None;
        }
    }

    let regular = |s: &str| measure(s, BODY, Weight::Regular);
    let Some(name) = &t.goal else {
        let w = (regular(NO_GOAL) + 2.0 * PAD).ceil();
        return Some(GoalLayout {
            card: Rect::new(x, y, w, PILL_H),
            name_w: 0.0,
            figures: false,
        });
    };
    let figures_w =
        |distance: &str, time: &str| measure(distance, BODY, Weight::SemiBold) + regular(time);
    let actual = match &t.route {
        Some((distance, time)) => figures_w(distance, time),
        None => regular(FINDING),
    };
    let slot = PAD + figures_w("00.00 km", " · 00 min").max(actual).ceil();
    let full = measure(name, TITLE, Weight::SemiBold);
    let around = GOAL_TEXT_X + word_width(t.word, measure) + PAD;
    let figures = room - around - slot >= full.min(NAME_MIN_W);
    let around = if figures { around + slot } else { around };
    let name_w = full.min(room - around);
    Some(GoalLayout {
        card: Rect::new(x, y, (around + name_w).ceil().min(room), PILL_H),
        name_w,
        figures,
    })
}

/// Where the controls card's parts go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelLayout {
    pub card: Rect,
    /// The Follow | Free track, left.
    pub camera: Rect,
    /// The "Path" switch's hit area (label and switch), right.
    pub path: Rect,
}

/// The controls card bottom left, 12 in; when it shares columns with `attribution` (small windows)
/// its bottom sits 8 above it instead.
pub fn layout(screen: Vec2, attribution: Rect) -> PanelLayout {
    let x = MARGIN;
    let shares_x = attribution.x < x + WIDTH;
    let bottom = if shares_x {
        (attribution.y - 8.0).min(screen.y - MARGIN)
    } else {
        screen.y - MARGIN
    };
    let h = SEGMENTED_H + 2.0 * PAD;
    let card = Rect::new(x, bottom - h, WIDTH, h);
    let row = ui::inset(card, PAD);
    PanelLayout {
        card,
        camera: Rect::new(row.x, row.y, CAMERA_W, row.h),
        path: Rect::new(row.right() - PATH_W, row.y, PATH_W, row.h),
    }
}

pub struct GamePanel {
    pub settings: Settings,
    /// The settings last read from or written to the settings file.
    saved: Settings,
    /// Where the controls were last laid out; `None` while hidden.
    layout: Option<PanelLayout>,
    /// Where the goal card was last laid out; `None` while hidden or without room.
    goal: Option<GoalLayout>,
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
            goal: None,
        }
    }

    /// The goal and controls cards as last laid out.
    pub fn cards(&self) -> impl Iterator<Item = Rect> {
        let controls = self.layout.map(|l| l.card);
        self.goal.map(|g| g.card).into_iter().chain(controls)
    }

    /// Over either card, so the map should ignore the mouse.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        self.cards().any(|card| card.contains(mouse))
    }

    /// The controls card as last laid out; `None` while hidden.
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

    /// Lays both cards out, or hides them without a `player`: the score pill and his text.
    pub fn layout(
        &mut self,
        screen: Vec2,
        player: Option<(Rect, &PanelText)>,
        top_right: Option<Rect>,
        attribution: Rect,
        measure: Measure,
    ) {
        self.layout = player.map(|_| layout(screen, attribution));
        self.goal = player.and_then(|(money, t)| goal_layout(screen, money, top_right, t, measure));
    }

    /// Draws at the last layout (`mouse` for hover), then saves the settings if they changed.
    pub fn draw(&mut self, text: &PanelText, font: &LabelFont, mouse: Vec2) {
        if let Some(g) = self.goal {
            draw_goal_card(g, text, font);
        }
        if let Some(l) = self.layout {
            draw_controls(l, self.settings, font, mouse);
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

fn draw_goal_card(g: GoalLayout, t: &PanelText, font: &LabelFont) {
    ui::pill(g.card);
    let cy = g.card.center().y;
    // One baseline for both text sizes.
    let line = ui::baseline(cy, TITLE);
    let Some(name) = &t.goal else {
        let look = ui::body(style::TEXT_MUTED);
        ui::text_on(font, NO_GOAL, g.card.x + PAD, line, look);
        return;
    };
    // The goal's mark on the map.
    let ring_x = g.card.x + 18.0;
    draw_circle(ring_x, cy, 6.0, hex(style::TEXT));
    draw_circle(ring_x, cy, 2.5, hex(style::SURFACE));

    let x = g.card.x + GOAL_TEXT_X;
    ui::text_on(font, t.word, x, line, ui::body(style::TEXT_SUBTLE));
    let name_x = x + word_width(t.word, &font.measurer());
    let measure = |s: &str| font.measure(s, TITLE, Weight::SemiBold);
    let name = ui::ellipsize(name, g.name_w, &measure);
    let look = Look(TITLE, Weight::SemiBold, hex(style::TEXT));
    ui::text_on(font, &name, name_x, line, look);

    if !g.figures {
        return;
    }
    // Draws `s` ending at `right`; returns where it starts.
    let figure = |s: &str, right: f32, look: Look| {
        let x = right - font.measure(s, look.0, look.1);
        ui::text_on(font, s, x, line, look);
        x
    };
    let right = g.card.right() - PAD;
    if let Some((distance, time)) = &t.route {
        let time_x = figure(time, right, ui::body(style::TEXT_SUBTLE));
        figure(distance, time_x, ui::strong(style::TEXT));
    } else {
        figure(FINDING, right, ui::body(style::TEXT_MUTED));
    }
}

fn draw_controls(l: PanelLayout, settings: Settings, font: &LabelFont, mouse: Vec2) {
    ui::card(l.card);
    let (selected, hovered) = (settings.camera as usize, cell_at(l.camera, mouse));
    ui::segmented(font, l.camera, &["Follow", "Free"], selected, hovered);

    let track = ui::switch_track(l.path);
    let path_y = l.path.y + l.path.h / 2.0;
    ui::text_right(font, "Path", track.x - 8.0, path_y, ui::body(style::TEXT));
    ui::switch(track, settings.show_path);

    // Above the card, so it never covers the controls.
    if l.camera.contains(mouse) {
        let at = vec2(l.camera.center().x, l.card.y - 48.0);
        ui::tooltip(font, at, "Camera");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, score_pill, tests::noto_measure};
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

    const WIDE: Vec2 = vec2(800.0, 600.0);
    const SMALL: Vec2 = vec2(480.0, 360.0);
    const FPS: Option<&str> = Some("60 fps · z15.00");

    fn strip(screen: Vec2) -> Rect {
        corners(screen, &noto_measure, FPS).attribution
    }

    /// The Debug pill or, when `open`, the debug window at its full height.
    #[cfg(debug_assertions)]
    fn debug_rect(screen: Vec2, open: bool) -> Rect {
        let c = corners(screen, &noto_measure, FPS);
        let chrome = crate::debug_ui::Chrome {
            pill: c.debug,
            panel: Some(layout(screen, c.attribution).card),
            attribution: c.attribution,
        };
        if open {
            crate::debug_ui::window_rect(screen, f32::MAX, &chrome)
        } else {
            c.debug
        }
    }

    fn walking(word: &'static str, name: &str, distance: &str, time: &str) -> PanelText {
        PanelText {
            word,
            goal: Some(name.to_string()),
            route: Some((distance.to_string(), time.to_string())),
        }
    }

    const LONG: &str = "бул. Княгиня Мария Луиза и още нещо";

    fn goal_at(screen: Vec2, top_right: Option<Rect>, money: u64, t: &PanelText) -> GoalLayout {
        let money = score_pill(&noto_measure, money);
        goal_layout(screen, money, top_right, t, &noto_measure).expect("a goal card")
    }

    #[test]
    fn goal_card_keeps_its_width_for_one_goal() {
        let name = "Георги С. Раковски";
        let want = goal_at(WIDE, None, 0, &walking("", name, "1.07 km", " · 2 min"));
        assert_eq!(want.card.point(), vec2(88.0, 12.0));
        assert_eq!(want.card.h, 32.0);
        let name_w = noto_measure(name, TITLE, Weight::SemiBold);
        assert_eq!(want.name_w, name_w);
        for (distance, time) in [("9 m", " · <1 min"), ("88.88 km", " · 59 min")] {
            let t = walking("", name, distance, time);
            assert_eq!(goal_at(WIDE, None, 0, &t), want, "{distance}");
        }
        let searching = PanelText {
            route: None,
            ..walking("", name, "", "")
        };
        assert_eq!(goal_at(WIDE, None, 0, &searching), want);

        // The word before the name and its 8 px gap widen it.
        let near = goal_at(WIDE, None, 0, &walking("near", name, "9 m", " · <1 min"));
        let word = noto_measure("near", BODY, Weight::Regular) + 8.0;
        assert!((near.card.w - want.card.w - word).abs() <= 1.0);
        // More money only shifts it.
        let rich = goal_at(WIDE, None, 12345, &walking("", name, "9 m", " · <1 min"));
        assert_eq!((rich.card.x, rich.card.w), (107.0, want.card.w));
        // Longer figures than the slot widen it instead of running into the name.
        let far = walking("", name, "1234.56 km", " · 2058 min");
        assert!(goal_at(WIDE, None, 0, &far).card.w > want.card.w);

        let none = PanelText {
            word: "",
            goal: None,
            route: None,
        };
        let none = goal_at(WIDE, None, 0, &none).card;
        let text_w = noto_measure(NO_GOAL, BODY, Weight::Regular);
        assert_eq!(none.w, (24.0 + text_w).ceil());
    }

    #[test]
    fn goal_card_gives_way_in_order() {
        let t = walking("near", LONG, "1.07 km", " · 2 min");
        let full = noto_measure(LONG, TITLE, Weight::SemiBold);
        // The Debug pill's right end is fixed; the rows under y 44 are free.
        let pill = |x: f32| Some(Rect::new(x, 12.0, 83.0, 32.0));
        let at = |right: Option<Rect>| goal_at(WIDE, right, 0, &t);

        // The name is cut, and the card ends 8 before the pill.
        let cut = at(pill(500.0));
        assert_eq!((cut.card.y, cut.card.right()), (12.0, 492.0));
        assert!(cut.figures && cut.name_w < full);
        // 272 px beside the money are enough, one less is not; the length of the name is no matter.
        assert_eq!(at(pill(368.0)).card, Rect::new(88.0, 12.0, 272.0, 32.0));
        assert_eq!(at(pill(367.0)).card.point(), vec2(12.0, 52.0));
        let short = walking("", "ул. А", "9 m", " · <1 min");
        assert_eq!(goal_at(WIDE, pill(367.0), 0, &short).card.y, 52.0);

        // Beside a tall debug window the second row is narrow too: the figures go first.
        let window = |x: f32| Some(Rect::new(x, 12.0, 300.0, 300.0));
        let narrow = at(window(168.0));
        assert_eq!(narrow.card, Rect::new(12.0, 52.0, 148.0, 32.0));
        assert!(!narrow.figures && narrow.name_w > 0.0);
        // A short name needs less room to keep them.
        let room = goal_at(WIDE, window(240.0), 0, &short);
        assert!(room.figures && !at(window(240.0)).figures);

        // Under 100 px there is no card.
        assert_eq!(at(window(120.0)).card.w, 100.0);
        let money = score_pill(&noto_measure, 0);
        let gone = goal_layout(WIDE, money, window(119.0), &t, &noto_measure);
        assert_eq!(gone, None);
    }

    #[test]
    fn layout_at_800x600_is_pinned() {
        let screen = WIDE;
        let l = layout(screen, strip(screen));
        assert_eq!(l.card, Rect::new(12.0, 532.0, 248.0, 56.0));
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
        // At 480x360 it shares columns with the attribution and sits 8 above it.
        let small = layout(SMALL, strip(SMALL));
        assert_eq!(small.card, Rect::new(12.0, 278.0, 248.0, 56.0));
    }

    #[cfg(debug_assertions)]
    #[test]
    fn all_chrome_stays_on_screen_and_apart() {
        let t = walking("near", LONG, "1.07 km", " · 2 min");
        for (screen, open, money) in [WIDE, SMALL].into_iter().flat_map(|screen| {
            [(false, 0), (false, 12345), (true, 0), (true, 12345)].map(|(o, m)| (screen, o, m))
        }) {
            let debug = debug_rect(screen, open);
            let l = layout(screen, strip(screen));
            let goal = goal_at(screen, Some(debug), money, &t).card;
            let money = score_pill(&noto_measure, money);
            let rects = [money, goal, debug, strip(screen), l.card];
            for (i, a) in rects.iter().enumerate() {
                assert!(
                    a.x >= 0.0 && a.y >= 0.0 && a.right() <= screen.x && a.bottom() <= screen.y,
                    "{a:?}"
                );
                for b in &rects[i + 1..] {
                    assert!(
                        !ui::inset(*a, -7.9).overlaps(b),
                        "{a:?} {b:?} at {screen}, open {open}"
                    );
                }
            }
            for part in [l.camera, l.path] {
                assert!(l.card.contains(part.point()) && part.right() <= l.card.right() - PAD);
                assert!(part.x >= l.card.x + PAD && part.bottom() <= l.card.bottom() - PAD);
            }
        }
    }

    #[test]
    fn a_press_changes_only_its_own_setting() {
        let (path, free, follow, goal) = (
            vec2(220.0, 560.0),
            vec2(118.0, 560.0),
            vec2(57.0, 560.0),
            vec2(150.0, 28.0),
        );
        let mut panel = GamePanel {
            settings: Settings::default(),
            saved: Settings::default(),
            layout: None,
            goal: None,
        };
        // Hidden: nothing to press.
        for at in [path, free, follow, goal] {
            panel.input(at);
            assert_eq!(panel.settings, Settings::default());
        }
        let t = walking("", "бул. Витоша", "1.07 km", " · 2 min");
        let player = Some((score_pill(&noto_measure, 0), &t));
        panel.layout(WIDE, player, None, strip(WIDE), &noto_measure);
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
        // The goal card, the gap between the controls and the track's inset do nothing.
        for at in [goal, vec2(156.0, 560.0), vec2(25.0, 560.0)] {
            press(at, settings(true, Camera::Follow));
        }
        // The input never saves; only `draw` does.
        assert_eq!(panel.saved, Settings::default());
        assert!(panel.is_mouse_over(goal) && panel.is_mouse_over(path));
        assert!(!panel.is_mouse_over(vec2(40.0, 524.0)));
        panel.layout(WIDE, None, None, strip(WIDE), &noto_measure);
        assert!(!panel.is_mouse_over(goal) && !panel.is_mouse_over(path));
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
            word: "",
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

        // The word says how the name relates to the goal; the name stays bare.
        for (kind, word) in [
            (GoalKind::At, ""),
            (GoalKind::Near, "near"),
            (GoalKind::In, "in"),
        ] {
            walker.goal_name.as_mut().unwrap().kind = kind;
            want.word = word;
            assert_eq!(text(&walker), want);
        }

        // A goal with no street name within 100 m shows its coordinates.
        let mut walker = Walker::new(b);
        walker.update(&graph, state, 0.0, |_, _| Some(c));
        let PanelText { word, goal, .. } = text(&walker);
        let goal = goal.unwrap();
        assert_eq!(word, "");
        assert!(
            goal.contains(", ")
                && goal
                    .split(", ")
                    .all(|n| n.split('.').nth(1).map(str::len) == Some(5)),
            "{goal}"
        );
    }
}
