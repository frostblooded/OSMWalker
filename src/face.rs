//! The player's face: which emotion it shows and for how long, and his mark on the map. Emotions
//! come from what happens to him, `main.rs` passes them to `Mood::feel`; drawing never guesses them.
//! None of it is saved: a moment after a reload he would be calm anyway.

use macroquad::prelude::*;
use osm_walker::style::{self, rgba};

use crate::area_map::HALO;
use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, Look, ease_out};
use crate::{art, pixel};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Emotion {
    #[default]
    Calm,
    /// He delivered an order.
    Happy,
    /// He picked up what he bought.
    Proud,
    /// A new area opened.
    Wow,
    /// He put something in the cart.
    Wink,
    /// He wants something he can't pay for.
    Worried,
    /// The Paused menu is open.
    Sleep,
}

impl Emotion {
    pub const ALL: [Emotion; 7] = [
        Emotion::Calm,
        Emotion::Happy,
        Emotion::Proud,
        Emotion::Wow,
        Emotion::Wink,
        Emotion::Worried,
        Emotion::Sleep,
    ];

    fn rank(self) -> u8 {
        match self {
            Emotion::Calm => 0,
            Emotion::Wink | Emotion::Worried => 1,
            Emotion::Happy | Emotion::Proud => 2,
            Emotion::Wow => 3,
            Emotion::Sleep => 4,
        }
    }

    /// How long it shows.
    fn seconds(self) -> f64 {
        match self {
            Emotion::Happy | Emotion::Proud | Emotion::Wow => 1.5,
            Emotion::Wink | Emotion::Worried => 0.9,
            Emotion::Calm | Emotion::Sleep => f64::INFINITY,
        }
    }
}

const POP_S: f64 = 0.2;
const RISE_S: f64 = 0.3;
const FADE_S: f64 = 0.2;

/// A face to draw: the emotion, and how large it is while it pops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub emotion: Emotion,
    scale: f32,
}

impl Pose {
    pub const CALM: Pose = Pose::still(Emotion::Calm);

    pub const fn still(emotion: Emotion) -> Pose {
        Pose {
            emotion,
            scale: 1.0,
        }
    }

    /// The one beside the map: there he never sleeps.
    pub fn awake(self) -> Pose {
        match self.emotion {
            Emotion::Sleep => Pose::CALM,
            _ => self,
        }
    }
}

/// What he feels, and since when (`get_time`).
#[derive(Debug)]
pub struct Mood {
    felt: (Emotion, f64),
    /// The emotion on screen, for the pop when it changes.
    shown: (Emotion, f64),
    /// What the last order paid him, over his head for as long as he is happy about it.
    gain: Option<(u64, f64)>,
}

impl Default for Mood {
    fn default() -> Self {
        let calm = (Emotion::Calm, f64::NEG_INFINITY);
        Mood {
            felt: calm,
            shown: calm,
            gain: None,
        }
    }
}

impl Mood {
    /// Something happened to him. Dropped, not kept for later, while he feels something of a higher
    /// rank.
    pub fn feel(&mut self, emotion: Emotion, now: f64) {
        if emotion.rank() >= self.felt(now).rank() {
            self.felt = (emotion, now);
        }
    }

    /// He delivered an order that paid `earned`.
    pub fn earn(&mut self, earned: u64, now: f64) {
        self.feel(Emotion::Happy, now);
        self.gain = Some((earned, now));
    }

    fn felt(&self, now: f64) -> Emotion {
        let (emotion, since) = self.felt;
        if now - since < emotion.seconds() {
            emotion
        } else {
            Emotion::Calm
        }
    }

    /// This frame's face. He sleeps while the menu is `paused`, which only covers what he feels.
    pub fn pose(&mut self, paused: bool, now: f64) -> Pose {
        let emotion = if paused {
            Emotion::Sleep
        } else {
            self.felt(now)
        };
        if emotion != self.shown.0 {
            self.shown = (emotion, now);
        }
        Pose {
            emotion,
            scale: pop((now - self.shown.1) / POP_S),
        }
    }

    /// What the last order paid, how far above him it is and its opacity.
    pub fn gain(&self, now: f64) -> Option<(u64, f32, f32)> {
        let (earned, since) = self.gain?;
        let left = since + Emotion::Happy.seconds() - now;
        let rise = 26.0 + 8.0 * ease_out(((now - since) / RISE_S) as f32);
        (left > 0.0).then(|| (earned, rise, (left / FADE_S).min(1.0) as f32))
    }
}

/// The face's scale at `t`, 0 to 1 and on, of its pop.
fn pop(t: f64) -> f32 {
    let t = t.clamp(0.0, 1.0) as f32;
    if t < 0.6 {
        0.75 + 0.37 * t / 0.6
    } else {
        1.12 - 0.12 * (t - 0.6) / 0.4
    }
}

/// His face, `size` wide, around `c`. The letters of a sleeping one are drawn by `draw_zz`.
pub fn draw(pose: Pose, c: Vec2, size: f32, alpha: f32) {
    let size = size * pose.scale;
    let r = Rect::new(c.x - size / 2.0, c.y - size / 2.0, size, size);
    art::draw_face(pose.emotion, r, alpha);
}

/// The letters over a sleeping face `size` wide around `c`.
pub fn draw_zz(c: Vec2, size: f32) {
    let at = c + size * vec2(0.3, -0.8);
    art::draw_zz(Rect::new(at.x, at.y, 0.5 * size, 0.625 * size));
}

/// His face's width on the map; larger for the great moments.
pub fn mark_size(emotion: Emotion) -> f32 {
    match emotion {
        Emotion::Happy | Emotion::Proud | Emotion::Wow => 35.0,
        _ => 26.0,
    }
}

/// His mark at a screen pixel, the same size at every zoom. The halo means "you".
pub fn draw_mark(c: Vec2, pose: Pose, alpha: f32) {
    let size = mark_size(pose.emotion);
    let grown = size / 26.0;
    draw_circle(c.x, c.y, 21.0 * grown, rgba(style::ACCENT, 0.28 * alpha));
    draw_circle(c.x, c.y, 15.0 * grown, rgba(style::SURFACE, alpha));
    draw(pose, c, size, alpha);
    if pose.emotion == Emotion::Sleep {
        draw_zz(c, size);
    }
}

/// What an order paid him, on a baseline `rise` above him at `c`.
pub fn draw_gain(font: &LabelFont, c: Vec2, (earned, rise, alpha): (u64, f32, f32)) {
    let label = format!("+{earned} €");
    let look = |rgb| Look(ui::TITLE, Weight::Bold, rgba(rgb, alpha));
    let x = pixel::round(c.x - font.measure(&label, ui::TITLE, Weight::Bold) / 2.0);
    let y = pixel::round(c.y - rise);
    for by in HALO {
        ui::text_on(font, &label, x + by.x, y + by.y, look(style::SURFACE));
    }
    ui::text_on(font, &label, x, y, look(style::ACCENT_STRONG));
}

#[cfg(test)]
mod tests {
    use super::*;
    use Emotion::*;

    /// What he shows `after` seconds, when he felt `first` at 10 s and `second` half a second later.
    fn after(first: Emotion, second: Emotion, after: f64) -> Emotion {
        let mut mood = Mood::default();
        mood.feel(first, 10.0);
        mood.feel(second, 10.5);
        mood.pose(false, 10.5 + after).emotion
    }

    #[test]
    fn the_same_or_a_higher_rank_replaces_and_a_lower_one_is_dropped() {
        for (first, second, shown) in [
            (Wink, Worried, Worried),
            (Worried, Wink, Wink),
            (Wink, Happy, Happy),
            (Happy, Proud, Proud),
            (Proud, Happy, Happy),
            (Proud, Wow, Wow),
            (Wow, Happy, Wow),
            (Wow, Wink, Wow),
            (Happy, Worried, Happy),
        ] {
            assert_eq!(after(first, second, 0.1), shown, "{first:?} {second:?}");
        }
    }

    #[test]
    fn an_emotion_ends_after_its_own_time_and_a_dropped_one_never_shows() {
        // The one that replaced starts its own time; the dropped one leaves the other's alone.
        assert_eq!(after(Happy, Happy, 1.4), Happy);
        assert_eq!(after(Happy, Happy, 1.5), Calm);
        assert_eq!(after(Wink, Worried, 0.8), Worried);
        assert_eq!(after(Wink, Worried, 0.9), Calm);
        assert_eq!(after(Happy, Wink, 0.9), Happy);
        assert_eq!(after(Happy, Wink, 1.0), Calm);
        let mut mood = Mood::default();
        assert_eq!(mood.pose(false, 0.0), Pose::CALM);
        mood.feel(Wow, 0.0);
        mood.feel(Wink, 1.5);
        assert_eq!(mood.pose(false, 1.6).emotion, Wink, "wow is over");
    }

    #[test]
    fn the_menu_only_covers_what_he_feels() {
        let mut mood = Mood::default();
        mood.feel(Happy, 1.0);
        assert_eq!(mood.pose(true, 1.1).emotion, Sleep);
        assert_eq!(mood.pose(true, 1.1).awake(), Pose::CALM);
        assert_eq!(mood.pose(false, 1.2).emotion, Happy);
        assert_eq!(mood.pose(true, 9.0).emotion, Sleep);
        assert_eq!(mood.pose(false, 9.1).emotion, Calm);
    }

    #[test]
    fn a_face_pops_when_it_changes() {
        assert_eq!(pop(0.0), 0.75);
        assert!((pop(0.6) - 1.12).abs() < 1e-6);
        assert_eq!(pop(1.0), 1.0);
        let mut mood = Mood::default();
        mood.feel(Happy, 1.0);
        assert_eq!(mood.pose(false, 1.0).scale, 0.75);
        assert_eq!(mood.pose(false, 1.5), Pose::still(Happy));
        mood.feel(Happy, 1.5);
        assert_eq!(mood.pose(false, 1.5), Pose::still(Happy), "no change");
        assert_eq!(mood.pose(false, 9.0).scale, 0.75, "back to calm");
    }

    #[test]
    fn what_a_goal_paid_rises_over_him_and_fades() {
        let mut mood = Mood::default();
        assert_eq!(mood.gain(0.0), None);
        mood.earn(18, 0.0);
        mood.feel(Wow, 0.0);
        assert_eq!(mood.gain(0.0), Some((18, 26.0, 1.0)));
        assert_eq!(mood.gain(0.6), Some((18, 34.0, 1.0)));
        let (_, rise, alpha) = mood.gain(1.4).unwrap();
        assert!(rise == 34.0 && (alpha - 0.5).abs() < 1e-6);
        assert_eq!(mood.gain(1.5), None);
    }
}
