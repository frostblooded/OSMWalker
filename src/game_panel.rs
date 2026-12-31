//! The player's bar, top left, shown once he has spawned: a coin and the money, what he is doing (the
//! time left to pick an order; or where he goes, "near" or "in", its name, the route's distance and
//! time left, and his face on the way to the restaurant and from there to the client), the Follow
//! and Path toggles and the button that opens the Esc menu; a warning sign after the money while
//! the last save has failed. On a delivery it opens to 72 px for about a second and says what he
//! earned and how much more its area pays, or at a shop what he received. It keeps clear of the
//! open side panel's place, so it never moves. Drawn by hand with the label font (Cyrillic street
//! names). The settings are saved to `settings.json` in the working directory whenever they change.

use macroquad::prelude::*;
use osm_walker::entity::World;
use osm_walker::orders::{Orders, Stage};
use osm_walker::style::{self, hex, rgba};
use osm_walker::walker::{GoalName, Trip, Walker, distance_text, time_text};
use serde_json::Value;

use crate::art::{self, Picture};
use crate::face::{self, Emotion, Pose};
use crate::label_draw::{LabelFont, Weight};
use crate::order_card::{seconds, time_bar, word};
use crate::ui::{
    self, BODY, ButtonKind, Face, Icon, Look, MARGIN, Measure, TITLE, Tip, ease_out, lerp,
};
use crate::{pixel, side_panel};

const SETTINGS_PATH: &str = "settings.json";
const MAX_W: f32 = 540.0;
/// One row of text and the progress line; an arrival, and a bar under `TWO_ROWS_W`, has two.
const REST_H: f32 = 48.0;
const OPEN_H: f32 = 72.0;
const TWO_ROWS_W: f32 = 500.0;
/// With less room than this the goal hides.
const GOAL_MIN_W: f32 = 104.0;
/// The money's left edge.
const MONEY_X: f32 = 36.0;
/// The toggles and the menu button, drawn and hit.
const BUTTON: Vec2 = vec2(32.0, 31.0);
/// Where he is on the way to the goal: the radius of the white circle around him.
const WAY_MARK: f32 = 10.0;
/// From the end of the way back to the middle of the client's picture.
const CLIENT_X: f32 = 9.0;
const PICK: &str = "Pick an order";
/// With no orders; the second one where the first doesn't fit.
const WAITING: [&str; 2] = ["Waiting for orders…", "Waiting…"];
const NO_RESTAURANTS: [&str; 2] = ["No restaurants here yet", "No restaurants"];
const FINDING: &str = "Finding route…";
const ARRIVED: &str = "Delivered!";
/// Where the text after the check mark starts.
const ARRIVED_X: f32 = 33.0;
/// Between "×1.5" and what the order paid.
const TIMES_GAP: f32 = 8.0;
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

/// What stands at the right of the goal's row.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Figures {
    #[default]
    None,
    /// The route is being searched.
    Finding,
    /// The distance and time left.
    Route(String, String),
    /// What happens when the time is over, and the time.
    Countdown(&'static str, String),
}

impl Figures {
    /// The two texts and which of them is strong.
    fn texts(&self) -> [(&str, bool); 2] {
        match self {
            Figures::None => [("", false); 2],
            Figures::Finding => [("", false), (FINDING, false)],
            Figures::Route(distance, time) => [(distance, true), (time, false)],
            Figures::Countdown(what, time) => [(what, false), (time, true)],
        }
    }
}

/// What the line under the goal's name shows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    #[default]
    Empty,
    /// The seconds left to pick an order; with None there is no line.
    Pick(Option<f64>),
    /// The share of the way to a shop behind him, 0 to 1.
    Shop(f64),
    /// The same of the way to the restaurant, which is in the middle, and on to the client.
    Order(f64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelText {
    /// How the goal's name relates to it: "near", "in", or empty when it is the goal's own.
    pub word: &'static str,
    /// The street, place or lat/lon he goes to, or what he does; with no orders why, long and short.
    pub goal: Result<String, [&'static str; 2]>,
    pub figures: Figures,
    pub way: Way,
}

pub fn text(
    walker: &Walker,
    (orders, world): (&Orders, &World),
    has_restaurant: bool,
) -> PanelText {
    let doing = |goal: &str, what, left: f64, way| PanelText {
        word: "",
        goal: Ok(goal.to_string()),
        figures: Figures::Countdown(what, seconds(left)),
        way,
    };
    let route = |name: Option<&GoalName>, way| PanelText {
        word: name.map_or("", |name| word(name.kind)),
        goal: Ok(name.map_or_else(String::new, |name| name.name.clone())),
        figures: walker.remaining_m().map_or(Figures::Finding, |m| {
            Figures::Route(
                distance_text(m),
                format!(" · {}", time_text(m, walker.speed_mps)),
            )
        }),
        way,
    };
    let order = |before| {
        let node = orders.target(world).expect("he is on the way");
        route(
            orders.name(node),
            Way::Order(before + walker.progress() / 2.0),
        )
    };
    match &orders.stage {
        Stage::Choosing { left, .. } => {
            let way = Way::Pick(*left);
            match left {
                Some(left) => doing(PICK, "Auto-pick in ", *left, way),
                None => PanelText {
                    word: "",
                    goal: Ok(PICK.to_string()),
                    figures: Figures::None,
                    way,
                },
            }
        }
        _ if matches!(walker.trip(), Trip::Going(_)) => {
            route(walker.goal_name(), Way::Shop(walker.progress()))
        }
        Stage::Waiting { .. } => PanelText {
            word: "",
            goal: Err(if has_restaurant {
                WAITING
            } else {
                NO_RESTAURANTS
            }),
            figures: Figures::None,
            way: Way::Empty,
        },
        Stage::Fetching(_) => order(0.0),
        Stage::Cooking { left, .. } => {
            doing("Making the order", "Ready in ", *left, Way::Order(0.5))
        }
        Stage::Delivering(_) => order(0.5),
    }
}

/// The bar's place, open: top left, left of the Debug `pill` when there is one and of the open side
/// panel. Nothing else moves or resizes it.
pub fn bar_rect(screen: Vec2, pill: Option<Rect>) -> Rect {
    let limit = pill.map_or(screen.x - MARGIN, |pill| pill.x - 8.0);
    let limit = limit.min(side_panel::free_width(screen) - MARGIN);
    Rect::new(MARGIN, MARGIN, MAX_W.min(limit - MARGIN), OPEN_H)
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
    /// The warning sign's hover area, while the last save has failed.
    warning: Option<Rect>,
    /// `None` without room for it.
    goal: Option<GoalColumn>,
    follow: Rect,
    path: Rect,
    menu: Rect,
}

fn money_text(money: u64) -> String {
    format!("{money} €")
}

fn weight(strong: bool) -> Weight {
    if strong {
        Weight::SemiBold
    } else {
        Weight::Regular
    }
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
    let right = rect.right() - 132.0;
    let goal = (right - left >= GOAL_MIN_W).then(|| {
        let figures_w = |distance: &str, time: &str| {
            measure(distance, BODY, Weight::SemiBold) + measure(time, BODY, Weight::Regular)
        };
        let actual = t
            .figures
            .texts()
            .map(|(s, strong)| measure(s, BODY, weight(strong)));
        let actual = actual[0] + actual[1];
        // Kept free, so that the name never moves as he walks; a countdown leaves it more.
        let kept = match t.figures {
            Figures::Countdown(what, _) => figures_w("10 s", what),
            _ => figures_w("00.00 km", " · 00 min"),
        };
        let figures = 12.0 + kept.max(actual).ceil();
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
    let button = |x: f32| Rect::new(x, rect.y + 7.0, BUTTON.x, BUTTON.y);
    BarLayout {
        bar: Rect { h, ..rect },
        two_rows,
        warning,
        goal,
        follow: button(rect.right() - 120.0),
        path: button(rect.right() - 80.0),
        menu: button(rect.right() - 40.0),
    }
}

/// What an order or a trip to a shop brought him.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrived {
    /// Euros it paid, `multiplier` times the usual.
    Client { earned: u64, multiplier: f64 },
    /// `received` items from his cart; an order of 1 km now pays `per_km` euros.
    Shop { received: usize, per_km: u64 },
}

/// "×1.5" before `gain`, what an order paid, in a row `w` wide: none for the usual pay, and where it
/// has no room.
fn times(arrived: Arrived, gain: &str, w: f32, measure: Measure) -> Option<String> {
    let Arrived::Client { multiplier, .. } = arrived else {
        return None;
    };
    let times = format!("×{multiplier}");
    let strong = |s: &str| measure(s, BODY, Weight::SemiBold);
    let texts = strong(ARRIVED) + strong(&times) + measure(gain, TITLE, Weight::Bold);
    let fits = ARRIVED_X + texts + 12.0 + TIMES_GAP <= w;
    (multiplier != 1.0 && fits).then_some(times)
}

/// The opened bar's second row, `w` wide: what happened, then at the right the euros (empty for none)
/// and their type size.
fn arrival_row(arrived: Arrived, w: f32, measure: Measure) -> (String, String, u16) {
    let (received, per_km) = match arrived {
        Arrived::Client { earned, .. } => {
            return (ARRIVED.to_string(), format!("+{earned} €"), TITLE);
        }
        Arrived::Shop { received, per_km } => (received, per_km),
    };
    let items = match received {
        1 => "1 item".to_string(),
        n => format!("{n} items"),
    };
    let left = format!("{items} received");
    let money = money_text(per_km);
    let fits = |left: &str, gain: &str| {
        let texts = measure(left, BODY, Weight::SemiBold) + measure(gain, BODY, Weight::Bold);
        ARRIVED_X + texts + 12.0 <= w
    };
    let per_km = format!("1 km pays {money}");
    if fits(&left, &per_km) {
        (left, per_km, BODY)
    } else if fits(&left, &money) {
        (left, money, BODY)
    } else {
        (items, money, BODY)
    }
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
                Arrived::Client { earned, .. } => earned,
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

    /// Over the button that opens the Esc menu.
    pub fn is_on_menu_button(&self, mouse: Vec2) -> bool {
        self.layout.is_some_and(|l| l.menu.contains(mouse))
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
    /// Returns the tooltip under the mouse.
    pub fn draw(
        &mut self,
        money: u64,
        text: &PanelText,
        (pose, pulse): (Pose, f32),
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
                lerp(hex(style::EDGE), hex(style::TINT_EDGE), open),
            );
            let rolled = self.arrival.as_ref().map(|a| (now - a.since) / ROLL_S);
            let rolls = self.arrival.as_ref().map_or(0, |a| a.rolls);
            let rolled = rolled.unwrap_or(1.0) as f32;
            let coin = Rect::new(l.bar.x + 12.0, l.bar.y + 15.0, 18.0, 18.0);
            art::draw_coin(coin);
            ui::grown(vec2(l.bar.x + MONEY_X, coin.center().y), pulse, || {
                draw_money(font, l.bar, (money, rolls), rolled, open);
            });
            if let Some(warning) = l.warning {
                ui::icon(Icon::Warning, warning.center(), hex(style::TEXT));
            }
            if let Some(goal) = l.goal {
                let arrived = self.arrival.as_ref().map(|a| a.arrived);
                let arrived = (held.is_some(), arrived);
                draw_goal(font, &l, goal, text, arrived, (open, pose.awake()));
            }
            let follow = self.settings.camera == Camera::Follow;
            draw_toggle(l.follow, Icon::Follow, follow, mouse);
            draw_toggle(l.path, Icon::Path, self.settings.show_path, mouse);
            draw_button(l.menu, Icon::Pause, ButtonKind::Secondary.face(), mouse);
            tip_at(&l, text, self.settings, mouse)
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

/// The tooltip for what is under `mouse`, 4 below the bar: a toggle's name and state, the
/// menu button's name and key, the failed save, or a cut goal name.
fn tip_at(l: &BarLayout, t: &PanelText, settings: Settings, mouse: Vec2) -> Option<Tip> {
    let tip = |x: f32, label: &str| Tip {
        at: vec2(x, l.bar.bottom() - 16.0),
        label: label.to_string(),
        left: false,
    };
    if l.follow.contains(mouse) {
        let label = match settings.camera {
            Camera::Follow => "Follow: on",
            Camera::Free => "Follow: off",
        };
        return Some(tip(l.follow.center().x, label));
    }
    if l.path.contains(mouse) {
        let label = if settings.show_path {
            "Path: on"
        } else {
            "Path: off"
        };
        return Some(tip(l.path.center().x, label));
    }
    if l.menu.contains(mouse) {
        return Some(tip(l.menu.center().x, "Menu · Esc"));
    }
    if let Some(warning) = l.warning.filter(|r| r.contains(mouse)) {
        return Some(tip(warning.center().x, SAVE_FAILED));
    }
    let g = l.goal.filter(|g| g.cut)?;
    let column = Rect::new(g.left, l.bar.y, g.right - g.left, REST_H);
    let name = t.goal.as_deref().ok().filter(|_| column.contains(mouse))?;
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

/// The first of `texts` if it fits in `w`, else the second.
fn fitting([long, short]: [&'static str; 2], w: f32, measure: Measure) -> &'static str {
    if measure(long, BODY, Weight::Regular) <= w {
        long
    } else {
        short
    }
}

/// The way: a line with where he is on it, what it leads to and how far he got, all of it once
/// `held` on an arrival.
fn draw_way(l: &BarLayout, g: GoalColumn, way: Way, held: bool, (open, pose): (f32, Pose)) {
    let r = Rect::new(g.left, l.bar.y + 34.0, g.right - g.left, 6.0);
    let cy = r.center().y;
    let end = r.right() - CLIENT_X;
    let middle = pixel::round(r.center().x);
    let (nearest, farthest) = (r.x + WAY_MARK, r.right() - WAY_MARK);
    let done = if held { 1.0 } else { 0.0 };
    // Where the line is filled to, and where his face is.
    let (filled, at) = match way {
        Way::Empty => (r.w * done, None),
        Way::Pick(Some(left)) if !held => return time_bar(r, left),
        Way::Pick(None) if !held => return,
        Way::Pick(_) => (r.w, None),
        Way::Shop(share) => {
            let x = r.w * (share as f32).max(done);
            (x, Some((r.x + x).clamp(nearest, farthest)))
        }
        Way::Order(share) => {
            let share = (share as f32).max(done);
            let gap = WAY_MARK + 8.0;
            let x = if share < 0.5 {
                lerp_to(nearest, middle - gap, share * 2.0)
            } else if share == 0.5 {
                middle
            } else {
                lerp_to(middle + gap, end - gap, share * 2.0 - 1.0)
            };
            (if held { r.w } else { x - r.x }, Some(x))
        }
    };
    let track = lerp(hex(style::BAR_TRACK), hex(style::BAR_TRACK_TINT), open);
    ui::rounded_rect(r, 3.0, track);
    if filled > 0.0 {
        ui::rounded_rect(Rect { w: filled, ..r }, 3.0, hex(style::ACCENT));
    }
    let back = lerp(hex(style::SURFACE), hex(style::ACCENT_TINT), open);
    match way {
        Way::Order(_) => {
            for (picture, x) in [
                (Picture::RestaurantMini, middle),
                (Picture::ClientMini, end),
            ] {
                draw_circle(x, cy, WAY_MARK, back);
                art::draw_picture(picture, Rect::new(x - 8.0, cy - 8.0, 16.0, 16.0));
            }
        }
        Way::Shop(_) => ui::goal_rings(vec2(g.right - 5.0, cy), [5.0, 5.0, 2.0], 1.0),
        Way::Empty | Way::Pick(_) => {}
    }
    if let Some(x) = at.filter(|_| !held) {
        draw_circle(x, cy, WAY_MARK, hex(style::SURFACE));
        face::draw(pose, vec2(x, cy), 18.0, 1.0);
    }
}

fn lerp_to(from: f32, to: f32, share: f32) -> f32 {
    from + (to - from) * share
}

/// The divider, the goal's name, figures and progress, and on an arrival, while `held`, what it
/// brought him.
fn draw_goal(
    font: &LabelFont,
    l: &BarLayout,
    g: GoalColumn,
    t: &PanelText,
    (held, arrived): (bool, Option<Arrived>),
    (open, pose): (f32, Pose),
) {
    let first = l.bar.y
        + match t.way {
            // Alone, on the money's line.
            Way::Pick(None) if !held => 30.0,
            _ if l.two_rows => 22.0,
            _ => 23.0,
        };
    let (y, second) = (l.bar.y, l.bar.y + 61.0);
    let line = pixel::round_rect(Rect::new(g.left - 13.0, y + 12.0, 1.0, 24.0));
    let hairline = hex(style::HAIRLINE);
    draw_rectangle(line.x, line.y, pixel::hairline(), line.h, hairline);

    draw_way(l, g, t.way, held, (open, pose));

    // Draws `s` ending at `right`; returns where it starts.
    let ending = |s: &str, right: f32, line: f32, look: Look| {
        let x = right - font.measure(s, look.0, look.1);
        ui::text_on(font, s, x, line, look);
        x
    };
    let name = match &t.goal {
        Ok(name) => name,
        Err(why) => {
            let text = fitting(*why, g.right - g.left, &font.measurer());
            ui::text_on(font, text, g.left, first, ui::body(style::TEXT_MUTED));
            return;
        }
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
        let c = vec2(g.left + 13.0, y + 57.0);
        let felt = match arrived {
            Arrived::Client { .. } => Emotion::Happy,
            Arrived::Shop { received: 0, .. } => Emotion::Calm,
            Arrived::Shop { .. } => Emotion::Proud,
        };
        face::draw(Pose::still(felt), c, 26.0, reward);
        let ink = rgba(style::ACCENT_STRONG, reward);
        let look = Look(BODY, Weight::SemiBold, ink);
        let (left, gain, size) = arrival_row(arrived, g.right - g.left, &font.measurer());
        let line = y + 62.0;
        ui::text_on(font, &left, g.left + ARRIVED_X, line, look);
        let gain_x = ending(&gain, g.right, line, Look(size, Weight::Bold, ink));
        if let Some(times) = times(arrived, &gain, g.right - g.left, &font.measurer()) {
            ending(&times, gain_x - TIMES_GAP, line, look);
        }
    }

    if held || (l.two_rows && reward > 0.0) {
        return;
    }
    let line = if l.two_rows { second } else { first };
    let mut right = g.right;
    for (text, strong) in t.figures.texts().into_iter().rev() {
        let look = match (strong, &t.figures) {
            (true, _) => ui::strong(style::TEXT),
            (_, Figures::Finding) => ui::body(style::TEXT_MUTED),
            _ => subtle,
        };
        right = ending(text, right, line, look);
    }
}

fn draw_toggle(r: Rect, icon: Icon, on: bool, mouse: Vec2) {
    let face = if on {
        Face {
            fill: style::ACCENT_TINT,
            border: Some(style::TINT_EDGE),
            edge: Some(style::TINT_EDGE),
            ink: style::ACCENT_STRONG,
        }
    } else {
        Face {
            ink: style::TEXT_MUTED,
            ..ButtonKind::Secondary.face()
        }
    };
    draw_button(r, icon, face, mouse);
}

fn draw_button(r: Rect, icon: Icon, face: Face, mouse: Vec2) {
    let (at, ink) = ui::raised(r, face, r.contains(mouse));
    ui::icon(icon, at.center(), ink);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, tests::noto_measure};
    use osm_walker::cell::{Cell, RoadClass, Way as Street, node_id};
    use osm_walker::entity::{EntityId, World};
    use osm_walker::graph::{StreetGraph, distance_m, node_world};
    use osm_walker::orders::Draft;
    use osm_walker::pathfind::CellState;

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
            goal: Ok(name.to_string()),
            figures: Figures::Route("1.07 km".to_string(), " · 2 min".to_string()),
            way: Way::Order(0.25),
        }
    }

    fn waiting() -> PanelText {
        PanelText {
            word: "",
            goal: Err(WAITING),
            figures: Figures::None,
            way: Way::Empty,
        }
    }

    /// The Debug pill, 83 wide in the real font, 36 in a small window.
    fn pill(screen: Vec2) -> Rect {
        let w = if screen.x < 616.0 { 36.0 } else { 83.0 };
        Rect::new(screen.x - 12.0 - w, 12.0, w, 32.0)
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
        // 999 € and with 12345 €, and its right one; the toggles and the menu button.
        for (width, w, h, right, [follow, path, menu]) in [
            (840.0, 540.0, 48.0, 420.0, [432.0, 472.0, 512.0]),
            (800.0, 500.0, 48.0, 380.0, [392.0, 432.0, 472.0]),
            (799.0, 499.0, 72.0, 379.0, [391.0, 431.0, 471.0]),
            (768.0, 468.0, 72.0, 348.0, [360.0, 400.0, 440.0]),
            (767.0, 540.0, 48.0, 420.0, [432.0, 472.0, 512.0]),
            (656.0, 540.0, 48.0, 420.0, [432.0, 472.0, 512.0]),
            (616.0, 501.0, 48.0, 381.0, [393.0, 433.0, 473.0]),
            (615.0, 540.0, 48.0, 420.0, [432.0, 472.0, 512.0]),
            (568.0, 500.0, 48.0, 380.0, [392.0, 432.0, 472.0]),
            (567.0, 499.0, 72.0, 379.0, [391.0, 431.0, 471.0]),
            (480.0, 412.0, 72.0, 292.0, [304.0, 344.0, 384.0]),
        ] {
            for (money, left) in [(0, 117.0), (999, 117.0), (12345, 136.0)] {
                let case = format!("{width} wide, {money} €");
                let l = laid_out(width, money, 0.0);
                assert_eq!(l.bar, Rect::new(12.0, 12.0, w, h), "{case}");
                let goal = l.goal.expect("a goal column");
                assert_eq!((goal.left, goal.right), (left, right), "{case}");
                assert_eq!(l.follow, Rect::new(follow, 19.0, 32.0, 31.0), "{case}");
                assert_eq!(l.path, Rect::new(path, 19.0, 32.0, 31.0), "{case}");
                assert_eq!(l.menu, Rect::new(menu, 19.0, 32.0, 31.0), "{case}");
                assert_eq!(l.two_rows, h == 72.0, "{case}");
                let open = laid_out(width, money, 1.0);
                assert_eq!(open.bar, place(vec2(width, 600.0)), "{case}");
                assert_eq!((open.goal, open.follow), (l.goal, l.follow), "{case}");
                assert_eq!((open.path, open.menu), (l.path, l.menu), "{case}");
            }
        }
        // Without a pill it grows to the margin.
        let bar = |w| bar_rect(vec2(w, 600.0), None);
        assert_eq!(bar(800.0), Rect::new(12.0, 12.0, 500.0, 72.0));
        assert_eq!(bar(480.0), Rect::new(12.0, 12.0, 456.0, 72.0));
    }

    #[test]
    fn the_bar_keeps_its_place_at_every_width() {
        for width in 480..=1300 {
            let screen = vec2(width as f32, 600.0);
            let rect = place(screen);
            let clear = rect.right() + 8.0 <= pill(screen).x;
            assert!(rect.x == 12.0 && clear, "{width}");
            // It has one place, clear of the panel at every moment of its slide.
            for p in [0.0, 0.5, 1.0] {
                for r in side_panel::layout(screen, p).covered() {
                    assert!(!ui::inset(rect, -7.9).overlaps(&r), "{width}, {p}: {r:?}");
                }
            }
            let none = waiting();
            for t in [walking("near", LONG), walking("", "ул. А"), none] {
                for money in [0, 12345] {
                    for save_failed in [false, true] {
                        let l = layout(rect, money, save_failed, &t, 0.0, &noto_measure);
                        assert_eq!((l.bar.x, l.bar.w), (rect.x, rect.w), "{width}");
                        let goal = l.goal.expect("a goal column");
                        assert!(goal.right - goal.left >= 104.0, "{width}: {goal:?}");
                        assert!(goal.right + 12.0 <= l.follow.x, "{width}");
                        assert!(l.follow.right() + 8.0 <= l.path.x, "{width}");
                        assert!(l.path.right() + 8.0 <= l.menu.x, "{width}");
                        assert!(l.menu.right() + 8.0 <= l.bar.right(), "{width}");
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
            (l.goal.unwrap(), tip_at(&l, t, Settings::default(), mouse))
        };
        let on_name = vec2(200.0, 28.0);
        let (goal, tip) = at(&walking("near", LONG), on_name);
        assert!(goal.cut && goal.name_w > 80.0, "{goal:?}");
        let tip = tip.expect("the full name");
        assert_eq!((tip.label.as_str(), tip.at.y), (LONG, 44.0));
        let (goal, tip) = at(&walking("", "ул. А"), on_name);
        assert!(!goal.cut && tip.is_none());

        let label = |mouse| at(&walking("near", LONG), mouse).1.map(|tip| tip.label);
        assert_eq!(label(vec2(408.0, 36.0)).as_deref(), Some("Follow: on"));
        assert_eq!(label(vec2(448.0, 36.0)).as_deref(), Some("Path: on"));
        assert_eq!(label(vec2(488.0, 36.0)).as_deref(), Some("Menu · Esc"));
        let l = layout(
            place(screen),
            0,
            false,
            &walking("", "ул. А"),
            0.0,
            &noto_measure,
        );
        for (x, state) in [(408.0, "Follow: off"), (448.0, "Path: off")] {
            let off = settings(false, Camera::Free);
            let tip = tip_at(&l, &walking("", "ул. А"), off, vec2(x, 36.0));
            assert_eq!(tip.unwrap().label, state);
        }
        for elsewhere in
            [(80.0, 28.0), (428.0, 36.0), (468.0, 36.0), (200.0, 100.0)].map(Vec2::from)
        {
            assert_eq!(label(elsewhere), None, "{elsewhere}");
        }
        // Longer figures than their slot take the name's room instead of running into it.
        let mut far = walking("near", LONG);
        far.figures = Figures::Route("1234.56 km".to_string(), " · 2058 min".to_string());
        assert!(at(&far, on_name).0.name_w < at(&walking("near", LONG), on_name).0.name_w);
    }

    #[test]
    fn a_failed_save_shows_a_sign_that_moves_only_the_goal() {
        let t = walking("near", LONG);
        // Window width, money; the sign's centre, the goal's left edge without and with the sign.
        for (width, money, sign, left) in [
            (800.0, 40, 108.0, [117.0, 141.0]),
            (800.0, 12345, 127.0, [136.0, 160.0]),
            (480.0, 12345, 127.0, [136.0, 160.0]),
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

            let tip =
                tip_at(&failed, &t, Settings::default(), warning.center()).expect("a tooltip");
            assert_eq!((tip.label.as_str(), tip.at.x), (SAVE_FAILED, sign));
            assert_eq!(
                tip_at(&fine, &t, Settings::default(), vec2(sign, 36.0)),
                None,
                "{case}"
            );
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
                    right: side_panel::layout(screen, 0.0).tabs[0].x - 8.0,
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
        let (follow, path) = (vec2(408.0, 36.0), vec2(448.0, 36.0));
        let menu = vec2(488.0, 36.0);
        // The money, the name, the gaps between the buttons, and beside and under the resting bar.
        let nothing = [
            vec2(60.0, 28.0),
            vec2(200.0, 28.0),
            vec2(428.0, 36.0),
            vec2(468.0, 36.0),
            vec2(6.0, 28.0),
            vec2(408.0, 66.0),
            vec2(488.0, 66.0),
        ];
        let mut panel = GamePanel::new(Settings::default());
        // Hidden: nothing to press.
        for at in nothing.into_iter().chain([follow, path, menu]) {
            assert!(!panel.is_on_menu_button(at), "{at}");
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
        for at in nothing.into_iter().chain([menu]) {
            press(at, settings(true, Camera::Follow));
        }
        for at in nothing.into_iter().chain([follow, path]) {
            assert!(!panel.is_on_menu_button(at), "{at}");
        }
        assert!(panel.is_on_menu_button(menu));
        // The input never saves; only `draw` does.
        assert_eq!(panel.saved, Settings::default());
        assert!(panel.is_mouse_over(follow) && panel.is_mouse_over(vec2(300.0, 28.0)));
        assert!(!panel.is_mouse_over(vec2(300.0, 66.0)));
        panel.layout(rect, None, 0.0, &noto_measure);
        assert!(!panel.is_mouse_over(follow) && !panel.is_on_menu_button(menu));
    }

    const PAID: Arrived = Arrived::Client {
        earned: 10,
        multiplier: 1.0,
    };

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
    fn waiting_is_short_only_where_the_longer_text_does_not_fit() {
        let text = |width, money, save_failed| {
            let (t, rect) = (waiting(), place(vec2(width, 600.0)));
            let l = layout(rect, money, save_failed, &t, 0.0, &noto_measure);
            let goal = l.goal.expect("a goal column");
            fitting(WAITING, goal.right - goal.left, &noto_measure)
        };
        assert_eq!(text(800.0, 12345, true), WAITING[0]);
        assert_eq!(text(480.0, 12345, true), WAITING[1]);
    }

    #[test]
    fn an_arrival_says_what_it_brought() {
        let row = |arrived, w| {
            let (left, gain, _) = arrival_row(arrived, w, &noto_measure);
            format!("{left}|{gain}")
        };
        let shop = |received| Arrived::Shop {
            received,
            per_km: 36,
        };
        let goal = |multiplier| Arrived::Client {
            earned: 18,
            multiplier,
        };
        assert_eq!(row(goal(1.5), 300.0), "Delivered!|+18 €");
        let times = |multiplier, w| times(goal(multiplier), "+18 €", w, &noto_measure);
        assert_eq!(times(1.5, 300.0).as_deref(), Some("×1.5"));
        assert_eq!((times(1.0, 300.0), times(1.5, 158.0)), (None, None));
        assert_eq!(row(shop(2), 300.0), "2 items received|1 km pays 36 €");
        assert_eq!(row(shop(1), 300.0), "1 item received|1 km pays 36 €");
        assert_eq!(row(shop(2), 200.0), "2 items received|36 €");
        // As narrow as the goal is at 480x360.
        assert_eq!(row(shop(2), 148.0), "2 items|36 €");
        assert_eq!(row(shop(1), 148.0), "1 item|36 €");
    }

    #[test]
    fn only_a_goal_rolls_the_money_and_spending_ends_it() {
        let mut panel = GamePanel::new(Settings::default());
        let rolls = |panel: &GamePanel| panel.arrival.as_ref().unwrap().rolls;
        let t = walking("", "ул. А");
        panel.arrive(0.0, t.clone(), PAID);
        assert_eq!(rolls(&panel), 10);
        panel.end_roll();
        assert_eq!(rolls(&panel), 0);
        let arrived = panel.arrival.as_ref().unwrap().arrived;
        assert_eq!(arrived, PAID);
        let shop = Arrived::Shop {
            received: 2,
            per_km: 36,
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
    fn the_text_says_what_he_does() {
        // Outside Sofia municipality, so the client has no name.
        let tile = osm_walker::TileId {
            z: 14,
            x: 9353,
            y: 6039,
        };
        let at = |x: i64, y: i64| node_id(tile.x as i64 * 4096 + x, tile.y as i64 * 4096 + y);
        let (a, b, c) = (at(100, 100), at(4000, 100), at(4000, 2000));
        let way = |name: &str, nodes| Street {
            name: name.to_string(),
            level: 0,
            class: RoadClass::Minor,
            nodes,
        };
        let mut graph = StreetGraph::default();
        graph.add_cell(Cell {
            places: Vec::new(),
            tile,
            ways: vec![way("бул. Витоша", vec![a, b]), way("", vec![b, c])],
        });
        let state = |_| CellState::InGraph;
        let mut world = World::default();
        let order = Draft {
            restaurant: EntityId(1),
            pickup: b,
            client: c,
            paid_m: 800.0,
            to_pickup_m: 1700.0,
        };
        let order = order.spawn(&mut world);
        let mut shown = |stage: Stage, walker: &Walker| {
            let mut orders = Orders::new(Some(stage), || 0);
            orders.step((&graph, walker, &mut world), state, 0.0, |_, _| 1);
            text(walker, (&orders, &world), true)
        };
        let mut walker = Walker::new(a);
        let (waits, nothing) = (Orders::new(None, || 0), World::default());
        assert_eq!(text(&walker, (&waits, &nothing), true), waiting());
        assert_eq!(
            text(&walker, (&waits, &nothing), false).goal,
            Err(NO_RESTAURANTS)
        );

        let choosing = Stage::Choosing {
            offers: vec![order; 3],
            left: Some(7.4),
        };
        let t = shown(choosing, &walker);
        let left = Figures::Countdown("Auto-pick in ", "8 s".to_string());
        assert_eq!((t.goal, t.figures), (Ok("Pick an order".to_string()), left));
        assert_eq!(t.way, Way::Pick(Some(7.4)));
        let untimed = Stage::Choosing {
            offers: vec![order; 3],
            left: None,
        };
        let t = shown(untimed, &walker);
        assert_eq!((t.figures, t.way), (Figures::None, Way::Pick(None)));

        let mut want = PanelText {
            word: "",
            goal: Ok("бул. Витоша".to_string()),
            figures: Figures::Finding,
            way: Way::Order(0.0),
        };
        walker.update(&graph, state, 0.0, |_, _| Some(b));
        assert_eq!(shown(Stage::Fetching(order), &walker), want);
        walker.update(&graph, state, 0.0, |_, _| None);
        let m = distance_m(node_world(a), node_world(b));
        want.figures = Figures::Route(distance_text(m), " · 4 min".to_string());
        assert_eq!(shown(Stage::Fetching(order), &walker), want);

        let cooking = Stage::Cooking {
            order,
            left: 12.0,
            of: 20.0,
        };
        let t = shown(cooking, &walker);
        assert_eq!(t.figures.texts(), [("Ready in ", false), ("12 s", true)]);
        assert_eq!(t.way, Way::Order(0.5));

        // The client has no street, area or place name, so his coordinates show.
        let mut walker = Walker::new(b);
        walker.update(&graph, state, 0.0, |_, _| Some(c));
        let t = shown(Stage::Delivering(order), &walker);
        assert_eq!((t.word, t.way), ("", Way::Order(0.5)));
        let goal = t.goal.unwrap();
        assert!(
            goal.split(", ")
                .all(|n| n.split('.').nth(1).unwrap().len() == 5)
        );
    }
}
