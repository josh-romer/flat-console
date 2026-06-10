//! Item detail page: image + flavor + trading stats + price chart +
//! order book + cross-links (crafting materials, used-in, drop sources).

use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, ItemDetailState, LinkKind};
use crate::event::{FetchRequest, ImageKey};
use crate::models::pretty_name;
use crate::ui::browser::truncate;
use crate::ui::sprite::ImageRenderer;
use crate::ui::{chart, theme};

pub fn draw_item_detail(
    app: &mut App,
    state: &ItemDetailState,
    f: &mut Frame,
    area: Rect,
    images: &mut dyn ImageRenderer,
) {
    let icons = app.icons;
    let name = state.name.as_str();
    let title = Line::from(vec![
        Span::styled(format!(" {} ", icons.items_tab), theme::accent()),
        Span::styled(pretty_name(name), Style::new().fg(theme::TEXT).bold()),
        Span::styled(
            format!("  [{}] ", state.range.label()),
            Style::new().fg(theme::INFO),
        ),
    ]);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::accent())
        .title(title)
        .title_bottom(
            Line::from(Span::styled(
                " Esc back · [ ] range · j/k links · Enter follow · r refresh ",
                theme::muted(),
            ))
            .right_aligned(),
        );
    let inner = block.inner(area);
    f.render_widget(block, area);

    let [header_area, chart_area, lower_area] = Layout::vertical([
        Constraint::Length(8),
        Constraint::Min(8),
        Constraint::Length(9),
    ])
    .areas(inner);

    draw_header(app, state, f, header_area, images);

    // Chart over the fetched history window.
    let (start, end) = state.range.window(app.today());
    let history_key = FetchRequest::History {
        item: name.to_string(),
        start,
        end,
        force: false,
    }
    .coalesce_key();
    let loading = app.loading.contains(&history_key);
    let buckets = app
        .store
        .histories
        .get(name)
        .map(|h| chart::bucket_history(&h.rows, start, end))
        .unwrap_or_default();
    chart::draw_price_chart(f, chart_area.inner(Margin::new(1, 0)), &buckets, loading);

    let [book_area, trades_area, links_area] = Layout::horizontal([
        Constraint::Percentage(28),
        Constraint::Percentage(30),
        Constraint::Percentage(42),
    ])
    .areas(lower_area);
    draw_order_book(app, name, f, book_area);
    draw_trades(app, name, f, trades_area);
    draw_links(app, state, f, links_area);
}

/// Latest completed trades from the fetched history window.
fn draw_trades(app: &App, name: &str, f: &mut Frame, area: Rect) {
    let icons = app.icons;
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::muted())
        .title(Line::from(" Recent Trades ").style(theme::muted()));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let trades = app
        .store
        .histories
        .get(name)
        .map(|entry| crate::market::trades_from_history(&entry.rows))
        .unwrap_or_default();

    if trades.is_empty() {
        let message = if app.loading.is_empty() {
            " no trades in this window"
        } else {
            " fetching…"
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme::muted()))),
            inner,
        );
        return;
    }

    let lines: Vec<Line> = trades
        .iter()
        .take(inner.height as usize)
        .map(|trade| {
            let age = crate::market::age_label(trade.at.with_timezone(&chrono::Local));
            Line::from(vec![
                Span::styled(format!(" {age:>4} ago  "), theme::muted()),
                Span::styled(
                    format!("{} {}", theme::fmt_coins(trade.price), icons.coin),
                    Style::new().fg(theme::GOLD),
                ),
                Span::styled(format!("  ×{}", trade.qty), Style::new().fg(theme::TEXT)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_header(
    app: &mut App,
    state: &ItemDetailState,
    f: &mut Frame,
    area: Rect,
    images: &mut dyn ImageRenderer,
) {
    let icons = app.icons;
    let name = state.name.as_str();
    let [image_area, info_area] =
        Layout::horizontal([Constraint::Length(18), Constraint::Min(0)]).areas(area);

    let key = ImageKey::Item(name.to_string());
    images.render(
        &key,
        app.sprites.sprite(&key),
        image_area.inner(Margin::new(1, 0)),
        f.buffer_mut(),
    );

    let Some(item) = app.store.item(name) else {
        return;
    };
    let (bid, ask) = app.store.orders.best(name);

    let mut lines: Vec<Line> = Vec::new();
    if !item.description.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("\u{201c}{}\u{201d}", item.description),
            Style::new().fg(theme::MUTED).italic(),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(vec![
        Span::styled("NPC ", theme::muted()),
        Span::styled(
            format!("{} {}", theme::fmt_coins(item.price), icons.coin),
            Style::new().fg(theme::GOLD),
        ),
        Span::styled(format!("  ·  stack {}", item.max_stack), theme::muted()),
        Span::styled(
            if item.tradable {
                "  ·  tradable"
            } else {
                "  ·  untradable"
            },
            theme::muted(),
        ),
    ]));

    let bid_price = bid.map(|o| o.item_price);
    let ask_price = ask.map(|o| o.item_price);
    let spread = match (bid_price, ask_price) {
        (Some(b), Some(a)) if b > 0 => {
            let diff = a - b;
            format!(
                "  ·  spread {} ({:.1}%)",
                theme::fmt_coins(diff),
                diff as f64 / b as f64 * 100.0
            )
        }
        _ => String::new(),
    };
    lines.push(Line::from(vec![
        Span::styled(format!("{} bid ", icons.buy), Style::new().fg(theme::BUY)),
        Span::styled(
            bid.map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
                .unwrap_or_else(|| "—".into()),
            Style::new().fg(theme::TEXT),
        ),
        Span::styled(
            format!("   {} ask ", icons.sell),
            Style::new().fg(theme::SELL),
        ),
        Span::styled(
            ask.map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
                .unwrap_or_else(|| "—".into()),
            Style::new().fg(theme::TEXT),
        ),
        Span::styled(spread, theme::muted()),
    ]));

    let (start, end) = state.range.window(app.today());
    if let Some(entry) = app.store.histories.get(name) {
        let buckets = chart::bucket_history(&entry.rows, start, end);
        if let Some(s) = chart::stats(&buckets) {
            lines.push(Line::from(vec![
                Span::styled(format!("{}: ", state.range.label()), theme::muted()),
                Span::styled(
                    format!("min {} ", theme::fmt_coins(s.min)),
                    Style::new().fg(theme::TEXT),
                ),
                Span::styled(
                    format!("max {} ", theme::fmt_coins(s.max)),
                    Style::new().fg(theme::TEXT),
                ),
                Span::styled(
                    format!("avg {} ", theme::fmt_coins(s.avg.round() as i64)),
                    Style::new().fg(theme::TEXT),
                ),
                Span::styled(
                    format!("vol {}", theme::fmt_coins(s.volume as i64)),
                    Style::new().fg(theme::INFO),
                ),
            ]));
        }
    }

    f.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }),
        info_area.inner(Margin::new(1, 0)),
    );
}

fn draw_order_book(app: &App, name: &str, f: &mut Frame, area: Rect) {
    let icons = app.icons;
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::muted())
        .title(Line::from(" Order Book ").style(theme::muted()));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    match app.store.orders.by_item.get(name) {
        Some(orders) if !(orders.buys.is_empty() && orders.sells.is_empty()) => {
            let levels = |list: &[crate::models::Order]| -> String {
                list.iter()
                    .take(3)
                    .map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
                    .collect::<Vec<_>>()
                    .join("  ")
            };
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} BUY  ", icons.buy),
                    Style::new().fg(theme::BUY).bold(),
                ),
                Span::styled(levels(&orders.buys), Style::new().fg(theme::TEXT)),
            ]));
            lines.push(Line::default());
            lines.push(Line::from(vec![
                Span::styled(
                    format!(" {} SELL ", icons.sell),
                    Style::new().fg(theme::SELL).bold(),
                ),
                Span::styled(levels(&orders.sells), Style::new().fg(theme::TEXT)),
            ]));
        }
        _ => lines.push(Line::from(Span::styled(" no live orders", theme::muted()))),
    }
    if let Some(age) = app.store.orders.age_secs() {
        lines.push(Line::default());
        lines.push(Line::from(Span::styled(
            format!(" as of {age}s ago"),
            theme::muted(),
        )));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}

fn draw_links(app: &App, state: &ItemDetailState, f: &mut Frame, area: Rect) {
    let icons = app.icons;
    let links = app.item_links(&state.name);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::muted())
        .title(Line::from(" Crafting & Sources ").style(theme::muted()));
    let inner = block.inner(area);
    f.render_widget(block, area);

    if links.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                " not craftable, not a material, no drop sources",
                theme::muted(),
            ))),
            inner,
        );
        return;
    }

    let sel = state.link_sel.min(links.len() - 1);
    let height = inner.height as usize;
    let off = sel.saturating_sub(height.saturating_sub(1));
    let width = inner.width as usize;
    let lines: Vec<Line> = links
        .iter()
        .enumerate()
        .skip(off)
        .take(height)
        .map(|(i, (kind, label, _))| {
            let (icon, prefix, color) = match kind {
                LinkKind::Material => (icons.craftable, "made with", theme::INFO),
                LinkKind::UsedIn => (icons.crafting, "used in", theme::WARN),
                LinkKind::DroppedBy => (icons.drop, "dropped by", theme::MAGIC),
            };
            let marker = if i == sel { "▌" } else { " " };
            let style = if i == sel {
                theme::selected_row().fg(theme::TEXT)
            } else {
                Style::new().fg(theme::TEXT)
            };
            let text = format!("{icon} {prefix}: {label}");
            Line::from(vec![
                Span::styled(marker, theme::accent()),
                Span::styled(truncate(&text, width.saturating_sub(2)), style.fg(color)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}
