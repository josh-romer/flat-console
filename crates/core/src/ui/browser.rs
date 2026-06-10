//! The yazi-style miller-column browser shared by the Items and Monsters
//! views: categories | entries | preview.

use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, BrowserCol, View};
use crate::event::ImageKey;
use crate::models::pretty_name;
use crate::store::CategoryKind;
use crate::ui::sprite::ImageRenderer;
use crate::ui::theme;

pub fn draw_browser(app: &mut App, f: &mut Frame, area: Rect, images: &mut dyn ImageRenderer) {
    let [cats_area, entries_area, preview_area] = Layout::horizontal([
        Constraint::Percentage(22),
        Constraint::Percentage(38),
        Constraint::Percentage(40),
    ])
    .areas(area);

    draw_categories(app, f, cats_area);
    draw_entries(app, f, entries_area);
    draw_preview(app, f, preview_area, images);
}

fn column_block(title: Line<'_>, focused: bool) -> Block<'_> {
    let border_style = if focused {
        theme::accent()
    } else {
        theme::muted()
    };
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(border_style)
        .title(title)
}

fn draw_categories(app: &mut App, f: &mut Frame, area: Rect) {
    let view = app.view;
    let icons = app.icons;
    let focused = app
        .current_browser()
        .is_some_and(|b| b.focus() == BrowserCol::Categories);

    // (icon, label, count) rows.
    let rows: Vec<(&'static str, &'static str, usize)> = match view {
        View::Items => app
            .store
            .categories
            .iter()
            .map(|c| {
                let icon = match c.kind {
                    CategoryKind::All => icons.items_tab,
                    CategoryKind::Skill(s) => theme::skill_icon(icons, s),
                    CategoryKind::Drops => icons.drop,
                    CategoryKind::Materials => icons.crafting,
                    CategoryKind::Untradable => icons.offline,
                };
                (icon, c.label, c.members.len())
            })
            .collect(),
        View::Monsters => app
            .store
            .tiers
            .iter()
            .map(|t| (icons.monster, t.label, t.members.len()))
            .collect(),
        View::Market => return,
    };

    let block = column_block(Line::from(" Categories ").style(theme::muted()), focused);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let Some(browser) = app.current_browser_mut() else {
        return;
    };
    browser.cat.clamp(rows.len());
    let sel = browser.cat.sel;
    let off = browser.cat.scroll_to_fit(rows.len(), inner.height as usize);

    let width = inner.width as usize;
    let lines: Vec<Line> = rows
        .iter()
        .enumerate()
        .skip(off)
        .take(inner.height as usize)
        .map(|(i, (icon, label, count))| {
            let count = count.to_string();
            let label_width = width.saturating_sub(icon.chars().count() + count.len() + 4);
            let style = if i == sel {
                theme::selected_row().fg(theme::TEXT)
            } else {
                Style::new().fg(theme::TEXT)
            };
            let marker = if i == sel { "▌" } else { " " };
            Line::from(vec![
                Span::styled(marker, theme::accent()),
                Span::styled(format!("{icon} "), style),
                Span::styled(format!("{label:<label_width$}"), style),
                Span::styled(format!(" {count}"), theme::muted()),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_entries(app: &mut App, f: &mut Frame, area: Rect) {
    let view = app.view;
    let entries = app.filtered_entries(view);
    let focused = app
        .current_browser()
        .is_some_and(|b| b.focus() == BrowserCol::Entries);

    let title_text = match view {
        View::Items => {
            let cat = app
                .store
                .categories
                .get(app.items_browser.cat.sel)
                .map(|c| c.label)
                .unwrap_or("Items");
            match app.items_browser.market_filter.label() {
                Some(label) => format!(" {cat} ({}) · {label} ", entries.len()),
                None => format!(" {cat} ({}) ", entries.len()),
            }
        }
        View::Monsters => {
            let tier = app
                .store
                .tiers
                .get(app.monsters_browser.cat.sel)
                .map(|t| t.label)
                .unwrap_or("Monsters");
            format!(" {tier} ({}) ", entries.len())
        }
        View::Market => return,
    };

    let mut block = column_block(Line::from(title_text).style(theme::muted()), focused);
    if let Some(filter) = app.current_browser().and_then(|b| b.filter.as_ref()) {
        let cursor = if filter.editing { "▏" } else { "" };
        block = block.title_bottom(
            Line::from(vec![
                Span::styled(" /", theme::accent()),
                Span::styled(filter.text.clone(), Style::new().fg(theme::TEXT)),
                Span::styled(format!("{cursor} "), theme::accent()),
            ])
            .left_aligned(),
        );
    }
    let inner = block.inner(area);
    f.render_widget(block, area);

    if entries.is_empty() {
        let message = if app.store.statics_ready() {
            "no matches"
        } else {
            "loading…"
        };
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(message, theme::muted()))).centered(),
            inner,
        );
        return;
    }

    let Some(browser) = app.current_browser_mut() else {
        return;
    };
    browser.entry.clamp(entries.len());
    let sel = browser.entry.sel;
    let off = browser
        .entry
        .scroll_to_fit(entries.len(), inner.height as usize);

    let width = inner.width as usize;
    let lines: Vec<Line> = entries
        .iter()
        .enumerate()
        .skip(off)
        .take(inner.height as usize)
        .map(|(i, &idx)| {
            let selected = i == sel;
            let marker = if selected { "▌" } else { " " };
            let base = if selected {
                theme::selected_row().fg(theme::TEXT)
            } else {
                Style::new().fg(theme::TEXT)
            };
            match view {
                View::Items => {
                    let item = &app.store.items[idx];
                    // Live prices only (no vendor fallback): the best bid
                    // when one exists, otherwise the best ask — matching
                    // the ▲/▼ marker. Blank means no orders at all.
                    let (bid, ask) = app.store.orders.best(&item.name);
                    let price_txt = bid
                        .or(ask)
                        .map(|o| theme::fmt_coins(o.item_price))
                        .unwrap_or_default();
                    let market = if bid.is_some() {
                        Span::styled(app.icons.buy, Style::new().fg(theme::BUY))
                    } else if ask.is_some() {
                        Span::styled(app.icons.sell, Style::new().fg(theme::SELL))
                    } else {
                        Span::styled(" ", theme::muted())
                    };
                    let name = pretty_name(&item.name);
                    let name_width = width.saturating_sub(price_txt.len().max(7) + 6);
                    let name_style = if item.tradable {
                        base
                    } else {
                        base.fg(theme::MUTED)
                    };
                    Line::from(vec![
                        Span::styled(marker, theme::accent()),
                        Span::styled(
                            format!("{:<name_width$}", truncate(&name, name_width)),
                            name_style,
                        ),
                        Span::styled(format!(" {price_txt:>7}"), Style::new().fg(theme::GOLD)),
                        Span::raw(" "),
                        market,
                    ])
                }
                View::Monsters => {
                    let monster = &app.store.monsters[idx];
                    let hp = format!("{} {}", monster.hp, app.icons.heart);
                    let name = pretty_name(&monster.name);
                    let name_width = width.saturating_sub(hp.chars().count() + 3);
                    Line::from(vec![
                        Span::styled(marker, theme::accent()),
                        Span::styled(
                            format!("{:<name_width$}", truncate(&name, name_width)),
                            base,
                        ),
                        Span::styled(format!(" {hp}"), Style::new().fg(theme::SELL)),
                    ])
                }
                View::Market => unreachable!(),
            }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), inner);
}

fn draw_preview(app: &mut App, f: &mut Frame, area: Rect, images: &mut dyn ImageRenderer) {
    let block = column_block(Line::from(" Preview ").style(theme::muted()), false);
    let inner = block.inner(area);
    f.render_widget(block, area);

    let Some(name) = app.selected_entry_name() else {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled("nothing selected", theme::muted()))).centered(),
            inner,
        );
        return;
    };

    match app.view {
        View::Items => draw_item_preview(app, f, inner, &name, images),
        View::Monsters => draw_monster_preview(app, f, inner, &name, images),
        View::Market => {}
    }
}

fn image_and_body(inner: Rect, image_rows: u16) -> (Rect, Rect) {
    let [image_area, body_area] = Layout::vertical([
        Constraint::Length(image_rows.min(inner.height)),
        Constraint::Min(0),
    ])
    .areas(inner);
    (image_area, body_area)
}

fn draw_item_preview(
    app: &mut App,
    f: &mut Frame,
    inner: Rect,
    name: &str,
    images: &mut dyn ImageRenderer,
) {
    let Some(item) = app.store.item(name) else {
        return;
    };
    let icons = app.icons;
    let (image_area, body_area) = image_and_body(inner, 8);

    let key = ImageKey::Item(name.to_string());
    images.render(
        &key,
        app.sprites.sprite(&key),
        image_area.inner(Margin::new(1, 0)),
        f.buffer_mut(),
    );

    let body_inner = body_area.inner(Margin::new(1, 0));
    let width = body_inner.width.max(1) as usize;
    let height = body_inner.height as usize;

    let (bid, ask) = app.store.orders.best(name);
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        pretty_name(name),
        Style::new().fg(theme::TEXT).bold(),
    )));
    lines.push(Line::default());
    if !item.description.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("\u{201c}{}\u{201d}", item.description),
            theme::muted(),
        )));
        lines.push(Line::default());
    }
    lines.push(Line::from(vec![
        Span::styled("NPC ", theme::muted()),
        Span::styled(theme::fmt_coins(item.price), Style::new().fg(theme::GOLD)),
        Span::styled(format!(" {}", icons.coin), Style::new().fg(theme::GOLD)),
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
    let bid_txt = bid
        .map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
        .unwrap_or_else(|| "—".into());
    let ask_txt = ask
        .map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
        .unwrap_or_else(|| "—".into());
    lines.push(Line::from(vec![
        Span::styled(format!("{} bid ", icons.buy), Style::new().fg(theme::BUY)),
        Span::styled(bid_txt, Style::new().fg(theme::TEXT)),
        Span::styled(
            format!("   {} ask ", icons.sell),
            Style::new().fg(theme::SELL),
        ),
        Span::styled(ask_txt, Style::new().fg(theme::TEXT)),
    ]));

    // Estimate the rows used so far (only the flavor text wraps).
    let estimate =
        |lines: &[Line]| -> usize { lines.iter().map(|l| l.width().max(1).div_ceil(width)).sum() };
    // Reserve two rows for the trailing "Enter to open detail" hint.
    let mut remaining = height.saturating_sub(estimate(&lines)).saturating_sub(2);

    let header = |text: String| Line::from(Span::styled(text, Style::new().fg(theme::TEXT).bold()));
    let muted_row = |text: String| Line::from(Span::styled(truncate(&text, width), theme::muted()));

    // Optional sections, most market-relevant first, while space remains.
    if remaining >= 3 {
        if let Some(orders) = app.store.orders.by_item.get(name) {
            if orders.buys.len() > 1 || orders.sells.len() > 1 {
                let levels = |list: &[crate::models::Order]| -> String {
                    list.iter()
                        .take(3)
                        .map(|o| format!("{} ×{}", theme::fmt_coins(o.item_price), o.available))
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                lines.push(Line::default());
                lines.push(header("Order book".into()));
                lines.push(Line::from(vec![
                    Span::styled(format!("{} ", icons.buy), Style::new().fg(theme::BUY)),
                    Span::styled(
                        truncate(&levels(&orders.buys), width - 2),
                        Style::new().fg(theme::TEXT),
                    ),
                ]));
                lines.push(Line::from(vec![
                    Span::styled(format!("{} ", icons.sell), Style::new().fg(theme::SELL)),
                    Span::styled(
                        truncate(&levels(&orders.sells), width - 2),
                        Style::new().fg(theme::TEXT),
                    ),
                ]));
                remaining = remaining.saturating_sub(4);
            }
        }
    }

    if remaining >= 3 {
        if let Some(recipe_idxs) = app.store.crafted_by.get(name) {
            if let Some(&ri) = recipe_idxs.first() {
                let recipe = &app.store.recipes[ri];
                lines.push(Line::default());
                lines.push(header(format!(
                    "{} Recipe — {} lv {}{}",
                    theme::skill_icon(icons, recipe.skill),
                    recipe.skill.label(),
                    recipe.level,
                    if recipe.amount > 1 {
                        format!(" (makes {})", recipe.amount)
                    } else {
                        String::new()
                    },
                )));
                remaining = remaining.saturating_sub(2);
                for mat in recipe.materials.iter().take(remaining) {
                    lines.push(muted_row(format!(
                        "  {}× {}",
                        mat.amount,
                        pretty_name(&mat.item)
                    )));
                }
                remaining = remaining.saturating_sub(recipe.materials.len().min(remaining));
            }
        }
    }

    if remaining >= 3 {
        if let Some(recipe_idxs) = app.store.used_in.get(name) {
            lines.push(Line::default());
            lines.push(header(format!(
                "{} Used in ({})",
                icons.crafting,
                recipe_idxs.len()
            )));
            remaining = remaining.saturating_sub(2);
            let shown = recipe_idxs.len().min(remaining.saturating_sub(1).max(1));
            for &ri in recipe_idxs.iter().take(shown) {
                let recipe = &app.store.recipes[ri];
                lines.push(muted_row(format!(
                    "  {} · {} lv {}",
                    pretty_name(&recipe.item),
                    recipe.skill.label(),
                    recipe.level
                )));
            }
            if recipe_idxs.len() > shown {
                lines.push(muted_row(format!("  … {} more", recipe_idxs.len() - shown)));
                remaining = remaining.saturating_sub(1);
            }
            remaining = remaining.saturating_sub(shown);
        }
    }

    if remaining >= 3 {
        if let Some(drops) = app.store.dropped_by.get(name) {
            lines.push(Line::default());
            lines.push(header(format!(
                "{} Dropped by ({})",
                icons.drop,
                drops.len()
            )));
            remaining = remaining.saturating_sub(2);
            let shown = drops.len().min(remaining.saturating_sub(1).max(1));
            for &(mi, di) in drops.iter().take(shown) {
                let monster = &app.store.monsters[mi];
                let drop = &monster.drops[di];
                lines.push(muted_row(format!(
                    "  {}  {}",
                    pretty_name(&monster.name),
                    drop.rate_label()
                )));
            }
            if drops.len() > shown {
                lines.push(muted_row(format!("  … {} more", drops.len() - shown)));
                remaining = remaining.saturating_sub(1);
            }
            remaining = remaining.saturating_sub(shown);
        }
    }

    // Trades only when the history is already cached (no extra fetches).
    if remaining >= 3 {
        if let Some(entry) = app.store.histories.get(name) {
            let trades = crate::market::trades_from_history(&entry.rows);
            if !trades.is_empty() {
                lines.push(Line::default());
                lines.push(header("⇆ Recent trades".into()));
                remaining = remaining.saturating_sub(2);
                for trade in trades.iter().take(remaining) {
                    let age = crate::market::age_label(trade.at.with_timezone(&chrono::Local));
                    lines.push(Line::from(vec![
                        Span::styled(format!("  {age:>4} ago  "), theme::muted()),
                        Span::styled(theme::fmt_coins(trade.price), Style::new().fg(theme::GOLD)),
                        Span::styled(format!(" ×{}", trade.qty), theme::muted()),
                    ]));
                }
            }
        }
    }

    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        "Enter to open detail",
        theme::muted(),
    )));

    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), body_inner);
}

fn draw_monster_preview(
    app: &mut App,
    f: &mut Frame,
    inner: Rect,
    name: &str,
    images: &mut dyn ImageRenderer,
) {
    let Some(monster) = app.store.monster(name) else {
        return;
    };
    let icons = app.icons;
    let (image_area, body_area) = image_and_body(inner, 8);

    let key = ImageKey::Monster(name.to_string());
    images.render(
        &key,
        app.sprites.sprite(&key),
        image_area.inner(Margin::new(1, 0)),
        f.buffer_mut(),
    );

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(Span::styled(
        pretty_name(name),
        Style::new().fg(theme::TEXT).bold(),
    )));
    lines.push(Line::default());
    lines.push(Line::from(vec![
        Span::styled(
            format!("{} {} hp", icons.heart, monster.hp),
            Style::new().fg(theme::SELL),
        ),
        Span::styled(
            format!("   max hit {}", monster.max_hit),
            Style::new().fg(theme::TEXT),
        ),
        Span::styled(format!("   acc {}", monster.accuracy), theme::muted()),
    ]));
    lines.push(Line::from(vec![
        Span::styled(
            format!("def {}  ·  mdef {}", monster.defence, monster.magic_defence),
            theme::muted(),
        ),
        Span::styled(
            format!(
                "   {} {}",
                icons.weakness,
                monster.weakness.as_deref().unwrap_or("none")
            ),
            Style::new().fg(theme::MAGIC),
        ),
    ]));
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        format!("Drops ({})", monster.drops.len()),
        Style::new().fg(theme::TEXT).bold(),
    )));
    // Fill whatever space the pane has, reserving rows for the "… more"
    // line and the trailing hint.
    let body_inner = body_area.inner(Margin::new(1, 0));
    let budget = (body_inner.height as usize)
        .saturating_sub(lines.len() + 3)
        .max(3);
    let shown = monster.drops.len().min(budget);
    for drop in monster.drops.iter().take(shown) {
        let unique = if drop.unique {
            format!(" {}", icons.unique)
        } else {
            String::new()
        };
        lines.push(Line::from(vec![
            Span::styled(format!("  {} ", icons.drop), Style::new().fg(theme::MAGIC)),
            Span::styled(pretty_name(&drop.item), Style::new().fg(theme::TEXT)),
            Span::styled(
                format!(
                    "  {}–{}  {}{}",
                    drop.min,
                    drop.max,
                    drop.rate_label(),
                    unique
                ),
                theme::muted(),
            ),
        ]));
    }
    if monster.drops.len() > shown {
        lines.push(Line::from(Span::styled(
            format!("  … {} more", monster.drops.len() - shown),
            theme::muted(),
        )));
    }
    lines.push(Line::default());
    lines.push(Line::from(Span::styled(
        "Enter to open detail",
        theme::muted(),
    )));

    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), body_inner);
}

pub fn truncate(s: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let count = s.chars().count();
    if count <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
