//! The shop pages of a smoke UI shot: a fixed player, items and shops, so a shot never depends on or
//! touches the user's own.

use macroquad::prelude::*;
use osm_walker::items::{Item, ItemId, Items, Modifier};
use osm_walker::save::{CartEntry, Save};
use osm_walker::shops::{Shop, ShopId, Shops};
use osm_walker::walker::Trip;
use osm_walker::world_fraction;

use crate::shop_card::ShopCard;

/// Where he stands (latitude, longitude), in Strelbishte. It must be exactly on a street, or he spawns
/// anywhere near it.
const PLAYER: (f64, f64) = (42.6724338669399, 23.296380043029785);
const SHOPS: [(f64, f64); 2] = [(42.6694, 23.2923), (42.6700, 23.3034)];

pub const PAGES: [&str; 16] = [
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
];

/// What a page shows.
pub struct Review {
    pub save: Save,
    pub items: Items,
    pub shops: Shops,
    pub card: ShopCard,
    /// The trip the shot waits for.
    pub trip: Trip,
    /// He has just reached the shop.
    pub received: bool,
    pub mouse: Vec2,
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
            card: match name {
                "shop_cart" | "shop_empty" | "shop_queued" | "shop_walking" | "shop_full_cart" => {
                    ShopCard::open_on_cart()
                }
                "shop_bar" | "shop_bar_poor" | "shop_received" => ShopCard::default(),
                _ => ShopCard::open_on_items(),
            },
            trip,
            received,
            // On the first price he can't afford.
            mouse: if name == "shop_tip" {
                vec2(318.0, 252.0)
            } else {
                crate::OFF_WINDOW
            },
        })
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
