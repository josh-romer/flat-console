//! flat-console-web: the browser build, rendered by Ratzilla.
//!
//! Same core app as the terminal version. Events flow through a shared
//! queue drained on each animation frame; fetches run on `spawn_local` and
//! push their results back into the queue. All API traffic goes through the
//! same-origin `/api/*` proxy (see `worker/_worker.js`) because the FlatMMO
//! market API and images don't send CORS headers.

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::io;
    use std::rc::Rc;

    use flat_console_core::app::App;
    use flat_console_core::endpoints::Hosts;
    use flat_console_core::event::{
        AppEvent, FetchError, FetchRequest, FetchResult, Snapshot, StaticKind, StaticPayload,
    };
    use flat_console_core::keys::Key;
    use flat_console_core::models::{HistoryResponse, Item, Monster, OrderBook, Recipe};
    use flat_console_core::ui;
    use flat_console_core::ui::sprite::HalfblockRenderer;
    use ratzilla::event::{KeyCode, KeyEvent};
    use ratzilla::ratatui::Terminal;
    use ratzilla::{DomBackend, WebRenderer};
    use wasm_bindgen_futures::spawn_local;

    type Queue = Rc<RefCell<VecDeque<AppEvent>>>;

    fn map_key(event: &KeyEvent) -> Option<Key> {
        Some(match &event.code {
            KeyCode::Char(c) if event.ctrl => Key::Ctrl(c.to_ascii_lowercase()),
            KeyCode::Char(c) => Key::Char(*c),
            KeyCode::Enter => Key::Enter,
            KeyCode::Esc => Key::Esc,
            KeyCode::Tab if event.shift => Key::BackTab,
            KeyCode::Tab => Key::Tab,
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

    async fn http_get(url: &str) -> Result<Vec<u8>, FetchError> {
        let response = gloo_net::http::Request::get(url)
            .send()
            .await
            .map_err(|e| FetchError(format!("network error: {e}")))?;
        if !response.ok() {
            return Err(FetchError(format!("HTTP {}", response.status())));
        }
        response
            .binary()
            .await
            .map_err(|e| FetchError(format!("read error: {e}")))
    }

    async fn execute(request: FetchRequest, hosts: Rc<Hosts>) -> FetchResult {
        fn snap<T>(data: T) -> Result<Snapshot<T>, FetchError> {
            Ok(Snapshot::fresh(data))
        }
        match request {
            FetchRequest::Static(kind) => {
                let url = match kind {
                    StaticKind::Items => hosts.items_json(),
                    StaticKind::Recipes => hosts.recipes_json(),
                    StaticKind::Monsters => hosts.monsters_json(),
                };
                let result = match http_get(&url).await {
                    Ok(bytes) => {
                        let payload = match kind {
                            StaticKind::Items => serde_json::from_slice::<Vec<Item>>(&bytes)
                                .map(StaticPayload::Items),
                            StaticKind::Recipes => serde_json::from_slice::<Vec<Recipe>>(&bytes)
                                .map(StaticPayload::Recipes),
                            StaticKind::Monsters => serde_json::from_slice::<Vec<Monster>>(&bytes)
                                .map(StaticPayload::Monsters),
                        };
                        payload
                            .map_err(|e| FetchError(format!("decode: {e}")))
                            .and_then(snap)
                    }
                    Err(e) => Err(e),
                };
                FetchResult::Static { kind, result }
            }
            FetchRequest::OrderBook { .. } => {
                let result = match http_get(&hosts.order_book_all()).await {
                    Ok(bytes) => serde_json::from_slice::<OrderBook>(&bytes)
                        .map_err(|e| FetchError(format!("decode: {e}")))
                        .and_then(snap),
                    Err(e) => Err(e),
                };
                FetchResult::OrderBook(result)
            }
            FetchRequest::History {
                item, start, end, ..
            } => {
                let result = match http_get(&hosts.history(&item, start, end)).await {
                    Ok(bytes) => serde_json::from_slice::<HistoryResponse>(&bytes)
                        .map(|r| r.history)
                        .map_err(|e| FetchError(format!("decode: {e}")))
                        .and_then(snap),
                    Err(e) => Err(e),
                };
                FetchResult::History {
                    item,
                    start,
                    end,
                    result,
                }
            }
            FetchRequest::RecentTrades => {
                let result = match http_get(&hosts.market_view_all()).await {
                    Ok(bytes) => {
                        let html = String::from_utf8_lossy(&bytes);
                        snap(flat_console_core::market::parse_recent_trades(&html))
                    }
                    Err(e) => Err(e),
                };
                FetchResult::RecentTrades(result)
            }
            FetchRequest::Image(key) => {
                let result = http_get(&hosts.image(&key)).await;
                FetchResult::Image { key, result }
            }
        }
    }

    fn dispatch(requests: Vec<FetchRequest>, queue: &Queue, hosts: &Rc<Hosts>) {
        for request in requests {
            let queue = Rc::clone(queue);
            let hosts = Rc::clone(hosts);
            spawn_local(async move {
                let result = execute(request, hosts).await;
                queue.borrow_mut().push_back(AppEvent::Fetch(result));
            });
        }
    }

    pub fn run() {
        console_error_panic_hook::set_once();
        // The DOM backend measures the character cell from the rendered
        // font; start only once the webfont is actually loaded, or the
        // whole grid is sized for the fallback font.
        spawn_local(async {
            wait_for_fonts().await;
            if let Err(err) = start() {
                web_sys::console::error_1(&format!("flat-console init failed: {err}").into());
            }
        });
    }

    async fn wait_for_fonts() {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            return;
        };
        let fonts = document.fonts();
        for spec in ["16px 'JetBrainsMono NFM'", "bold 16px 'JetBrainsMono NFM'"] {
            let _ = wasm_bindgen_futures::JsFuture::from(fonts.load(spec)).await;
        }
    }

    fn start() -> io::Result<()> {
        let backend = DomBackend::new()?;
        let mut terminal = Terminal::new(backend)?;

        let queue: Queue = Rc::new(RefCell::new(VecDeque::new()));
        let hosts = Rc::new(Hosts::web());
        let mut app = App::new();
        let mut images = HalfblockRenderer;

        dispatch(app.initial_requests(), &queue, &hosts);

        {
            let queue = Rc::clone(&queue);
            let _ = terminal.on_key_event(move |event| {
                if let Some(key) = map_key(&event) {
                    queue.borrow_mut().push_back(AppEvent::Key(key));
                }
            });
        }

        {
            let queue = Rc::clone(&queue);
            gloo_timers::callback::Interval::new(250, move || {
                queue.borrow_mut().push_back(AppEvent::Tick);
            })
            .forget();
        }

        terminal.draw_web(move |f| {
            let events: Vec<AppEvent> = queue.borrow_mut().drain(..).collect();
            for event in events {
                let requests = app.update(event);
                dispatch(requests, &queue, &hosts);
            }
            app.size = (f.area().width, f.area().height);
            ui::draw(&mut app, f, &mut images);
            app.dirty = false;
        });

        Ok(())
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    web::run()
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    eprintln!("flat-console-web targets wasm32; build it with `trunk build` in crates/web");
}
