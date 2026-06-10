//! Canonical in-memory datasets plus every derived index the UI reads from.
//!
//! Datasets arrive independently (`apply_static`) so one failing parse only
//! degrades itself; indices are rebuilt on each arrival — trivial at this
//! scale (~870 items, ~370 recipes, ~110 monsters).

use std::collections::HashMap;

use chrono::NaiveDate;
use web_time::Instant;

use crate::event::{FetchError, Freshness, Snapshot, StaticKind, StaticPayload};
use crate::models::{Direction, HistoryRow, Item, Monster, Order, OrderBook, Recipe, Skill};

#[derive(Debug, Clone, Default)]
pub enum LoadStatus {
    #[default]
    Pending,
    Loaded(Freshness),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CategoryKind {
    All,
    Skill(Skill),
    Drops,
    Materials,
    Untradable,
}

#[derive(Debug, Clone)]
pub struct Category {
    pub kind: CategoryKind,
    pub label: &'static str,
    /// Indices into `DataStore::items`.
    pub members: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct Tier {
    pub label: &'static str,
    /// Indices into `DataStore::monsters`.
    pub members: Vec<usize>,
}

/// Live orders for one item, split and sorted for direct display:
/// buys descending (best bid first), sells ascending (best ask first).
#[derive(Debug, Clone, Default)]
pub struct ItemOrders {
    pub buys: Vec<Order>,
    pub sells: Vec<Order>,
}

#[derive(Debug, Default)]
pub struct OrderState {
    pub book: Option<OrderBook>,
    pub by_item: HashMap<String, ItemOrders>,
    pub freshness: Option<Freshness>,
    pub fetched_at: Option<Instant>,
    /// Age the snapshot already had when it arrived (stale cache data).
    pub data_age_at_fetch: Option<u64>,
    pub error: Option<String>,
}

impl OrderState {
    pub fn apply(&mut self, snap: Snapshot<OrderBook>) {
        let mut by_item: HashMap<String, ItemOrders> = HashMap::new();
        for order in &snap.data.orders {
            let entry = by_item.entry(order.item_name.clone()).or_default();
            match order.direction {
                Direction::Buy => entry.buys.push(order.clone()),
                Direction::Sell => entry.sells.push(order.clone()),
            }
        }
        for orders in by_item.values_mut() {
            orders.buys.sort_by_key(|o| std::cmp::Reverse(o.item_price));
            orders.sells.sort_by_key(|o| o.item_price);
        }
        self.by_item = by_item;
        self.book = Some(snap.data);
        self.freshness = Some(snap.freshness);
        self.fetched_at = Some(Instant::now());
        self.data_age_at_fetch = snap.age_secs;
        self.error = None;
    }

    /// (best bid, best ask) for an item.
    pub fn best(&self, item: &str) -> (Option<&Order>, Option<&Order>) {
        match self.by_item.get(item) {
            Some(o) => (o.buys.first(), o.sells.first()),
            None => (None, None),
        }
    }

    pub fn age_secs(&self) -> Option<u64> {
        self.fetched_at.map(|t| t.elapsed().as_secs())
    }

    /// Real age of the displayed data: time since apply plus whatever age
    /// the snapshot already carried (relevant for stale-cache fallbacks).
    pub fn data_age_secs(&self) -> Option<u64> {
        let since_apply = self.age_secs()?;
        Some(since_apply + self.data_age_at_fetch.unwrap_or(0))
    }
}

#[derive(Debug, Clone)]
pub struct HistoryEntry {
    pub start: NaiveDate,
    pub end: NaiveDate,
    pub rows: Vec<HistoryRow>,
    pub freshness: Freshness,
    pub fetched_at: Instant,
}

impl HistoryEntry {
    pub fn covers(&self, start: NaiveDate, end: NaiveDate) -> bool {
        self.start <= start && self.end >= end
    }
}

#[derive(Default)]
pub struct DataStore {
    pub items: Vec<Item>,
    pub item_by_name: HashMap<String, usize>,
    pub monsters: Vec<Monster>,
    pub monster_by_name: HashMap<String, usize>,
    pub recipes: Vec<Recipe>,

    /// item name -> recipes (indices) that *produce* it.
    pub crafted_by: HashMap<String, Vec<usize>>,
    /// item name -> recipes (indices) that *consume* it as a material.
    pub used_in: HashMap<String, Vec<usize>>,
    /// item name -> (monster index, drop index) pairs.
    pub dropped_by: HashMap<String, Vec<(usize, usize)>>,

    pub categories: Vec<Category>,
    pub tiers: Vec<Tier>,

    pub orders: OrderState,
    pub histories: HashMap<String, HistoryEntry>,

    pub items_status: LoadStatus,
    pub recipes_status: LoadStatus,
    pub monsters_status: LoadStatus,
}

impl DataStore {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn apply_static(
        &mut self,
        kind: StaticKind,
        result: Result<Snapshot<StaticPayload>, FetchError>,
    ) {
        match result {
            Ok(snap) => {
                let freshness = snap.freshness;
                match snap.data {
                    StaticPayload::Items(mut items) => {
                        items.sort_by(|a, b| a.name.cmp(&b.name));
                        self.items = items;
                        self.items_status = LoadStatus::Loaded(freshness);
                    }
                    StaticPayload::Recipes(recipes) => {
                        self.recipes = recipes;
                        self.recipes_status = LoadStatus::Loaded(freshness);
                    }
                    StaticPayload::Monsters(mut monsters) => {
                        monsters.sort_by(|a, b| a.name.cmp(&b.name));
                        self.monsters = monsters;
                        self.monsters_status = LoadStatus::Loaded(freshness);
                    }
                }
                self.rebuild_indices();
            }
            Err(err) => {
                let status = LoadStatus::Failed(err.to_string());
                match kind {
                    StaticKind::Items => self.items_status = status,
                    StaticKind::Recipes => self.recipes_status = status,
                    StaticKind::Monsters => self.monsters_status = status,
                }
            }
        }
    }

    pub fn statics_ready(&self) -> bool {
        !self.items.is_empty()
    }

    pub fn item(&self, name: &str) -> Option<&Item> {
        self.item_by_name.get(name).map(|&i| &self.items[i])
    }

    pub fn monster(&self, name: &str) -> Option<&Monster> {
        self.monster_by_name.get(name).map(|&i| &self.monsters[i])
    }

    fn rebuild_indices(&mut self) {
        self.item_by_name = self
            .items
            .iter()
            .enumerate()
            .map(|(i, it)| (it.name.clone(), i))
            .collect();
        self.monster_by_name = self
            .monsters
            .iter()
            .enumerate()
            .map(|(i, m)| (m.name.clone(), i))
            .collect();

        self.crafted_by.clear();
        self.used_in.clear();
        for (ri, recipe) in self.recipes.iter().enumerate() {
            self.crafted_by
                .entry(recipe.item.clone())
                .or_default()
                .push(ri);
            for mat in &recipe.materials {
                self.used_in.entry(mat.item.clone()).or_default().push(ri);
            }
        }

        self.dropped_by.clear();
        for (mi, monster) in self.monsters.iter().enumerate() {
            for (di, drop) in monster.drops.iter().enumerate() {
                self.dropped_by
                    .entry(drop.item.clone())
                    .or_default()
                    .push((mi, di));
            }
        }

        self.rebuild_categories();
        self.rebuild_tiers();
    }

    fn rebuild_categories(&mut self) {
        let mut categories = vec![Category {
            kind: CategoryKind::All,
            label: "All",
            members: (0..self.items.len()).collect(),
        }];

        for skill in Skill::ALL {
            let members: Vec<usize> = self
                .items
                .iter()
                .enumerate()
                .filter(|(_, it)| {
                    self.crafted_by
                        .get(&it.name)
                        .is_some_and(|rs| rs.iter().any(|&ri| self.recipes[ri].skill == skill))
                })
                .map(|(i, _)| i)
                .collect();
            if !members.is_empty() {
                categories.push(Category {
                    kind: CategoryKind::Skill(skill),
                    label: skill.label(),
                    members,
                });
            }
        }

        let drops: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| self.dropped_by.contains_key(&it.name))
            .map(|(i, _)| i)
            .collect();
        if !drops.is_empty() {
            categories.push(Category {
                kind: CategoryKind::Drops,
                label: "Drops",
                members: drops,
            });
        }

        let materials: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| self.used_in.contains_key(&it.name))
            .map(|(i, _)| i)
            .collect();
        if !materials.is_empty() {
            categories.push(Category {
                kind: CategoryKind::Materials,
                label: "Materials",
                members: materials,
            });
        }

        let untradable: Vec<usize> = self
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| !it.tradable)
            .map(|(i, _)| i)
            .collect();
        if !untradable.is_empty() {
            categories.push(Category {
                kind: CategoryKind::Untradable,
                label: "Untradable",
                members: untradable,
            });
        }

        self.categories = categories;
    }

    fn rebuild_tiers(&mut self) {
        let bucket = |hp: i64| -> usize {
            if hp < 50 {
                1
            } else if hp < 150 {
                2
            } else if hp < 400 {
                3
            } else if hp < 1000 {
                4
            } else {
                5
            }
        };
        let labels = ["All", "Easy", "Medium", "Hard", "Elite", "Boss"];
        let mut members: Vec<Vec<usize>> = vec![Vec::new(); labels.len()];
        for (i, m) in self.monsters.iter().enumerate() {
            members[0].push(i);
            members[bucket(m.hp)].push(i);
        }
        self.tiers = labels
            .iter()
            .zip(members)
            .filter(|(i, m)| **i == "All" || !m.is_empty())
            .map(|(label, members)| Tier { label, members })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Drop, Material};

    fn item(name: &str, tradable: bool) -> Item {
        Item {
            name: name.into(),
            description: String::new(),
            max_stack: 1,
            price: 10,
            tradable,
        }
    }

    fn store_with_fixtures() -> DataStore {
        let mut store = DataStore::new();
        store.apply_static(
            StaticKind::Items,
            Ok(Snapshot::fresh(StaticPayload::Items(vec![
                item("iron_sword", true),
                item("iron_bar", true),
                item("bones", false),
            ]))),
        );
        store.apply_static(
            StaticKind::Recipes,
            Ok(Snapshot::fresh(StaticPayload::Recipes(vec![Recipe {
                item: "iron_sword".into(),
                amount: 1,
                level: 10,
                materials: vec![Material {
                    item: "iron_bar".into(),
                    amount: 2,
                }],
                skill: Skill::Forging,
                map_key: None,
                label: None,
            }]))),
        );
        store.apply_static(
            StaticKind::Monsters,
            Ok(Snapshot::fresh(StaticPayload::Monsters(vec![Monster {
                name: "goblin".into(),
                weakness: None,
                drops: vec![Drop {
                    item: "iron_sword".into(),
                    min: 1,
                    max: 1,
                    chance: 39.0,
                    unique: false,
                }],
                defence: 1,
                magic_defence: 0,
                hp: 30,
                accuracy: 5,
                max_hit: 3,
                collection_log: None,
            }]))),
        );
        store
    }

    #[test]
    fn indices_link_recipes_and_drops() {
        let store = store_with_fixtures();
        let sword_recipes = &store.crafted_by["iron_sword"];
        assert_eq!(store.recipes[sword_recipes[0]].skill, Skill::Forging);
        assert!(store.used_in.contains_key("iron_bar"));
        let (mi, di) = store.dropped_by["iron_sword"][0];
        assert_eq!(store.monsters[mi].name, "goblin");
        assert_eq!(store.monsters[mi].drops[di].item, "iron_sword");
    }

    #[test]
    fn categories_cover_expected_kinds() {
        let store = store_with_fixtures();
        let kinds: Vec<CategoryKind> = store.categories.iter().map(|c| c.kind).collect();
        assert!(kinds.contains(&CategoryKind::All));
        assert!(kinds.contains(&CategoryKind::Skill(Skill::Forging)));
        assert!(kinds.contains(&CategoryKind::Drops));
        assert!(kinds.contains(&CategoryKind::Materials));
        assert!(kinds.contains(&CategoryKind::Untradable));
        // "All" sorted alphabetically: bones, iron_bar, iron_sword.
        assert_eq!(store.items[0].name, "bones");
    }

    #[test]
    fn order_state_sorts_books() {
        let mut state = OrderState::default();
        let book = OrderBook {
            orders: vec![
                Order {
                    item_name: "x".into(),
                    item_price: 5,
                    direction: Direction::Buy,
                    available: 1,
                },
                Order {
                    item_name: "x".into(),
                    item_price: 9,
                    direction: Direction::Buy,
                    available: 1,
                },
                Order {
                    item_name: "x".into(),
                    item_price: 20,
                    direction: Direction::Sell,
                    available: 1,
                },
                Order {
                    item_name: "x".into(),
                    item_price: 12,
                    direction: Direction::Sell,
                    available: 1,
                },
            ],
        };
        state.apply(Snapshot::fresh(book));
        let (bid, ask) = state.best("x");
        assert_eq!(bid.unwrap().item_price, 9);
        assert_eq!(ask.unwrap().item_price, 12);
    }

    #[test]
    fn failed_dataset_degrades_alone() {
        let mut store = store_with_fixtures();
        store.apply_static(StaticKind::Monsters, Err(FetchError("boom".into())));
        assert!(matches!(store.monsters_status, LoadStatus::Failed(_)));
        // Items remain usable.
        assert!(store.statics_ready());
    }
}
