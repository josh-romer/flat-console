//! flat-console: a polished TUI market browser for FlatMMO.

mod cache;
mod fetcher;
mod images;
mod runtime;

use std::sync::Arc;

use anyhow::Result;
use flat_console_core::app::App;
use flat_console_core::event::AppEvent;
use flat_console_core::ui;
use flat_console_core::ui::theme::ASCII_ICONS;
use tokio::sync::mpsc;

const USAGE: &str = "\
flat-console — TUI market browser for FlatMMO

USAGE: flat-console [OPTIONS]

OPTIONS:
  --no-icons   plain ASCII instead of nerd-font glyphs
  --no-cache   skip the on-disk cache (always hit the network)
  --help       this text
  --version    print the version
";

#[tokio::main]
async fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return Ok(());
    }
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("flat-console {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let no_icons = args.iter().any(|a| a == "--no-icons");
    let no_cache = args.iter().any(|a| a == "--no-cache");
    if let Some(unknown) = args
        .iter()
        .find(|a| !matches!(a.as_str(), "--no-icons" | "--no-cache"))
    {
        eprintln!("unknown option: {unknown}\n\n{USAGE}");
        std::process::exit(2);
    }

    let mut app = App::new();
    if no_icons {
        app.icons = &ASCII_ICONS;
    }

    let disk = if no_cache {
        cache::DiskCache::disabled()
    } else {
        cache::DiskCache::new()
    };
    let client = Arc::new(fetcher::ApiClient::new(disk));

    let (event_tx, mut event_rx) = mpsc::unbounded_channel::<AppEvent>();
    let (request_tx, request_rx) = mpsc::unbounded_channel();

    // Terminal up. ratatui::init installs a restoring panic hook.
    let mut terminal = ratatui::init();

    // Env-based graphics detection: never touches stdin (see images.rs).
    let mut images = images::NativeImages::new(images::detect_picker());
    tokio::spawn(fetcher::run(
        Arc::clone(&client),
        request_rx,
        event_tx.clone(),
    ));
    tokio::spawn(runtime::input_task(event_tx.clone()));
    tokio::spawn(runtime::tick_task(event_tx.clone()));

    for request in app.initial_requests() {
        let _ = request_tx.send(request);
    }

    let result = run_loop(
        &mut app,
        &mut terminal,
        &mut images,
        &mut event_rx,
        &request_tx,
    )
    .await;

    ratatui::restore();
    result
}

async fn run_loop(
    app: &mut App,
    terminal: &mut ratatui::DefaultTerminal,
    images: &mut images::NativeImages,
    event_rx: &mut mpsc::UnboundedReceiver<AppEvent>,
    request_tx: &mpsc::UnboundedSender<flat_console_core::event::FetchRequest>,
) -> Result<()> {
    let mut trace: Option<std::fs::File> = std::env::var("FC_TRACE").ok().and_then(|p| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(p)
            .ok()
    });
    loop {
        let Some(event) = event_rx.recv().await else {
            break;
        };
        if let Some(t) = trace.as_mut() {
            use std::io::Write;
            let tag = match &event {
                AppEvent::Key(k) => format!("K{k:?} "),
                AppEvent::Tick => ".".into(),
                AppEvent::Resize(..) => "R".into(),
                AppEvent::Fetch(_) => "F".into(),
            };
            let _ = t.write_all(tag.as_bytes());
        }
        for request in app.update(event) {
            let _ = request_tx.send(request);
        }
        // Coalesce bursts (held keys, stacked fetch results): one draw.
        while let Ok(event) = event_rx.try_recv() {
            for request in app.update(event) {
                let _ = request_tx.send(request);
            }
        }
        if app.should_quit {
            break;
        }
        if app.dirty {
            terminal.draw(|f| ui::draw(app, f, images))?;
            app.dirty = false;
        }
    }
    Ok(())
}
