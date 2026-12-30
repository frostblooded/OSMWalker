//! The marks and the sign of closed areas. Every closed area has a mark (`mark`); pointing at one he
//! can work towards opens its sign: a board on two legs with the area's name, what its goals pay,
//! what is left to open it, and its price, which is the button that buys it. A mark is part of the
//! map: it stands still in its area.

use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::areas::AREAS;
use osm_walker::conditions::{AreaProperties, Condition, Locks};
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
/// Signs open from this zoom on: the one he starts at.
const SIGN_ZOOM: f64 = crate::START_ZOOM;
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
    /// The chrome, which a sign never goes under.
    pub blocked: &'a [Rect],
    /// The player's middle; he is drawn over a sign.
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
    /// The goals he needs, when he has fewer.
    needed: Option<u64>,
    price: Option<u64>,
}

impl Board {
    /// Where its price is.
    pub fn button(&self) -> Option<Rect> {
        self.price?;
        let (r, w) = (self.rect, BOARD_W - 2.0 * PAD);
        let y = r.bottom() - BOTTOM - SLOT_H;
        Some(Rect::new(r.x + PAD, y, w, BUTTON_H))
    }

    /// The top area whose price is at `at`.
    pub fn button_at(&self, at: Vec2) -> Option<usize> {
        self.button()?.contains(at).then_some(self.top)
    }

    fn covers(&self) -> Rect {
        let h = self.rect.h + LEGS;
        Rect { h, ..self.rect }
    }

    /// Whether the board, without its legs, is in the window and off the chrome.
    fn is_clear(&self, screen: (f64, f64), blocked: &[Rect]) -> bool {
        let r = self.rect;
        let inside = r.x >= 0.0 && r.y >= 0.0 && r.right() <= screen.0 as f32;
        inside && r.bottom() <= screen.1 as f32 && !blocked.iter().any(|b| b.overlaps(&r))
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
    pub fn new(properties: &AreaProperties, locks: &Locks, measure: Measure) -> Self {
        let mut tops = properties.tops();
        tops.retain(|&top| locks.is_top_closed(top));
        let closed = |top: usize| {
            let own = properties.get(top);
            let geometry = area_map::geometry(&properties.members(top));
            let on_sign = Name::new(properties.name(top), measure);
            let (pays, shut) = (own.multiplier != 1.0, !own.conditions.is_empty());
            let room = height(on_sign.height(), pays, shut, own.price > 0) + LEGS;
            Closed {
                top,
                name: properties.name(top).to_string(),
                conditions: own.conditions.clone(),
                price: own.price,
                multiplier: own.multiplier,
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

    /// Opens and closes signs as he points; call it once a frame. Only a move of the mouse or a zoom
    /// opens one: a map that glides under it, or a purchase, never puts a price where he is about to
    /// click. The open sign wins over the areas it covers, so he can always reach its price.
    pub fn point(&mut self, locks: &Locks, view: &View, screen: (f64, f64), pointer: Pointer) {
        let zoomed = std::mem::replace(&mut self.zoom, view.zoom) != view.zoom;
        let can_open = |area: &Closed| locks.is_top_closed(area.top) && !area.is_far(locks);
        let closed = |open: &Open| !can_open(&self.areas[open.area]);
        if view.zoom < SIGN_ZOOM || self.open.as_ref().is_some_and(closed) {
            self.open = None;
        }
        if pointer.held {
            return;
        }
        let board = |open: &Open| self.board_of(open, locks, view, screen, std::ops::Add::add);
        let is_clear = |open: &Open| board(open).is_clear(screen, pointer.blocked);
        let stays = |open: &Open| {
            let on_area = pointer.area == Some(self.areas[open.area].top);
            let on = |at| on_area || board(open).covers().contains(at);
            pointer.at.is_some_and(on) && is_clear(open)
        };
        if self.open.as_ref().is_some_and(stays) {
            return;
        }
        let may_open = view.zoom >= SIGN_ZOOM && (pointer.moved || zoomed);
        let area = pointer.area.filter(|_| may_open).and_then(|top| {
            let mut areas = self.areas.iter();
            areas.position(|area| area.top == top && can_open(area))
        });
        let open = pointer.at.zip(area).and_then(|(at, area)| {
            let foot = self.areas[area].foot;
            let home = Open { area, foot };
            let (w, h) = (BOARD_W, board(&home).covers().h);
            let ys = [0.0, h, h / 2.0];
            let by = ys
                .into_iter()
                .flat_map(|y| [0.0, -w / 2.0, w / 2.0].map(|x| vec2(x, y)));
            let at_mouse = by.map(|by| {
                let foot = (at + by).as_dvec2();
                let foot = view.screen_to_world((foot.x, foot.y), screen);
                Open { area, foot }
            });
            let mut clear: Vec<Open> = std::iter::once(home)
                .chain(at_mouse)
                .filter(is_clear)
                .collect();
            let misses_him = |open: &Open| {
                let on_him = |at| ui::inset(board(open).rect, -PLAYER_R).contains(at);
                !pointer.player.is_some_and(on_him)
            };
            let best = clear.iter().position(misses_him).unwrap_or(0);
            (!clear.is_empty()).then(|| clear.swap_remove(best))
        });
        self.open = open;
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
        let h = height(
            area.on_sign.height(),
            pays,
            needed.is_some(),
            price.is_some(),
        );
        let foot = on_map(open.foot, view.world_pixels());
        let foot = round(foot, view.pixel(AREAS[0].min, screen));
        Board {
            area: open.area,
            top: area.top,
            rect: Rect::new(foot.x - BOARD_W / 2.0, foot.y - LEGS - h, BOARD_W, h),
            needed,
            price,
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
        ui::card(r);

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
            let label = format!("Goals pay ×{}", area.multiplier);
            ui::text_centred(font, &label, row(ROW_H), ui::strong(style::ACCENT_STRONG));
        }
        if let Some(needed) = board.needed {
            let unit = if needed == 1 { "goal" } else { "goals" };
            let label = format!("{goals} / {needed} {unit}");
            let at = row(ROW_H);
            let w = 15.0 + font.measure(&label, ui::BODY, Weight::Regular);
            let (x, cy) = (pixel::round(at.center().x - w / 2.0), at.center().y);
            art::draw_picture(Picture::LockSmall, Rect::new(x, cy - 6.0, 10.0, 12.0));
            ui::text(font, &label, x + 15.0, cy, ui::body(style::TEXT_MUTED));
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
            Some(1) => "1 more goal needed".to_string(),
            Some(more) => format!("{more} more goals needed"),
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
    use std::collections::BTreeSet;

    const SCREEN: (f64, f64) = (800.0, 600.0);

    fn closed(goals: u64, price: u64) -> AreaProperties {
        let mut properties = AreaProperties::default();
        for area in 0..AREAS.len() {
            properties.set_conditions(area, vec![Condition::GoalsCompleted(goals)]);
            properties.set_price(area, price);
            properties.set_multiplier(area, 1.5);
        }
        properties
    }

    /// Every area closed by `goals` and `price` but one next to `ж.к. Гоце Делчев`, for a player who
    /// has reached 12 goals.
    pub fn all_closed(goals: u64, price: u64) -> (Signs, Locks) {
        let mut properties = closed(goals, price);
        let top = areas::index_of("ж.к. Гоце Делчев").unwrap();
        let near = areas::NEIGHBOURS[top].iter().min().unwrap();
        properties.set_conditions(*near, Vec::new());
        properties.set_price(*near, 0);
        let locks = Locks::new(&properties, 12, BTreeSet::new());
        (Signs::new(&properties, &locks, &noto_measure), locks)
    }

    pub fn view(center: (f64, f64), zoom: f64) -> View {
        View { center, zoom }
    }

    #[test]
    fn every_area_has_room_for_a_whole_sign_when_zoomed_in() {
        let properties = closed(25, 99999);
        let locks = Locks::new(&properties, 0, BTreeSet::new());
        let signs = Signs::new(&properties, &locks, &noto_measure);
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
    fn only_pointing_at_a_near_area_close_up_opens_its_sign() {
        let (mut signs, locks) = all_closed(13, 180);
        let (near, mouse) = (next_door(), vec2(400.0, 420.0));
        let far = areas::index_of("гр. Банкя").unwrap();
        let mut opens = |zoom, pointer| {
            signs.close();
            let view = foot_at(&signs, near, (400.0, 400.0), zoom);
            signs.zoom = zoom;
            signs.point(&locks, &view, SCREEN, pointer);
            signs.open_area()
        };
        assert_eq!(opens(15.0, moved(mouse, near)), Some(near));
        assert_eq!(opens(14.75, moved(mouse, near)), None);
        assert_eq!(opens(15.0, moved(mouse, far)), None);
        let still = |held, moved_now| Pointer {
            held,
            moved: moved_now,
            ..moved(mouse, near)
        };
        assert_eq!(opens(15.0, still(false, false)), None, "the map glided");
        assert_eq!(opens(15.0, still(true, true)), None, "a drag");
        let chrome = Pointer {
            at: None,
            area: None,
            ..moved(mouse, near)
        };
        assert_eq!(opens(15.0, chrome), None);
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
            assert!(shown.is_clear(SCREEN, &[BAR]), "{mouse}");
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
    fn a_sign_keeps_its_foot_until_its_area_opens_and_the_next_waits_for_the_mouse() {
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
        let mut save = osm_walker::save::Save {
            money: 200,
            ..Default::default()
        };
        assert!(save.buy_area(&locks, top) && save.money == 20);
        let still = Pointer {
            moved: false,
            ..moved(mouse, far)
        };
        signs.point(&locks, &here, SCREEN, still);
        assert_eq!(signs.open_area(), None);
        // It was far until he bought the one next to it.
        signs.point(&locks, &here, SCREEN, moved(mouse, far));
        assert_eq!(signs.open_area(), Some(far));
    }
}
