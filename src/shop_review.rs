//! The shop pages of a smoke UI shot: a fixed player, items and shops, so a shot never depends on or
//! touches the user's own.

use macroquad::prelude::*;
use osm_walker::areas;
use osm_walker::conditions::{AreaProperties, Condition};
use osm_walker::items::{Item, ItemId, Items, Modifier};
use osm_walker::save::{CartEntry, Save};
use osm_walker::shops::{Shop, ShopId, Shops};
use osm_walker::walker::Trip;
use osm_walker::world_fraction;

use crate::art;
use crate::face::Emotion;
use crate::shop_card::ShopCard;
use crate::side_panel::SidePanel;

/// Where he stands (latitude, longitude), in Strelbishte. It must be exactly on a street, or he spawns
/// anywhere near it.
const PLAYER: (f64, f64) = (42.6724338669399, 23.296380043029785);
const SHOPS: [(f64, f64); 2] = [(42.6694, 23.2923), (42.6700, 23.3034)];

pub const PAGES: [&str; 21] = [
    "shop",
    "shop_tip",
    "shop_cart",
    "shop_empty",
    "shop_empty_items",
    "shop_queued",
    "shop_queued_items",
    "shop_walking",
    "shop_received",
    "shop_none",
    "shop_menu",
    "shop_bar",
    "shop_bar_poor",
    "shop_full",
    "shop_full_cart",
    "shop_debug",
    "shop_slide",
    "shop_tab_tip",
    "shop_tab_down",
    "shop_faces",
    "shop_locked",
];

/// What a page shows.
pub struct Review {
    pub save: Save,
    pub items: Items,
    pub shops: Shops,
    pub panel: SidePanel,
    pub card: ShopCard,
    /// The trip the shot waits for.
    pub trip: Trip,
    /// He has just reached the shop.
    pub received: bool,
    pub mouse: Vec2,
    /// Its button is held down.
    pub held: bool,
}

impl Review {
    pub fn page(name: &str) -> Option<Review> {
        if !PAGES.contains(&name) {
            return None;
        }
        let mut items = items();
        let full = matches!(name, "shop_full" | "shop_full_cart");
        if full {
            let item = items.get_mut(&ItemId(0)).expect("the first item");
            *item = Item {
                name: "Waterproof jacket with a detachable hood".to_string(),
                price: 12500,
                sold: true,
                modifiers: vec![Modifier::EarnMore(1000), Modifier::EarnTimes(2.5)],
            };
        }
        let mut save = Save {
            money: 175,
            position: Some(world_fraction(PLAYER.0, PLAYER.1)),
            cart: [0, 1]
                .map(|id| CartEntry {
                    item: ItemId(id),
                    paid: items[&ItemId(id)].price,
                })
                .into(),
            owned: [(ItemId(0), 1), (ItemId(2), 1)].into(),
            ..Save::default()
        };
        let trip = match name {
            "shop_queued" | "shop_queued_items" => Trip::Queued,
            "shop_walking" | "shop_received" => Trip::Going,
            _ => Trip::None,
        };
        let received = name == "shop_received";
        if received {
            save.receive_cart();
        }
        if matches!(name, "shop_empty" | "shop_empty_items") {
            save.cart.clear();
        }
        if full {
            save.money = 12345;
            save.cart = save.cart.iter().cloned().cycle().take(9).collect();
        }
        if name == "shop_bar_poor" {
            save.money = 0;
        }
        if trip == Trip::Going {
            // With no other goal he sets off at once.
            save.trip = Trip::Queued;
        }
        let shops = SHOPS.iter().zip(0..).map(|(&at, id)| {
            let position = (name != "shop_none").then_some(at);
            (ShopId(id), Shop { position })
        });
        Some(Review {
            save,
            items,
            shops: shops.collect(),
            panel: SidePanel::held_at(match name {
                "shop_bar" | "shop_bar_poor" | "shop_received" | "shop_tab_tip"
                | "shop_tab_down" | "shop_faces" | "shop_locked" => 0.0,
                "shop_slide" => 0.5,
                _ => 1.0,
            }),
            card: match name {
                "shop_cart" | "shop_empty" | "shop_queued" | "shop_walking" | "shop_full_cart" => {
                    ShopCard::on_cart()
                }
                _ => ShopCard::default(),
            },
            trip,
            received,
            mouse: match name {
                // On the first price he can't afford, at 800x600.
                "shop_tip" => vec2(750.0, 348.0),
                "shop_tab_tip" | "shop_tab_down" => vec2(778.0, 126.0),
                _ => crate::OFF_WINDOW,
            },
            held: name == "shop_tab_down",
        })
    }
}

/// Closes every area but the one he stands in.
pub fn closed_areas() -> AreaProperties {
    let his = areas::index_of("ж.к. Стрелбище");
    let mut properties = AreaProperties::default();
    for area in (0..areas::AREAS.len()).filter(|&area| Some(area) != his) {
        properties.set_conditions(area, vec![Condition::GoalsCompleted(1)]);
    }
    properties
}

/// Every face at every size the app draws it in, a size to a row.
pub fn draw_faces() {
    for (size, y) in [
        (18.0, 100.0),
        (24.0, 140.0),
        (26.0, 190.0),
        (35.0, 410.0),
        (52.0, 480.0),
    ] {
        for (emotion, x) in Emotion::ALL
            .into_iter()
            .zip((0..).map(|i| 60.0 + 90.0 * i as f32))
        {
            art::draw_face(emotion, Rect::new(x, y, size, size), 1.0);
        }
    }
}

fn items() -> Items {
    use Modifier::{EarnMore, EarnTimes};
    [
        ("Walking shoes", 50, vec![EarnMore(5)]),
        ("Thermos", 120, vec![EarnMore(10)]),
        ("Backpack", 300, vec![EarnTimes(1.2)]),
        ("Rain jacket", 480, vec![EarnMore(25)]),
        ("Silver compass", 750, vec![EarnMore(50), EarnTimes(2.0)]),
        ("Waterproof hiking boots", 12500, vec![EarnTimes(2.5)]),
    ]
    .into_iter()
    .zip(0..)
    .map(|((name, price, modifiers), id)| {
        let item = Item {
            name: name.to_string(),
            price,
            sold: true,
            modifiers,
        };
        (ItemId(id), item)
    })
    .collect()
}
