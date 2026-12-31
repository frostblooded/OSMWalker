//! The side panel docked right with its two pages, the shop and the orders, and the tabs at its left
//! that open them: where they go, how far the panel is out, and their frame. What the pages show is
//! in `shop_card` and `order_card`.

use macroquad::prelude::*;
use osm_walker::style::{self, hex, rgba};

use crate::art::{self, Picture};
use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, Icon, Input, Look, Tip, ease_out, inset, lower};

/// A window at least this wide has the panel at its full height, a smaller one a card.
const WIDE_W: f32 = 768.0;
const WIDE: f32 = 276.0;
const LOW: f32 = 248.0;
const LOW_TOP: f32 = 92.0;
const LOW_BOTTOM: f32 = 24.0;
const TAB: f32 = 44.0;
/// In the order of `Page::ALL`.
const TAB_TOPS: [f32; 2] = [104.0, 160.0];
const TAB_RADIUS: f32 = 10.0;
/// The closed tab reaches this far under the panel or past the window, which hides its right corners.
const TAB_HIDDEN: f32 = 10.0;
const OPEN_S: f64 = 0.2;
const CLOSE_S: f64 = 0.15;
/// How far out the panel is when its tab joins it.
const JOINED: f32 = 0.02;
const HEADER_Y: f32 = 28.0;
const SCALLOPS: usize = 11;
/// How far the mouse moves until a page that came by itself takes a press.
const GUARD: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Shop,
    Orders,
}

impl Page {
    const ALL: [Page; 2] = [Page::Shop, Page::Orders];

    fn title(self) -> &'static str {
        match self {
            Page::Shop => "Shop",
            Page::Orders => "Orders",
        }
    }

    /// The awning's colour and its lower edge.
    fn awning(self) -> (u32, u32) {
        match self {
            Page::Shop => (style::ACCENT, style::ACCENT_EDGE),
            Page::Orders => (style::FOOD, style::FOOD_EDGE),
        }
    }

    /// Its picture, on the tab and in the title.
    fn draw_icon(self, c: Vec2) {
        let (picture, half) = match self {
            Page::Shop => (Picture::ShopTab, 14.0),
            Page::Orders => (Picture::RestaurantMini, 11.0),
        };
        let r = Rect::new(c.x - half, c.y - half, 2.0 * half, 2.0 * half);
        art::draw_picture(picture, r);
    }
}

/// Where the panel's place is when it is fully out.
fn place(screen: Vec2) -> Rect {
    if is_wide(screen) {
        Rect::new(screen.x - WIDE, 0.0, WIDE, screen.y)
    } else {
        let h = (screen.y - LOW_TOP - LOW_BOTTOM).max(0.0);
        Rect::new(screen.x - LOW, LOW_TOP, LOW, h)
    }
}

pub fn is_wide(screen: Vec2) -> bool {
    screen.x >= WIDE_W
}

/// Left of this the open panel never reaches; the whole window when it covers only its lower part.
pub fn free_width(screen: Vec2) -> f32 {
    if is_wide(screen) {
        place(screen).x
    } else {
        screen.x
    }
}

/// Where everything is in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// How far out the panel is, 0 to 1.
    pub p: f32,
    pub wide: bool,
    pub panel: Rect,
    /// In the order of `Page::ALL`.
    pub tabs: [Rect; 2],
    close: Rect,
}

pub fn layout(screen: Vec2, p: f32) -> Layout {
    let (place, wide) = (place(screen), is_wide(screen));
    let cover = screen.x - place.x;
    let panel = Rect {
        x: (place.x + cover * (1.0 - p)).round(),
        ..place
    };
    let close = if wide {
        vec2(panel.w - 40.0, HEADER_Y + 3.0)
    } else {
        vec2(208.0, 11.0)
    };
    let close = panel.point() + close;
    Layout {
        p,
        wide,
        panel,
        tabs: TAB_TOPS.map(|y| Rect::new(panel.x - TAB, y, TAB, TAB)),
        close: Rect::new(close.x, close.y, ui::CONTROL_H, ui::CONTROL_H),
    }
}

impl Layout {
    /// How far left the middle of the map's free part is of the window's middle.
    pub fn shift(&self, screen: Vec2) -> f32 {
        (screen.x - place(screen).x) * self.p / 2.0
    }

    /// What the map ignores the mouse over: the panel and the tabs with their badges.
    pub fn covered(&self) -> impl Iterator<Item = Rect> {
        let panel = (self.p > 0.0).then_some(self.panel);
        let with_badge = |r: Rect| Rect::new(r.x - 7.0, r.y - 7.0, r.w + 7.0, r.h + 7.0);
        panel.into_iter().chain(self.tabs.map(with_badge))
    }
}

/// How the tab looks. Joined to the open panel it never moves.
#[derive(Clone, Copy, Debug, PartialEq)]
struct TabLook {
    fill: u32,
    /// How much further left it starts, its icon and badge with it.
    wider: f32,
    lower: f32,
    /// The height of its lower edge.
    edge: f32,
}

fn tab_look(joined: bool, hovered: bool, held: bool) -> TabLook {
    let held = held && hovered;
    let fill = if hovered {
        style::TRACK
    } else {
        style::SURFACE
    };
    let (wider, lower, edge) = match (joined, hovered, held) {
        (true, ..) => (0.0, 0.0, 0.0),
        (_, _, true) => (0.0, 2.0, 1.0),
        (_, true, _) => (4.0, 0.0, 3.0),
        _ => (0.0, 0.0, 3.0),
    };
    TabLook {
        fill,
        wider,
        lower,
        edge,
    }
}

/// How it slides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SidePanel {
    open: bool,
    /// How far out it was when it last began to open or close, and when that was.
    from: f32,
    since: f64,
    page: Page,
    /// While he picks an order: whether it was open before, and on which page.
    before: Option<(bool, Page)>,
    /// Where the mouse was when the page changed by itself, until it moves.
    guard: Option<Vec2>,
}

impl SidePanel {
    /// Open and never moving, `p` out, for screenshots.
    pub fn held_at(p: f32, page: Page) -> Self {
        SidePanel {
            open: p > 0.0,
            from: p,
            since: f64::INFINITY,
            page,
            ..SidePanel::default()
        }
    }

    /// How far out it is, 0 to 1.
    pub fn p(&self, now: f64) -> f32 {
        let (target, takes) = if self.open {
            (1.0, OPEN_S)
        } else {
            (0.0, CLOSE_S)
        };
        let share = ease_out(((now - self.since) / takes) as f32);
        self.from + (target - self.from) * share
    }

    /// The page that shows, if any of the panel is out.
    pub fn page(&self, now: f64) -> Option<Page> {
        (self.p(now) > 0.0).then_some(self.page)
    }

    /// Orders have come: it shows them, sliding out only if it `may_open`.
    pub fn show_orders(&mut self, may_open: bool, mouse: Vec2, now: f64) {
        self.before = Some((self.open, self.page));
        if self.open || may_open {
            self.page = Page::Orders;
            self.guard = Some(mouse);
            self.slide(true, now);
        }
    }

    /// An order is taken: it goes back to what it was before they came, unless he left them.
    pub fn orders_over(&mut self, mouse: Vec2, now: f64) {
        let Some((open, page)) = self.before.take() else {
            return;
        };
        if self.open && self.page == Page::Orders {
            if open {
                self.page = page;
            }
            self.guard = Some(mouse);
            self.slide(open, now);
        }
    }

    /// The page came by itself and the mouse hasn't moved since: a press may be meant for what was
    /// there before.
    pub fn is_guarded(&mut self, mouse: Vec2) -> bool {
        self.guard = self.guard.filter(|at| at.distance(mouse) <= GUARD);
        self.guard.is_some()
    }

    fn slide(&mut self, open: bool, now: f64) {
        if self.open != open {
            (self.from, self.since, self.open) = (self.p(now), now, open);
        }
    }

    /// Esc closes the panel before the Esc menu gets it; false when it was not open.
    pub fn take_esc(&mut self, now: f64) -> bool {
        let was_open = self.open;
        self.slide(false, now);
        was_open
    }

    /// In a small window never both the panel and the debug window: the one that did not just open
    /// closes. True when that is the debug window.
    #[cfg(debug_assertions)]
    pub fn yields(&mut self, l: &Layout, debug_open: bool, just_opened: bool, now: f64) -> bool {
        let clash = self.open && debug_open && !l.wide;
        if clash && !just_opened {
            self.slide(false, now);
        }
        clash && just_opened
    }

    /// Takes this frame's press on a tab or the close button; true when it opened a page.
    pub fn input(&mut self, l: &Layout, input: Input, now: f64) -> bool {
        if !input.pressed {
            return false;
        }
        if l.p > 0.0 && l.close.contains(input.mouse) {
            self.slide(false, now);
            return false;
        }
        let mut tabs = Page::ALL.into_iter().zip(l.tabs);
        let Some((page, _)) = tabs.find(|(_, tab)| tab.contains(input.mouse)) else {
            return false;
        };
        self.slide(!self.open || self.page != page, now);
        if self.open {
            self.page = page;
        }
        self.open
    }

    /// Draws the panel's frame and the tabs, each with a badge that counts and the tooltip it has
    /// while its page is closed; returns the tooltip under the mouse. The page is drawn over it.
    pub fn draw(
        &self,
        l: &Layout,
        tabs: [(usize, &str); 2],
        font: &LabelFont,
        mouse: Vec2,
        held: bool,
    ) -> Option<Tip> {
        let is_joined = |page| l.p > JOINED && page == self.page;
        let looks = Page::ALL.map(|page| {
            let tab = l.tabs[page as usize];
            let look = tab_look(is_joined(page), tab.contains(mouse), held);
            let (x, w) = (tab.x - look.wider, tab.w + look.wider);
            (page, look, Rect::new(x, tab.y + look.lower, w, tab.h))
        });
        for (_, look, r) in looks.into_iter().filter(|(page, ..)| !is_joined(*page)) {
            draw_closed_tab(r, look);
        }
        let close_hovered = l.p > 0.0 && l.close.contains(mouse);
        if l.p > 0.0 {
            self.draw_frame(l, font, close_hovered);
        }
        let mut tip = close_hovered.then(|| Tip::under(l.close, "Close"));
        for ((page, look, r), (count, label)) in looks.into_iter().zip(tabs) {
            if is_joined(page) {
                draw_joined_tab(r, look, l.panel.x);
            } else if l.tabs[page as usize].contains(mouse) {
                tip = Some(Tip::left_of(r, label));
            }
            page.draw_icon(r.point() + vec2(22.0, 22.0));
            if let Some((text, w)) = ui::badge(count, &font.measurer()) {
                let badge = Rect::new(r.x - 7.0, r.y - 7.0, w, ui::BADGE_H);
                ui::draw_badge(font, badge, &text, style::TEXT);
            }
        }
        tip
    }

    fn draw_frame(&self, l: &Layout, font: &LabelFont, close_hovered: bool) {
        let r = l.panel;
        if l.wide {
            for (left, w, color) in [
                (7.0, 2.0, rgba(style::SHADOW, 0.04)),
                (5.0, 2.0, rgba(style::SHADOW, 0.06)),
                (3.0, 3.0, hex(style::EDGE)),
            ] {
                draw_rectangle(r.x - left, r.y, w, r.h, color);
            }
            draw_rectangle(r.x, r.y, r.w, r.h, hex(style::SURFACE));
            draw_awning(r, self.page.awning());
            self.draw_title(font, r.x, r.y + HEADER_Y);
        } else {
            // Its right corners fall past the window's edge.
            ui::card(Rect::new(r.x, r.y, r.w + ui::CARD_RADIUS, r.h));
            // The orders have their countdown there.
            if self.page == Page::Shop {
                self.draw_title(font, r.x, r.y + 8.0);
            }
        }
        ui::icon_button(l.close, Icon::Close, false, close_hovered);
    }

    fn draw_title(&self, font: &LabelFont, x: f32, y: f32) {
        self.page.draw_icon(vec2(x + 24.0, y + 16.0));
        let look = Look(ui::TITLE, Weight::Bold, hex(style::TEXT));
        ui::text_on(font, self.page.title(), x + 42.0, y + 23.0, look);
    }
}

/// The scallops along the top of the wide panel.
fn draw_awning(panel: Rect, (color, edge): (u32, u32)) {
    let w = panel.w / SCALLOPS as f32;
    let scallops = |down: f32, color: u32, white: u32| {
        for i in 0..SCALLOPS {
            let color = hex(if i % 2 == 0 { color } else { white });
            let x = panel.x + w * i as f32;
            let y = panel.y + 12.0;
            draw_rectangle(x, panel.y, w, 12.0 + down, color);
            draw_ellipse(x + w / 2.0, y + down, w / 2.0, 9.0, 0.0, color);
        }
    };
    scallops(ui::EDGE_H, edge, style::EDGE);
    scallops(0.0, color, style::SURFACE);
}

fn draw_tab_shadow(r: Rect, layers: &[(f32, Vec2, f32)]) {
    for &(grown, by, alpha) in layers {
        let layer = inset(r, -grown).offset(by);
        ui::rounded_rect(layer, TAB_RADIUS + grown, rgba(style::SHADOW, alpha));
    }
}

fn draw_closed_tab(r: Rect, look: TabLook) {
    let r = Rect::new(r.x, r.y, r.w + TAB_HIDDEN, r.h);
    draw_tab_shadow(
        r,
        &[(2.0, vec2(-1.0, 6.0), 0.06), (1.0, vec2(-1.0, 5.0), 0.1)],
    );
    ui::rounded_rect(lower(r, look.edge), TAB_RADIUS, hex(style::TEXT_SUBTLE));
    ui::bordered(r, TAB_RADIUS, hex(look.fill), style::TEXT_SUBTLE);
}

/// The open panel's tab, one shape with the panel whose left side is at `panel_x`.
fn draw_joined_tab(r: Rect, look: TabLook, panel_x: f32) {
    let r = Rect::new(r.x, r.y, r.w + 2.0 * TAB_HIDDEN, r.h);
    let left_of = |x: f32| ui::scissor(Some(Rect::new(0.0, 0.0, x, screen_height())));
    left_of(panel_x);
    draw_tab_shadow(r, &[(1.0, vec2(-5.0, 4.0), 0.06)]);
    for by in [vec2(-3.0, 0.0), vec2(-3.0, 3.0), vec2(0.0, 3.0)] {
        ui::rounded_rect(r.offset(by), TAB_RADIUS, hex(style::EDGE));
    }
    // Over the panel's edge line.
    left_of(panel_x + 2.0);
    ui::rounded_rect(r, TAB_RADIUS, hex(look.fill));
    ui::scissor(None);
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREENS: [Vec2; 4] = [
        vec2(800.0, 600.0),
        vec2(480.0, 360.0),
        vec2(1280.0, 800.0),
        vec2(767.0, 600.0),
    ];

    fn press(at: Rect) -> Input {
        Input {
            mouse: at.center(),
            pressed: true,
        }
    }

    #[test]
    fn layouts_are_pinned() {
        let wide = layout(SCREENS[0], 1.0);
        assert_eq!(wide.panel, Rect::new(524.0, 0.0, 276.0, 600.0));
        assert_eq!(
            wide.tabs,
            [104.0, 160.0].map(|y| Rect::new(480.0, y, 44.0, 44.0))
        );
        assert_eq!(wide.close, Rect::new(760.0, 31.0, 28.0, 28.0));
        assert_eq!(wide.shift(SCREENS[0]), 138.0);
        let low = layout(SCREENS[1], 1.0);
        assert_eq!(low.panel, Rect::new(232.0, 92.0, 248.0, 244.0));
        assert_eq!(
            low.tabs,
            [104.0, 160.0].map(|y| Rect::new(188.0, y, 44.0, 44.0))
        );
        assert_eq!(low.close, Rect::new(440.0, 103.0, 28.0, 28.0));
        assert_eq!(low.shift(SCREENS[1]), 124.0);
    }

    #[test]
    fn closed_only_the_tabs_show_at_the_windows_edge() {
        for screen in SCREENS {
            let l = layout(screen, 0.0);
            assert_eq!(l.panel.x, screen.x);
            assert_eq!(l.tabs.map(|tab| tab.right()), [screen.x; 2]);
            assert_eq!(l.shift(screen), 0.0);
            assert_eq!(l.covered().count(), 2);
        }
    }

    #[test]
    fn no_state_of_a_tab_is_blue() {
        for joined in [false, true] {
            for hovered in [false, true] {
                for held in [false, true] {
                    let look = tab_look(joined, hovered, held);
                    assert!([style::SURFACE, style::TRACK].contains(&look.fill));
                    // Its lowest line stays, so the tab never jumps under the mouse.
                    if !joined {
                        assert_eq!(look.lower + look.edge, 3.0);
                    }
                }
            }
        }
    }

    #[test]
    fn a_press_opens_and_closes_it_and_a_press_mid_slide_does_not_jump() {
        let screen = SCREENS[0];
        let mut panel = SidePanel::default();
        let at = |panel: &SidePanel, now| layout(screen, panel.p(now));
        assert_eq!(panel.p(5.0), 0.0);
        let l = at(&panel, 5.0);
        assert!(panel.input(&l, press(l.tabs[0]), 5.0));
        assert_eq!((panel.p(5.0), panel.p(5.0 + OPEN_S)), (0.0, 1.0));

        let now = 5.05;
        let before = panel.p(now);
        assert!(before > 0.0 && before < 1.0);
        let l = at(&panel, now);
        assert!(!panel.input(&l, press(l.tabs[0]), now));
        assert_eq!(panel.p(now), before);
        assert_eq!(panel.p(now + CLOSE_S), 0.0);

        let l = at(&panel, 9.0);
        assert!(panel.input(&l, press(l.tabs[0]), 9.0));
        let l = at(&panel, 10.0);
        assert!(!panel.input(&l, press(l.close), 10.0));
        assert_eq!(panel.p(11.0), 0.0);
        // Closed, the close button is not there.
        let l = at(&panel, 11.0);
        assert!(!panel.input(&l, press(l.close), 11.0) && !panel.open);
    }

    #[test]
    fn esc_closes_only_an_open_panel() {
        let mut panel = SidePanel::held_at(1.0, Page::Shop);
        assert_eq!(panel.p(3.0), 1.0);
        assert!(panel.take_esc(3.0));
        assert!(!panel.take_esc(3.1));
        assert_eq!(panel.p(4.0), 0.0);
    }

    #[cfg(debug_assertions)]
    #[test]
    fn in_a_small_window_the_last_one_opened_closes_the_other() {
        for (screen, small) in [(SCREENS[0], false), (SCREENS[1], true)] {
            let l = layout(screen, 1.0);
            let mut panel = SidePanel::held_at(1.0, Page::Shop);
            assert!(!panel.yields(&l, false, false, 1.0) && panel.open);
            assert_eq!(panel.yields(&l, true, true, 1.0), small);
            assert!(panel.open);
            assert!(!panel.yields(&l, true, false, 1.0));
            assert_eq!(panel.open, !small);
        }
    }

    #[test]
    fn a_tab_opens_its_page_and_the_open_one_closes_the_panel() {
        let mut panel = SidePanel::default();
        let l = layout(SCREENS[0], 0.0);
        assert_eq!(panel.page(1.0), None);
        assert!(panel.input(&l, press(l.tabs[1]), 1.0));
        assert_eq!(panel.page(2.0), Some(Page::Orders));
        let l = layout(SCREENS[0], 1.0);
        // The other page comes without a slide.
        assert!(panel.input(&l, press(l.tabs[0]), 2.0));
        assert_eq!((panel.page(2.0), panel.p(2.0)), (Some(Page::Shop), 1.0));
        assert!(!panel.input(&l, press(l.tabs[0]), 3.0));
        assert_eq!(panel.page(4.0), None);
    }

    #[test]
    fn orders_open_the_panel_and_leave_it_as_it_was() {
        let mouse = vec2(700.0, 300.0);
        let l = layout(SCREENS[0], 1.0);
        for before in [None, Some(Page::Shop), Some(Page::Orders)] {
            let start =
                || before.map_or_else(SidePanel::default, |page| SidePanel::held_at(1.0, page));
            let mut panel = start();
            panel.show_orders(true, mouse, 1.0);
            assert_eq!(panel.page(2.0), Some(Page::Orders));
            // A press meant for what was there does nothing until the mouse moves.
            assert!(panel.is_guarded(mouse) && panel.is_guarded(mouse + vec2(3.0, 0.0)));
            assert!(!panel.is_guarded(mouse + vec2(5.0, 0.0)) && !panel.is_guarded(mouse));
            panel.orders_over(mouse, 3.0);
            assert!(panel.is_guarded(mouse));
            assert_eq!(panel.page(4.0), before);

            // What he does meanwhile stays.
            let mut panel = start();
            panel.show_orders(true, mouse, 1.0);
            panel.input(&l, press(l.close), 2.0);
            panel.orders_over(mouse, 3.0);
            assert_eq!(panel.page(4.0), None);
            let mut panel = start();
            panel.show_orders(true, mouse, 1.0);
            panel.input(&l, press(l.tabs[0]), 2.0);
            panel.orders_over(mouse, 3.0);
            assert_eq!(panel.page(4.0), Some(Page::Shop));
        }
        let mut panel = SidePanel::default();
        panel.show_orders(false, mouse, 1.0);
        assert_eq!(panel.page(2.0), None);
        panel.orders_over(mouse, 3.0);
        assert_eq!(panel.page(4.0), None);
    }
}
