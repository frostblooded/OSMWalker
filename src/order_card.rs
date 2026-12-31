//! The orders page of the side panel: the orders he can pick from and the time he has for it, if any, or the
//! one he has taken. The game goes on beside it.

use macroquad::prelude::*;
use osm_walker::orders::{CHOOSE_S, Order, Orders, Stage};
use osm_walker::style::{self, hex};
use osm_walker::walker::{GoalKind, GoalName, Trip, Walker, distance_text, duration_text};

use crate::art::{self, Picture};
use crate::label_draw::{LabelFont, Weight};
use crate::shop_card::price;
use crate::ui::{self, ButtonKind, Column, Input, Look, Measure, PAD, Tip};

const TAKE: Vec2 = vec2(58.0, 28.0);
const BEST: &str = "Best";
/// Where a row's text starts, after its picture.
const TEXT_X: f32 = 32.0;
const EDGE_H: f32 = 2.0;
const NONE_YET: &str = "No orders yet";
const NO_RESTAURANT: &str = "No restaurant in the open areas yet";

/// Where the page's parts go, from the top of the panel or of a card.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    panel: Rect,
    status_w: f32,
    label: f32,
    seconds: (f32, u16),
    bar: f32,
    /// The first card's top, their height, and from one to the next.
    cards: (f32, f32, f32),
    rows: [f32; 3],
    pay: (f32, u16),
    take: f32,
    /// The banner on the best one: its picture, its place from the middle of Take at the card's top,
    /// and its text's baseline.
    banner: (Picture, Rect, f32),
}

/// The page on the side panel as drawn, `wide` or not.
pub fn layout(panel: Rect, wide: bool) -> Layout {
    if wide {
        Layout {
            panel,
            status_w: 252.0,
            label: 85.0,
            seconds: (86.0, ui::FIGURE),
            bar: 93.0,
            cards: (110.0, 80.0, 90.0),
            rows: [23.0, 44.0, 68.0],
            pay: (27.0, ui::FIGURE),
            take: 42.0,
            banner: (Picture::Banner, Rect::new(-32.0, -10.0, 64.0, 20.0), 2.0),
        }
    } else {
        Layout {
            panel,
            // Its close button is on the same row.
            status_w: 188.0,
            label: 24.0,
            seconds: (25.0, ui::LEAD),
            bar: 31.0,
            cards: (48.0, 58.0, 64.0),
            rows: [17.0, 34.0, 51.0],
            pay: (20.0, ui::TITLE),
            take: 23.0,
            banner: (
                Picture::BannerSmall,
                Rect::new(-28.0, -9.0, 56.0, 14.0),
                1.0,
            ),
        }
    }
}

impl Layout {
    fn card(&self, i: usize) -> Rect {
        let (top, h, pitch) = self.cards;
        let y = self.panel.y + top + i as f32 * pitch;
        Rect::new(self.panel.x + PAD, y, self.panel.w - 2.0 * PAD, h)
    }
}

/// An order as its card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// The word before a place's name, and the name.
    ends: [(&'static str, String); 2],
    pub pay: u64,
    distance: String,
    time: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum View {
    /// No orders, and why.
    Empty(&'static str),
    Offers {
        offers: Vec<Offer>,
        best: usize,
        left: Option<f64>,
    },
    /// The order he has taken, what he does with it, and the seconds that still takes, if known.
    Taken(Offer, &'static str, Option<f64>),
}

/// The word before a goal's name.
pub fn word(kind: GoalKind) -> &'static str {
    match kind {
        GoalKind::At => "",
        GoalKind::Near => "near",
        GoalKind::In => "in",
    }
}

/// Seconds left, which reach 0 only when they are over.
pub fn seconds(left: f64) -> String {
    format!("{} s", left.ceil())
}

impl View {
    /// `pay` is what an order would bring him now.
    pub fn new(
        orders: &Orders,
        walker: &Walker,
        has_restaurant: bool,
        pay: impl Fn(&Order) -> u64,
    ) -> Self {
        let offer = |order: &Order| {
            let end = |node| {
                let name = orders.name(node);
                name.map_or(("", String::new()), |GoalName { kind, name }| {
                    (word(*kind), name.clone())
                })
            };
            Offer {
                ends: [end(order.pickup), end(order.client)],
                pay: pay(order),
                distance: distance_text(order.paid_m),
                time: duration_text(order.seconds(walker.speed_mps)),
            }
        };
        match &orders.stage {
            Stage::Waiting { .. } if has_restaurant => View::Empty(NONE_YET),
            Stage::Waiting { .. } => View::Empty(NO_RESTAURANT),
            Stage::Choosing { offers, left } => View::Offers {
                offers: offers.iter().map(offer).collect(),
                best: orders.best(walker.speed_mps, &pay),
                left: *left,
            },
            Stage::Fetching(order) => {
                let doing = match walker.trip() {
                    Trip::Going => "After the shop",
                    _ => "Picking up",
                };
                View::Taken(offer(order), doing, None)
            }
            Stage::Cooking { order, left, .. } => {
                View::Taken(offer(order), "Making the order", Some(*left))
            }
            Stage::Delivering(order) => View::Taken(offer(order), "Delivering", None),
        }
    }
}

/// The tooltip of the orders' tab, with how many he can pick from.
pub fn tab_label(offers: usize) -> String {
    match offers {
        0 => "Orders".to_string(),
        n => format!("Orders · {n} to pick from"),
    }
}

/// The bar that shows how much of the time to pick is left.
pub fn time_bar(r: Rect, left: f64) {
    ui::rounded_rect(r, r.h / 2.0, hex(style::BAR_TRACK));
    let w = r.w * (left / CHOOSE_S) as f32;
    if w > 0.0 {
        ui::rounded_rect(Rect { w, ..r }, r.h / 2.0, hex(style::ACCENT));
    }
}

/// One frame of the page.
#[derive(Default)]
struct Shown {
    /// The offer under the mouse.
    pointed: Option<usize>,
    tip: Option<Tip>,
}

#[derive(Debug, Default)]
pub struct OrderCard {
    /// The offer he last pointed at.
    pointed: Option<usize>,
}

impl OrderCard {
    /// The offer whose way is on the map: the one he last pointed at, else the best.
    pub fn shown(&self, best: usize) -> usize {
        self.pointed.unwrap_or(best)
    }

    /// Takes this frame's mouse; returns the offer whose card it is on. A press there takes it.
    pub fn input(
        &mut self,
        l: &Layout,
        view: &View,
        input: Input,
        measure: Measure,
    ) -> Option<usize> {
        self.show(l, view, input, None, measure).pointed
    }

    /// Draws the page; returns the tooltip under the mouse.
    pub fn draw(&mut self, l: &Layout, view: &View, font: &LabelFont, mouse: Vec2) -> Option<Tip> {
        let input = Input {
            mouse,
            pressed: false,
        };
        self.show(l, view, input, Some(font), &font.measurer()).tip
    }

    /// Lays the page out and takes `input`; with a font it also draws it.
    fn show(
        &mut self,
        l: &Layout,
        view: &View,
        input: Input,
        font: Option<&LabelFont>,
        measure: Measure,
    ) -> Shown {
        let mut column = Column::new(l.panel, l.panel, input, font, measure);
        let mut shown = Shown::default();
        match view {
            View::Empty(why) => {
                if let Some(font) = font {
                    let r = l.card(0);
                    let look = ui::body(style::TEXT_SUBTLE);
                    let x = r.center().x - column.width(why) / 2.0;
                    ui::text_on(font, why, x, r.y + 38.0, look);
                }
            }
            View::Offers { offers, best, left } => {
                if let Some(i) = (0..offers.len()).find(|&i| column.hovered(l.card(i))) {
                    self.pointed = Some(i);
                    shown.pointed = Some(i);
                }
                if let Some(font) = font {
                    let label = left.map_or("Take your time", |_| "Auto-pick in");
                    draw_status(font, l, (label, ui::body(style::TEXT_MUTED)), *left);
                    if let Some(left) = left {
                        let (x, y) = (l.panel.x + PAD, l.panel.y + l.bar);
                        time_bar(Rect::new(x, y, l.status_w, 6.0), *left);
                    }
                }
                for (i, offer) in offers.iter().enumerate() {
                    let ringed = i == self.shown(*best);
                    offer_card(&mut column, l, l.card(i), offer, Some((i == *best, ringed)));
                }
            }
            View::Taken(offer, doing, left) => {
                if let Some(font) = font {
                    draw_status(font, l, (doing, ui::strong(style::TEXT)), *left);
                }
                offer_card(&mut column, l, l.card(0), offer, None);
            }
        }
        if !matches!(view, View::Offers { .. }) {
            self.pointed = None;
        }
        shown.tip = column.tooltip;
        shown
    }
}

/// The line over the cards: what is going on, and the seconds it still takes.
fn draw_status(font: &LabelFont, l: &Layout, (label, look): (&str, Look), left: Option<f64>) {
    let x = l.panel.x + PAD;
    ui::text_on(font, label, x, l.panel.y + l.label, look);
    if let Some(left) = left {
        let (line, size) = l.seconds;
        let left = seconds(left);
        let right = x + l.status_w - font.measure(&left, size, Weight::Bold);
        let look = Look(size, Weight::Bold, hex(style::TEXT));
        ui::text_on(font, &left, right, l.panel.y + line, look);
    }
}

/// An order on its card at `r`. One he can pick has a Take button (`pick`: whether it is the best
/// and whether its way is on the map).
fn offer_card(column: &mut Column, l: &Layout, r: Rect, offer: &Offer, pick: Option<(bool, bool)>) {
    let measure = column.measure;
    if column.font.is_some() {
        ui::rounded_rect(ui::lower(r, EDGE_H), 9.0, hex(style::ROW_EDGE));
        ui::rounded_rect(r, 9.0, hex(style::ROW));
        if pick.is_some_and(|(_, ringed)| ringed) {
            ui::rounded_rect(ui::inset(r, 1.0), 8.0, hex(style::ACCENT));
            ui::rounded_rect(ui::inset(r, 3.0), 6.0, hex(style::ROW));
        }
    }
    let (right, x) = (r.right() - 10.0, r.x + TEXT_X);
    let pay = price(offer.pay);
    let (line, size) = l.pay;
    let pay_x = right - measure(&pay, size, Weight::Bold);
    if let Some(font) = column.font {
        let look = Look(size, Weight::Bold, hex(style::TEXT));
        ui::text_on(font, &pay, pay_x, r.y + line, look);
    }

    let take = Rect::new(right - TAKE.x, r.y + l.take, TAKE.x, TAKE.y);
    let pictures = [Picture::RestaurantMini, Picture::ClientMini];
    let limits = [pay_x - 8.0, pick.map_or(right, |_| take.x - 8.0)];
    for (i, (word, name)) in offer.ends.iter().enumerate() {
        let line = r.y + l.rows[i];
        let name_x = x + if word.is_empty() {
            0.0
        } else {
            column.width(word) + 4.0
        };
        let body_w = |s: &str| measure(s, ui::BODY, Weight::Regular);
        let cut = ui::ellipsize(name, limits[i] - name_x, &body_w);
        if let Some(font) = column.font {
            art::draw_picture(pictures[i], Rect::new(r.x + 10.0, line - 13.0, 16.0, 16.0));
            ui::text_on(font, word, x, line, ui::body(style::TEXT_SUBTLE));
            ui::text_on(font, &cut, name_x, line, ui::body(style::TEXT));
        }
        let row = Rect::new(r.x + 10.0, line - 14.0, limits[i] - r.x - 10.0, 18.0);
        if cut != *name && column.hovered(row) {
            column.tooltip = Some(Tip::under(row, name));
        }
    }

    let line = r.y + l.rows[2];
    let distance = format!("{} · ", offer.distance);
    let time_x = r.x + 10.0 + column.width(&distance);
    let time_w = measure(&offer.time, ui::BODY, Weight::SemiBold);
    if let Some(font) = column.font {
        let subtle = ui::body(style::TEXT_SUBTLE);
        ui::text_on(font, &distance, r.x + 10.0, line, subtle);
        ui::text_on(font, &offer.time, time_x, line, ui::strong(style::TEXT));
    }
    let time = Rect::new(time_x, line - 14.0, time_w, 18.0);
    if column.hovered(time) {
        column.tooltip = Some(Tip::under(
            time,
            "With the way to the restaurant and the wait",
        ));
    }

    let Some((is_best, _)) = pick else {
        return;
    };
    let kind = if is_best {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    };
    // The whole card takes the press.
    column.button(take, "Take", kind);
    if let Some(font) = column.font.filter(|_| is_best) {
        let (picture, place, baseline) = l.banner;
        let top = vec2(take.center().x, r.y);
        art::draw_picture(picture, place.offset(top));
        let look = Look(ui::CAPTION, Weight::SemiBold, hex(style::TEXT));
        let x = top.x - measure(BEST, look.0, look.1) / 2.0;
        ui::text_on(font, BEST, x, top.y + baseline, look);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::side_panel;
    use crate::ui::tests::noto_measure;

    const SCREENS: [Vec2; 3] = [vec2(800.0, 600.0), vec2(480.0, 360.0), vec2(767.0, 600.0)];

    fn offers() -> View {
        let offer = Offer {
            ends: [
                ("near", "бул. Княгиня Мария Луиза и още нещо".to_string()),
                ("in", "ж.к. Стрелбище".to_string()),
            ],
            pay: 12345,
            distance: "12.34 km".to_string(),
            time: "123 min".to_string(),
        };
        View::Offers {
            offers: vec![offer; 3],
            best: 1,
            left: Some(7.2),
        }
    }

    fn at(screen: Vec2) -> Layout {
        let side = side_panel::layout(screen, 1.0);
        layout(side.panel, side.wide)
    }

    #[test]
    fn three_cards_fit_without_scrolling() {
        for screen in SCREENS {
            let l = at(screen);
            let cards = [0, 1, 2].map(|i| l.card(i));
            assert!(cards[0].y >= l.panel.y + l.bar + 6.0 + 8.0, "{screen}");
            assert!(cards.windows(2).all(|c| c[0].bottom() + 4.0 <= c[1].y));
            assert!(cards[2].bottom() + EDGE_H <= l.panel.bottom(), "{screen}");
            for card in cards {
                assert!(card.y + l.take + TAKE.y + 3.0 <= card.bottom());
                assert!(card.y + l.rows[2] + 4.0 <= card.bottom());
            }
        }
    }

    #[test]
    fn anywhere_on_a_card_points_at_it_and_shows_the_way() {
        for screen in SCREENS {
            let (l, view) = (at(screen), offers());
            let mut card = OrderCard::default();
            let mut point = |mouse: Vec2| {
                let input = Input {
                    mouse,
                    pressed: false,
                };
                let pointed = card.input(&l, &view, input, &noto_measure);
                (pointed, card.shown(1))
            };
            assert_eq!(point(vec2(1.0, 1.0)), (None, 1));
            for i in [2, 0] {
                let r = l.card(i);
                assert_eq!(point(r.point() + vec2(20.0, 5.0)), (Some(i), i));
                let take = vec2(r.right() - 20.0, r.y + l.take + 14.0);
                assert_eq!(point(take), (Some(i), i));
                // It stays when the mouse leaves.
                assert_eq!(point(vec2(1.0, 1.0)), (None, i));
            }
            let none = View::Empty(NONE_YET);
            card.input(&l, &none, ui::NO_INPUT, &noto_measure);
            assert_eq!(card.shown(1), 1);
        }
    }

    #[test]
    fn a_cut_name_shows_whole_in_a_tooltip() {
        let l = at(SCREENS[0]);
        let tip = |i: usize| {
            let input = Input {
                mouse: l.card(0).point() + vec2(90.0, l.rows[i] - 4.0),
                pressed: false,
            };
            let mut card = OrderCard::default();
            let shown = card.show(&l, &offers(), input, None, &noto_measure);
            shown.tip.map(|tip| tip.label)
        };
        assert!(tip(0).unwrap().starts_with("бул. Княгиня"));
        assert_eq!(tip(1), None);
        assert_eq!(
            tip(2).as_deref(),
            Some("With the way to the restaurant and the wait")
        );
    }

    #[test]
    fn seconds_round_up() {
        assert_eq!([10.0, 9.2, 0.1].map(seconds), ["10 s", "10 s", "1 s"]);
    }
}
