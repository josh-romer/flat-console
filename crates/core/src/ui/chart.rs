//! Price-history bucketing and the braille chart for item detail pages.

use chrono::{Local, NaiveDate};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, Chart, Dataset, GraphType, Paragraph, Sparkline};
use ratatui::Frame;

use crate::models::{Direction, HistoryRow};
use crate::ui::theme;

#[derive(Debug, Clone)]
pub struct DayBucket {
    pub date: NaiveDate,
    pub buy_vwap: Option<f64>,
    pub sell_vwap: Option<f64>,
    /// Units traded that day (sell-side fills; buy-side used when the sell
    /// side is absent so a one-sided feed still shows volume).
    pub volume: u64,
}

#[derive(Debug, Clone, Copy)]
pub struct HistoryStats {
    pub min: i64,
    pub max: i64,
    pub avg: f64,
    pub last: i64,
    pub volume: u64,
}

/// One bucket per local-date day in `[start, end]`, inclusive.
pub fn bucket_history(rows: &[HistoryRow], start: NaiveDate, end: NaiveDate) -> Vec<DayBucket> {
    let days = (end - start).num_days();
    if days < 0 {
        return Vec::new();
    }
    let mut buckets: Vec<DayBucket> = (0..=days)
        .map(|d| DayBucket {
            date: start + chrono::Duration::days(d),
            buy_vwap: None,
            sell_vwap: None,
            volume: 0,
        })
        .collect();

    #[derive(Default, Clone)]
    struct Acc {
        buy_value: f64,
        buy_qty: f64,
        sell_value: f64,
        sell_qty: f64,
    }
    let mut accs = vec![Acc::default(); buckets.len()];

    for row in rows {
        if row.item_amount_sold <= 0 {
            continue; // unfilled order, not a trade
        }
        let date = row.completed_on.with_timezone(&Local).date_naive();
        let Ok(idx) = usize::try_from((date - start).num_days()) else {
            continue;
        };
        if idx >= buckets.len() {
            continue;
        }
        let qty = row.item_amount_sold as f64;
        let value = row.item_price as f64 * qty;
        match row.direction {
            Direction::Buy => {
                accs[idx].buy_value += value;
                accs[idx].buy_qty += qty;
            }
            Direction::Sell => {
                accs[idx].sell_value += value;
                accs[idx].sell_qty += qty;
            }
        }
    }

    for (bucket, acc) in buckets.iter_mut().zip(&accs) {
        if acc.buy_qty > 0.0 {
            bucket.buy_vwap = Some(acc.buy_value / acc.buy_qty);
        }
        if acc.sell_qty > 0.0 {
            bucket.sell_vwap = Some(acc.sell_value / acc.sell_qty);
        }
        bucket.volume = if acc.sell_qty > 0.0 {
            acc.sell_qty as u64
        } else {
            acc.buy_qty as u64
        };
    }
    buckets
}

pub fn stats(buckets: &[DayBucket]) -> Option<HistoryStats> {
    let mut min = i64::MAX;
    let mut max = i64::MIN;
    let mut sum = 0.0;
    let mut n = 0u64;
    let mut last = None;
    let mut volume = 0u64;
    for bucket in buckets {
        for price in [bucket.buy_vwap, bucket.sell_vwap].into_iter().flatten() {
            min = min.min(price.round() as i64);
            max = max.max(price.round() as i64);
            sum += price;
            n += 1;
            last = Some(price.round() as i64);
        }
        volume += bucket.volume;
    }
    if n == 0 {
        return None;
    }
    Some(HistoryStats {
        min,
        max,
        avg: sum / n as f64,
        last: last.unwrap_or(0),
        volume,
    })
}

/// Price lines + volume sparkline. Shows a placeholder when there isn't
/// enough data to chart.
pub fn draw_price_chart(f: &mut Frame, area: Rect, buckets: &[DayBucket], loading: bool) {
    let [chart_area, volume_area] =
        Layout::vertical([Constraint::Min(5), Constraint::Length(2)]).areas(area);

    let buy_points: Vec<(f64, f64)> = buckets
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.buy_vwap.map(|p| (i as f64, p)))
        .collect();
    let sell_points: Vec<(f64, f64)> = buckets
        .iter()
        .enumerate()
        .filter_map(|(i, b)| b.sell_vwap.map(|p| (i as f64, p)))
        .collect();

    let point_count = buy_points.len().max(sell_points.len());
    if point_count < 2 {
        let message = if loading {
            "fetching trade history…"
        } else {
            "not enough trade history to chart"
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme::muted()))).centered(),
            chart_area,
        );
        return;
    }

    let prices: Vec<f64> = buy_points
        .iter()
        .chain(&sell_points)
        .map(|&(_, p)| p)
        .collect();
    let mut y_min = prices.iter().copied().fold(f64::INFINITY, f64::min);
    let mut y_max = prices.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    // Degenerate-bounds guard: flat series still gets a visible band.
    let pad = ((y_max - y_min) * 0.05).max(1.0);
    y_min = (y_min - pad).max(0.0);
    y_max += pad;

    let x_max = (buckets.len().saturating_sub(1)).max(1) as f64;
    let x_labels: Vec<Span> = label_dates(buckets)
        .into_iter()
        .map(|d| Span::styled(d.format("%b %d").to_string(), theme::muted()))
        .collect();
    let y_labels: Vec<Span> = [y_min, (y_min + y_max) / 2.0, y_max]
        .iter()
        .map(|v| Span::styled(theme::fmt_coins(v.round() as i64), theme::muted()))
        .collect();

    let datasets = vec![
        Dataset::default()
            .name("sell")
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(theme::SELL))
            .data(&sell_points),
        Dataset::default()
            .name("buy")
            .marker(Marker::Braille)
            .graph_type(GraphType::Line)
            .style(Style::new().fg(theme::BUY))
            .data(&buy_points),
    ];
    let chart = Chart::new(datasets)
        .block(Block::new())
        .x_axis(
            Axis::default()
                .bounds([0.0, x_max])
                .labels(x_labels)
                .style(theme::muted()),
        )
        .y_axis(
            Axis::default()
                .bounds([y_min, y_max])
                .labels(y_labels)
                .style(theme::muted()),
        );
    f.render_widget(chart, chart_area);

    let volumes: Vec<u64> = buckets.iter().map(|b| b.volume).collect();
    let total: u64 = volumes.iter().sum();
    if total > 0 {
        let spark = Sparkline::default()
            .data(&volumes)
            .style(Style::new().fg(theme::INFO));
        let [label_area, spark_area] =
            Layout::horizontal([Constraint::Length(4), Constraint::Min(0)]).areas(volume_area);
        f.render_widget(
            Paragraph::new(Span::styled("vol", theme::muted())),
            label_area,
        );
        f.render_widget(spark, spark_area);
    }
}

/// Up to four representative dates across the bucket span.
fn label_dates(buckets: &[DayBucket]) -> Vec<NaiveDate> {
    match buckets.len() {
        0 => Vec::new(),
        1 => vec![buckets[0].date],
        len => {
            let count = 4.min(len);
            (0..count)
                .map(|i| buckets[i * (len - 1) / (count - 1)].date)
                .collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{TimeZone, Utc};

    fn row(price: i64, sold: i64, dir: Direction, day: u32) -> HistoryRow {
        HistoryRow {
            item_name: "x".into(),
            item_price: price,
            item_amount: sold,
            item_amount_sold: sold,
            direction: dir,
            status: "active".into(),
            completed_on: Utc.with_ymd_and_hms(2026, 6, day, 12, 0, 0).unwrap(),
        }
    }

    #[test]
    fn buckets_compute_daily_vwap() {
        let start = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 6, 7).unwrap();
        let rows = vec![
            row(10, 100, Direction::Sell, 3),
            row(20, 100, Direction::Sell, 3),
            row(5, 50, Direction::Buy, 3),
            row(7, 1, Direction::Sell, 5),
        ];
        let buckets = bucket_history(&rows, start, end);
        assert_eq!(buckets.len(), 7);
        let day3 = &buckets[2];
        assert_eq!(day3.sell_vwap, Some(15.0));
        assert_eq!(day3.buy_vwap, Some(5.0));
        assert_eq!(day3.volume, 200);
        let s = stats(&buckets).unwrap();
        assert_eq!(s.min, 5);
        assert_eq!(s.max, 15);
        assert_eq!(s.volume, 201);
    }

    #[test]
    fn unfilled_orders_are_ignored() {
        let start = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let end = NaiveDate::from_ymd_opt(2026, 6, 2).unwrap();
        let mut r = row(10, 0, Direction::Sell, 1);
        r.item_amount = 500;
        let buckets = bucket_history(&[r], start, end);
        assert!(stats(&buckets).is_none());
    }
}
