//! Truecolor palette (tokyonight-derived) and nerd-font iconography.
//!
//! Every glyph has an ASCII sibling behind [`ICONS`] so the app stays
//! legible without a patched font (toggled at runtime via `--no-icons`).

use ratatui::style::{Color, Modifier, Style};

use crate::models::{Direction, Skill};

pub const BG: Color = Color::Rgb(0x1a, 0x1b, 0x26);
pub const SURFACE: Color = Color::Rgb(0x24, 0x28, 0x3b);
pub const TEXT: Color = Color::Rgb(0xc0, 0xca, 0xf5);
pub const MUTED: Color = Color::Rgb(0x56, 0x5f, 0x89);
pub const ACCENT: Color = Color::Rgb(0x7a, 0xa2, 0xf7);
pub const BUY: Color = Color::Rgb(0x9e, 0xce, 0x6a);
pub const SELL: Color = Color::Rgb(0xf7, 0x76, 0x8e);
pub const GOLD: Color = Color::Rgb(0xe0, 0xaf, 0x68);
pub const MAGIC: Color = Color::Rgb(0xbb, 0x9a, 0xf7);
pub const INFO: Color = Color::Rgb(0x7d, 0xcf, 0xff);
pub const WARN: Color = Color::Rgb(0xff, 0x9e, 0x64);

pub fn base() -> Style {
    Style::new().fg(TEXT).bg(BG)
}

pub fn muted() -> Style {
    Style::new().fg(MUTED)
}

pub fn accent() -> Style {
    Style::new().fg(ACCENT)
}

pub fn selected_row() -> Style {
    Style::new().bg(SURFACE).add_modifier(Modifier::BOLD)
}

pub fn direction_color(direction: Direction) -> Color {
    match direction {
        Direction::Buy => BUY,
        Direction::Sell => SELL,
    }
}

pub struct IconSet {
    pub items_tab: &'static str,
    pub monsters_tab: &'static str,
    pub market_tab: &'static str,
    pub search: &'static str,
    pub coin: &'static str,
    pub buy: &'static str,
    pub sell: &'static str,
    pub trend_up: &'static str,
    pub trend_flat: &'static str,
    pub trend_down: &'static str,
    pub craftable: &'static str,
    pub drop: &'static str,
    pub offline: &'static str,
    pub fresh: &'static str,
    pub unique: &'static str,
    pub brewing: &'static str,
    pub cooking: &'static str,
    pub crafting: &'static str,
    pub enchantment: &'static str,
    pub firemake: &'static str,
    pub fishing: &'static str,
    pub forging: &'static str,
    pub category: &'static str,
    pub monster: &'static str,
    pub weakness: &'static str,
    pub heart: &'static str,
}

pub const NERD_ICONS: IconSet = IconSet {
    items_tab: "󰆧",
    monsters_tab: "󰊠",
    market_tab: "󰈁",
    search: "",
    coin: "󰮯",
    buy: "▲",
    sell: "▼",
    trend_up: "▲",
    trend_flat: "─",
    trend_down: "▼",
    craftable: "󱉼",
    drop: "󰂖",
    offline: "󰖪",
    fresh: "󰄬",
    unique: "󰓎",
    brewing: "󰂔",
    cooking: "󰳔",
    crafting: "󰏫",
    enchantment: "󰄛",
    firemake: "󰈸",
    fishing: "󰈺",
    forging: "󰢻",
    category: "󰉋",
    monster: "󰊠",
    weakness: "󰓥",
    heart: "󰋑",
};

pub const ASCII_ICONS: IconSet = IconSet {
    items_tab: "#",
    monsters_tab: "&",
    market_tab: "$",
    search: "/",
    coin: "gp",
    buy: "^",
    sell: "v",
    trend_up: "^",
    trend_flat: "-",
    trend_down: "v",
    craftable: "*",
    drop: "%",
    offline: "!",
    fresh: "+",
    unique: "U",
    brewing: "b",
    cooking: "c",
    crafting: "w",
    enchantment: "e",
    firemake: "f",
    fishing: "F",
    forging: "a",
    category: ">",
    monster: "&",
    weakness: "x",
    heart: "<3",
};

pub fn skill_icon(icons: &IconSet, skill: Skill) -> &'static str {
    match skill {
        Skill::Brewing => icons.brewing,
        Skill::Cooking => icons.cooking,
        Skill::Crafting => icons.crafting,
        Skill::Enchantment => icons.enchantment,
        Skill::Firemake => icons.firemake,
        Skill::Fishing => icons.fishing,
        Skill::Forging => icons.forging,
        Skill::Other => icons.category,
    }
}

pub const SPINNER_FRAMES: [&str; 10] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// Compact coin formatting: 1234567 -> "1.23m", 45200 -> "45.2k".
pub fn fmt_coins(value: i64) -> String {
    let abs = value.abs() as f64;
    let sign = if value < 0 { "-" } else { "" };
    if abs >= 1_000_000_000.0 {
        format!("{sign}{:.2}b", abs / 1_000_000_000.0)
    } else if abs >= 1_000_000.0 {
        format!("{sign}{:.2}m", abs / 1_000_000.0)
    } else if abs >= 10_000.0 {
        format!("{sign}{:.1}k", abs / 1_000.0)
    } else {
        format!("{value}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coin_formatting() {
        assert_eq!(fmt_coins(950), "950");
        assert_eq!(fmt_coins(45_200), "45.2k");
        assert_eq!(fmt_coins(1_234_567), "1.23m");
        assert_eq!(fmt_coins(-45_200), "-45.2k");
    }
}
