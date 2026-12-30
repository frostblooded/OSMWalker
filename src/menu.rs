//! The Esc menu's state, input and save line (all builds). `ui` lays it out and draws it, and
//! `main.rs` pauses the game and masks all other input while it is open.

use macroquad::math::{Rect, Vec2};
use osm_walker::style::{self, hex};

use crate::game_panel::SAVE_FAILED;
use crate::label_draw::Weight;
use crate::ui::{self, Look, MenuLayout};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Menu {
    #[default]
    Closed,
    /// The first page.
    Open,
    Settings,
    /// The question before a reset; `failed` after a try that did not work.
    Confirm {
        failed: bool,
    },
}

/// This frame's input as the menu sees it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    /// Esc went down and nothing else wants it.
    pub esc: bool,
    /// The bar's menu button went down. Only a closed menu reads it.
    pub button: bool,
    pub enter: bool,
    /// Where the left button went down.
    pub press: Option<Vec2>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Save,
    Quit,
    Reset,
}

impl Menu {
    pub fn is_open(self) -> bool {
        self != Menu::Closed
    }

    /// Goes to the page the input leads to and says which button was used. Only a press on Reset
    /// resets, never a key.
    pub fn step(&mut self, input: Input, layout: &MenuLayout) -> Option<Action> {
        let pressed = |r: Rect| input.press.is_some_and(|at| r.contains(at));
        let outside = |card: Rect| input.press.is_some() && !pressed(card);
        let mut action = None;
        *self = match *self {
            Menu::Closed if input.esc || input.button => Menu::Open,
            Menu::Closed => Menu::Closed,
            Menu::Open => {
                if input.esc || outside(layout.card) {
                    Menu::Closed
                } else if input.enter || pressed(layout.save) {
                    action = Some(Action::Save);
                    Menu::Open
                } else if pressed(layout.quit) {
                    action = Some(Action::Quit);
                    Menu::Open
                } else if pressed(layout.gear) {
                    Menu::Settings
                } else {
                    Menu::Open
                }
            }
            Menu::Settings => {
                let page = ui::settings_layout(layout);
                if input.esc {
                    Menu::Open
                } else if outside(page.card) {
                    Menu::Closed
                } else if pressed(page.back) {
                    Menu::Open
                } else if pressed(page.reset_all) {
                    Menu::Confirm { failed: false }
                } else {
                    Menu::Settings
                }
            }
            Menu::Confirm { failed } => {
                let page = ui::confirm_layout(layout);
                if input.esc {
                    Menu::Settings
                } else if outside(page.card) {
                    Menu::Closed
                } else if input.enter || pressed(page.cancel) {
                    Menu::Settings
                } else {
                    action = pressed(page.reset).then_some(Action::Reset);
                    Menu::Confirm { failed }
                }
            }
        };
        action
    }
}

/// The line under the buttons. `age` is the seconds since the last save of this run that worked,
/// None when none has yet; `failed` is whether a later one, the player's or an autosave, did not.
pub fn save_line(age: Option<f64>, failed: bool) -> (String, Look) {
    if failed {
        let look = Look(ui::CAPTION, Weight::SemiBold, hex(style::TEXT));
        return (SAVE_FAILED.to_string(), look);
    }
    let text = match age.map(|age| age as u64) {
        None => "Not saved yet".to_string(),
        Some(0) => "Saved just now".to_string(),
        Some(1) => "Saved 1 second ago".to_string(),
        Some(age) => format!("Saved {age} seconds ago"),
    };
    (text, ui::caption(style::TEXT_SUBTLE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::label_draw::is_common;
    use macroquad::math::vec2;

    fn layout() -> MenuLayout {
        let line = save_line(Some(23.0), false);
        ui::menu_layout(vec2(800.0, 600.0), &line, &ui::tests::noto_measure)
    }

    /// The menu after one step from `menu`, and the action it gave.
    fn step(mut menu: Menu, input: Input) -> (Menu, Option<Action>) {
        let action = menu.step(input, &layout());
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
        button: false,
        enter: false,
        press: None,
    };
    const ENTER: Input = Input {
        esc: false,
        button: false,
        enter: true,
        press: None,
    };

    const ASKING: Menu = Menu::Confirm { failed: false };
    const FAILED: Menu = Menu::Confirm { failed: true };
    const PAGES: [Menu; 5] = [Menu::Closed, Menu::Open, Menu::Settings, ASKING, FAILED];

    #[test]
    fn esc_goes_one_page_back_and_wins_over_clicks_and_enter() {
        let reset = ui::confirm_layout(&layout()).reset.center();
        for (enter, press) in [
            (false, None),
            (true, None),
            (false, Some(layout().quit.center())),
            (false, Some(reset)),
            (false, Some(vec2(0.0, 0.0))),
        ] {
            let input = Input {
                enter,
                press,
                ..ESC
            };
            for (from, to) in [
                (Menu::Closed, Menu::Open),
                (Menu::Open, Menu::Closed),
                (Menu::Settings, Menu::Open),
                (ASKING, Menu::Settings),
                (FAILED, Menu::Settings),
            ] {
                assert_eq!(step(from, input), (to, None), "{from:?} {input:?}");
            }
        }
    }

    #[test]
    fn a_closed_menu_takes_nothing_but_esc_and_its_button() {
        let quit = layout().quit.center();
        for input in [Input::default(), ENTER, press(quit.x, quit.y)] {
            assert_eq!(step(Menu::Closed, input), (Menu::Closed, None));
        }
    }

    #[test]
    fn the_button_opens_the_first_page_and_does_nothing_to_an_open_menu() {
        // Where the button is, outside every card, and where the menu then has Quit.
        let quit = layout().quit.center();
        for pressed in [press(488.0, 36.0), press(quit.x, quit.y)] {
            let button = Input {
                button: true,
                ..pressed
            };
            assert_eq!(step(Menu::Closed, button), (Menu::Open, None));
            for menu in PAGES.into_iter().filter(|menu| menu.is_open()) {
                assert_eq!(step(menu, button), step(menu, pressed), "{menu:?}");
            }
        }
    }

    #[test]
    fn presses_and_enter_in_the_open_menu() {
        let menu = Menu::Open;
        let (save, quit) = (press(349.0, 306.0), press(414.0, 306.0));
        assert_eq!(step(menu, save), (menu, Some(Action::Save)));
        assert_eq!(step(menu, ENTER), (menu, Some(Action::Save)));
        assert_eq!(step(menu, quit), (menu, Some(Action::Quit)));
        assert_eq!(step(menu, press(465.0, 306.0)), (Menu::Settings, None));
        // On the card: its padding, its title, the gaps between the buttons, the line.
        for (x, y) in [
            (312.0, 270.0),
            (400.0, 276.0),
            (382.0, 306.0),
            (447.0, 306.0),
            (400.0, 336.0),
        ] {
            assert_eq!(step(menu, press(x, y)), (menu, None), "{x} {y}");
        }
        for (x, y) in [(308.0, 300.0), (400.0, 351.0), (0.0, 0.0)] {
            assert_eq!(step(menu, press(x, y)), (Menu::Closed, None), "{x} {y}");
        }
        assert_eq!(step(menu, Input::default()), (menu, None));
    }

    #[test]
    fn presses_and_enter_on_the_settings_page() {
        let menu = Menu::Settings;
        assert_eq!(step(menu, press(335.0, 276.0)), (Menu::Open, None));
        assert_eq!(step(menu, press(400.0, 312.0)), (ASKING, None));
        // Its title, a gap and its padding.
        for (x, y) in [(380.0, 276.0), (400.0, 294.0), (400.0, 332.0)] {
            assert_eq!(step(menu, press(x, y)), (menu, None), "{x} {y}");
        }
        for (x, y) in [(308.0, 300.0), (400.0, 339.0)] {
            assert_eq!(step(menu, press(x, y)), (Menu::Closed, None), "{x} {y}");
        }
        assert_eq!(step(menu, ENTER), (menu, None));
        assert_eq!(step(menu, Input::default()), (menu, None));
    }

    #[test]
    fn presses_and_enter_in_the_reset_question() {
        for menu in [ASKING, FAILED] {
            let reset = press(441.0, 348.0);
            assert_eq!(step(menu, reset), (menu, Some(Action::Reset)));
            assert_eq!(step(menu, press(358.0, 348.0)), (Menu::Settings, None));
            assert_eq!(step(menu, ENTER), (Menu::Settings, None));
            // The question, its lines and the gap between the buttons.
            for (x, y) in [(380.0, 278.0), (400.0, 306.0), (400.0, 348.0)] {
                assert_eq!(step(menu, press(x, y)), (menu, None), "{x} {y}");
            }
            for (x, y) in [(308.0, 300.0), (400.0, 375.0)] {
                assert_eq!(step(menu, press(x, y)), (Menu::Closed, None), "{x} {y}");
            }
            assert_eq!(step(menu, Input::default()), (menu, None));
        }
    }

    #[test]
    fn no_key_and_no_quick_presses_reset() {
        let reset = ui::confirm_layout(&layout()).reset.center();
        for menu in PAGES {
            for (esc, press) in [(false, None), (false, Some(reset)), (true, Some(reset))] {
                let input = Input {
                    esc,
                    press,
                    enter: true,
                    button: true,
                };
                let (_, action) = step(menu, input);
                assert_ne!(action, Some(Action::Reset), "{menu:?} {input:?}");
            }
        }
        let reset_all = ui::settings_layout(&layout()).reset_all;
        for (page, button) in [(Menu::Open, layout().gear), (Menu::Settings, reset_all)] {
            for x in button.left() as u32..=button.right() as u32 {
                for y in button.top() as u32..=button.bottom() as u32 {
                    let mut menu = page;
                    for _ in 0..5 {
                        let action = menu.step(press(x as f32, y as f32), &layout());
                        assert_ne!(action, Some(Action::Reset), "{x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_save_line_says_how_the_last_save_went() {
        let quiet = ui::caption(style::TEXT_SUBTLE);
        let strong = Look(11, Weight::SemiBold, hex(style::TEXT));
        for (failed, age, text, look) in [
            (false, Some(0.0), "Saved just now", quiet),
            (false, Some(0.99), "Saved just now", quiet),
            (false, Some(1.0), "Saved 1 second ago", quiet),
            (false, Some(1.99), "Saved 1 second ago", quiet),
            (false, Some(2.0), "Saved 2 seconds ago", quiet),
            (false, Some(60.0), "Saved 60 seconds ago", quiet),
            (false, Some(1000.7), "Saved 1000 seconds ago", quiet),
            (false, None, "Not saved yet", quiet),
            (true, None, "Could not save", strong),
            (true, Some(5.0), "Could not save", strong),
        ] {
            let line = save_line(age, failed);
            assert_eq!(line, (text.to_string(), look), "{failed} {age:?}");
            assert!(text.chars().all(is_common), "{text}");
        }
    }
}
