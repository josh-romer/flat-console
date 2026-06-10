# flat-console

A polished terminal market browser for [FlatMMO](https://flatmmo.com) — live
order book, price-history charts, item & monster encyclopedias — with vim
controls, a helix-style leader key, yazi-style miller columns and inline
pixel-art sprites. Also ships as a browser demo (the same UI compiled to
WebAssembly via [Ratzilla](https://github.com/ratatui/ratzilla)).

```
┌ 󰆧 Items │ 󰊠 Monsters │ 󰈁 Market ─────────────────── orders: 14s 󰄬 ┐
│┌ Categories ────┐┌ Forging (54) ──────────┐┌ Preview ─────────────┐│
││  󰆧 All     868 ││   Bronze Bar     12 ▲  ││  ▄██▄                ││
││ ▌󰢻 Forging  54 ││ ▌ Iron Sword    140 ▼  ││  ████   Iron Sword   ││
││  󰂖 Drops   201 ││   Steel Bar      24    ││ "A sturdy blade..."  ││
│└────────────────┘└────────────────────────┘│ bid 135▲x3 ask 142▼x7││
│ /sword                              868 items · cache 4m · ? help  │
```

## Running

Try it straight from GitHub — no clone, no Rust toolchain, just nix with
flakes enabled:

```sh
nix run git+https://codeberg.org/joshu/flat-console
```

From a checkout, everything is driven through the flake:

```sh
nix run                      # build + run the TUI
nix develop -c cargo run -p flat-console   # dev loop
```

Flags: `--no-icons` (plain ASCII instead of nerd-font glyphs), `--no-cache`.

A terminal with a graphics protocol (ghostty, kitty, WezTerm, iTerm2, or
sixel-capable) shows real item/monster sprites; everything else gets crisp
unicode halfblock sprites automatically.

## Controls

`space` is the leader key — press it and a hint pane shows everything below.

| Scope | Keys |
|---|---|
| Global | `1/2/3` views · `Tab`/`S-Tab` cycle · `space` leader · `r` refresh · `?` help · `Esc` back · `q` quit |
| Leader | `space f` fuzzy find · `space i/n/m` items/monsters/market · `space r` refresh all |
| Browsers | `j/k` move · `h/l` columns (`l`/`Enter` opens detail) · `gg`/`G` top/bottom · `ctrl-d/u` half page · `/` filter |
| Item detail | `[`/`]` chart range (7d–180d) · `j/k` + `Enter` follow cross-links · `r` refresh item |
| Monster detail | `j/k` drop table · `Enter` open dropped item |
| Market | `j/k` scroll feed (`G` re-follows) · `p` pause polling · `+`/`-` poll rate · `Enter` open item |
| Fuzzy | type to search · `ctrl-n/p` move · `Enter` open · `ctrl-u` clear · `Esc` cancel |

## What's in the Market view

The FlatMMO API has no event stream, so the live feed is synthesized by
diffing order-book snapshots (polled gently, default every 45s, only while
the Market view is open): new postings, quantity drops at a price level
(labelled `filled?` — the API has no order IDs, so honesty over precision),
full closures, and best bid/ask moves. The feed is seeded with the global
"Recent trades" table scraped from the market's HTML view page (the only
global trade record the game exposes — its timestamps are dates, so those
rows age as `today`/`1d`), and the per-item history of the most recently
traded items is prefetched so their charts open instantly. Sparklines track
open buy/sell value over the session; the gauge shows buy-side pressure;
top movers ranks the session's biggest best-price changes.

## Being kind to the API

FlatMMO is an indie project; this tool is built to be a polite guest:

- everything is cached on disk under `~/.cache/flat-console/` — static data
  24h, order book 30s, finished history windows forever, images forever
- at most 2 concurrent requests, minimum 250ms between request starts,
  identical in-flight requests coalesced, scroll prefetches debounced
- steady-state traffic is a single ~16KB GET per poll interval, only while
  the Market view is visible
- offline / API failures fall back to stale cache with a `󰖪 offline` badge —
  the app keeps working from cache end to end
- a descriptive `User-Agent` with contact info on every request

## Web demo (Cloudflare Pages)

The same core compiles to wasm with a Ratzilla DOM backend:

```sh
cd crates/web
nix develop ../.. -c trunk serve            # dev at http://localhost:8080
nix develop ../.. -c trunk build --release  # bundle into crates/web/dist/
```

The market API and images don't send CORS headers, so the bundle includes
`_worker.js` — a Cloudflare Pages "advanced mode" worker that serves the
static assets and proxies `/api/*` to the FlatMMO origins with edge caching
(orders 30s, data 6h, images 7d), keeping demo traffic off the indie servers.
`trunk serve` mirrors those routes as local proxies for dev parity.

Deploy:

```sh
wrangler login
wrangler pages deploy crates/web/dist --project-name flat-console
```

To exercise the worker locally before deploying (the pinned date works
around nixpkgs' workerd lagging wrangler's default):

```sh
nix develop -c wrangler pages dev crates/web/dist --compatibility-date 2026-05-01
```

## Architecture

Cargo workspace, three crates:

- **`crates/core`** — everything platform-agnostic: API models, the data
  store with derived indices (recipes by output/ingredient, drop sources,
  order books by item), the order-book diff engine, nucleo fuzzy search, the
  reducer-style `App` (events in → fetch-requests out, no I/O), and all
  ratatui rendering including a portable halfblock sprite renderer. No
  tokio, no crossterm, no filesystem — it compiles unchanged for wasm32.
- **`crates/tui`** — the native binary: tokio event loop, crossterm input,
  the polite HTTP client + disk cache, and kitty/iTerm2/sixel image
  rendering via ratatui-image (detected at startup, halfblock fallback).
- **`crates/web`** — the wasm binary: Ratzilla backend, browser fetch
  executor on `spawn_local`, plus the Pages worker and Trunk config.

`cargo test --workspace` covers the reducer's input routing (leader vs
filter vs overlay priority), store indices, snapshot diffing, chart
bucketing, fuzzy ranking and cache TTL logic.
