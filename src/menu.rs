//! The Esc menu's state, input and save line (all builds). `ui` lays it out and draws it, and
//! `main.rs` pauses the game and masks all other input while it is open.

use macroquad::math::Vec2;
use osm_walker::style::{self, hex};

use crate::label_draw::Weight;
use crate::ui::{self, Look, MenuLayout};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Menu {
    #[default]
    Closed,
    Open {
        /// The last Save since the menu opened failed.
        save_failed: bool,
    },
}

/// This frame's input as the menu sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Esc went down and nothing else wants it.
    pub esc: bool,
    pub enter: bool,
    /// Where the left button went down.
    pub press: Option<Vec2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Save,
    Quit,
}

impl Menu {
    pub const OPENED: Menu = Menu::Open { save_failed: false };

    pub fn is_open(self) -> bool {
        self != Menu::Closed
    }

    /// Opens or closes the menu and says which button was used. Save works only with `can_save`.
    pub fn step(&mut self, input: Input, layout: &MenuLayout, can_save: bool) -> Option<Action> {
        if input.esc {
            *self = if self.is_open() {
                Menu::Closed
            } else {
                Menu::OPENED
            };
            return None;
        }
        if !self.is_open() {
            return None;
        }
        let pressed = |r: macroquad::math::Rect| input.press.is_some_and(|at| r.contains(at));
        if pressed(layout.quit) {
            return Some(Action::Quit);
        }
        if input.press.is_some() && !pressed(layout.card) {
            *self = Menu::Closed;
            return None;
        }
        (can_save && (input.enter || pressed(layout.save))).then_some(Action::Save)
    }

    /// The line under the buttons. `age` is the seconds since the last save of this run that
    /// worked, None when none has yet.
    pub fn save_line(self, can_save: bool, age: Option<f64>) -> (String, Look) {
        let failed = self == Menu::Open { save_failed: true };
        let text = match age.map(|age| age as u64) {
            _ if !can_save => "Nothing new to save".to_string(),
            _ if failed => {
                let look = Look(ui::CAPTION, Weight::SemiBold, hex(style::TEXT));
                return ("Could not save".to_string(), look);
            }
            None => "Not saved yet".to_string(),
            Some(0) => "Saved just now".to_string(),
            Some(1) => "Saved 1 second ago".to_string(),
            Some(age) => format!("Saved {age} seconds ago"),
        };
        (text, ui::caption(style::TEXT_SUBTLE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::label_draw::is_common;
    use macroquad::math::vec2;

    const FAILED: Menu = Menu::Open { save_failed: true };

    fn layout() -> MenuLayout {
        let line = Menu::OPENED.save_line(true, Some(23.0));
        ui::menu_layout(vec2(800.0, 600.0), &line, &ui::tests::noto_measure)
    }

    /// The menu after one step from `menu`, and the action it gave.
    fn step(mut menu: Menu, input: Input, can_save: bool) -> (Menu, Option<Action>) {
        let action = menu.step(input, &layout(), can_save);
        (menu, action)
    }

    fn press(x: f32, y: f32) -> Input {
        Input {
            press: Some(vec2(x, y)),
            ..Input::default()
        }
    }

    const ESC: Input = Input {
        esc: true,
        enter: false,
        press: None,
    };
    const ENTER: Input = Input {
        esc: false,
        enter: true,
        press: None,
    };

    #[test]
    fn esc_toggles_the_menu_and_wins_over_clicks_and_enter() {
        let quit = layout().quit.center();
        for can_save in [true, false] {
            for (enter, press) in [(false, None), (true, None), (false, Some(quit))] {
                let input = Input {
                    enter,
                    press,
                    ..ESC
                };
                let opened = step(Menu::Closed, input, can_save);
                assert_eq!(opened, (Menu::OPENED, None), "{input:?}");
                for open in [Menu::OPENED, FAILED] {
                    let closed = step(open, input, can_save);
                    assert_eq!(closed, (Menu::Closed, None), "{input:?}");
                }
            }
        }
    }

    #[test]
    fn a_closed_menu_takes_nothing_but_esc() {
        let quit = layout().quit.center();
        for input in [Input::default(), ENTER, press(quit.x, quit.y)] {
            assert_eq!(step(Menu::Closed, input, true), (Menu::Closed, None));
        }
    }

    #[test]
    fn presses_and_enter_in_the_open_menu() {
        let menu = Menu::OPENED;
        let (save, quit) = (press(367.0, 290.0), press(432.0, 290.0));
        assert_eq!(step(menu, save, true), (menu, Some(Action::Save)));
        assert_eq!(step(menu, ENTER, true), (menu, Some(Action::Save)));
        // Before the spawn there is nothing to save, but Quit works.
        assert_eq!(step(menu, save, false), (menu, None));
        assert_eq!(step(menu, ENTER, false), (menu, None));
        for can_save in [true, false] {
            assert_eq!(step(menu, quit, can_save), (menu, Some(Action::Quit)));
            // On the card: its padding, the gap between the buttons, the line.
            for (x, y) in [(330.0, 270.0), (400.0, 290.0), (400.0, 318.0)] {
                assert_eq!(step(menu, press(x, y), can_save), (menu, None), "{x} {y}");
            }
            for (x, y) in [(326.0, 300.0), (400.0, 337.0), (0.0, 0.0)] {
                let closed = step(menu, press(x, y), can_save);
                assert_eq!(closed, (Menu::Closed, None), "{x} {y}");
            }
        }
        assert_eq!(step(menu, Input::default(), true), (menu, None));
    }

    #[test]
    fn the_save_line_says_how_the_last_save_went() {
        let quiet = ui::caption(style::TEXT_SUBTLE);
        let strong = Look(11, Weight::SemiBold, hex(style::TEXT));
        for (menu, can_save, age, text, look) in [
            (Menu::OPENED, true, Some(0.0), "Saved just now", quiet),
            (Menu::OPENED, true, Some(0.99), "Saved just now", quiet),
            (Menu::OPENED, true, Some(1.0), "Saved 1 second ago", quiet),
            (Menu::OPENED, true, Some(1.99), "Saved 1 second ago", quiet),
            (Menu::OPENED, true, Some(2.0), "Saved 2 seconds ago", quiet),
            (
                Menu::OPENED,
                true,
                Some(60.0),
                "Saved 60 seconds ago",
                quiet,
            ),
            (
                Menu::OPENED,
                true,
                Some(1000.7),
                "Saved 1000 seconds ago",
                quiet,
            ),
            (Menu::OPENED, true, None, "Not saved yet", quiet),
            (FAILED, true, None, "Could not save", strong),
            (FAILED, true, Some(5.0), "Could not save", strong),
            (FAILED, false, Some(5.0), "Nothing new to save", quiet),
            (Menu::OPENED, false, None, "Nothing new to save", quiet),
        ] {
            let line = menu.save_line(can_save, age);
            assert_eq!(
                line,
                (text.to_string(), look),
                "{menu:?} {can_save} {age:?}"
            );
            assert!(text.chars().all(is_common), "{text}");
        }
    }

    #[test]
    fn closing_the_menu_forgets_a_failed_save() {
        for closing in [ESC, press(10.0, 10.0)] {
            let (menu, _) = step(FAILED, closing, true);
            let (menu, _) = step(menu, ESC, true);
            assert_eq!(menu.save_line(true, Some(3.0)).0, "Saved 3 seconds ago");
        }
    }
}
