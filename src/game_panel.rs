//! The player's bar, top centre, shown once he has spawned: the Shop button with a badge that counts
//! the items he can afford, the money, the goal ("near" or "in", its name, the route's distance and
//! time left, and a progress line), and the Follow and Path toggles; a warning sign after the money
//! while the last save has failed. On an arrival it opens to 72 px for about a second and says what
//! he earned, or at a shop what he received. Drawn by hand with the label font (Cyrillic street
//! names). The settings are saved to `settings.json` in the working directory whenever they change.

use macroquad::prelude::*;
use osm_walker::style::{self, hex, rgba};
use osm_walker::walker::{GoalKind, Walker, distance_text, time_text};
use serde_json::Value;

use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::ui::{self, BODY, CAPTION, Icon, Look, MARGIN, Measure, TITLE, Tip, ease_out, lerp};

const SETTINGS_PATH: &str = "settings.json";
const MAX_W: f32 = 560.0;
/// One row of text and the progress line; an arrival, and a bar under `TWO_ROWS_W`, has two.
const REST_H: f32 = 48.0;
const OPEN_H: f32 = 72.0;
const TWO_ROWS_W: f32 = 480.0;
/// With less room than this the goal hides.
const GOAL_MIN_W: f32 = 104.0;
/// The money's left edge.
const MONEY_X: f32 = 56.0;
/// The Shop button's side, and its gap to the bar's edges.
const SHOP: f32 = 40.0;
const SHOP_INSET: f32 = 4.0;
/// The toggles, drawn and hit.
const TOGGLE: f32 = 32.0;
const NO_GOAL: &str = "No goal";
const FINDING: &str = "Finding route…";
const ARRIVED: &str = "Arrived";
/// Where the text after the check mark starts.
const ARRIVED_X: f32 = 24.0;
pub const SAVE_FAILED: &str = "Could not save";
/// How far the warning sign pushes the goal right.
const WARNING_W: f32 = 24.0;

/// Seconds the bar takes to open, stays on the reached goal in all, and takes to close.
const OPEN_S: f64 = 0.2;
const HOLD_S: f64 = 1.2;
const CLOSE_S: f64 = 0.15;
/// Seconds the money's digits roll for.
const ROLL_S: f64 = 0.7;

/// What the camera does once the player has spawned.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Camera {
    /// Centred on the player; drag does not pan, the wheel zooms around him.
    Follow,
    /// Stays put; drag pans, the wheel zooms around the cursor.
    Free,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub show_path: bool,
    pub camera: Camera,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_path: true,
            camera: Camera::Follow,
        }
    }
}

/// The settings file's text; each missing or bad key falls back to its default.
pub fn parse_settings(text: &str) -> Settings {
    let json: Value = serde_json::from_str(text).unwrap_or_default();
    Settings {
        show_path: json["show_path"].as_bool().unwrap_or(true),
        camera: if json["camera"] == "free" {
            Camera::Free
        } else {
            Camera::Follow
        },
    }
}

pub fn settings_json(settings: Settings) -> String {
    let camera = match settings.camera {
        Camera::Follow => "follow",
        Camera::Free => "free",
    };
    let json = serde_json::json!({ "camera": camera, "show_path": settings.show_path });
    format!("{json:#}\n")
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelText {
    /// How the goal's name relates to it: "near", "in", or empty when it is the goal's own.
    pub word: &'static str,
    /// The goal's street, place or lat/lon; `None` with no goal.
    pub goal: Option<String>,
    /// The distance and time left; `None` while searching (or with no goal).
    pub route: Option<(String, String)>,
    /// The share of the way behind him, 0 to 1.
    pub progress: f64,
}

pub fn text(walker: &Walker) -> PanelText {
    let goal = walker.goal_name();
    PanelText {
        word: match goal.map(|g| g.kind) {
            None | Some(GoalKind::At) => "",
            Some(GoalKind::Near) => "near",
            Some(GoalKind::In) => "in",
        },
        goal: goal.map(|g| g.name.clone()),
        route: walker
            .remaining_m()
            .map(|m| (distance_text(m), format!(" · {}", time_text(m)))),
        progress: walker.progress(),
    }
}

/// The bar's place, open: top centre, left of the Debug `pill` when there is one. Nothing else
/// moves or resizes it.
pub fn bar_rect(screen: Vec2, pill: Option<Rect>) -> Rect {
    let limit = pill.map_or(screen.x - MARGIN, |pill| pill.x - 8.0);
    let w = MAX_W.min(limit - MARGIN);
    let x = ((screen.x - w) / 2.0).min(limit - w).round();
    Rect::new(x, MARGIN, w, OPEN_H)
}

/// Where the goal goes on the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
struct GoalColumn {
    left: f32,
    right: f32,
    /// The width the goal's name is cut to.
    name_w: f32,
    /// Whether the name is longer than that.
    cut: bool,
}

/// Where the bar's parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
struct BarLayout {
    /// The bar as drawn now, between resting and open.
    bar: Rect,
    /// Whether the distance and time have a second row.
    two_rows: bool,
    shop: Rect,
    /// The warning sign's hover area, while the last save has failed.
    warning: Option<Rect>,
    /// `None` without room for it.
    goal: Option<GoalColumn>,
    follow: Rect,
    path: Rect,
}

fn money_text(money: u64) -> String {
    format!("{money} €")
}

/// How far the word before the name pushes it right.
fn word_width(word: &str, measure: Measure) -> f32 {
    if word.is_empty() {
        0.0
    } else {
        measure(word, BODY, Weight::Regular) + 8.0
    }
}

/// Lays the bar out at `rect` (`bar_rect`), `open` (0 to 1) of the way from resting to open.
fn layout(
    rect: Rect,
    money: u64,
    save_failed: bool,
    t: &PanelText,
    open: f32,
    measure: Measure,
) -> BarLayout {
    let two_rows = rect.w < TWO_ROWS_W;
    let money_w = |s: &str| measure(s, TITLE, Weight::Bold);
    let slot = money_w(ui::SCORE_SAMPLE)
        .max(money_w(&money_text(money)))
        .ceil();
    let money_end = rect.x + MONEY_X + slot;
    let warning = save_failed.then(|| Rect::new(money_end + 4.0, rect.y + 12.0, 24.0, 24.0));
    let left = money_end + 25.0 + if save_failed { WARNING_W } else { 0.0 };
    let right = rect.right() - 92.0;
    let goal = (right - left >= GOAL_MIN_W).then(|| {
        let figures_w = |distance: &str, time: &str| {
            measure(distance, BODY, Weight::SemiBold) + measure(time, BODY, Weight::Regular)
        };
        let actual = match &t.route {
            Some((distance, time)) => figures_w(distance, time),
            None => measure(FINDING, BODY, Weight::Regular),
        };
        let figures = 12.0 + figures_w("00.00 km", " · 00 min").max(actual).ceil();
        let beside = if two_rows { 0.0 } else { figures };
        let name_w = right - left - word_width(t.word, measure) - beside;
        let full = t.goal.as_deref().unwrap_or_default();
        GoalColumn {
            left,
            right,
            name_w,
            cut: measure(full, TITLE, Weight::SemiBold) > name_w,
        }
    });
    let h = match goal {
        None => REST_H,
        Some(_) if two_rows => OPEN_H,
        Some(_) => REST_H + (OPEN_H - REST_H) * open,
    };
    let toggle = |x: f32| Rect::new(x, rect.y + 8.0, TOGGLE, TOGGLE);
    BarLayout {
        bar: Rect { h, ..rect },
        two_rows,
        shop: Rect::new(rect.x + SHOP_INSET, rect.y + SHOP_INSET, SHOP, SHOP),
        warning,
        goal,
        follow: toggle(rect.right() - 80.0),
        path: toggle(rect.right() - 40.0),
    }
}

/// What reaching a goal brought him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrived {
    /// Euros it paid.
    Goal { earned: u64 },
    /// `received` items from his cart; a goal now pays `per_goal` euros.
    Shop { received: usize, per_goal: u64 },
}

/// The opened bar's second row, `w` wide: what happened, then the euros and what they are at the
/// right (empty for none).
fn arrival_row(arrived: Arrived, w: f32, measure: Measure) -> (String, String, &'static str) {
    let (received, per_goal) = match arrived {
        Arrived::Goal { earned } => return (ARRIVED.to_string(), format!("+{earned} €"), ""),
        Arrived::Shop { received: 0, .. } => {
            return ("Nothing to pick up".to_string(), String::new(), "");
        }
        Arrived::Shop { received, per_goal } => (received, per_goal),
    };
    let left = match received {
        1 => "1 item received".to_string(),
        n => format!("{n} items received"),
    };
    let (money, unit) = (money_text(per_goal), " per goal");
    let left_w = measure(&left, BODY, Weight::SemiBold);
    let free = w - ARRIVED_X - left_w - 12.0 - measure(&money, TITLE, Weight::Bold);
    if free >= measure(unit, BODY, Weight::Regular) {
        (left, money, unit)
    } else if free >= 0.0 {
        (left, money, "")
    } else {
        (left, String::new(), "")
    }
}

/// The Shop button's badge: its text, and its rect beside the button's top right corner.
fn badge(affordable: usize, shop: Rect, measure: Measure) -> Option<(String, Rect)> {
    let label = match affordable {
        0 => return None,
        1..=99 => affordable.to_string(),
        _ => "99+".to_string(),
    };
    let w = (measure(&label, CAPTION, Weight::SemiBold) + 8.0)
        .ceil()
        .max(16.0);
    let r = Rect::new(shop.right() + 6.0 - w, shop.y - 3.0, w, 16.0);
    Some((label, r))
}

/// The last time he reached a goal, by `get_time`.
struct Arrival {
    since: f64,
    /// How far open the bar already was then.
    from: f32,
    /// The goal he reached, as the bar last showed it.
    text: PanelText,
    arrived: Arrived,
    /// The euros whose digits roll in.
    rolls: u64,
}

impl Arrival {
    /// How far open and tinted the bar is, 0 to 1.
    fn open(&self, now: f64) -> f32 {
        let age = now - self.since;
        if age < HOLD_S {
            let share = ease_out((age / OPEN_S) as f32);
            self.from + (1.0 - self.from) * share
        } else {
            1.0 - ease_out(((age - HOLD_S) / CLOSE_S) as f32)
        }
    }
}

pub struct GamePanel {
    pub settings: Settings,
    /// The last save failed, whoever started it.
    pub save_failed: bool,
    /// The settings last read from or written to the settings file.
    saved: Settings,
    /// Where the bar was last laid out; `None` while hidden.
    layout: Option<BarLayout>,
    arrival: Option<Arrival>,
}

impl GamePanel {
    pub fn load() -> Self {
        let settings = std::fs::read_to_string(SETTINGS_PATH)
            .map(|text| parse_settings(&text))
            .unwrap_or_default();
        GamePanel::new(settings)
    }

    fn new(settings: Settings) -> Self {
        GamePanel {
            settings,
            save_failed: false,
            saved: settings,
            layout: None,
            arrival: None,
        }
    }

    /// He reached the goal that `text` (from before he did) shows.
    pub fn arrive(&mut self, now: f64, text: PanelText, arrived: Arrived) {
        self.arrival = Some(Arrival {
            since: now,
            from: self.open(now),
            text,
            arrived,
            rolls: match arrived {
                Arrived::Goal { earned } => earned,
                Arrived::Shop { .. } => 0,
            },
        });
    }

    /// He spent money or got some back: it shows at once, with no digits rolling.
    pub fn end_roll(&mut self) {
        if let Some(arrival) = &mut self.arrival {
            arrival.rolls = 0;
        }
    }

    /// The Shop button; `None` while the bar is hidden.
    pub fn shop_button(&self) -> Option<Rect> {
        self.layout.map(|l| l.shop)
    }

    fn open(&self, now: f64) -> f32 {
        self.arrival.as_ref().map_or(0.0, |a| a.open(now))
    }

    /// The reached goal's text, while the bar holds it.
    fn held(&self, now: f64) -> Option<&PanelText> {
        let arrival = self.arrival.as_ref()?;
        (now - arrival.since < HOLD_S).then_some(&arrival.text)
    }

    /// Over the bar, so the map should ignore the mouse.
    pub fn is_mouse_over(&self, mouse: Vec2) -> bool {
        self.layout.is_some_and(|l| l.bar.contains(mouse))
    }

    /// A left press on a toggle flips it.
    pub fn input(&mut self, press: Vec2) {
        let Some(l) = self.layout else {
            return;
        };
        if l.path.contains(press) {
            self.settings.show_path = !self.settings.show_path;
        }
        if l.follow.contains(press) {
            self.settings.camera = match self.settings.camera {
                Camera::Follow => Camera::Free,
                Camera::Free => Camera::Follow,
            };
        }
    }

    /// Lays the bar out at `rect` (`bar_rect`), or hides it without a `player`: his money and text.
    pub fn layout(
        &mut self,
        rect: Rect,
        player: Option<(u64, &PanelText)>,
        now: f64,
        measure: Measure,
    ) {
        self.layout = player.map(|(money, text)| {
            let text = self.held(now).unwrap_or(text);
            layout(rect, money, self.save_failed, text, self.open(now), measure)
        });
    }

    /// Draws at the last layout (`mouse` for hover), then saves the settings if they changed.
    /// `affordable` is how many items he can buy, and `shop_open` whether the shop card is open.
    /// Returns the tooltip under the mouse.
    pub fn draw(
        &mut self,
        money: u64,
        text: &PanelText,
        (affordable, shop_open): (usize, bool),
        now: f64,
        font: &LabelFont,
        mouse: Vec2,
    ) -> Option<Tip> {
        let tip = self.layout.and_then(|l| {
            let held = self.held(now);
            let (text, open) = (held.unwrap_or(text), self.open(now));
            ui::filled_card(
                l.bar,
                lerp(hex(style::SURFACE), hex(style::ACCENT_TINT), open),
            );
            let rolled = self.arrival.as_ref().map(|a| (now - a.since) / ROLL_S);
            let rolls = self.arrival.as_ref().map_or(0, |a| a.rolls);
            let rolled = rolled.unwrap_or(1.0) as f32;
            draw_shop_button(font, l.shop, affordable, shop_open, mouse, open);
            draw_money(font, l.bar, (money, rolls), rolled, open);
            if let Some(warning) = l.warning {
                ui::icon(Icon::Warning, warning.center(), hex(style::TEXT));
            }
            if let Some(goal) = l.goal {
                let arrived = self.arrival.as_ref().map(|a| a.arrived);
                draw_goal(font, &l, goal, text, (held.is_some(), arrived), open);
            }
            let follow = self.settings.camera == Camera::Follow;
            draw_toggle(l.follow, Icon::Follow, follow, mouse, open);
            draw_toggle(l.path, Icon::Path, self.settings.show_path, mouse, open);
            tip_at(&l, text, affordable, mouse)
        });
        if self.settings != self.saved {
            self.saved = self.settings;
            if let Err(error) = std::fs::write(SETTINGS_PATH, settings_json(self.settings)) {
                eprintln!("could not save {SETTINGS_PATH}: {error}");
            }
        }
        tip
    }
}

/// The tooltip for what is under `mouse`, 4 below the bar: a button's name, the failed save,
/// or a cut goal name.
fn tip_at(l: &BarLayout, t: &PanelText, affordable: usize, mouse: Vec2) -> Option<Tip> {
    let tip = |x: f32, label: &str| Tip {
        at: vec2(x, l.bar.bottom() - 16.0),
        label: label.to_string(),
    };
    if l.shop.contains(mouse) {
        let label = match affordable {
            0 => "Shop".to_string(),
            1 => "Shop: 1 item you can afford".to_string(),
            n => format!("Shop: {n} items you can afford"),
        };
        return Some(tip(l.shop.center().x, &label));
    }
    if l.follow.contains(mouse) {
        return Some(tip(l.follow.center().x, "Follow"));
    }
    if l.path.contains(mouse) {
        return Some(tip(l.path.center().x, "Path"));
    }
    if let Some(warning) = l.warning.filter(|r| r.contains(mouse)) {
        return Some(tip(warning.center().x, SAVE_FAILED));
    }
    let g = l.goal.filter(|g| g.cut)?;
    let column = Rect::new(g.left, l.bar.y, g.right - g.left, REST_H);
    let name = t.goal.as_deref().filter(|_| column.contains(mouse))?;
    Some(tip(column.center().x, name))
}

/// The digits of `money`, each with the one it replaced when he `earned` the last of it and that
/// differs (a space for none).
fn digits(money: u64, earned: u64) -> Vec<(char, Option<char>)> {
    let new = money.to_string();
    let old = format!("{:>1$}", money.saturating_sub(earned), new.len());
    new.chars()
        .zip(old.chars())
        .map(|(new, old)| (new, (new != old).then_some(old)))
        .collect()
}

/// The money, its digits `rolled` (0 to 1 and on) of their time from the amount before he
/// `earned` the last of it.
fn draw_money(font: &LabelFont, bar: Rect, (money, earned): (u64, u64), rolled: f32, open: f32) {
    let (x, line) = (bar.x + MONEY_X, bar.y + 30.0);
    let ink = |rgb| lerp(hex(rgb), hex(style::ACCENT_STRONG), open);
    let look = |color| Look(TITLE, Weight::Bold, color);
    let amount = money.to_string();
    let w = |s: &str| font.measure(s, TITLE, Weight::Bold);
    if rolled < 1.0 {
        let k = ease_out(rolled);
        let mut x = x;
        for (new, old) in digits(money, earned) {
            let new = new.to_string();
            let faded = |a| {
                look(Color {
                    a,
                    ..ink(style::TEXT)
                })
            };
            if let Some(old) = old {
                ui::text_on(font, &old.to_string(), x, line - 16.0 * k, faded(1.0 - k));
                ui::text_on(font, &new, x, line + 16.0 * (1.0 - k), faded(k));
            } else {
                ui::text_on(font, &new, x, line, faded(1.0));
            }
            x += w(&new);
        }
    } else {
        ui::text_on(font, &amount, x, line, look(ink(style::TEXT)));
    }
    let euro_x = x + w(&amount) + w(" ");
    ui::text_on(font, "€", euro_x, line, look(ink(style::TEXT_SUBTLE)));
}

/// The divider, the goal's name, figures and progress, and on an arrival, while `held`, what it
/// brought him.
fn draw_goal(
    font: &LabelFont,
    l: &BarLayout,
    g: GoalColumn,
    t: &PanelText,
    (held, arrived): (bool, Option<Arrived>),
    open: f32,
) {
    let (y, first, second) = (l.bar.y, l.bar.y + 25.0, l.bar.y + 61.0);
    let line = pixel::round_rect(Rect::new(g.left - 13.0, y + 12.0, 1.0, 24.0));
    let hairline = hex(style::HAIRLINE);
    draw_rectangle(line.x, line.y, pixel::hairline(), line.h, hairline);

    let done = if held { 1.0 } else { t.progress as f32 };
    let parts = [(done, style::ACCENT), (1.0 - done, style::HAIRLINE)];
    ui::progress(Rect::new(g.left, y + 34.0, g.right - g.left, 4.0), &parts);

    // Draws `s` ending at `right`; returns where it starts.
    let ending = |s: &str, right: f32, line: f32, look: Look| {
        let x = right - font.measure(s, look.0, look.1);
        ui::text_on(font, s, x, line, look);
        x
    };
    let Some(name) = &t.goal else {
        ui::text_on(font, NO_GOAL, g.left, first, ui::body(style::TEXT_MUTED));
        return;
    };
    let subtle = ui::body(style::TEXT_SUBTLE);
    ui::text_on(font, t.word, g.left, first, subtle);
    let name_x = g.left + word_width(t.word, &font.measurer());
    let measure = |s: &str| font.measure(s, TITLE, Weight::SemiBold);
    let name = ui::ellipsize(name, g.name_w, &measure);
    let look = Look(TITLE, Weight::SemiBold, hex(style::TEXT));
    ui::text_on(font, &name, name_x, first, look);

    // It comes in once the bar has room for it.
    let reward = (2.0 * open - 1.0).max(0.0);
    if let Some(arrived) = arrived.filter(|_| reward > 0.0) {
        let c = vec2(g.left + 8.0, y + 56.0);
        draw_circle(c.x, c.y, 8.0, rgba(style::ACCENT, reward));
        ui::icon(Icon::Check, c, rgba(style::SURFACE, reward));
        let ink = rgba(style::ACCENT_STRONG, reward);
        let look = Look(BODY, Weight::SemiBold, ink);
        let (left, money, unit) = arrival_row(arrived, g.right - g.left, &font.measurer());
        ui::text_on(font, &left, g.left + ARRIVED_X, second, look);
        let unit_x = ending(unit, g.right, second, Look(BODY, Weight::Regular, ink));
        ending(&money, unit_x, second, Look(TITLE, Weight::Bold, ink));
    }

    if held || (l.two_rows && reward > 0.0) {
        return;
    }
    let line = if l.two_rows { second } else { first };
    if let Some((distance, time)) = &t.route {
        let time_x = ending(time, g.right, line, subtle);
        ending(distance, time_x, line, ui::strong(style::TEXT));
    } else {
        ending(FINDING, g.right, line, ui::body(style::TEXT_MUTED));
    }
}

/// The Shop button and its badge; `open` is how far the bar is tinted.
fn draw_shop_button(
    font: &LabelFont,
    r: Rect,
    affordable: usize,
    shop_open: bool,
    mouse: Vec2,
    open: f32,
) {
    let ink = if shop_open {
        // As a toggle's, the fill turns white on a tinted bar.
        let fill = lerp(hex(style::ACCENT_TINT), hex(style::SURFACE), open);
        ui::bordered(r, ui::PILL_RADIUS, fill, style::ACCENT);
        style::ACCENT_STRONG
    } else {
        let fill = if r.contains(mouse) {
            style::ACCENT_STRONG
        } else {
            style::ACCENT
        };
        ui::rounded_rect(r, ui::PILL_RADIUS, hex(fill));
        style::SURFACE
    };
    ui::shop_icon(r.center(), hex(ink), 1.5);
    if let Some((label, badge)) = badge(affordable, r, &font.measurer()) {
        ui::rounded_rect(ui::inset(badge, -1.5), 9.5, hex(style::SURFACE));
        ui::rounded_rect(badge, 8.0, hex(style::TEXT));
        let look = Look(CAPTION, Weight::SemiBold, hex(style::SURFACE));
        ui::text_centred(font, &label, badge, look);
    }
}

fn draw_toggle(r: Rect, icon: Icon, on: bool, mouse: Vec2, open: f32) {
    let hovered = r.contains(mouse);
    if on {
        // On a tinted bar the fill turns white, so it still shows.
        let fill = lerp(hex(style::ACCENT_TINT), hex(style::SURFACE), open);
        if hovered {
            ui::bordered(r, ui::CONTROL_RADIUS, fill, style::ACCENT);
        } else {
            ui::rounded_rect(r, ui::CONTROL_RADIUS, fill);
        }
    } else if hovered {
        ui::rounded_rect(r, ui::CONTROL_RADIUS, hex(style::TRACK));
    }
    let ink = if on {
        style::ACCENT_STRONG
    } else {
        style::TEXT_MUTED
    };
    ui::icon(icon, r.center(), hex(ink));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, tests::noto_measure};
    use osm_walker::cell::{Cell, RoadClass, Way, node_id};
    use osm_walker::graph::{StreetGraph, distance_m, node_world};
    use osm_walker::pathfind::CellState;
    use osm_walker::walker::State;

    fn settings(show_path: bool, camera: Camera) -> Settings {
        Settings { show_path, camera }
    }

    #[test]
    fn settings_round_trip_with_both_keys() {
        for show_path in [true, false] {
            for camera in [Camera::Follow, Camera::Free] {
                let s = settings(show_path, camera);
                assert_eq!(parse_settings(&settings_json(s)), s);
            }
        }
        assert_eq!(
            settings_json(settings(false, Camera::Free)),
            "{\n  \"camera\": \"free\",\n  \"show_path\": false\n}\n"
        );
        assert_eq!(
            settings_json(Settings::default()),
            "{\n  \"camera\": \"follow\",\n  \"show_path\": true\n}\n"
        );
    }

    #[test]
    fn each_settings_key_falls_back_on_its_own() {
        let default = Settings::default();
        assert_eq!(default, settings(true, Camera::Follow));
        for bad in ["", "{", "[]", "null", "{}", r#"{"other":false}"#] {
            assert_eq!(parse_settings(bad), default, "{bad}");
        }
        // The old file, with only `show_path`.
        assert_eq!(
            parse_settings(r#"{"show_path":false}"#),
            settings(false, Camera::Follow)
        );
        // A bad key keeps the good one.
        assert_eq!(
            parse_settings(r#"{"camera":"free","show_path":0}"#),
            settings(true, Camera::Free)
        );
        for camera in [r#""Free""#, r#""orbit""#, "1", "null", "true"] {
            let text = format!(r#"{{"camera":{camera},"show_path":false}}"#);
            assert_eq!(
                parse_settings(&text),
                settings(false, Camera::Follow),
                "{text}"
            );
        }
    }

    const LONG: &str = "бул. Княгиня Мария Луиза и още нещо";

    fn walking(word: &'static str, name: &str) -> PanelText {
        PanelText {
            word,
            goal: Some(name.to_string()),
            route: Some(("1.07 km".to_string(), " · 2 min".to_string())),
            progress: 0.5,
        }
    }

    /// The Debug pill, 83 wide in the real font.
    fn pill(screen: Vec2) -> Rect {
        Rect::new(screen.x - 95.0, 12.0, 83.0, 32.0)
    }

    /// The bar's place in debug builds.
    fn place(screen: Vec2) -> Rect {
        bar_rect(screen, Some(pill(screen)))
    }

    fn laid_out(width: f32, money: u64, open: f32) -> BarLayout {
        let t = walking("near", LONG);
        layout(
            place(vec2(width, 600.0)),
            money,
            false,
            &t,
            open,
            &noto_measure,
        )
    }

    #[test]
    fn layouts_are_pinned() {
        // Window width; the bar's x, width and resting height; the goal's left edge with up to
        // 999 € and with 12345 €, and its right one; the toggles.
        for (width, (x, w, h), lefts, right, follow, path) in [
            (
                800.0,
                (120.0, 560.0, 48.0),
                [245.0, 264.0],
                588.0,
                600.0,
                640.0,
            ),
            (
                700.0,
                (37.0, 560.0, 48.0),
                [162.0, 181.0],
                505.0,
                517.0,
                557.0,
            ),
            (
                595.0,
                (12.0, 480.0, 48.0),
                [137.0, 156.0],
                400.0,
                412.0,
                452.0,
            ),
            (
                594.0,
                (12.0, 479.0, 72.0),
                [137.0, 156.0],
                399.0,
                411.0,
                451.0,
            ),
            (
                480.0,
                (12.0, 365.0, 72.0),
                [137.0, 156.0],
                285.0,
                297.0,
                337.0,
            ),
        ] {
            for (money, left) in [(0, lefts[0]), (999, lefts[0]), (12345, lefts[1])] {
                let case = format!("{width} wide, {money} €");
                let l = laid_out(width, money, 0.0);
                assert_eq!(l.bar, Rect::new(x, 12.0, w, h), "{case}");
                let goal = l.goal.expect("a goal column");
                assert_eq!((goal.left, goal.right), (left, right), "{case}");
                assert_eq!(l.follow, Rect::new(follow, 20.0, 32.0, 32.0), "{case}");
                assert_eq!(l.path, Rect::new(path, 20.0, 32.0, 32.0), "{case}");
                assert_eq!(l.two_rows, h == 72.0, "{case}");
                let open = laid_out(width, money, 1.0);
                assert_eq!(open.bar, place(vec2(width, 600.0)), "{case}");
                assert_eq!((open.goal, open.follow), (l.goal, l.follow), "{case}");
            }
        }
        // Without a pill it is centred, down to the margins.
        let bar = |w| bar_rect(vec2(w, 600.0), None);
        assert_eq!(bar(800.0), Rect::new(120.0, 12.0, 560.0, 72.0));
        assert_eq!(bar(480.0), Rect::new(12.0, 12.0, 456.0, 72.0));
    }

    #[test]
    fn the_bar_keeps_its_place_at_every_width() {
        for width in 480..=1300 {
            let screen = vec2(width as f32, 600.0);
            let rect = place(screen);
            let clear = rect.right() + 8.0 <= pill(screen).x;
            assert!(rect.x >= 12.0 && clear, "{width}");
            let none = PanelText {
                word: "",
                goal: None,
                route: None,
                progress: 0.0,
            };
            for t in [walking("near", LONG), walking("", "ул. А"), none] {
                for money in [0, 12345] {
                    for save_failed in [false, true] {
                        let l = layout(rect, money, save_failed, &t, 0.0, &noto_measure);
                        assert_eq!((l.bar.x, l.bar.w), (rect.x, rect.w), "{width}");
                        let goal = l.goal.expect("a goal column");
                        assert!(goal.right - goal.left >= 104.0, "{width}: {goal:?}");
                        assert!(goal.right + 12.0 <= l.follow.x, "{width}");
                        assert!(l.follow.right() + 8.0 <= l.path.x, "{width}");
                    }
                }
            }
        }
        // Far narrower there is no goal, and an arrival does not open the bar.
        let narrow = laid_out(360.0, 0, 1.0);
        assert_eq!((narrow.goal, narrow.bar.h), (None, 48.0));
    }

    #[test]
    fn a_long_name_is_cut_and_has_a_tooltip() {
        let screen = vec2(800.0, 600.0);
        let at = |t: &PanelText, mouse| {
            let l = layout(place(screen), 12345, false, t, 0.0, &noto_measure);
            (l.goal.unwrap(), tip_at(&l, t, 3, mouse))
        };
        let on_name = vec2(300.0, 28.0);
        let (goal, tip) = at(&walking("near", LONG), on_name);
        assert!(goal.cut && goal.name_w > 150.0, "{goal:?}");
        let tip = tip.expect("the full name");
        assert_eq!((tip.label.as_str(), tip.at.y), (LONG, 44.0));
        let (goal, tip) = at(&walking("", "ул. А"), on_name);
        assert!(!goal.cut && tip.is_none());

        let label = |mouse| at(&walking("near", LONG), mouse).1.map(|tip| tip.label);
        assert_eq!(label(vec2(616.0, 36.0)).as_deref(), Some("Follow"));
        assert_eq!(label(vec2(656.0, 36.0)).as_deref(), Some("Path"));
        for elsewhere in [vec2(200.0, 28.0), vec2(636.0, 36.0), vec2(300.0, 100.0)] {
            assert_eq!(label(elsewhere), None, "{elsewhere}");
        }
        // Longer figures than their slot take the name's room instead of running into it.
        let mut far = walking("near", LONG);
        far.route = Some(("1234.56 km".to_string(), " · 2058 min".to_string()));
        assert!(at(&far, on_name).0.name_w < at(&walking("near", LONG), on_name).0.name_w);
    }

    #[test]
    fn a_failed_save_shows_a_sign_that_moves_only_the_goal() {
        let t = walking("near", LONG);
        // Window width, money; the sign's centre, the goal's left edge without and with the sign.
        for (width, money, sign, left) in [
            (800.0, 40, 236.0, [245.0, 269.0]),
            (800.0, 12345, 255.0, [264.0, 288.0]),
            (480.0, 12345, 147.0, [156.0, 180.0]),
        ] {
            let rect = place(vec2(width, 600.0));
            let [fine, failed] =
                [false, true].map(|failed| layout(rect, money, failed, &t, 0.0, &noto_measure));
            let case = format!("{width} wide, {money} €");
            assert_eq!(fine.warning, None, "{case}");
            let warning = failed.warning.expect("a sign");
            assert_eq!(warning.center(), vec2(sign, 36.0), "{case}");
            let goals = [fine, failed].map(|l| l.goal.expect("a goal column"));
            assert_eq!(goals.map(|g| g.left), left, "{case}");
            assert_eq!(goals[0].right, goals[1].right, "{case}");
            assert_eq!((fine.bar, fine.follow), (failed.bar, failed.follow));

            let tip = tip_at(&failed, &t, 0, warning.center()).expect("a tooltip");
            assert_eq!((tip.label.as_str(), tip.at.x), (SAVE_FAILED, sign));
            assert_eq!(tip_at(&fine, &t, 0, vec2(sign, 36.0)), None, "{case}");
        }
        // It shows without room for the goal, and a press on it does nothing.
        let mut panel = GamePanel::new(Settings::default());
        panel.save_failed = true;
        let narrow = place(vec2(360.0, 600.0));
        panel.layout(narrow, Some((0, &t)), 0.0, &noto_measure);
        let l = panel.layout.expect("a bar");
        assert_eq!(l.goal, None);
        panel.input(l.warning.expect("a sign").center());
        assert_eq!(panel.settings, Settings::default());
    }

    #[cfg(debug_assertions)]
    #[test]
    fn all_chrome_stays_on_screen_and_apart() {
        for screen in [vec2(800.0, 600.0), vec2(480.0, 360.0)] {
            let c = corners(screen, &noto_measure, Some("60 fps · z15.00"));
            let bar = place(screen);
            let window = crate::debug_ui::window_rect(
                screen,
                f32::MAX,
                &crate::debug_ui::Chrome {
                    pill: pill(screen),
                    bar,
                    attribution: c.attribution,
                },
            );
            for debug in [pill(screen), window] {
                let rects = [bar, debug, c.attribution];
                for (i, a) in rects.iter().enumerate() {
                    assert!(
                        a.x >= 0.0 && a.y >= 0.0 && a.right() <= screen.x && a.bottom() <= screen.y,
                        "{a:?}"
                    );
                    for b in &rects[i + 1..] {
                        let near = ui::inset(*a, -7.9).overlaps(b);
                        assert!(!near, "{a:?} {b:?} at {screen}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_press_changes_only_its_own_setting() {
        let (follow, path) = (vec2(616.0, 36.0), vec2(656.0, 36.0));
        // The Shop button, the money, the name, the gap between the toggles, and beside and under
        // the resting bar.
        let nothing = [
            vec2(140.0, 28.0),
            vec2(200.0, 28.0),
            vec2(300.0, 28.0),
            vec2(636.0, 36.0),
            vec2(110.0, 28.0),
            vec2(616.0, 66.0),
        ];
        let mut panel = GamePanel::new(Settings::default());
        // Hidden: nothing to press.
        for at in nothing.into_iter().chain([follow, path]) {
            panel.input(at);
            assert_eq!(panel.settings, Settings::default());
        }
        let rect = place(vec2(800.0, 600.0));
        let t = walking("", "бул. Витоша");
        panel.layout(rect, Some((0, &t)), 0.0, &noto_measure);
        let mut press = |at, want| {
            panel.input(at);
            assert_eq!(panel.settings, want, "{at}");
        };
        press(follow, settings(true, Camera::Free));
        press(path, settings(false, Camera::Free));
        press(follow, settings(false, Camera::Follow));
        press(path, settings(true, Camera::Follow));
        for at in nothing {
            press(at, settings(true, Camera::Follow));
        }
        // The input never saves; only `draw` does.
        assert_eq!(panel.saved, Settings::default());
        assert!(panel.is_mouse_over(follow) && panel.is_mouse_over(vec2(300.0, 28.0)));
        assert!(!panel.is_mouse_over(vec2(300.0, 66.0)));
        panel.layout(rect, None, 0.0, &noto_measure);
        assert!(!panel.is_mouse_over(follow));
    }

    const PAID: Arrived = Arrived::Goal { earned: 10 };

    #[test]
    fn an_arrival_opens_the_bar_and_holds_the_reached_goal() {
        let mut panel = GamePanel::new(Settings::default());
        assert_eq!((panel.open(3.0), panel.held(3.0)), (0.0, None));
        let (first, second) = (walking("", "ул. А"), walking("near", "ул. Б"));
        panel.arrive(10.0, first.clone(), PAID);
        assert_eq!(panel.open(10.0), 0.0);
        let opening = [10.05, 10.1, 10.15].map(|now| panel.open(now));
        assert!(opening.is_sorted() && opening[0] > 0.0, "{opening:?}");
        assert_eq!(panel.open(10.6), 1.0);
        assert_eq!(panel.held(11.19), Some(&first));
        assert_eq!(panel.held(11.21), None);
        let closing = panel.open(11.25);
        assert!(closing > 0.0 && closing < 1.0, "{closing}");
        assert_eq!((panel.open(11.36), panel.open(99.0)), (0.0, 0.0));

        // The next arrival opens it again; one while it is open keeps it so for 1.2 s more.
        panel.arrive(20.0, first, PAID);
        assert_eq!(panel.open(20.0), 0.0);
        panel.arrive(20.5, second.clone(), PAID);
        assert_eq!((panel.open(20.5), panel.open(21.6)), (1.0, 1.0));
        assert_eq!(panel.held(21.6), Some(&second));
        assert_eq!(panel.open(21.86), 0.0);

        // One while it closes opens it again from where it is.
        panel.arrive(30.0, second.clone(), PAID);
        let closing = panel.open(31.25);
        panel.arrive(31.25, second, PAID);
        assert_eq!(panel.open(31.25), closing);
        assert!(panel.open(31.3) > closing && panel.open(31.3) < 1.0);
        assert_eq!(panel.open(31.5), 1.0);
    }

    #[test]
    fn the_shop_button_names_and_counts_what_he_can_afford() {
        let t = walking("", "ул. А");
        let l = laid_out(800.0, 0, 0.0);
        assert_eq!(l.shop, Rect::new(124.0, 16.0, 40.0, 40.0));
        for (n, name, count) in [
            (0, "Shop", None),
            (1, "Shop: 1 item you can afford", Some("1")),
            (3, "Shop: 3 items you can afford", Some("3")),
            (99, "Shop: 99 items you can afford", Some("99")),
            (100, "Shop: 100 items you can afford", Some("99+")),
        ] {
            let tip = tip_at(&l, &t, n, l.shop.center()).expect("a tooltip");
            assert_eq!((tip.label.as_str(), tip.at), (name, vec2(144.0, 44.0)));
            let badge = badge(n, l.shop, &noto_measure);
            assert_eq!(badge.as_ref().map(|b| b.0.as_str()), count);
            if let Some((_, r)) = badge {
                assert_eq!((r.right(), r.y, r.h), (170.0, 13.0, 16.0), "{n}");
                assert!(r.w >= 16.0 && r.right() < l.bar.x + MONEY_X, "{n}: {r:?}");
            }
        }
    }

    #[test]
    fn an_arrival_says_what_it_brought() {
        let row = |arrived, w| {
            let (left, money, unit) = arrival_row(arrived, w, &noto_measure);
            format!("{left}|{money}{unit}")
        };
        let shop = |received| Arrived::Shop {
            received,
            per_goal: 36,
        };
        assert_eq!(row(Arrived::Goal { earned: 18 }, 300.0), "Arrived|+18 €");
        assert_eq!(row(shop(2), 300.0), "2 items received|36 € per goal");
        assert_eq!(row(shop(1), 300.0), "1 item received|36 € per goal");
        assert_eq!(row(shop(0), 300.0), "Nothing to pick up|");
        assert_eq!(row(shop(2), 200.0), "2 items received|36 €");
        // As narrow as the goal is at 480x360.
        assert_eq!(row(shop(2), 148.0), "2 items received|");
        assert_eq!(row(shop(1), 148.0), "1 item received|");
    }

    #[test]
    fn only_a_goal_rolls_the_money_and_spending_ends_it() {
        let mut panel = GamePanel::new(Settings::default());
        let rolls = |panel: &GamePanel| panel.arrival.as_ref().unwrap().rolls;
        let t = walking("", "ул. А");
        panel.arrive(0.0, t.clone(), Arrived::Goal { earned: 18 });
        assert_eq!(rolls(&panel), 18);
        panel.end_roll();
        assert_eq!(rolls(&panel), 0);
        let arrived = panel.arrival.as_ref().unwrap().arrived;
        assert_eq!(arrived, Arrived::Goal { earned: 18 });
        let shop = Arrived::Shop {
            received: 2,
            per_goal: 36,
        };
        panel.arrive(9.0, t, shop);
        assert_eq!(rolls(&panel), 0);
    }

    #[test]
    fn only_the_digits_that_change_roll() {
        assert_eq!(
            digits(148, 18),
            [('1', None), ('4', Some('3')), ('8', Some('0'))]
        );

        assert_eq!(
            digits(130, 10),
            [('1', None), ('3', Some('2')), ('0', None)]
        );
        let carried = [
            ('1', Some(' ')),
            ('0', Some('9')),
            ('0', Some('9')),
            ('5', None),
        ];
        assert_eq!(digits(1005, 10), carried);
        assert_eq!(digits(10, 10), [('1', Some(' ')), ('0', None)]);
        assert_eq!(digits(0, 10), [('0', None)]);
    }

    #[test]
    fn text_with_no_goal_while_searching_and_walking() {
        // Outside Sofia municipality, where a goal can have no name.
        let tile = osm_walker::TileId {
            z: 14,
            x: 9353,
            y: 6039,
        };
        let at = |x: i64, y: i64| node_id(tile.x as i64 * 4096 + x, tile.y as i64 * 4096 + y);
        let (a, b, c) = (at(100, 100), at(4000, 100), at(4000, 2000));
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            places: Vec::new(),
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
        let mut want = PanelText {
            word: "",
            goal: None,
            route: None,
            progress: 0.0,
        };
        assert_eq!(text(&walker), want);

        walker.update(&graph, state, 0.0, |_, _| Some(b));
        want.goal = Some("бул. Витоша".to_string());
        assert_eq!(text(&walker), want);

        walker.update(&graph, state, 0.0, |_, _| None);
        let m = distance_m(node_world(a), node_world(b));
        assert!((1500.0..2100.0).contains(&m), "{m}");
        want.route = Some((distance_text(m), " · 3 min".to_string()));
        assert_eq!(text(&walker), want);

        // The word says how the name relates to the goal; the name stays bare.
        for (kind, word) in [
            (GoalKind::At, ""),
            (GoalKind::Near, "near"),
            (GoalKind::In, "in"),
        ] {
            let State::Walking { goal, .. } = &mut walker.state else {
                panic!("not walking");
            };
            goal.name.kind = kind;
            want.word = word;
            assert_eq!(text(&walker), want);
        }

        // A goal with no street, area or place name shows its coordinates.
        let mut walker = Walker::new(b);
        walker.update(&graph, state, 0.0, |_, _| Some(c));
        let PanelText { word, goal, .. } = text(&walker);
        let goal = goal.unwrap();
        assert_eq!(word, "");
        assert!(
            goal.contains(", ")
                && goal
                    .split(", ")
                    .all(|n| n.split('.').nth(1).map(str::len) == Some(5)),
            "{goal}"
        );
    }
}
