//! The marks and the sign of closed areas. Every closed area has a mark (`mark`); pointing at one
//! opens its sign: a board on two legs with the area's name, what orders to it pay,
//! what is left to open it, and its price, which is the button that buys it. A mark is part of the
//! map: it stands still in its area.

use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::areas::AREAS;
use osm_walker::conditions::{Condition, Locks};
use osm_walker::entity::World;
use osm_walker::style::{self, hex};

use crate::area_map::{self, Geometry};
use crate::art::{self, Picture};
use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::shop_card;
use crate::ui::{self, ButtonKind, Look, Measure, Tip};

mod mark;

use mark::Marks;

/// The furthest out he can zoom.
const MIN_ZOOM: f64 = crate::MIN_ZOOM;
/// The radius of the player's halo.
const PLAYER_R: f32 = 21.0;
/// How far the legs go below the board.
const LEGS: f32 = 15.0;
const LEG_W: f32 = 5.0;
const ROW_H: f32 = 18.0;
const BUTTON_H: f32 = 28.0;
/// The button with its lower edge.
const SLOT_H: f32 = 31.0;
/// The progress bar and the space over it.
const BAR_H: f32 = 6.0;
const BAR_GAP: f32 = 3.0;
/// Free on each side of a name.
const NAME_PAD: f32 = 8.0;

/// The type of a name and the height of its line.
type NameLook = (u16, Weight, f32);

const SMALLEST_NAME: NameLook = (ui::CAPTION, Weight::SemiBold, 14.0);

const BOARD_W: f32 = 152.0;
/// Beside the bar and the button.
const PAD: f32 = 10.0;
const TOP: f32 = 9.0;
const BOTTOM: f32 = 10.0;
/// Over the button.
const BUTTON_GAP: f32 = 7.0;
/// From the board's sides to the legs.
const LEG_X: f32 = 26.0;

/// The height of a board without its legs.
fn height(names: f32, multiplier: bool, condition: bool, price: bool) -> f32 {
    let part = |on: bool, h: f32| if on { h } else { 0.0 };
    TOP + names
        + part(multiplier, ROW_H)
        + part(condition, ROW_H + BAR_GAP + BAR_H)
        + part(price, BUTTON_GAP + SLOT_H)
        + BOTTOM
}

/// An area's name as its sign shows it.
struct Name {
    lines: Vec<String>,
    look: NameLook,
    cut: bool,
}

impl Name {
    fn new(name: &str, measure: Measure) -> Self {
        let max = BOARD_W - 2.0 * NAME_PAD;
        let short = area_map::bare(name);
        let large = (ui::LEAD, Weight::Bold, 20.0);
        let tries = [
            (name, large),
            (short, large),
            (name, (ui::BODY, Weight::SemiBold, 18.0)),
            (short, SMALLEST_NAME),
        ];
        let wrap =
            |name, (size, weight, _): NameLook| area_map::wrap(name, |s| measure(s, size, weight));
        for (name, look) in tries {
            let fits = |lines: &Vec<&str>| lines.iter().all(|s| measure(s, look.0, look.1) <= max);
            let found = [Some(vec![name]), wrap(name, look)];
            if let Some(lines) = found.into_iter().flatten().find(fits) {
                let lines = lines.into_iter().map(str::to_string).collect();
                let cut = false;
                return Name { lines, look, cut };
            }
        }
        let (size, weight, _) = SMALLEST_NAME;
        let lines = wrap(short, SMALLEST_NAME).unwrap_or(vec![short]);
        let cut = |s: &&str| ui::ellipsize(s, max, &|s: &str| measure(s, size, weight));
        Name {
            lines: lines.iter().map(cut).collect(),
            look: SMALLEST_NAME,
            cut: true,
        }
    }

    fn height(&self) -> f32 {
        self.look.2 * self.lines.len() as f32
    }
}

/// An area that was closed when the game began.
struct Closed {
    /// Index into `AREAS`.
    top: usize,
    name: String,
    conditions: Vec<Condition>,
    price: u64,
    multiplier: f64,
    geometry: Geometry,
    /// The middle under its sign's legs, where its mark stands too.
    foot: (f64, f64),
    on_sign: Name,
}

impl Closed {
    /// Whether he can't buy it yet because it borders no open area.
    fn is_far(&self, locks: &Locks) -> bool {
        locks.price(self.top).is_some() && !locks.borders_open(self.top)
    }
}

/// The sign that is open.
struct Open {
    /// Index into `Signs::areas`.
    area: usize,
    /// Its area's, or one at the mouse where that has no room.
    foot: (f64, f64),
}

pub struct Signs {
    areas: Vec<Closed>,
    open: Option<Open>,
    /// The zoom when he last pointed.
    zoom: f64,
    marks: Marks,
}

/// Where the mouse is and what it does.
pub struct Pointer<'a> {
    /// None off the map: over chrome or outside the window.
    pub at: Option<Vec2>,
    /// The top area under it.
    pub area: Option<usize>,
    /// Its button is down.
    pub held: bool,
    /// It has moved since the last frame.
    pub moved: bool,
    /// The chrome, which a sign keeps clear of where it can. It is drawn over it.
    pub blocked: &'a [Rect],
    /// The player's middle, which a sign keeps clear of too.
    pub player: Option<Vec2>,
}

/// The open sign as it is on screen now.
pub struct Board {
    /// Index into `Signs::areas`.
    area: usize,
    /// Index into `AREAS`.
    top: usize,
    /// The board without its legs.
    rect: Rect,
    /// The orders he still has to deliver, when he has fewer.
    needed: Option<u64>,
    price: Option<u64>,
    /// He can't buy it yet, because it borders no open area.
    far: bool,
}

impl Board {
    /// Where its price is, unless it is far and has nothing to press.
    pub fn button(&self) -> Option<Rect> {
        self.price.filter(|_| !self.far)?;
        Some(self.price_slot())
    }

    fn price_slot(&self) -> Rect {
        let (r, w) = (self.rect, BOARD_W - 2.0 * PAD);
        let y = r.bottom() - BOTTOM - SLOT_H;
        Rect::new(r.x + PAD, y, w, BUTTON_H)
    }

    /// The top area whose price is at `at`.
    pub fn button_at(&self, at: Vec2) -> Option<usize> {
        self.button()?.contains(at).then_some(self.top)
    }

    fn covers(&self) -> Rect {
        let h = self.rect.h + LEGS;
        Rect { h, ..self.rect }
    }

    /// Whether it takes the mouse at `at` from what it covers. One with nothing to press never does.
    pub fn takes(&self, at: Vec2) -> bool {
        self.button().is_some() && self.covers().contains(at)
    }

    /// Whether the board, without its legs, is in the window.
    fn is_in_window(&self, screen: (f64, f64)) -> bool {
        let r = self.rect;
        r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.0 as f32 && r.bottom() <= screen.1 as f32
    }

    /// How many square pixels of `blocked` the board lies on.
    fn on_chrome(&self, blocked: &[Rect]) -> f32 {
        let shared = blocked.iter().filter_map(|&b| self.rect.intersect(b));
        shared.map(|r| r.w * r.h).sum()
    }
}

/// The goals of the unmet condition that needs the most of them: with it all are met.
fn needed(conditions: &[Condition], goals: u64) -> Option<u64> {
    let unmet = conditions.iter().filter(|c| !c.is_met(goals));
    unmet
        .map(|condition| match condition {
            Condition::GoalsCompleted(needed) => *needed,
        })
        .max()
}

impl Signs {
    /// For the areas that are closed now: none closes later.
    pub fn new(world: &World, locks: &Locks, measure: Measure) -> Self {
        let mut tops = world.tops();
        tops.retain(|&top| locks.is_top_closed(top));
        let closed = |top: usize| {
            let own = world.area(top);
            let geometry = area_map::geometry(&world.members(top));
            let on_sign = Name::new(world.area_name(top), measure);
            let (pays, shut) = (own.multiplier() != 1.0, !own.conditions().is_empty());
            let room = height(on_sign.height(), pays, shut, own.price() > 0) + LEGS;
            Closed {
                top,
                name: world.area_name(top).to_string(),
                conditions: own.conditions().to_vec(),
                price: own.price(),
                multiplier: own.multiplier(),
                foot: foot(&geometry, room),
                geometry,
                on_sign,
            }
        };
        Signs {
            areas: tops.into_iter().map(closed).collect(),
            open: None,
            zoom: 0.0,
            marks: Marks::default(),
        }
    }

    /// Opens and closes signs as he points; call it once a frame. A sign with a price to press wins
    /// over the areas it covers, so he can always reach it; a far one never hides its neighbours from
    /// the mouse. A map that glides under a still mouse, or a purchase, never opens one with its
    /// price under it, where he is about to click.
    pub fn point(&mut self, locks: &Locks, view: &View, screen: (f64, f64), pointer: Pointer) {
        let zoomed = std::mem::replace(&mut self.zoom, view.zoom) != view.zoom;
        self.open
            .take_if(|open| !locks.is_top_closed(self.areas[open.area].top));
        if pointer.held {
            return;
        }
        let board = |open: &Open| self.board_of(open, locks, view, screen, std::ops::Add::add);
        let on_him = |open: &Open| {
            let on_him = |at| ui::inset(board(open).rect, -PLAYER_R).contains(at);
            pointer.player.is_some_and(on_him)
        };
        // The best first: clear of the chrome, then of the player.
        let compare = |a: &Open, b: &Open| {
            let [on_a, on_b] = [a, b].map(|open| board(open).on_chrome(pointer.blocked));
            on_a.total_cmp(&on_b).then(on_him(a).cmp(&on_him(b)))
        };
        let stays = |open: &Open| {
            let on_area = pointer.area == Some(self.areas[open.area].top);
            let stays_at = |at| {
                let board = board(open);
                let is_clear = board.on_chrome(pointer.blocked) == 0.0 && !on_him(open);
                // It moves clear of the chrome and the player, but not from under the mouse.
                (on_area || board.takes(at))
                    && (is_clear || !zoomed && board.covers().contains(at))
                    && board.is_in_window(screen)
            };
            pointer.at.is_some_and(stays_at)
        };
        if self.open.as_ref().is_some_and(stays) {
            return;
        }
        let still = !pointer.moved && !zoomed;
        let area = pointer.area.and_then(|top| {
            let mut areas = self.areas.iter();
            areas.position(|area| area.top == top && locks.is_top_closed(top))
        });
        let open = pointer.at.zip(area).and_then(|(at, area)| {
            let foot = self.areas[area].foot;
            let home = Open { area, foot };
            let (w, h) = (BOARD_W, board(&home).covers().h);
            let (xs, ys) = ([0.0, -0.5, 0.5, -0.25, 0.25], [0.0, 1.0, 0.5, 0.25, 0.75]);
            let by = ys.into_iter().flat_map(|y| xs.map(|x| vec2(x * w, y * h)));
            let at_mouse = by.map(|by| {
                let foot = (at + by).as_dvec2();
                let foot = view.screen_to_world((foot.x, foot.y), screen);
                Open { area, foot }
            });
            let fits = |open: &Open| {
                let board = board(open);
                board.is_in_window(screen) && !(still && board.button_at(at).is_some())
            };
            std::iter::once(home)
                .chain(at_mouse)
                .filter(fits)
                .min_by(compare)
        });
        self.open = open;
    }

    /// Where the mark of closed top area `top` stands, for a review shot.
    pub fn foot_of(&self, top: usize) -> Option<(f64, f64)> {
        let area = self.areas.iter().find(|area| area.top == top)?;
        Some(area.foot)
    }

    pub fn close(&mut self) {
        self.open = None;
    }

    /// The open sign. Panning, goals and money never move it. `round` is `pixel::round_on_map`.
    pub fn board(
        &self,
        locks: &Locks,
        view: &View,
        screen: (f64, f64),
        round: fn(Vec2, Vec2) -> Vec2,
    ) -> Option<Board> {
        let open = self.open.as_ref()?;
        Some(self.board_of(open, locks, view, screen, round))
    }

    fn board_of(
        &self,
        open: &Open,
        locks: &Locks,
        view: &View,
        screen: (f64, f64),
        round: fn(Vec2, Vec2) -> Vec2,
    ) -> Board {
        let area = &self.areas[open.area];
        let needed = needed(&area.conditions, locks.goals());
        let price = locks.price(area.top);
        let pays = area.multiplier != 1.0;
        let far = area.is_far(locks);
        let names = area.on_sign.height();
        let mut h = height(names, pays, needed.is_some() && !far, price.is_some());
        if far {
            h += ROW_H * if needed.is_some() { 2.0 } else { 1.0 };
        }
        let foot = on_map(open.foot, view.world_pixels());
        let foot = round(foot, view.pixel(AREAS[0].min, screen));
        Board {
            area: open.area,
            top: area.top,
            rect: Rect::new(foot.x - BOARD_W / 2.0, foot.y - LEGS - h, BOARD_W, h),
            needed,
            price,
            far,
        }
    }

    /// The top area whose sign is open.
    pub fn open_area(&self) -> Option<usize> {
        self.open.as_ref().map(|open| self.areas[open.area].top)
    }

    /// Draws `board` with what he can do about it now. `mouse` is where it points at it, `held`
    /// whether its button is down. Returns the tooltip.
    pub fn draw(
        &self,
        board: &Board,
        (goals, money): (u64, u64),
        (mouse, held): (Vec2, bool),
        font: &LabelFont,
    ) -> Option<Tip> {
        let (area, r) = (&self.areas[board.area], board.rect);
        for x in [r.x + LEG_X, r.right() - LEG_X - LEG_W] {
            let leg = Rect::new(x, r.bottom() - 4.0, LEG_W, LEGS + 4.0);
            ui::rounded_rect(leg, 0.0, hex(style::TEXT));
        }
        if board.far {
            ui::filled_card(r, hex(style::SAVINGS_TRACK), hex(style::SWITCH_OFF));
        } else {
            ui::card(r);
        }

        let mut y = r.y + TOP;
        let mut row = |h: f32| {
            y += h;
            Rect::new(r.x, y - h, r.w, h)
        };
        let (size, weight, line_h) = area.on_sign.look;
        let mut tip = None;
        for line in &area.on_sign.lines {
            let at = row(line_h);
            ui::text_centred(font, line, at, Look(size, weight, hex(style::TEXT)));
            if area.on_sign.cut && at.contains(mouse) {
                tip = Some(Tip::under(at, &area.name));
            }
        }
        if area.multiplier != 1.0 {
            let label = format!("Orders pay ×{}", area.multiplier);
            let pays = ui::strong(if board.far {
                style::TEXT_MUTED
            } else {
                style::ACCENT_STRONG
            });
            ui::text_centred(font, &label, row(ROW_H), pays);
        }
        let mut locked = |label: &str, picture: Picture, color: u32| {
            let at = row(ROW_H);
            let w = 15.0 + font.measure(label, ui::BODY, Weight::Regular);
            let (x, cy) = (pixel::round(at.center().x - w / 2.0), at.center().y);
            art::draw_picture(picture, Rect::new(x, cy - 6.0, 10.0, 12.0));
            ui::text(font, label, x + 15.0, cy, ui::body(color));
            at
        };
        let goals_label = board.needed.map(|needed| {
            let unit = if needed == 1 { "order" } else { "orders" };
            format!("{goals} / {needed} {unit}")
        });
        if board.far {
            locked("No open neighbour", Picture::LockFarSmall, style::TEXT);
            if let Some(label) = goals_label {
                ui::text_centred(font, &label, row(ROW_H), ui::body(style::TEXT_MUTED));
            }
            let label = shop_card::price(area.price);
            ui::text_centred(
                font,
                &label,
                board.price_slot(),
                ui::strong(style::TEXT_MUTED),
            );
            return tip;
        }
        if let Some((needed, label)) = board.needed.zip(goals_label) {
            let at = locked(&label, Picture::LockSmall, style::TEXT_MUTED);
            let bar = Rect::new(r.x + PAD, at.bottom() + BAR_GAP, r.w - 2.0 * PAD, BAR_H);
            ui::rounded_rect(bar, 3.0, hex(style::BAR_TRACK));
            if goals > 0 {
                let share = (goals as f64 / needed as f64) as f32;
                let w = (bar.w * share).max(BAR_H);
                ui::rounded_rect(Rect { w, ..bar }, 3.0, hex(style::TEXT_SUBTLE));
            }
        }

        let (Some(at), Some(price)) = (board.button(), board.price) else {
            return tip;
        };
        let hovered = at.contains(mouse);
        let label = shop_card::price(price);
        let says = match board.needed.map(|needed| needed - goals) {
            Some(1) => "1 more order needed".to_string(),
            Some(more) => format!("{more} more orders needed"),
            None if money < price => {
                format!("{} more needed", shop_card::price(price - money))
            }
            None => "Buy this area".to_string(),
        };
        if board.needed.is_none() && money < price {
            let top = Rect { h: 17.0, ..at };
            ui::text_centred(font, &label, top, ui::strong(style::TEXT_SUBTLE));
            shop_card::savings_bar(at, money, price);
        } else {
            let open = board.needed.is_none();
            let kind = if open {
                ButtonKind::Primary
            } else {
                ButtonKind::Disabled
            };
            let lit = hovered && open;
            let (face, ink) = ui::raised_held(at, kind.face(), lit, lit && held);
            ui::text_centred(font, &label, face, Look(ui::BODY, Weight::SemiBold, ink));
        }
        tip.or(hovered.then(|| Tip::under(at, &says)))
    }
}

/// Where the middle under the legs of a sign `room` high stands in an area, wholly inside it at the
/// first zoom where that fits.
fn foot(geometry: &Geometry, room: f32) -> (f64, f64) {
    let steps = ((crate::MAX_ZOOM - MIN_ZOOM) / crate::ZOOM_STEP) as u32;
    let mut zooms = (0..=steps).map(|i| MIN_ZOOM + f64::from(i) * crate::ZOOM_STEP);
    let fitted = zooms.find_map(|zoom| {
        let center = (0.0, 0.0);
        let scale = View { center, zoom }.world_pixels();
        let (x, y) = area_map::fit(geometry, vec2(BOARD_W, room) + 6.0, scale)?;
        Some((x, y + room as f64 / 2.0 / scale))
    });
    // A test proves that every area has room for one.
    fitted.unwrap_or(geometry.outline.min)
}

/// A place in the world in pixels from `AREAS[0].min`, at `scale` pixels per world.
fn on_map(at: (f64, f64), scale: f64) -> Vec2 {
    let origin = AREAS[0].min;
    vec2(
        ((at.0 - origin.0) * scale) as f32,
        ((at.1 - origin.1) * scale) as f32,
    )
}

/// The window and `TILE_MARGIN` around it.
fn near(screen: (f64, f64)) -> Rect {
    let window = Rect::new(0.0, 0.0, screen.0 as f32, screen.1 as f32);
    ui::inset(window, -osm_walker::labels::TILE_MARGIN as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::noto_measure;
    use osm_walker::areas;
    use osm_walker::conditions;
    use osm_walker::player::{self, PLAYER};
    use std::collections::BTreeSet;

    const SCREEN: (f64, f64) = (800.0, 600.0);

    fn closed(goals: u64, price: u64) -> World {
        let mut world = conditions::areas();
        for area in 0..AREAS.len() {
            world.set_conditions(area, vec![Condition::GoalsCompleted(goals)]);
            world.set_price(area, price);
            world.set_multiplier(area, 1.5);
        }
        world
    }

    /// Every area closed by `goals` and `price` but one next to `ж.к. Гоце Делчев`, for a player who
    /// has reached 12 goals.
    pub fn all_closed(goals: u64, price: u64) -> (Signs, Locks) {
        let mut world = closed(goals, price);
        let top = areas::index_of("ж.к. Гоце Делчев").unwrap();
        let near = areas::NEIGHBOURS[top].iter().min().unwrap();
        world.set_conditions(*near, Vec::new());
        world.set_price(*near, 0);
        let locks = Locks::new(&world, 12, BTreeSet::new());
        (Signs::new(&world, &locks, &noto_measure), locks)
    }

    pub fn view(center: (f64, f64), zoom: f64) -> View {
        View { center, zoom }
    }

    #[test]
    fn every_area_has_room_for_a_whole_sign_when_zoomed_in() {
        let world = closed(25, 99999);
        let locks = Locks::new(&world, 0, BTreeSet::new());
        let signs = Signs::new(&world, &locks, &noto_measure);
        assert_eq!(signs.areas.len(), AREAS.len());
        let outside = |a: &&Closed| a.foot == a.geometry.outline.min;
        assert_eq!(signs.areas.iter().filter(outside).count(), 0);
        assert!(signs.areas.iter().all(|area| !area.on_sign.cut));
    }

    #[test]
    fn board_heights_are_pinned() {
        let heights = [
            height(20.0, false, true, false),
            height(20.0, false, false, true),
            height(20.0, true, false, true),
            height(20.0, false, true, true),
            height(40.0, true, true, true),
        ];
        assert_eq!(heights, [66.0, 77.0, 95.0, 104.0, 142.0]);
    }

    #[test]
    fn a_name_gets_shorter_then_smaller_and_is_cut_last() {
        let cases = [
            ("Център", "Център"),
            ("ж.к. Иван Вазов", "ж.к. Иван Вазов"),
            ("ж.к. Света Троица Нова", "ж.к. Света|Троица Нова"),
            ("ж.к. Противотуберкул", "Противотуберкул"),
        ];
        for (name, lines) in cases {
            let shown = Name::new(name, &noto_measure);
            assert_eq!((&*shown.lines.join("|"), shown.look.0), (lines, ui::LEAD));
            assert!(!shown.cut, "{name}");
        }
        let long = Name::new("ж.к. Непоносимодългоиметонаквартала", &noto_measure);
        assert!(long.lines[0].ends_with('…') && long.look.0 == ui::CAPTION && long.cut);
    }

    #[test]
    fn the_condition_that_needs_the_most_goals_is_shown_until_it_is_met() {
        let list = [5, 30, 20].map(Condition::GoalsCompleted);
        assert_eq!(needed(&list, 4), Some(30));
        assert_eq!(needed(&list, 29), Some(30));
        assert_eq!(needed(&list, 30), None);
        assert_eq!(needed(&[], 0), None);
    }

    const BAR: Rect = Rect {
        x: 12.0,
        y: 12.0,
        w: 500.0,
        h: 48.0,
    };

    fn next_door() -> usize {
        areas::index_of("ж.к. Гоце Делчев").unwrap()
    }

    /// The mouse moved to `at`, which is over `area`.
    fn moved(at: Vec2, area: usize) -> Pointer<'static> {
        Pointer {
            at: Some(at),
            area: Some(area),
            held: false,
            moved: true,
            blocked: &[BAR],
            player: None,
        }
    }

    /// The view with the foot of `top`'s sign at `at`.
    fn foot_at(signs: &Signs, top: usize, at: (f64, f64), zoom: f64) -> View {
        let foot = signs.areas.iter().find(|a| a.top == top).unwrap().foot;
        let from = (SCREEN.0 - at.0, SCREEN.1 - at.1);
        view(view(foot, zoom).screen_to_world(from, SCREEN), zoom)
    }

    fn board(signs: &Signs, locks: &Locks, view: &View) -> Option<Board> {
        signs.board(locks, view, SCREEN, std::ops::Add::add)
    }

    #[test]
    fn pointing_at_any_closed_area_opens_its_sign_at_every_zoom() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let far = areas::index_of("ж.к. Младост 1").unwrap();
        let mouse = vec2(400.0, 420.0);
        for zoom in [12.0, 13.0, 15.0, 19.0] {
            for (top, is_far) in [(near, false), (far, true)] {
                let view = foot_at(&signs, top, (400.0, 400.0), zoom);
                signs.point(&locks, &view, SCREEN, moved(mouse, top));
                let shown = board(&signs, &locks, &view).unwrap();
                assert_eq!((shown.top, shown.far), (top, is_far), "z{zoom}");
                assert_eq!(shown.button().is_none(), is_far, "z{zoom}");
            }
        }
        let view = foot_at(&signs, near, (400.0, 400.0), 15.0);
        let drag = Pointer {
            held: true,
            ..moved(mouse, near)
        };
        let chrome = Pointer {
            at: None,
            area: None,
            ..moved(mouse, near)
        };
        for pointer in [drag, chrome] {
            signs.close();
            signs.point(&locks, &view, SCREEN, pointer);
            assert_eq!(signs.open_area(), None);
        }
    }

    #[test]
    fn a_sign_opens_wherever_the_mouse_is_even_in_a_small_window_with_the_shop_open() {
        const SMALL: (f64, f64) = (480.0, 360.0);
        let blocked = [
            Rect::new(12.0, 12.0, 456.0, 72.0),
            Rect::new(204.0, 0.0, 276.0, 360.0),
            Rect::new(0.0, 342.0, 200.0, 18.0),
        ];
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let far = areas::index_of("ж.к. Младост 1").unwrap();
        let view = view(AREAS[near].min, 17.0);
        for (x, y) in (0..=479)
            .step_by(9)
            .flat_map(|x| (0..=359).step_by(9).map(move |y| (x, y)))
        {
            let at = vec2(x as f32, y as f32);
            for (top, moved_now) in [(near, true), (near, false), (far, true)] {
                signs.close();
                let pointer = Pointer {
                    moved: moved_now,
                    blocked: &blocked,
                    ..moved(at, top)
                };
                signs.point(&locks, &view, SMALL, pointer);
                let shown = signs.board(&locks, &view, SMALL, std::ops::Add::add);
                let shown = shown.unwrap_or_else(|| panic!("{at}"));
                assert!(shown.top == top && shown.is_in_window(SMALL), "{at}");
                assert!(moved_now || shown.button_at(at).is_none(), "{at}");
            }
        }
    }

    #[test]
    fn a_sign_over_the_chrome_stays_while_he_goes_to_its_price() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let view = foot_at(&signs, near, (400.0, 1200.0), 17.0);
        // Between the window's edge and the bar.
        signs.point(&locks, &view, SCREEN, moved(vec2(250.0, 5.0), near));
        let shown = board(&signs, &locks, &view).unwrap();
        assert!(shown.on_chrome(&[BAR]) > 0.0);
        let price = shown.button().unwrap().center();
        let other = *areas::NEIGHBOURS[near].iter().max().unwrap();
        for at in [vec2(250.0, 30.0), price] {
            assert!(shown.takes(at));
            signs.point(&locks, &view, SCREEN, moved(at, other));
            let now = board(&signs, &locks, &view).unwrap();
            assert_eq!((now.top, now.rect), (near, shown.rect));
        }
    }

    #[test]
    fn a_far_sign_closes_when_the_mouse_leaves_its_area() {
        let (mut signs, locks) = all_closed(13, 180);
        let far = areas::index_of("ж.к. Младост 1").unwrap();
        let other = *areas::NEIGHBOURS[far].iter().max().unwrap();
        let view = foot_at(&signs, far, (400.0, 400.0), 13.0);
        signs.point(&locks, &view, SCREEN, moved(vec2(400.0, 395.0), far));
        let on_board = board(&signs, &locks, &view).unwrap().rect.center();
        signs.point(&locks, &view, SCREEN, moved(on_board, other));
        assert_eq!(signs.open_area(), Some(other));
    }

    #[test]
    fn a_still_mouse_never_gets_a_price_under_it() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let view = foot_at(&signs, near, (400.0, 400.0), 15.0);
        signs.point(&locks, &view, SCREEN, moved(vec2(400.0, 420.0), near));
        let price = board(&signs, &locks, &view).unwrap().button().unwrap();
        signs.close();
        let still = Pointer {
            moved: false,
            ..moved(price.center(), near)
        };
        signs.point(&locks, &view, SCREEN, still);
        let shown = board(&signs, &locks, &view).unwrap();
        assert_eq!(shown.button_at(price.center()), None);
    }

    #[test]
    fn a_sign_moves_off_the_player_but_not_from_under_the_mouse() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let view = foot_at(&signs, near, (400.0, 400.0), 15.0);
        let mouse = vec2(400.0, 420.0);
        signs.point(&locks, &view, SCREEN, moved(mouse, near));
        let home = board(&signs, &locks, &view).unwrap().rect;
        let player = Some(home.center());
        let mut stands = |at| {
            let pointer = Pointer {
                player,
                ..moved(at, near)
            };
            signs.point(&locks, &view, SCREEN, pointer);
            board(&signs, &locks, &view).unwrap().rect
        };
        assert_eq!(stands(home.center()), home);
        assert!(!stands(mouse).contains(home.center()));
    }

    #[test]
    fn an_open_sign_stays_while_he_is_on_it_or_its_area_or_drags() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        let other = *areas::NEIGHBOURS[near].iter().max().unwrap();
        let view = foot_at(&signs, near, (400.0, 400.0), 15.0);
        signs.point(&locks, &view, SCREEN, moved(vec2(400.0, 420.0), near));
        let shown = board(&signs, &locks, &view).unwrap();
        let button = shown.button().unwrap().center();
        assert_eq!(shown.button_at(button), Some(near));
        assert_eq!(shown.button_at(shown.rect.point()), None);

        // Over the board, though that covers another area there.
        signs.point(&locks, &view, SCREEN, moved(button, other));
        assert_eq!(signs.open_area(), Some(near));
        let away = vec2(100.0, 500.0);
        let drag = Pointer {
            held: true,
            ..moved(away, other)
        };
        signs.point(&locks, &view, SCREEN, drag);
        assert_eq!(signs.open_area(), Some(near));
        signs.point(&locks, &view, SCREEN, moved(away, other));
        assert_ne!(signs.open_area(), Some(near));
    }

    #[test]
    fn a_sign_without_room_at_its_foot_stands_at_the_mouse() {
        let (mut signs, locks) = all_closed(13, 180);
        let near = next_door();
        for (foot, mouse) in [
            // Off the window, at each of its corners.
            ((-300.0, 300.0), vec2(1.0, 599.0)),
            ((-300.0, 300.0), vec2(799.0, 1.0)),
            ((400.0, 1200.0), vec2(799.0, 599.0)),
            // Under the bar.
            ((250.0, 100.0), vec2(250.0, 62.0)),
        ] {
            let view = foot_at(&signs, near, foot, 17.0);
            signs.close();
            signs.point(&locks, &view, SCREEN, moved(mouse, near));
            let shown = board(&signs, &locks, &view).unwrap_or_else(|| panic!("{mouse}"));
            assert!(shown.is_in_window(SCREEN) && shown.on_chrome(&[BAR]) == 0.0);
            assert!(ui::inset(shown.covers(), -0.1).contains(mouse), "{mouse}");
        }

        let (mouse, player) = (vec2(400.0, 300.0), vec2(400.0, 250.0));
        let view = foot_at(&signs, near, (-300.0, 300.0), 17.0);
        for (player, covers_him) in [(None, true), (Some(player), false)] {
            signs.close();
            let pointer = Pointer {
                player,
                ..moved(mouse, near)
            };
            signs.point(&locks, &view, SCREEN, pointer);
            let shown = board(&signs, &locks, &view).unwrap();
            assert_eq!(shown.rect.contains(vec2(400.0, 250.0)), covers_him);
        }
    }

    #[test]
    fn a_sign_keeps_its_foot_until_its_area_opens() {
        let (mut signs, locks) = all_closed(13, 180);
        let top = next_door();
        let here = foot_at(&signs, top, (400.0, 400.0), 16.0);
        let mouse = vec2(400.0, 420.0);
        signs.point(&locks, &here, SCREEN, moved(mouse, top));
        let shut = board(&signs, &locks, &here).unwrap();
        assert_eq!((shut.needed, shut.price), (Some(13), Some(180)));
        locks.goal_reached();
        let open = board(&signs, &locks, &here).unwrap();
        assert_eq!(open.needed, None);
        assert_eq!(open.covers().bottom(), shut.covers().bottom());
        assert!(open.covers().h < shut.covers().h);

        let far = areas::NEIGHBOURS[top].iter().copied();
        let far = far.filter(|&area| locks.is_top_closed(area) && !locks.borders_open(area));
        let far = far.min().unwrap();
        let player = player::new(200, Vec::new(), Default::default());
        let mut world = World::default();
        world.load(vec![(PLAYER, player)]).unwrap();
        assert!(world.buy_area(&locks, top) && world.money() == 20);
        // It was far until he bought the one next to it.
        signs.point(&locks, &here, SCREEN, moved(mouse, far));
        let next = board(&signs, &locks, &here).unwrap();
        assert_eq!((next.top, next.far), (far, false));
    }
}
