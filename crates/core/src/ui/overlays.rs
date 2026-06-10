//! Floating overlays: which-key hints, the fuzzy finder, and help.

use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, FuzzyState};
use crate::event::ImageKey;
use crate::keys::{HELP_SECTIONS, LEADER_BINDINGS};
use crate::search::HitKind;
use crate::ui::browser::truncate;
use crate::ui::sprite::{HalfblockRenderer, ImageRenderer};
use crate::ui::theme;

fn centered(area: Rect, pct_x: u16, pct_y: u16) -> Rect {
    let [_, mid, _] = Layout::vertical([
        Constraint::Percentage((100 - pct_y) / 2),
        Constraint::Percentage(pct_y),
        Constraint::Percentage((100 - pct_y) / 2),
    ])
    .areas(area);
    let [_, rect, _] = Layout::horizontal([
        Constraint::Percentage((100 - pct_x) / 2),
        Constraint::Percentage(pct_x),
        Constraint::Percentage((100 - pct_x) / 2),
    ])
    .areas(mid);
    rect
}

fn popup_block(title: &str) -> Block<'static> {
    Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::accent())
        .style(Style::new().bg(theme::SURFACE))
        .title(Line::from(format!(" {title} ")).style(theme::accent()))
}

/// Bottom-anchored helix-style leader hint pane.
pub fn draw_whichkey(f: &mut Frame, area: Rect) {
    const COLS: usize = 3;
    let rows = LEADER_BINDINGS.len().div_ceil(COLS);
    let height = rows as u16 + 2;
    let popup = Rect {
        x: area.x + 1,
        y: area.bottom().saturating_sub(height + 1),
        width: area.width.saturating_sub(2),
        height,
    };
    f.render_widget(Clear, popup);
    let block = popup_block("space");
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let col_areas = Layout::horizontal(vec![Constraint::Ratio(1, COLS as u32); COLS]).split(inner);
    for (col, chunk) in LEADER_BINDINGS.chunks(rows).enumerate() {
        if col >= col_areas.len() {
            break;
        }
        let lines: Vec<Line> = chunk
            .iter()
            .map(|(key, desc)| {
                Line::from(vec![
                    Span::styled(format!("  {key}  "), Style::new().fg(theme::GOLD).bold()),
                    Span::styled((*desc).to_string(), Style::new().fg(theme::TEXT)),
                ])
            })
            .collect();
        f.render_widget(Paragraph::new(lines), col_areas[col]);
    }
}

/// Centered fuzzy finder with a live preview pane.
pub fn draw_fuzzy(app: &App, state: &FuzzyState, f: &mut Frame, area: Rect) {
    let popup = centered(area, 64, 70);
    f.render_widget(Clear, popup);
    let block = popup_block("find");
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let [input_area, body_area, counter_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(inner);

    f.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(format!(" {} ", app.icons.search), theme::accent()),
            Span::styled(state.query.clone(), Style::new().fg(theme::TEXT)),
            Span::styled("▏", theme::accent()),
        ])),
        input_area,
    );

    let [list_area, preview_area] =
        Layout::horizontal([Constraint::Percentage(58), Constraint::Percentage(42)])
            .areas(body_area);

    let Some(index) = &app.search else {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "index still loading…",
                theme::muted(),
            )))
            .centered(),
            list_area,
        );
        return;
    };

    let height = list_area.height as usize;
    let off = if state.sel >= height {
        state.sel + 1 - height
    } else {
        0
    };
    let width = list_area.width as usize;
    let lines: Vec<Line> = state
        .results
        .iter()
        .enumerate()
        .skip(off)
        .take(height)
        .map(|(i, &(entry_idx, _))| {
            let entry = &index.entries[entry_idx];
            let selected = i == state.sel;
            let marker = if selected { "▌" } else { " " };
            let style = if selected {
                Style::new().fg(theme::TEXT).bg(theme::BG).bold()
            } else {
                Style::new().fg(theme::TEXT)
            };
            let (icon, kind, kind_color) = match entry.kind {
                HitKind::Item => (app.icons.items_tab, "item", theme::INFO),
                HitKind::Monster => (app.icons.monsters_tab, "mob ", theme::MAGIC),
            };
            let name = truncate(&entry.pretty, width.saturating_sub(12));
            Line::from(vec![
                Span::styled(marker, theme::accent()),
                Span::styled(format!("{icon} "), style),
                Span::styled(format!("{:<w$}", name, w = width.saturating_sub(10)), style),
                Span::styled(kind, Style::new().fg(kind_color)),
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list_area);

    f.render_widget(
        Paragraph::new(Line::from(Span::styled(
            format!(
                " {}/{}",
                state.results.len().min(state.sel + 1),
                state.results.len()
            ),
            theme::muted(),
        ))),
        counter_area,
    );

    // Preview of the selected hit (halfblocks always: safe inside popups).
    if let Some(&(entry_idx, _)) = state.results.get(state.sel) {
        let entry = &index.entries[entry_idx];
        let preview_block = Block::new()
            .borders(Borders::LEFT)
            .border_style(theme::muted());
        let preview_inner = preview_block.inner(preview_area);
        f.render_widget(preview_block, preview_area);

        let [image_area, text_area] =
            Layout::vertical([Constraint::Length(8), Constraint::Min(0)]).areas(preview_inner);

        let key = match entry.kind {
            HitKind::Item => ImageKey::Item(entry.name.clone()),
            HitKind::Monster => ImageKey::Monster(entry.name.clone()),
        };
        let mut halfblocks = HalfblockRenderer;
        halfblocks.render(
            &key,
            app.sprites.sprite(&key),
            image_area.inner(Margin::new(1, 0)),
            f.buffer_mut(),
        );

        let mut lines: Vec<Line> = vec![Line::from(Span::styled(
            entry.pretty.clone(),
            Style::new().fg(theme::TEXT).bold(),
        ))];
        match entry.kind {
            HitKind::Item => {
                if let Some(item) = app.store.item(&entry.name) {
                    let (bid, ask) = app.store.orders.best(&entry.name);
                    lines.push(Line::from(Span::styled(
                        format!("NPC {}", theme::fmt_coins(item.price)),
                        Style::new().fg(theme::GOLD),
                    )));
                    lines.push(Line::from(vec![
                        Span::styled(
                            format!(
                                "bid {}",
                                bid.map(|o| theme::fmt_coins(o.item_price))
                                    .unwrap_or("—".into())
                            ),
                            Style::new().fg(theme::BUY),
                        ),
                        Span::styled(
                            format!(
                                " · ask {}",
                                ask.map(|o| theme::fmt_coins(o.item_price))
                                    .unwrap_or("—".into())
                            ),
                            Style::new().fg(theme::SELL),
                        ),
                    ]));
                    if !item.description.is_empty() {
                        lines.push(Line::default());
                        lines.push(Line::from(Span::styled(
                            item.description.clone(),
                            theme::muted(),
                        )));
                    }
                }
            }
            HitKind::Monster => {
                if let Some(monster) = app.store.monster(&entry.name) {
                    lines.push(Line::from(Span::styled(
                        format!(
                            "{} hp · max hit {} · {} drops",
                            monster.hp,
                            monster.max_hit,
                            monster.drops.len()
                        ),
                        theme::muted(),
                    )));
                }
            }
        }
        f.render_widget(
            Paragraph::new(lines).wrap(Wrap { trim: true }),
            text_area.inner(Margin::new(1, 0)),
        );
    }
}

/// Scrollable keymap reference, generated from [`HELP_SECTIONS`].
pub fn draw_help(f: &mut Frame, area: Rect, scroll: u16) {
    let popup = centered(area, 70, 80);
    f.render_widget(Clear, popup);
    let block = popup_block("help").title_bottom(
        Line::from(Span::styled(" j/k scroll · Esc close ", theme::muted())).right_aligned(),
    );
    let inner = block.inner(popup);
    f.render_widget(block, popup);

    let mut lines: Vec<Line> = Vec::new();
    for section in HELP_SECTIONS {
        lines.push(Line::from(Span::styled(
            format!(" {}", section.title),
            Style::new().fg(theme::ACCENT).bold(),
        )));
        for (keys, desc) in section.entries {
            lines.push(Line::from(vec![
                Span::styled(format!("   {keys:<16}"), Style::new().fg(theme::GOLD)),
                Span::styled((*desc).to_string(), Style::new().fg(theme::TEXT)),
            ]));
        }
        lines.push(Line::default());
    }
    let max_scroll = (lines.len() as u16).saturating_sub(inner.height);
    f.render_widget(
        Paragraph::new(lines).scroll((scroll.min(max_scroll), 0)),
        inner,
    );
}
