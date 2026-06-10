//! Native event plumbing: crossterm input task, tick task, and the
//! crossterm → core key translation.

use std::time::Duration;

use crossterm::event::{Event, EventStream, KeyCode, KeyEventKind, KeyModifiers};
use flat_console_core::event::AppEvent;
use flat_console_core::keys::Key;
use futures::StreamExt;
use tokio::sync::mpsc;

pub fn map_key(event: crossterm::event::KeyEvent) -> Option<Key> {
    if event.kind != KeyEventKind::Press && event.kind != KeyEventKind::Repeat {
        return None;
    }
    // Alt chords aren't bound to anything; swallowing them also prevents a
    // raw ESC+key burst (e.g. from a paste) from typing into filters.
    if event.modifiers.contains(KeyModifiers::ALT) {
        return None;
    }
    let ctrl = event.modifiers.contains(KeyModifiers::CONTROL);
    Some(match event.code {
        KeyCode::Char(c) if ctrl => Key::Ctrl(c.to_ascii_lowercase()),
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Esc => Key::Esc,
        KeyCode::Tab => Key::Tab,
        KeyCode::BackTab => Key::BackTab,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        _ => return None,
    })
}

/// Forwards terminal input into the app event channel until the channel
/// closes or stdin ends.
pub async fn input_task(events: mpsc::UnboundedSender<AppEvent>) {
    let mut stream = EventStream::new();
    while let Some(Ok(event)) = stream.next().await {
        let app_event = match event {
            Event::Key(key) => match map_key(key) {
                Some(key) => AppEvent::Key(key),
                None => continue,
            },
            Event::Resize(w, h) => AppEvent::Resize(w, h),
            _ => continue,
        };
        if events.send(app_event).is_err() {
            break;
        }
    }
}

/// 250ms heartbeat driving spinners, debounce and poll scheduling.
pub async fn tick_task(events: mpsc::UnboundedSender<AppEvent>) {
    let mut interval = tokio::time::interval(Duration::from_millis(250));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        interval.tick().await;
        if events.send(AppEvent::Tick).is_err() {
            break;
        }
    }
}
