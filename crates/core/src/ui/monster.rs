//! Monster detail page: sprite, combat stats and the full drop table with
//! cross-links into item details.

use ratatui::layout::{Constraint, Layout, Margin, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};
use ratatui::Frame;

use crate::app::{App, MonsterDetailState};
use crate::event::ImageKey;
use crate::models::pretty_name;
use crate::ui::browser::truncate;
use crate::ui::sprite::ImageRenderer;
use crate::ui::theme;

pub fn draw_monster_detail(
    app: &mut App,
    state: &MonsterDetailState,
    f: &mut Frame,
    area: Rect,
    images: &mut dyn ImageRenderer,
) {
    let icons = app.icons;
    let name = state.name.as_str();
    let title = Line::from(vec![
        Span::styled(format!(" {} ", icons.monsters_tab), theme::accent()),
        Span::styled(pretty_name(name), Style::new().fg(theme::TEXT).bold()),
        Span::raw(" "),
    ]);
    let block = Block::new()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(theme::accent())
        .title(title)
        .title_bottom(
            Line::from(Span::styled(
                " Esc back · j/k drops · Enter open item ",
                theme::muted(),
            ))
            .right_aligned(),
        );
    let inner = block.inner(area);
    f.render_widget(block, area);

    let [header_area, drops_area] =
        Layout::vertical([Constraint::Length(8), Constraint::Min(0)]).areas(inner);

    let [image_area, stats_area] =
        Layout::horizontal([Constraint::Length(20), Constraint::Min(0)]).areas(header_area);

    let key = ImageKey::Monster(name.to_string());
    images.render(
        &key,
        app.sprites.sprite(&key),
        image_area.inner(Margin::new(1, 0)),
        f.buffer_mut(),
    );

    let Some(monster) = app.store.monster(name) else {
        return;
    };

    let stat = |label: &str, value: String, color| {
        Line::from(vec![
            Span::styled(format!("{label:<12}"), theme::muted()),
            Span::styled(value, Style::new().fg(color)),
        ])
    };
    let lines = vec![
        Line::default(),
        stat(
            "hitpoints",
            format!("{} {}", monster.hp, icons.heart),
            theme::SELL,
        ),
        stat("max hit", monster.max_hit.to_string(), theme::TEXT),
        stat("accuracy", monster.accuracy.to_string(), theme::TEXT),
        stat(
            "defence",
            format!(
                "{} melee · {} magic",
                monster.defence, monster.magic_defence
            ),
            theme::TEXT,
        ),
        stat(
            "weakness",
            monster.weakness.clone().unwrap_or_else(|| "none".into()),
            theme::MAGIC,
        ),
    ];
    f.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: true }),
        stats_area.inner(Margin::new(1, 0)),
    );

    // Drop table.
    let drops_block = Block::new()
        .borders(Borders::TOP)
        .border_style(theme::muted())
        .title(Line::from(format!(" Drops ({}) ", monster.drops.len())).style(theme::muted()));
    let drops_inner = drops_block.inner(drops_area);
    f.render_widget(drops_block, drops_area);

    if monster.drops.is_empty() {
        f.render_widget(
            Paragraph::new(Line::from(Span::styled("no drops", theme::muted()))).centered(),
            drops_inner,
        );
        return;
    }

    let sel = state.drop_sel.min(monster.drops.len() - 1);
    let height = drops_inner.height as usize;
    let off = if sel >= height { sel + 1 - height } else { 0 };
    let width = drops_inner.width as usize;

    let lines: Vec<Line> = monster
        .drops
        .iter()
        .enumerate()
        .skip(off)
        .take(height)
        .map(|(i, drop)| {
            let selected = i == sel;
            let marker = if selected { "▌" } else { " " };
            let style = if selected {
                theme::selected_row().fg(theme::TEXT)
            } else {
                Style::new().fg(theme::TEXT)
            };
            let qty = if drop.min == drop.max {
                format!("×{}", drop.min)
            } else {
                format!("×{}–{}", drop.min, drop.max)
            };
            let known = app.store.item(&drop.item).is_some();
            let name_style = if known { style } else { style.fg(theme::MUTED) };
            let unique = if drop.unique {
                Span::styled(
                    format!("  {} unique", app.icons.unique),
                    Style::new().fg(theme::MAGIC),
                )
            } else {
                Span::raw("")
            };
            let name = truncate(&pretty_name(&drop.item), width.saturating_sub(28));
            Line::from(vec![
                Span::styled(marker, theme::accent()),
                Span::styled(
                    format!("{} ", app.icons.drop),
                    Style::new().fg(theme::MAGIC),
                ),
                Span::styled(format!("{name:<28}"), name_style),
                Span::styled(format!(" {qty:<8}"), theme::muted()),
                Span::styled(
                    format!(" {:<8}", drop.rate_label()),
                    Style::new().fg(theme::INFO),
                ),
                unique,
            ])
        })
        .collect();
    f.render_widget(Paragraph::new(lines), drops_inner);
}
