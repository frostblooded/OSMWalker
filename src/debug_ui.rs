//! Debug builds only: a button in the top right that toggles an (empty for now) debug window.

use macroquad::prelude::*;
use macroquad::ui::{
    hash, root_ui,
    widgets::{Button, Window},
};

const BUTTON_SIZE: Vec2 = vec2(60.0, 24.0);
const MARGIN: f32 = 4.0;
const WINDOW_SIZE: Vec2 = vec2(300.0, 400.0);

#[derive(Default)]
pub struct DebugUi {
    open: bool,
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

impl DebugUi {
    /// Whether the mouse is over the button or the open window, so the map should ignore it.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        // The button lives in the root window, which `Ui::is_mouse_over` does not count.
        button_rect(screen_width()).contains(mouse) || root_ui().is_mouse_over(mouse)
    }

    pub fn draw(&mut self) {
        let button = button_rect(screen_width());
        let mut ui = root_ui();

        let clicked = Button::new("Debug")
            .position(button.point())
            .size(button.size())
            .ui(&mut ui);

        if clicked {
            self.open = !self.open;
        }

        if self.open {
            let position = vec2(button.right() - WINDOW_SIZE.x, button.bottom() + MARGIN);
            Window::new(hash!(), position, WINDOW_SIZE)
                .label("Debug")
                .ui(&mut ui, |_ui| {});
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
}
