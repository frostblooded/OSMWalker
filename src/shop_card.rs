//! The shop card under the bar's left end, open while the player wants it: the items he can buy, his
//! cart, and the button that sends him to the nearest shop. The game goes on behind it.

use macroquad::prelude::*;
use osm_walker::items::{Item, ItemId, Items, Modifier};
use osm_walker::save::Save;
use osm_walker::style::{self, hex};
use osm_walker::walker::{Trip, Walker};

use crate::label_draw::LabelFont;
use crate::ui::{
    self, ButtonKind, CONTROL_H, CONTROL_RADIUS, Column, Control, Icon, Input, Measure, PAD, Tip,
};

const WIDTH: f32 = 252.0;
const MAX_H: f32 = 300.0;
const ROW_H: f32 = 40.0;
const ROW_PITCH: f32 = 44.0;
const SCROLL_STEP: f32 = 32.0;
const ITEMS: usize = 0;
const CART: usize = 1;

/// Where the card's fixed parts go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    pub card: Rect,
    tabs: Rect,
    close: Rect,
    /// What the rows scroll in.
    list: Rect,
    divider: f32,
    footer: Rect,
}

/// The card 8 under the opened `bar`, down to 12 above the `attribution` at most.
pub fn layout(bar: Rect, attribution: Rect) -> Layout {
    let top = bar.bottom() + 8.0;
    let h = MAX_H.min(attribution.y - 12.0 - top);
    let card = Rect::new(bar.x, top, WIDTH, h);
    let (x, w) = (card.x + PAD, card.w - 2.0 * PAD);
    Layout {
        card,
        tabs: Rect::new(x, card.y + 12.0, 192.0, ui::SEGMENTED_H),
        close: Rect::new(x + 200.0, card.y + 14.0, CONTROL_H, CONTROL_H),
        list: Rect::new(x, card.y + 52.0, w, card.h - 108.0),
        divider: card.bottom() - 49.0,
        footer: Rect::new(x, card.bottom() - 40.0, w, CONTROL_H),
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

/// What the card shows, besides its own state.
pub struct Shop<'a> {
    pub save: &'a Save,
    pub items: &'a Items,
    pub trip: Trip,
    /// Whether an area open to him has a shop.
    pub has_shop: bool,
}

impl<'a> Shop<'a> {
    pub fn new(save: &'a Save, items: &'a Items, walker: &Walker) -> Self {
        Shop {
            save,
            items,
            trip: walker.trip(),
            has_shop: walker.open_shops().next().is_some(),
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
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Close,
    Add(ItemId),
    /// The cart's entry at this index.
    Remove(usize),
    Queue,
    Cancel,
}

/// One frame of the card.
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
    open: bool,
    /// `ITEMS` or `CART`.
    tab: usize,
    scroll: f32,
}

impl ShopCard {
    pub fn open_on_items() -> Self {
        ShopCard {
            open: true,
            tab: ITEMS,
            scroll: 0.0,
        }
    }

    pub fn open_on_cart() -> Self {
        ShopCard {
            tab: CART,
            ..ShopCard::open_on_items()
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The Shop button: opens the card on the Items tab, or closes it.
    pub fn toggle(&mut self) {
        *self = if self.open {
            ShopCard::default()
        } else {
            ShopCard::open_on_items()
        };
    }

    /// Esc closes the card before the Esc menu gets it; false when it was not open.
    pub fn take_esc(&mut self) -> bool {
        std::mem::take(&mut self.open)
    }

    /// Never both the card and an open `debug` window over it: the one that did not just open
    /// closes. True when that is the debug window.
    #[cfg(debug_assertions)]
    pub fn yields(&mut self, card: Rect, debug: Option<Rect>, just_opened: bool) -> bool {
        let clash = self.open && debug.is_some_and(|debug| debug.overlaps(&card));
        self.open &= !clash || just_opened;
        clash && just_opened
    }

    /// Takes this frame's press and wheel; true when it changed his save or his trip.
    pub fn input(
        &mut self,
        l: &Layout,
        (save, items, walker): (&mut Save, &Items, &mut Walker),
        input: Input,
        wheel: f32,
        measure: Measure,
    ) -> bool {
        if !self.open {
            return false;
        }
        if wheel != 0.0 && l.card.contains(input.mouse) {
            self.scroll -= wheel.signum() * SCROLL_STEP;
        }
        let shop = Shop::new(save, items, walker);
        match self.show(l, &shop, input, None, measure).action {
            None => return false,
            Some(Action::Close) => {
                self.open = false;
                return false;
            }
            Some(Action::Add(item)) => return save.add_to_cart(items, item),
            Some(Action::Remove(index)) => save.remove_from_cart(index, walker),
            Some(Action::Queue) => walker.queue_trip(),
            Some(Action::Cancel) => walker.cancel_trip(),
        }
        true
    }

    /// Draws the open card; returns the tooltip under the mouse.
    pub fn draw(&mut self, l: &Layout, shop: &Shop, font: &LabelFont, mouse: Vec2) -> Option<Tip> {
        if !self.open {
            return None;
        }
        let input = Input {
            mouse,
            pressed: false,
        };
        self.show(l, shop, input, Some(font), &font.measurer()).tip
    }

    /// Lays the card out and takes `input`; with a font it also draws it.
    fn show(
        &mut self,
        l: &Layout,
        shop: &Shop,
        input: Input,
        font: Option<&LabelFont>,
        measure: Measure,
    ) -> Shown {
        let mut action = None;
        let mut column = Column::new(l.tabs, l.card, input, font, measure);
        if font.is_some() {
            ui::card(l.card);
        }
        let cart = match shop.save.cart.len() {
            0 => "Cart".to_string(),
            n => format!("Cart · {n}"),
        };
        if column.segmented(&["Items", &cart], &mut self.tab) {
            self.scroll = 0.0;
        }
        if column.icon_button(l.close, Icon::Close, "Close") {
            action = Some(Action::Close);
        }

        let sold = shop.items.iter().filter(|(_, item)| item.sold);
        let rows = if self.tab == ITEMS {
            sold.clone().count()
        } else {
            shop.save.cart.len()
        };
        let full = rows as f32 * ROW_PITCH - (ROW_PITCH - ROW_H);
        self.scroll = self.scroll.clamp(0.0, (full - l.list.h).max(0.0));
        let scrolls = full > l.list.h;
        let w = l.list.w - if scrolls { 4.0 } else { 0.0 };
        let row = |i: usize| {
            let y = l.list.y - self.scroll + i as f32 * ROW_PITCH;
            Rect::new(l.list.x, y, w, ROW_H)
        };
        let clip = Rect::new(
            l.list.x - 2.0,
            l.list.y - 2.0,
            l.list.w + 2.0,
            l.list.h + 2.0,
        );
        column.clip = clip;
        if font.is_some() {
            ui::scissor(Some(clip));
        }
        if rows == 0 {
            let empty = if self.tab == ITEMS {
                "Nothing for sale"
            } else {
                "Your cart is empty"
            };
            let look = ui::body(style::TEXT_SUBTLE);
            column.text(empty, l.list.x, l.list.y + 11.0, look);
        } else if self.tab == ITEMS {
            let price_w = |(_, item): (_, &Item)| column.width(&price(item.price));
            let price_w = sold.clone().map(price_w).fold(0.0, f32::max).ceil() + 40.0;
            for (i, (&id, item)) in sold.enumerate() {
                let r = row(i);
                let owned = shop.save.owned.get(&id).copied().unwrap_or(0);
                item_text(&mut column, r, w - price_w - 8.0, Some(item), owned);
                let r = Rect::new(r.right() - price_w, r.y + 6.0, price_w, CONTROL_H);
                if price_button(&mut column, r, item.price, shop.save.money) {
                    action = Some(Action::Add(id));
                }
            }
        } else {
            for (i, entry) in shop.save.cart.iter().enumerate() {
                let r = row(i);
                let paid = price(entry.paid);
                let text_w = w - 32.0 - column.width(&paid) - 8.0;
                item_text(&mut column, r, text_w, shop.items.get(&entry.item), 0);
                let look = ui::body(style::TEXT_MUTED);
                column.text_right(&paid, r.right() - 32.0, r.y + 20.0, look);
                let r = Rect::new(r.right() - CONTROL_H, r.y + 6.0, CONTROL_H, CONTROL_H);
                if column.icon_button(r, Icon::Close, &format!("Remove, get {paid} back")) {
                    action = Some(Action::Remove(i));
                }
            }
        }
        column.clip = l.card;
        if font.is_some() {
            ui::scissor(None);
            if scrolls {
                let (x, room) = (l.list.right() + 4.0, l.list.h);
                let y = l.list.y + room * self.scroll / full;
                let thumb = Rect::new(x, y, 4.0, room * room / full);
                ui::rounded_rect(thumb, 2.0, hex(style::SWITCH_OFF));
            }
            ui::divider(l.list.x, l.divider, l.list.w);
        }
        Shown {
            action: footer(&mut column, l.footer, shop.footer()).or(action),
            tip: column.tooltip,
            controls: column.controls,
        }
    }
}

fn price(euros: u64) -> String {
    format!("{euros} €")
}

fn effect(item: &Item) -> String {
    let modifiers = item.modifiers.iter().map(|modifier| match modifier {
        Modifier::EarnMore(euros) => format!("+{euros} €"),
        Modifier::EarnTimes(by) => format!("×{by}"),
    });
    match modifiers.collect::<Vec<_>>().join(" · ") {
        none if none.is_empty() => "No effect".to_string(),
        some => format!("{some} per goal"),
    }
}

/// An item's name and what it does, and how many he owns, cut to `w`; a hovered cut line shows
/// whole in a tooltip. The item is `None` when the item file could not be read.
fn item_text(column: &mut Column, r: Rect, w: f32, item: Option<&Item>, owned: u64) {
    let name = item.map_or("Unknown item", |item| &item.name);
    let mut effect = item.map(effect).unwrap_or_default();
    if owned > 0 {
        effect += &format!(" · {owned} owned");
    }
    for (line, centre_y, look) in [
        (name, 11.0, ui::body(style::TEXT)),
        (&effect, 29.0, ui::caption(style::TEXT_SUBTLE)),
    ] {
        let cut = ui::ellipsize(line, w, &|s| (column.measure)(s, look.0, look.1));
        column.text(&cut, r.x, r.y + centre_y, look);
        let line_r = Rect::new(r.x, r.y + centre_y - 9.0, w, 18.0);
        if cut != line && column.hovered(line_r) {
            column.tooltip = Some(Tip::under(line_r, line));
        }
    }
}

/// Adds one to the cart when pressed; with less than `euros` in his `money` it is faded and says
/// how much he lacks.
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
    if column.font.is_some() {
        let (strength, ink) = match lacks {
            0 => (1.0, style::TEXT),
            _ => (0.4, style::TEXT_SUBTLE),
        };
        let faded = |rgb| ui::lerp(hex(style::SURFACE), hex(rgb), strength);
        let fill = if hovered && lacks == 0 {
            style::TRACK
        } else {
            style::SURFACE
        };
        let border = faded(style::CONTROL_BORDER);
        ui::bordered_in(r, CONTROL_RADIUS, hex(fill), border);
        let cy = r.center().y;
        ui::icon(Icon::Cart, vec2(r.x + 17.0, cy), faded(style::TEXT_MUTED));
        column.text_right(&price(euros), r.right() - 10.0, cy, ui::body(ink));
    }
    lacks == 0 && column.pressed(r)
}

/// The trip's state and its button, the same on both tabs.
fn footer(column: &mut Column, r: Rect, state: Footer) -> Option<Action> {
    const GO: &str = "Go to shop after this goal";
    let status = |column: &Column, s: &str, rgb| {
        column.text(s, r.x, r.center().y, ui::body(rgb));
    };
    match state {
        Footer::Going => status(column, "On the way to the shop", style::TEXT),
        Footer::Queued => {
            status(column, "Shop is next", style::TEXT);
            let w = ui::button_width(ui::CANCEL_LABEL, ButtonKind::Secondary, column.measure);
            let cancel = Rect::new(r.right() - w, r.y, w, r.h);
            if column.button(cancel, ui::CANCEL_LABEL, ButtonKind::Secondary) {
                return Some(Action::Cancel);
            }
        }
        Footer::NoShop => status(column, "No shop in the open areas yet", style::TEXT_SUBTLE),
        Footer::EmptyCart => {
            column.button(r, GO, ButtonKind::Disabled);
            if column.hovered(r) {
                column.tooltip = Some(Tip::under(r, "Add items first"));
            }
        }
        Footer::Ready => {
            if column.button(r, GO, ButtonKind::Primary) {
                return Some(Action::Queue);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{corners, tests::noto_measure};
    use osm_walker::save::CartEntry;
    use osm_walker::shops::{self, ShopId, Shops};

    const FOOTERS: [Footer; 5] = [
        Footer::Going,
        Footer::Queued,
        Footer::NoShop,
        Footer::EmptyCart,
        Footer::Ready,
    ];
    const SCREENS: [Vec2; 2] = [vec2(800.0, 600.0), vec2(480.0, 360.0)];

    fn at(screen: Vec2) -> (Rect, Layout) {
        let c = corners(screen, &noto_measure, Some("60 fps · z15.00"));
        let bar = crate::game_panel::bar_rect(screen, Some(c.debug));
        (bar, layout(bar, c.attribution))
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

    /// A card with its player, at 800x600.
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
            let shop = shops::Shop {
                position: Some((42.69, 23.32)),
            };
            walker.set_shops(&Shops::from([(ShopId(0), shop)]), Trip::None);
            Game {
                card: ShopCard::open_on_items(),
                save: wallet(money, cart),
                items: goods(goods_n),
                walker,
                l: at(SCREENS[0]).1,
            }
        }

        fn input(&mut self, mouse: Vec2, pressed: bool, wheel: f32) -> bool {
            let his = (&mut self.save, &self.items, &mut self.walker);
            let input = Input { mouse, pressed };
            self.card.input(&self.l, his, input, wheel, &noto_measure)
        }

        fn press(&mut self, r: Rect) -> bool {
            self.input(r.center(), true, 0.0)
        }

        fn tip(&mut self, mouse: Vec2) -> Option<String> {
            let shop = Shop::new(&self.save, &self.items, &self.walker);
            let input = Input {
                mouse,
                pressed: false,
            };
            let shown = self.card.show(&self.l, &shop, input, None, &noto_measure);
            shown.tip.map(|tip| tip.label)
        }

        /// The button in row `i`: a price, or the cart's X.
        fn row_button(&mut self, i: usize) -> Rect {
            let shop = Shop::new(&self.save, &self.items, &self.walker);
            let shown = self
                .card
                .show(&self.l, &shop, ui::NO_INPUT, None, &noto_measure);
            shown.controls[2 + i].0
        }

        fn footer(&self) -> Footer {
            Shop::new(&self.save, &self.items, &self.walker).footer()
        }

        fn tab(&mut self, i: usize) {
            let cell = ui::segment_rects(self.l.tabs, 2)[i];
            assert!(!self.press(cell), "a tab changes no save");
        }
    }

    #[test]
    fn layout_is_pinned() {
        let (_, l) = at(SCREENS[0]);
        let want = Layout {
            card: Rect::new(120.0, 92.0, 252.0, 300.0),
            tabs: Rect::new(132.0, 104.0, 192.0, 32.0),
            close: Rect::new(332.0, 106.0, 28.0, 28.0),
            list: Rect::new(132.0, 144.0, 228.0, 192.0),
            divider: 343.0,
            footer: Rect::new(132.0, 352.0, 228.0, 28.0),
        };
        assert_eq!(l, want);
        let (_, l) = at(SCREENS[1]);
        assert_eq!(l.card, Rect::new(12.0, 92.0, 252.0, 238.0));
        assert_eq!((l.list.h, l.footer.h), (130.0, 28.0));
    }

    #[test]
    fn nothing_overlaps_in_any_tab_footer_or_window() {
        let items = goods(9);
        for screen in SCREENS {
            let (bar, l) = at(screen);
            let window = Rect::new(0.0, 0.0, screen.x, screen.y);
            let inside = |a: Rect, b: Rect| {
                a.x >= b.x && a.y >= b.y && a.right() <= b.right() && a.bottom() <= b.bottom()
            };
            assert!(inside(l.card, window) && !l.card.overlaps(&bar));
            for state in FOOTERS {
                for open in [ShopCard::open_on_items(), ShopCard::open_on_cart()] {
                    let mut card = open;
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
                    };
                    assert_eq!(shop.footer(), state);
                    let shown = card.show(&l, &shop, ui::NO_INPUT, None, &noto_measure);
                    let case = format!("{screen}, {state:?}, tab {}", card.tab);
                    let mut seen: Vec<Rect> = Vec::new();
                    for (i, (r, _)) in shown.controls.into_iter().enumerate() {
                        // After the tabs and the X, all but the footer is cut to the list.
                        let row = i >= 2 && r.y != l.footer.y;
                        let r = if row { r.intersect(l.list) } else { Some(r) };
                        let Some(r) = r else { continue };
                        assert!(r.x >= l.card.x && r.right() <= l.card.right(), "{case}");
                        for other in &seen {
                            assert!(!ui::inset(r, -3.9).overlaps(other), "{case}: {r:?}");
                        }
                        seen.push(r);
                    }
                    assert!(inside(seen[0], l.card) && inside(seen[1], l.card), "{case}");
                    assert!(
                        l.divider > l.list.bottom() && l.divider + 1.0 < l.footer.y,
                        "{case}"
                    );
                    assert!(inside(l.footer, l.card), "{case}");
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
                };
                let mut card = ShopCard {
                    open: true,
                    tab,
                    scroll: 0.0,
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
    fn it_opens_on_items_and_closes_by_button_x_and_esc() {
        let mut game = Game::new(0, 1, 9);
        game.card = ShopCard::default();
        assert!(!game.card.take_esc(), "the Esc menu gets this one");
        game.card.toggle();
        assert_eq!(game.card, ShopCard::open_on_items());
        game.input(game.l.list.center(), false, -1.0);
        game.tab(CART);
        assert_eq!(
            game.card,
            ShopCard::open_on_cart(),
            "each tab opens at the top"
        );
        game.card.toggle();
        assert!(!game.card.is_open());
        game.card.toggle();
        assert_eq!(game.card, ShopCard::open_on_items());

        assert!(!game.press(game.l.close));
        assert!(!game.card.is_open());
        game.card.toggle();
        assert!(game.card.take_esc() && !game.card.is_open());
        assert!(!game.card.take_esc(), "the next Esc is the menu's");
        // Closed: nothing to press.
        game.save.money = 999;
        assert!(!game.press(game.l.footer));
        assert_eq!(game.walker.trip(), Trip::None);
    }

    #[test]
    fn a_press_buys_only_what_he_can_pay() {
        let mut game = Game::new(120, 0, 3);
        let prices = [0, 1, 2].map(|i| game.row_button(i));
        assert_eq!(game.tip(prices[0].center()).as_deref(), Some("Add to cart"));
        let lacks = game.tip(prices[2].center());
        assert_eq!(lacks.as_deref(), Some("30 € more needed"));
        assert!(!game.press(prices[2]));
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
            let cancel = Rect::new(footer.right() - 20.0, footer.y, 10.0, footer.h);
            assert!(game.press(cancel));
            assert_eq!(game.walker.trip(), Trip::None);

            game.walker.set_shops(&Shops::new(), Trip::None);
            assert_eq!(game.footer(), Footer::NoShop);
            assert!(!game.press(footer));
        }
    }

    #[test]
    fn the_wheel_scrolls_the_rows_that_do_not_fit() {
        let mut game = Game::new(0, 6, 9);
        let over = game.l.list.center();
        game.input(over, false, -1.0);
        assert_eq!(game.card.scroll, 32.0);
        game.input(vec2(700.0, 500.0), false, -1.0);
        assert_eq!(game.card.scroll, 32.0, "off the card");
        for _ in 0..20 {
            game.input(over, false, -1.0);
        }
        assert_eq!(game.card.scroll, 9.0 * 44.0 - 4.0 - 192.0);
        // A row scrolled under the tabs takes no press.
        game.save.money = 999;
        let hidden = game.row_button(0);
        assert!(hidden.bottom() < game.l.list.y);
        assert!(!game.press(hidden));

        game.tab(CART);
        assert_eq!(game.card.scroll, 0.0);
        for _ in 0..20 {
            game.input(over, false, -1.0);
        }
        let end = game.card.scroll;
        assert_eq!(end, 6.0 * 44.0 - 4.0 - 192.0);
        let last = game.row_button(5);
        assert!(game.press(last));
        game.input(ui::NO_INPUT.mouse, false, 0.0);
        assert_eq!(game.card.scroll, end - 44.0, "a removal clamps it");
    }

    #[test]
    fn a_cut_line_shows_whole_in_a_tooltip() {
        let mut game = Game::new(0, 0, 1);
        let item = game.items.get_mut(&ItemId(0)).unwrap();
        item.name = "Waterproof hiking boots with laces".to_string();
        item.modifiers = vec![Modifier::EarnMore(50), Modifier::EarnTimes(2.5)];
        game.save.owned.insert(ItemId(0), 12);
        let (x, y) = (game.l.list.x + 20.0, game.l.list.y);
        let name = game.tip(vec2(x, y + 11.0));
        assert_eq!(name.as_deref(), Some("Waterproof hiking boots with laces"));
        let effect = game.tip(vec2(x, y + 29.0));
        assert_eq!(effect.as_deref(), Some("+50 € · ×2.5 per goal · 12 owned"));
        let item = game.items.get_mut(&ItemId(0)).unwrap();
        (item.name, item.modifiers) = ("Cap".to_string(), Vec::new());
        assert_eq!(super::effect(item), "No effect");
        assert_eq!(game.tip(vec2(x, y + 11.0)), None);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn the_card_and_the_debug_window_never_overlap() {
        let (l, clear) = (at(SCREENS[1]).1, Rect::new(600.0, 92.0, 200.0, 200.0));
        let over = Some(Rect::new(168.0, 92.0, 300.0, 200.0));
        let step = |debug, just_opened| {
            let mut card = ShopCard::open_on_items();
            let debug_closes = card.yields(l.card, debug, just_opened);
            (card.is_open(), debug_closes)
        };
        assert_eq!(step(over, true), (true, true), "the card just opened");
        assert_eq!(
            step(over, false),
            (false, false),
            "the window did, or a resize"
        );
        assert_eq!(step(Some(clear), true), (true, false));
        assert_eq!(step(None, false), (true, false));
        // Closed, by the same press: the window stays.
        assert!(!ShopCard::default().yields(l.card, over, true));
    }
}
