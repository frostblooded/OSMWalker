//! The game's colour pictures: the player's faces, and the coins, padlocks, shops,
//! restaurants, clients and orders (`assets/faces`, `assets/ui`).

use std::sync::LazyLock;

use macroquad::miniquad::MipmapFilterMode;
use macroquad::prelude::*;
use osm_walker::style::{self, rgba};

use crate::face::Emotion;
use crate::pixel;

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
}

static ART: LazyLock<Art> = LazyLock::new(|| {
    let load = |png| texture(&decode(png));
    Art {
        faces: Emotion::ALL.map(|emotion| load(face_png(emotion))),
        zz: load(include_bytes!("../assets/faces/zz.png")),
        coin: load(include_bytes!("../assets/ui/coin.png")),
        pictures: PICTURES.iter().map(|png| load(png)).collect(),
    }
});

fn decode(png: &[u8]) -> Image {
    Image::from_file_with_format(png, Some(ImageFormat::Png)).expect("bundled picture")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn faces_are_in_the_order_of_the_emotions() {
        for (i, emotion) in Emotion::ALL.into_iter().enumerate() {
            assert_eq!(emotion as usize, i, "{emotion:?}");
        }
    }
}
