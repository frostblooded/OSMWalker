//! The text being typed in a field of the editor's panel or the debug window, tested without a window. `ui.rs` draws it.

use macroquad::prelude::KeyCode;

/// How long Backspace or Delete is held before it repeats, and then between two characters.
/// macroquad leaves out the system's own repeats.
const REPEAT_AFTER_S: f64 = 0.4;
const REPEAT_EVERY_S: f64 = 0.035;

pub struct TextField {
    chars: Vec<char>,
    /// How many characters are left of the caret.
    pub caret: usize,
    /// All of the text is selected: what is typed replaces it.
    pub all: bool,
    limit: usize,
    accepts: fn(&[char], char) -> bool,
    /// When something last changed: the caret blinks from there, so it shows while typing.
    moved: f64,
    /// The erasing key that is held and when it next repeats.
    held: Option<(KeyCode, f64)>,
}

impl TextField {
    /// Starts with the caret at the end. `accepts` says which characters can be typed into a text.
    pub fn new(text: &str, limit: usize, accepts: fn(&[char], char) -> bool, now: f64) -> Self {
        let chars: Vec<char> = text.chars().collect();
        TextField {
            caret: chars.len(),
            chars,
            all: false,
            limit,
            accepts,
            moved: now,
            held: None,
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    pub fn select_all(&mut self) {
        self.caret = self.chars.len();
        self.all = !self.chars.is_empty();
    }

    /// Puts the caret there.
    pub fn place(&mut self, caret: usize, now: f64) {
        self.caret = caret.min(self.chars.len());
        self.all = false;
        self.moved = now;
    }

    /// Whether the blinking caret shows; selected text has none.
    pub fn shows_caret(&self, now: f64) -> bool {
        !self.all && (now - self.moved) % 1.0 < 0.5
    }

    /// Takes a frame's input: the characters and keys that arrived, and the erasing key that is
    /// down.
    pub fn step(&mut self, typed: &[char], keys: &[KeyCode], down: Option<KeyCode>, now: f64) {
        if !typed.is_empty() || !keys.is_empty() {
            self.moved = now;
        }
        for &c in typed {
            let kept: &[char] = if self.all { &[] } else { &self.chars };
            if (self.accepts)(kept, c) {
                self.insert(c);
            }
        }
        for &key in keys {
            self.key(key);
        }
        self.held = down.map(|key| match self.held {
            Some((held, at)) if held == key && now < at => (key, at),
            Some((held, _)) if held == key => {
                self.key(key);
                self.moved = now;
                (key, now + REPEAT_EVERY_S)
            }
            _ => (key, now + REPEAT_AFTER_S),
        });
    }

    fn insert(&mut self, c: char) {
        self.erase_selected();
        if self.chars.len() < self.limit {
            self.chars.insert(self.caret, c);
            self.caret += 1;
        }
    }

    fn erase_selected(&mut self) {
        if std::mem::take(&mut self.all) {
            self.chars.clear();
            self.caret = 0;
        }
    }

    fn key(&mut self, key: KeyCode) {
        let end = self.chars.len();
        match key {
            KeyCode::Left if self.all => self.caret = 0,
            KeyCode::Left => self.caret = self.caret.saturating_sub(1),
            KeyCode::Right if self.all => self.caret = end,
            KeyCode::Right => self.caret = (self.caret + 1).min(end),
            KeyCode::Home => self.caret = 0,
            KeyCode::End => self.caret = end,
            KeyCode::Backspace | KeyCode::Delete if self.all => self.erase_selected(),
            KeyCode::Backspace if self.caret > 0 => {
                self.caret -= 1;
                self.chars.remove(self.caret);
            }
            KeyCode::Delete if self.caret < end => drop(self.chars.remove(self.caret)),
            _ => return,
        }
        self.all = false;
    }
}

/// Whether `c` can be typed into a decimal number.
pub fn is_decimal(text: &[char], c: char) -> bool {
    c.is_ascii_digit() || c == '.' && !text.contains(&'.')
}

/// The number of characters left of the place nearest to `x`; `place` tells where the place after
/// so many bytes of `text` is.
pub fn caret_at(text: &str, x: f32, place: &dyn Fn(usize) -> f32) -> usize {
    let starts = text.char_indices().map(|(at, _)| at);
    let places = starts.chain([text.len()]).enumerate();
    let distance = |at: usize| (place(at) - x).abs();
    places
        .min_by(|a, b| distance(a.1).total_cmp(&distance(b.1)))
        .map_or(0, |(caret, _)| caret)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::label_draw::is_common;

    fn field(text: &str) -> TextField {
        TextField::new(text, 6, |_, c| is_common(c), 0.0)
    }

    fn press(field: &mut TextField, keys: &[KeyCode]) {
        field.step(&[], keys, None, 0.0);
    }

    fn write(field: &mut TextField, text: &str) {
        let typed: Vec<char> = text.chars().collect();
        field.step(&typed, &[], None, 0.0);
    }

    #[test]
    fn typing_goes_in_at_the_caret() {
        use KeyCode::*;
        let mut field = field("аб");
        write(&mut field, "в");
        assert_eq!((field.text().as_str(), field.caret), ("абв", 3));
        press(&mut field, &[Left, Left, Delete]);
        assert_eq!((field.text().as_str(), field.caret), ("ав", 1));
        press(&mut field, &[Backspace, Backspace]);
        assert_eq!((field.text().as_str(), field.caret), ("в", 0));
        write(&mut field, "Aя");
        assert_eq!(field.text(), "Aяв");
        press(&mut field, &[End, Right, Delete]);
        assert_eq!((field.text().as_str(), field.caret), ("Aяв", 3));
        press(&mut field, &[Home, Left]);
        assert_eq!(field.caret, 0);
    }

    #[test]
    fn only_what_the_font_draws_and_up_to_the_limit() {
        let mut field = field("");
        write(&mut field, "\u{1}\u{8}\r漢🙂ж");
        assert_eq!(field.text(), "ж");
        write(&mut field, "1234567");
        assert_eq!(field.text(), "ж12345");
    }

    #[test]
    fn selected_text_is_replaced() {
        use KeyCode::*;
        let mut field = field("абвгде");
        field.select_all();
        assert!(!field.shows_caret(0.0));
        write(&mut field, "xy");
        assert_eq!((field.text().as_str(), field.caret), ("xy", 2));
        for key in [Backspace, Delete] {
            field = self::field("абв");
            field.select_all();
            press(&mut field, &[key]);
            assert_eq!(
                (field.text().as_str(), field.caret, field.all),
                ("", 0, false)
            );
        }
        for (key, caret) in [(Left, 0), (Home, 0), (Right, 3), (End, 3)] {
            field = self::field("абв");
            field.select_all();
            press(&mut field, &[key]);
            assert_eq!((field.caret, field.all), (caret, false));
        }
        field = self::field("");
        field.select_all();
        assert!(!field.all, "nothing to select");
    }

    #[test]
    fn a_held_backspace_repeats() {
        let mut field = field("абвгде");
        let down = Some(KeyCode::Backspace);
        field.step(&[], &[KeyCode::Backspace], down, 0.0);
        field.step(&[], &[], down, 0.39);
        assert_eq!(field.text(), "абвгд");
        field.step(&[], &[], down, 0.4);
        field.step(&[], &[], down, 0.41);
        field.step(&[], &[], down, 0.44);
        assert_eq!(field.text(), "абв");
        field.step(&[], &[], None, 0.5);
        field.step(&[], &[], down, 0.6);
        assert_eq!(field.text(), "абв", "waits again after a release");
    }

    #[test]
    fn the_caret_blinks_from_the_last_key() {
        let mut field = field("a");
        assert!(field.shows_caret(0.2));
        assert!(!field.shows_caret(0.7));
        field.step(&['b'], &[], None, 0.7);
        assert!(field.shows_caret(0.9));
    }

    #[test]
    fn a_press_puts_the_caret_at_the_nearest_place() {
        let at = |x| caret_at("абв", x, &|bytes| bytes as f32 * 5.0);
        assert_eq!([-9.0, 4.0, 6.0, 14.0, 99.0].map(at), [0, 0, 1, 1, 3]);
        assert_eq!(caret_at("", 5.0, &|_| 0.0), 0);
    }
}
