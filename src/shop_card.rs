//! The shop page of the side panel: the items he can buy, his cart, what an order pays him, and the
//! button that sends him to the nearest shop. The game goes on beside it.

use macroquad::prelude::*;
use osm_walker::items::{Item, ItemId, Items, Modifier};
use osm_walker::save::Save;
use osm_walker::style::{self, hex, rgba};
use osm_walker::walker::{Trip, Walker};

use crate::face::{self, Pose};
use crate::label_draw::{LabelFont, Weight};
use crate::ui::{
    self, ButtonKind, CONTROL_H, Column, Control, Icon, Input, Look, Measure, PAD, Tip,
};
use crate::{art, pixel};

const SCROLL_STEP: f32 = 32.0;
const ITEMS: usize = 0;
const CART: usize = 1;
const FLIGHT_S: f64 = 0.26;
const PULSE_S: f64 = 0.22;
const UNKNOWN: &str = "Unknown item";
const AN_ORDER: &str = "an order";

/// Where the page's fixed parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    panel: Rect,
    tabs: Rect,
    /// What is under the tabs, down to the divider.
    content: Rect,
    /// The showcase's height on the Items tab; None where there is no room for it.
    showcase: Option<f32>,
    divider: f32,
    /// The top of the line that says what an order pays.
    pay: f32,
    footer: Rect,
}

impl Layout {
    /// The Items tab's list: under the showcase, if there is one.
    fn goods(&self) -> Rect {
        let above = self.showcase.map_or(0.0, |h| h + 8.0);
        Rect {
            y: self.content.y + above,
            h: self.content.h - above,
            ..self.content
        }
    }
}

/// The page on the side panel as drawn, `wide` or not.
pub fn layout(panel: Rect, wide: bool) -> Layout {
    let (x, w) = (panel.x + PAD, panel.w - 2.0 * PAD);
    let footer = Rect::new(x, panel.bottom() - 44.0, w, 32.0);
    let (tabs, top, pay) = if wide {
        let tabs = Rect::new(x, panel.y + 68.0, w, 32.0);
        (tabs, panel.y + 108.0, footer.y - 36.0)
    } else {
        // Its close button is on the same row.
        let tabs = Rect::new(x, panel.y + 10.0, panel.w - 60.0, 30.0);
        (tabs, panel.y + 48.0, footer.y - 33.0)
    };
    let (bottom, divider) = if wide {
        (pay - 8.0, pay - 5.0)
    } else {
        (pay - 4.0, pay - 4.0)
    };
    let content = Rect::new(x, top, w, bottom - top);
    // It leaves room for six rows.
    let showcase = (content.h - 284.0).min(132.0);
    Layout {
        panel,
        tabs,
        content,
        showcase: Some(showcase).filter(|&h| wide && h >= 100.0),
        divider,
        pay,
        footer,
    }
}

/// What the footer says about the trip to the shop.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Footer {
    Going,
    Queued,
    NoShop,
    EmptyCart,
    Ready,
}

/// What the page shows, besides its own state.
pub struct Shop<'a> {
    pub save: &'a Save,
    pub items: &'a Items,
    pub trip: Trip,
    /// Whether an area open to him has a shop.
    pub has_shop: bool,
    /// He has an order to deliver first.
    pub has_order: bool,
    /// His face beside what an order pays.
    pub pose: Pose,
}

impl<'a> Shop<'a> {
    pub fn new(save: &'a Save, items: &'a Items, walker: &Walker, pose: Pose) -> Self {
        Shop {
            save,
            items,
            trip: walker.trip(),
            has_shop: walker.open_shops().next().is_some(),
            has_order: walker.has_order,
            pose,
        }
    }

    fn footer(&self) -> Footer {
        match self.trip {
            Trip::Going => Footer::Going,
            Trip::Queued => Footer::Queued,
            Trip::None if !self.has_shop => Footer::NoShop,
            Trip::None if self.save.cart.is_empty() => Footer::EmptyCart,
            Trip::None => Footer::Ready,
        }
    }

    /// What an order of 1 km will pay with the cart and `extra`.
    fn will_earn(&self, extra: Option<ItemId>) -> u64 {
        let cart = self.save.cart.iter().map(|entry| entry.item);
        self.save.earnings_with(self.items, cart.chain(extra))
    }

    /// How much he lacks for `item`.
    fn lacks(&self, item: &Item) -> u64 {
        item.price.saturating_sub(self.save.money)
    }
}

/// What a press on the page does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Add(ItemId),
    /// He pressed a price he can't pay. Changes nothing.
    TooDear,
    /// The cart's entry at this index.
    Remove(usize),
    Queue,
    Cancel,
}

/// One frame of the page.
#[derive(Default)]
struct Shown {
    action: Option<Action>,
    /// Where the picture of the item that `action` adds is.
    picked: Vec2,
    tip: Option<Tip>,
    /// Every control's rect, the rows' as scrolled; for the layout tests.
    #[cfg_attr(not(test), allow(dead_code))]
    controls: Vec<(Rect, Control)>,
}

/// The picture of a bought item on its way from its row into the cart. Only motion: the purchase
/// is done before it starts.
#[derive(Debug, PartialEq)]
struct Flight {
    name: String,
    from: Vec2,
    since: f64,
}

#[derive(Debug, Default, PartialEq)]
pub struct ShopCard {
    /// `ITEMS` or `CART`.
    tab: usize,
    scroll: f32,
    /// The item he last pointed at, for the showcase.
    pointed: Option<ItemId>,
    flights: Vec<Flight>,
}

/// The shape of a tab's rows.
struct Rows {
    /// Without its lower edge.
    h: f32,
    tile: f32,
    picture: f32,
    text_x: f32,
    baselines: [f32; 2],
}

const ROW_EDGE_H: f32 = 2.0;
const ROW_GAP: f32 = 4.0;
const ITEM_ROWS: Rows = Rows {
    h: 40.0,
    tile: 34.0,
    picture: 28.0,
    text_x: 48.0,
    baselines: [16.5, 34.0],
};
const CART_ROWS: Rows = Rows {
    h: 48.0,
    tile: 42.0,
    picture: 36.0,
    text_x: 56.0,
    baselines: [20.5, 38.0],
};

impl Rows {
    fn pitch(&self) -> f32 {
        self.h + ROW_EDGE_H + ROW_GAP
    }

    /// The height of `n` of them, the first 1 under the list's top.
    fn full(&self, n: usize) -> f32 {
        1.0 + n as f32 * self.pitch() - ROW_GAP
    }

    fn picture_in(&self, row: Rect) -> Rect {
        Rect::new(row.x + 6.0, row.y + 5.0, self.picture, self.picture)
    }
}

impl ShopCard {
    pub fn on_cart() -> Self {
        ShopCard {
            tab: CART,
            ..ShopCard::default()
        }
    }

    /// Takes this frame's press and wheel, and says what the press did.
    pub fn input(
        &mut self,
        l: &Layout,
        (save, items, walker): (&mut Save, &Items, &mut Walker),
        input: Input,
        wheel: f32,
        now: f64,
        measure: Measure,
    ) -> Option<Action> {
        if wheel != 0.0 && l.panel.contains(input.mouse) {
            self.scroll -= wheel.signum() * SCROLL_STEP;
        }
        let shop = Shop::new(save, items, walker, Pose::CALM);
        let shown = self.show(l, &shop, input, None, measure);
        match shown.action? {
            Action::Add(id) => {
                if !save.add_to_cart(items, id) {
                    return None;
                }
                self.flights.push(Flight {
                    name: items[&id].name.clone(),
                    from: shown.picked,
                    since: now,
                });
            }
            Action::TooDear => {}
            Action::Remove(index) => save.remove_from_cart(index, walker),
            Action::Queue => walker.queue_trip(),
            Action::Cancel => walker.cancel_trip(),
        }
        shown.action
    }

    /// How large his money and what an order pays are drawn: they grow and shrink on a purchase.
    pub fn pulse(&self, now: f64) -> f32 {
        pulse(
            self.flights.last().map_or(f64::NEG_INFINITY, |f| f.since),
            now,
        )
    }

    /// Draws the page; returns the tooltip under the mouse.
    pub fn draw(
        &mut self,
        l: &Layout,
        shop: &Shop,
        now: f64,
        font: &LabelFont,
        mouse: Vec2,
    ) -> Option<Tip> {
        let input = Input {
            mouse,
            pressed: false,
        };
        let tip = self.show(l, shop, input, Some(font), &font.measurer()).tip;
        draw_pay(font, l, shop, self.pulse(now));
        let cart = ui::segment_rects(l.tabs, 2)[CART].center();
        self.flights.retain(|flight| now - flight.since < FLIGHT_S);
        for Flight { name, from, since } in &self.flights {
            let t = ((now - since) / FLIGHT_S) as f32;
            let t = t * t;
            let c = from.lerp(cart, t) - vec2(0.0, 26.0 * 4.0 * t * (1.0 - t));
            let size = 40.0 * (1.0 - 0.65 * t);
            let r = Rect::new(c.x - size / 2.0, c.y - size / 2.0, size, size);
            art::draw_item(name, r, 1.0 - 0.6 * t);
        }
        tip
    }

    /// Lays the page out and takes `input`; with a font it also draws it.
    fn show(
        &mut self,
        l: &Layout,
        shop: &Shop,
        input: Input,
        font: Option<&LabelFont>,
        measure: Measure,
    ) -> Shown {
        let (mut action, mut picked) = (None, Vec2::ZERO);
        let mut column = Column::new(l.tabs, l.panel, input, font, measure);
        let cart = match shop.save.cart.len() {
            0 => "Cart".to_string(),
            n => format!("Cart · {n}"),
        };
        if column.segmented(l.tabs, &["Items", &cart], &mut self.tab) {
            self.scroll = 0.0;
        }

        let sold = shop.items.iter().filter(|(_, item)| item.sold);
        let (shape, rows) = if self.tab == ITEMS {
            (ITEM_ROWS, sold.clone().count())
        } else {
            (CART_ROWS, shop.save.cart.len())
        };
        let showcase = l.showcase.filter(|_| self.tab == ITEMS && rows > 0);
        let list = showcase.map_or(l.content, |_| l.goods());
        let full = shape.full(rows);
        self.scroll = self.scroll.clamp(0.0, (full - list.h).max(0.0));
        let row = |i: usize| {
            let y = list.y + 1.0 - self.scroll + i as f32 * shape.pitch();
            Rect::new(list.x, y, list.w, shape.h)
        };
        column.clip = list;
        if font.is_some() {
            ui::scissor(Some(list));
        }
        if rows == 0 {
            let empty = if self.tab == ITEMS {
                "Nothing for sale"
            } else {
                "Your cart is empty"
            };
            if let Some(font) = font {
                let look = ui::body(style::TEXT_SUBTLE);
                let x = list.center().x - column.width(empty) / 2.0;
                ui::text_on(font, empty, x, list.y + 38.0, look);
            }
        } else if self.tab == ITEMS {
            let price_w = |(_, item): (_, &Item)| strong_width(measure, &price(item.price));
            let price_w = sold.clone().map(price_w).fold(0.0, f32::max).ceil();
            let price_w = (price_w + 16.0).max(58.0);
            for (i, (&id, item)) in sold.enumerate() {
                let r = row(i);
                if column.hovered(r) {
                    self.pointed = Some(id);
                }
                let lacks = shop.lacks(item);
                draw_row(&column, r, &shape, Some(item), lacks > 0);
                let owned = shop.save.owned.get(&id).copied().unwrap_or(0);
                if let Some(font) = font.filter(|_| owned > 0) {
                    let label = format!("×{owned}");
                    let w = measure(&label, ui::CAPTION, Weight::SemiBold) + 10.0;
                    let w = w.ceil().max(ui::BADGE_H);
                    let badge = Rect::new(r.x + 14.0, r.y - 1.0, w, ui::BADGE_H);
                    ui::draw_badge(font, badge, &label, style::TEXT);
                }
                let button = Rect::new(r.right() - 6.0 - price_w, r.y + 5.0, price_w, CONTROL_H);
                row_text(&mut column, r, &shape, button.x - 8.0, Some(item));
                if price_button(&mut column, button, item.price, shop.save.money) {
                    picked = shape.picture_in(r).center();
                    action = Some(if lacks == 0 {
                        Action::Add(id)
                    } else {
                        Action::TooDear
                    });
                }
            }
        } else {
            for (i, entry) in shop.save.cart.iter().enumerate() {
                let r = row(i);
                let item = shop.items.get(&entry.item);
                draw_row(&column, r, &shape, item, false);
                let paid = price(entry.paid);
                let x = l.panel.right() - 48.0 - strong_width(measure, &paid);
                if let Some(font) = font {
                    ui::text_on(font, &paid, x, r.y + 28.5, ui::strong(style::TEXT_MUTED));
                }
                row_text(&mut column, r, &shape, x - 8.0, item);
                let x = l.panel.right() - 44.0;
                let r = Rect::new(x, r.y + 10.0, CONTROL_H, CONTROL_H);
                if column.icon_button(r, Icon::Close, &format!("Remove, get {paid} back")) {
                    action = Some(Action::Remove(i));
                }
            }
        }
        column.clip = l.panel;
        if let Some(font) = font {
            ui::scissor(None);
            if full > list.h {
                let y = list.y + list.h * self.scroll / full;
                let thumb = Rect::new(l.panel.right() - 8.0, y, 4.0, list.h * list.h / full);
                ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
            }
            ui::divider(list.x, l.divider, list.w);
            let mut sold = shop.items.iter().filter(|(_, item)| item.sold);
            let first = sold.clone().next();
            let shown = sold.find(|(id, _)| Some(**id) == self.pointed).or(first);
            if let (Some(h), Some((&id, item))) = (showcase, shown) {
                let wall = Rect::new(list.x, l.content.y, list.w, h);
                draw_showcase(font, wall, shop, (id, item));
            }
        }
        Shown {
            action: footer(&mut column, l.footer, shop.footer(), shop.has_order).or(action),
            picked,
            tip: column.tooltip,
            controls: column.controls,
        }
    }
}

/// The tooltip of the shop's tab, with how much is in the cart.
pub fn tab_label(in_cart: usize) -> String {
    match in_cart {
        0 => "Shop".to_string(),
        n => format!("Shop · {n} in the cart"),
    }
}

/// How large an amount is drawn at `now` after a purchase at `since`.
pub fn pulse(since: f64, now: f64) -> f32 {
    let t = ((now - since) / PULSE_S).min(1.0) as f32;
    1.0 + 0.25 * (t * std::f32::consts::PI).sin()
}

pub fn price(euros: u64) -> String {
    format!("{euros} €")
}

fn strong_width(measure: Measure, s: &str) -> f32 {
    measure(s, ui::BODY, Weight::SemiBold)
}

/// What `item` adds to an order's pay; None when it adds nothing.
fn effect(item: &Item) -> Option<String> {
    let modifiers = item.modifiers.iter().map(|modifier| match modifier {
        Modifier::EarnMore(euros) => format!("+{euros} €"),
        Modifier::EarnTimes(by) => format!("×{by}"),
    });
    let all = modifiers.collect::<Vec<_>>().join(" · ");
    Some(all).filter(|all| !all.is_empty())
}

/// `name` in two lines at a space: what of it fits in `max`, and the rest. All in the first when it
/// fits or its first word does not.
fn split<'a>(name: &'a str, max: f32, measure: &dyn Fn(&str) -> f32) -> (&'a str, &'a str) {
    if measure(name) <= max {
        return (name, "");
    }
    let spaces = name.match_indices(' ').rev();
    let mut cuts = spaces.map(|(at, _)| (name[..at].trim_end(), name[at..].trim_start()));
    cuts.find(|(first, _)| measure(first) <= max)
        .unwrap_or((name, ""))
}

/// A row's box, and its picture on a tile: gray when he can't pay for it.
fn draw_row(column: &Column, r: Rect, shape: &Rows, item: Option<&Item>, gray: bool) {
    if column.font.is_none() {
        return;
    }
    ui::rounded_rect(ui::lower(r, ROW_EDGE_H), 9.0, hex(style::ROW_EDGE));
    ui::rounded_rect(r, 9.0, hex(style::ROW));
    let tile = Rect::new(r.x + 3.0, r.y + 3.0, shape.tile, shape.tile);
    let wall = if gray { style::WALL_GRAY } else { style::WALL };
    ui::rounded_rect(tile, 7.0, hex(wall));
    let name = item.map_or(UNKNOWN, |item| &item.name);
    if gray {
        art::draw_gray_item(name, shape.picture_in(r));
    } else {
        art::draw_item(name, shape.picture_in(r), 1.0);
    }
}

/// A row's two lines, up to `right`: an item's name and what it does. A long name goes on in the
/// second line; what is cut then shows whole in a tooltip. The item is `None` when it no longer
/// exists.
fn row_text(column: &mut Column, r: Rect, shape: &Rows, right: f32, item: Option<&Item>) {
    let x = r.x + shape.text_x;
    let max = right - x;
    let measure = column.measure;
    let strong_w = |s: &str| strong_width(measure, s);
    let name = item.map_or(UNKNOWN, |item| &item.name);
    let effect = item.map(|item| effect(item).ok_or("No effect"));
    let (does, look) = match &effect {
        Some(Ok(does)) => {
            let look = Look(ui::BODY, Weight::Bold, hex(style::ACCENT_STRONG));
            (does.as_str(), look)
        }
        Some(Err(none)) => (*none, ui::caption(style::TEXT_SUBTLE)),
        None => ("", ui::caption(style::TEXT_SUBTLE)),
    };
    let does_w = |s: &str| measure(s, look.0, look.1);

    let does_cut = ui::ellipsize(does, max, &does_w);
    // The rest gives way to the effect, down to its "…".
    let rest_max = (max - 7.0 - does_w(&does_cut)).max(strong_w("…"));
    let (mut first, mut rest) = split(name, max, &strong_w);
    let mut rest_cut = ui::ellipsize(rest, rest_max, &strong_w);
    if rest_cut == "…" {
        // Its first line shows more of the name.
        (first, rest) = (name, "");
        rest_cut.clear();
    }
    let first_cut = ui::ellipsize(first, max, &strong_w);
    let effect_x = match rest {
        "" => 0.0,
        _ => strong_w(&rest_cut) + 7.0,
    };
    let does_cut = ui::ellipsize(&does_cut, max - effect_x, &does_w);

    if let Some(font) = column.font {
        let [upper, lower] = shape.baselines.map(|baseline| r.y + baseline);
        let ink = ui::strong(style::TEXT);
        ui::text_on(font, &first_cut, x, upper, ink);
        ui::text_on(font, &rest_cut, x, lower, ink);
        ui::text_on(font, &does_cut, x + effect_x, lower, look);
        let goal_x = effect_x + does_w(&does_cut) + 5.0;
        let subtle = ui::caption(style::TEXT_SUBTLE);
        let goal_w = measure(AN_ORDER, subtle.0, subtle.1);
        if matches!(effect, Some(Ok(_))) && goal_x + goal_w <= max {
            ui::text_on(font, AN_ORDER, x + goal_x, lower, subtle);
        }
    }
    let cut = first_cut != first || rest_cut != rest || does_cut != does;
    let text = Rect::new(x, r.y, max, r.h);
    if cut && column.hovered(text) {
        column.tooltip = Some(Tip::under(text, &format!("{name} · {does}")));
    }
}

/// The bar under a price at `r` that he can't pay: how much of `euros` is in his `money`.
pub fn savings_bar(r: Rect, money: u64, euros: u64) {
    let bar = Rect::new(r.x, r.y + 19.0, r.w, 7.0);
    let share = (money as f64 / euros as f64) as f32;
    let has = Rect {
        w: (bar.w * share).max(7.0),
        ..bar
    };
    ui::rounded_rect(bar, 4.0, hex(style::SAVINGS_TRACK));
    ui::rounded_rect(has, 4.0, hex(style::TEXT_SUBTLE));
}

/// The price in a row, true when pressed. With less than `euros` in his `money` it is no button: a
/// bar shows how much of it he has.
fn price_button(column: &mut Column, r: Rect, euros: u64, money: u64) -> bool {
    column.controls.push((r, Control::Button));
    let (hovered, lacks) = (column.hovered(r), euros.saturating_sub(money));
    if hovered {
        let label = match lacks {
            0 => "Add to cart".to_string(),
            _ => format!("{} more needed", price(lacks)),
        };
        column.tooltip = Some(Tip::under(r, &label));
    }
    if let Some(font) = column.font {
        let label = price(euros);
        if lacks == 0 {
            let (at, ink) = ui::raised(r, ButtonKind::Primary.face(), hovered);
            ui::text_centred(font, &label, at, Look(ui::BODY, Weight::SemiBold, ink));
        } else {
            let x = r.right() - strong_width(column.measure, &label);
            ui::text_on(font, &label, x, r.y + 13.0, ui::strong(style::TEXT_SUBTLE));
            savings_bar(r, money, euros);
        }
    }
    column.pressed(r)
}

/// The larger view of an item on `wall`: its picture on a lit stand, and what buying it would do
/// for him.
fn draw_showcase(font: &LabelFont, wall: Rect, shop: &Shop, (id, item): (ItemId, &Item)) {
    let measure = font.measurer();
    ui::rounded_rect(wall, 9.0, hex(style::WALL));
    let (x, y, s) = (wall.x - PAD, wall.y, wall.h);
    let light = [
        (48.0, 0.0),
        (86.0, 0.0),
        (115.0, s - 14.0),
        (19.0, s - 14.0),
    ];
    let [a, b, c, d] = light.map(|(dx, dy)| vec2(x + dx, y + dy));
    let white = rgba(style::SURFACE, 0.75);
    draw_triangle(a, b, c, white);
    draw_triangle(a, c, d, white);
    for (dy, rgb) in [(12.0, style::WALL_SHADE), (15.0, style::SURFACE)] {
        draw_ellipse(x + 67.0, y + s - dy, 48.0, 8.0, 0.0, hex(rgb));
    }
    let size = (s - 26.0).min(104.0);
    let picture = Rect::new(x + 67.0 - size / 2.0, y + s - 14.0 - size, size, size);
    art::draw_item(&item.name, picture, 1.0);

    let (x, m) = (x + 126.0, y + s / 2.0);
    let max = wall.right() - 8.0 - x;
    let text = |s: &str, dx: f32, line: f32, look: Look| {
        ui::text_on(font, s, x + dx, m + line, look);
    };
    let lead = Look(ui::LEAD, Weight::Bold, hex(style::TEXT));
    if measure(&item.name, lead.0, lead.1) <= max {
        text(&item.name, 0.0, -22.0, lead);
    } else {
        let strong_w = |s: &str| strong_width(&measure, s);
        let (first, rest) = split(&item.name, max, &strong_w);
        for (line, baseline) in [(first, -32.0), (rest, -16.0)] {
            let line = ui::ellipsize(line, max, &strong_w);
            text(&line, 0.0, baseline, ui::strong(style::TEXT));
        }
    }

    let muted = ui::caption(style::TEXT_MUTED);
    if let Some(effect) = effect(item) {
        let wide = measure(&effect, ui::FIGURE, Weight::Bold) > 80.0;
        let size = if wide { ui::LEAD } else { ui::FIGURE };
        let w = |s: &str| measure(s, size, Weight::Bold);
        let effect = ui::ellipsize(&effect, max, &w);
        let look = Look(size, Weight::Bold, hex(style::ACCENT_STRONG));
        text(&effect, 0.0, 5.0, look);
        let after = w(&effect) + 5.0;
        if after + measure(AN_ORDER, muted.0, muted.1) <= max {
            text(AN_ORDER, after, 5.0, muted);
        }
    } else {
        text("No effect", 0.0, 5.0, muted);
    }

    let (label, amount) = match shop.lacks(item) {
        0 => ("1 km would pay", shop.will_earn(Some(id))),
        lacks => ("Still to save", lacks),
    };
    text(label, 0.0, 25.0, ui::body(style::TEXT_MUTED));
    text(&price(amount), 0.0, 45.0, lead);
}

/// What an order of 1 km pays him, and with what is in the cart will pay, the amount drawn `pulse` times
/// as large.
fn draw_pay(font: &LabelFont, l: &Layout, shop: &Shop, pulse: f32) {
    let (x, right) = (l.panel.x, l.footer.right());
    face::draw(shop.pose, vec2(x + 25.0, l.pay + 13.0), 26.0, 1.0);
    let (pays, will_pay) = (
        shop.save.earnings_with(shop.items, []),
        shop.will_earn(None),
    );
    let label = "1 km order pays";
    let (baseline, look) = if pays == will_pay {
        let look = Look(ui::TITLE, Weight::Bold, hex(style::TEXT));
        (l.pay + 19.0, look)
    } else {
        let look = Look(ui::FIGURE, Weight::Bold, hex(style::ACCENT_STRONG));
        (l.pay + 20.0, look)
    };
    let muted = ui::body(style::TEXT_MUTED);
    ui::text_on(font, label, x + 46.0, l.pay + 17.5, muted);
    let amount = price(will_pay);
    let amount_x = right - font.measure(&amount, look.0, look.1);
    ui::grown(vec2(right, baseline - 6.0), pulse, || {
        ui::text_on(font, &amount, amount_x, baseline, look);
    });
    if pays != will_pay {
        let old = price(pays);
        let old_x = amount_x - 24.0 - strong_width(&font.measurer(), &old);
        if old_x >= x + 46.0 + font.measure(label, muted.0, muted.1) + 6.0 {
            let subtle = ui::strong(style::TEXT_SUBTLE);
            ui::text_on(font, &old, old_x, baseline, subtle);
            let c = vec2(pixel::round(amount_x - 12.0), baseline - 5.0);
            ui::icon(Icon::Arrow, c, subtle.2);
        }
    }
}

/// The trip's state and its button, the same on both tabs.
fn footer(column: &mut Column, r: Rect, state: Footer, has_order: bool) -> Option<Action> {
    let go = if has_order {
        "Go to shop after this order"
    } else {
        "Go to shop now"
    };
    let status = |column: &Column, s: &str, look| {
        if let Some(font) = column.font {
            ui::text_on(font, s, r.x, r.y + 20.0, look);
        }
    };
    let strong = ui::strong(style::TEXT);
    match state {
        Footer::Going => status(column, "On the way to the shop", strong),
        Footer::Queued => {
            status(column, "Shop is next", strong);
            let cancel = Rect::new(r.right() - 66.0, r.y, 66.0, 30.0);
            if column.button(cancel, ui::CANCEL_LABEL, ButtonKind::Secondary) {
                return Some(Action::Cancel);
            }
        }
        Footer::NoShop => {
            let look = ui::body(style::TEXT_SUBTLE);
            status(column, "No shop in the open areas yet", look);
        }
        Footer::EmptyCart => {
            column.button(r, go, ButtonKind::Disabled);
            if column.hovered(r) {
                column.tooltip = Some(Tip::under(r, "Add items first"));
            }
        }
        Footer::Ready => {
            if column.button(r, go, ButtonKind::Primary) {
                return Some(Action::Queue);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{side_panel, ui::tests::noto_measure};
    use osm_walker::places::{self, PlaceId, Places};
    use osm_walker::save::CartEntry;

    const FOOTERS: [Footer; 5] = [
        Footer::Going,
        Footer::Queued,
        Footer::NoShop,
        Footer::EmptyCart,
        Footer::Ready,
    ];
    const SCREENS: [Vec2; 2] = [vec2(800.0, 600.0), vec2(480.0, 360.0)];

    fn at(screen: Vec2) -> (Rect, Layout) {
        let side = side_panel::layout(screen, 1.0);
        (side.panel, layout(side.panel, side.wide))
    }

    /// Items 0 to `n`, each 50 € dearer than the last, from 50 €.
    fn goods(n: u64) -> Items {
        let item = |i| Item {
            name: format!("Item {i}"),
            price: 50 * (i + 1),
            sold: true,
            modifiers: vec![Modifier::EarnMore(5)],
        };
        (0..n).map(|i| (ItemId(i), item(i))).collect()
    }

    fn wallet(money: u64, cart: usize) -> Save {
        let entry = CartEntry {
            item: ItemId(0),
            paid: 50,
        };
        Save {
            money,
            cart: vec![entry; cart],
            ..Save::default()
        }
    }

    /// The shop with its player, at 800x600.
    struct Game {
        card: ShopCard,
        save: Save,
        items: Items,
        walker: Walker,
        l: Layout,
    }

    impl Game {
        fn new(money: u64, cart: usize, goods_n: u64) -> Game {
            let mut walker = Walker::new(0);
            let shop = places::Place {
                position: Some((42.69, 23.32)),
            };
            walker.set_shops(&Places::from([(PlaceId(0), shop)]), Trip::None);
            Game {
                card: ShopCard::default(),
                save: wallet(money, cart),
                items: goods(goods_n),
                walker,
                l: at(SCREENS[0]).1,
            }
        }

        fn input(&mut self, mouse: Vec2, pressed: bool, wheel: f32) -> Option<Action> {
            let his = (&mut self.save, &self.items, &mut self.walker);
            let input = Input { mouse, pressed };
            self.card
                .input(&self.l, his, input, wheel, 0.0, &noto_measure)
        }

        /// Whether the press changed something.
        fn press(&mut self, r: Rect) -> bool {
            let action = self.input(r.center(), true, 0.0);
            action.is_some_and(|action| action != Action::TooDear)
        }

        fn tip(&mut self, mouse: Vec2) -> Option<String> {
            let shop = Shop::new(&self.save, &self.items, &self.walker, Pose::CALM);
            let input = Input {
                mouse,
                pressed: false,
            };
            let shown = self.card.show(&self.l, &shop, input, None, &noto_measure);
            shown.tip.map(|tip| tip.label)
        }

        /// The button in row `i`: a price, or the cart's X.
        fn row_button(&mut self, i: usize) -> Rect {
            let shop = Shop::new(&self.save, &self.items, &self.walker, Pose::CALM);
            let shown = self
                .card
                .show(&self.l, &shop, ui::NO_INPUT, None, &noto_measure);
            shown.controls[1 + i].0
        }

        fn footer(&self) -> Footer {
            Shop::new(&self.save, &self.items, &self.walker, Pose::CALM).footer()
        }

        fn tab(&mut self, i: usize) {
            let cell = ui::segment_rects(self.l.tabs, 2)[i];
            assert!(!self.press(cell), "a tab changes no save");
        }
    }

    #[test]
    fn layout_is_pinned() {
        let (panel, l) = at(SCREENS[0]);
        let want = Layout {
            panel,
            tabs: Rect::new(536.0, 68.0, 252.0, 32.0),
            content: Rect::new(536.0, 108.0, 252.0, 404.0),
            showcase: Some(120.0),
            divider: 515.0,
            pay: 520.0,
            footer: Rect::new(536.0, 556.0, 252.0, 32.0),
        };
        assert_eq!(l, want);
        // Six rows fit under the showcase.
        assert_eq!(l.goods(), Rect::new(536.0, 236.0, 252.0, 276.0));
        assert!(ITEM_ROWS.full(6) <= l.goods().h);
        assert_eq!(at(vec2(1280.0, 800.0)).1.showcase, Some(132.0));
        let (_, l) = at(SCREENS[1]);
        assert_eq!(l.tabs, Rect::new(244.0, 102.0, 188.0, 30.0));
        assert_eq!(l.goods(), Rect::new(244.0, 140.0, 224.0, 115.0));
        assert_eq!((l.divider, l.pay, l.footer.y), (255.0, 259.0, 292.0));
    }

    #[test]
    fn nothing_overlaps_in_any_tab_footer_or_window() {
        let items = goods(9);
        for screen in SCREENS {
            let (panel, l) = at(screen);
            let inside = |a: Rect, b: Rect| {
                a.x >= b.x && a.y >= b.y && a.right() <= b.right() && a.bottom() <= b.bottom()
            };
            for state in FOOTERS {
                for tab in [ITEMS, CART] {
                    let mut card = ShopCard {
                        tab,
                        ..ShopCard::default()
                    };
                    let save = wallet(12345, if state == Footer::EmptyCart { 0 } else { 9 });
                    let shop = Shop {
                        save: &save,
                        items: &items,
                        trip: match state {
                            Footer::Going => Trip::Going,
                            Footer::Queued => Trip::Queued,
                            _ => Trip::None,
                        },
                        has_shop: state != Footer::NoShop,
                        has_order: true,
                        pose: Pose::CALM,
                    };
                    assert_eq!(shop.footer(), state);
                    let shown = card.show(&l, &shop, ui::NO_INPUT, None, &noto_measure);
                    let case = format!("{screen}, {state:?}, tab {}", card.tab);
                    let list = if tab == ITEMS { l.goods() } else { l.content };
                    let mut seen: Vec<Rect> = Vec::new();
                    for (i, (r, _)) in shown.controls.into_iter().enumerate() {
                        // After the tabs, all but the footer is cut to the list.
                        let row = i >= 1 && r.y != l.footer.y;
                        let r = if row { r.intersect(list) } else { Some(r) };
                        let Some(r) = r else { continue };
                        assert!(r.x >= panel.x && r.right() <= panel.right(), "{case}");
                        for other in &seen {
                            assert!(!ui::inset(r, -3.9).overlaps(other), "{case}: {r:?}");
                        }
                        seen.push(r);
                    }
                    assert!(inside(seen[0], panel), "{case}");
                    assert!(
                        l.divider >= l.content.bottom()
                            && l.divider + 1.0 < l.pay
                            && l.pay + 28.0 < l.footer.y,
                        "{case}"
                    );
                    assert!(inside(l.footer, panel), "{case}");
                }
            }
        }
    }

    #[test]
    fn the_trip_button_is_the_same_on_both_tabs() {
        for state in FOOTERS {
            let (_, l) = at(SCREENS[0]);
            let mut last = None;
            for tab in [ITEMS, CART] {
                let items = goods(3);
                let save = wallet(0, usize::from(state != Footer::EmptyCart));
                let shop = Shop {
                    save: &save,
                    items: &items,
                    trip: match state {
                        Footer::Going => Trip::Going,
                        Footer::Queued => Trip::Queued,
                        _ => Trip::None,
                    },
                    has_shop: state != Footer::NoShop,
                    has_order: true,
                    pose: Pose::CALM,
                };
                let mut card = ShopCard {
                    tab,
                    ..ShopCard::default()
                };
                let shown = card.show(&l, &shop, ui::NO_INPUT, None, &noto_measure);
                let in_footer = shown
                    .controls
                    .into_iter()
                    .filter(|(r, _)| r.y == l.footer.y);
                let in_footer: Vec<_> = in_footer.collect();
                if let Some(last) = last.replace(in_footer.clone()) {
                    assert_eq!(last, in_footer, "{state:?}");
                }
            }
            let has_button = !matches!(state, Footer::Going | Footer::NoShop);
            assert_eq!(last.map(|l| l.len()), Some(usize::from(has_button)));
        }
    }

    #[test]
    fn it_starts_on_items_and_each_tab_at_the_top() {
        let mut game = Game::new(0, 1, 20);
        assert_eq!((game.card.tab, game.card.scroll), (ITEMS, 0.0));
        game.input(game.l.goods().center(), false, -1.0);
        assert!(game.card.scroll > 0.0);
        game.tab(CART);
        assert_eq!((game.card.tab, game.card.scroll), (CART, 0.0));
    }

    #[test]
    fn a_press_buys_only_what_he_can_pay() {
        let mut game = Game::new(120, 0, 3);
        let prices = [0, 1, 2].map(|i| game.row_button(i));
        assert_eq!(game.tip(prices[0].center()).as_deref(), Some("Add to cart"));
        let lacks = game.tip(prices[2].center());
        assert_eq!(lacks.as_deref(), Some("30 € more needed"));
        let dear = game.input(prices[2].center(), true, 0.0);
        assert_eq!(dear, Some(Action::TooDear));
        assert_eq!((game.save.money, game.save.cart.len()), (120, 0));
        assert!(game.press(prices[0]) && game.press(prices[0]));
        assert_eq!((game.save.money, game.save.cart.len()), (20, 2));
        assert!(!game.press(prices[0]));
        assert_eq!((game.save.money, game.save.cart.len()), (20, 2));
    }

    #[test]
    fn removing_gives_back_what_he_paid_and_drops_a_queued_trip() {
        let mut game = Game::new(0, 2, 1);
        // The price has gone up since.
        game.items.get_mut(&ItemId(0)).unwrap().price = 80;
        game.tab(CART);
        let x = game.row_button(0);
        let tip = game.tip(x.center());
        assert_eq!(tip.as_deref(), Some("Remove, get 50 € back"));
        assert!(game.press(game.l.footer));
        assert_eq!(game.footer(), Footer::Queued);
        assert!(game.press(x));
        assert_eq!((game.save.money, game.footer()), (50, Footer::Queued));
        assert!(game.press(x));
        assert_eq!((game.save.money, game.footer()), (100, Footer::EmptyCart));
        assert_eq!(game.walker.trip(), Trip::None);
    }

    #[test]
    fn the_footer_queues_and_cancels_the_trip_on_both_tabs() {
        for tab in [ITEMS, CART] {
            let mut game = Game::new(0, 0, 3);
            if tab == CART {
                game.tab(CART);
            }
            let footer = game.l.footer;
            assert_eq!(game.footer(), Footer::EmptyCart);
            let tip = game.tip(footer.center());
            assert_eq!(tip.as_deref(), Some("Add items first"));
            assert!(!game.press(footer));
            assert_eq!(game.walker.trip(), Trip::None);

            game.save = wallet(0, 1);
            assert_eq!(game.footer(), Footer::Ready);
            assert!(game.press(footer));
            assert_eq!(game.walker.trip(), Trip::Queued);
            assert!(!game.press(footer), "the status text is no button");
            let cancel = Rect::new(footer.right() - 60.0, footer.y, 50.0, footer.h);
            assert!(game.press(cancel));
            assert_eq!(game.walker.trip(), Trip::None);

            game.walker.set_shops(&Places::new(), Trip::None);
            assert_eq!(game.footer(), Footer::NoShop);
            assert!(!game.press(footer));
        }
    }

    #[test]
    fn the_wheel_scrolls_the_rows_that_do_not_fit() {
        let mut game = Game::new(0, 12, 15);
        let (over, list) = (game.l.goods().center(), game.l.goods().h);
        game.input(over, false, -1.0);
        assert_eq!(game.card.scroll, 32.0);
        game.input(vec2(100.0, 300.0), false, -1.0);
        assert_eq!(game.card.scroll, 32.0, "off the panel");
        for _ in 0..20 {
            game.input(over, false, -1.0);
        }
        assert_eq!(game.card.scroll, 15.0 * 46.0 - 3.0 - list);
        // A row scrolled under the tabs takes no press.
        game.save.money = 999;
        let hidden = game.row_button(0);
        assert!(hidden.bottom() < game.l.goods().y);
        assert!(!game.press(hidden));

        game.tab(CART);
        assert_eq!(game.card.scroll, 0.0);
        for _ in 0..20 {
            game.input(over, false, -1.0);
        }
        let end = game.card.scroll;
        assert_eq!(end, 12.0 * 54.0 - 3.0 - game.l.content.h);
        let last = game.row_button(11);
        assert!(game.press(last));
        game.input(ui::NO_INPUT.mouse, false, 0.0);
        assert_eq!(game.card.scroll, end - 54.0, "a removal clamps it");
    }

    #[test]
    fn a_cut_line_shows_whole_in_a_tooltip() {
        let mut game = Game::new(0, 0, 1);
        let text = game.l.goods().point() + vec2(ITEM_ROWS.text_x + 5.0, 11.0);
        let name = "Waterproof hiking boots with laces and a spare pair";
        let item = game.items.get_mut(&ItemId(0)).unwrap();
        item.name = name.to_string();
        item.modifiers = vec![Modifier::EarnMore(5), Modifier::EarnTimes(2.5)];
        let whole = format!("{name} · +5 € · ×2.5");
        assert_eq!(game.tip(text), Some(whole));
        let item = game.items.get_mut(&ItemId(0)).unwrap();
        (item.name, item.modifiers) = ("Cap".to_string(), Vec::new());
        assert_eq!(super::effect(item), None);
        assert_eq!(game.tip(text), None);
    }

    #[test]
    fn a_long_name_goes_on_in_a_second_line_at_a_space() {
        let letters = |s: &str| s.chars().count() as f32;
        let split = |max| super::split("Waterproof hiking boots", max, &letters);
        assert_eq!(split(23.0), ("Waterproof hiking boots", ""));
        assert_eq!(split(22.0), ("Waterproof hiking", "boots"));
        assert_eq!(split(16.0), ("Waterproof", "hiking boots"));
        assert_eq!(split(5.0), ("Waterproof hiking boots", ""));
    }

    #[test]
    fn an_order_pays_more_with_the_cart_and_the_item_in_the_showcase() {
        let game = Game::new(50, 2, 3);
        let shop = Shop::new(&game.save, &game.items, &game.walker, Pose::CALM);
        let now = shop.save.earnings_with(shop.items, []);
        assert_eq!(shop.will_earn(None), now + 10);
        assert_eq!(shop.will_earn(Some(ItemId(2))), now + 15);
        let lacks = [0, 2].map(|i| shop.lacks(&game.items[&ItemId(i)]));
        assert_eq!(lacks, [0, 100]);
    }

    #[test]
    fn each_purchase_flies_and_grows_the_money_once() {
        let mut game = Game::new(100, 0, 1);
        assert_eq!(game.card.pulse(0.0), 1.0);
        let button = game.row_button(0);
        assert!(game.press(button) && game.press(button));
        assert_eq!(game.card.flights.len(), 2);
        assert!((game.card.pulse(PULSE_S / 2.0) - 1.25).abs() < 0.001);
        assert!((game.card.pulse(PULSE_S) - 1.0).abs() < 0.001);
        assert!(!game.press(button), "he can't pay for a third");
        assert_eq!(game.card.flights.len(), 2);
    }
}
