//! Loads the label font and POI icons, and draws the labels `osm_walker::labels::place` keeps.

use std::collections::HashMap;

use macroquad::prelude::*;
use osm_walker::labels::{self, ICON_SIZE, LabelCandidate, Placed};
use osm_walker::style::{self, hex};

use crate::render::{ReadyTile, TileTransform};

pub struct Icons {
    /// White glyphs tinted at draw time, with their category colour.
    pub textures: HashMap<&'static str, (Texture2D, Color)>,
}

impl Icons {
    pub fn load() -> Self {
        let mut textures = HashMap::new();

        for &(name, tint, png) in style::ICONS {
            let mut image = Image::from_file_with_format(png, Some(ImageFormat::Png)).unwrap();

            for pixel in image.get_image_data_mut() {
                *pixel = [255, 255, 255, pixel[3]];
            }

            let texture = Texture2D::from_image(&image);
            texture.set_filter(FilterMode::Linear);
            textures.insert(name, (texture, hex(tint)));
        }

        Icons { textures }
    }
}

/// Every font size labels use.
const SIZES: [u16; 5] = [11, 12, 13, 15, 18];

/// Rasterises Latin and Cyrillic glyphs up front: macroquad drops text whose glyphs
/// it first caches mid-frame, which would blank new labels for a frame (and in smoke screenshots).
pub fn load_font() -> Font {
    let font = load_ttf_font_from_bytes(include_bytes!("../assets/fonts/NotoSans-Regular.ttf"))
        .expect("bundled font");
    let characters: Vec<char> = (' '..='~')
        .chain('\u{400}'..='\u{45f}')
        .chain("„“”«»–—№".chars())
        .collect();

    for size in SIZES {
        let pixels = (size as f32 * miniquad::window::dpi_scale()).ceil() as u16;
        font.populate_font_cache(&characters, pixels);
    }

    font
}

/// Draws the labels that fit on screen without overlapping each other or any `blocked` rect.
pub fn draw_labels(
    tiles: &[(&ReadyTile, TileTransform)],
    font: &Font,
    icons: &Icons,
    blocked: &[Rect],
) {
    let screen = Rect::new(0.0, 0.0, screen_width(), screen_height());
    let tiles = tiles
        .iter()
        .map(|(tile, transform)| (tile.labels.as_slice(), transform.origin));

    for placed in labels::place(tiles, screen, blocked) {
        match placed {
            Placed::Point {
                candidate,
                at,
                icon,
                dot,
                marker_box,
                text_centre,
            } => {
                match icon {
                    Some(name) => {
                        let (texture, tint) = &icons.textures[name];
                        draw_texture_ex(
                            texture,
                            marker_box.x,
                            marker_box.y,
                            *tint,
                            DrawTextureParams {
                                dest_size: Some(vec2(ICON_SIZE, ICON_SIZE)),
                                ..Default::default()
                            },
                        );
                    }
                    None if dot => draw_circle(at.x, at.y, labels::DOT_SIZE / 2.0, candidate.color),
                    None => {}
                }

                if let Some(centre) = text_centre {
                    draw_halo_text(candidate, font, centre, 0.0);
                }
            }
            Placed::Line {
                candidate,
                centre,
                angle,
            } => draw_halo_text(candidate, font, centre, angle),
        }
    }
}

pub fn text_width(text: &str, font: &Font, size: u16) -> f32 {
    measure_text(text, Some(font), size, 1.0).width
}

/// Draws text centred on `centre` at `angle`, with a white halo.
fn draw_halo_text(candidate: &LabelCandidate, font: &Font, centre: Vec2, angle: f32) {
    let direction = vec2(angle.cos(), angle.sin());
    let normal = vec2(-direction.y, direction.x);
    // macroquad rotates around the start of the baseline.
    let origin =
        centre - direction * (candidate.width / 2.0) + normal * (candidate.size as f32 / 3.0);
    let params = |color| TextParams {
        font: Some(font),
        font_size: candidate.size,
        rotation: angle,
        color,
        ..Default::default()
    };

    for offset in [
        vec2(-1.0, -1.0),
        vec2(1.0, -1.0),
        vec2(-1.0, 1.0),
        vec2(1.0, 1.0),
    ] {
        let at = origin + offset;
        draw_text_ex(&candidate.text, at.x, at.y, params(WHITE));
    }

    draw_text_ex(&candidate.text, origin.x, origin.y, params(candidate.color));
}
