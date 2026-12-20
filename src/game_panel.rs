//! The game panel, bottom left just above the attribution: a "Show path" checkbox, the walker's
//! goal and how far it is. Drawn by hand with the label font (macroquad's ui has no Cyrillic).
//! The checkbox is saved to `settings.json` in the working directory whenever it changes.

use macroquad::prelude::*;
use osm_walker::graph::{StreetGraph, distance_m, node_world};
use osm_walker::walker::{Walker, distance_text, goal_text};
use serde_json::Value;

use crate::label_draw::{LabelFont, text_width};

const SETTINGS_PATH: &str = "settings.json";
const TEXT_SIZE: u16 = 13;
const PAD: f32 = 6.0;
const ROW: f32 = 18.0;
const BOX: f32 = 12.0;
const GAP: f32 = 4.0;
const SHOW_PATH: &str = "Show path";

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

/// The goal line and the distance line.
pub fn lines(walker: &Walker, graph: &StreetGraph) -> [String; 2] {
    let Some(goal) = walker.goal else {
        return ["Goal: none".to_string(), String::new()];
    };
    let straight = distance_text(distance_m(walker.position(), node_world(goal)));
    let route = walker
        .remaining_m()
        .map_or("Finding route…".to_string(), |m| {
            format!("Route {}", distance_text(m))
        });
    [
        format!("Goal: {}", goal_text(graph, goal)),
        format!("{route} · Straight {straight}"),
    ]
}

pub struct GamePanel {
    pub show_path: bool,
    /// The value last read from or written to the settings file.
    saved: bool,
    /// Where the panel was last laid out; empty while hidden.
    rect: Rect,
}

impl GamePanel {
    pub fn load() -> Self {
        let show_path = std::fs::read_to_string(SETTINGS_PATH)
            .map(|text| parse_settings(&text))
            .unwrap_or(true);
        GamePanel {
            show_path,
            saved: show_path,
            rect: Rect::default(),
        }
    }

    /// Over the panel as last laid out, so the map should ignore the mouse.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        // macroquad's `contains` counts the corner of an empty rect.
        self.rect.w > 0.0 && self.rect.contains(mouse)
    }

    /// A left press on the checkbox row toggles it.
    pub fn input(&mut self, press: Vec2) {
        let row = Rect::new(self.rect.x, self.rect.y, self.rect.w, PAD + ROW);
        if self.is_mouse_over(press) && row.contains(press) {
            self.show_path = !self.show_path;
        }
    }

    /// Sizes the panel for `lines` and puts it just above `attribution`; returns its rect.
    pub fn layout(&mut self, lines: &[String; 2], font: &LabelFont, attribution: Rect) -> Rect {
        let width = lines
            .iter()
            .map(|line| text_width(line, font, TEXT_SIZE))
            .fold(BOX + GAP + text_width(SHOW_PATH, font, TEXT_SIZE), f32::max)
            + 2.0 * PAD;
        let rows = 1 + lines.iter().filter(|line| !line.is_empty()).count();
        let height = rows as f32 * ROW + 2.0 * PAD;
        self.rect = Rect::new(0.0, attribution.y - height - GAP, width, height);
        self.rect
    }

    pub fn hide(&mut self) {
        self.rect = Rect::default();
    }

    /// Draws at the last layout, then saves the checkbox if it changed.
    pub fn draw(&mut self, lines: &[String; 2], font: &LabelFont) {
        let Rect { x, y, w, h } = self.rect;
        draw_rectangle(x, y, w, h, WHITE);
        draw_rectangle_lines(x, y, w, h, 1.0, LIGHTGRAY);

        let text = |s: &str, x: f32, baseline: f32| {
            let params = TextParams {
                font: Some(font.for_text(s)),
                font_size: TEXT_SIZE,
                color: DARKGRAY,
                ..Default::default()
            };
            draw_text_ex(s, x, baseline, params);
        };
        let (bx, by) = (x + PAD, y + PAD + (ROW - BOX) / 2.0);
        draw_rectangle(bx, by, BOX, BOX, WHITE);
        draw_rectangle_lines(bx, by, BOX, BOX, 1.0, GRAY);
        if self.show_path {
            draw_line(bx + 2.5, by + 6.0, bx + 5.0, by + 9.0, 2.0, BLACK);
            draw_line(bx + 5.0, by + 9.0, bx + 10.0, by + 3.0, 2.0, BLACK);
        }
        let baseline = |row: usize| y + PAD + row as f32 * ROW + 13.0;
        text(SHOW_PATH, bx + BOX + GAP, baseline(0));
        for (i, line) in lines.iter().filter(|l| !l.is_empty()).enumerate() {
            text(line, x + PAD, baseline(i + 1));
        }

        if self.show_path != self.saved {
            self.saved = self.show_path;
            if let Err(error) = std::fs::write(SETTINGS_PATH, settings_json(self.show_path)) {
                eprintln!("could not save {SETTINGS_PATH}: {error}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn a_press_on_the_checkbox_row_toggles_it() {
        let mut panel = GamePanel {
            show_path: true,
            saved: true,
            rect: Rect::default(),
        };
        // Hidden: nothing to press.
        panel.input(vec2(0.0, 0.0));
        assert!(panel.show_path);
        panel.rect = Rect::new(0.0, 500.0, 200.0, 2.0 * PAD + 3.0 * ROW);
        panel.input(vec2(20.0, 510.0));
        assert!(!panel.show_path);
        // The text rows below do nothing.
        panel.input(vec2(20.0, 540.0));
        assert!(!panel.show_path);
        assert!(panel.is_mouse_over(vec2(20.0, 540.0)) && !panel.is_mouse_over(vec2(20.0, 499.0)));
    }

    #[test]
    fn lines_while_searching_and_walking() {
        let tile = osm_walker::TileId {
            z: 14,
            x: 9253,
            y: 6039,
        };
        let at = |x: i64| node_id(tile.x as i64 * 4096 + x, tile.y as i64 * 4096 + 100);
        let (a, b) = (at(100), at(4000));
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            tile,
            ways: vec![Way {
                name: "бул. Витоша".to_string(),
                level: 0,
                class: RoadClass::Major,
                nodes: vec![a, b],
            }],
        });
        let state = |_| CellState::InGraph;
        let mut walker = Walker::new(a);
        assert_eq!(lines(&walker, &graph), ["Goal: none", ""]);

        walker.update(&graph, state, 0.0, |_, _| Some(b));
        let straight = distance_text(distance_m(node_world(a), node_world(b)));
        assert!(straight.ends_with(" km"), "{straight}");
        assert_eq!(
            lines(&walker, &graph),
            [
                "Goal: бул. Витоша".to_string(),
                format!("Finding route… · Straight {straight}")
            ]
        );

        walker.update(&graph, state, 0.0, |_, _| None);
        let [_, distances] = lines(&walker, &graph);
        assert_eq!(distances, format!("Route {straight} · Straight {straight}"));
    }
}
