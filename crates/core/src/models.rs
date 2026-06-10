//! Serde mirrors of the FlatMMO public API payloads.
//!
//! The API is an indie project and may drift; everything not strictly
//! required is `Option` or `#[serde(default)]` so one missing field never
//! takes a dataset down.

use chrono::{DateTime, Utc};
use serde::Deserialize;

/// `https://flatmmo.com/data/items.json`
#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub max_stack: u32,
    /// Base/NPC price in coins.
    #[serde(default)]
    pub price: i64,
    #[serde(default)]
    pub tradable: bool,
}

/// `https://flatmmo.com/data/make-items.json`
#[derive(Debug, Clone, Deserialize)]
pub struct Recipe {
    pub item: String,
    /// How many the recipe produces.
    #[serde(default = "one")]
    pub amount: u32,
    #[serde(default)]
    pub level: u32,
    #[serde(default)]
    pub materials: Vec<Material>,
    pub skill: Skill,
    #[serde(rename = "mapKey", default)]
    pub map_key: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

fn one() -> u32 {
    1
}

#[derive(Debug, Clone, Deserialize)]
pub struct Material {
    pub item: String,
    #[serde(default = "one")]
    pub amount: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Skill {
    Brewing,
    Cooking,
    Crafting,
    Enchantment,
    Firemake,
    Fishing,
    Forging,
    /// Future-proofing: a new skill in the API must not break parsing.
    #[serde(other)]
    Other,
}

impl Skill {
    pub const ALL: [Skill; 7] = [
        Skill::Brewing,
        Skill::Cooking,
        Skill::Crafting,
        Skill::Enchantment,
        Skill::Firemake,
        Skill::Fishing,
        Skill::Forging,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Skill::Brewing => "Brewing",
            Skill::Cooking => "Cooking",
            Skill::Crafting => "Crafting",
            Skill::Enchantment => "Enchantment",
            Skill::Firemake => "Firemaking",
            Skill::Fishing => "Fishing",
            Skill::Forging => "Forging",
            Skill::Other => "Other",
        }
    }
}

/// `https://flatmmo.com/data/monsters.json`
#[derive(Debug, Clone, Deserialize)]
pub struct Monster {
    pub name: String,
    #[serde(default)]
    pub weakness: Option<String>,
    #[serde(default)]
    pub drops: Vec<Drop>,
    #[serde(default)]
    pub defence: i64,
    #[serde(default)]
    pub magic_defence: i64,
    #[serde(default)]
    pub hp: i64,
    #[serde(default)]
    pub accuracy: i64,
    #[serde(default)]
    pub max_hit: i64,
    #[serde(default)]
    pub collection_log: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Drop {
    pub item: String,
    #[serde(default = "one")]
    pub min: u32,
    #[serde(default = "one")]
    pub max: u32,
    /// Observed semantics: a roll threshold, where 0 means "always drops"
    /// and e.g. 99 means roughly a 1-in-100 chance.
    #[serde(default)]
    pub chance: f64,
    #[serde(default)]
    pub unique: bool,
}

impl Drop {
    /// Human description of the drop rate: "always" or "1/N".
    pub fn rate_label(&self) -> String {
        if self.chance <= 0.0 {
            "always".to_string()
        } else {
            format!("1/{}", (self.chance + 1.0).round() as i64)
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Buy,
    Sell,
}

/// One live order from `market.flatmmo.com/market/listing/all/`.
#[derive(Debug, Clone, Deserialize)]
pub struct Order {
    pub item_name: String,
    pub item_price: i64,
    pub direction: Direction,
    #[serde(default)]
    pub available: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct OrderBook {
    #[serde(default)]
    pub orders: Vec<Order>,
}

/// One row from the per-item history endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct HistoryRow {
    pub item_name: String,
    pub item_price: i64,
    #[serde(default)]
    pub item_amount: i64,
    #[serde(default)]
    pub item_amount_sold: i64,
    pub direction: Direction,
    #[serde(default)]
    pub status: String,
    pub completed_on: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct HistoryResponse {
    #[serde(default)]
    pub history: Vec<HistoryRow>,
}

/// snake_case API key -> "Title Case" display name.
pub fn pretty_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for (i, part) in raw.split('_').enumerate() {
        if i > 0 {
            out.push(' ');
        }
        let mut chars = part.chars();
        if let Some(c) = chars.next() {
            out.extend(c.to_uppercase());
            out.push_str(chars.as_str());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_name_basic() {
        assert_eq!(pretty_name("iron_sword"), "Iron Sword");
        assert_eq!(pretty_name("stardust"), "Stardust");
        assert_eq!(pretty_name(""), "");
    }

    #[test]
    fn parses_real_item_shape() {
        let json = r#"{"name":"silver_gloves","description":"A armour.","max_stack":100,"price":285,"tradable":true}"#;
        let item: Item = serde_json::from_str(json).unwrap();
        assert_eq!(item.name, "silver_gloves");
        assert!(item.tradable);
    }

    #[test]
    fn parses_unknown_skill() {
        let json = r#"{"item":"x","amount":1,"level":5,"materials":[],"skill":"alchemy","mapKey":"x","label":"X"}"#;
        let recipe: Recipe = serde_json::from_str(json).unwrap();
        assert_eq!(recipe.skill, Skill::Other);
    }

    #[test]
    fn drop_rate_labels() {
        let always = Drop {
            item: "bones".into(),
            min: 1,
            max: 1,
            chance: 0.0,
            unique: false,
        };
        let rare = Drop {
            item: "gem".into(),
            min: 1,
            max: 1,
            chance: 99.0,
            unique: true,
        };
        assert_eq!(always.rate_label(), "always");
        assert_eq!(rare.rate_label(), "1/100");
    }
}
