//! The shop, order and sign pages of a smoke UI shot: a fixed player, items, shops, restaurants and
//! areas, so a shot never depends on or touches the user's own.

use macroquad::prelude::*;
use osm_walker::areas;
use osm_walker::conditions::{AreaProperties, Condition};
use osm_walker::graph::StreetGraph;
use osm_walker::items::{Item, ItemId, Items, Modifier};
use osm_walker::orders::{Order, Orders, Stage};
use osm_walker::places::{Place, PlaceId, Places};
use osm_walker::save::{CartEntry, Save};
use osm_walker::walker::{Trip, Walker};
use osm_walker::world_fraction;

use crate::art;
use crate::face::Emotion;
use crate::shop_card::ShopCard;
use crate::side_panel::{Page, SidePanel};

/// Where he stands (latitude, longitude), in Strelbishte. It must be exactly on a street, or he spawns
/// anywhere near it.
const PLAYER: (f64, f64) = (42.6724338669399, 23.296380043029785);
const SHOPS: [(f64, f64); 2] = [(42.6694, 23.2923), (42.6700, 23.3034)];
const RESTAURANTS: [(f64, f64); 2] = [(42.67196, 23.2994), (42.6763, 23.3007)];

pub const PAGES: [&str; 48] = [
    "shop",
    "shop_tip",
    "shop_minus_tip",
    "shop_empty",
    "shop_queued",
    "shop_walking",
    "shop_received",
    "shop_none",
    "shop_menu",
    "shop_bar",
    "shop_bar_poor",
    "shop_bar_tip",
    "shop_full",
    "shop_debug",
    "shop_slide",
    "shop_tab_tip",
    "shop_tab_down",
    "shop_faces",
    "shop_locked",
    "orders",
    "orders_hover",
    "orders_closed",
    "orders_shop",
    "orders_none",
    "orders_no_restaurant",
    "orders_tab_tip",
    "order_pickup",
    "order_waiting",
    "order_deliver",
    "order_card",
    "sign",
    "sign_hover",
    "sign_down",
    "sign_dear",
    "sign_shut",
    "sign_far",
    "sign_bought",
    "sign_z12",
    "sign_far_z12",
    "sign_far_z13",
    "sign_z12_buy",
    "sign_far_goals",
    "sign_dear_z13",
    "sign_z13",
    "sign_z14",
    "sign_z16",
    "sign_z17",
    "sign_on_bar",
];

/// What he does with an order, once the first ones have come.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Job {
    /// None have come.
    Waits,
    Chooses,
    Fetches,
    Cooks,
    Delivers,
}

impl Job {
    pub fn is_posed(self, orders: &Orders) -> bool {
        match orders.stage {
            Stage::Waiting { left } => self == Job::Waits && left > 0.0,
            Stage::Choosing { .. } => self == Job::Chooses,
            Stage::Fetching(_) => self == Job::Fetches,
            Stage::Cooking { .. } => self == Job::Cooks,
            Stage::Delivering(_) => self == Job::Delivers,
        }
    }

    /// Once the first orders are there, goes on to the page's own moment.
    pub fn pose(
        self,
        orders: &mut Orders,
        walker: &mut Walker,
        (graph, shops): (&StreetGraph, &Places),
    ) {
        let Stage::Choosing { offers, left } = &mut orders.stage else {
            return;
        };
        if let Some(left) = left {
            *left = 8.0;
        }
        let order = offers[0].clone();
        let mut at_pickup = |order: &Order| {
            let mut there = Walker::new(order.pickup);
            there.set_locks(graph, walker.locks.clone());
            there.set_shops(shops, Trip::None);
            *walker = there;
        };
        match self {
            Job::Waits | Job::Chooses => {}
            Job::Fetches => orders.take(0),
            Job::Cooks => {
                at_pickup(&order);
                orders.stage = Stage::Cooking {
                    order,
                    left: 12.0,
                    of: 20.0,
                };
            }
            Job::Delivers => {
                at_pickup(&order);
                orders.stage = Stage::Delivering(order);
            }
        }
    }
}

/// What a page shows.
pub struct Review {
    pub save: Save,
    pub items: Items,
    /// The shops and the restaurants.
    pub places: [Places; 2],
    pub areas: AreaProperties,
    pub zoom: f64,
    pub panel: SidePanel,
    pub card: ShopCard,
    /// The trip the shot waits for.
    pub trip: Trip,
    pub job: Job,
    /// He has just reached the shop.
    pub received: bool,
    pub mouse: Vec2,
    /// The area (an `AREAS` index) that the mouse is on instead, on the price if its sign opens.
    pub sign: Option<usize>,
    /// Its button is held down.
    pub held: bool,
}

impl Review {
    pub fn page(name: &str) -> Option<Review> {
        if !PAGES.contains(&name) {
            return None;
        }
        let mut items = items();
        let full = name == "shop_full";
        if full {
            let item = items.get_mut(&ItemId(0)).expect("the first item");
            *item = Item {
                name: "Waterproof jacket with a detachable hood".to_string(),
                price: 12500,
                sold: true,
                modifiers: vec![
                    Modifier::EarnMore(1000),
                    Modifier::EarnTimes(1.1),
                    Modifier::WalkTimes(1.2),
                ],
            };
        }
        let mut save = Save {
            money: 175,
            position: Some(world_fraction(PLAYER.0, PLAYER.1)),
            cart: cart(
                &items,
                if full {
                    [12, 1, 1, 0, 1, 1]
                } else {
                    [2, 0, 1, 0, 0, 1]
                },
            ),
            owned: [(ItemId(0), 1), (ItemId(3), 1)].into(),
            ..Save::default()
        };
        let signs = name.starts_with("sign");
        let orders = name.starts_with("order");
        let received = name == "shop_received";
        if received {
            save.receive_cart();
        }
        if name == "shop_empty" || signs || (orders && name != "orders_shop") {
            save.cart.clear();
        }
        if full {
            save.money = 12345;
        }
        if name == "shop_bar_poor" {
            save.money = 0;
        }
        if signs {
            save.goals = 12;
            save.money = 240;
        }
        if name == "sign_bought" {
            save.bought_areas = [area(FOR_SALE)].into();
            save.money = 60;
        }
        let places = |all: [(f64, f64); 2], placed: bool| {
            let position = |at| placed.then_some(at);
            let place = |(at, id)| {
                let position = position(at);
                (PlaceId(id), Place { position })
            };
            all.into_iter().zip(0..).map(place).collect::<Places>()
        };
        let job = match name {
            "orders" | "orders_hover" | "orders_closed" | "orders_shop" | "orders_tab_tip" => {
                Job::Chooses
            }
            "shop_queued" | "order_pickup" => Job::Fetches,
            "order_waiting" => Job::Cooks,
            "order_deliver" | "order_card" => Job::Delivers,
            _ => Job::Waits,
        };
        save.stage = Some(Stage::Waiting {
            left: if job == Job::Waits { 30.0 } else { 0.0 },
        });
        // With no order he sets off at once.
        let trip = match name {
            _ if save.cart.is_empty() => Trip::None,
            "shop_queued" | "shop_none" | "orders_shop" => Trip::Queued,
            _ => Trip::Going,
        };
        let p = match name {
            _ if signs => 0.0,
            "shop_bar" | "shop_bar_poor" | "shop_bar_tip" | "shop_received" | "shop_tab_tip"
            | "shop_tab_down" | "shop_faces" | "shop_locked" | "orders_closed"
            | "orders_tab_tip" | "order_pickup" | "order_waiting" | "order_deliver" => 0.0,
            "shop_slide" => 0.5,
            _ => 1.0,
        };
        Some(Review {
            save,
            items,
            places: [
                places(SHOPS, name != "shop_none"),
                places(RESTAURANTS, name != "orders_no_restaurant"),
            ],
            areas: if signs {
                signed_areas()
            } else {
                closed_areas(1)
            },
            zoom: match name {
                "sign_z12" | "sign_far_z12" | "sign_z12_buy" => 12.0,
                "sign_z13" | "sign_far_z13" | "sign_far_goals" | "sign_dear_z13" => 13.0,
                "sign_z14" => 14.0,
                "sign_z16" => 16.0,
                "sign_z17" | "sign_on_bar" => 17.0,
                _ => crate::START_ZOOM,
            },
            panel: SidePanel::held_at(
                p,
                if orders && name != "orders_shop" {
                    Page::Orders
                } else {
                    Page::Shop
                },
            ),
            card: ShopCard::default(),
            trip,
            job,
            received,
            mouse: match name {
                // On the third order, at 800x600.
                "orders_hover" => vec2(600.0, 320.0),
                "orders_tab_tip" => vec2(778.0, 182.0),
                // On the first price he can't afford, at 800x600.
                "shop_tip" => vec2(750.0, 180.0),
                // On the first minus, at 800x600.
                "shop_minus_tip" => vec2(690.0, 88.0),
                // On the bar's menu button, at 800x600.
                "shop_bar_tip" => vec2(488.0, 36.0),
                "shop_tab_tip" | "shop_tab_down" => vec2(778.0, 126.0),
                // On their areas, whose own places for a sign are off the window.
                "sign_dear" => vec2(650.0, 400.0),
                "sign_z17" => vec2(240.0, 500.0),
                // Between the window's edge and the bar.
                "sign_on_bar" => vec2(250.0, 5.0),
                _ => crate::OFF_WINDOW,
            },
            sign: match name {
                "sign_hover" | "sign_down" | "sign_z13" | "sign_z12_buy" | "sign_z17"
                | "sign_on_bar" => Some(area(FOR_SALE)),
                "sign_dear" | "sign_dear_z13" => Some(area("Южен парк")),
                "sign_far" | "sign_far_z12" | "sign_far_z13" => Some(area(FAR)),
                "sign_far_goals" => Some(area("ж.к. Лозенец")),
                "sign_shut" => Some(area("ж.к. Иван Вазов")),
                _ => None,
            },
            held: matches!(name, "shop_tab_down" | "sign_down"),
        })
    }
}

/// He stands in this one.
const HIS: &str = "ж.к. Стрелбище";
/// The one that he can buy on the sign pages.
const FOR_SALE: &str = "ж.к. Гоце Делчев";
/// One that borders no open area until he has bought `FOR_SALE`.
const FAR: &str = "ж.к. Борово";

fn area(key: &str) -> usize {
    areas::index_of(key).expect("an area's key")
}

/// Closes every area but the one he stands in until he has reached `goals`.
fn closed_areas(goals: u64) -> AreaProperties {
    let mut properties = AreaProperties::default();
    for area in (0..areas::AREAS.len()).filter(|&at| at != area(HIS)) {
        properties.set_conditions(area, vec![Condition::GoalsCompleted(goals)]);
    }
    properties
}

/// Areas in every state a sign shows, to one with 12 goals and 240 €.
fn signed_areas() -> AreaProperties {
    let mut properties = closed_areas(25);
    for area in (0..areas::AREAS.len()).filter(|&at| at != area(HIS)) {
        properties.set_price(area, 100);
    }
    // Goals (0 for no condition), price, multiplier.
    for (key, goals, price, multiplier) in [
        (HIS, 0, 0, 1.5),
        (FOR_SALE, 0, 180, 1.5),
        ("Южен парк", 0, 500, 1.0),
        ("ж.к. Белите брези", 15, 0, 1.0),
        ("ж.к. Иван Вазов", 40, 1200, 1.0),
        (FAR, 10, 100, 1.1),
        ("кв. Манастирски ливади", 30, 0, 1.0),
        ("кв. Кръстова вада", 20, 700, 1.0),
        ("ж.к. Лозенец", 40, 1200, 1.0),
        ("кв. Витоша", 100, 99999, 1.25),
        ("кв. Хладилника", 0, 120, 1.0),
    ] {
        let area = area(key);
        let condition = (goals > 0).then_some(Condition::GoalsCompleted(goals));
        properties.set_conditions(area, condition.into_iter().collect());
        properties.set_price(area, price);
        properties.set_multiplier(area, multiplier);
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

/// So many of each of `items`, for what they cost now.
fn cart(items: &Items, counts: [usize; 6]) -> Vec<CartEntry> {
    let entries = items.iter().zip(counts).map(|((&item, of), n)| {
        let paid = of.price;
        std::iter::repeat_n(CartEntry { item, paid }, n)
    });
    entries.flatten().collect()
}

fn items() -> Items {
    use Modifier::{EarnMore, EarnTimes, WalkTimes};
    [
        ("Walking shoes", 50, vec![WalkTimes(1.1)]),
        ("Thermos", 120, vec![EarnMore(10)]),
        ("Backpack", 300, vec![EarnTimes(1.2)]),
        ("Rain jacket", 480, vec![EarnMore(25), WalkTimes(1.15)]),
        ("Silver compass", 750, vec![EarnMore(50), EarnTimes(2.0)]),
        ("Umbrella", 40, vec![EarnMore(3)]),
    ]
    .into_iter()
    .zip(0..)
    .map(|((name, price, modifiers), id)| {
        let item = Item {
            name: name.to_string(),
            price,
            sold: name != "Umbrella",
            modifiers,
        };
        (ItemId(id), item)
    })
    .collect()
}
