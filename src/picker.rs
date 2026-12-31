//! The popup that picks one object of any kind: a title, a search and rows of a name with an
//! optional note. It knows only what it shows: whoever opens it keeps the objects, and does what a
//! pick is for.

use macroquad::miniquad::window::clipboard_set;
use macroquad::prelude::*;
use osm_walker::style::{self, hex};

use crate::label_draw::{self, LabelFont, Weight};
use crate::text_field::{Keys, TextField};
use crate::ui::{self, Column, Control, Icon, Input, Look, Measure, Tip};

const MAX_W: f32 = 400.0;
const MAX_ROWS: usize = 12;
const ROW_H: f32 = 28.0;
/// From the card's top to the first row, and from the last one to its bottom.
const TOP_H: f32 = 76.0;
const BOTTOM_H: f32 = 8.0;
/// Of the search.
const MAX_SEARCH: usize = 40;

/// One object to pick.
pub struct Choice {
    pub name: String,
    /// Such as its price, at the right; may be empty.
    pub note: String,
}

/// How it ends.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome {
    /// The index of the picked choice.
    Picked(usize),
    Closed,
}

/// What one frame of it came to.
#[derive(Default)]
pub struct Shown {
    pub outcome: Option<Outcome>,
    pub tip: Option<Tip>,
    /// For the layout tests.
    #[cfg_attr(not(test), allow(dead_code))]
    pub controls: Vec<(Rect, Control)>,
}

pub struct Picker {
    title: &'static str,
    choices: Vec<Choice>,
    search: TextField,
    /// The first match shown.
    first: usize,
    /// The press that opened it is not for it.
    opened: bool,
}

/// How many rows a window of this height shows of `n` choices.
fn rows(window_h: f32, n: usize) -> usize {
    // 12 stay free above and below it.
    let fit = (window_h - 24.0 - TOP_H - BOTTOM_H) / ROW_H;
    n.min(MAX_ROWS).min(fit.max(0.0) as usize).max(1)
}

/// Its size depends on all choices, so that it stays while the search leaves fewer.
fn card(window: Vec2, n: usize) -> Rect {
    let w = MAX_W.min(window.x - 24.0);
    let h = TOP_H + rows(window.y, n) as f32 * ROW_H + BOTTOM_H;
    let (x, y) = ((window.x - w) / 2.0, (window.y - h) / 2.0);
    Rect::new(x.round(), y.round(), w, h)
}

impl Picker {
    pub fn new(title: &'static str, choices: Vec<Choice>, now: f64) -> Self {
        Picker {
            title,
            choices,
            search: TextField::new("", MAX_SEARCH, |_, c| label_draw::is_common(c), now),
            first: 0,
            opened: true,
        }
    }

    /// The choices whose name has the search in it.
    fn matches(&self) -> Vec<usize> {
        let search = self.search.text().trim().to_lowercase();
        let named = |i: &usize| self.choices[*i].name.to_lowercase().contains(&search);
        (0..self.choices.len()).filter(named).collect()
    }

    /// Types into the search. Enter picks the only match, and Esc closes.
    pub fn keys(&mut self, keys: &Keys, now: f64) -> Option<Outcome> {
        let before = self.search.text();
        if let Some(copied) = self.search.step(keys, now) {
            clipboard_set(&copied);
        }
        let mut outcome = None;
        for key in &keys.pressed {
            match key {
                KeyCode::Escape => outcome = Some(Outcome::Closed),
                KeyCode::Enter | KeyCode::KpEnter => {
                    if let [only] = self.matches()[..] {
                        outcome = Some(Outcome::Picked(only));
                    }
                }
                KeyCode::Z if keys.ctrl => {
                    self.search.select_all();
                    let erase = Keys {
                        pressed: vec![KeyCode::Backspace],
                        ..Keys::default()
                    };
                    self.search.step(&erase, now);
                }
                _ => {}
            }
        }
        if self.search.text() != before {
            self.first = 0;
        }
        outcome
    }

    /// Draws it over the `window` and takes the mouse. With no `font` it only lays out, for tests.
    pub fn show(
        &mut self,
        window: Vec2,
        font: Option<&LabelFont>,
        measure: Measure,
        mut input: Input,
        wheel: f32,
        now: f64,
    ) -> Shown {
        input.pressed &= !std::mem::take(&mut self.opened);
        let r = card(window, self.choices.len());
        if font.is_some() {
            ui::scrim(window);
            ui::card(r);
        }
        let mut outcome = None;
        let mut column = Column::new(r, r, input, font, measure);
        let title = Look(ui::TITLE, Weight::SemiBold, hex(style::TEXT));
        column.text(self.title, r.x + 16.0, r.y + 22.0, title);
        let close = Rect::new(r.right() - 36.0, r.y + 8.0, 28.0, 28.0);
        if column.icon_button(close, Icon::Close, "Close")
            || (input.pressed && !r.contains(input.mouse))
        {
            outcome = Some(Outcome::Closed);
        }

        let field = Rect::new(r.x + 16.0, r.y + 40.0, r.w - 32.0, ui::CONTROL_H);
        if let Some(touch) = column.text_field(field, "", Some(&self.search), now) {
            self.search.touch(touch, now);
        }
        let subtle = ui::body(style::TEXT_SUBTLE);
        if self.search.text().is_empty() {
            column.text("Search by name", field.x + 12.0, field.center().y, subtle);
        }

        let matches = self.matches();
        let rows = rows(window.y, self.choices.len());
        let last = matches.len().saturating_sub(rows);
        if wheel > 0.0 {
            self.first = self.first.saturating_sub(1);
        } else if wheel < 0.0 {
            self.first += 1;
        }
        self.first = self.first.min(last);
        let row = |i: usize| {
            let y = r.y + TOP_H + i as f32 * ROW_H;
            Rect::new(r.x + 8.0, y, r.w - 16.0, ROW_H)
        };
        if matches.is_empty() {
            column.text("No matches", r.x + 16.0, row(0).center().y, subtle);
        }
        for (i, &choice) in matches[self.first..].iter().take(rows).enumerate() {
            let hit = row(i);
            column.controls.push((hit, Control::Row));
            // A rect has its lower edge too, which is the next row's.
            let hovered = column.hovered(hit) && input.mouse.y < hit.bottom();
            if font.is_some() && hovered {
                ui::rounded_rect(hit, 6.0, hex(style::TRACK));
            }
            let Choice { name, note } = &self.choices[choice];
            let (x, mut right) = (r.x + 16.0, r.right() - 16.0);
            if !note.is_empty() {
                let muted = ui::body(style::TEXT_MUTED);
                column.text_right(note, right, hit.center().y, muted);
                right -= column.width(note) + 8.0;
            }
            column.cut_text(name, x, hit, right - x, ui::body(style::TEXT));
            if hovered && input.pressed {
                outcome = Some(Outcome::Picked(choice));
            }
        }
        if font.is_some() && last > 0 {
            let track = rows as f32 * ROW_H;
            let h = (track * rows as f32 / matches.len() as f32).max(16.0);
            let y = r.y + TOP_H + (track - h) * self.first as f32 / last as f32;
            let thumb = Rect::new(r.right() - 6.0, y, 4.0, h);
            ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
        }
        Shown {
            outcome,
            tip: column.tooltip,
            controls: column.controls,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::OFF_WINDOW;
    use crate::ui::tests::noto_measure;

    const WINDOW: Vec2 = vec2(800.0, 600.0);

    fn picker(names: &[&str]) -> Picker {
        let choice = |name: &&str| Choice {
            name: name.to_string(),
            note: "12500 €".to_string(),
        };
        let mut picker = Picker::new("Add a thing", names.iter().map(choice).collect(), 0.0);
        show(&mut picker, WINDOW, OFF_WINDOW, false, 0.0);
        picker
    }

    fn show(picker: &mut Picker, window: Vec2, mouse: Vec2, pressed: bool, wheel: f32) -> Shown {
        let input = Input { mouse, pressed };
        picker.show(window, None, &noto_measure, input, wheel, 0.0)
    }

    fn press(picker: &mut Picker, mouse: Vec2) -> Option<Outcome> {
        show(picker, WINDOW, mouse, true, 0.0).outcome
    }

    fn typed(picker: &mut Picker, text: &str) {
        let keys = Keys {
            typed: text.chars().collect(),
            ..Keys::default()
        };
        assert_eq!(picker.keys(&keys, 0.0), None);
    }

    fn key(picker: &mut Picker, key: KeyCode, ctrl: bool) -> Option<Outcome> {
        let keys = Keys {
            pressed: vec![key],
            ctrl,
            ..Keys::default()
        };
        picker.keys(&keys, 0.0)
    }

    /// The middle of a row, with `n` choices.
    fn row(n: usize, i: usize) -> Vec2 {
        let r = card(WINDOW, n);
        r.point() + vec2(100.0, TOP_H + (i as f32 + 0.5) * ROW_H)
    }

    #[test]
    fn a_press_picks_a_row_or_closes() {
        let names = ["Map", "Shoes", "Bag"];
        let mut picker = picker(&names);
        let r = card(WINDOW, 3);
        assert_eq!(press(&mut picker, row(3, 1)), Some(Outcome::Picked(1)));
        let edge = row(3, 1) - vec2(0.0, ROW_H / 2.0);
        assert_eq!(press(&mut picker, edge), Some(Outcome::Picked(1)));
        assert_eq!(press(&mut picker, r.point() + vec2(100.0, 20.0)), None);
        for outside in [
            vec2(r.right() - 22.0, r.y + 22.0),
            r.point() - vec2(1.0, 1.0),
        ] {
            assert_eq!(press(&mut picker, outside), Some(Outcome::Closed));
        }
        // Not by the press that opened it.
        let mut opened = Picker::new("Add a thing", Vec::new(), 0.0);
        assert_eq!(press(&mut opened, vec2(1.0, 1.0)), None);
    }

    #[test]
    fn the_search_leaves_the_names_that_have_it() {
        let mut picker = picker(&["Карта", "Water bottle", "Waterproof jacket", "Bag"]);
        typed(&mut picker, " WATER");
        assert_eq!(picker.matches(), [1, 2]);
        assert_eq!(press(&mut picker, row(4, 1)), Some(Outcome::Picked(2)));
        assert_eq!(press(&mut picker, row(4, 2)), None);
        assert_eq!(
            key(&mut picker, KeyCode::Enter, false),
            None,
            "two are left"
        );
        typed(&mut picker, "p");
        let only = key(&mut picker, KeyCode::Enter, false);
        assert_eq!(only, Some(Outcome::Picked(2)));
        typed(&mut picker, "x");
        assert!(picker.matches().is_empty());
        assert_eq!(key(&mut picker, KeyCode::Enter, false), None);
        // Ctrl+Z empties it, and Ctrl+A has what is typed replace it.
        assert_eq!(key(&mut picker, KeyCode::Z, true), None);
        assert_eq!(picker.matches().len(), 4);
        typed(&mut picker, "bag");
        assert_eq!(key(&mut picker, KeyCode::A, true), None);
        typed(&mut picker, "карт");
        assert_eq!(picker.matches(), [0]);
        let closed = key(&mut picker, KeyCode::Escape, false);
        assert_eq!(closed, Some(Outcome::Closed));
    }

    #[test]
    fn the_wheel_scrolls_and_a_search_starts_at_the_top() {
        let names: Vec<String> = (0..20).map(|i| format!("Thing {i}")).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let mut picker = picker(&names);
        for _ in 0..30 {
            show(&mut picker, WINDOW, OFF_WINDOW, false, -1.0);
        }
        assert_eq!(press(&mut picker, row(20, 11)), Some(Outcome::Picked(19)));
        show(&mut picker, WINDOW, OFF_WINDOW, false, 1.0);
        assert_eq!(press(&mut picker, row(20, 0)), Some(Outcome::Picked(7)));
        typed(&mut picker, "thing");
        assert_eq!(press(&mut picker, row(20, 0)), Some(Outcome::Picked(0)));
    }

    #[test]
    fn it_fits_in_every_window_and_keeps_its_size() {
        let long = "Waterproof jacket with a detachable hood, twice as long";
        for (window, n, shown) in [
            (WINDOW, 3, 3),
            (WINDOW, 40, 12),
            (vec2(480.0, 360.0), 40, 9),
            (vec2(200.0, 100.0), 40, 1),
        ] {
            let mut picker = picker(&vec![long; n]);
            let r = card(window, n);
            let controls = show(&mut picker, window, OFF_WINDOW, false, 0.0).controls;
            assert_eq!(controls.len(), 2 + shown, "{window}");
            for (i, (a, _)) in controls.iter().enumerate() {
                assert!(a.x >= r.x && a.right() <= r.right() && a.bottom() <= r.bottom());
                for (b, _) in &controls[..i] {
                    assert!(!ui::inset(*a, 0.1).overlaps(b), "{a:?} {b:?}");
                }
            }
        }
        // A name that is cut shows whole in a tooltip.
        let mut picker = picker(&[long]);
        let shown = show(&mut picker, WINDOW, row(1, 0), false, 0.0);
        assert_eq!(shown.tip.map(|tip| tip.label).as_deref(), Some(long));
    }
}
