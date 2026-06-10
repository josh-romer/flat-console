//! Background fetch executor: the single chokepoint between the app and the
//! FlatMMO API.
//!
//! Politeness invariants live here and only here: one HTTP client, at most
//! two concurrent requests, 250ms minimum spacing between request starts, a
//! descriptive User-Agent, and read-through disk caching with
//! stale-if-error. Identical in-flight requests are coalesced upstream by
//! the reducer and again here as a backstop.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use flat_console_core::endpoints::Hosts;
use flat_console_core::event::{
    AppEvent, FetchError, FetchRequest, FetchResult, Freshness, Snapshot, StaticKind, StaticPayload,
};
use flat_console_core::models::{HistoryResponse, Item, Monster, OrderBook, Recipe};
use tokio::sync::mpsc;

use crate::cache::{CacheHit, DiskCache, Ttl};

const USER_AGENT: &str = concat!(
    "flat-console/",
    env!("CARGO_PKG_VERSION"),
    " (unofficial FlatMMO market TUI; heavily cached and rate-limited; contact: jromer94@gmail.com)"
);

const MIN_REQUEST_SPACING: Duration = Duration::from_millis(250);
const STATIC_TTL: Ttl = Ttl::Secs(24 * 60 * 60);
const ORDERS_TTL: Ttl = Ttl::Secs(30);
const HISTORY_TODAY_TTL: Ttl = Ttl::Secs(10 * 60);
const RECENT_TRADES_TTL: Ttl = Ttl::Secs(10 * 60);

pub struct ApiClient {
    http: reqwest::Client,
    permits: tokio::sync::Semaphore,
    pacer: tokio::sync::Mutex<Instant>,
    cache: DiskCache,
    hosts: Hosts,
}

struct Fetched {
    bytes: Vec<u8>,
    freshness: Freshness,
    age_secs: Option<u64>,
}

impl ApiClient {
    pub fn new(cache: DiskCache) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(10))
            .build()
            .expect("reqwest client");
        ApiClient {
            http,
            permits: tokio::sync::Semaphore::new(2),
            pacer: tokio::sync::Mutex::new(Instant::now() - MIN_REQUEST_SPACING),
            cache,
            hosts: Hosts::native(),
        }
    }

    /// Read-through fetch: fresh cache wins, otherwise network, with stale
    /// cache served on network failure.
    async fn get(
        &self,
        url: &str,
        cache_key: &str,
        ttl: Ttl,
        force: bool,
    ) -> Result<Fetched, FetchError> {
        let cached = self.cache.load(cache_key, ttl);
        if !force {
            if let CacheHit::Fresh(bytes, age) = cached {
                return Ok(Fetched {
                    bytes,
                    freshness: Freshness::Fresh,
                    age_secs: Some(age),
                });
            }
        }

        match self.get_network(url).await {
            Ok(bytes) => {
                let _ = self.cache.save(cache_key, &bytes);
                Ok(Fetched {
                    bytes,
                    freshness: Freshness::Fresh,
                    age_secs: Some(0),
                })
            }
            Err(err) => {
                // Stale-if-error: any cached copy beats an error screen.
                match self.cache.load(cache_key, ttl) {
                    CacheHit::Fresh(bytes, age) => Ok(Fetched {
                        bytes,
                        freshness: Freshness::Stale,
                        age_secs: Some(age),
                    }),
                    CacheHit::Stale(bytes, age) => Ok(Fetched {
                        bytes,
                        freshness: Freshness::Stale,
                        age_secs: age,
                    }),
                    CacheHit::Miss => Err(err),
                }
            }
        }
    }

    async fn get_network(&self, url: &str) -> Result<Vec<u8>, FetchError> {
        let _permit = self
            .permits
            .acquire()
            .await
            .map_err(|_| FetchError("client shut down".into()))?;
        {
            // Enforce minimum spacing between request *starts*.
            let mut last = self.pacer.lock().await;
            let wait = MIN_REQUEST_SPACING.saturating_sub(last.elapsed());
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            *last = Instant::now();
        }
        let response = self
            .http
            .get(url)
            .send()
            .await
            .map_err(|e| FetchError(humanize(&e)))?;
        if !response.status().is_success() {
            return Err(FetchError(format!("HTTP {}", response.status().as_u16())));
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|e| FetchError(humanize(&e)))?;
        Ok(bytes.to_vec())
    }

    async fn execute(&self, request: FetchRequest) -> FetchResult {
        match request {
            FetchRequest::Static(kind) => {
                let (url, key) = match kind {
                    StaticKind::Items => (self.hosts.items_json(), "static/items.json"),
                    StaticKind::Recipes => (self.hosts.recipes_json(), "static/make-items.json"),
                    StaticKind::Monsters => (self.hosts.monsters_json(), "static/monsters.json"),
                };
                let result = self
                    .get(&url, key, STATIC_TTL, false)
                    .await
                    .and_then(|fetched| {
                        let payload = match kind {
                            StaticKind::Items => {
                                serde_json::from_slice::<Vec<Item>>(&fetched.bytes)
                                    .map(StaticPayload::Items)
                            }
                            StaticKind::Recipes => {
                                serde_json::from_slice::<Vec<Recipe>>(&fetched.bytes)
                                    .map(StaticPayload::Recipes)
                            }
                            StaticKind::Monsters => {
                                serde_json::from_slice::<Vec<Monster>>(&fetched.bytes)
                                    .map(StaticPayload::Monsters)
                            }
                        }
                        .map_err(|e| FetchError(format!("decode: {e}")))?;
                        Ok(Snapshot {
                            data: payload,
                            freshness: fetched.freshness,
                            age_secs: fetched.age_secs,
                        })
                    });
                FetchResult::Static { kind, result }
            }
            FetchRequest::OrderBook { force } => {
                let url = self.hosts.order_book_all();
                let result = self
                    .get(&url, "orders/all.json", ORDERS_TTL, force)
                    .await
                    .and_then(|fetched| {
                        let book = serde_json::from_slice::<OrderBook>(&fetched.bytes)
                            .map_err(|e| FetchError(format!("decode: {e}")))?;
                        Ok(Snapshot {
                            data: book,
                            freshness: fetched.freshness,
                            age_secs: fetched.age_secs,
                        })
                    });
                FetchResult::OrderBook(result)
            }
            FetchRequest::History {
                item,
                start,
                end,
                force,
            } => {
                let url = self.hosts.history(&item, start, end);
                let key = format!("history/{item}/{start}_{end}.json");
                // Windows that ended before today never change.
                let ttl = if end < chrono::Local::now().date_naive() {
                    Ttl::Forever
                } else {
                    HISTORY_TODAY_TTL
                };
                let result = self.get(&url, &key, ttl, force).await.and_then(|fetched| {
                    let response = serde_json::from_slice::<HistoryResponse>(&fetched.bytes)
                        .map_err(|e| FetchError(format!("decode: {e}")))?;
                    Ok(Snapshot {
                        data: response.history,
                        freshness: fetched.freshness,
                        age_secs: fetched.age_secs,
                    })
                });
                FetchResult::History {
                    item,
                    start,
                    end,
                    result,
                }
            }
            FetchRequest::RecentTrades => {
                let url = self.hosts.market_view_all();
                let result = self
                    .get(&url, "orders/all-view.html", RECENT_TRADES_TTL, false)
                    .await
                    .map(|fetched| {
                        let html = String::from_utf8_lossy(&fetched.bytes);
                        Snapshot {
                            data: flat_console_core::market::parse_recent_trades(&html),
                            freshness: fetched.freshness,
                            age_secs: fetched.age_secs,
                        }
                    });
                FetchResult::RecentTrades(result)
            }
            FetchRequest::Image(key) => {
                let url = self.hosts.image(&key);
                let cache_key = format!("images/{}", key.url_path());
                let result = self
                    .get(&url, &cache_key, Ttl::Forever, false)
                    .await
                    .map(|fetched| fetched.bytes);
                FetchResult::Image { key, result }
            }
        }
    }
}

fn humanize(err: &reqwest::Error) -> String {
    if err.is_timeout() {
        "request timed out".into()
    } else if err.is_connect() {
        "connection failed (offline?)".into()
    } else {
        format!("network error: {err}")
    }
}

/// Drains fetch requests forever; each request runs on its own task so a
/// slow image never blocks the order-book poll. Concurrency is bounded by
/// the client's semaphore, duplicates by the in-flight set.
pub async fn run(
    client: Arc<ApiClient>,
    mut requests: mpsc::UnboundedReceiver<FetchRequest>,
    events: mpsc::UnboundedSender<AppEvent>,
) {
    let in_flight: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    while let Some(request) = requests.recv().await {
        let key = request.coalesce_key();
        if !in_flight
            .lock()
            .expect("in_flight lock")
            .insert(key.clone())
        {
            continue;
        }
        let client = Arc::clone(&client);
        let events = events.clone();
        let in_flight = Arc::clone(&in_flight);
        tokio::spawn(async move {
            let result = client.execute(request).await;
            in_flight.lock().expect("in_flight lock").remove(&key);
            let _ = events.send(AppEvent::Fetch(result));
        });
    }
}
