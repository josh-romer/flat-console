//! Fuzzy search across items and monsters, powered by nucleo-matcher.
//!
//! ~1000 haystack entries: re-matching synchronously on every keystroke is
//! microseconds — no background matcher engine needed.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher};

use crate::models::pretty_name;
use crate::store::DataStore;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HitKind {
    Item,
    Monster,
}

#[derive(Debug, Clone)]
pub struct SearchEntry {
    pub kind: HitKind,
    /// Raw snake_case API name.
    pub name: String,
    /// Display name matched against.
    pub pretty: String,
}

pub struct SearchIndex {
    pub entries: Vec<SearchEntry>,
    matcher: Matcher,
}

struct Hay<'a>(usize, &'a str);

impl AsRef<str> for Hay<'_> {
    fn as_ref(&self) -> &str {
        self.1
    }
}

impl SearchIndex {
    pub fn build(store: &DataStore) -> Self {
        let mut entries = Vec::with_capacity(store.items.len() + store.monsters.len());
        for item in &store.items {
            entries.push(SearchEntry {
                kind: HitKind::Item,
                name: item.name.clone(),
                pretty: pretty_name(&item.name),
            });
        }
        for monster in &store.monsters {
            entries.push(SearchEntry {
                kind: HitKind::Monster,
                name: monster.name.clone(),
                pretty: pretty_name(&monster.name),
            });
        }
        SearchIndex {
            entries,
            matcher: Matcher::new(Config::DEFAULT),
        }
    }

    /// Entry indices with scores, best first. Empty query lists everything.
    pub fn query(&mut self, query: &str) -> Vec<(usize, u32)> {
        if query.trim().is_empty() {
            return (0..self.entries.len()).map(|i| (i, 0)).collect();
        }
        let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
        let hits = pattern.match_list(
            self.entries
                .iter()
                .enumerate()
                .map(|(i, e)| Hay(i, &e.pretty)),
            &mut self.matcher,
        );
        let mut hits: Vec<(usize, u32)> = hits
            .into_iter()
            .map(|(hay, score)| (hay.0, score))
            .collect();
        // nucleo scores don't penalize haystack length, so an exact "Stardust"
        // ties "Large Stardust Potion". Break ties toward shorter names.
        hits.sort_by(|&(a, sa), &(b, sb)| {
            sb.cmp(&sa)
                .then_with(|| {
                    self.entries[a]
                        .pretty
                        .len()
                        .cmp(&self.entries[b].pretty.len())
                })
                .then_with(|| self.entries[a].pretty.cmp(&self.entries[b].pretty))
        });
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Snapshot, StaticKind, StaticPayload};
    use crate::models::Item;

    #[test]
    fn fuzzy_finds_abbreviations() {
        let mut store = DataStore::new();
        let items = ["iron_sword", "iron_bar", "gold_ring", "stardust"]
            .iter()
            .map(|n| Item {
                name: n.to_string(),
                description: String::new(),
                max_stack: 1,
                price: 1,
                tradable: true,
            })
            .collect();
        store.apply_static(
            StaticKind::Items,
            Ok(Snapshot::fresh(StaticPayload::Items(items))),
        );
        let mut index = SearchIndex::build(&store);
        let hits = index.query("irn swd");
        assert!(!hits.is_empty());
        assert_eq!(index.entries[hits[0].0].name, "iron_sword");
    }
}

#[cfg(test)]
mod ranking {
    use super::*;
    use crate::event::{Snapshot, StaticKind, StaticPayload};
    use crate::models::Item;

    #[test]
    fn exact_match_outranks_longer_names_with_equal_score() {
        let mut store = DataStore::new();
        let items = ["large_stardust_potion", "stardust", "stardust_potion"]
            .iter()
            .map(|n| Item {
                name: n.to_string(),
                description: String::new(),
                max_stack: 1,
                price: 1,
                tradable: true,
            })
            .collect();
        store.apply_static(
            StaticKind::Items,
            Ok(Snapshot::fresh(StaticPayload::Items(items))),
        );
        let mut index = SearchIndex::build(&store);
        let hits = index.query("stardust");
        assert_eq!(index.entries[hits[0].0].name, "stardust");
    }
}
