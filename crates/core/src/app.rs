//! The application state machine.
//!
//! `App::update` is a pure-ish reducer: it consumes one [`AppEvent`] and
//! returns the [`FetchRequest`]s it wants executed. The frontends own the
//! event sources and the fetch executors; everything in here runs identically
//! in a terminal and in a browser.

use std::collections::{HashMap, HashSet, VecDeque};

use chrono::NaiveDate;
use web_time::Instant;

use crate::event::{AppEvent, FetchRequest, FetchResult, ImageKey, StaticKind};
use crate::keys::Key;
use crate::market::{
    diff_books, update_movers, MarketEvent, MarketEventKind, Mover, PageTrade, TrendSeries,
};
use crate::models::{pretty_name, Direction, OrderBook};
use crate::search::{HitKind, SearchIndex};
use crate::store::DataStore;
use crate::ui::sprite::SpriteCache;
use crate::ui::theme::{IconSet, NERD_ICONS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Items,
    Monsters,
    Market,
}

impl View {
    pub const ALL: [View; 3] = [View::Items, View::Monsters, View::Market];

    pub fn next(self) -> View {
        match self {
            View::Items => View::Monsters,
            View::Monsters => View::Market,
            View::Market => View::Items,
        }
    }

    pub fn prev(self) -> View {
        self.next().next()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartRange {
    D7,
    D30,
    D90,
    D180,
}

impl ChartRange {
    pub fn days(self) -> i64 {
        match self {
            ChartRange::D7 => 7,
            ChartRange::D30 => 30,
            ChartRange::D90 => 90,
            ChartRange::D180 => 180,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ChartRange::D7 => "7d",
            ChartRange::D30 => "30d",
            ChartRange::D90 => "90d",
            ChartRange::D180 => "180d",
        }
    }

    pub fn shorter(self) -> ChartRange {
        match self {
            ChartRange::D7 => ChartRange::D7,
            ChartRange::D30 => ChartRange::D7,
            ChartRange::D90 => ChartRange::D30,
            ChartRange::D180 => ChartRange::D90,
        }
    }

    pub fn longer(self) -> ChartRange {
        match self {
            ChartRange::D7 => ChartRange::D30,
            ChartRange::D30 => ChartRange::D90,
            ChartRange::D90 => ChartRange::D180,
            ChartRange::D180 => ChartRange::D180,
        }
    }

    pub fn window(self, today: NaiveDate) -> (NaiveDate, NaiveDate) {
        (today - chrono::Duration::days(self.days() - 1), today)
    }
}

#[derive(Debug, Clone)]
pub struct ItemDetailState {
    pub name: String,
    pub range: ChartRange,
    pub link_sel: usize,
}

#[derive(Debug, Clone)]
pub struct MonsterDetailState {
    pub name: String,
    pub drop_sel: usize,
}

#[derive(Debug, Clone)]
pub enum Page {
    Item(ItemDetailState),
    Monster(MonsterDetailState),
}

/// Cross-link target rendered in detail pages; Enter follows it.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkTarget {
    Item(String),
    Monster(String),
}

#[derive(Debug, Clone)]
pub struct FuzzyState {
    pub query: String,
    pub sel: usize,
    /// (search entry index, score), best first.
    pub results: Vec<(usize, u32)>,
}

pub enum Overlay {
    None,
    WhichKey,
    Help { scroll: u16 },
    Fuzzy(FuzzyState),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserCol {
    Categories,
    Entries,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Cursor {
    pub sel: usize,
    pub off: usize,
}

impl Cursor {
    pub fn clamp(&mut self, len: usize) {
        if len == 0 {
            self.sel = 0;
        } else if self.sel >= len {
            self.sel = len - 1;
        }
    }

    /// Scroll window so `sel` stays visible with a small margin; returns the
    /// first visible index. Called from drawing with the real viewport height.
    pub fn scroll_to_fit(&mut self, len: usize, height: usize) -> usize {
        if height == 0 || len == 0 {
            self.off = 0;
            return 0;
        }
        let margin = 2.min(height / 3);
        if self.sel < self.off + margin {
            self.off = self.sel.saturating_sub(margin);
        }
        if self.sel + margin >= self.off + height {
            self.off = (self.sel + margin + 1).saturating_sub(height);
        }
        self.off = self.off.min(len.saturating_sub(height.min(len)));
        self.off
    }
}

#[derive(Debug, Clone, Default)]
pub struct FilterState {
    pub text: String,
    pub editing: bool,
}

/// Narrow the items list to entries with live market activity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MarketFilter {
    #[default]
    Off,
    Bid,
    Ask,
    Either,
}

impl MarketFilter {
    pub fn next(self) -> MarketFilter {
        match self {
            MarketFilter::Off => MarketFilter::Bid,
            MarketFilter::Bid => MarketFilter::Ask,
            MarketFilter::Ask => MarketFilter::Either,
            MarketFilter::Either => MarketFilter::Off,
        }
    }

    /// Title-bar label; `None` when inactive.
    pub fn label(self) -> Option<&'static str> {
        match self {
            MarketFilter::Off => None,
            MarketFilter::Bid => Some("has bid"),
            MarketFilter::Ask => Some("has ask"),
            MarketFilter::Either => Some("has orders"),
        }
    }

    fn admits(self, orders: &crate::store::OrderState, name: &str) -> bool {
        if self == MarketFilter::Off {
            return true;
        }
        let Some(item_orders) = orders.by_item.get(name) else {
            return false;
        };
        match self {
            MarketFilter::Off => true,
            MarketFilter::Bid => !item_orders.buys.is_empty(),
            MarketFilter::Ask => !item_orders.sells.is_empty(),
            MarketFilter::Either => !item_orders.buys.is_empty() || !item_orders.sells.is_empty(),
        }
    }
}

#[derive(Debug, Default)]
pub struct BrowserState {
    pub focus: Option<BrowserCol>,
    pub cat: Cursor,
    pub entry: Cursor,
    pub filter: Option<FilterState>,
    pub market_filter: MarketFilter,
}

impl BrowserState {
    pub fn focus(&self) -> BrowserCol {
        self.focus.unwrap_or(BrowserCol::Entries)
    }
}

pub struct DashboardState {
    pub feed: VecDeque<MarketEvent>,
    /// None = follow newest.
    pub feed_sel: Option<usize>,
    pub paused: bool,
    pub poll_secs: u64,
    pub last_poll: Option<Instant>,
    pub trend: TrendSeries,
    pub movers: HashMap<(String, Direction), Mover>,
    pub prev_book: Option<OrderBook>,
    /// Number of completed polls this session.
    pub polls: u64,
    /// When the global recent-trades page was last requested.
    pub last_trades_fetch: Option<Instant>,
}

pub const FEED_CAP: usize = 200;
pub const POLL_MIN_SECS: u64 = 30;
pub const POLL_MAX_SECS: u64 = 300;
pub const POLL_DEFAULT_SECS: u64 = 45;
pub const ORDERS_SOFT_TTL_SECS: u64 = 30;
pub const PREFETCH_DEBOUNCE_MS: u64 = 250;
/// Re-scrape the global recent-trades page this often while the Market
/// view is open (matches the fetcher's disk-cache TTL).
pub const TRADES_REFRESH_SECS: u64 = 600;
/// Warm the precise per-item history cache for this many of the most
/// recently traded items (instant charts/previews for hot items).
pub const WARM_ITEMS: usize = 5;
const PAGE_STACK_CAP: usize = 16;

impl Default for DashboardState {
    fn default() -> Self {
        DashboardState {
            feed: VecDeque::new(),
            feed_sel: None,
            paused: false,
            poll_secs: POLL_DEFAULT_SECS,
            last_poll: None,
            trend: TrendSeries::default(),
            movers: HashMap::new(),
            prev_book: None,
            polls: 0,
            last_trades_fetch: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct StatusState {
    pub last_error: Option<String>,
}

pub struct App {
    pub view: View,
    pub pages: Vec<Page>,
    pub overlay: Overlay,
    pub items_browser: BrowserState,
    pub monsters_browser: BrowserState,
    pub dashboard: DashboardState,
    pub store: DataStore,
    pub sprites: SpriteCache,
    pub search: Option<SearchIndex>,
    pub status: StatusState,
    /// Coalesce keys of requests currently in flight.
    pub loading: HashSet<String>,
    pub pending_prefetch: Option<(Instant, ImageKey)>,
    pub pending_g: bool,
    pub spinner_frame: usize,
    pub size: (u16, u16),
    pub icons: &'static IconSet,
    pub dirty: bool,
    pub should_quit: bool,
}

impl Default for App {
    fn default() -> Self {
        Self::new()
    }
}

impl App {
    pub fn new() -> Self {
        App {
            view: View::Items,
            pages: Vec::new(),
            overlay: Overlay::None,
            items_browser: BrowserState {
                focus: Some(BrowserCol::Entries),
                ..Default::default()
            },
            monsters_browser: BrowserState {
                focus: Some(BrowserCol::Entries),
                ..Default::default()
            },
            dashboard: DashboardState::default(),
            store: DataStore::new(),
            sprites: SpriteCache::default(),
            search: None,
            status: StatusState::default(),
            loading: HashSet::new(),
            pending_prefetch: None,
            pending_g: false,
            spinner_frame: 0,
            size: (80, 24),
            icons: &NERD_ICONS,
            dirty: true,
            should_quit: false,
        }
    }

    /// Requests the frontend should issue immediately at startup.
    pub fn initial_requests(&mut self) -> Vec<FetchRequest> {
        let reqs = vec![
            FetchRequest::Static(StaticKind::Items),
            FetchRequest::Static(StaticKind::Recipes),
            FetchRequest::Static(StaticKind::Monsters),
            FetchRequest::OrderBook { force: false },
            FetchRequest::RecentTrades,
        ];
        self.dashboard.last_trades_fetch = Some(Instant::now());
        for r in &reqs {
            self.loading.insert(r.coalesce_key());
        }
        reqs
    }

    pub fn today(&self) -> NaiveDate {
        chrono::Local::now().date_naive()
    }

    // ------------------------------------------------------------------
    // Reducer
    // ------------------------------------------------------------------

    pub fn update(&mut self, event: AppEvent) -> Vec<FetchRequest> {
        let mut reqs = Vec::new();
        match event {
            AppEvent::Key(key) => self.on_key(key, &mut reqs),
            AppEvent::Resize(w, h) => {
                self.size = (w, h);
                self.dirty = true;
            }
            AppEvent::Tick => self.on_tick(&mut reqs),
            AppEvent::Fetch(result) => self.on_fetch(result, &mut reqs),
        }
        // Drop anything already in flight; record the rest.
        reqs.retain(|r| self.loading.insert(r.coalesce_key()));
        for r in &reqs {
            if let FetchRequest::Image(key) = r {
                self.sprites.mark_loading(key);
            }
        }
        if !reqs.is_empty() {
            self.dirty = true;
        }
        reqs
    }

    // ------------------------------------------------------------------
    // Keys
    // ------------------------------------------------------------------

    fn on_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) {
        self.dirty = true;
        if key == Key::Ctrl('c') {
            self.should_quit = true;
            return;
        }
        self.status.last_error = None;

        // 1. Overlays swallow everything.
        match &self.overlay {
            Overlay::WhichKey => return self.on_whichkey_key(key, reqs),
            Overlay::Help { .. } => return self.on_help_key(key),
            Overlay::Fuzzy(_) => return self.on_fuzzy_key(key, reqs),
            Overlay::None => {}
        }

        // 2. An editing filter swallows text input.
        if self.pages.is_empty() {
            if let Some(browser) = self.current_browser_mut() {
                if browser.filter.as_ref().is_some_and(|f| f.editing) {
                    return self.on_filter_key(key);
                }
            }
        }

        // 3. Pending `g` prefix.
        if self.pending_g {
            self.pending_g = false;
            if key == Key::Char('g') {
                self.goto_top();
            }
            return;
        }

        // 4. Page keymap, falling through to global.
        if !self.pages.is_empty() {
            if self.on_page_key(key, reqs) {
                return;
            }
            return self.on_global_key(key, reqs);
        }

        // 5. View keymap, falling through to global.
        let handled = match self.view {
            View::Items | View::Monsters => self.on_browser_key(key, reqs),
            View::Market => self.on_dashboard_key(key, reqs),
        };
        if !handled {
            self.on_global_key(key, reqs);
        }
    }

    fn on_global_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) {
        match key {
            Key::Char('q') => self.should_quit = true,
            Key::Char('1') => self.switch_view(View::Items),
            Key::Char('2') => self.switch_view(View::Monsters),
            Key::Char('3') => self.switch_view(View::Market),
            Key::Tab => self.switch_view(self.view.next()),
            Key::BackTab => self.switch_view(self.view.prev()),
            Key::Char(' ') => self.overlay = Overlay::WhichKey,
            Key::Char('?') => self.overlay = Overlay::Help { scroll: 0 },
            Key::Char('r') => self.refresh_current(reqs),
            Key::Esc => self.escape(),
            _ => {}
        }
    }

    fn escape(&mut self) {
        if !matches!(self.overlay, Overlay::None) {
            self.overlay = Overlay::None;
        } else if !self.pages.is_empty() {
            self.pages.pop();
        } else if let Some(browser) = self.current_browser_mut() {
            browser.filter = None;
            // Clearing the filter can land the cursor on a different entry.
            self.after_selection_change();
        } else if self.view == View::Market {
            self.dashboard.feed_sel = None;
        }
    }

    fn switch_view(&mut self, view: View) {
        self.view = view;
        self.pages.clear();
        self.overlay = Overlay::None;
        // The newly visible browser already has a selection; make sure its
        // sprite gets fetched.
        self.after_selection_change();
    }

    fn on_whichkey_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) {
        self.overlay = Overlay::None;
        match key {
            Key::Char('f') => self.open_fuzzy(),
            Key::Char('i') => self.switch_view(View::Items),
            Key::Char('n') => self.switch_view(View::Monsters),
            Key::Char('m') => self.switch_view(View::Market),
            Key::Char('r') => self.refresh_all(reqs),
            Key::Char('?') => self.overlay = Overlay::Help { scroll: 0 },
            Key::Char('q') => self.should_quit = true,
            _ => {}
        }
    }

    fn on_help_key(&mut self, key: Key) {
        match key {
            Key::Esc | Key::Char('q') | Key::Char('?') => self.overlay = Overlay::None,
            Key::Char('j') | Key::Down => {
                if let Overlay::Help { scroll } = &mut self.overlay {
                    *scroll = scroll.saturating_add(1);
                }
            }
            Key::Char('k') | Key::Up => {
                if let Overlay::Help { scroll } = &mut self.overlay {
                    *scroll = scroll.saturating_sub(1);
                }
            }
            _ => {}
        }
    }

    fn open_fuzzy(&mut self) {
        let results = match &mut self.search {
            Some(index) => index.query(""),
            None => Vec::new(),
        };
        self.overlay = Overlay::Fuzzy(FuzzyState {
            query: String::new(),
            sel: 0,
            results,
        });
    }

    fn on_fuzzy_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) {
        let Overlay::Fuzzy(mut state) = std::mem::replace(&mut self.overlay, Overlay::None) else {
            return;
        };
        let mut closed = false;
        match key {
            Key::Esc => closed = true,
            Key::Enter => {
                if let Some(&(entry_idx, _)) = state.results.get(state.sel) {
                    if let Some(index) = &self.search {
                        let entry = index.entries[entry_idx].clone();
                        closed = true;
                        match entry.kind {
                            HitKind::Item => self.jump_to_item(&entry.name, reqs),
                            HitKind::Monster => self.jump_to_monster(&entry.name, reqs),
                        }
                    }
                }
            }
            Key::Ctrl('n') | Key::Down => {
                if !state.results.is_empty() {
                    state.sel = (state.sel + 1).min(state.results.len() - 1);
                }
            }
            Key::Ctrl('p') | Key::Up => state.sel = state.sel.saturating_sub(1),
            Key::Ctrl('u') => {
                state.query.clear();
                self.requery_fuzzy(&mut state);
            }
            Key::Backspace => {
                state.query.pop();
                self.requery_fuzzy(&mut state);
            }
            Key::Char(c) => {
                state.query.push(c);
                self.requery_fuzzy(&mut state);
            }
            _ => {}
        }
        if !closed {
            self.overlay = Overlay::Fuzzy(state);
        }
    }

    fn requery_fuzzy(&mut self, state: &mut FuzzyState) {
        if let Some(index) = &mut self.search {
            state.results = index.query(&state.query);
        }
        state.sel = 0;
    }

    fn on_filter_key(&mut self, key: Key) {
        let view = self.view;
        {
            let Some(browser) = self.current_browser_mut() else {
                return;
            };
            match key {
                Key::Esc => browser.filter = None,
                Key::Enter => {
                    if let Some(filter) = browser.filter.as_mut() {
                        filter.editing = false;
                    }
                }
                Key::Backspace => {
                    if let Some(filter) = browser.filter.as_mut() {
                        filter.text.pop();
                    }
                }
                Key::Char(c) => {
                    if let Some(filter) = browser.filter.as_mut() {
                        filter.text.push(c);
                    }
                }
                _ => {}
            }
        }
        // Keep the cursor valid for the narrowed list and prefetch the
        // newly selected sprite.
        let len = self.filtered_entries(view).len();
        if let Some(browser) = self.current_browser_mut() {
            browser.entry.clamp(len);
        }
        self.after_selection_change();
    }

    fn on_browser_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) -> bool {
        let view = self.view;
        // `m` cycles the market filter (items only): off → bid → ask → either.
        if view == View::Items && key == Key::Char('m') {
            self.items_browser.market_filter = self.items_browser.market_filter.next();
            self.items_browser.entry = Cursor::default();
            self.after_selection_change();
            return true;
        }
        let entries_len = self.filtered_entries(view).len();
        let half_page = (self.size.1.saturating_sub(6) / 2).max(1) as usize;
        let cats_len = match view {
            View::Items => self.store.categories.len(),
            View::Monsters => self.store.tiers.len(),
            View::Market => 0,
        };
        let Some(browser) = self.current_browser_mut() else {
            return false;
        };
        let focus = browser.focus();
        let mut selection_changed = false;
        match key {
            Key::Char('j') | Key::Down => match focus {
                BrowserCol::Categories => {
                    if browser.cat.sel + 1 < cats_len {
                        browser.cat.sel += 1;
                        browser.entry = Cursor::default();
                        selection_changed = true;
                    }
                }
                BrowserCol::Entries => {
                    if browser.entry.sel + 1 < entries_len {
                        browser.entry.sel += 1;
                        selection_changed = true;
                    }
                }
            },
            Key::Char('k') | Key::Up => match focus {
                BrowserCol::Categories => {
                    if browser.cat.sel > 0 {
                        browser.cat.sel -= 1;
                        browser.entry = Cursor::default();
                        selection_changed = true;
                    }
                }
                BrowserCol::Entries => {
                    if browser.entry.sel > 0 {
                        browser.entry.sel -= 1;
                        selection_changed = true;
                    }
                }
            },
            Key::Char('h') | Key::Left => browser.focus = Some(BrowserCol::Categories),
            Key::Char('l') | Key::Right => match focus {
                BrowserCol::Categories => browser.focus = Some(BrowserCol::Entries),
                BrowserCol::Entries => {
                    self.open_selected_entry(reqs);
                    return true;
                }
            },
            Key::Enter => {
                if focus == BrowserCol::Categories {
                    browser.focus = Some(BrowserCol::Entries);
                } else {
                    self.open_selected_entry(reqs);
                }
                return true;
            }
            Key::Char('g') => self.pending_g = true,
            Key::Char('G') | Key::End => match focus {
                BrowserCol::Categories => {
                    browser.cat.sel = cats_len.saturating_sub(1);
                    browser.entry = Cursor::default();
                    selection_changed = true;
                }
                BrowserCol::Entries => {
                    browser.entry.sel = entries_len.saturating_sub(1);
                    selection_changed = true;
                }
            },
            Key::Ctrl('d') | Key::PageDown => {
                if focus == BrowserCol::Entries && entries_len > 0 {
                    browser.entry.sel = (browser.entry.sel + half_page).min(entries_len - 1);
                    selection_changed = true;
                }
            }
            Key::Ctrl('u') | Key::PageUp => {
                if focus == BrowserCol::Entries {
                    browser.entry.sel = browser.entry.sel.saturating_sub(half_page);
                    selection_changed = true;
                }
            }
            Key::Char('/') => {
                browser.filter = Some(FilterState {
                    text: String::new(),
                    editing: true,
                });
                browser.focus = Some(BrowserCol::Entries);
            }
            _ => return false,
        }
        if selection_changed {
            self.after_selection_change();
        }
        true
    }

    fn goto_top(&mut self) {
        match self.view {
            View::Items | View::Monsters => {
                if let Some(browser) = self.current_browser_mut() {
                    match browser.focus() {
                        BrowserCol::Categories => {
                            browser.cat = Cursor::default();
                            browser.entry = Cursor::default();
                        }
                        BrowserCol::Entries => browser.entry = Cursor::default(),
                    }
                }
                self.after_selection_change();
            }
            View::Market => {
                if !self.dashboard.feed.is_empty() {
                    self.dashboard.feed_sel = Some(0);
                }
            }
        }
    }

    fn on_dashboard_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) -> bool {
        let feed_len = self.dashboard.feed.len();
        match key {
            Key::Char('j') | Key::Down => {
                let next = match self.dashboard.feed_sel {
                    None => 0,
                    Some(i) => (i + 1).min(feed_len.saturating_sub(1)),
                };
                if feed_len > 0 {
                    self.dashboard.feed_sel = Some(next);
                }
            }
            Key::Char('k') | Key::Up => {
                if let Some(i) = self.dashboard.feed_sel {
                    self.dashboard.feed_sel = if i == 0 { None } else { Some(i - 1) };
                }
            }
            Key::Char('g') => self.pending_g = true,
            Key::Char('G') => self.dashboard.feed_sel = None,
            Key::Char('p') => self.dashboard.paused = !self.dashboard.paused,
            Key::Char('+') | Key::Char('=') => {
                self.dashboard.poll_secs = self
                    .dashboard
                    .poll_secs
                    .saturating_sub(15)
                    .max(POLL_MIN_SECS);
            }
            Key::Char('-') => {
                self.dashboard.poll_secs = (self.dashboard.poll_secs + 15).min(POLL_MAX_SECS);
            }
            Key::Enter => {
                if let Some(i) = self.dashboard.feed_sel {
                    if let Some(event) = self.dashboard.feed.get(i) {
                        let name = event.item.clone();
                        self.open_item_detail(&name, reqs);
                    }
                }
            }
            _ => return false,
        }
        true
    }

    fn on_page_key(&mut self, key: Key, reqs: &mut Vec<FetchRequest>) -> bool {
        enum PageRef {
            Item {
                name: String,
                range: ChartRange,
                link_sel: usize,
            },
            Monster {
                name: String,
                drop_sel: usize,
            },
        }
        let snapshot = match self.pages.last() {
            Some(Page::Item(s)) => PageRef::Item {
                name: s.name.clone(),
                range: s.range,
                link_sel: s.link_sel,
            },
            Some(Page::Monster(s)) => PageRef::Monster {
                name: s.name.clone(),
                drop_sel: s.drop_sel,
            },
            None => return false,
        };

        match snapshot {
            PageRef::Item {
                name,
                range,
                link_sel,
            } => match key {
                Key::Char('h') => {
                    self.pages.pop();
                    true
                }
                Key::Char('[') | Key::Char(']') => {
                    let new_range = if key == Key::Char('[') {
                        range.shorter()
                    } else {
                        range.longer()
                    };
                    if let Some(Page::Item(s)) = self.pages.last_mut() {
                        s.range = new_range;
                    }
                    self.request_history(&name, new_range, false, reqs);
                    true
                }
                Key::Char('j') | Key::Down => {
                    let len = self.item_links(&name).len();
                    if let Some(Page::Item(s)) = self.pages.last_mut() {
                        if len > 0 {
                            s.link_sel = (s.link_sel + 1).min(len - 1);
                        }
                    }
                    true
                }
                Key::Char('k') | Key::Up => {
                    if let Some(Page::Item(s)) = self.pages.last_mut() {
                        s.link_sel = s.link_sel.saturating_sub(1);
                    }
                    true
                }
                Key::Enter => {
                    if let Some((_, _, target)) = self.item_links(&name).get(link_sel) {
                        match target.clone() {
                            LinkTarget::Item(n) => self.open_item_detail(&n, reqs),
                            LinkTarget::Monster(n) => self.open_monster_detail(&n, reqs),
                        }
                    }
                    true
                }
                Key::Char('r') => {
                    reqs.push(FetchRequest::OrderBook { force: true });
                    self.request_history(&name, range, true, reqs);
                    let img = ImageKey::Item(name);
                    if self.sprites.needs_fetch(&img) {
                        reqs.push(FetchRequest::Image(img));
                    }
                    true
                }
                _ => false,
            },
            PageRef::Monster { name, drop_sel } => match key {
                Key::Char('h') => {
                    self.pages.pop();
                    true
                }
                Key::Char('j') | Key::Down => {
                    let len = self
                        .store
                        .monster(&name)
                        .map(|m| m.drops.len())
                        .unwrap_or(0);
                    if let Some(Page::Monster(s)) = self.pages.last_mut() {
                        if len > 0 {
                            s.drop_sel = (s.drop_sel + 1).min(len - 1);
                        }
                    }
                    true
                }
                Key::Char('k') | Key::Up => {
                    if let Some(Page::Monster(s)) = self.pages.last_mut() {
                        s.drop_sel = s.drop_sel.saturating_sub(1);
                    }
                    true
                }
                Key::Enter => {
                    let target = self
                        .store
                        .monster(&name)
                        .and_then(|m| m.drops.get(drop_sel).map(|d| d.item.clone()));
                    if let Some(item) = target {
                        if self.store.item(&item).is_some() {
                            self.open_item_detail(&item, reqs);
                        }
                    }
                    true
                }
                _ => false,
            },
        }
    }

    // ------------------------------------------------------------------
    // Navigation helpers
    // ------------------------------------------------------------------

    pub fn current_browser(&self) -> Option<&BrowserState> {
        match self.view {
            View::Items => Some(&self.items_browser),
            View::Monsters => Some(&self.monsters_browser),
            View::Market => None,
        }
    }

    pub fn current_browser_mut(&mut self) -> Option<&mut BrowserState> {
        match self.view {
            View::Items => Some(&mut self.items_browser),
            View::Monsters => Some(&mut self.monsters_browser),
            View::Market => None,
        }
    }

    /// Indices (into items or monsters) visible in the entries column for
    /// the selected category/tier, narrowed by the active filter.
    pub fn filtered_entries(&self, view: View) -> Vec<usize> {
        let (browser, members): (&BrowserState, &[usize]) = match view {
            View::Items => {
                let b = &self.items_browser;
                let cat = self.store.categories.get(b.cat.sel);
                (b, cat.map(|c| c.members.as_slice()).unwrap_or(&[]))
            }
            View::Monsters => {
                let b = &self.monsters_browser;
                let tier = self.store.tiers.get(b.cat.sel);
                (b, tier.map(|t| t.members.as_slice()).unwrap_or(&[]))
            }
            View::Market => return Vec::new(),
        };
        let needle = browser
            .filter
            .as_ref()
            .map(|f| f.text.to_lowercase())
            .unwrap_or_default();
        let market_filter = browser.market_filter;
        members
            .iter()
            .copied()
            .filter(|&i| {
                let name = match view {
                    View::Items => &self.store.items[i].name,
                    View::Monsters => &self.store.monsters[i].name,
                    View::Market => unreachable!(),
                };
                if view == View::Items && !market_filter.admits(&self.store.orders, name) {
                    return false;
                }
                needle.is_empty()
                    || name.replace('_', " ").contains(&needle)
                    || pretty_name(name).to_lowercase().contains(&needle)
            })
            .collect()
    }

    /// The name selected in the current browser, if any.
    pub fn selected_entry_name(&self) -> Option<String> {
        let view = self.view;
        let browser = self.current_browser()?;
        let entries = self.filtered_entries(view);
        let &idx = entries.get(browser.entry.sel)?;
        Some(match view {
            View::Items => self.store.items[idx].name.clone(),
            View::Monsters => self.store.monsters[idx].name.clone(),
            View::Market => return None,
        })
    }

    fn after_selection_change(&mut self) {
        if let Some(name) = self.selected_entry_name() {
            let key = match self.view {
                View::Items => ImageKey::Item(name),
                View::Monsters => ImageKey::Monster(name),
                View::Market => return,
            };
            if self.sprites.needs_fetch(&key) {
                self.pending_prefetch = Some((Instant::now(), key));
            } else {
                self.pending_prefetch = None;
            }
        }
    }

    fn open_selected_entry(&mut self, reqs: &mut Vec<FetchRequest>) {
        let Some(name) = self.selected_entry_name() else {
            return;
        };
        match self.view {
            View::Items => self.open_item_detail(&name, reqs),
            View::Monsters => self.open_monster_detail(&name, reqs),
            View::Market => {}
        }
    }

    fn push_page(&mut self, page: Page) {
        if self.pages.len() >= PAGE_STACK_CAP {
            self.pages.remove(0);
        }
        self.pages.push(page);
    }

    pub fn open_item_detail(&mut self, name: &str, reqs: &mut Vec<FetchRequest>) {
        let state = ItemDetailState {
            name: name.to_string(),
            range: ChartRange::D30,
            link_sel: 0,
        };
        if self
            .store
            .orders
            .age_secs()
            .is_none_or(|a| a > ORDERS_SOFT_TTL_SECS)
        {
            reqs.push(FetchRequest::OrderBook { force: false });
        }
        self.request_history(name, state.range, false, reqs);
        let key = ImageKey::Item(name.to_string());
        if self.sprites.needs_fetch(&key) {
            reqs.push(FetchRequest::Image(key));
        }
        self.push_page(Page::Item(state));
    }

    pub fn open_monster_detail(&mut self, name: &str, reqs: &mut Vec<FetchRequest>) {
        let key = ImageKey::Monster(name.to_string());
        if self.sprites.needs_fetch(&key) {
            reqs.push(FetchRequest::Image(key));
        }
        if self
            .store
            .orders
            .age_secs()
            .is_none_or(|a| a > ORDERS_SOFT_TTL_SECS)
        {
            reqs.push(FetchRequest::OrderBook { force: false });
        }
        self.push_page(Page::Monster(MonsterDetailState {
            name: name.to_string(),
            drop_sel: 0,
        }));
    }

    fn request_history(
        &mut self,
        item: &str,
        range: ChartRange,
        force: bool,
        reqs: &mut Vec<FetchRequest>,
    ) {
        let (start, end) = range.window(self.today());
        self.request_history_window(item, start, end, force, reqs);
    }

    fn request_history_window(
        &mut self,
        item: &str,
        start: NaiveDate,
        end: NaiveDate,
        force: bool,
        reqs: &mut Vec<FetchRequest>,
    ) {
        let covered = self
            .store
            .histories
            .get(item)
            .is_some_and(|h| h.covers(start, end));
        if force || !covered {
            reqs.push(FetchRequest::History {
                item: item.to_string(),
                start,
                end,
                force,
            });
        }
    }

    fn jump_to_item(&mut self, name: &str, reqs: &mut Vec<FetchRequest>) {
        self.view = View::Items;
        self.pages.clear();
        if let Some(&idx) = self.store.item_by_name.get(name) {
            self.items_browser.cat = Cursor::default(); // "All" holds every item
            self.items_browser.entry = Cursor { sel: idx, off: 0 };
            self.items_browser.filter = None;
            self.items_browser.focus = Some(BrowserCol::Entries);
        }
        self.open_item_detail(name, reqs);
    }

    fn jump_to_monster(&mut self, name: &str, reqs: &mut Vec<FetchRequest>) {
        self.view = View::Monsters;
        self.pages.clear();
        if let Some(&idx) = self.store.monster_by_name.get(name) {
            self.monsters_browser.cat = Cursor::default();
            self.monsters_browser.entry = Cursor { sel: idx, off: 0 };
            self.monsters_browser.filter = None;
            self.monsters_browser.focus = Some(BrowserCol::Entries);
        }
        self.open_monster_detail(name, reqs);
    }

    /// Cross-links shown in the item detail page:
    /// (icon column, label, target).
    pub fn item_links(&self, name: &str) -> Vec<(LinkKind, String, LinkTarget)> {
        let mut links = Vec::new();
        if let Some(recipe_idxs) = self.store.crafted_by.get(name) {
            for &ri in recipe_idxs {
                let recipe = &self.store.recipes[ri];
                for mat in &recipe.materials {
                    links.push((
                        LinkKind::Material,
                        format!(
                            "{}× {}  ({} lv {})",
                            mat.amount,
                            pretty_name(&mat.item),
                            recipe.skill.label(),
                            recipe.level
                        ),
                        LinkTarget::Item(mat.item.clone()),
                    ));
                }
            }
        }
        if let Some(recipe_idxs) = self.store.used_in.get(name) {
            for &ri in recipe_idxs {
                let recipe = &self.store.recipes[ri];
                links.push((
                    LinkKind::UsedIn,
                    format!(
                        "{}  ({} lv {})",
                        pretty_name(&recipe.item),
                        recipe.skill.label(),
                        recipe.level
                    ),
                    LinkTarget::Item(recipe.item.clone()),
                ));
            }
        }
        if let Some(drops) = self.store.dropped_by.get(name) {
            for &(mi, di) in drops {
                let monster = &self.store.monsters[mi];
                let drop = &monster.drops[di];
                links.push((
                    LinkKind::DroppedBy,
                    format!("{}  ({})", pretty_name(&monster.name), drop.rate_label()),
                    LinkTarget::Monster(monster.name.clone()),
                ));
            }
        }
        links
    }

    // ------------------------------------------------------------------
    // Refresh
    // ------------------------------------------------------------------

    fn refresh_current(&mut self, reqs: &mut Vec<FetchRequest>) {
        match self.view {
            View::Items => {
                reqs.push(FetchRequest::Static(StaticKind::Items));
                reqs.push(FetchRequest::Static(StaticKind::Recipes));
                reqs.push(FetchRequest::OrderBook { force: true });
            }
            View::Monsters => {
                reqs.push(FetchRequest::Static(StaticKind::Monsters));
                reqs.push(FetchRequest::OrderBook { force: true });
            }
            View::Market => {
                reqs.push(FetchRequest::OrderBook { force: true });
                self.dashboard.last_poll = Some(Instant::now());
            }
        }
    }

    fn refresh_all(&mut self, reqs: &mut Vec<FetchRequest>) {
        reqs.push(FetchRequest::Static(StaticKind::Items));
        reqs.push(FetchRequest::Static(StaticKind::Recipes));
        reqs.push(FetchRequest::Static(StaticKind::Monsters));
        reqs.push(FetchRequest::OrderBook { force: true });
    }

    // ------------------------------------------------------------------
    // Tick
    // ------------------------------------------------------------------

    fn on_tick(&mut self, reqs: &mut Vec<FetchRequest>) {
        if !self.loading.is_empty() {
            self.spinner_frame = self.spinner_frame.wrapping_add(1);
            self.dirty = true;
        }

        if let Some((at, key)) = &self.pending_prefetch {
            if at.elapsed().as_millis() as u64 >= PREFETCH_DEBOUNCE_MS {
                let key = key.clone();
                self.pending_prefetch = None;
                if self.sprites.needs_fetch(&key) {
                    reqs.push(FetchRequest::Image(key));
                }
            }
        }

        if self.view == View::Market && self.pages.is_empty() {
            self.dirty = true; // ages in the feed tick along
            if !self.dashboard.paused {
                let due = match self.dashboard.last_poll {
                    None => true,
                    Some(t) => t.elapsed().as_secs() >= self.dashboard.poll_secs,
                };
                if due {
                    self.dashboard.last_poll = Some(Instant::now());
                    reqs.push(FetchRequest::OrderBook { force: false });
                }
                // The global trades page changes slowly; re-scrape gently.
                let trades_due = match self.dashboard.last_trades_fetch {
                    None => true,
                    Some(t) => t.elapsed().as_secs() >= TRADES_REFRESH_SECS,
                };
                if trades_due {
                    self.dashboard.last_trades_fetch = Some(Instant::now());
                    reqs.push(FetchRequest::RecentTrades);
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Fetch results
    // ------------------------------------------------------------------

    /// Replace the feed's seeded trades with the latest scrape of the
    /// global recent-trades table. Live diff events are untouched; the
    /// merged feed stays sorted newest-first. Page timestamps are calendar
    /// dates only, so they anchor at local midnight and render as date ages.
    fn fold_page_trades(&mut self, trades: &[PageTrade]) {
        self.dashboard
            .feed
            .retain(|e| !(matches!(e.kind, MarketEventKind::Trade { .. }) && e.date_only));
        for trade in trades {
            let midnight = trade.date.and_time(chrono::NaiveTime::MIN);
            let Some(at_clock) = midnight.and_local_timezone(chrono::Local).earliest() else {
                continue;
            };
            self.dashboard.feed.push_back(MarketEvent {
                item: trade.item.clone(),
                direction: Direction::Sell,
                kind: MarketEventKind::Trade {
                    price: trade.price,
                    qty: trade.qty,
                },
                at_clock,
                date_only: true,
            });
        }
        let mut sorted: Vec<MarketEvent> = self.dashboard.feed.drain(..).collect();
        // Stable sort: same-day page trades all anchor at midnight, so the
        // page's own newest-first order is preserved among them, and live
        // events (real timestamps) sort above them within the day.
        sorted.sort_by_key(|e| std::cmp::Reverse(e.at_clock));
        sorted.truncate(FEED_CAP);
        self.dashboard.feed = sorted.into();
    }

    fn on_fetch(&mut self, result: FetchResult, reqs: &mut Vec<FetchRequest>) {
        self.dirty = true;
        match result {
            FetchResult::Static { kind, result } => {
                self.loading
                    .remove(&FetchRequest::Static(kind).coalesce_key());
                if let Err(err) = &result {
                    self.status.last_error = Some(format!("{kind:?}: {err}"));
                }
                self.store.apply_static(kind, result);
                if self.store.statics_ready() {
                    self.search = Some(SearchIndex::build(&self.store));
                }
                // The freshly loaded list gives the browser its first real
                // selection; prefetch that sprite (nothing else does on
                // initial load).
                self.after_selection_change();
            }
            FetchResult::OrderBook(result) => {
                self.loading
                    .remove(&FetchRequest::OrderBook { force: false }.coalesce_key());
                match result {
                    Ok(snap) => {
                        if let Some(prev) = &self.dashboard.prev_book {
                            let mut events = diff_books(prev, &snap.data);
                            // Newest first in the feed.
                            events.reverse();
                            for event in events {
                                self.dashboard.feed.push_front(event);
                            }
                            self.dashboard.feed.truncate(FEED_CAP);
                        }
                        self.dashboard.trend.sample(&snap.data);
                        update_movers(&mut self.dashboard.movers, &snap.data);
                        self.dashboard.prev_book = Some(snap.data.clone());
                        self.dashboard.polls += 1;
                        self.store.orders.apply(snap);
                    }
                    Err(err) => {
                        self.status.last_error = Some(format!("order book: {err}"));
                        self.store.orders.error = Some(err.to_string());
                    }
                }
            }
            FetchResult::History {
                item,
                start,
                end,
                result,
            } => {
                self.loading.remove(
                    &FetchRequest::History {
                        item: item.clone(),
                        start,
                        end,
                        force: false,
                    }
                    .coalesce_key(),
                );
                match result {
                    Ok(snap) => {
                        // Never let a narrow window shrink a wider one
                        // already fetched for a chart.
                        let wider_exists = self.store.histories.get(&item).is_some_and(|e| {
                            e.start <= start && e.end >= end && (e.start < start || e.end > end)
                        });
                        if !wider_exists {
                            self.store.histories.insert(
                                item,
                                crate::store::HistoryEntry {
                                    start,
                                    end,
                                    rows: snap.data,
                                    freshness: snap.freshness,
                                    fetched_at: Instant::now(),
                                },
                            );
                        }
                    }
                    Err(err) => {
                        self.status.last_error = Some(format!("history {item}: {err}"));
                    }
                }
            }
            FetchResult::RecentTrades(result) => {
                self.loading
                    .remove(&FetchRequest::RecentTrades.coalesce_key());
                match result {
                    Ok(snap) => {
                        // Warm the precise per-item history cache for the
                        // most recently traded items: instant charts,
                        // previews and trade lists for what's hot.
                        let mut seen = HashSet::new();
                        let warm: Vec<String> = snap
                            .data
                            .iter()
                            .map(|t| t.item.clone())
                            .filter(|item| seen.insert(item.clone()))
                            .take(WARM_ITEMS)
                            .collect();
                        self.fold_page_trades(&snap.data);
                        for item in warm {
                            self.request_history(&item, ChartRange::D30, false, reqs);
                        }
                    }
                    Err(err) => {
                        self.status.last_error = Some(format!("recent trades: {err}"));
                    }
                }
            }
            FetchResult::Image { key, result } => {
                self.loading
                    .remove(&FetchRequest::Image(key.clone()).coalesce_key());
                match result {
                    Ok(bytes) => self.sprites.insert_bytes(key, &bytes),
                    Err(_) => self.sprites.insert_failed(key),
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    Material,
    UsedIn,
    DroppedBy,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{Snapshot, StaticPayload};
    use crate::models::Item;

    fn app_with_items() -> App {
        let mut app = App::new();
        let items = ["bones", "iron_bar", "iron_sword"]
            .iter()
            .map(|n| Item {
                name: n.to_string(),
                description: String::new(),
                max_stack: 1,
                price: 1,
                tradable: true,
            })
            .collect();
        app.update(AppEvent::Fetch(FetchResult::Static {
            kind: StaticKind::Items,
            result: Ok(Snapshot::fresh(StaticPayload::Items(items))),
        }));
        app
    }

    #[test]
    fn space_opens_whichkey_then_routes() {
        let mut app = app_with_items();
        app.update(AppEvent::Key(Key::Char(' ')));
        assert!(matches!(app.overlay, Overlay::WhichKey));
        app.update(AppEvent::Key(Key::Char('m')));
        assert!(matches!(app.overlay, Overlay::None));
        assert_eq!(app.view, View::Market);
    }

    #[test]
    fn space_reaches_fuzzy_query_as_literal() {
        let mut app = app_with_items();
        app.update(AppEvent::Key(Key::Char(' ')));
        app.update(AppEvent::Key(Key::Char('f')));
        assert!(matches!(app.overlay, Overlay::Fuzzy(_)));
        app.update(AppEvent::Key(Key::Char('i')));
        app.update(AppEvent::Key(Key::Char(' ')));
        app.update(AppEvent::Key(Key::Char('b')));
        match &app.overlay {
            Overlay::Fuzzy(state) => assert_eq!(state.query, "i b"),
            _ => panic!("fuzzy overlay should still be open"),
        }
    }

    #[test]
    fn filter_swallows_global_keys() {
        let mut app = app_with_items();
        app.update(AppEvent::Key(Key::Char('/')));
        app.update(AppEvent::Key(Key::Char('q')));
        assert!(!app.should_quit, "q must go into the filter text");
        match app.items_browser.filter.as_ref() {
            Some(f) => assert_eq!(f.text, "q"),
            None => panic!("filter should be active"),
        }
    }

    #[test]
    fn gg_then_shift_g_jump_top_and_bottom() {
        let mut app = app_with_items();
        app.update(AppEvent::Key(Key::Char('G')));
        assert_eq!(app.items_browser.entry.sel, 2);
        app.update(AppEvent::Key(Key::Char('g')));
        app.update(AppEvent::Key(Key::Char('g')));
        assert_eq!(app.items_browser.entry.sel, 0);
    }

    #[test]
    fn enter_pushes_detail_and_esc_pops() {
        let mut app = app_with_items();
        let reqs = app.update(AppEvent::Key(Key::Enter));
        assert_eq!(app.pages.len(), 1);
        // Opening a detail wants order book + history + image.
        assert!(reqs
            .iter()
            .any(|r| matches!(r, FetchRequest::OrderBook { .. })));
        assert!(reqs
            .iter()
            .any(|r| matches!(r, FetchRequest::History { .. })));
        assert!(reqs.iter().any(|r| matches!(r, FetchRequest::Image(_))));
        app.update(AppEvent::Key(Key::Esc));
        assert!(app.pages.is_empty());
    }

    #[test]
    fn duplicate_requests_coalesce() {
        let mut app = app_with_items();
        let first = app.update(AppEvent::Key(Key::Enter));
        assert!(!first.is_empty());
        app.update(AppEvent::Key(Key::Esc));
        let second = app.update(AppEvent::Key(Key::Enter));
        assert!(
            second.is_empty(),
            "same fetches must not be re-issued while in flight: {second:?}"
        );
    }

    #[test]
    fn initial_load_prefetches_selected_sprite() {
        let app = app_with_items();
        match &app.pending_prefetch {
            Some((_, ImageKey::Item(name))) => assert_eq!(name, "bones", "first sorted item"),
            other => panic!("static load must queue a sprite prefetch, got {other:?}"),
        }
    }

    #[test]
    fn view_switch_clears_pages() {
        let mut app = app_with_items();
        app.update(AppEvent::Key(Key::Enter));
        assert!(!app.pages.is_empty());
        app.update(AppEvent::Key(Key::Char('2')));
        assert!(app.pages.is_empty());
        assert_eq!(app.view, View::Monsters);
    }

    #[test]
    fn market_filter_cycles_and_narrows_items() {
        use crate::models::{Order, OrderBook};

        let mut app = app_with_items(); // bones, iron_bar, iron_sword
        let book = OrderBook {
            orders: vec![
                Order {
                    item_name: "iron_bar".into(),
                    item_price: 100,
                    direction: Direction::Buy,
                    available: 5,
                },
                Order {
                    item_name: "bones".into(),
                    item_price: 7,
                    direction: Direction::Sell,
                    available: 3,
                },
            ],
        };
        app.update(AppEvent::Fetch(FetchResult::OrderBook(Ok(
            Snapshot::fresh(book),
        ))));

        let names = |app: &App| -> Vec<String> {
            app.filtered_entries(View::Items)
                .iter()
                .map(|&i| app.store.items[i].name.clone())
                .collect()
        };

        assert_eq!(names(&app).len(), 3);
        app.update(AppEvent::Key(Key::Char('m'))); // bid
        assert_eq!(names(&app), vec!["iron_bar".to_string()]);
        app.update(AppEvent::Key(Key::Char('m'))); // ask
        assert_eq!(names(&app), vec!["bones".to_string()]);
        app.update(AppEvent::Key(Key::Char('m'))); // either
        assert_eq!(names(&app).len(), 2);
        app.update(AppEvent::Key(Key::Char('m'))); // off
        assert_eq!(names(&app).len(), 3);
    }

    #[test]
    fn recent_trades_page_seeds_feed_and_warms_history() {
        use crate::market::PageTrade;

        let mut app = app_with_items();
        let today = app.today();
        let trades = vec![
            PageTrade {
                item: "iron_bar".into(),
                qty: 8,
                price: 30_000,
                date: today,
            },
            PageTrade {
                item: "bones".into(),
                qty: 2,
                price: 150,
                date: today - chrono::Duration::days(1),
            },
            PageTrade {
                item: "iron_bar".into(),
                qty: 1,
                price: 29_000,
                date: today - chrono::Duration::days(2),
            },
        ];
        let reqs = app.update(AppEvent::Fetch(FetchResult::RecentTrades(Ok(
            Snapshot::fresh(trades.clone()),
        ))));

        // All page rows land in the feed, newest first, marked date-only.
        let feed: Vec<_> = app.dashboard.feed.iter().collect();
        assert_eq!(feed.len(), 3);
        assert!(feed.iter().all(|e| e.date_only));
        assert_eq!(feed[0].item, "iron_bar");
        assert_eq!(feed[0].age_label(), "today");
        assert_eq!(feed[1].age_label(), "1d");
        assert!(matches!(
            feed[0].kind,
            MarketEventKind::Trade {
                price: 30_000,
                qty: 8
            }
        ));

        // Unique recently-traded items get their history cache warmed.
        let warmed: Vec<&FetchRequest> = reqs
            .iter()
            .filter(|r| matches!(r, FetchRequest::History { .. }))
            .collect();
        assert_eq!(warmed.len(), 2, "two unique items: {reqs:?}");

        // A re-scrape replaces seeded rows instead of duplicating them.
        app.loading.clear();
        app.update(AppEvent::Fetch(FetchResult::RecentTrades(Ok(
            Snapshot::fresh(trades),
        ))));
        assert_eq!(app.dashboard.feed.len(), 3, "no duplicates after refresh");
    }
}
