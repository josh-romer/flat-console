//! Live-market intelligence derived from successive order-book snapshots.
//!
//! The API exposes no order IDs and no event stream, so the feed is
//! synthesized by diffing snapshots keyed on (item, direction, price).
//! Quantity drops at a price level are overwhelmingly fills; full
//! disappearances are ambiguous (filled or cancelled) and labelled "closed".

use std::collections::{HashMap, VecDeque};

use chrono::{DateTime, Local, NaiveDate, Utc};

use crate::models::{Direction, HistoryRow, OrderBook};

#[derive(Debug, Clone, PartialEq)]
pub enum MarketEventKind {
    Posted {
        price: i64,
        qty: i64,
    },
    Closed {
        price: i64,
        qty: i64,
    },
    /// Quantity decreased at the same price level — a (partial) fill.
    Filled {
        price: i64,
        qty: i64,
    },
    BestPriceMove {
        from: i64,
        to: i64,
    },
    /// A completed trade from the per-item history endpoint (used to seed
    /// the feed with the last few days of activity).
    Trade {
        price: i64,
        qty: i64,
    },
}

#[derive(Debug, Clone)]
pub struct MarketEvent {
    pub item: String,
    pub direction: Direction,
    pub kind: MarketEventKind,
    pub at_clock: DateTime<Local>,
    /// The source only provided a calendar date (the scraped global trades
    /// table) — ages render as "today"/"Nd" instead of fake hours.
    pub date_only: bool,
}

impl MarketEvent {
    pub fn age_label(&self) -> String {
        if self.date_only {
            let days = (Local::now().date_naive() - self.at_clock.date_naive()).num_days();
            if days <= 0 {
                "today".into()
            } else {
                format!("{days}d")
            }
        } else {
            age_label(self.at_clock)
        }
    }
}

/// Compact "how long ago" label: 42s, 7m, 3h, 2d.
pub fn age_label(at: DateTime<Local>) -> String {
    let secs = (Local::now() - at).num_seconds().max(0) as u64;
    if secs < 60 {
        format!("{secs}s")
    } else if secs < 3600 {
        format!("{}m", secs / 60)
    } else if secs < 86_400 {
        format!("{}h", secs / 3600)
    } else {
        format!("{}d", secs / 86_400)
    }
}

/// A completed trade reconstructed from history rows. Every fill produces a
/// buy-side and a sell-side row; only the sell side is kept so each trade
/// appears once.
#[derive(Debug, Clone)]
pub struct Trade {
    pub item: String,
    pub price: i64,
    pub qty: i64,
    pub at: DateTime<Utc>,
}

/// Trades in `rows`, newest first.
pub fn trades_from_history(rows: &[HistoryRow]) -> Vec<Trade> {
    let mut trades: Vec<Trade> = rows
        .iter()
        .filter(|r| r.direction == Direction::Sell && r.item_amount_sold > 0)
        .map(|r| Trade {
            item: r.item_name.clone(),
            price: r.item_price,
            qty: r.item_amount_sold,
            at: r.completed_on,
        })
        .collect();
    trades.sort_by_key(|t| std::cmp::Reverse(t.at));
    trades
}

/// One row of the global "Recent trades" table scraped from
/// `market/listing/all/view/`. The timestamp is a calendar date only.
#[derive(Debug, Clone, PartialEq)]
pub struct PageTrade {
    pub item: String,
    pub qty: i64,
    pub price: i64,
    pub date: NaiveDate,
}

/// Extract the global "Recent trades" table from the market view page.
/// The API exposes no global trade feed; this server-rendered table is the
/// only source. Tolerant forward scan — malformed rows are skipped, and an
/// unrecognizable page yields an empty list rather than an error.
pub fn parse_recent_trades(html: &str) -> Vec<PageTrade> {
    fn between<'a>(hay: &'a str, start: &str, end: &str) -> Option<&'a str> {
        let s = hay.find(start)? + start.len();
        let e = hay[s..].find(end)? + s;
        Some(&hay[s..e])
    }
    fn number(text: &str) -> Option<i64> {
        let digits: String = text.chars().filter(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    }

    let Some(section_start) = html.find("id=\"tab-trades\"") else {
        return Vec::new();
    };
    let mut trades = Vec::new();
    for row in html[section_start..].split("<tr>").skip(1) {
        let Some(item) = between(row, "alt=\"", "\"") else {
            continue;
        };
        let Some(date) = between(row, "class=\"ts\">", "<")
            .and_then(|d| NaiveDate::parse_from_str(d.trim(), "%Y-%m-%d").ok())
        else {
            continue;
        };
        // Quantity is the first plain <td> after the item cell.
        let Some(qty) = row
            .find("</div></td>")
            .map(|i| &row[i..])
            .and_then(|rest| between(rest, "<td>", "</td>"))
            .and_then(number)
        else {
            continue;
        };
        let Some(price) = between(row, "class=\"price\">", "<").and_then(number) else {
            continue;
        };
        trades.push(PageTrade {
            item: item.to_string(),
            qty,
            price,
            date,
        });
    }
    trades
}

/// Diff two snapshots into market events. Order of returned events:
/// fills first, then posts, then closures, then best-price moves.
pub fn diff_books(prev: &OrderBook, next: &OrderBook) -> Vec<MarketEvent> {
    let clock = Local::now();
    let stamp = |item: &str, direction: Direction, kind: MarketEventKind| MarketEvent {
        item: item.to_string(),
        direction,
        kind,
        at_clock: clock,
        date_only: false,
    };

    type Level<'a> = (&'a str, Direction, i64);
    fn index(book: &OrderBook) -> HashMap<Level<'_>, i64> {
        let mut map: HashMap<Level<'_>, i64> = HashMap::new();
        for o in &book.orders {
            *map.entry((o.item_name.as_str(), o.direction, o.item_price))
                .or_default() += o.available;
        }
        map
    }
    let before = index(prev);
    let after = index(next);

    let mut fills = Vec::new();
    let mut posts = Vec::new();
    let mut closes = Vec::new();

    for (&(item, dir, price), &qty) in &after {
        match before.get(&(item, dir, price)) {
            None => posts.push(stamp(item, dir, MarketEventKind::Posted { price, qty })),
            Some(&old) if qty < old => fills.push(stamp(
                item,
                dir,
                MarketEventKind::Filled {
                    price,
                    qty: old - qty,
                },
            )),
            Some(&old) if qty > old => {
                // More quantity at an existing level: someone posted on top.
                posts.push(stamp(
                    item,
                    dir,
                    MarketEventKind::Posted {
                        price,
                        qty: qty - old,
                    },
                ))
            }
            _ => {}
        }
    }
    for (&(item, dir, price), &qty) in &before {
        if !after.contains_key(&(item, dir, price)) {
            closes.push(stamp(item, dir, MarketEventKind::Closed { price, qty }));
        }
    }

    let mut moves = Vec::new();
    let best_of = |book: &OrderBook| -> HashMap<(String, Direction), i64> {
        let mut best: HashMap<(String, Direction), i64> = HashMap::new();
        for o in &book.orders {
            let key = (o.item_name.clone(), o.direction);
            let entry = best.entry(key).or_insert(o.item_price);
            match o.direction {
                Direction::Buy => *entry = (*entry).max(o.item_price),
                Direction::Sell => *entry = (*entry).min(o.item_price),
            }
        }
        best
    };
    let best_before = best_of(prev);
    let best_after = best_of(next);
    for ((item, dir), &to) in &best_after {
        if let Some(&from) = best_before.get(&(item.clone(), *dir)) {
            if from != to {
                moves.push(stamp(
                    item,
                    *dir,
                    MarketEventKind::BestPriceMove { from, to },
                ));
            }
        }
    }

    let mut events = fills;
    events.extend(posts);
    events.extend(closes);
    events.extend(moves);
    events
}

/// Rolling per-poll aggregates that drive the dashboard sparklines and the
/// buy/sell pressure gauge.
#[derive(Debug, Default)]
pub struct TrendSeries {
    pub buy_value: VecDeque<u64>,
    pub sell_value: VecDeque<u64>,
    pub buy_count: VecDeque<u64>,
    pub sell_count: VecDeque<u64>,
}

const TREND_CAP: usize = 240;

impl TrendSeries {
    pub fn sample(&mut self, book: &OrderBook) {
        let mut bv = 0u64;
        let mut sv = 0u64;
        let mut bc = 0u64;
        let mut sc = 0u64;
        for o in &book.orders {
            let value = (o.item_price.max(0) as u64).saturating_mul(o.available.max(0) as u64);
            match o.direction {
                Direction::Buy => {
                    bv = bv.saturating_add(value);
                    bc += 1;
                }
                Direction::Sell => {
                    sv = sv.saturating_add(value);
                    sc += 1;
                }
            }
        }
        for (series, v) in [
            (&mut self.buy_value, bv),
            (&mut self.sell_value, sv),
            (&mut self.buy_count, bc),
            (&mut self.sell_count, sc),
        ] {
            series.push_back(v);
            if series.len() > TREND_CAP {
                series.pop_front();
            }
        }
    }

    /// Share of open order value on the buy side, if any orders exist.
    pub fn buy_pressure(&self) -> Option<f64> {
        let b = *self.buy_value.back()? as f64;
        let s = *self.sell_value.back()? as f64;
        let total = b + s;
        if total <= 0.0 {
            None
        } else {
            Some(b / total)
        }
    }
}

/// Best-price movement of one (item, direction) over the session.
#[derive(Debug, Clone, Copy)]
pub struct Mover {
    pub first: i64,
    pub last: i64,
}

impl Mover {
    pub fn pct(&self) -> f64 {
        if self.first == 0 {
            0.0
        } else {
            (self.last - self.first) as f64 / self.first as f64 * 100.0
        }
    }
}

pub fn update_movers(movers: &mut HashMap<(String, Direction), Mover>, book: &OrderBook) {
    let mut best: HashMap<(String, Direction), i64> = HashMap::new();
    for o in &book.orders {
        let key = (o.item_name.clone(), o.direction);
        let entry = best.entry(key).or_insert(o.item_price);
        match o.direction {
            Direction::Buy => *entry = (*entry).max(o.item_price),
            Direction::Sell => *entry = (*entry).min(o.item_price),
        }
    }
    for (key, price) in best {
        movers
            .entry(key)
            .and_modify(|m| m.last = price)
            .or_insert(Mover {
                first: price,
                last: price,
            });
    }
}

/// Movers sorted by |percent change|, biggest first, zero-change excluded.
pub fn top_movers(
    movers: &HashMap<(String, Direction), Mover>,
    limit: usize,
) -> Vec<(&(String, Direction), &Mover)> {
    let mut entries: Vec<_> = movers.iter().filter(|(_, m)| m.first != m.last).collect();
    entries.sort_by(|a, b| {
        b.1.pct()
            .abs()
            .partial_cmp(&a.1.pct().abs())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    entries.truncate(limit);
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Order;
    use chrono::TimeZone;

    #[test]
    fn trades_keep_sell_side_only_newest_first() {
        let at = |h| chrono::Utc.with_ymd_and_hms(2026, 6, 8, h, 0, 0).unwrap();
        let row = |dir, price, sold, hour| HistoryRow {
            item_name: "logs".into(),
            item_price: price,
            item_amount: sold,
            item_amount_sold: sold,
            direction: dir,
            status: "active".into(),
            completed_on: at(hour),
        };
        let rows = vec![
            row(Direction::Sell, 10, 5, 1),
            row(Direction::Buy, 10, 5, 1), // pair of the above: dropped
            row(Direction::Sell, 12, 3, 9),
            row(Direction::Sell, 11, 0, 5), // unfilled: dropped
        ];
        let trades = trades_from_history(&rows);
        assert_eq!(trades.len(), 2);
        assert_eq!(trades[0].price, 12, "newest first");
        assert_eq!(trades[1].price, 10);
    }

    #[test]
    fn parses_recent_trades_from_real_markup() {
        // Captured from market.flatmmo.com/market/listing/all/view/.
        let html = include_str!("../tests/fixtures/recent-trades-snippet.html");
        let trades = parse_recent_trades(html);
        assert!(trades.len() >= 5, "got {} trades", trades.len());
        let first = &trades[0];
        assert_eq!(first.item, "noctyrix_gloves");
        assert_eq!(first.qty, 8);
        assert_eq!(first.price, 30_000);
        assert_eq!(first.date, NaiveDate::from_ymd_opt(2026, 6, 10).unwrap());
        // A bond traded at 5m: commas in both qty and price parse.
        assert!(trades
            .iter()
            .any(|t| t.item == "bond" && t.price == 5_000_000 && t.qty == 1));
    }

    #[test]
    fn parser_tolerates_garbage() {
        assert!(parse_recent_trades("<html>nothing here</html>").is_empty());
        assert!(parse_recent_trades("id=\"tab-trades\"<tr>broken row").is_empty());
    }

    fn order(item: &str, price: i64, dir: Direction, qty: i64) -> Order {
        Order {
            item_name: item.into(),
            item_price: price,
            direction: dir,
            available: qty,
        }
    }

    fn book(orders: Vec<Order>) -> OrderBook {
        OrderBook { orders }
    }

    #[test]
    fn diff_detects_posts_fills_closes() {
        let prev = book(vec![
            order("logs", 3, Direction::Buy, 100),
            order("logs", 5, Direction::Sell, 50),
            order("bones", 7, Direction::Sell, 10),
        ]);
        let next = book(vec![
            order("logs", 3, Direction::Buy, 60),  // partial fill (-40)
            order("logs", 5, Direction::Sell, 50), // unchanged
            order("iron_bar", 12, Direction::Sell, 5), // new post
                                                   // bones gone -> closed
        ]);
        let events = diff_books(&prev, &next);
        assert!(events
            .iter()
            .any(|e| e.item == "logs"
                && matches!(e.kind, MarketEventKind::Filled { price: 3, qty: 40 })));
        assert!(events.iter().any(|e| e.item == "iron_bar"
            && matches!(e.kind, MarketEventKind::Posted { price: 12, qty: 5 })));
        assert!(events.iter().any(|e| e.item == "bones"
            && matches!(e.kind, MarketEventKind::Closed { price: 7, qty: 10 })));
        // Unchanged level emits nothing.
        assert_eq!(events.iter().filter(|e| e.item == "logs").count(), 1);
    }

    #[test]
    fn diff_detects_best_price_moves() {
        let prev = book(vec![
            order("gold_bar", 80, Direction::Sell, 5),
            order("gold_bar", 90, Direction::Sell, 5),
        ]);
        let next = book(vec![order("gold_bar", 90, Direction::Sell, 5)]);
        let events = diff_books(&prev, &next);
        assert!(events
            .iter()
            .any(|e| matches!(e.kind, MarketEventKind::BestPriceMove { from: 80, to: 90 })));
    }

    #[test]
    fn trend_pressure() {
        let mut trend = TrendSeries::default();
        trend.sample(&book(vec![
            order("x", 10, Direction::Buy, 6),  // 60 value
            order("x", 10, Direction::Sell, 4), // 40 value
        ]));
        let p = trend.buy_pressure().unwrap();
        assert!((p - 0.6).abs() < 1e-9);
    }

    #[test]
    fn movers_track_session_extremes() {
        let mut movers = HashMap::new();
        update_movers(
            &mut movers,
            &book(vec![order("x", 100, Direction::Sell, 1)]),
        );
        update_movers(
            &mut movers,
            &book(vec![order("x", 120, Direction::Sell, 1)]),
        );
        let top = top_movers(&movers, 5);
        assert_eq!(top.len(), 1);
        assert!((top[0].1.pct() - 20.0).abs() < 1e-9);
    }
}
