//! The game panel, a card bottom left: "WALKING TO" with the walker's goal, how far it is by route
//! and in a straight line, and a "Show path" switch. Drawn by hand with the label font (Cyrillic
//! street names). The switch is saved to `settings.json` in the working directory whenever it changes.

use macroquad::prelude::*;
use osm_walker::graph::{StreetGraph, distance_m, node_world};
use osm_walker::style::{self, hex};
use osm_walker::walker::{Walker, distance_text, goal_text};
use serde_json::Value;

use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, BODY, CAPTION, CONTROL_H, MARGIN, Measure, PAD, TITLE};

const SETTINGS_PATH: &str = "settings.json";
const SHOW_PATH: &str = "Show path";
const WIDTH: f32 = 248.0;
const HEADING_H: f32 = 14.0;
const GOAL_H: f32 = 24.0;
/// A Title value over its caption.
const VALUES_H: f32 = 36.0;
/// Between the route and straight values.
const VALUES_GAP: f32 = 20.0;

/// "Show path" from the settings file's text; on when missing or unreadable.
pub fn parse_settings(text: &str) -> bool {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|json| json["show_path"].as_bool())
        .unwrap_or(true)
}

pub fn settings_json(show_path: bool) -> String {
    serde_json::to_string_pretty(&serde_json::json!({ "show_path": show_path }))
        .expect("plain JSON")
        + "\n"
}

/// What the panel says; `None` goal fields mean the walker has no goal.
#[derive(Clone, Debug, PartialEq)]
pub struct PanelText {
    /// The goal's street name or lat/lon; empty with no goal.
    pub goal: String,
    /// The route length; `None` while searching (or with no goal).
    pub route: Option<String>,
    /// The straight-line distance; empty with no goal.
    pub straight: String,
}

impl PanelText {
    pub fn has_goal(&self) -> bool {
        !self.goal.is_empty()
    }
}

pub fn text(walker: &Walker, graph: &StreetGraph) -> PanelText {
    let Some(goal) = walker.goal else {
        return PanelText {
            goal: String::new(),
            route: None,
            straight: String::new(),
        };
    };
    PanelText {
        goal: goal_text(graph, goal),
        route: walker.remaining_m().map(distance_text),
        straight: distance_text(distance_m(walker.position(), node_world(goal))),
    }
}

/// Where the panel's parts go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PanelLayout {
    pub card: Rect,
    /// The goal row (name or "No goal").
    pub goal: Rect,
    /// The route and straight values; empty with no goal.
    pub values: Rect,
    /// The "Show path" row, the whole of it a hit target.
    pub switch_row: Rect,
}

/// The panel bottom left, 12 in; when it shares columns with `attribution` (small windows) its
/// bottom sits 8 above it instead.
pub fn layout(screen: Vec2, has_goal: bool, attribution: Rect) -> PanelLayout {
    let x = MARGIN;
    let shares_x = attribution.x < x + WIDTH;
    let bottom = if shares_x {
        (attribution.y - 8.0).min(screen.y - MARGIN)
    } else {
        screen.y - MARGIN
    };
    let inner = WIDTH - 2.0 * PAD;
    let switch_row = Rect::new(x + PAD, bottom - PAD - CONTROL_H, inner, CONTROL_H);
    // Divider 8 above the switch row, then the values 8 above it.
    let mut y = switch_row.y - 8.0 - 1.0 - 8.0;
    let values = if has_goal {
        y -= VALUES_H;
        let values = Rect::new(x + PAD, y, inner, VALUES_H);
        y -= 8.0;
        values
    } else {
        Rect::default()
    };
    y -= GOAL_H;
    let goal = Rect::new(x + PAD, y, inner, GOAL_H);
    y -= 4.0 + HEADING_H + PAD;
    PanelLayout {
        card: Rect::new(x, y, WIDTH, bottom - y),
        goal,
        values,
        switch_row,
    }
}

pub struct GamePanel {
    pub show_path: bool,
    /// The value last read from or written to the settings file.
    saved: bool,
    /// Where the panel was last laid out; `None` while hidden.
    layout: Option<PanelLayout>,
}

impl GamePanel {
    pub fn load() -> Self {
        let show_path = std::fs::read_to_string(SETTINGS_PATH)
            .map(|text| parse_settings(&text))
            .unwrap_or(true);
        GamePanel {
            show_path,
            saved: show_path,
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

    /// A left press on the switch row toggles it.
    pub fn input(&mut self, press: Vec2) {
        if self.layout.is_some_and(|l| l.switch_row.contains(press)) {
            self.show_path = !self.show_path;
        }
    }

    /// Lays the panel out (or hides it with `None` text); returns its card.
    pub fn layout(
        &mut self,
        screen: Vec2,
        text: Option<&PanelText>,
        attribution: Rect,
    ) -> Option<Rect> {
        self.layout = text.map(|t| layout(screen, t.has_goal(), attribution));
        self.layout.map(|l| l.card)
    }

    /// Draws at the last layout, then saves the switch if it changed.
    pub fn draw(&mut self, text: &PanelText, font: &LabelFont) {
        if let Some(l) = self.layout {
            draw(l, text, self.show_path, font);
        }
        if self.show_path != self.saved {
            self.saved = self.show_path;
            if let Err(error) = std::fs::write(SETTINGS_PATH, settings_json(self.show_path)) {
                eprintln!("could not save {SETTINGS_PATH}: {error}");
            }
        }
    }
}

fn draw(l: PanelLayout, t: &PanelText, show_path: bool, font: &LabelFont) {
    ui::card(l.card);
    let x = l.goal.x;
    let measure: Measure = &|s, size, weight| font.measure(s, size, weight);
    ui::heading(
        font,
        "Walking to",
        x,
        ui::baseline(l.card.y + PAD + HEADING_H / 2.0, CAPTION),
    );

    let goal_line = ui::baseline(l.goal.y + l.goal.h / 2.0, TITLE);
    if t.has_goal() {
        let goal = ui::ellipsize(&t.goal, l.goal.w, &|s| measure(s, TITLE, Weight::SemiBold));
        ui::text(
            font,
            &goal,
            x,
            goal_line,
            TITLE,
            Weight::SemiBold,
            hex(style::TEXT),
        );

        let value_line = ui::baseline(l.values.y + 10.0, TITLE);
        let caption_line = ui::baseline(l.values.y + 29.0, CAPTION);
        let (route, route_w) = match &t.route {
            Some(route) => {
                ui::text(
                    font,
                    route,
                    x,
                    value_line,
                    TITLE,
                    Weight::Bold,
                    hex(style::TEXT),
                );
                (route.as_str(), measure(route, TITLE, Weight::Bold))
            }
            None => {
                let finding = "Finding route…";
                let line = ui::baseline(l.values.y + 10.0, BODY);
                ui::text(
                    font,
                    finding,
                    x,
                    line,
                    BODY,
                    Weight::SemiBold,
                    hex(style::TEXT_MUTED),
                );
                ("", measure(finding, BODY, Weight::SemiBold))
            }
        };
        let caption = |s: &str, at: f32| {
            ui::text(
                font,
                s,
                at,
                caption_line,
                CAPTION,
                Weight::Regular,
                hex(style::TEXT_SUBTLE),
            );
        };
        if !route.is_empty() {
            caption("route", x);
        }
        let straight_x = x + route_w.max(measure("route", CAPTION, Weight::Regular)) + VALUES_GAP;
        ui::text(
            font,
            &t.straight,
            straight_x,
            value_line,
            TITLE,
            Weight::Bold,
            hex(style::TEXT_MUTED),
        );
        caption("straight line", straight_x);
    } else {
        let line = ui::baseline(l.goal.y + l.goal.h / 2.0, BODY);
        ui::text(
            font,
            "No goal",
            x,
            line,
            BODY,
            Weight::Regular,
            hex(style::TEXT_MUTED),
        );
    }

    ui::divider(x, l.switch_row.y - 9.0, l.switch_row.w);
    let r = l.switch_row;
    let line = ui::baseline(r.y + r.h / 2.0, BODY);
    ui::text(
        font,
        SHOW_PATH,
        x,
        line,
        BODY,
        Weight::Regular,
        hex(style::TEXT),
    );
    let track = Rect::new(
        r.right() - ui::SWITCH_W,
        r.y + (r.h - ui::SWITCH_H) / 2.0,
        ui::SWITCH_W,
        ui::SWITCH_H,
    );
    ui::switch(track, show_path);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, tests::fake_measure};
    use osm_walker::cell::{Cell, RoadClass, Way, node_id};
    use osm_walker::pathfind::CellState;

    #[test]
    fn settings_round_trip_and_fall_back_to_on() {
        assert!(!parse_settings(&settings_json(false)));
        assert!(parse_settings(&settings_json(true)));
        assert_eq!(settings_json(false), "{\n  \"show_path\": false\n}\n");
        for bad in [
            "",
            "{",
            "[]",
            "null",
            r#"{"show_path":0}"#,
            r#"{"other":false}"#,
        ] {
            assert!(parse_settings(bad), "{bad}");
        }
    }

    #[test]
    fn layout_at_800x600_is_pinned() {
        let screen = vec2(800.0, 600.0);
        let c = corners(screen, &fake_measure);
        let l = layout(screen, true, c.attribution);
        assert_eq!(l.card, Rect::new(12.0, 433.0, 248.0, 155.0));
        assert_eq!(l.switch_row, Rect::new(24.0, 548.0, 224.0, 28.0));
        // The live click test's landmarks.
        assert!(l.switch_row.contains(vec2(130.0, 562.0)));
        assert!(l.goal.contains(vec2(40.0, 476.0)));
        // Without a goal the panel shrinks from the top; the switch stays put.
        let none = layout(screen, false, c.attribution);
        assert_eq!(none.switch_row, l.switch_row);
        assert!(none.card.y > l.card.y && none.values == Rect::default());
    }

    #[test]
    fn panel_and_corners_stay_on_screen_and_apart() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let c = corners(screen, &fake_measure);
            for has_goal in [true, false] {
                let l = layout(screen, has_goal, c.attribution);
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
                assert!(l.switch_row.h >= 24.0);
                for part in [l.goal, l.switch_row] {
                    assert!(l.card.contains(part.point()) && part.right() <= l.card.right() - PAD);
                }
                // The goal row and the values stay 4 px or more from the switch row.
                assert!(l.goal.bottom() + 4.0 <= l.switch_row.y);
            }
        }
    }

    #[test]
    fn a_press_on_the_switch_row_toggles_it() {
        let mut panel = GamePanel {
            show_path: true,
            saved: true,
            layout: None,
        };
        // Hidden: nothing to press.
        panel.input(vec2(130.0, 562.0));
        assert!(panel.show_path);
        let screen = vec2(800.0, 600.0);
        let attribution = corners(screen, &fake_measure).attribution;
        let text = PanelText {
            goal: "x".to_string(),
            route: None,
            straight: "1 m".to_string(),
        };
        panel.layout(screen, Some(&text), attribution);
        panel.input(vec2(130.0, 562.0));
        assert!(!panel.show_path);
        // The goal row does nothing.
        panel.input(vec2(40.0, 476.0));
        assert!(!panel.show_path);
        assert!(panel.is_mouse_over(vec2(40.0, 476.0)) && !panel.is_mouse_over(vec2(40.0, 420.0)));
        panel.layout(screen, None, attribution);
        assert!(!panel.is_mouse_over(vec2(40.0, 476.0)));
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
        let none = text(&walker, &graph);
        assert!(!none.has_goal() && none.route.is_none() && none.straight.is_empty());

        walker.update(&graph, state, 0.0, |_, _| Some(b));
        let straight = distance_text(distance_m(node_world(a), node_world(b)));
        assert!(straight.ends_with(" km"), "{straight}");
        let searching = text(&walker, &graph);
        assert_eq!(
            searching,
            PanelText {
                goal: "бул. Витоша".to_string(),
                route: None,
                straight: straight.clone(),
            }
        );

        walker.update(&graph, state, 0.0, |_, _| None);
        assert_eq!(text(&walker, &graph).route, Some(straight));

        // A goal on unnamed roads only shows its coordinates.
        let mut walker = Walker::new(b);
        walker.update(&graph, state, 0.0, |_, _| Some(c));
        let goal = text(&walker, &graph).goal;
        assert!(
            goal.contains(", ")
                && goal
                    .split(", ")
                    .all(|n| n.split('.').nth(1).map(str::len) == Some(5)),
            "{goal}"
        );
    }
}
