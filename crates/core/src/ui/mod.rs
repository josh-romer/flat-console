//! Root drawing: tab bar, body (view or detail page), status bar, overlays.
//!
//! All rendering is pure ratatui over [`App`] state, so the native terminal
//! and the browser build produce identical UIs. The only platform-variable
//! part is image rendering, injected via [`sprite::ImageRenderer`].

pub mod browser;
pub mod chart;
pub mod dashboard;
pub mod detail;
pub mod monster;
pub mod overlays;
pub mod sprite;
pub mod theme;

use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use ratatui::Frame;

use crate::app::{App, Overlay, Page, View};
use crate::event::{Freshness, ImageKey};
use crate::store::LoadStatus;
use crate::ui::sprite::{ImageRenderer, Sprite};

/// Renderer that draws nothing — used for the body while an overlay is open
/// so terminal-protocol images can't bleed through popups.
struct NoopImages;

impl ImageRenderer for NoopImages {
    fn render(
        &mut self,
        _key: &ImageKey,
        _sprite: Option<&Sprite>,
        _area: Rect,
        _buf: &mut ratatui::buffer::Buffer,
    ) {
    }
}

pub fn draw(app: &mut App, f: &mut Frame, images: &mut dyn ImageRenderer) {
    let area = f.area();
    f.render_widget(Block::new().style(theme::base()), area);

    let [tabs_area, body_area, status_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);

    draw_tabs(app, f, tabs_area);

    let overlay_open = !matches!(app.overlay, Overlay::None);
    let mut noop = NoopImages;
    let body_images: &mut dyn ImageRenderer = if overlay_open { &mut noop } else { images };

    match app.pages.last().cloned() {
        Some(Page::Item(state)) => detail::draw_item_detail(app, &state, f, body_area, body_images),
        Some(Page::Monster(state)) => {
            monster::draw_monster_detail(app, &state, f, body_area, body_images)
        }
        None => match app.view {
            View::Items | View::Monsters => browser::draw_browser(app, f, body_area, body_images),
            View::Market => dashboard::draw_dashboard(app, f, body_area),
        },
    }

    draw_status(app, f, status_area);

    match &app.overlay {
        Overlay::None => {}
        Overlay::WhichKey => overlays::draw_whichkey(f, area),
        Overlay::Help { scroll } => overlays::draw_help(f, area, *scroll),
        Overlay::Fuzzy(state) => {
            let state = state.clone();
            overlays::draw_fuzzy(app, &state, f, area);
        }
    }
}

fn draw_tabs(app: &App, f: &mut Frame, area: Rect) {
    let icons = app.icons;
    let mut spans: Vec<Span> = vec![Span::raw(" ")];
    let tabs = [
        (View::Items, icons.items_tab, "Items"),
        (View::Monsters, icons.monsters_tab, "Monsters"),
        (View::Market, icons.market_tab, "Market"),
    ];
    for (i, (view, icon, label)) in tabs.iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled(" │ ", theme::muted()));
        }
        let style = if *view == app.view {
            Style::new().fg(theme::ACCENT).bold()
        } else {
            theme::muted()
        };
        if *view == app.view {
            spans.push(Span::styled("▌", theme::accent()));
        }
        spans.push(Span::styled(format!("{icon} {label}"), style));
    }

    // Right side: order book freshness. The stale branch shows the real
    // data age (cache age + time since apply), not just time since apply.
    let right = match (app.store.orders.freshness, app.store.orders.age_secs()) {
        (Some(Freshness::Fresh), Some(age)) => Span::styled(
            format!("orders: {age}s {} ", icons.fresh),
            Style::new().fg(theme::INFO),
        ),
        (Some(Freshness::Stale), Some(_)) => {
            let age = app.store.orders.data_age_secs().unwrap_or(0);
            let age_label = if age >= 120 {
                format!("{}m", age / 60)
            } else {
                format!("{age}s")
            };
            Span::styled(
                format!("{} offline · orders {age_label} old ", icons.offline),
                Style::new().fg(theme::WARN),
            )
        }
        _ => Span::styled("orders: — ", theme::muted()),
    };

    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(right.width() as u16)])
            .areas(area);
    f.render_widget(Paragraph::new(Line::from(spans)), left_area);
    f.render_widget(Paragraph::new(Line::from(right)), right_area);
}

fn draw_status(app: &App, f: &mut Frame, area: Rect) {
    let icons = app.icons;

    let left: Line = if let Some(err) = &app.status.last_error {
        Line::from(vec![
            Span::styled(format!(" {} ", icons.offline), Style::new().fg(theme::WARN)),
            Span::styled(err.clone(), Style::new().fg(theme::WARN)),
        ])
    } else if !app.loading.is_empty() {
        let frame = theme::SPINNER_FRAMES[app.spinner_frame % theme::SPINNER_FRAMES.len()];
        Line::from(vec![
            Span::styled(format!(" {frame} "), theme::accent()),
            Span::styled("fetching…", theme::muted()),
        ])
    } else {
        Line::from(Span::styled(" ready", theme::muted()))
    };

    let counts = {
        let mut parts: Vec<String> = Vec::new();
        if !app.store.items.is_empty() {
            parts.push(format!("{} items", app.store.items.len()));
        }
        if !app.store.monsters.is_empty() {
            parts.push(format!("{} monsters", app.store.monsters.len()));
        }
        if !app.store.recipes.is_empty() {
            parts.push(format!("{} recipes", app.store.recipes.len()));
        }
        for (status, label) in [
            (&app.store.items_status, "items"),
            (&app.store.recipes_status, "recipes"),
            (&app.store.monsters_status, "monsters"),
        ] {
            if matches!(status, LoadStatus::Failed(_)) {
                parts.push(format!("{label} failed"));
            }
        }
        parts.join(" · ")
    };
    let right = Line::from(vec![
        Span::styled(counts, theme::muted()),
        Span::styled(
            "  ? help  space leader ",
            Style::new().fg(theme::MUTED).italic(),
        ),
    ]);

    let right_width = right.width() as u16;
    let [left_area, right_area] =
        Layout::horizontal([Constraint::Min(0), Constraint::Length(right_width)]).areas(area);
    f.render_widget(Paragraph::new(left), left_area);
    f.render_widget(Paragraph::new(right), right_area);
}
