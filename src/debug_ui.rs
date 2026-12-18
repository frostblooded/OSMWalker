//! Debug builds only: a button in the top right that toggles a debug window with a
//! "Show roads and nodes" checkbox for the street graph overlay and the graph's node and edge counts.

use macroquad::prelude::*;
use macroquad::ui::{
    Skin, hash, root_ui,
    widgets::{Button, Window},
};
use osm_walker::graph::StreetGraph;

const BUTTON_SIZE: Vec2 = vec2(60.0, 24.0);
const MARGIN: f32 = 4.0;
const WINDOW_SIZE: Vec2 = vec2(300.0, 400.0);
/// macroquad draws checkboxes 19x19.
const BOX: u16 = 19;

#[derive(Default)]
pub struct DebugUi {
    open: bool,
    /// Whether the street graph overlay is on.
    pub show_graph: bool,
    /// Screen width the window was last anchored for; 0 forces a re-anchor.
    anchored_width: f32,
    /// The default skin with a check mark in ticked checkboxes; built on the first draw.
    skin: Option<Skin>,
}

/// A checkbox sprite: light box with a grey border, plus a dark check mark when `checked`.
fn checkbox_image(checked: bool) -> Image {
    let mut image = Image::gen_image_color(BOX, BOX, WHITE);
    let last = BOX as u32 - 1;
    for i in 0..BOX as u32 {
        for (x, y) in [(i, 0), (i, last), (0, i), (last, i)] {
            image.set_pixel(x, y, GRAY);
        }
    }
    if checked {
        // Two strokes, 2 px thick: down-right from (4, 9) to (8, 13), then up-right to (14, 7).
        for t in 0..=4 {
            for d in 0..2 {
                image.set_pixel(4 + t, 9 + t + d, BLACK);
            }
        }
        for t in 0..=6 {
            for d in 0..2 {
                image.set_pixel(8 + t, 13 - t + d, BLACK);
            }
        }
    }
    image
}

fn checkbox_skin() -> Skin {
    let ui = root_ui();
    let checkbox_style = ui
        .style_builder()
        .background(checkbox_image(false))
        .background_clicked(checkbox_image(true))
        .color(WHITE)
        .color_hovered(LIGHTGRAY)
        .color_clicked(LIGHTGRAY)
        .color_selected(WHITE)
        .color_selected_hovered(LIGHTGRAY)
        .build();
    Skin {
        checkbox_style,
        ..ui.default_skin()
    }
}

/// Where the toggle button sits for a screen `screen_width` pixels wide.
pub fn button_rect(screen_width: f32) -> Rect {
    Rect::new(
        screen_width - BUTTON_SIZE.x - MARGIN,
        MARGIN,
        BUTTON_SIZE.x,
        BUTTON_SIZE.y,
    )
}

/// Where the debug window opens: under the button, right edges aligned.
pub fn window_position(screen_width: f32) -> Vec2 {
    let button = button_rect(screen_width);
    vec2(button.right() - WINDOW_SIZE.x, button.bottom() + MARGIN)
}

impl DebugUi {
    /// Whether the mouse is over the button or the open window, so the map should ignore it.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        // The button lives in the root window, which `Ui::is_mouse_over` does not count.
        button_rect(screen_width()).contains(mouse) || root_ui().is_mouse_over(mouse)
    }

    /// Below z14 the window says to zoom in, as the overlay is hidden there.
    pub fn draw(&mut self, graph: &StreetGraph, zoom: f64) {
        let skin = self.skin.get_or_insert_with(checkbox_skin);
        let button = button_rect(screen_width());
        let mut ui = root_ui();

        let clicked = Button::new("Debug")
            .position(button.point())
            .size(button.size())
            .ui(&mut ui);

        if clicked {
            self.open = !self.open;
            self.anchored_width = 0.0;
        }

        if self.open {
            let id = hash!();
            let position = window_position(screen_width());
            // macroquad keeps a window where it first appeared: re-anchor on open and on resize.
            if self.anchored_width != screen_width() {
                ui.move_window(id, position);
                self.anchored_width = screen_width();
            }
            Window::new(id, position, WINDOW_SIZE)
                .label("Debug")
                .ui(&mut ui, |ui| {
                    ui.push_skin(skin);
                    ui.checkbox(hash!(), "Show roads and nodes", &mut self.show_graph);
                    ui.pop_skin();
                    let (nodes, edges) = (graph.node_count(), graph.edge_count());
                    ui.label(None, &format!("Nodes {nodes}  Edges {edges}"));

                    if zoom < 14.0 {
                        ui.label(None, "zoom in to see graph");
                    }
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn button_hugs_the_top_right_corner() {
        let rect = button_rect(800.0);
        assert_eq!(rect.right(), 800.0 - MARGIN);
        assert_eq!(rect.y, MARGIN);
        assert_eq!(button_rect(1200.0).x - rect.x, 400.0);
    }

    #[test]
    fn only_the_ticked_checkbox_has_a_check_mark() {
        let (ticked, empty) = (checkbox_image(true), checkbox_image(false));
        assert_eq!(ticked.get_pixel(8, 13), BLACK);
        assert_eq!(empty.get_pixel(8, 13), WHITE);
        assert_ne!(empty.get_pixel(0, 0), WHITE);
    }

    #[test]
    fn window_hangs_under_the_button() {
        let pos = window_position(800.0);
        assert_eq!(pos.x + WINDOW_SIZE.x, button_rect(800.0).right());
        assert_eq!(window_position(1200.0).x - pos.x, 400.0);
    }
}
