//! The game's colour pictures: the player's faces, the shop's items, and the coins, padlocks,
//! shops, restaurants, clients and orders (`assets/faces`, `assets/items`, `assets/ui`), and which picture an item gets.

use std::sync::LazyLock;

use macroquad::miniquad::MipmapFilterMode;
use macroquad::prelude::*;
use osm_walker::style::{self, rgba};

use crate::face::Emotion;
use crate::pixel;

/// How much of a picture shows when he can't pay for the item.
const GRAY_ALPHA: f32 = 0.6;

macro_rules! items {
    ($($name:ident: $words:expr,)*) => {
        /// An item's picture and the words in its name that ask for it. The first line that fits
        /// wins, and the last one takes any name.
        const ITEMS: &[(&str, &[&str], &[u8])] = &[$((
            stringify!($name),
            &$words,
            include_bytes!(concat!("../assets/items/", stringify!($name), ".png")),
        ),)*];
    };
}

items! {
    boots: ["boot"],
    shoes: ["shoe", "sneaker"],
    thermos: ["thermos", "flask", "bottle"],
    backpack: ["backpack", "bag", "satchel"],
    jacket: ["jacket", "coat"],
    compass: ["compass"],
    parcel: [""],
}

/// The line of `ITEMS` for an item called `name`.
fn item_index(name: &str) -> usize {
    let name = name.to_lowercase();
    let fits = |(_, words, _): &(_, &[&str], _)| words.iter().any(|word| name.contains(word));
    ITEMS
        .iter()
        .position(fits)
        .expect("the last line takes any name")
}

fn face_png(emotion: Emotion) -> &'static [u8] {
    match emotion {
        Emotion::Calm => include_bytes!("../assets/faces/calm.png"),
        Emotion::Happy => include_bytes!("../assets/faces/happy.png"),
        Emotion::Proud => include_bytes!("../assets/faces/proud.png"),
        Emotion::Wow => include_bytes!("../assets/faces/wow.png"),
        Emotion::Wink => include_bytes!("../assets/faces/wink.png"),
        Emotion::Worried => include_bytes!("../assets/faces/worried.png"),
        Emotion::Sleep => include_bytes!("../assets/faces/sleep.png"),
    }
}

macro_rules! pictures {
    ($($name:ident: $file:literal,)*) => {
        /// A picture on the map, a sign or the side panel, each drawn for one size.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub enum Picture {
            $($name,)*
        }

        /// In the order of `Picture`.
        const PICTURES: &[&[u8]] = &[$(include_bytes!(concat!("../assets/ui/", $file, ".png")),)*];
    };
}

pictures! {
    LockLarge: "lock_large",
    LockSmall: "lock_small",
    LockFarLarge: "lock_far_large",
    LockFarSmall: "lock_far_small",
    CoinLarge: "coin_large",
    CoinSmall: "coin_small",
    CoinMini: "coin_mini",
    Shop: "shop",
    ShopTab: "shop_tab",
    Restaurant: "restaurant",
    RestaurantMini: "restaurant_mini",
    Client: "client",
    ClientMini: "client_mini",
    Bag: "bag",
    Banner: "banner",
    BannerSmall: "banner_small",
}

struct Art {
    /// In the order of `Emotion::ALL`.
    faces: [Texture2D; 7],
    zz: Texture2D,
    coin: Texture2D,
    /// In the order of `Picture`.
    pictures: Vec<Texture2D>,
    /// For each line of `ITEMS`, the picture and its gray version.
    items: Vec<[Texture2D; 2]>,
}

static ART: LazyLock<Art> = LazyLock::new(|| {
    let load = |png| texture(&decode(png));
    Art {
        faces: Emotion::ALL.map(|emotion| load(face_png(emotion))),
        zz: load(include_bytes!("../assets/faces/zz.png")),
        coin: load(include_bytes!("../assets/ui/coin.png")),
        pictures: PICTURES.iter().map(|png| load(png)).collect(),
        items: ITEMS
            .iter()
            .map(|(_, _, png)| {
                let mut image = decode(png);
                let colour = texture(&image);
                image.get_image_data_mut().iter_mut().for_each(gray);
                [colour, texture(&image)]
            })
            .collect(),
    }
});

fn decode(png: &[u8]) -> Image {
    Image::from_file_with_format(png, Some(ImageFormat::Png)).expect("bundled picture")
}

fn gray(pixel: &mut [u8; 4]) {
    let [r, g, b, _] = pixel.map(f32::from);
    let light = 0.213 * r + 0.715 * g + 0.072 * b;
    for c in &mut pixel[..3] {
        *c = (0.35 * f32::from(*c) + 0.65 * light).round() as u8;
    }
}

/// With mipmaps, or a picture drawn far below its size looks rough.
fn texture(image: &Image) -> Texture2D {
    let texture = Texture2D::from_image(image);
    texture.set_filter(FilterMode::Linear);
    let id = texture.raw_miniquad_id();
    let context = unsafe { get_internal_gl() }.quad_context;
    context.texture_generate_mipmaps(id);
    context.texture_set_min_filter(id, FilterMode::Linear, MipmapFilterMode::Nearest);
    texture
}

fn draw(texture: &Texture2D, r: Rect, alpha: f32) {
    let r = pixel::round_rect(r);
    let params = DrawTextureParams {
        dest_size: Some(r.size()),
        ..Default::default()
    };
    draw_texture_ex(texture, r.x, r.y, rgba(style::SURFACE, alpha), params);
}

pub fn draw_face(emotion: Emotion, r: Rect, alpha: f32) {
    draw(&ART.faces[emotion as usize], r, alpha);
}

/// The two letters of a sleeping face.
pub fn draw_zz(r: Rect) {
    draw(&ART.zz, r, 1.0);
}

pub fn draw_coin(r: Rect) {
    draw(&ART.coin, r, 1.0);
}

pub fn draw_picture(picture: Picture, r: Rect) {
    draw(&ART.pictures[picture as usize], r, 1.0);
}

/// The picture of an item called `name`.
pub fn draw_item(name: &str, r: Rect, alpha: f32) {
    draw(&ART.items[item_index(name)][0], r, alpha);
}

/// As `draw_item`, for one he can't pay for.
pub fn draw_gray_item(name: &str, r: Rect) {
    draw(&ART.items[item_index(name)][1], r, GRAY_ALPHA);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_items_name_decides_its_picture() {
        for (name, picture) in [
            ("Hiking boots", "boots"),
            ("Running SHOES", "shoes"),
            ("Old sneakers", "shoes"),
            ("Thermos", "thermos"),
            ("Hip flask", "thermos"),
            ("Water bottle", "thermos"),
            ("Backpack", "backpack"),
            ("Messenger bag", "backpack"),
            ("Leather satchel", "backpack"),
            ("Waterproof jacket with a detachable hood", "jacket"),
            ("Raincoat", "jacket"),
            ("Compass", "compass"),
            ("Boot bag", "boots"),
            ("Unknown item", "parcel"),
            ("Чадър", "parcel"),
            ("", "parcel"),
        ] {
            assert_eq!(ITEMS[item_index(name)].0, picture, "{name}");
        }
    }

    #[test]
    fn faces_are_in_the_order_of_the_emotions() {
        for (i, emotion) in Emotion::ALL.into_iter().enumerate() {
            assert_eq!(emotion as usize, i, "{emotion:?}");
        }
    }

    #[test]
    fn gray_keeps_a_third_of_the_colour_and_the_transparency() {
        let mut pixel = [200, 100, 0, 40];
        gray(&mut pixel);
        assert_eq!(pixel, [144, 109, 74, 40]);
    }
}
