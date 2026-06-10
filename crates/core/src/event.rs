//! Platform-neutral event and fetch plumbing.
//!
//! The native binary feeds these from tokio tasks; the web binary feeds them
//! from browser callbacks. Core never touches a socket or the filesystem —
//! it only describes what it wants (`FetchRequest`) and consumes what it gets
//! (`FetchResult`).

use chrono::NaiveDate;

use crate::keys::Key;
use crate::market::PageTrade;
use crate::models::{HistoryRow, Item, Monster, OrderBook, Recipe};

#[derive(Debug)]
pub enum AppEvent {
    Key(Key),
    Resize(u16, u16),
    /// ~250ms heartbeat: drives spinners, debounce expiry and poll scheduling.
    Tick,
    Fetch(FetchResult),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ImageKey {
    Item(String),
    Monster(String),
}

impl ImageKey {
    pub fn name(&self) -> &str {
        match self {
            ImageKey::Item(n) | ImageKey::Monster(n) => n,
        }
    }

    /// Path below the images base (native `flatmmo.com/images`, web `/api/img`).
    pub fn url_path(&self) -> String {
        match self {
            ImageKey::Item(n) => format!("items/{n}.png"),
            ImageKey::Monster(n) => format!("npcs/{n}_stand1.png"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaticKind {
    Items,
    Recipes,
    Monsters,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FetchRequest {
    Static(StaticKind),
    OrderBook {
        force: bool,
    },
    History {
        item: String,
        start: NaiveDate,
        end: NaiveDate,
        force: bool,
    },
    /// The global "Recent trades" table scraped from the market view page.
    RecentTrades,
    Image(ImageKey),
}

impl FetchRequest {
    /// Coalescing key: identical in-flight work is deduplicated on this,
    /// ignoring `force` so a forced refresh joins an ongoing fetch.
    pub fn coalesce_key(&self) -> String {
        match self {
            FetchRequest::Static(kind) => format!("static:{kind:?}"),
            FetchRequest::OrderBook { .. } => "orders".to_string(),
            FetchRequest::History {
                item, start, end, ..
            } => {
                format!("history:{item}:{start}:{end}")
            }
            FetchRequest::RecentTrades => "recent-trades".to_string(),
            FetchRequest::Image(key) => format!("image:{}", key.url_path()),
        }
    }
}

/// How trustworthy a piece of data is. `Stale` means it was served from a
/// cache after the network failed or the TTL lapsed — show it, but badge it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Stale,
}

#[derive(Debug, Clone)]
pub struct Snapshot<T> {
    pub data: T,
    pub freshness: Freshness,
    /// Age of the underlying cache entry, when known.
    pub age_secs: Option<u64>,
}

impl<T> Snapshot<T> {
    pub fn fresh(data: T) -> Self {
        Snapshot {
            data,
            freshness: Freshness::Fresh,
            age_secs: Some(0),
        }
    }

    pub fn stale(data: T, age_secs: Option<u64>) -> Self {
        Snapshot {
            data,
            freshness: Freshness::Stale,
            age_secs,
        }
    }
}

/// Platform-agnostic fetch failure: carries a display string only, so core
/// never depends on reqwest/gloo error types.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{0}")]
pub struct FetchError(pub String);

#[derive(Debug)]
pub enum StaticPayload {
    Items(Vec<Item>),
    Recipes(Vec<Recipe>),
    Monsters(Vec<Monster>),
}

#[derive(Debug)]
pub enum FetchResult {
    Static {
        kind: StaticKind,
        result: Result<Snapshot<StaticPayload>, FetchError>,
    },
    OrderBook(Result<Snapshot<OrderBook>, FetchError>),
    History {
        item: String,
        start: NaiveDate,
        end: NaiveDate,
        result: Result<Snapshot<Vec<HistoryRow>>, FetchError>,
    },
    RecentTrades(Result<Snapshot<Vec<PageTrade>>, FetchError>),
    Image {
        key: ImageKey,
        result: Result<Vec<u8>, FetchError>,
    },
}
