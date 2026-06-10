//! Native image rendering.
//!
//! When the terminal speaks a graphics protocol (kitty/iTerm2/sixel —
//! detected once at startup via the stdio capability query), sprites render
//! as real images through ratatui-image. Anything else falls back to the
//! universal halfblock renderer from core. Kitty rendering uses unicode
//! placeholders, so images are tied to cells and disappear under popups
//! without explicit cleanup.

use std::collections::HashMap;

use flat_console_core::event::ImageKey;
use flat_console_core::ui::sprite::{HalfblockRenderer, ImageRenderer, Sprite};
use image::imageops::FilterType;
use image::DynamicImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::StatefulWidget;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{Resize, StatefulImage};

pub struct NativeImages {
    picker: Option<Picker>,
    protocols: HashMap<ImageKey, StatefulProtocol>,
    halfblocks: HalfblockRenderer,
}

impl NativeImages {
    /// `picker` should come from `Picker::from_query_stdio()` run after the
    /// terminal owns stdin but *before* the input event stream starts (the
    /// capability query reads its reply from stdin).
    pub fn new(picker: Option<Picker>) -> Self {
        // Our halfblock renderer beats ratatui-image's for tiny pixel art
        // (transparency handling), so only keep the picker for real
        // graphics protocols.
        let picker = picker.filter(|p| p.protocol_type() != ProtocolType::Halfblocks);
        NativeImages {
            picker,
            protocols: HashMap::new(),
            halfblocks: HalfblockRenderer,
        }
    }
}

impl ImageRenderer for NativeImages {
    fn render(&mut self, key: &ImageKey, sprite: Option<&Sprite>, area: Rect, buf: &mut Buffer) {
        let Some(sprite) = sprite else { return };
        let Some(picker) = &self.picker else {
            return self.halfblocks.render(key, Some(sprite), area, buf);
        };
        let protocol = self.protocols.entry(key.clone()).or_insert_with(|| {
            picker.new_resize_protocol(DynamicImage::ImageRgba8(sprite.rgba.clone()))
        });
        StatefulImage::new()
            .resize(Resize::Scale(Some(FilterType::Nearest)))
            .render(area, buf, protocol);
    }
}
