//! Native image rendering.
//!
//! Terminals that speak a graphics protocol (kitty/iTerm2/sixel) get real
//! images through ratatui-image; everything else falls back to the
//! universal halfblock renderer from core.
//!
//! Detection is deliberately env-based rather than ratatui-image's stdio
//! capability query: the query spawns a detached thread that blocks reading
//! stdin, and on terminals that never answer it leaks and swallows the
//! user's first keypress. TERM/env sniffing covers the terminals that
//! actually implement these protocols, and the font size comes from the
//! tty's reported pixel dimensions. Kitty rendering uses unicode
//! placeholders, so images are tied to cells and disappear under popups
//! without explicit cleanup.

use std::collections::HashMap;
use std::env;

use flat_console_core::event::ImageKey;
use flat_console_core::ui::sprite::{HalfblockRenderer, ImageRenderer, Sprite};
use image::imageops::FilterType;
use image::DynamicImage;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::widgets::StatefulWidget;
use ratatui_image::picker::{Picker, ProtocolType};
use ratatui_image::protocol::StatefulProtocol;
use ratatui_image::{FontSize, Resize, StatefulImage};

fn env_nonempty(key: &str) -> bool {
    env::var(key).is_ok_and(|v| !v.is_empty())
}

fn protocol_from_env() -> Option<ProtocolType> {
    let term = env::var("TERM").unwrap_or_default();
    if term.contains("kitty") || term.contains("ghostty") || env_nonempty("KITTY_WINDOW_ID") {
        return Some(ProtocolType::Kitty);
    }
    if env_nonempty("WEZTERM_EXECUTABLE")
        || env_nonempty("ITERM_SESSION_ID")
        || env::var("LC_TERMINAL").as_deref() == Ok("iTerm2")
    {
        return Some(ProtocolType::Iterm2);
    }
    if term.contains("foot") || term.contains("sixel") {
        return Some(ProtocolType::Sixel);
    }
    None
}

/// Cell size in pixels from the tty, when the terminal reports it.
fn font_size_from_tty() -> Option<FontSize> {
    let ws = crossterm::terminal::window_size().ok()?;
    if ws.columns == 0 || ws.rows == 0 || ws.width == 0 || ws.height == 0 {
        return None;
    }
    Some(FontSize::new(ws.width / ws.columns, ws.height / ws.rows))
}

pub fn detect_picker() -> Option<Picker> {
    let protocol = protocol_from_env()?;
    // Without pixel dimensions the placement math can't be right; play it
    // safe and let the halfblock renderer take over.
    let font_size = font_size_from_tty()?;
    // Deprecated in favor of `from_query_stdio`, which we avoid on purpose:
    // its detached stdin reader can outlive the query and swallow the
    // user's first keypress on terminals that never answer.
    #[allow(deprecated)]
    let mut picker = Picker::from_fontsize(font_size);
    picker.set_protocol_type(protocol);
    Some(picker)
}

pub struct NativeImages {
    picker: Option<Picker>,
    protocols: HashMap<ImageKey, StatefulProtocol>,
    halfblocks: HalfblockRenderer,
}

impl NativeImages {
    pub fn new(picker: Option<Picker>) -> Self {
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
