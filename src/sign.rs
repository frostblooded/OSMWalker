//! The signs in closed areas: a board on two legs with the area's name, what its goals pay, what is
//! left to open it, and its price, which is the button that buys it. Where none shows, a mark stands
//! for it (`mark`). They are part of the map: each
//! stands still in its area until the zoom changes.

use std::collections::HashSet;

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
/// Closer than this a far area has no sign, only its mark.
const FAR_ZOOM: f64 = 14.0;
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

const SMALL_NAME: NameLook = (ui::BODY, Weight::SemiBold, 18.0);
const SMALLEST_NAME: NameLook = (ui::CAPTION, Weight::SemiBold, 14.0);

/// The sizes of a kind of board.
struct Form {
    /// The one with whole texts, a progress bar and a name that may be cut.
    full: bool,
    w: f32,
    /// Beside the bar and the button.
    pad: f32,
    top: f32,
    bottom: f32,
    /// Over the button.
    gap: f32,
    /// From the board's sides to the legs.
    leg: f32,
}

/// The best first.
const FORMS: [Form; 2] = [
    Form {
        full: true,
        w: 152.0,
        pad: 10.0,
        top: 9.0,
        bottom: 10.0,
        gap: 7.0,
        leg: 26.0,
    },
    Form {
        full: false,
        w: 104.0,
        pad: 8.0,
        top: 6.0,
        bottom: 7.0,
        gap: 4.0,
        leg: 14.0,
    },
];

impl Form {
    /// The height of a board without its legs. A far one has a row without a bar in place of the
    /// condition.
    fn height(&self, names: f32, multiplier: bool, condition: bool, price: bool, far: bool) -> f32 {
        let part = |on: bool, h: f32| if on { h } else { 0.0 };
        let bar = part(self.full && !far, BAR_GAP + BAR_H);
        self.top
            + names
            + part(multiplier, ROW_H)
            + part(condition || far, ROW_H + bar)
            + part(price, self.gap + SLOT_H)
            + self.bottom
    }

    /// The lines of `name`, their look and whether they are cut; None when it doesn't fit.
    fn name(&self, name: &str, measure: Measure) -> Option<(Vec<String>, NameLook, bool)> {
        let max = self.w - 2.0 * NAME_PAD;
        let short = area_map::bare(name);
        let large = (ui::LEAD, Weight::Bold, 20.0);
        let tries = [
            (name, large),
            (short, large),
            (name, SMALL_NAME),
            (short, SMALLEST_NAME),
        ];
        let small_tries = [(short, SMALL_NAME), (short, SMALLEST_NAME)];
        let tries: &[_] = if self.full { &tries } else { &small_tries };
        let wrap =
            |name, (size, weight, _): NameLook| area_map::wrap(name, |s| measure(s, size, weight));
        for &(name, look) in tries {
            let fits = |lines: &Vec<&str>| lines.iter().all(|s| measure(s, look.0, look.1) <= max);
            let found = [Some(vec![name]), wrap(name, look)];
            if let Some(lines) = found.into_iter().flatten().find(fits) {
                return Some((lines.into_iter().map(str::to_string).collect(), look, false));
            }
        }
        if !self.full {
            return None;
        }
        let (size, weight, _) = SMALLEST_NAME;
        let lines = wrap(short, SMALLEST_NAME).unwrap_or(vec![short]);
        let cut = |s: &&str| ui::ellipsize(s, max, &|s: &str| measure(s, size, weight));
        Some((lines.iter().map(cut).collect(), SMALLEST_NAME, true))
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
}

impl Closed {
    /// Whether he can't buy it yet because it borders no open area.
    fn is_far(&self, locks: &Locks) -> bool {
        locks.price(self.top).is_some() && !locks.borders_open(self.top)
    }

    /// Whether its sign shows at `zoom`, if it has room for one.
    fn has_sign(&self, locks: &Locks, zoom: f64) -> bool {
        locks.is_top_closed(self.top) && (zoom <= FAR_ZOOM || !self.is_far(locks))
    }
}

/// Where the sign of an area stands at one zoom.
struct Sign {
    /// Index into `Signs::areas`.
    area: usize,
    form: &'static Form,
    name: Vec<String>,
    look: NameLook,
    cut: bool,
    /// The middle under its legs: they stay there when the board gets lower.
    foot: (f64, f64),
    /// How high it can ever be, legs and all.
    room: f32,
}

pub struct Signs {
    areas: Vec<Closed>,
    /// The signs and the zoom they were placed for.
    placed: Option<(f64, Vec<Sign>)>,
    marks: Marks,
}

/// A sign as it is on screen now.
pub struct Board {
    /// Index into the placed signs.
    sign: usize,
    /// Index into `AREAS`.
    top: usize,
    /// The board without its legs.
    rect: Rect,
    /// The board and its legs before rounding, so panning never changes what they cover.
    pub covers: Rect,
    /// The goals he needs, when he has fewer.
    needed: Option<u64>,
    price: Option<u64>,
    /// He can't buy it yet, because it borders no open area.
    far: bool,
}

impl Board {
    fn button(&self, form: &Form) -> Option<Rect> {
        self.price?;
        let (r, w) = (self.rect, self.rect.w - 2.0 * form.pad);
        let y = r.bottom() - form.bottom - SLOT_H;
        Some(Rect::new(r.x + form.pad, y, w, BUTTON_H))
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
    pub fn new(properties: &AreaProperties, locks: &Locks) -> Self {
        let mut tops = properties.tops();
        tops.retain(|&top| locks.is_top_closed(top));
        let closed = |top: usize| {
            let own = properties.get(top);
            Closed {
                top,
                name: properties.name(top).to_string(),
                conditions: own.conditions.clone(),
                price: own.price,
                multiplier: own.multiplier,
                geometry: area_map::geometry(&properties.members(top)),
            }
        };
        Signs {
            areas: tops.into_iter().map(closed).collect(),
            placed: None,
            marks: Marks::default(),
        }
    }

    /// The signs of the areas still closed, far ones only up to `FAR_ZOOM`, that stand at most `TILE_MARGIN` outside the window.
    /// Panning, goals and money never move one. `round` is `pixel::round_on_map`.
    pub fn lay_out(
        &mut self,
        locks: &Locks,
        view: &View,
        screen: (f64, f64),
        measure: Measure,
        round: fn(Vec2, Vec2) -> Vec2,
    ) -> Vec<Board> {
        if view.zoom < MIN_ZOOM {
            return Vec::new();
        }
        let scale = view.world_pixels();
        if self.placed.as_ref().is_none_or(|(at, _)| *at != view.zoom) {
            self.placed = Some((view.zoom, place(&self.areas, scale, measure)));
        }
        let (_, signs) = self.placed.as_ref().expect("set above");
        let offset = view.pixel(AREAS[0].min, screen);
        let near = near(screen);
        let board = |(i, sign): (usize, &Sign)| {
            let area = &self.areas[sign.area];
            let foot = on_map(sign.foot, scale);
            let at = foot + offset;
            if !near.contains(at) || !area.has_sign(locks, view.zoom) {
                return None;
            }
            let needed = needed(&area.conditions, locks.goals());
            let price = locks.price(area.top);
            let (w, names) = (sign.form.w, sign.look.2 * sign.name.len() as f32);
            let (pays, shut) = (area.multiplier != 1.0, needed.is_some());
            let far = area.is_far(locks);
            let h = sign.form.height(names, pays, shut, price.is_some(), far);
            let above = |foot: Vec2, h: f32| Rect::new(foot.x - w / 2.0, foot.y - h, w, h);
            let rounded = round(foot, offset) - vec2(0.0, LEGS);
            Some(Board {
                sign: i,
                top: area.top,
                rect: above(rounded, h),
                covers: above(at, h + LEGS),
                needed,
                price,
                far,
            })
        };
        signs.iter().enumerate().filter_map(board).collect()
    }

    fn sign(&self, board: &Board) -> (&Sign, &Closed) {
        let (_, signs) = self.placed.as_ref().expect("a board is of a placed sign");
        let sign = &signs[board.sign];
        (sign, &self.areas[sign.area])
    }

    /// The short names that the signs and marks last laid out show, on screen or not.
    pub fn names(&self, locks: &Locks, zoom: f64) -> HashSet<&str> {
        let placed = self.placed.as_ref().filter(|(at, _)| *at == zoom);
        let signs = placed.into_iter().flat_map(|(_, signs)| signs);
        let areas = signs.map(|sign| &self.areas[sign.area]);
        let signed = areas.filter(|area| area.has_sign(locks, zoom));
        let signed = signed.map(|area| area_map::bare(&area.name));
        signed.chain(self.mark_names()).collect()
    }

    /// The top area whose price is at `at`.
    pub fn button_at(&self, boards: &[Board], at: Vec2) -> Option<usize> {
        let button = |board: &Board| board.button(self.sign(board).0.form);
        let mut boards = boards.iter();
        let board = boards.find(|&board| button(board).is_some_and(|r| r.contains(at)))?;
        Some(board.top)
    }

    /// Where the price of top area `top` is, for a review shot.
    pub fn button_of(&self, boards: &[Board], top: usize) -> Option<Rect> {
        let board = boards.iter().find(|board| board.top == top)?;
        board.button(self.sign(board).0.form)
    }

    /// Draws `boards` with what he can do about them now. `mouse` is where it points at them, `held`
    /// whether its button is down. Returns the tooltip.
    pub fn draw(
        &self,
        boards: &[Board],
        (goals, money): (u64, u64),
        (mouse, held): (Vec2, bool),
        font: &LabelFont,
    ) -> Option<Tip> {
        let window = Rect::new(0.0, 0.0, screen_width(), screen_height());
        let window = ui::inset(window, -8.0);
        let mut tip = None;
        for board in boards.iter().filter(|b| b.covers.overlaps(&window)) {
            let shown = self.draw_board(board, (goals, money), (mouse, held), font);
            tip = tip.or(shown);
        }
        tip
    }

    fn draw_board(
        &self,
        board: &Board,
        (goals, money): (u64, u64),
        (mouse, held): (Vec2, bool),
        font: &LabelFont,
    ) -> Option<Tip> {
        let (sign, area) = self.sign(board);
        let (form, r) = (sign.form, board.rect);
        for x in [r.x + form.leg, r.right() - form.leg - LEG_W] {
            let leg = Rect::new(x, r.bottom() - 4.0, LEG_W, LEGS + 4.0);
            ui::rounded_rect(leg, 0.0, hex(style::TEXT));
        }
        if board.far {
            ui::filled_card(r, hex(style::SAVINGS_TRACK), hex(style::SWITCH_OFF));
        } else {
            ui::card(r);
        }

        let mut y = r.y + form.top;
        let mut row = |h: f32| {
            y += h;
            Rect::new(r.x, y - h, r.w, h)
        };
        let (size, weight, line_h) = sign.look;
        let mut tip = None;
        for line in &sign.name {
            let at = row(line_h);
            ui::text_centred(font, line, at, Look(size, weight, hex(style::TEXT)));
            if sign.cut && at.contains(mouse) {
                tip = Some(Tip::under(at, &area.name));
            }
        }
        if area.multiplier != 1.0 {
            let goals = if form.full { "Goals pay" } else { "Goals" };
            let label = format!("{goals} ×{}", area.multiplier);
            let look = ui::strong(if board.far {
                style::TEXT_MUTED
            } else {
                style::ACCENT_STRONG
            });
            ui::text_centred(font, &label, row(ROW_H), look);
        }
        let padlock = if board.far {
            Picture::LockFarSmall
        } else {
            Picture::LockSmall
        };
        let mut locked = |label: &str, color: u32| {
            let at = row(ROW_H);
            let w = 15.0 + font.measure(label, ui::BODY, Weight::Regular);
            let (x, cy) = (pixel::round(at.center().x - w / 2.0), at.center().y);
            art::draw_picture(padlock, Rect::new(x, cy - 6.0, 10.0, 12.0));
            ui::text(font, label, x + 15.0, cy, ui::body(color));
            at
        };
        if board.far {
            let label = if form.full {
                "No open neighbour"
            } else {
                "Too far"
            };
            locked(label, style::TEXT);
        } else if let Some(needed) = board.needed {
            let unit = match (form.full, needed) {
                (false, _) => "",
                (true, 1) => " goal",
                (true, _) => " goals",
            };
            let label = format!("{goals} / {needed}{unit}");
            let at = locked(&label, style::TEXT_MUTED);
            if form.full {
                let y = at.bottom() + BAR_GAP;
                let bar = Rect::new(r.x + form.pad, y, r.w - 2.0 * form.pad, BAR_H);
                ui::rounded_rect(bar, 3.0, hex(style::BAR_TRACK));
                if goals > 0 {
                    let share = (goals as f64 / needed as f64) as f32;
                    let w = (bar.w * share).max(BAR_H);
                    ui::rounded_rect(Rect { w, ..bar }, 3.0, hex(style::TEXT_SUBTLE));
                }
            }
        }

        let (Some(at), Some(price)) = (board.button(form), board.price) else {
            return tip;
        };
        let hovered = at.contains(mouse);
        let label = shop_card::price(price);
        let says = match board.needed.map(|needed| needed - goals) {
            None if board.far => "Open an area next to it first".to_string(),
            Some(1) if board.far => "Needs an open area next to it and 1 more goal".to_string(),
            Some(more) if board.far => {
                format!("Needs an open area next to it and {more} more goals")
            }
            Some(1) => "1 more goal needed".to_string(),
            Some(more) => format!("{more} more goals needed"),
            None if money < price => {
                format!("{} more needed", shop_card::price(price - money))
            }
            None => "Buy this area".to_string(),
        };
        if board.far {
            ui::text_centred(font, &label, at, ui::strong(style::TEXT_MUTED));
        } else if board.needed.is_none() && money < price {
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

/// The signs of all `areas` that have room for one at `scale` pixels per world.
fn place(areas: &[Closed], scale: f64, measure: Measure) -> Vec<Sign> {
    let areas = areas.iter().enumerate();
    areas
        .filter_map(|(i, area)| place_one(i, area, scale, measure))
        .collect()
}

/// The sign of `area`, the `i`th, wholly inside it with every row it can ever have.
fn place_one(i: usize, area: &Closed, scale: f64, measure: Measure) -> Option<Sign> {
    FORMS.iter().find_map(|form| {
        let (name, look, cut) = form.name(&area.name, measure)?;
        let names = look.2 * name.len() as f32;
        let (pays, shut) = (area.multiplier != 1.0, !area.conditions.is_empty());
        let priced = area.price > 0;
        // Room for both, so its feet stay when an area next to it opens.
        let near = form.height(names, pays, shut, priced, false);
        let room = near.max(form.height(names, pays, shut, priced, priced)) + LEGS;
        let (x, y) = area_map::fit(&area.geometry, vec2(form.w, room) + 6.0, scale)?;
        Some(Sign {
            area: i,
            form,
            name,
            look,
            cut,
            foot: (x, y + room as f64 / 2.0 / scale),
            room,
        })
    })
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
        (Signs::new(&properties, &locks), locks)
    }

    pub fn view(center: (f64, f64), zoom: f64) -> View {
        View { center, zoom }
    }

    #[test]
    fn every_area_has_room_for_a_whole_sign_when_zoomed_in() {
        let properties = closed(25, 99999);
        let signs = Signs::new(&properties, &Locks::new(&properties, 0, BTreeSet::new()));
        let scale = view((0.0, 0.0), crate::MAX_ZOOM).world_pixels();
        let placed = place(&signs.areas, scale, &noto_measure);
        // An area without one could never be bought.
        assert_eq!(placed.len(), AREAS.len());
        assert!(placed.iter().all(|sign| !sign.cut));
    }

    #[test]
    fn board_heights_are_pinned() {
        let [full, small] = &FORMS;
        let heights = [
            full.height(20.0, false, true, false, false),
            full.height(20.0, false, false, true, false),
            full.height(20.0, true, false, true, false),
            full.height(20.0, false, true, true, false),
            full.height(40.0, true, true, true, false),
            small.height(18.0, false, true, true, false),
            full.height(20.0, false, false, true, true),
            full.height(20.0, false, true, true, true),
            small.height(18.0, false, false, true, true),
        ];
        assert_eq!(
            heights,
            [66.0, 77.0, 95.0, 104.0, 142.0, 84.0, 95.0, 95.0, 84.0]
        );
    }

    #[test]
    fn a_name_gets_shorter_then_smaller_and_only_the_full_board_cuts_it() {
        let [full, small] = &FORMS;
        let of = |form: &Form, name: &str| {
            let (lines, look, cut) = form.name(name, &noto_measure)?;
            Some((lines.join("|"), look.0, cut))
        };
        let some = |s: &str, size, cut| Some((s.to_string(), size, cut));
        let cases = [
            ("Център", "Център", ui::LEAD),
            ("ж.к. Иван Вазов", "ж.к. Иван Вазов", ui::LEAD),
            ("ж.к. Света Троица Нова", "ж.к. Света|Троица Нова", ui::LEAD),
            ("ж.к. Противотуберкул", "Противотуберкул", ui::LEAD),
        ];
        for (name, lines, size) in cases {
            assert_eq!(of(full, name), some(lines, size, false), "{name}");
        }
        assert_eq!(of(small, "ж.к. Иван"), some("Иван", ui::BODY, false));
        let long = "ж.к. Непоносимодългоиметонаквартала";
        assert_eq!(of(small, long), None);
        let (cut, size, was_cut) = of(full, long).unwrap();
        assert!(cut.ends_with('…') && size == ui::CAPTION && was_cut);
    }

    #[test]
    fn the_condition_that_needs_the_most_goals_is_shown_until_it_is_met() {
        let list = [5, 30, 20].map(Condition::GoalsCompleted);
        assert_eq!(needed(&list, 4), Some(30));
        assert_eq!(needed(&list, 29), Some(30));
        assert_eq!(needed(&list, 30), None);
        assert_eq!(needed(&[], 0), None);
    }

    #[test]
    fn a_sign_keeps_its_feet_until_its_area_opens() {
        let (mut signs, locks) = all_closed(13, 180);
        let top = areas::index_of("ж.к. Гоце Делчев").unwrap();
        let of = |boards: Vec<Board>| boards.into_iter().find(|b| b.top == top);
        let (min, max) = (AREAS[top].min, AREAS[top].max);
        let here = view(((min.0 + max.0) / 2.0, (min.1 + max.1) / 2.0), 16.0);
        let mut lay_out = |zoom| {
            let view = View { zoom, ..here };
            signs.lay_out(&locks, &view, SCREEN, &noto_measure, std::ops::Add::add)
        };
        assert!(of(lay_out(12.0)).is_none());
        let shut = of(lay_out(16.0)).unwrap();
        assert_eq!((shut.needed, shut.price), (Some(13), Some(180)));

        locks.goal_reached();
        let boards = lay_out(16.0);
        let open = boards.iter().find(|b| b.top == top).unwrap();
        assert_eq!(open.needed, None);
        assert_eq!(open.covers.bottom(), shut.covers.bottom());
        assert!(open.covers.h < shut.covers.h);
        let button = signs.button_of(&boards, top).unwrap();
        assert_eq!(signs.button_at(&boards, button.center()), Some(top));
        let name = open.rect.point() + vec2(open.rect.w / 2.0, 15.0);
        assert_eq!(signs.button_at(&boards, name), None);
        assert!(signs.names(&locks, 16.0).contains("Гоце Делчев"));

        let mut save = osm_walker::save::Save {
            money: 200,
            ..Default::default()
        };
        assert!(save.buy_area(&locks, top) && save.money == 20);
        assert!(
            of(signs.lay_out(&locks, &here, SCREEN, &noto_measure, std::ops::Add::add)).is_none()
        );
        assert!(!signs.names(&locks, 16.0).contains("Гоце Делчев"));
    }

    #[test]
    fn a_far_area_has_no_sign_close_up_until_an_area_next_to_it_opens() {
        let (mut signs, locks) = all_closed(12, 180);
        let next = areas::index_of("ж.к. Гоце Делчев").unwrap();
        let far = areas::NEIGHBOURS[next].iter().copied();
        let far = far.filter(|&area| locks.is_top_closed(area) && !locks.borders_open(area));
        let far = far.min().unwrap();
        let mut board = |locks: &Locks, zoom| {
            let view = view(AREAS[far].min, zoom);
            let round = std::ops::Add::add;
            let boards = signs.lay_out(locks, &view, (1e6, 1e6), &noto_measure, round);
            boards.into_iter().find(|b| b.top == far)
        };
        assert!(board(&locks, 17.0).is_none());
        let mut save = osm_walker::save::Save {
            money: 360,
            ..Default::default()
        };
        assert!(!save.buy_area(&locks, far) && save.buy_area(&locks, next));
        assert!(!board(&locks, 17.0).unwrap().far);
        assert!(save.buy_area(&locks, far));
        assert!(board(&locks, 17.0).is_none());
    }

    #[test]
    fn a_far_sign_keeps_its_feet_when_an_area_next_to_it_opens() {
        // Large enough for a sign at the furthest zoom that shows far ones.
        let far = areas::index_of("Център").unwrap();
        let properties = closed(0, 100);
        let near = *areas::NEIGHBOURS[far].iter().min().unwrap();
        let board = |bought| {
            let locks = Locks::new(&properties, 0, bought);
            let mut signs = Signs::new(&properties, &locks);
            let view = view(AREAS[far].min, FAR_ZOOM);
            let round = std::ops::Add::add;
            let boards = signs.lay_out(&locks, &view, (4000.0, 4000.0), &noto_measure, round);
            boards.into_iter().find(|b| b.top == far).unwrap()
        };
        let before = board(BTreeSet::new());
        let after = board(BTreeSet::from([near]));
        assert!(before.far && !after.far);
        assert!(after.covers.h < before.covers.h);
        assert_eq!(after.covers.bottom(), before.covers.bottom());
    }
}
