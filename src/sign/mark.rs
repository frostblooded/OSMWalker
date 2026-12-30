//! The marks of the closed areas that show no sign: a small board on one post, its colours and
//! symbol telling what he can do about the area, and the area's name under it. The nearer to
//! buying, the larger.

use macroquad::prelude::*;
use osm_walker::View;
use osm_walker::areas::AREAS;
use osm_walker::conditions::Locks;
use osm_walker::style::{self, hex};

use super::{Closed, MIN_ZOOM, Signs, needed, on_map};
use crate::area_map;
use crate::art::{self, Picture};
use crate::label_draw::{LabelFont, Weight};
use crate::shop_card;
use crate::ui::{self, Look, Measure, Tip};

/// From this zoom on names stand under the marks, and far ones are `Small`.
const NAMES_ZOOM: f64 = 12.5;
const NAME_H: f32 = 14.0;
/// Between a mark's foot and its name.
const NAME_GAP: f32 = 2.0;
/// A name goes this many times wider than its area at most.
const NAME_OVER: f32 = 2.2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Size {
    Dot,
    Mini,
    Small,
    Large,
}

impl Size {
    /// The whole mark, its rim and post included.
    fn whole(self) -> Vec2 {
        match self {
            Size::Dot => vec2(7.0, 7.0),
            Size::Mini => vec2(12.0, 15.0),
            Size::Small => vec2(18.0, 22.0),
            Size::Large => vec2(24.0, 28.0),
        }
    }

    fn over(self, foot: Vec2) -> Rect {
        let size = self.whole();
        Rect::new(foot.x - size.x / 2.0, foot.y - size.y, size.x, size.y)
    }

    fn smaller(self) -> Self {
        match self {
            Size::Large => Size::Small,
            Size::Small => Size::Mini,
            Size::Mini | Size::Dot => Size::Dot,
        }
    }
}

/// What he can do about an area.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// It borders no open area.
    Far,
    /// He needs this many goals more.
    Shut(u64),
    /// He can't pay for it.
    Dear,
    Buyable,
}

/// A mark in pixels from `AREAS[0].min`, as `Signs::marks` placed it for one zoom.
struct Placed {
    /// Index into `Signs::areas`.
    area: usize,
    foot: Vec2,
    size: Size,
    name: Option<Rect>,
}

#[derive(Default)]
pub(super) struct Marks {
    /// Where a mark stands in each of `Signs::areas`: at the foot of its first sign, so the sign
    /// takes its place when he zooms in.
    feet: Vec<(f64, f64)>,
    /// The marks, and the zoom, goals and number of areas bought they were placed for.
    placed: Option<((f64, u64, usize), Vec<Placed>)>,
}

/// A mark as it is on screen now.
pub struct Mark {
    /// Index into `Signs::areas`.
    area: usize,
    /// Index into `AREAS`.
    top: usize,
    foot: Vec2,
    size: Size,
    state: State,
    name: Option<Rect>,
    /// The mark, and its name if it has one, before rounding, so panning never changes what they
    /// cover.
    pub covers: [Option<Rect>; 2],
}

impl Signs {
    /// The marks of the closed areas without a sign, at most `TILE_MARGIN` outside the window. Call
    /// it after `lay_out`, with the same arguments.
    pub fn marks(
        &mut self,
        locks: &Locks,
        money: u64,
        view: &View,
        screen: (f64, f64),
        measure: Measure,
        round: fn(Vec2, Vec2) -> Vec2,
    ) -> Vec<Mark> {
        if view.zoom < MIN_ZOOM {
            return Vec::new();
        }
        if self.marks.feet.is_empty() {
            self.marks.feet = self.areas.iter().map(|a| foot(a, measure)).collect();
        }
        let key = (view.zoom, locks.goals(), locks.bought().len());
        if self.marks.placed.as_ref().is_none_or(|(at, _)| *at != key) {
            self.marks.placed = Some((key, self.place_marks(locks, view, measure)));
        }
        let (_, placed) = self.marks.placed.as_ref().expect("set above");
        let offset = view.pixel(AREAS[0].min, screen);
        let near = super::near(screen);
        let mark = |placed: &Placed| {
            let at = placed.foot + offset;
            let area = &self.areas[placed.area];
            let foot = round(placed.foot, offset);
            near.contains(at).then(|| Mark {
                area: placed.area,
                top: area.top,
                foot,
                size: placed.size,
                state: state(area, locks, money),
                name: placed.name.map(|r| r.offset(foot - placed.foot)),
                covers: [
                    Some(placed.size.over(at)),
                    placed.name.map(|r| r.offset(offset)),
                ],
            })
        };
        placed.iter().filter_map(mark).collect()
    }

    /// Those next to an open area first, then the largest areas: a later one gets smaller while it
    /// touches an earlier one or a sign. Two dots may touch: every area keeps its mark.
    fn place_marks(&self, locks: &Locks, view: &View, measure: Measure) -> Vec<Placed> {
        let scale = view.world_pixels();
        let (_, signs) = self.placed.as_ref().expect("laid out before");
        let signs = signs.iter().filter(|sign| {
            let area = &self.areas[sign.area];
            area.has_sign(locks, view.zoom)
        });
        let (signed, boards): (Vec<usize>, Vec<Rect>) = signs
            .map(|sign| {
                let (foot, w) = (on_map(sign.foot, scale), sign.form.w);
                let room = Rect::new(foot.x - w / 2.0, foot.y - sign.room, w, sign.room);
                (sign.area, room)
            })
            .unzip();
        let size = |area: &Closed| {
            let outline = &area.geometry.outline;
            (outline.max.0 - outline.min.0) * (outline.max.1 - outline.min.1)
        };
        let mut left: Vec<usize> = (0..self.areas.len())
            .filter(|i| locks.is_top_closed(self.areas[*i].top) && !signed.contains(i))
            .collect();
        left.sort_by(|&a, &b| {
            let [a, b] = [a, b].map(|i| &self.areas[i]);
            let far = a.is_far(locks).cmp(&b.is_far(locks));
            far.then(size(b).total_cmp(&size(a)))
        });

        let mut marks: Vec<Placed> = Vec::new();
        for area in left {
            let foot = on_map(self.marks.feet[area], scale);
            let mut size = match self.areas[area].is_far(locks) {
                false => Size::Large,
                true if view.zoom >= NAMES_ZOOM => Size::Small,
                true => Size::Mini,
            };
            let taken = |size: Size| {
                let r = size.over(foot);
                let mut others = marks.iter().map(|mark| mark.size.over(mark.foot));
                others.any(|other| other.overlaps(&r)) || boards.iter().any(|b| b.overlaps(&r))
            };
            while size > Size::Dot && taken(size) {
                size = size.smaller();
            }
            marks.push(Placed {
                area,
                foot,
                size,
                name: None,
            });
        }
        if view.zoom < NAMES_ZOOM {
            return marks;
        }
        for i in 0..marks.len() {
            let (area, foot) = (&self.areas[marks[i].area], marks[i].foot);
            let name = area_map::bare(&area.name);
            let w = measure(name, ui::CAPTION, Weight::SemiBold);
            let outline = &area.geometry.outline;
            if w > NAME_OVER * ((outline.max.0 - outline.min.0) * scale) as f32 {
                continue;
            }
            let r = Rect::new(foot.x - w / 2.0, foot.y + NAME_GAP, w, NAME_H);
            // The halo's width.
            let halo = ui::inset(r, -2.0);
            let hits = |j: usize, mark: &Placed| {
                let on_mark = j != i && mark.size.over(mark.foot).overlaps(&halo);
                on_mark || mark.name.is_some_and(|name| name.overlaps(&halo))
            };
            let mut others = marks.iter().enumerate();
            if !others.any(|(j, mark)| hits(j, mark)) && !boards.iter().any(|b| b.overlaps(&halo)) {
                marks[i].name = Some(r);
            }
        }
        marks
    }

    /// The short names that the marks last laid out show.
    pub(super) fn mark_names(&self) -> impl Iterator<Item = &str> {
        let placed = self.marks.placed.iter().flat_map(|(_, marks)| marks);
        let named = placed.filter(|mark| mark.name.is_some());
        named.map(|mark| area_map::bare(&self.areas[mark.area].name))
    }

    /// Draws `marks`, and the one of top area `hovered` large and over the others.
    pub fn draw_marks(&self, marks: &[Mark], hovered: Option<usize>, font: &LabelFont) {
        for mark in marks {
            if let Some(r) = mark.name {
                let name = area_map::bare(&self.areas[mark.area].name);
                let draw = |by: Vec2, color: u32| {
                    let look = Look(ui::CAPTION, Weight::SemiBold, hex(color));
                    ui::text(font, name, r.x + by.x, r.center().y + by.y, look);
                };
                for by in area_map::HALO {
                    draw(by, style::LOCKED_WHITE);
                }
                draw(Vec2::ZERO, style::TEXT);
            }
        }
        let is_hovered = |mark: &&Mark| Some(mark.top) == hovered;
        for mark in marks.iter().filter(|mark| !is_hovered(mark)).rev() {
            draw_mark(mark, mark.size);
        }
        if let Some(mark) = marks.iter().find(is_hovered) {
            draw_mark(mark, Size::Large);
        }
    }

    /// What the mark of top area `top` says while the mouse is on that area: under the mark, or at
    /// `mouse` when that is off the window or under one of `blocked`, which it never covers. None when
    /// it shows a sign.
    pub fn mark_tip(
        &self,
        marks: &[Mark],
        top: usize,
        mouse: Vec2,
        blocked: &[Rect],
        measure: Measure,
    ) -> Option<Tip> {
        let mark = marks.iter().find(|mark| mark.top == top)?;
        let area = &self.areas[mark.area];
        let r = Size::Large.over(mark.foot);
        let window = Rect::new(0.0, 0.0, screen_width(), screen_height());
        let free = window.contains(r.center()) && !blocked.iter().any(|b| b.overlaps(&r));
        let says = says(area, mark.state);
        let at = if free {
            r
        } else {
            let w = measure(&says, ui::BODY, Weight::Regular) + 16.0;
            beside(mouse, w, blocked, window)
        };
        Some(Tip::under(at, &says))
    }
}

/// What a tooltip `w` wide goes under: `mouse`, or the one of `blocked` that it would cover there,
/// if there is room under that.
fn beside(mouse: Vec2, w: f32, blocked: &[Rect], window: Rect) -> Rect {
    // 4 under the mouse, 24 high, and inside the window, as `ui::tooltip` puts it.
    let x = (mouse.x - w / 2.0).clamp(4.0, (window.w - w - 4.0).max(4.0));
    let tip = Rect::new(x, mouse.y + 4.0, w, 24.0);
    let covered = blocked.iter().filter(|b| b.overlaps(&tip));
    let y = covered.map(|b| b.bottom()).fold(mouse.y, f32::max);
    let y = if y + 28.0 <= window.h { y } else { mouse.y };
    Rect::new(mouse.x, y, 0.0, 0.0)
}

/// The foot of the first sign that fits in `area` when he zooms in.
fn foot(area: &Closed, measure: Measure) -> (f64, f64) {
    let steps = ((crate::MAX_ZOOM - MIN_ZOOM) / crate::ZOOM_STEP) as u32;
    let zooms = (0..=steps).map(|i| MIN_ZOOM + f64::from(i) * crate::ZOOM_STEP);
    let mut signs = zooms.filter_map(|zoom| {
        let view = View {
            center: (0.0, 0.0),
            zoom,
        };
        super::place_one(0, area, view.world_pixels(), measure)
    });
    // A test proves that every area has room for one.
    signs.next().map_or(area.geometry.outline.min, |s| s.foot)
}

fn state(area: &Closed, locks: &Locks, money: u64) -> State {
    if area.is_far(locks) {
        return State::Far;
    }
    match needed(&area.conditions, locks.goals()) {
        Some(needed) => State::Shut(needed - locks.goals()),
        None if money < area.price => State::Dear,
        None => State::Buyable,
    }
}

fn says(area: &Closed, state: State) -> String {
    let missing = match state {
        State::Far => Some("no open neighbour".to_string()),
        State::Shut(1) => Some("1 more goal".to_string()),
        State::Shut(more) => Some(format!("{more} more goals")),
        State::Dear | State::Buyable => None,
    };
    let price = (area.price > 0).then(|| shop_card::price(area.price));
    let parts = [Some(area.name.clone()), missing, price];
    parts.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn draw_mark(mark: &Mark, size: Size) {
    let foot = mark.foot;
    let (fill, edge) = match mark.state {
        State::Far => (style::SAVINGS_TRACK, style::SWITCH_OFF),
        State::Shut(_) | State::Dear => (style::SURFACE, style::EDGE),
        State::Buyable => (style::ACCENT, style::ACCENT_EDGE),
    };
    let rim = hex(style::TEXT);
    // The board, its radius, and the post's width and height.
    let (w, h, radius, post_w, post_h) = match size {
        Size::Dot => {
            let r = size.whole().x / 2.0;
            draw_circle(foot.x, foot.y - r, r, rim);
            draw_circle(foot.x, foot.y - r, r - 1.0, hex(fill));
            return;
        }
        Size::Mini => (10.0, 8.0, 2.0, 2.0, 3.0),
        Size::Small => (16.0, 14.0, 4.0, 3.0, 4.0),
        Size::Large => (22.0, 19.0, 5.0, 4.0, 5.0),
    };
    // Under the board come its lower edge, 2 high, and the rim.
    let board = Rect::new(foot.x - w / 2.0, foot.y - post_h - 3.0 - h, w, h);
    let post = Rect::new(
        foot.x - post_w / 2.0,
        foot.y - post_h - 2.0,
        post_w,
        post_h + 2.0,
    );
    ui::rounded_rect(post, 0.0, rim);
    let around = Rect::new(board.x - 1.0, board.y - 1.0, w + 2.0, h + 4.0);
    ui::rounded_rect(around, radius + 1.0, rim);
    ui::rounded_rect(ui::lower(board, 2.0), radius, hex(edge));
    ui::rounded_rect(board, radius, hex(fill));
    symbol(mark.state, size, board);
}

/// What stands on the board: a coin when only money is left to give, else a padlock.
fn symbol(state: State, size: Size, board: Rect) {
    let priced = matches!(state, State::Dear | State::Buyable);
    let far = state == State::Far;
    let (picture, x, y, w, h) = match size {
        // Too small for either.
        Size::Dot => return,
        Size::Mini if priced => (Picture::CoinMini, 2.0, 1.0, 6.0, 6.0),
        // Too small for a padlock: a keyhole.
        Size::Mini => {
            let (x, ink) = (board.center().x, hex(style::TEXT));
            draw_rectangle(x - 2.0, board.y + 1.0, 4.0, 3.0, ink);
            draw_rectangle(x - 1.0, board.y + 4.0, 2.0, 3.0, ink);
            return;
        }
        Size::Small if priced => (Picture::CoinSmall, 2.0, 1.0, 12.0, 12.0),
        Size::Small if far => (Picture::LockFarSmall, 3.0, 1.0, 10.0, 12.0),
        Size::Small => (Picture::LockSmall, 3.0, 1.0, 10.0, 12.0),
        Size::Large if priced => (Picture::CoinLarge, 3.0, 2.0, 16.0, 16.0),
        Size::Large if far => (Picture::LockFarLarge, 4.0, 2.0, 14.0, 16.0),
        Size::Large => (Picture::LockLarge, 4.0, 2.0, 14.0, 16.0),
    };
    art::draw_picture(picture, Rect::new(board.x + x, board.y + y, w, h));
}

#[cfg(test)]
mod tests {
    use super::super::tests::{all_closed, view};
    use super::*;
    use crate::ui::tests::noto_measure;
    use osm_walker::{areas, conditions};
    use std::collections::{BTreeSet, HashSet};

    const EVERYWHERE: (f64, f64) = (1e6, 1e6);

    fn lay_out(
        signs: &mut Signs,
        locks: &Locks,
        view: &View,
    ) -> (Vec<super::super::Board>, Vec<Mark>) {
        let round = std::ops::Add::add;
        let boards = signs.lay_out(locks, view, EVERYWHERE, &noto_measure, round);
        let marks = signs.marks(locks, 0, view, EVERYWHERE, &noto_measure, round);
        (boards, marks)
    }

    #[test]
    fn every_closed_area_has_a_sign_or_a_mark_at_every_zoom() {
        let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets/data/areas/properties.json");
        let properties = conditions::load(&file).unwrap();
        let locks = Locks::new(&properties, 0, BTreeSet::new());
        let mut signs = Signs::new(&properties, &locks);
        let closed: BTreeSet<usize> = locks.closed_areas().into_iter().collect();
        assert_eq!(closed.len(), 311);
        let centre = osm_walker::world_fraction(42.7, 23.32);
        for zoom in [12.0, 12.5, 13.0, 14.0, 14.25, 16.0, 19.0] {
            let (boards, marks) = lay_out(&mut signs, &locks, &view(centre, zoom));
            let signed = boards.iter().map(|b| b.top);
            let mut shown: Vec<usize> = signed.chain(marks.iter().map(|m| m.top)).collect();
            shown.sort_unstable();
            assert!(shown.iter().eq(&closed), "z{zoom}: {}", shown.len());
            // Only dots may touch.
            for (i, a) in marks.iter().enumerate().filter(|(_, m)| m.size > Size::Dot) {
                let rect = a.size.over(a.foot);
                let hits = |b: &Mark| b.size.over(b.foot).overlaps(&rect);
                assert!(!marks[..i].iter().any(hits), "z{zoom}: {}", a.top);
            }
            let far = |top: usize| !locks.borders_open(top);
            assert!(
                boards.iter().all(|b| zoom <= 14.0 || !far(b.top)),
                "z{zoom}"
            );
            // The map's own name goes only where another stands.
            let names: HashSet<&str> = signs.names(&locks, zoom);
            assert_eq!(names.is_empty(), boards.is_empty() && zoom < NAMES_ZOOM);
        }
    }

    #[test]
    fn a_mark_tells_what_is_missing() {
        let area = |price| Closed {
            top: 0,
            name: "Изток".to_string(),
            conditions: Vec::new(),
            price,
            multiplier: 1.0,
            geometry: area_map::geometry(&[0]),
        };
        let cases = [
            (State::Far, 100, "Изток · no open neighbour · 100 €"),
            (State::Shut(6), 100, "Изток · 6 more goals · 100 €"),
            (State::Shut(1), 0, "Изток · 1 more goal"),
            (State::Dear, 100, "Изток · 100 €"),
            (State::Buyable, 100, "Изток · 100 €"),
        ];
        for (state, price, text) in cases {
            assert_eq!(says(&area(price), state), text);
        }
    }

    #[test]
    fn a_marks_state_follows_the_goals_the_money_and_the_neighbours() {
        let (signs, locks) = all_closed(14, 180);
        let next = areas::index_of("ж.к. Гоце Делчев").unwrap();
        let of = |top, money| {
            let area = signs.areas.iter().find(|a| a.top == top).unwrap();
            state(area, &locks, money)
        };
        assert_eq!(of(next, 180), State::Shut(2));
        assert_eq!(of(areas::index_of("гр. Банкя").unwrap(), 180), State::Far);
        locks.goal_reached();
        locks.goal_reached();
        assert_eq!(of(next, 179), State::Dear);
        assert_eq!(of(next, 180), State::Buyable);
    }

    #[test]
    fn a_tooltip_at_the_mouse_goes_under_the_bar_and_not_over_it() {
        let window = Rect::new(0.0, 0.0, 800.0, 600.0);
        let bar = Rect::new(12.0, 12.0, 500.0, 48.0);
        let panel = Rect::new(524.0, 0.0, 276.0, 600.0);
        for (mouse, y) in [
            (vec2(6.0, 6.0), bar.bottom()),
            (vec2(300.0, 200.0), 200.0),
            // No room under it.
            (vec2(500.0, 300.0), 300.0),
        ] {
            let at = beside(mouse, 200.0, &[bar, panel], window);
            assert_eq!((at.x, at.y), (mouse.x, y));
        }
    }

    #[test]
    fn panning_moves_all_marks_alike() {
        let (mut signs, locks) = all_closed(12, 180);
        let centre = osm_walker::world_fraction(42.7, 23.32);
        let mut feet = |center| {
            let marks = lay_out(&mut signs, &locks, &view(center, 13.0)).1;
            marks
                .iter()
                .map(|m| (m.top, m.size, m.foot))
                .collect::<Vec<_>>()
        };
        let before = feet(centre);
        let after = feet((centre.0 + 1e-5, centre.1));
        let by = after[0].2 - before[0].2;
        assert!(by.x < 0.0);
        for (a, b) in before.iter().zip(&after) {
            assert_eq!((a.0, a.1), (b.0, b.1));
            assert!((b.2 - a.2 - by).length() < 0.5);
        }
    }
}
