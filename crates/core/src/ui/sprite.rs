//! Decoded sprites and the platform image-rendering seam.
//!
//! Core decodes PNG bytes into RGBA sprites and offers a halfblock renderer
//! that works everywhere (each character cell shows two stacked pixels via
//! `▀`). The native frontend overrides the seam with a kitty-protocol
//! renderer and falls back to this one when the terminal can't do better.

use std::collections::HashMap;

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use crate::event::ImageKey;

#[derive(Debug, Clone)]
pub struct Sprite {
    pub rgba: image::RgbaImage,
}

impl Sprite {
    pub fn decode(bytes: &[u8]) -> Option<Sprite> {
        let img = image::load_from_memory(bytes).ok()?;
        Some(Sprite {
            rgba: img.to_rgba8(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum SpriteSlot {
    Loading,
    Ready(Sprite),
    Failed,
}

#[derive(Debug, Default)]
pub struct SpriteCache {
    slots: HashMap<ImageKey, SpriteSlot>,
}

impl SpriteCache {
    pub fn slot(&self, key: &ImageKey) -> Option<&SpriteSlot> {
        self.slots.get(key)
    }

    pub fn sprite(&self, key: &ImageKey) -> Option<&Sprite> {
        match self.slots.get(key) {
            Some(SpriteSlot::Ready(s)) => Some(s),
            _ => None,
        }
    }

    /// True when there is nothing cached or in flight for this key.
    pub fn needs_fetch(&self, key: &ImageKey) -> bool {
        !self.slots.contains_key(key)
    }

    pub fn mark_loading(&mut self, key: &ImageKey) {
        self.slots.entry(key.clone()).or_insert(SpriteSlot::Loading);
    }

    pub fn insert_bytes(&mut self, key: ImageKey, bytes: &[u8]) {
        let slot = match Sprite::decode(bytes) {
            Some(sprite) => SpriteSlot::Ready(sprite),
            None => SpriteSlot::Failed,
        };
        self.slots.insert(key, slot);
    }

    pub fn insert_failed(&mut self, key: ImageKey) {
        self.slots.insert(key, SpriteSlot::Failed);
    }
}

/// The frontend seam: core UI code calls this wherever an image belongs.
pub trait ImageRenderer {
    fn render(&mut self, key: &ImageKey, sprite: Option<&Sprite>, area: Rect, buf: &mut Buffer);
}

/// Universal renderer: two vertical pixels per cell using `▀` (upper half
/// block, foreground = top pixel, background = bottom pixel). Nearest
/// neighbor keeps the pixel art crisp.
#[derive(Debug, Default)]
pub struct HalfblockRenderer;

impl ImageRenderer for HalfblockRenderer {
    fn render(&mut self, _key: &ImageKey, sprite: Option<&Sprite>, area: Rect, buf: &mut Buffer) {
        let Some(sprite) = sprite else { return };
        render_halfblocks(sprite, area, buf);
    }
}

pub fn render_halfblocks(sprite: &Sprite, area: Rect, buf: &mut Buffer) {
    let (img_w, img_h) = sprite.rgba.dimensions();
    if img_w == 0 || img_h == 0 || area.width == 0 || area.height == 0 {
        return;
    }
    // Target pixel grid: one column per cell, two rows per cell.
    let max_w = area.width as u32;
    let max_h = area.height as u32 * 2;
    // Preserve aspect ratio (terminal cells are ~2:1, halfblocks restore
    // square pixels). Allow integer upscale for tiny pixel art.
    let scale = (max_w as f64 / img_w as f64).min(max_h as f64 / img_h as f64);
    let scale = if scale >= 1.0 { scale.floor() } else { scale };
    let out_w = ((img_w as f64 * scale) as u32).clamp(1, max_w);
    let out_h = ((img_h as f64 * scale) as u32).clamp(1, max_h);
    // Center within the area.
    let x0 = area.x + ((max_w - out_w) / 2) as u16;
    let y0 = area.y + ((area.height as u32 - out_h.div_ceil(2)) / 2) as u16;

    let sample = |px: u32, py: u32| -> Option<(u8, u8, u8)> {
        let sx = (px as f64 / scale) as u32;
        let sy = (py as f64 / scale) as u32;
        let p = sprite.rgba.get_pixel(sx.min(img_w - 1), sy.min(img_h - 1));
        if p.0[3] < 128 {
            None
        } else {
            Some((p.0[0], p.0[1], p.0[2]))
        }
    };

    for cy in 0..out_h.div_ceil(2) {
        for cx in 0..out_w {
            let top = sample(cx, cy * 2);
            let bottom = if cy * 2 + 1 < out_h {
                sample(cx, cy * 2 + 1)
            } else {
                None
            };
            let (x, y) = (x0 + cx as u16, y0 + cy as u16);
            if x >= area.right() || y >= area.bottom() {
                continue;
            }
            let Some(cell) = buf.cell_mut((x, y)) else {
                continue;
            };
            match (top, bottom) {
                (Some(t), Some(b)) => {
                    cell.set_char('▀')
                        .set_fg(Color::Rgb(t.0, t.1, t.2))
                        .set_bg(Color::Rgb(b.0, b.1, b.2));
                }
                (Some(t), None) => {
                    cell.set_char('▀').set_fg(Color::Rgb(t.0, t.1, t.2));
                }
                (None, Some(b)) => {
                    cell.set_char('▄').set_fg(Color::Rgb(b.0, b.1, b.2));
                }
                (None, None) => {}
            }
        }
    }
}
