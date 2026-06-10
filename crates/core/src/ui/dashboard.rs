//! Live market dashboard: btop-style overview of order flow.
//!
//! Pressure gauge + open-value sparklines + top movers + an event feed
//! synthesized from successive order-book snapshots.

use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Gauge, Paragraph, Sparkline};
use ratatui::Frame;

use crate::app::App;
use crate::market::{top_movers, MarketEventKind};
use crate::models::{pretty_name, Direction};
use crate::ui::browser::truncate;
use crate::ui::theme;

pub fn draw_dashboard(app: &mut App, f: &mut Frame, area: Rect) {
    let [top_area, bottom_area] =
        Layout::vertical([Constraint::Length(6), Constraint::Min(0)]).areas(area);
    let [gauge_area, trend_area] =
        Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
            .areas(top_area);
    let [movers_area, feed_area] =
        Layout::horizontal([Constraint::Percentage(42), Constraint::Percentage(58)])
            .areas(bottom_area);

    draw_pressure(app, f, gauge_area);
    draw_trend(app, f, trend_area);
    draw_movers(app, f, movers_area);
    draw_feed(app, f, feed_area);
}

fn panel(title: String) -> Block<'static> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::muted())
        .title(Line::from(title).style(theme::muted()))
}

fn draw_pressure(app: &App, f: &mut Frame, area: Rect) {
    let block = panel(" Pressure ".into());
    let inner = block.inner(area);
    f.render_widget(block, area);

    match app.dashboard.trend.buy_pressure() {
        Some(ratio) => {
            let [gauge_area, label_area] =
                Layout::vertical([Constraint::Length(1), Constraint::Min(0)])
                    .areas(inner.inner(Margin::new(1, 1)));
            let gauge = Gauge::default()
                .ratio(ratio)
                .label(Span::styled(
                    format!("buy {:.0}%", ratio * 100.0),
                    Style::new().fg(theme::BG).bold(),
                ))
                .gauge_style(Style::new().fg(theme::BUY).bg(theme::SELL));
            f.render_widget(gauge, gauge_area);
            let buy = app.dashboard.trend.buy_value.back().copied().unwrap_or(0);
            let sell = app.dashboard.trend.sell_value.back().copied().unwrap_or(0);
            f.render_widget(
                Paragraph::new(Line::from(vec![
                    Span::styled(
                        format!("{} {} buy", app.icons.buy, theme::fmt_coins(buy as i64)),
                        Style::new().fg(theme::BUY),
                    ),
                    Span::styled("  ·  ", theme::muted()),
                    Span::styled(
                        format!("{} {} sell", app.icons.sell, theme::fmt_coins(sell as i64)),
                        Style::new().fg(theme::SELL),
                    ),
                    Span::styled("  open value", theme::muted()),
                ])),
                label_area,
            );
        }
        None => {
            f.render_widget(
                Paragraph::new(Line::from(Span::styled(
                    "collecting first snapshot…",
                    theme::muted(),
                )))
                .centered(),
                inner,
            );
        }
    }
}

fn draw_trend(app: &App, f: &mut Frame, area: Rect) {
    let samples = app.dashboard.trend.buy_value.len();
    let span_label = {
        let secs = samples as u64 * app.dashboard.poll_secs;
        if secs < 120 {
            format!("{secs}s")
        } else if secs < 7200 {
            format!("{}m", secs / 60)
        } else {
            format!("{:.1}h", secs as f64 / 3600.0)
        }
    };
    let block = panel(format!(" Open Value ({span_label}) "));
    let inner = block.inner(area);
    f.render_widget(block, area);
    if samples == 0 {
        return;
    }

    let [buy_area, sell_area] =
        Layout::vertical([Constraint::Length(2), Constraint::Length(2)]).areas(inner);
    let buy: Vec<u64> = app.dashboard.trend.buy_value.iter().copied().collect();
    let sell: Vec<u64> = app.dashboard.trend.sell_value.iter().copied().collect();

    let row = |f: &mut Frame, area: Rect, label: &str, data: &[u64], color| {
        let [label_area, spark_area] =
            Layout::horizontal([Constraint::Length(6), Constraint::Min(0)]).areas(area);
        f.render_widget(
            Paragraph::new(Span::styled(format!("{label:>5} "), theme::muted())),
            label_area,
        );
        f.render_widget(
            Sparkline::default()
                .data(data)
                .style(Style::new().fg(color)),
            spark_area,
        );
    };
    row(f, buy_area, "buy", &buy, theme::BUY);
    row(f, sell_area, "sell", &sell, theme::SELL);
}

fn draw_movers(app: &App, f: &mut Frame, area: Rect) {
    let block = panel(" Top Movers (session) ".into());
    let inner = block.inner(area);
    f.render_widget(block, area);

    let movers = top_movers(&app.dashboard.movers, inner.height as usize);
    if movers.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "no best-price moves yet",
                theme::muted(),
            )))
            .centered(),
            inner,
        );
        return;
    }

    let width = inner.width as usize;
    let lines: Vec<Line> = movers
        .iter()
        .map(|((item, direction), mover)| {
            let pct = mover.pct();
            let (icon, color) = if pct > 0.0 {
                (app.icons.trend_up, theme::BUY)
            } else {
                (app.icons.trend_down, theme::SELL)
            };
            let name = truncate(&pretty_name(item), width.saturating_sub(26));
            let dir = match direction {
                Direction::Buy => Span::styled("bid", Style::new().fg(theme::BUY)),
                Direction::Sell => Span::styled("ask", Style::new().fg(theme::SELL)),
            };
            Line::from(vec![
                Span::styled(format!(" {icon} "), Style::new().fg(color)),
                Span::styled(format!("{name:<18}"), Style::new().fg(theme::TEXT)),
                dir,
                Span::styled(format!(" {pct:+.0}%  "), Style::new().fg(color)),
                Span::styled(
                    format!(
                        "{} → {}",
                        theme::fmt_coins(mover.first),
                        theme::fmt_coins(mover.last)
                    ),
                    theme::muted(),
                ),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_feed(app: &mut App, f: &mut Frame, area: Rect) {
    let icons = app.icons;
    let status = if app.dashboard.paused {
        " paused (p resumes) ".to_string()
    } else {
        let next = match app.dashboard.last_poll {
            Some(t) => app
                .dashboard
                .poll_secs
                .saturating_sub(t.elapsed().as_secs()),
            None => 0,
        };
        format!(" poll {}s · next {}s ", app.dashboard.poll_secs, next)
    };
    let block = panel(" Feed ".into())
        .title_bottom(Line::from(Span::styled(status, theme::muted())).right_aligned());
    let inner = block.inner(area);
    f.render_widget(block, area);

    if app.dashboard.feed.is_empty() {
        let message = if app.dashboard.polls <= 1 {
            "watching the market — events appear after the next poll"
        } else {
            "no market activity between the last polls"
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme::muted()))).centered(),
            inner,
        );
        return;
    }

    let height = inner.height as usize;
    let sel = app.dashboard.feed_sel;
    let off = match sel {
        Some(s) if s >= height => s + 1 - height,
        _ => 0,
    };
    let width = inner.width as usize;

    let lines: Vec<Line> = app
        .dashboard
        .feed
        .iter()
        .enumerate()
        .skip(off)
        .take(height)
        .map(|(i, event)| {
            let selected = sel == Some(i);
            let marker = if selected { "▌" } else { " " };
            let row_style = if selected {
                theme::selected_row().fg(theme::TEXT)
            } else {
                Style::new().fg(theme::TEXT)
            };
            // Trades are two-sided; they get a neutral marker instead of a
            // buy/sell arrow.
            let (dir_icon, dir_color) = if matches!(event.kind, MarketEventKind::Trade { .. }) {
                ("⇆", theme::GOLD)
            } else {
                let color = theme::direction_color(event.direction);
                let icon = match event.direction {
                    Direction::Buy => icons.buy,
                    Direction::Sell => icons.sell,
                };
                (icon, color)
            };
            let (verb, detail) = match &event.kind {
                MarketEventKind::Posted { price, qty } => (
                    "posted",
                    format!("{} {} ×{}", theme::fmt_coins(*price), icons.coin, qty),
                ),
                MarketEventKind::Filled { price, qty } => (
                    "filled?",
                    format!("{} {} ×{}", theme::fmt_coins(*price), icons.coin, qty),
                ),
                MarketEventKind::Closed { price, qty } => (
                    "closed",
                    format!("{} {} ×{}", theme::fmt_coins(*price), icons.coin, qty),
                ),
                MarketEventKind::BestPriceMove { from, to } => (
                    "price",
                    format!(
                        "{} → {} {}",
                        theme::fmt_coins(*from),
                        theme::fmt_coins(*to),
                        icons.coin
                    ),
                ),
                MarketEventKind::Trade { price, qty } => (
                    "trade",
                    format!("{} {} ×{}", theme::fmt_coins(*price), icons.coin, qty),
                ),
            };
            let name = truncate(&pretty_name(&event.item), width.saturating_sub(32));
            Line::from(vec![
                Span::styled(marker, theme::accent()),
                Span::styled(format!("{:>5} ", event.age_label()), theme::muted()),
                Span::styled(format!("{dir_icon} "), Style::new().fg(dir_color)),
                Span::styled(format!("{verb:<8}"), Style::new().fg(dir_color)),
                Span::styled(format!("{name:<18}"), row_style),
                Span::styled(format!(" {detail}"), Style::new().fg(theme::GOLD)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}
