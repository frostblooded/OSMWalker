//! The side panel docked right and the tabs at its left that open it: where they go, how far the panel
//! is out, and their frame. What a page shows is the page's own.

use macroquad::prelude::*;
use osm_walker::style::{self, hex, rgba};

use crate::label_draw::{LabelFont, Weight};
use crate::ui::{self, Icon, Input, Look, Tip, ease_out, inset, lower};

/// A window at least this wide has the panel at its full height, a smaller one a card.
const WIDE_W: f32 = 768.0;
const WIDE: f32 = 276.0;
const LOW: f32 = 248.0;
const LOW_TOP: f32 = 92.0;
const LOW_BOTTOM: f32 = 24.0;
const TAB: f32 = 44.0;
const TAB_TOP: f32 = 104.0;
const TAB_PITCH: f32 = 52.0;
const TAB_RADIUS: f32 = 10.0;
/// Closed tabs reach this far under the panel or past the window, which hides their right corners.
const TAB_HIDDEN: f32 = 10.0;
const OPEN_S: f64 = 0.2;
const CLOSE_S: f64 = 0.15;
/// How far out the panel is when its tab joins it.
const JOINED: f32 = 0.02;
const HEADER_Y: f32 = 28.0;
const SCALLOPS: usize = 11;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Page {
    #[default]
    Shop,
}

/// How many pages, and so tabs, there are.
const PAGES: usize = Page::ALL.len();

impl Page {
    const ALL: [Page; 1] = [Page::Shop];

    fn title(self) -> &'static str {
        match self {
            Page::Shop => "Shop",
        }
    }

    fn icon(self, c: Vec2, scale: f32) {
        match self {
            Page::Shop => ui::shop_icon(c, hex(style::ACCENT_STRONG), scale),
        }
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
    pub tabs: [Rect; PAGES],
    close: Rect,
}

pub fn layout(screen: Vec2, p: f32) -> Layout {
    let (place, wide) = (place(screen), is_wide(screen));
    let cover = screen.x - place.x;
    let panel = Rect {
        x: (place.x + cover * (1.0 - p)).round(),
        ..place
    };
    let tab = |i| Rect::new(panel.x - TAB, TAB_TOP + TAB_PITCH * i as f32, TAB, TAB);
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
        tabs: std::array::from_fn(tab),
        close: Rect::new(close.x, close.y, ui::CONTROL_H, ui::CONTROL_H),
    }
}

impl Layout {
    /// How far left the middle of the map's free part is of the window's middle.
    pub fn shift(&self, screen: Vec2) -> f32 {
        (screen.x - place(screen).x) * self.p / 2.0
    }

    /// What the map ignores the mouse over: the panel and every tab with its badge.
    pub fn covered(&self) -> impl Iterator<Item = Rect> {
        let panel = (self.p > 0.0).then_some(self.panel);
        let with_badge = |tab: Rect| Rect::new(tab.x - 7.0, tab.y - 7.0, tab.w + 7.0, tab.h + 7.0);
        panel.into_iter().chain(self.tabs.map(with_badge))
    }
}

/// How a tab looks. The panel's own is joined to it, so it never moves.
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

/// Which page it is on, and how it slides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SidePanel {
    page: Page,
    open: bool,
    /// How far out it was when it last began to open or close, and when that was.
    from: f32,
    since: f64,
}

impl SidePanel {
    /// Open and never moving, `p` out, for screenshots.
    pub fn held_at(p: f32) -> Self {
        SidePanel {
            open: p > 0.0,
            from: p,
            since: f64::INFINITY,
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

    /// Takes this frame's press on a tab or the close button; true when it opened the panel.
    pub fn input(&mut self, l: &Layout, input: Input, now: f64) -> bool {
        if !input.pressed {
            return false;
        }
        if l.p > 0.0 && l.close.contains(input.mouse) {
            self.slide(false, now);
            return false;
        }
        let Some(tab) = l.tabs.iter().position(|tab| tab.contains(input.mouse)) else {
            return false;
        };
        let (page, was_open) = (Page::ALL[tab], self.open);
        self.slide(!was_open || page != self.page, now);
        self.page = page;
        self.open && !was_open
    }

    /// Draws the panel's frame and the tabs, each with a badge that counts and the tooltip it has
    /// while closed; returns the tooltip under the mouse. The page is drawn over it.
    pub fn draw(
        &self,
        l: &Layout,
        tabs: [(usize, &str); PAGES],
        font: &LabelFont,
        mouse: Vec2,
        held: bool,
    ) -> Option<Tip> {
        let joined = |i: usize| l.p > JOINED && i == self.page as usize;
        let look = |i: usize| tab_look(joined(i), l.tabs[i].contains(mouse), held);
        let place = |i: usize| {
            let (r, look) = (l.tabs[i], look(i));
            Rect::new(r.x - look.wider, r.y + look.lower, r.w + look.wider, r.h)
        };
        for i in (0..PAGES).filter(|&i| !joined(i)) {
            draw_closed_tab(place(i), look(i));
        }
        let close_hovered = l.p > 0.0 && l.close.contains(mouse);
        if l.p > 0.0 {
            self.draw_frame(l, font, close_hovered);
        }
        for i in (0..PAGES).filter(|&i| joined(i)) {
            draw_joined_tab(place(i), look(i), l.panel.x);
        }
        let mut tip = close_hovered.then(|| Tip::under(l.close, "Close"));
        for (i, (count, label)) in tabs.into_iter().enumerate() {
            let r = place(i);
            Page::ALL[i].icon(r.point() + vec2(22.0, 22.0), 1.5);
            if let Some((text, w)) = ui::badge(count, &font.measurer()) {
                let badge = Rect::new(r.x - 7.0, r.y - 7.0, w, ui::BADGE_H);
                ui::draw_badge(font, badge, &text);
            }
            if !joined(i) && l.tabs[i].contains(mouse) {
                tip = Some(Tip::left_of(r, label));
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
            draw_awning(r);
            let y = r.y + HEADER_Y;
            self.page.icon(vec2(r.x + 24.0, y + 16.0), 1.2);
            let look = Look(ui::TITLE, Weight::Bold, hex(style::TEXT));
            ui::text_on(font, self.page.title(), r.x + 42.0, y + 23.0, look);
        } else {
            // Its right corners fall past the window's edge.
            ui::card(Rect::new(r.x, r.y, r.w + ui::CARD_RADIUS, r.h));
        }
        ui::icon_button(l.close, Icon::Close, false, close_hovered);
    }
}

/// The scallops along the top of the shop's wide panel.
fn draw_awning(panel: Rect) {
    let w = panel.w / SCALLOPS as f32;
    let scallops = |down: f32, blue: u32, white: u32| {
        for i in 0..SCALLOPS {
            let color = hex(if i % 2 == 0 { blue } else { white });
            let x = panel.x + w * i as f32;
            let y = panel.y + 12.0;
            draw_rectangle(x, panel.y, w, 12.0 + down, color);
            draw_ellipse(x + w / 2.0, y + down, w / 2.0, 9.0, 0.0, color);
        }
    };
    scallops(ui::EDGE_H, style::ACCENT_EDGE, style::EDGE);
    scallops(0.0, style::ACCENT, style::SURFACE);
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

/// The open page's tab, one shape with the panel whose left side is at `panel_x`.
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
        assert_eq!(wide.tabs, [Rect::new(480.0, 104.0, 44.0, 44.0)]);
        assert_eq!(wide.close, Rect::new(760.0, 31.0, 28.0, 28.0));
        assert_eq!(wide.shift(SCREENS[0]), 138.0);
        let low = layout(SCREENS[1], 1.0);
        assert_eq!(low.panel, Rect::new(232.0, 92.0, 248.0, 244.0));
        assert_eq!(low.tabs, [Rect::new(188.0, 104.0, 44.0, 44.0)]);
        assert_eq!(low.close, Rect::new(440.0, 103.0, 28.0, 28.0));
        assert_eq!(low.shift(SCREENS[1]), 124.0);
    }

    #[test]
    fn closed_only_the_tabs_show_at_the_windows_edge() {
        for screen in SCREENS {
            let l = layout(screen, 0.0);
            assert_eq!(l.panel.x, screen.x);
            assert_eq!(l.tabs[0].right(), screen.x);
            assert_eq!(l.shift(screen), 0.0);
            assert_eq!(l.covered().count(), PAGES);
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
        let mut panel = SidePanel::held_at(1.0);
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
            let mut panel = SidePanel::held_at(1.0);
            assert!(!panel.yields(&l, false, false, 1.0) && panel.open);
            assert_eq!(panel.yields(&l, true, true, 1.0), small);
            assert!(panel.open);
            assert!(!panel.yields(&l, true, false, 1.0));
            assert_eq!(panel.open, !small);
        }
    }
}
