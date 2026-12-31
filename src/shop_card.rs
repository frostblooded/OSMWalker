//! The shop page of the side panel: the items he can buy, how many of each are in his cart, what an
//! order pays him, and his trip to the shop. The game goes on beside it.

use std::collections::BTreeSet;

use macroquad::prelude::*;
use osm_walker::entity::{Entity, EntityId, World};
use osm_walker::gameplay::PayRates;
use osm_walker::items::{self, Modifier};
use osm_walker::places::PlaceKind;
use osm_walker::style::{self, hex};
use osm_walker::walker::{Trip, Walker};

use crate::face::{self, Pose};
use crate::label_draw::{LabelFont, Weight};
use crate::pixel;
use crate::ui::{
    self, ButtonKind, CONTROL_H, Column, Control, Icon, Input, Look, Measure, PAD, Tip,
};

const SCROLL_STEP: f32 = 32.0;
const PULSE_S: f64 = 0.22;
const AN_ORDER: &str = "an order";
const NO_SHOP: &str = "No shop to go to yet";

/// Where the page's fixed parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    panel: Rect,
    /// The list, down to the divider.
    content: Rect,
    divider: f32,
    /// What an order pays, and his trip.
    pay: Rect,
}

/// The page on the side panel as drawn, `wide` or not.
pub fn layout(panel: Rect, wide: bool) -> Layout {
    let (x, w) = (panel.x + PAD, panel.w - 2.0 * PAD);
    let (top, under) = if wide { (68.0, 12.0) } else { (48.0, 8.0) };
    let pay = Rect::new(x, panel.bottom() - under - 32.0, w, 32.0);
    let (bottom, divider) = if wide {
        (pay.y - 11.0, pay.y - 8.0)
    } else {
        (pay.y - 6.0, pay.y - 6.0)
    };
    let top = panel.y + top;
    Layout {
        panel,
        content: Rect::new(x, top, w, bottom - top),
        divider,
        pay,
    }
}

/// What the page shows, besides its own state.
pub struct Shop<'a> {
    pub world: &'a World,
    pub rates: PayRates,
    pub trip: Trip,
    /// Whether an open area has a shop that sells something in his cart.
    pub has_shop: bool,
    /// He has an order to deliver first.
    pub has_order: bool,
    /// His face beside what an order pays.
    pub pose: Pose,
}

impl<'a> Shop<'a> {
    pub fn new(world: &'a World, rates: PayRates, walker: &Walker, pose: Pose) -> Self {
        let wanted = world.wanted_shops().unwrap_or_default();
        Shop {
            world,
            rates,
            trip: walker.trip(),
            has_shop: walker.open_shops().any(|(id, _)| wanted.contains(&id)),
            has_order: walker.has_order,
            pose,
        }
    }

    /// The items that a shop on the map sells.
    fn rows(&self) -> Vec<Row<'a>> {
        let shops = PlaceKind::Shop.all(self.world);
        let shops = shops.filter(|(_, shop)| shop.world().is_some());
        let sold: BTreeSet<EntityId> = shops
            .flat_map(|(_, shop)| shop.sells().iter().map(|item| item.id()))
            .collect();
        let sold = items::all(self.world).filter(|(id, _)| sold.contains(id));
        let rows = sold.map(|(id, item)| {
            let in_cart = self.world.cart().iter();
            let in_cart = in_cart.filter(|entry| entry.item.id() == id);
            Row {
                id,
                item,
                in_cart: in_cart.count(),
            }
        });
        rows.collect()
    }

    /// What he is told about his trip; None with nothing to get.
    fn status(&self) -> Option<&'static str> {
        const GOING: &str = "Going to the shop";
        match self.trip {
            Trip::Going(_) => Some(GOING),
            _ if self.world.cart().is_empty() => None,
            _ if !self.has_shop => Some(NO_SHOP),
            _ if self.has_order => Some("Shop after this order"),
            _ => Some(GOING),
        }
    }

    /// What an order of 1 km will pay with the cart.
    fn will_earn(&self) -> u64 {
        let cart = self.world.cart().iter().map(|entry| entry.item.id());
        self.world.earnings_with(self.rates, cart)
    }

    /// How much he lacks for `item`.
    fn lacks(&self, item: &Entity) -> u64 {
        item.price().saturating_sub(self.world.money())
    }
}

struct Row<'a> {
    id: EntityId,
    item: &'a Entity,
    in_cart: usize,
}

/// What a press on the page does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Add(EntityId),
    /// He pressed a price he can't pay. Changes nothing.
    TooDear,
    /// The cart's entry at this index.
    Remove(usize),
}

/// One frame of the page.
#[derive(Default)]
struct Shown {
    action: Option<Action>,
    tip: Option<Tip>,
    /// Every control's rect, the rows' as scrolled; for the layout tests.
    #[cfg_attr(not(test), allow(dead_code))]
    controls: Vec<(Rect, Control)>,
}

#[derive(Debug, Default, PartialEq)]
pub struct ShopCard {
    scroll: f32,
    /// When he last bought an item.
    bought: Option<f64>,
}

/// A row's height without its lower edge.
const ROW_H: f32 = 40.0;
const ROW_EDGE_H: f32 = 2.0;
const ROW_GAP: f32 = 4.0;
const ROW_PITCH: f32 = ROW_H + ROW_EDGE_H + ROW_GAP;
const ROW_TEXT_X: f32 = 12.0;
const ROW_BASELINES: [f32; 2] = [16.5, 34.0];
const BADGE_GAP: f32 = 6.0;

/// The height of `n` rows, the first 1 under the list's top.
fn rows_h(n: usize) -> f32 {
    1.0 + n as f32 * ROW_PITCH - ROW_GAP
}

impl ShopCard {
    /// Takes this frame's press and wheel, and says what the press did.
    pub fn input(
        &mut self,
        l: &Layout,
        (world, rates, walker): (&mut World, PayRates, &Walker),
        input: Input,
        wheel: f32,
        now: f64,
        measure: Measure,
    ) -> Option<Action> {
        if wheel != 0.0 && l.panel.contains(input.mouse) {
            self.scroll -= wheel.signum() * SCROLL_STEP;
        }
        let shop = Shop::new(world, rates, walker, Pose::CALM);
        let shown = self.show(l, &shop, input, None, measure);
        match shown.action? {
            Action::Add(id) => {
                if !world.add_to_cart(id) {
                    return None;
                }
                self.bought = Some(now);
            }
            Action::TooDear => {}
            Action::Remove(index) => world.remove_from_cart(index),
        }
        shown.action
    }

    /// How large his money and what an order pays are drawn: they grow and shrink on a purchase.
    pub fn pulse(&self, now: f64) -> f32 {
        pulse(self.bought.unwrap_or(f64::NEG_INFINITY), now)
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
        let mut action = None;
        let mut column = Column::new(l.content, l.panel, input, font, measure);
        let rows = shop.rows();
        let list = l.content;
        let full = rows_h(rows.len());
        self.scroll = self.scroll.clamp(0.0, (full - list.h).max(0.0));
        column.clip = list;
        if font.is_some() {
            ui::scissor(Some(list));
        }
        if let (true, Some(font)) = (rows.is_empty(), font) {
            let empty = "Nothing for sale";
            let x = list.center().x - column.width(empty) / 2.0;
            let look = ui::body(style::TEXT_SUBTLE);
            ui::text_on(font, empty, x, list.y + 38.0, look);
        }
        let widest = |labels: &mut dyn Iterator<Item = String>| {
            let widths = labels.map(|label| strong_width(measure, &label));
            widths.fold(0.0, f32::max).ceil()
        };
        let price_w =
            (widest(&mut rows.iter().map(|row| price(row.item.price()))) + 14.0).max(52.0);
        let count_w = (widest(&mut rows.iter().map(|row| row.in_cart.to_string())) + 8.0).max(20.0);
        for (i, &Row { id, item, in_cart }) in rows.iter().enumerate() {
            let y = list.y + 1.0 - self.scroll + i as f32 * ROW_PITCH;
            let r = Rect::new(list.x, y, list.w, ROW_H);
            draw_row(&column, r);
            let button = Rect::new(r.right() - 6.0 - price_w, r.y + 5.0, price_w, CONTROL_H);
            let mut right = button.x - 8.0;
            // The last one he added.
            let last = shop
                .world
                .cart()
                .iter()
                .rposition(|entry| entry.item.id() == id);
            if let Some(last) = last {
                let w = CONTROL_H + count_w;
                let count = Rect::new(button.x - 6.0 - w, button.y, w, CONTROL_H);
                right = count.x - 4.0;
                if cart_count(&mut column, count, in_cart, shop.world.cart()[last].paid) {
                    action = Some(Action::Remove(last));
                }
            }
            let owned = shop.world.owned().find(|&(owned, _)| owned == id);
            let owned = owned.map_or(0, |(_, count)| count);
            row_text(&mut column, r, right, item, owned);
            if price_button(&mut column, button, item.price(), shop.world.money()) {
                action = Some(if shop.lacks(item) == 0 {
                    Action::Add(id)
                } else {
                    Action::TooDear
                });
            }
        }
        column.clip = l.panel;
        if font.is_some() {
            ui::scissor(None);
            if full > list.h {
                let y = list.y + list.h * self.scroll / full;
                let thumb = Rect::new(l.panel.right() - 8.0, y, 4.0, list.h * list.h / full);
                ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
            }
            ui::divider(list.x, l.divider, list.w);
        }
        if shop.status() == Some(NO_SHOP) && column.hovered(l.pay) {
            column.tooltip = Some(Tip::under(l.pay, "Open an area with a shop"));
        }
        Shown {
            action,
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

/// What `item` does, his speed before his pay; None when it does nothing.
fn effect(item: &Entity) -> Option<String> {
    let (mut speed, mut pay) = (Vec::new(), Vec::new());
    for modifier in item.modifiers() {
        match modifier {
            Modifier::EarnMore(euros) => pay.push(format!("+{euros} €")),
            Modifier::EarnTimes(by) => pay.push(format!("×{by}")),
            Modifier::WalkTimes(by) => speed.push(format!("×{by}")),
        }
    }
    if let Some(last) = speed.last_mut() {
        last.push_str(" speed");
    }
    speed.append(&mut pay);
    Some(speed.join(" · ")).filter(|all| !all.is_empty())
}

/// Whether it changes what an order pays.
fn pays(item: &Entity) -> bool {
    let is_pay = |m: &Modifier| !matches!(m, Modifier::WalkTimes(_));
    item.modifiers().iter().any(is_pay)
}

/// `does` cut to `max` after a whole effect, so that no number is cut; within the first when even that
/// does not fit.
fn cut_effect(does: &str, max: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(does) <= max {
        return does.to_string();
    }
    let ends = does.rmatch_indices(" · ");
    let mut cuts = ends.map(|(at, dot)| format!("{}{dot}…", &does[..at]));
    cuts.find(|cut| measure(cut) <= max)
        .unwrap_or_else(|| ui::ellipsize(does, max, measure))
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

fn draw_row(column: &Column, r: Rect) {
    if column.font.is_some() {
        ui::rounded_rect(ui::lower(r, ROW_EDGE_H), 9.0, hex(style::ROW_EDGE));
        ui::rounded_rect(r, 9.0, hex(style::ROW));
    }
}

/// A row's two lines, up to `right`: an item's name and what it does. A long name goes on in the
/// second line; what is cut then shows whole in a tooltip. After the first line a badge says how many
/// he has, if any.
fn row_text(column: &mut Column, r: Rect, right: f32, item: &Entity, owned: u64) {
    let x = r.x + ROW_TEXT_X;
    let max = right - x;
    let measure = column.measure;
    let strong_w = |s: &str| strong_width(measure, s);
    let name = item.name();
    let effect = effect(item);
    let (does, look) = match &effect {
        Some(does) => {
            let look = Look(ui::BODY, Weight::Bold, hex(style::ACCENT_STRONG));
            (does.as_str(), look)
        }
        None => ("No effect", ui::caption(style::TEXT_SUBTLE)),
    };
    let does_w = |s: &str| measure(s, look.0, look.1);

    let badge = (owned > 0).then(|| {
        let label = format!("×{owned}");
        let w = measure(&label, ui::CAPTION, Weight::SemiBold) + 10.0;
        (label, w.ceil().max(ui::BADGE_H))
    });
    let first_max = max - badge.as_ref().map_or(0.0, |(_, w)| BADGE_GAP + w);

    let does_cut = cut_effect(does, max, &does_w);
    // The rest gives way to the effect, down to its "…".
    let rest_max = (max - 7.0 - does_w(&does_cut)).max(strong_w("…"));
    let (mut first, mut rest) = split(name, first_max, &strong_w);
    let mut rest_cut = ui::ellipsize(rest, rest_max, &strong_w);
    if rest_cut == "…" {
        // Its first line shows more of the name.
        (first, rest) = (name, "");
        rest_cut.clear();
    }
    let first_cut = ui::ellipsize(first, first_max, &strong_w);
    let effect_x = match rest {
        "" => 0.0,
        _ => strong_w(&rest_cut) + 7.0,
    };
    let does_cut = cut_effect(does, max - effect_x, &does_w);

    if let Some(font) = column.font {
        let [upper, lower] = ROW_BASELINES.map(|baseline| r.y + baseline);
        let ink = ui::strong(style::TEXT);
        ui::text_on(font, &first_cut, x, upper, ink);
        if let Some((label, w)) = badge {
            let badge_x = x + strong_w(&first_cut) + BADGE_GAP;
            let badge = Rect::new(badge_x, r.y + 3.0, w, ui::BADGE_H);
            ui::draw_badge(font, badge, &label, style::TEXT);
        }
        ui::text_on(font, &rest_cut, x, lower, ink);
        ui::text_on(font, &does_cut, x + effect_x, lower, look);
        let goal_x = effect_x + does_w(&does_cut) + 5.0;
        let subtle = ui::caption(style::TEXT_SUBTLE);
        let goal_w = measure(AN_ORDER, subtle.0, subtle.1);
        if pays(item) && goal_x + goal_w <= max {
            ui::text_on(font, AN_ORDER, x + goal_x, lower, subtle);
        }
    }
    let cut = first_cut != first || rest_cut != rest || does_cut != does;
    let text = Rect::new(x, r.y, max, r.h);
    if cut && column.hovered(text) {
        column.tooltip = Some(Tip::under(text, &format!("{name} · {does}")));
    }
}

/// The box at `r` with a minus and how many of an item are `in_cart`; true when the minus, which
/// gives back what he `paid`, is pressed.
fn cart_count(column: &mut Column, r: Rect, in_cart: usize, paid: u64) -> bool {
    let minus = Rect { w: CONTROL_H, ..r };
    column.controls.push((minus, Control::Button));
    let hovered = column.hovered(minus);
    if hovered {
        let label = format!("Take one out, get {} back", price(paid));
        column.tooltip = Some(Tip::under(minus, &label));
    } else if column.hovered(r) {
        column.tooltip = Some(Tip::under(r, &format!("{in_cart} in the cart")));
    }
    if let Some(font) = column.font {
        ui::rounded_rect(ui::lower(r, 3.0), 8.0, hex(style::ROW_EDGE));
        ui::bordered(r, 8.0, hex(style::SURFACE), style::CONTROL_BORDER);
        let (at, ink) = ui::raised(minus, ButtonKind::Secondary.face(), hovered);
        ui::icon(Icon::Minus, at.center(), ink);
        let count = Rect::new(minus.right(), r.y, r.w - minus.w, r.h);
        let look = ui::strong(style::TEXT);
        ui::text_centred(font, &in_cart.to_string(), count, look);
    }
    column.pressed(minus)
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

/// What an order of 1 km pays him, and with what is in the cart will pay, the amount drawn `pulse` times
/// as large. Under its label how his trip to the shop stands.
fn draw_pay(font: &LabelFont, l: &Layout, shop: &Shop, pulse: f32) {
    let (x, y, right) = (l.panel.x, l.pay.y, l.pay.right());
    face::draw(shop.pose, vec2(x + 25.0, y + 16.0), 26.0, 1.0);
    let (pays, will_pay) = (shop.world.earnings_with(shop.rates, []), shop.will_earn());
    let label = "1 km order pays";
    let (baseline, look) = if pays == will_pay {
        let look = Look(ui::TITLE, Weight::Bold, hex(style::TEXT));
        (y + 22.0, look)
    } else {
        let look = Look(ui::FIGURE, Weight::Bold, hex(style::ACCENT_STRONG));
        (y + 23.0, look)
    };
    let muted = ui::body(style::TEXT_MUTED);
    let mut text_w = font.measure(label, muted.0, muted.1);
    let mut label_y = y + 20.5;
    if let Some(status) = shop.status() {
        label_y = y + 13.0;
        let look = Look(ui::CAPTION, Weight::SemiBold, hex(style::TEXT));
        ui::text_on(font, status, x + 46.0, y + 28.0, look);
        text_w = text_w.max(font.measure(status, look.0, look.1));
    }
    ui::text_on(font, label, x + 46.0, label_y, muted);
    let amount = price(will_pay);
    let amount_x = right - font.measure(&amount, look.0, look.1);
    ui::grown(vec2(right, baseline - 6.0), pulse, || {
        ui::text_on(font, &amount, amount_x, baseline, look);
    });
    if pays != will_pay {
        let old = price(pays);
        let old_x = amount_x - 24.0 - strong_width(&font.measurer(), &old);
        if old_x >= x + 46.0 + text_w + 6.0 {
            let subtle = ui::strong(style::TEXT_SUBTLE);
            ui::text_on(font, &old, old_x, baseline, subtle);
            let c = vec2(pixel::round(amount_x - 12.0), baseline - 5.0);
            ui::icon(Icon::Arrow, c, subtle.2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{side_panel, ui::tests::noto_measure};
    use osm_walker::entity::{Cart, Handle, Money, Owned, Position, Price, Sells};
    use osm_walker::player::{self, CartEntry, PLAYER};

    const SCREENS: [Vec2; 2] = [vec2(800.0, 600.0), vec2(480.0, 360.0)];

    fn at(screen: Vec2) -> (Rect, Layout) {
        let side = side_panel::layout(screen, 1.0);
        (side.panel, layout(side.panel, side.wide))
    }

    const RATES: PayRates = PayRates {
        base: 5,
        per_km: 10,
        min: 1,
    };

    const SHOP: EntityId = EntityId(100);

    /// A shop with items 0 to `n`, each 50 € dearer than the last, from 50 €.
    fn goods(n: u64) -> World {
        let item = |i| {
            let modifiers = vec![Modifier::EarnMore(5)];
            let item = items::item(&format!("Item {i}"), 50 * (i + 1), modifiers);
            (EntityId(i), item)
        };
        let sells = Sells((0..n).map(|i| Handle::to(EntityId(i))).collect());
        let shop = PlaceKind::Shop.new_entity().with(sells);
        let shop = (SHOP, shop.with(Position(42.69, 23.32)));
        let mut world = World::default();
        world
            .load((0..n).map(item).chain([shop]).collect())
            .unwrap();
        world
    }

    /// `goods(n)` and the player with this money and so many of the first item in the cart.
    fn wallet(n: u64, money: u64, cart: usize) -> World {
        let entry = CartEntry {
            item: Handle::to(EntityId(0)),
            paid: 50,
        };
        let player = player::new(money, vec![entry; cart], Default::default());
        let mut world = goods(n);
        world.load(vec![(PLAYER, player)]).unwrap();
        world
    }

    /// The shop with its player, at 800x600.
    struct Game {
        card: ShopCard,
        world: World,
        walker: Walker,
        l: Layout,
    }

    impl Game {
        fn new(money: u64, cart: usize, goods_n: u64) -> Game {
            let mut walker = Walker::new(0);
            let world = wallet(goods_n, money, cart);
            walker.set_shops(&world, Trip::None);
            Game {
                card: ShopCard::default(),
                world,
                walker,
                l: at(SCREENS[0]).1,
            }
        }

        fn input(&mut self, mouse: Vec2, pressed: bool, wheel: f32) -> Option<Action> {
            let his = (&mut self.world, RATES, &self.walker);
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
            let shop = Shop::new(&self.world, RATES, &self.walker, Pose::CALM);
            let input = Input {
                mouse,
                pressed: false,
            };
            let shown = self.card.show(&self.l, &shop, input, None, &noto_measure);
            shown.tip.map(|tip| tip.label)
        }

        /// Every control: in each row the minus, if any, and the price.
        fn buttons(&mut self) -> Vec<Rect> {
            let shop = Shop::new(&self.world, RATES, &self.walker, Pose::CALM);
            let shown = self
                .card
                .show(&self.l, &shop, ui::NO_INPUT, None, &noto_measure);
            shown.controls.into_iter().map(|(r, _)| r).collect()
        }
    }

    #[test]
    fn layout_is_pinned() {
        let (panel, l) = at(SCREENS[0]);
        let want = Layout {
            panel,
            content: Rect::new(536.0, 68.0, 252.0, 477.0),
            divider: 548.0,
            pay: Rect::new(536.0, 556.0, 252.0, 32.0),
        };
        assert_eq!(l, want);
        let (_, l) = at(SCREENS[1]);
        assert_eq!(l.content, Rect::new(244.0, 140.0, 224.0, 150.0));
        assert_eq!(l.divider, 290.0);
        assert_eq!(l.pay, Rect::new(244.0, 296.0, 224.0, 32.0));
    }

    #[test]
    fn nothing_overlaps_in_any_window() {
        let mut world = wallet(9, 12345, 100);
        world.get_mut(EntityId(8)).unwrap().set(Price(12500));
        let mut cart = world.cart().to_vec();
        cart.extend((1..9).map(|id| CartEntry {
            item: Handle::to(EntityId(id)),
            paid: 50,
        }));
        world.get_mut(PLAYER).unwrap().set(Cart(cart));
        for screen in SCREENS {
            let (panel, l) = at(screen);
            let shop = Shop {
                world: &world,
                rates: RATES,
                trip: Trip::Queued,
                has_shop: true,
                has_order: true,
                pose: Pose::CALM,
            };
            let mut card = ShopCard::default();
            let shown = card.show(&l, &shop, ui::NO_INPUT, None, &noto_measure);
            let controls: Vec<Rect> = shown.controls.into_iter().map(|(r, _)| r).collect();
            assert_eq!(controls.len(), 18, "a minus and a price in each row");
            for (i, r) in controls.iter().enumerate() {
                // Some of the name shows left of them.
                assert!(r.x >= panel.x + 60.0 && r.right() <= panel.right());
                for other in &controls[..i] {
                    assert!(!ui::inset(*r, -3.9).overlaps(other), "{screen}: {r:?}");
                }
            }
            assert!(l.divider >= l.content.bottom() && l.divider + 1.0 < l.pay.y);
            assert!(l.pay.bottom() < panel.bottom());
        }
    }

    #[test]
    fn it_says_how_his_trip_stands() {
        let (full, empty) = (wallet(1, 0, 1), wallet(1, 0, 0));
        let status = |world, trip, has_shop, has_order| {
            let shop = Shop {
                world,
                rates: RATES,
                trip,
                has_shop,
                has_order,
                pose: Pose::CALM,
            };
            shop.status()
        };
        let going = Some("Going to the shop");
        assert_eq!(status(&full, Trip::Going(SHOP), true, true), going);
        assert_eq!(status(&full, Trip::Queued, true, false), going);
        let after = Some("Shop after this order");
        assert_eq!(status(&full, Trip::Queued, true, true), after);
        assert_eq!(status(&full, Trip::Queued, false, true), Some(NO_SHOP));
        assert_eq!(status(&empty, Trip::None, false, true), None);
    }

    #[test]
    fn without_an_open_shop_a_tooltip_says_what_to_do() {
        let mut game = Game::new(0, 1, 1);
        let pay = game.l.pay.center();
        assert_eq!(game.tip(pay), None);
        game.walker.set_shops(&World::default(), Trip::None);
        assert_eq!(game.tip(pay).as_deref(), Some("Open an area with a shop"));
    }

    #[test]
    fn a_press_buys_only_what_he_can_pay() {
        let mut game = Game::new(120, 0, 3);
        let prices = game.buttons();
        assert_eq!(game.tip(prices[0].center()).as_deref(), Some("Add to cart"));
        let lacks = game.tip(prices[2].center());
        assert_eq!(lacks.as_deref(), Some("30 € more needed"));
        let dear = game.input(prices[2].center(), true, 0.0);
        assert_eq!(dear, Some(Action::TooDear));
        assert_eq!((game.world.money(), game.world.cart().len()), (120, 0));
        assert!(game.press(prices[0]) && game.press(prices[0]));
        assert_eq!((game.world.money(), game.world.cart().len()), (20, 2));
        assert!(!game.press(prices[0]));
        assert_eq!((game.world.money(), game.world.cart().len()), (20, 2));
    }

    #[test]
    fn the_minus_takes_out_the_last_one_added_at_what_he_paid() {
        let mut game = Game::new(100, 0, 2);
        let price = game.buttons()[0];
        assert_eq!(game.buttons().len(), 2, "no minus with none in the cart");
        assert!(game.press(price));
        // The price has gone up since.
        let item = game.world.get_mut(EntityId(0)).unwrap();
        item.set(Price(30));
        assert!(game.press(price), "it stays where it was");
        assert_eq!((game.world.money(), game.world.cart().len()), (20, 2));
        let minus = game.buttons()[0];
        let count = vec2(minus.right() + 10.0, minus.center().y);
        assert_eq!(game.tip(count).as_deref(), Some("2 in the cart"));
        for (back, money) in [(30, 50), (50, 100)] {
            let tip = game.tip(minus.center()).unwrap();
            assert_eq!(tip, format!("Take one out, get {back} € back"));
            assert!(game.press(minus));
            assert_eq!(game.world.money(), money);
        }
        assert!(game.world.cart().is_empty() && !game.press(minus));
    }

    #[test]
    fn only_what_a_placed_shop_sells_is_listed() {
        let mut game = Game::new(0, 0, 3);
        let sells = Sells([2, 0, 77].map(|id| Handle::to(EntityId(id))).into());
        game.world.get_mut(SHOP).unwrap().set(sells.clone());
        let listed = |game: &Game| {
            let shop = Shop::new(&game.world, RATES, &game.walker, Pose::CALM);
            shop.rows().iter().map(|row| row.id.0).collect::<Vec<_>>()
        };
        assert_eq!(listed(&game), [0, 2], "none that is not loaded");
        let unplaced = PlaceKind::Shop.new_entity();
        *game.world.get_mut(SHOP).unwrap() = unplaced.with(sells);
        assert!(listed(&game).is_empty());
    }

    #[test]
    fn the_wheel_scrolls_the_rows_that_do_not_fit() {
        let mut game = Game::new(0, 0, 15);
        let (over, list) = (game.l.content.center(), game.l.content.h);
        game.input(over, false, -1.0);
        assert_eq!(game.card.scroll, 32.0);
        game.input(vec2(100.0, 300.0), false, -1.0);
        assert_eq!(game.card.scroll, 32.0, "off the panel");
        for _ in 0..20 {
            game.input(over, false, -1.0);
        }
        assert_eq!(game.card.scroll, 15.0 * 46.0 - 3.0 - list);
        // A row scrolled off the list takes no press.
        game.world.get_mut(PLAYER).unwrap().set(Money(999));
        let hidden = game.buttons()[0];
        assert!(hidden.bottom() < game.l.content.y);
        assert!(!game.press(hidden));
        // Without its rows the list goes back.
        game.world = wallet(1, 0, 0);
        game.input(ui::NO_INPUT.mouse, false, 0.0);
        assert_eq!(game.card.scroll, 0.0);
    }

    #[test]
    fn a_row_says_his_speed_before_his_pay() {
        use Modifier::{EarnMore, EarnTimes, WalkTimes};
        for (modifiers, says, is_pay) in [
            (vec![WalkTimes(1.1)], "×1.1 speed", false),
            (vec![EarnMore(5), EarnTimes(2.0)], "+5 € · ×2", true),
            (
                vec![EarnMore(50), WalkTimes(1.1), EarnTimes(2.0), WalkTimes(1.2)],
                "×1.1 · ×1.2 speed · +50 € · ×2",
                true,
            ),
        ] {
            let item = items::item("x", 0, modifiers);
            assert_eq!(super::effect(&item).as_deref(), Some(says));
            assert_eq!(pays(&item), is_pay, "{says}");
        }
    }

    #[test]
    fn a_cut_effect_never_cuts_a_number_but_the_first() {
        let cut = |max: f32| {
            let measure = |s: &str| s.chars().count() as f32;
            cut_effect("×1.2 speed · +1000 € · ×2", max, &measure)
        };
        assert_eq!(cut(25.0), "×1.2 speed · +1000 € · ×2");
        assert_eq!(cut(24.0), "×1.2 speed · +1000 € · …");
        assert_eq!(cut(23.0), "×1.2 speed · …");
        assert_eq!(cut(8.0), "×1.2 sp…");
    }

    #[test]
    fn a_cut_line_shows_whole_in_a_tooltip() {
        let mut game = Game::new(0, 0, 1);
        let text = game.l.content.point() + vec2(ROW_TEXT_X + 5.0, 11.0);
        let name = "Waterproof hiking boots with laces and a spare pair";
        let set = |game: &mut Game, name, modifiers| {
            *game.world.get_mut(EntityId(0)).unwrap() = items::item(name, 50, modifiers);
        };
        let modifiers = vec![Modifier::EarnMore(5), Modifier::EarnTimes(2.5)];
        set(&mut game, name, modifiers);
        let whole = format!("{name} · +5 € · ×2.5");
        assert_eq!(game.tip(text), Some(whole));
        set(&mut game, "Waterproofhikingboots", Vec::new());
        assert_eq!(game.tip(text), None);
        let owned = Owned([(EntityId(0), 1000)].into());
        game.world.get_mut(PLAYER).unwrap().set(owned);
        assert!(
            game.tip(text).is_some(),
            "the badge takes room from the name"
        );
        set(&mut game, "Cap", Vec::new());
        assert_eq!(super::effect(game.world.get(EntityId(0)).unwrap()), None);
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
    fn an_order_pays_more_with_the_cart() {
        let game = Game::new(50, 2, 3);
        let shop = Shop::new(&game.world, RATES, &game.walker, Pose::CALM);
        let now = shop.world.earnings_with(shop.rates, []);
        assert_eq!(shop.will_earn(), now + 10);
        let lacks = [0, 2].map(|i| shop.lacks(game.world.get(EntityId(i)).unwrap()));
        assert_eq!(lacks, [0, 100]);
    }

    #[test]
    fn a_purchase_grows_the_money_once() {
        let mut game = Game::new(100, 0, 1);
        assert_eq!(game.card.pulse(0.0), 1.0);
        let button = game.buttons()[0];
        assert!(game.press(button) && game.press(button));
        assert!((game.card.pulse(PULSE_S / 2.0) - 1.25).abs() < 0.001);
        assert!((game.card.pulse(PULSE_S) - 1.0).abs() < 0.001);
        assert!(!game.press(button), "he can't pay for a third");
    }
}
