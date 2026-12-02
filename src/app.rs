//! App state and input handling. Drawing lives in `ui.rs`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::candles::ChartStyle;
use crate::command::{self, Command, Range};
use crate::config::Config;
use crate::data::fundamentals::Fundamentals;
use crate::data::history::History;
use crate::data::movers::Movers;
use crate::data::news::News;
use crate::data::{Feed, FeedState, LiveQuote, Request, Source, Update, crypto};
use crate::keys_form::{FormAction, KeysForm};
use crate::portfolio::{self, Portfolio};
use crate::sample;
use crate::studies::Study;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Watchlist,
    Portfolio,
    Chart,
    Stats,
    News,
    Movers,
}

impl Panel {
    /// Order used by Tab / Shift+Tab: left to right, top to bottom.
    pub const ORDER: [Panel; 6] =
        [Panel::Watchlist, Panel::Portfolio, Panel::Chart, Panel::Stats, Panel::News, Panel::Movers];

    /// The word for this panel on the command line (`sontara news`).
    pub fn key(self) -> &'static str {
        match self {
            Panel::Watchlist => "watchlist",
            Panel::Portfolio => "portfolio",
            Panel::Chart => "chart",
            Panel::Stats => "stats",
            Panel::News => "news",
            Panel::Movers => "movers",
        }
    }

    pub fn parse(s: &str) -> Option<Panel> {
        match s.to_ascii_lowercase().as_str() {
            "watchlist" | "watch" | "w" => Some(Panel::Watchlist),
            "portfolio" | "pf" | "hold" | "holdings" => Some(Panel::Portfolio),
            "chart" | "gp" => Some(Panel::Chart),
            "stats" | "keystats" | "signals" => Some(Panel::Stats),
            "news" | "n" => Some(Panel::News),
            "movers" | "mov" => Some(Panel::Movers),
            _ => None,
        }
    }
}

pub struct Status {
    pub text: String,
    pub is_error: bool,
}

pub struct App {
    pub config: Config,
    pub focus: Panel,
    /// Selected row in the watchlist.
    pub selected: usize,
    /// Ticker shown in the chart and stats panels.
    pub ticker: String,
    pub range: Range,
    /// Text in the command bar, and whether keys go to it.
    pub input: String,
    pub typing: bool,
    pub show_help: bool,
    pub confirm_quit: bool,
    pub should_quit: bool,
    pub status: Status,
    /// Where each panel was drawn last frame, for mouse clicks.
    pub panel_rects: Vec<(Panel, Rect)>,
    /// Latest live price per symbol (`BTC`, `AAPL`), from the data feeds.
    pub quotes: HashMap<String, LiveQuote>,
    /// State of each live feed, shown at the bottom right.
    pub feeds: HashMap<Feed, FeedState>,
    /// The API key screen, when open.
    pub keys_form: Option<KeysForm>,
    /// Requests for the background side, sent by the main loop.
    pub outbox: Vec<Request>,
    /// Price history per (ticker, range), loaded on demand.
    pub charts: HashMap<(String, Range), Chart>,
    /// Headlines per ticker.
    pub news: HashMap<String, Cached<News>>,
    /// Market-wide gainers and losers (needs Alpaca keys).
    pub movers: Option<Cached<Movers>>,
    /// Set when this window shows one panel only (`sontara news`).
    pub solo: Option<Panel>,
    /// Highlighted headline in the news panel.
    pub news_selected: usize,
    /// Company numbers per stock ticker.
    pub fundamentals: HashMap<String, Cached<Fundamentals>>,
    /// What you hold, from portfolio.toml.
    pub portfolio: Portfolio,
    /// Highlighted row in the portfolio panel.
    pub pf_selected: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

/// Something loaded from the network, and when it was last asked for.
pub struct Cached<T> {
    pub state: Load<T>,
    pub at: Instant,
}

pub type ChartState = Load<History>;
pub type Chart = Cached<History>;

impl<T> Cached<T> {
    pub fn new(state: Load<T>) -> Self {
        Self { state, at: Instant::now() }
    }

    /// Ready data stays fresh for `fresh_for`; a load in progress or a
    /// failed one is retried after 30 seconds.
    fn expired(&self, fresh_for: Duration) -> bool {
        let max = if matches!(self.state, Load::Ready(_)) { fresh_for } else { Duration::from_secs(30) };
        self.at.elapsed() > max
    }
}

/// Decides whether to (re)load what sits in `slot`, and marks the load as
/// started. Old data stays on screen while the new copy loads.
fn due<T>(slot: &mut Option<Cached<T>>, fresh_for: Duration) -> bool {
    match slot {
        Some(c) if !c.expired(fresh_for) => false,
        Some(c) => {
            c.at = Instant::now();
            if matches!(c.state, Load::Failed(_)) {
                c.state = Load::Loading;
            }
            true
        }
        None => {
            *slot = Some(Cached::new(Load::Loading));
            true
        }
    }
}

/// Same as `due`, for one entry of a map.
fn due_in<K: std::hash::Hash + Eq + Clone, T>(map: &mut HashMap<K, Cached<T>>, key: &K, fresh_for: Duration) -> bool {
    let mut slot = map.remove(key);
    let go = due(&mut slot, fresh_for);
    map.extend(slot.map(|c| (key.clone(), c)));
    go
}

/// Intraday charts refresh every minute, longer ones every 15 minutes.
fn chart_fresh_for(range: Range) -> Duration {
    match range {
        Range::Day1 | Range::Day5 => Duration::from_secs(60),
        _ => Duration::from_secs(15 * 60),
    }
}

const NEWS_FRESH_FOR: Duration = Duration::from_secs(5 * 60);
const MOVERS_FRESH_FOR: Duration = Duration::from_secs(2 * 60);
const FUNDAMENTALS_FRESH_FOR: Duration = Duration::from_secs(6 * 60 * 60);

/// Where a displayed price comes from, so the screen can label it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Live(Source),
    Stale(Source),
    Sample,
}

pub struct Price {
    pub price: f64,
    pub change_pct: f64,
    pub badge: Badge,
}

impl App {
    pub fn new(config: Config) -> Self {
        let ticker = config.watchlist.first().cloned().unwrap_or_else(|| "AAPL".into());
        Self {
            config,
            focus: Panel::Chart,
            selected: 0,
            ticker,
            range: Range::Year1,
            input: String::new(),
            typing: false,
            show_help: false,
            confirm_quit: false,
            should_quit: false,
            status: Status {
                text: "Connecting to live prices. Type a ticker to open it, or press ? for help.".into(),
                is_error: false,
            },
            panel_rects: Vec::new(),
            quotes: HashMap::new(),
            feeds: HashMap::new(),
            keys_form: None,
            outbox: Vec::new(),
            charts: HashMap::new(),
            news: HashMap::new(),
            movers: None,
            solo: None,
            news_selected: 0,
            fundamentals: HashMap::new(),
            portfolio: Portfolio::default(),
            pf_selected: 0,
        }
    }

    /// Applies one message from the data feeds.
    pub fn on_update(&mut self, u: Update) {
        match u {
            Update::Quote { symbol, price, change_pct, source } => {
                self.quotes.insert(symbol, LiveQuote { price, change_pct, source });
            }
            Update::KeyCheck { key, result } => {
                if let Some(form) = &mut self.keys_form {
                    form.on_check(key, result);
                } else if let Err(e) = result {
                    self.error(e);
                }
            }
            Update::History { symbol, range, result } => {
                self.charts.insert((symbol, range), Cached::new(loaded(result)));
            }
            Update::News { symbol, result } => {
                self.news.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Movers(result) => self.movers = Some(Cached::new(loaded(result))),
            Update::Fundamentals { symbol, result } => {
                self.fundamentals.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Feed(feed, state) => {
                let was_down = matches!(self.feeds.get(&feed), Some(FeedState::Down(_)));
                if let FeedState::Down(msg) = &state {
                    self.error(msg.clone());
                } else if was_down && matches!(state, FeedState::Live(_)) {
                    self.info(format!("{} prices are back.", capitalise(feed.name())));
                }
                self.feeds.insert(feed, state);
            }
        }
    }

    /// The best price we have for a symbol. Live while its feed is up and
    /// streaming from the same source; stale if the feed has since dropped
    /// or moved to another source; sample data if no feed has priced it yet.
    pub fn price(&self, symbol: &str) -> Price {
        let key = symbol.trim_end_matches("-USD");
        if let Some(q) = self.quotes.get(key) {
            let feed = if crypto::is_crypto(symbol) { Feed::Crypto } else { Feed::Stocks };
            let live = self.feeds.get(&feed) == Some(&FeedState::Live(q.source));
            let badge = if live { Badge::Live(q.source) } else { Badge::Stale(q.source) };
            return Price { price: q.price, change_pct: q.change_pct, badge };
        }
        let q = sample::quote(symbol);
        Price { price: q.price, change_pct: q.change_pct, badge: Badge::Sample }
    }

    /// Asks for any history the screen needs: the open chart, and the 1-day
    /// chart behind the key stats. Called once per frame; cheap when cached.
    pub fn request_history(&mut self) {
        // The open chart, the 1-day chart behind the key stats, and the daily
        // bars behind the signals.
        let mut ranges = vec![self.range, Range::Day1, Range::Year1];
        ranges.dedup();
        for range in ranges {
            if due_in(&mut self.charts, &(self.ticker.clone(), range), chart_fresh_for(range)) {
                self.outbox.push(Request::History { symbol: self.ticker.clone(), range });
            }
        }
    }

    /// Asks for the open ticker's news and the market movers when they are
    /// missing or old. Called once per frame, like `request_history`.
    pub fn request_news_and_movers(&mut self) {
        if due_in(&mut self.news, &self.ticker.clone(), NEWS_FRESH_FOR) {
            self.outbox.push(Request::News { symbol: self.ticker.clone() });
        }
        if due(&mut self.movers, MOVERS_FRESH_FOR) {
            self.outbox.push(Request::Movers);
        }
        // Company numbers are for stocks; they change slowly.
        if !crypto::is_crypto(&self.ticker)
            && due_in(&mut self.fundamentals, &self.ticker.clone(), FUNDAMENTALS_FRESH_FOR)
        {
            self.outbox.push(Request::Fundamentals { symbol: self.ticker.clone() });
        }
    }

    pub fn chart_style(&self) -> ChartStyle {
        ChartStyle::parse(&self.config.chart_style).unwrap_or(ChartStyle::Candles)
    }

    pub fn study_on(&self, s: Study) -> bool {
        self.config.studies.iter().any(|k| Study::parse(k) == Some(s))
    }

    pub fn chart(&self, range: Range) -> Option<&ChartState> {
        self.charts.get(&(self.ticker.clone(), range)).map(|c| &c.state)
    }

    pub fn ticker_fundamentals(&self) -> Option<&Load<Fundamentals>> {
        self.fundamentals.get(&self.ticker).map(|c| &c.state)
    }

    pub fn ticker_news(&self) -> Option<&Load<News>> {
        self.news.get(&self.ticker).map(|c| &c.state)
    }

    /// The watchlist's own biggest moves, from real prices only. Shown when
    /// market-wide movers aren't available.
    pub fn watchlist_movers(&self) -> Vec<(String, f64)> {
        let mut list: Vec<(String, f64)> = self
            .config
            .watchlist
            .iter()
            .filter_map(|s| {
                let p = self.price(s);
                (p.badge != Badge::Sample).then(|| (s.clone(), p.change_pct))
            })
            .collect();
        list.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
        list
    }

    /// Watchlist plus the open ticker: everything that needs a price.
    fn followed(&self) -> Vec<String> {
        let mut list = self.config.watchlist.clone();
        for s in self.portfolio.symbols().into_iter().chain([self.ticker.clone()]) {
            if !list.contains(&s) {
                list.push(s);
            }
        }
        list
    }

    /// Stock symbols the stock feed should follow.
    pub fn stock_symbols(&self) -> Vec<String> {
        self.followed().into_iter().filter(|s| !crypto::is_crypto(s)).collect()
    }

    /// Crypto symbols the feed should follow, from the watchlist and the
    /// ticker that is open.
    pub fn crypto_symbols(&self) -> Vec<String> {
        crypto::symbols_in(&self.followed())
    }

    /// Opens the key screen. On first run it only opens if no keys exist.
    pub fn open_keys(&mut self, first_run: bool) {
        let form = KeysForm::load();
        if first_run && !form.all_missing() {
            self.mark_setup_done();
            return;
        }
        self.keys_form = Some(form);
    }

    fn mark_setup_done(&mut self) {
        if !self.config.setup_done {
            self.config.setup_done = true;
            let _ = self.config.save();
        }
    }

    pub fn on_paste(&mut self, text: &str) {
        if let Some(form) = &mut self.keys_form {
            form.on_paste(text);
        } else {
            if !self.typing {
                self.start_typing("");
            }
            self.input.push_str(text.lines().next().unwrap_or(""));
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if let Some(form) = &mut self.keys_form {
            let (action, requests) = form.on_key(key);
            if !requests.is_empty() {
                // Keys were saved: the stock feed reconnects with them.
                self.outbox.push(Request::ReloadKeys);
            }
            self.outbox.extend(requests);
            if let FormAction::Close = action {
                self.keys_form = None;
                self.mark_setup_done();
                self.info("Key screen closed. Open it again any time with the keys command.");
            }
            return;
        }
        if self.confirm_quit {
            match key.code {
                KeyCode::Char('q' | 'y') | KeyCode::Enter => self.should_quit = true,
                _ => {
                    self.confirm_quit = false;
                    self.info("Still here.");
                }
            }
            return;
        }
        if self.typing {
            self.on_typing_key(key);
            return;
        }
        if self.show_help {
            // Any key closes help, so nobody gets stuck in it.
            self.show_help = false;
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => self.should_quit = true,
            KeyCode::Char('k') if ctrl => self.start_typing(""),
            KeyCode::Char('/' | ':') => self.start_typing(""),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('q') => {
                self.confirm_quit = true;
                self.info("Quit Sontara? Press q again to quit, any other key to stay.");
            }
            KeyCode::Tab => self.cycle_focus(1),
            KeyCode::BackTab => self.cycle_focus(-1),
            KeyCode::Up if self.focus == Panel::News => self.move_news(-1),
            KeyCode::Down if self.focus == Panel::News => self.move_news(1),
            KeyCode::Enter if self.focus == Panel::News => self.open_story(),
            KeyCode::Up if self.focus == Panel::Portfolio => self.move_pf(-1),
            KeyCode::Down if self.focus == Panel::Portfolio => self.move_pf(1),
            KeyCode::Enter if self.focus == Panel::Portfolio => self.open_holding(),
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            KeyCode::Left if self.focus == Panel::Chart => self.shift_range(-1),
            KeyCode::Right if self.focus == Panel::Chart => self.shift_range(1),
            KeyCode::Enter if self.focus == Panel::Watchlist => self.open_selected(),
            KeyCode::Esc => self.status.text.clear(),
            // Just start typing: letters go straight to the command bar.
            KeyCode::Char(c) if c.is_ascii_alphanumeric() && !ctrl => self.start_typing(&c.to_string()),
            _ => {}
        }
    }

    fn on_typing_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.typing = false;
                self.input.clear();
            }
            KeyCode::Enter => {
                let line = std::mem::take(&mut self.input);
                self.typing = false;
                if !line.trim().is_empty() {
                    self.run(&line);
                }
            }
            KeyCode::Tab => {
                if let Some(s) = command::suggestions(&self.input).first() {
                    self.input = format!("{} ", s.name);
                }
            }
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char(c) => self.input.push(c),
            _ => {}
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        let Some(&(panel, rect)) = self.panel_rects.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = panel;
                // Rows start one line below the panel's top border.
                if panel == Panel::Watchlist && m.row > rect.y {
                    let row = (m.row - rect.y - 1) as usize;
                    if row < self.config.watchlist.len() {
                        self.selected = row;
                        self.open_selected();
                    }
                }
            }
            MouseEventKind::ScrollDown if panel == Panel::News => self.move_news(1),
            MouseEventKind::ScrollUp if panel == Panel::News => self.move_news(-1),
            MouseEventKind::ScrollDown if panel == Panel::Watchlist => self.move_selection(1),
            MouseEventKind::ScrollUp if panel == Panel::Watchlist => self.move_selection(-1),
            _ => {}
        }
    }

    pub fn run(&mut self, line: &str) {
        match command::parse(line) {
            Ok(cmd) => self.apply(cmd),
            Err(e) => self.error(e.0),
        }
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Open(t) | Command::Crypto(t) => self.open(t),
            Command::Chart(t, r) => {
                self.range = r;
                self.open(t);
            }
            Command::News(t) => {
                self.focus = Panel::News;
                if let Some(t) = t {
                    self.ticker = t;
                }
            }
            Command::WatchAdd(t) => {
                if self.config.watchlist.contains(&t) {
                    self.info(format!("{t} is already on the watchlist."));
                } else {
                    self.config.watchlist.push(t.clone());
                    self.save_config(format!("Added {t} to the watchlist."));
                }
            }
            Command::WatchRemove(t) => {
                let before = self.config.watchlist.len();
                self.config.watchlist.retain(|x| x != &t);
                if self.config.watchlist.len() == before {
                    self.error(format!("{t} isn't on the watchlist."));
                } else {
                    self.selected = self.selected.min(self.config.watchlist.len().saturating_sub(1));
                    self.save_config(format!("Removed {t} from the watchlist."));
                }
            }
            Command::Compare(ts) => self.info(format!("Compare {} is coming in a later step.", ts.join(", "))),
            Command::Movers => self.focus = Panel::Movers,
            Command::Theme(t) if t == "dark" || t == "light" => {
                self.config.theme = t.clone();
                self.save_config(format!("Theme set to {t}."));
            }
            Command::Theme(t) => self.error(format!("Unknown theme \"{t}\". Use dark or light.")),
            Command::View(v) => match ChartStyle::parse(&v) {
                Some(style) => {
                    self.config.chart_style = style.key().into();
                    self.save_config(format!("Charts now show as {}.", style.key()));
                }
                None => self.error(format!("Unknown view \"{v}\". Use candles or line.")),
            },
            Command::Study(s) if s == "off" || s == "none" => {
                self.config.studies.clear();
                self.save_config("Chart overlays off. Signals still show under Key stats.".into());
            }
            Command::Study(s) => match Study::parse(&s) {
                Some(study) => {
                    let key = study.key().to_string();
                    let on = !self.config.studies.contains(&key);
                    if on {
                        self.config.studies.push(key);
                    } else {
                        self.config.studies.retain(|k| *k != key);
                    }
                    self.save_config(format!("{} {}.", study.name(), if on { "on" } else { "off" }));
                }
                None => self.error(format!("Unknown study \"{s}\". Use box, ma, bb, or off.")),
            },
            Command::Tab(which) => self.open_tab(which),
            Command::Hold(h) => self.hold(h),
            Command::Keys => self.open_keys(false),
            Command::Help => self.show_help = true,
            Command::Quit => self.should_quit = true,
        }
    }

    fn open(&mut self, ticker: String) {
        if let Some(i) = self.config.watchlist.iter().position(|t| t == &ticker) {
            self.selected = i;
        }
        self.info(format!("Opened {ticker}."));
        if ticker != self.ticker {
            self.news_selected = 0;
        }
        self.ticker = ticker;
        self.focus = Panel::Chart;
    }

    fn move_pf(&mut self, step: isize) {
        self.focus = Panel::Portfolio;
        let last = self.portfolio.holdings.len().saturating_sub(1) as isize;
        self.pf_selected = (self.pf_selected as isize + step).clamp(0, last) as usize;
    }

    fn open_holding(&mut self) {
        if let Some(h) = self.portfolio.holdings.get(self.pf_selected) {
            let t = h.symbol.clone();
            self.open(t);
        }
    }

    /// The live (or last known) price, for recording a trade without one.
    fn known_price(&self, symbol: &str) -> Result<f64, String> {
        let p = self.price(symbol);
        if p.badge == Badge::Sample {
            Err(format!("No real price for {symbol} yet. Add one: hold add {symbol} 10 @ 180"))
        } else {
            Ok(p.price)
        }
    }

    fn hold(&mut self, cmd: command::Hold) {
        use command::Hold;
        let result: Result<String, String> = match cmd {
            Hold::Show => {
                self.focus = Panel::Portfolio;
                return;
            }
            Hold::Add { symbol, shares, price } => {
                price.map(Ok).unwrap_or_else(|| self.known_price(&symbol)).map(|p| {
                    self.portfolio.add(&symbol, shares, p);
                    format!("Recorded {} {symbol} at {}.", portfolio::trim(shares), format_money(p))
                })
            }
            Hold::Sell { symbol, shares, price } => price
                .map(Ok)
                .unwrap_or_else(|| self.known_price(&symbol))
                .and_then(|p| self.portfolio.sell(&symbol, shares, p).map(|pnl| (p, pnl)))
                .map(|(p, pnl)| {
                    format!("Recorded the sale of {symbol} at {}: {} realized.", format_money(p), signed_money(pnl))
                }),
            Hold::Remove(symbol) => {
                if self.portfolio.remove(&symbol) {
                    Ok(format!("Removed {symbol} from the portfolio."))
                } else {
                    Err(format!("{symbol} isn't in the portfolio."))
                }
            }
        };
        match result {
            Ok(msg) => {
                self.focus = Panel::Portfolio;
                self.pf_selected = self.pf_selected.min(self.portfolio.holdings.len().saturating_sub(1));
                match self.portfolio.save() {
                    Ok(()) => self.info(format!("{msg} (Sontara only keeps the record; it doesn't trade.)")),
                    Err(e) => self.error(format!("{msg} But saving failed: {e:#}")),
                }
            }
            Err(e) => self.error(e),
        }
    }

    fn move_news(&mut self, step: isize) {
        self.focus = Panel::News;
        if let Some(Load::Ready(n)) = self.ticker_news() {
            let last = n.items.len().saturating_sub(1) as isize;
            self.news_selected = (self.news_selected as isize + step).clamp(0, last) as usize;
        }
    }

    /// Opens the highlighted headline in the web browser.
    fn open_story(&mut self) {
        let Some(Load::Ready(n)) = self.ticker_news() else { return };
        let Some(h) = n.items.get(self.news_selected.min(n.items.len().saturating_sub(1))) else { return };
        if h.url.is_empty() {
            return self.error("This story has no link.");
        }
        let url = h.url.clone();
        match crate::launch::open_url(&url) {
            Ok(()) => self.info("Opened the story in your browser."),
            Err(e) => self.error(e),
        }
    }

    fn open_selected(&mut self) {
        if let Some(t) = self.config.watchlist.get(self.selected).cloned() {
            self.open(t);
        }
    }

    fn start_typing(&mut self, seed: &str) {
        self.typing = true;
        self.input = seed.to_string();
    }

    /// Shows only `panel`, full screen. Used for windows opened with `tab`.
    pub fn set_solo(&mut self, panel: Panel) {
        self.solo = Some(panel);
        self.focus = panel;
        self.info(format!("{} only · q closes this window", panel_title(panel)));
    }

    /// Opens a panel (the focused one if none is named) in a new terminal.
    fn open_tab(&mut self, which: Option<String>) {
        let panel = match which.as_deref().map(Panel::parse) {
            None => self.focus,
            Some(Some(p)) => p,
            Some(None) => {
                return self.error("Which panel? Use watchlist, portfolio, chart, stats, news or movers.");
            }
        };
        match crate::launch::open(&[panel.key().to_string(), self.ticker.clone()]) {
            Ok(place) => self.info(format!("Opened {} in {place}.", panel_title(panel))),
            Err(e) => self.error(e),
        }
    }

    fn cycle_focus(&mut self, step: isize) {
        if self.solo.is_some() {
            return;
        }
        let n = Panel::ORDER.len() as isize;
        let i = Panel::ORDER.iter().position(|p| *p == self.focus).unwrap_or(0) as isize;
        self.focus = Panel::ORDER[((i + step).rem_euclid(n)) as usize];
    }

    fn move_selection(&mut self, step: isize) {
        let n = self.config.watchlist.len() as isize;
        if n > 0 {
            self.focus = Panel::Watchlist;
            self.selected = ((self.selected as isize + step).rem_euclid(n)) as usize;
        }
    }

    fn shift_range(&mut self, step: isize) {
        let i = Range::ALL.iter().position(|r| *r == self.range).unwrap_or(0) as isize;
        self.range = Range::ALL[(i + step).clamp(0, Range::ALL.len() as isize - 1) as usize];
    }

    fn save_config(&mut self, ok: String) {
        match self.config.save() {
            Ok(()) => self.info(ok),
            Err(e) => self.error(format!("{ok} But saving failed: {e:#}")),
        }
    }

    fn info(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: false };
    }

    fn error(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: true };
    }
}

pub fn format_money(v: f64) -> String {
    let neg = v < 0.0;
    let cents = format!("{:.2}", v.abs());
    let (whole, frac) = cents.split_once('.').unwrap_or((&cents, "00"));
    let mut grouped = String::new();
    for (i, ch) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{frac}", if neg { "-" } else { "" })
}

pub fn signed_money(v: f64) -> String {
    if v >= 0.0 { format!("+{}", format_money(v)) } else { format_money(v) }
}

fn panel_title(p: Panel) -> &'static str {
    match p {
        Panel::Watchlist => "Watchlist",
        Panel::Portfolio => "Portfolio",
        Panel::Chart => "Chart",
        Panel::Stats => "Key stats",
        Panel::News => "News",
        Panel::Movers => "Movers",
    }
}

fn loaded<T>(result: Result<T, String>) -> Load<T> {
    match result {
        Ok(v) => Load::Ready(v),
        Err(e) => Load::Failed(e),
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
