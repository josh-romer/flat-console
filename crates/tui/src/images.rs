//! Native image rendering.
//!
//! Until the kitty/sixel protocol pass (P8), every image renders through the
//! universal halfblock sprite renderer from core.

use flat_console_core::event::ImageKey;
use flat_console_core::ui::sprite::{HalfblockRenderer, ImageRenderer, Sprite};
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

pub struct NativeImages {
    halfblocks: HalfblockRenderer,
}

impl NativeImages {
    pub fn new() -> Self {
        NativeImages { halfblocks: HalfblockRenderer }
    }
}

impl ImageRenderer for NativeImages {
    fn render(&mut self, key: &ImageKey, sprite: Option<&Sprite>, area: Rect, buf: &mut Buffer) {
        self.halfblocks.render(key, sprite, area, buf);
    }
}
