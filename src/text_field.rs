//! The text being typed in a field of the editor's panel or the debug window, tested without a window. `ui.rs` draws it.

use std::cell::Cell;
use std::ops::Range;

use macroquad::miniquad::window::clipboard_get;
use macroquad::prelude::{
    KeyCode, MouseButton, Vec2, get_keys_pressed, is_key_down, is_mouse_button_down,
};

use crate::is_click;

/// How long a key is held before it repeats, and then between two characters. macroquad leaves out
/// the system's own repeats.
const REPEAT_AFTER_S: f64 = 0.4;
const REPEAT_EVERY_S: f64 = 0.035;
/// The keys that repeat.
const REPEATS: [KeyCode; 4] = [
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::Left,
    KeyCode::Right,
];
/// A press this soon after another one in the same place is a double click.
const DOUBLE_CLICK_S: f64 = 0.5;

/// A frame's keyboard input, and whether the left mouse button is down.
#[derive(Default)]
pub struct Keys {
    pub typed: Vec<char>,
    pub pressed: Vec<KeyCode>,
    /// One of `REPEATS` while it is held.
    pub held: Option<KeyCode>,
    pub ctrl: bool,
    pub shift: bool,
    /// The clipboard's text, in the frame that Ctrl+V arrives.
    pub pasted: Option<String>,
    pub button: bool,
}

impl Keys {
    /// This frame's, with the characters that the caller took.
    pub fn read(typed: Vec<char>) -> Self {
        use KeyCode::*;
        let down = |keys: [KeyCode; 2]| keys.into_iter().any(is_key_down);
        let pressed: Vec<KeyCode> = get_keys_pressed().into_iter().collect();
        // AltGr, which types characters, is Ctrl+Alt on Windows.
        let ctrl = down([LeftControl, RightControl]) && !down([LeftAlt, RightAlt]);
        Keys {
            typed,
            held: REPEATS.into_iter().find(|&key| is_key_down(key)),
            ctrl,
            shift: down([LeftShift, RightShift]),
            pasted: (ctrl && pressed.contains(&V)).then(clipboard_get).flatten(),
            button: is_mouse_button_down(MouseButton::Left),
            pressed,
        }
    }
}

/// What the mouse does to a field: a press in it, or the drag that goes on from there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Touch {
    /// How many characters are left of the mouse.
    pub caret: usize,
    pub mouse: Vec2,
    pub pressed: bool,
}

pub struct TextField {
    chars: Vec<char>,
    /// How many characters are left of the caret.
    caret: usize,
    /// The other end of the selection; at the caret when nothing is selected.
    anchor: usize,
    limit: usize,
    accepts: fn(&[char], char) -> bool,
    /// When something last changed: the caret blinks from there, so it shows while typing.
    moved: f64,
    /// The key that is held and when it next repeats.
    held: Option<(KeyCode, f64)>,
    shift: bool,
    /// Where and when the mouse last pressed.
    press: Option<(Vec2, f64)>,
    /// The button is still down after a press here.
    pub dragging: bool,
    /// How far a text longer than its field was last moved left.
    scroll: Cell<f32>,
}

impl TextField {
    /// Starts with the caret at the end. `accepts` says which characters can be typed into a text.
    pub fn new(text: &str, limit: usize, accepts: fn(&[char], char) -> bool, now: f64) -> Self {
        let chars: Vec<char> = text.chars().collect();
        TextField {
            caret: chars.len(),
            anchor: chars.len(),
            chars,
            limit,
            accepts,
            moved: now,
            held: None,
            shift: false,
            press: None,
            dragging: false,
            scroll: Cell::new(0.0),
        }
    }

    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// The selected characters.
    fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }

    /// The bytes of `text` that are selected.
    pub fn selected_bytes(&self) -> Range<usize> {
        let Range { start, end } = self.selected();
        self.bytes(start)..self.bytes(end)
    }

    pub fn caret_byte(&self) -> usize {
        self.bytes(self.caret)
    }

    fn bytes(&self, chars: usize) -> usize {
        self.chars[..chars].iter().map(|c| c.len_utf8()).sum()
    }

    pub fn select_all(&mut self) {
        self.select(0, self.chars.len());
    }

    /// Selects what is between `anchor` and the caret, which goes to `caret`.
    pub fn select(&mut self, anchor: usize, caret: usize) {
        self.anchor = anchor.min(self.chars.len());
        self.caret = caret.min(self.chars.len());
    }

    /// A press puts the caret there, or with Shift selects up to there; a second one selects all.
    /// A drag selects.
    pub fn touch(&mut self, touch: Touch, now: f64) {
        self.moved = now;
        let mut anchor = self.anchor;
        if touch.pressed {
            let last = self.press.replace((touch.mouse, now));
            let double =
                last.is_some_and(|(at, t)| now - t <= DOUBLE_CLICK_S && is_click(at, touch.mouse));
            self.dragging = !double;
            if double {
                return self.select_all();
            }
            if !self.shift {
                anchor = touch.caret;
            }
        }
        self.select(anchor, touch.caret);
    }

    /// How far left to move a text `text_w` wide so that the caret, `caret_x` into it, shows in
    /// `room`: only as far as needed, so the text stays put under a drag.
    pub fn scroll_to(&self, caret_x: f32, text_w: f32, room: f32) -> f32 {
        let shows = self.scroll.get().max(caret_x - room).min(caret_x);
        let scroll = shows.min(text_w - room).max(0.0);
        self.scroll.set(scroll);
        scroll
    }

    /// Whether the blinking caret shows; selected text has none.
    pub fn shows_caret(&self, now: f64) -> bool {
        self.selected().is_empty() && (now - self.moved) % 1.0 < 0.5
    }

    /// Takes a frame's input. Returns what goes to the clipboard.
    pub fn step(&mut self, keys: &Keys, now: f64) -> Option<String> {
        self.shift = keys.shift;
        self.dragging &= keys.button;
        // Linux sends the letter of a shortcut as typed too.
        let typed = keys.typed.iter().copied().filter(|_| !keys.ctrl);
        let pasted = keys.pasted.iter().flat_map(|text| text.chars());
        for c in typed.chain(pasted) {
            self.moved = now;
            self.insert(c);
        }
        let mut copied = None;
        for &key in &keys.pressed {
            self.moved = now;
            copied = self.key(key, keys).or(copied);
        }
        self.held = keys.held.map(|key| match self.held {
            Some((held, at)) if held == key && now < at => (key, at),
            Some((held, _)) if held == key => {
                self.key(key, keys);
                self.moved = now;
                (key, now + REPEAT_EVERY_S)
            }
            _ => (key, now + REPEAT_AFTER_S),
        });
        copied
    }

    /// Puts `c` in place of what is selected, if the text can have it.
    fn insert(&mut self, c: char) {
        let mut kept = self.chars.clone();
        kept.drain(self.selected());
        if (self.accepts)(&kept, c) && kept.len() < self.limit {
            let at = self.selected().start;
            kept.insert(at, c);
            self.chars = kept;
            self.select(at + 1, at + 1);
        }
    }

    fn erase_selected(&mut self) {
        let Range { start, end } = self.selected();
        self.chars.drain(start..end);
        self.select(start, start);
    }

    /// The start of the word left of the caret.
    fn word_left(&self) -> usize {
        let left = &self.chars[..self.caret];
        let word = left.iter().rposition(|c| !c.is_whitespace());
        word.map_or(0, |last| {
            let other = left[..last]
                .iter()
                .rposition(|&c| kind(c) != kind(left[last]));
            other.map_or(0, |at| at + 1)
        })
    }

    /// The start of the word after the one right of the caret.
    fn word_right(&self) -> usize {
        let right = &self.chars[self.caret..];
        let word = right.iter().take_while(|&&c| kind(c) == kind(right[0]));
        let word = word.count();
        let spaces = right[word..].iter().take_while(|c| c.is_whitespace());
        self.caret + word + spaces.count()
    }

    /// Returns what goes to the clipboard.
    fn key(&mut self, key: KeyCode, &Keys { ctrl, shift, .. }: &Keys) -> Option<String> {
        let end = self.chars.len();
        let selected = self.selected();
        let left = if ctrl {
            self.word_left()
        } else {
            self.caret.saturating_sub(1)
        };
        let right = if ctrl {
            self.word_right()
        } else {
            (self.caret + 1).min(end)
        };
        let leaves = !selected.is_empty() && !shift && !ctrl;
        let caret = match key {
            KeyCode::Left if leaves => selected.start,
            KeyCode::Left => left,
            KeyCode::Right if leaves => selected.end,
            KeyCode::Right => right,
            KeyCode::Home => 0,
            KeyCode::End => end,
            KeyCode::Backspace | KeyCode::Delete => {
                if selected.is_empty() {
                    self.anchor = if key == KeyCode::Delete { right } else { left };
                }
                self.erase_selected();
                return None;
            }
            KeyCode::A if ctrl => {
                self.select_all();
                return None;
            }
            KeyCode::C | KeyCode::X if ctrl && !selected.is_empty() => {
                let copied = self.chars[selected].iter().collect();
                if key == KeyCode::X {
                    self.erase_selected();
                }
                return Some(copied);
            }
            _ => return None,
        };
        self.select(if shift { self.anchor } else { caret }, caret);
        None
    }
}

/// Spaces, words and signs: Ctrl jumps over characters of one kind.
fn kind(c: char) -> u8 {
    match c {
        _ if c.is_whitespace() => 0,
        _ if c.is_alphanumeric() => 1,
        _ => 2,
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
        chord(field, keys, false, false);
    }

    /// Presses `keys` with Ctrl or Shift down; returns what is copied.
    fn chord(field: &mut TextField, keys: &[KeyCode], ctrl: bool, shift: bool) -> Option<String> {
        let pressed = keys.to_vec();
        let keys = Keys {
            pressed,
            ctrl,
            shift,
            ..Keys::default()
        };
        field.step(&keys, 0.0)
    }

    fn select(text: &str, anchor: usize, caret: usize) -> TextField {
        let mut field = TextField::new(text, 40, |_, c| is_common(c), 0.0);
        field.select(anchor, caret);
        field
    }

    fn write(field: &mut TextField, text: &str) {
        let typed = text.chars().collect();
        let keys = Keys {
            typed,
            ..Keys::default()
        };
        field.step(&keys, 0.0);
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
                (field.text().as_str(), field.caret, field.selected()),
                ("", 0, 0..0)
            );
        }
        for (key, caret) in [(Left, 0), (Home, 0), (Right, 3), (End, 3)] {
            field = self::field("абв");
            field.select_all();
            press(&mut field, &[key]);
            assert_eq!((field.caret, field.selected()), (caret, caret..caret));
        }
        field = self::field("");
        field.select_all();
        assert!(field.shows_caret(0.0), "nothing to select");
    }

    #[test]
    fn a_held_backspace_repeats() {
        let mut field = field("абвгде");
        let mut hold = |pressed: &[KeyCode], held, now| {
            let pressed = pressed.to_vec();
            let keys = Keys {
                pressed,
                held,
                ..Keys::default()
            };
            field.step(&keys, now);
            field.text()
        };
        let down = Some(KeyCode::Backspace);
        hold(&[KeyCode::Backspace], down, 0.0);
        assert_eq!(hold(&[], down, 0.39), "абвгд");
        hold(&[], down, 0.4);
        hold(&[], down, 0.41);
        assert_eq!(hold(&[], down, 0.44), "абв");
        hold(&[], None, 0.5);
        assert_eq!(hold(&[], down, 0.6), "абв", "waits again after a release");
    }

    #[test]
    fn the_caret_blinks_from_the_last_key() {
        let mut field = field("a");
        assert!(field.shows_caret(0.2));
        assert!(!field.shows_caret(0.7));
        let keys = Keys {
            typed: vec!['b'],
            ..Keys::default()
        };
        field.step(&keys, 0.7);
        assert!(field.shows_caret(0.9));
    }

    #[test]
    fn a_press_puts_the_caret_at_the_nearest_place() {
        let at = |x| caret_at("абв", x, &|bytes| bytes as f32 * 5.0);
        assert_eq!([-9.0, 4.0, 6.0, 14.0, 99.0].map(at), [0, 0, 1, 1, 3]);
        assert_eq!(caret_at("", 5.0, &|_| 0.0), 0);
    }

    #[test]
    fn ctrl_moves_and_erases_by_words() {
        use KeyCode::*;
        let text = "Кафе  на-ъгъла 1.5";
        let mut field = select(text, 18, 18);
        let mut stops = |key| {
            let stops = (0..8).map(|_| {
                chord(&mut field, &[key], true, false);
                field.caret
            });
            stops.collect::<Vec<_>>()
        };
        assert_eq!(stops(Left), [17, 16, 15, 9, 8, 6, 0, 0]);
        assert_eq!(stops(Right), [6, 8, 9, 15, 16, 17, 18, 18]);

        let erased = |key, at| {
            let mut field = select(text, at, at);
            chord(&mut field, &[key], true, false);
            (field.text(), field.caret)
        };
        assert_eq!(erased(Backspace, 8), ("Кафе  -ъгъла 1.5".into(), 6));
        assert_eq!(erased(Backspace, 6), ("на-ъгъла 1.5".into(), 0));
        assert_eq!(erased(Backspace, 0), (text.into(), 0));
        assert_eq!(erased(Delete, 0), ("на-ъгъла 1.5".into(), 0));
        assert_eq!(erased(Delete, 18), (text.into(), 18));
    }

    #[test]
    fn shift_selects_from_where_the_caret_was() {
        use KeyCode::*;
        let mut field = select("one two", 4, 4);
        for (key, ctrl, selected) in [
            (Right, false, 4..5),
            (Left, false, 4..4),
            (Left, true, 0..4),
            (End, false, 4..7),
            (Home, false, 0..4),
        ] {
            chord(&mut field, &[key], ctrl, true);
            assert_eq!(field.selected(), selected, "{key:?}");
        }
        write(&mut field, "x");
        assert_eq!((field.text().as_str(), field.caret), ("xtwo", 1));
        field.select(1, 3);
        press(&mut field, &[Backspace]);
        assert_eq!((field.text().as_str(), field.caret), ("xo", 1));
    }

    #[test]
    fn text_is_copied_cut_and_pasted() {
        use KeyCode::*;
        let mut field = select("one two", 4, 7);
        assert_eq!(field.selected_bytes(), 4..7);
        assert_eq!(chord(&mut field, &[C], true, false), Some("two".into()));
        assert_eq!(field.text(), "one two");
        assert_eq!(chord(&mut field, &[X], true, false), Some("two".into()));
        assert_eq!(field.text(), "one ");
        assert_eq!(chord(&mut field, &[X], true, false), None);

        let mut number = TextField::new("25", 5, is_decimal, 0.0);
        number.select(1, 2);
        let keys = Keys {
            typed: vec!['7'],
            pasted: Some("1 2.5.0 €\n".into()),
            ctrl: true,
            ..Keys::default()
        };
        number.step(&keys, 0.0);
        assert_eq!(number.text(), "212.5", "the 7 belongs to a shortcut");
    }

    #[test]
    fn the_mouse_selects() {
        let mut field = select("one two", 0, 0);
        let touch = |field: &mut TextField, caret: usize, pressed, now| {
            let mouse = Vec2::new(caret as f32 * 10.0, 0.0);
            let touch = Touch {
                caret,
                mouse,
                pressed,
            };
            field.touch(touch, now);
            field.selected()
        };
        assert_eq!(touch(&mut field, 5, true, 1.0), 5..5);
        assert!(field.dragging);
        assert_eq!(touch(&mut field, 2, false, 1.1), 2..5);
        assert_eq!(touch(&mut field, 7, false, 1.2), 5..7);
        chord(&mut field, &[], false, true);
        assert!(!field.dragging, "the button is up");
        assert_eq!(touch(&mut field, 1, true, 1.3), 1..5, "with Shift");

        chord(&mut field, &[], false, false);
        assert_eq!(touch(&mut field, 3, true, 1.4), 3..3, "another place");
        assert_eq!(touch(&mut field, 3, true, 1.8), 0..7);
        assert!(!field.dragging);
        assert_eq!(touch(&mut field, 3, true, 2.4), 3..3, "too late");
    }

    #[test]
    fn a_long_text_moves_only_as_far_as_the_caret_needs() {
        let field = field("");
        let carets = [300.0, 250.0, 150.0, 200.0, 0.0];
        let scrolls = carets.map(|x| field.scroll_to(x, 300.0, 100.0));
        assert_eq!(scrolls, [200.0, 200.0, 150.0, 150.0, 0.0]);
        field.scroll_to(300.0, 300.0, 100.0);
        assert_eq!(field.scroll_to(120.0, 120.0, 100.0), 20.0, "erased");
        assert_eq!(field.scroll_to(50.0, 50.0, 100.0), 0.0);
    }
}
