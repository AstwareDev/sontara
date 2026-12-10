//! App state and input handling. Drawing lives in `ui.rs`.

use crate::anim::Anim;
use crate::graphics::Gfx;
use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::candles::ChartStyle;
use crate::command::{self, Command, Range, TabCmd};
use crate::config::Config;
use crate::congress;
use crate::data::book::{self, Book, Print, Side};
use crate::data::edgar::Filing;
use crate::data::financials::{Breakdown, Financials};
use crate::data::fundamentals::Fundamentals;
use crate::data::history::History;
use crate::data::movers::Movers;
use crate::data::news::News;
use crate::data::venues::{self, Merged, Ticker};
use crate::data::{BookFrom, Feed, FeedState, LiveQuote, Request, Source, Update, crypto};
use crate::econ;
use crate::keys_form::{FormAction, KeysForm};
use crate::oil;
use crate::palette::{self, Action, Cat, Item};
use crate::portfolio::{self, Portfolio};
use crate::sample;
use crate::studies::Study;
use crate::supply::{self, Company, Edge, Graph, Peer, TreeRow};
use crate::tabs::Tab;

/// The views the F keys switch between, in the order of the desktop dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Dash,
    Chart,
    Company,
    Energy,
    Supply,
    News,
    Kimi,
}

impl View {
    /// Crypto has no F key: `crypto BTC`, `book BTC all` and the palette open it.
    pub const ALL: [View; 7] =
        [View::Dash, View::Chart, View::Company, View::Energy, View::Supply, View::News, View::Kimi];

    pub fn from_key(n: u8) -> Option<View> {
        View::ALL.get((n as usize).checked_sub(1)?).copied()
    }

    pub fn label(self) -> &'static str {
        match self {
            View::Dash => "Dash",
            View::Chart => "Chart",
            View::Company => "Company",
            View::Energy => "Macro",
            View::Supply => "Supply",
            View::News => "News",
            View::Kimi => "Kimi",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Watchlist,
    Portfolio,
    Chart,
    /// Bids, asks and the latest trades for the open ticker, under the chart.
    Book,
    Stats,
    News,
    Movers,
    /// The supply chain map. Takes the place of chart, stats, news and
    /// movers while it is open.
    Supply,
    /// A company's sales, profits and plans. Like the supply map, it takes
    /// the place of chart, stats, news and movers while it is open.
    Company,
    /// Oil stocks and reserves on a map, with tanks. Takes the place of
    /// the ticker panels while it is open.
    Oil,
    /// Chat with Kimi. Only ever shown on its own, like a window.
    Chat,
}

impl Panel {
    /// Order used by Tab / Shift+Tab: left to right, top to bottom.
    pub const ORDER: [Panel; 10] = [
        Panel::Watchlist,
        Panel::Portfolio,
        Panel::Chart,
        Panel::Book,
        Panel::Stats,
        Panel::News,
        Panel::Movers,
        Panel::Supply,
        Panel::Company,
        Panel::Oil,
    ];

    /// The word for this panel on the command line (`sontara news`).
    pub fn key(self) -> &'static str {
        match self {
            Panel::Watchlist => "watchlist",
            Panel::Portfolio => "portfolio",
            Panel::Chart => "chart",
            Panel::Book => "book",
            Panel::Stats => "stats",
            Panel::News => "news",
            Panel::Movers => "movers",
            Panel::Supply => "supply",
            Panel::Company => "company",
            Panel::Oil => "oil",
            Panel::Chat => "kimi",
        }
    }

    pub fn parse(s: &str) -> Option<Panel> {
        match s.to_ascii_lowercase().as_str() {
            "watchlist" | "watch" | "w" => Some(Panel::Watchlist),
            "portfolio" | "pf" | "hold" | "holdings" => Some(Panel::Portfolio),
            "chart" | "gp" => Some(Panel::Chart),
            "book" | "ob" | "depth" | "orders" | "dom" | "ladder" | "tape" | "trades" => Some(Panel::Book),
            "stats" | "keystats" | "signals" => Some(Panel::Stats),
            "news" | "n" => Some(Panel::News),
            "movers" | "mov" => Some(Panel::Movers),
            "supply" | "sc" | "chain" | "deps" => Some(Panel::Supply),
            "company" | "co" | "fin" | "financials" | "sales" | "revenue" | "fa" => Some(Panel::Company),
            "kimi" | "chat" | "ai" | "analyst" => Some(Panel::Chat),
            "oil" | "spr" | "reserves" | "fuel" | "macro" | "eco" | "economy" | "congress" | "cong" | "capitol" => {
                Some(Panel::Oil)
            }
            _ => None,
        }
    }
}

pub struct Status {
    pub text: String,
    pub is_error: bool,
    /// When it was set, so it can pop up as a toast for a moment.
    pub at: Instant,
}

/// Something on screen the mouse can click, found where it was drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hit {
    Tab(usize),
    TabClose(usize),
    NewTab,
    /// The search box in the top bar.
    Search,
    Range(Range),
    /// A row of the palette or of a menu.
    Row(usize),
    /// A category along the top of the palette.
    Cat(Cat),
    /// A ticker row's star in the palette: on or off the watchlist.
    Star(usize),
}

/// A small right-click menu.
pub struct Menu {
    /// Where it opens (the click).
    pub at: Position,
    pub items: Vec<Item>,
    pub sel: usize,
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
    /// The chat with Kimi, and the forecasts it drew on charts.
    pub chat: crate::chat_view::ChatView,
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
    /// The supply chain map, while it is open.
    pub supply: Option<SupplyView>,
    /// Quotable parts of each company's latest annual report (SEC EDGAR).
    pub filings: HashMap<String, Cached<Filing>>,
    /// Finnhub's supplier and customer lists (paid plans only).
    pub peers: HashMap<String, Cached<Vec<Peer>>>,
    /// The company view (sales, profits, plans), while it is open.
    pub company: Option<CompanyView>,
    /// Quarterly numbers, events and estimates per ticker.
    pub financials: HashMap<String, Cached<Financials>>,
    /// Revenue split, outlook and announcements per ticker.
    pub breakdowns: HashMap<String, Cached<Breakdown>>,
    /// The oil map, while it is open.
    pub oil: Option<OilView>,
    /// Fuel stocks, strategic reserves and hub stocks.
    pub oil_data: Option<Cached<oil::Report>>,
    /// Growth, prices and jobs, for the macro pages of the same view.
    pub macro_data: Option<Cached<econ::Report>>,
    /// Stock trades reported by members of Congress.
    pub congress_data: Option<Cached<congress::Report>>,
    /// The AAA bond yield, for Graham's value.
    pub bond: Option<Cached<crate::data::bonds::BondYield>>,
    /// Order book and recent trades for the open ticker.
    pub flow: OrderFlow,
    /// State of the crypto order book connection.
    pub book_feed: Option<FeedState>,
    /// What the order book panel shows for crypto: one exchange's book,
    /// all of them merged, or a price comparison across exchanges.
    pub book_view: BookView,
    /// Each exchange's connection while the combined book is open.
    pub venue_feeds: HashMap<Source, FeedState>,
    /// Each exchange's price summary for the comparison, for `tickers_for`.
    pub tickers: HashMap<Source, (Instant, Result<Ticker, String>)>,
    pub tickers_for: String,
    /// Pictures in the terminal (charts, the supply map), when it can show
    /// them. Text only until main.rs finds out what the terminal supports.
    pub gfx: Gfx,
    /// Price flashes, chart sweeps and other motion (see `anim.rs`). Off
    /// until main.rs turns it on, so tests see still frames.
    pub anim: Anim,
    /// Open tabs (see `tabs.rs`). The active one's live state is the
    /// fields above; its entry here is only up to date while inactive.
    pub tabs: Vec<Tab>,
    pub active: usize,
    /// Closed tabs and where they were, newest last, for `reopen`.
    pub closed: Vec<(usize, Tab)>,
    /// When the active tab last changed, for the fade between tabs.
    pub tab_at: Instant,
    /// Where the mouse is, for hover highlights.
    pub hover: Option<Position>,
    /// Clickable things drawn last frame, bottom to top.
    pub hits: Vec<(Rect, Hit)>,
    /// Highlighted row in the palette, and when it opened.
    pub palette_sel: usize,
    pub palette_at: Instant,
    /// Where the palette was drawn, so a click outside closes it.
    pub palette_rect: Option<Rect>,
    pub menu: Option<Menu>,
    /// A tab being dragged to a new place.
    pub drag: Option<usize>,
    /// The active tab was just made by Ctrl+T and the palette is open to
    /// fill it: what is picked there goes in this tab, not another new one.
    pub fresh_tab: bool,
    /// Rounded tab ends (Powerline glyphs). On for WezTerm, which always
    /// has the font for them.
    pub round_tabs: bool,
    /// Palette icons from the Nerd Font symbols (WezTerm bundles them).
    pub nerd_icons: bool,
    /// The palette's category, and the ticker whose actions it lists (→).
    pub palette_cat: Cat,
    pub palette_sub: Option<String>,
    /// Ticker logos for the palette, as they arrive.
    pub logos: HashMap<String, LogoState>,
}

/// A ticker's logo: asked for, not found (or not a PNG), or ready to draw.
pub enum LogoState {
    Asked,
    Missing,
    Ready(tiny_skia::Pixmap),
}

/// Remembers which levels of `new` differ in size from `old` (or are new),
/// and forgets changes older than a second.
fn note_changes(changed: &mut HashMap<u64, (Instant, bool)>, old: &Book, new: &Book, now: Instant) {
    changed.retain(|_, (at, _)| now.duration_since(*at) < Duration::from_secs(1));
    for (old_side, new_side) in [(&old.bids, &new.bids), (&old.asks, &new.asks)] {
        for l in new_side {
            let before = old_side.iter().find(|o| o.price == l.price).map_or(0.0, |o| o.size);
            if before != l.size {
                changed.insert(l.price.to_bits(), (now, l.size > before));
            }
        }
    }
}

/// Most trades kept for the time and sales list and the buy/sell balance.
pub const MAX_PRINTS: usize = 300;

/// The order book panel's data, for one ticker. Replaced when another
/// ticker opens.
#[derive(Debug, Clone, Default)]
pub struct OrderFlow {
    /// The feed's name for the ticker (`BTC`, `AAPL`).
    pub symbol: String,
    pub book: Option<Book>,
    pub book_source: Option<Source>,
    /// When the book last changed, to show how fresh it is.
    pub book_at: Option<Instant>,
    /// Trades, newest first.
    pub prints: VecDeque<Print>,
    pub print_source: Option<Source>,
    /// Book levels whose size just changed, by price: when, and whether
    /// the size grew. Drawn as a short flash on the size.
    pub changed: HashMap<u64, (Instant, bool)>,
    /// When the last trades arrived, and how many came at once, so the
    /// newest rows of time and sales can glow as they land.
    pub fresh: Option<(Instant, usize)>,
    /// With every exchange on: each one's latest book, and them merged
    /// (`book` is then the merged book).
    pub venue_books: HashMap<Source, Book>,
    pub merged: Option<Merged>,
}

impl OrderFlow {
    /// Share of traded size started by buyers among the kept trades whose
    /// side is known, from 0 to 1. None until there are any.
    pub fn buy_share(&self) -> Option<f64> {
        let (mut buy, mut sell) = (0.0, 0.0);
        for p in &self.prints {
            match p.side {
                Side::Buy => buy += p.size,
                Side::Sell => sell += p.size,
                Side::Unknown => {}
            }
        }
        (buy + sell > 0.0).then(|| buy / (buy + sell))
    }
}

/// What the order book panel shows for a coin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BookView {
    /// Binance, with Coinbase as the backup.
    #[default]
    Auto,
    /// One exchange's book and trades.
    One(Source),
    /// Every exchange's book merged, and all their trades on one tape.
    All,
    /// The coin's price on every exchange, side by side.
    Compare,
}

impl BookView {
    /// The order `[` and `]` step through.
    pub fn cycle() -> Vec<BookView> {
        let mut v = vec![BookView::Auto, BookView::All, BookView::Compare];
        v.extend(venues::ALL.into_iter().map(BookView::One));
        v
    }

    pub fn label(self) -> String {
        match self {
            BookView::Auto => "auto (Binance, then Coinbase)".into(),
            BookView::One(s) => s.name().into(),
            BookView::All => "all exchanges combined".into(),
            BookView::Compare => "prices on every exchange".into(),
        }
    }
}

/// The name feeds use for a ticker: `BTC-USD` is `BTC`.
fn feed_symbol(ticker: &str) -> &str {
    ticker.trim_end_matches("-USD")
}

/// What the company view highlights. It always shows the open ticker.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CompanyView {
    /// The highlighted row of the "what's next" list.
    pub sel: usize,
    /// Which page of the view is showing.
    pub page: CompanyPage,
}

/// The company view's pages, switched with ← and →.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompanyPage {
    /// Sales, profit, margins, revenue split, what's next.
    #[default]
    Overview,
    /// Cash flow, cash and debt, buybacks and dividends, share count.
    Cash,
    /// Valuation against its own history, earnings against forecasts,
    /// analyst ratings and insider trades.
    Market,
}

impl CompanyPage {
    pub const ALL: [CompanyPage; 3] = [CompanyPage::Overview, CompanyPage::Cash, CompanyPage::Market];

    pub fn name(self) -> &'static str {
        match self {
            CompanyPage::Overview => "Overview",
            CompanyPage::Cash => "Cash & shareholders",
            CompanyPage::Market => "Valuation & Wall Street",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "overview" | "sales" => Some(Self::Overview),
            "cash" | "debt" | "buybacks" | "dividends" | "shareholders" => Some(Self::Cash),
            "market" | "valuation" | "analysts" | "insiders" | "street" => Some(Self::Market),
            _ => None,
        }
    }
}

/// One row of the company view's "what's next" list.
#[derive(Debug, Clone, PartialEq)]
pub struct FeedItem {
    pub section: FeedSection,
    pub text: String,
    /// Where it comes from ("Reuters", "8-K earnings release, 2026-11-19").
    pub source: String,
    pub date: Option<chrono::NaiveDate>,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedSection {
    /// The company's own outlook, from its earnings release.
    Outlook,
    /// Launches and plans: from the earnings release and the news.
    Plans,
    /// Recent filings, in plain words.
    Filings,
}

/// Where the supply chain map is looking, and what is highlighted.
#[derive(Debug, Clone, PartialEq)]
pub struct SupplyView {
    /// The company in the middle (a key from the map, or a ticker).
    pub root: String,
    /// Companies visited before, for Backspace.
    pub back: Vec<String>,
    /// Map view: false = the suppliers side, true = the customers side.
    pub downstream: bool,
    /// Highlighted row on each side.
    pub sel: [usize; 2],
    /// Tree view instead of the map.
    pub tree: bool,
    pub tree_sel: usize,
}

impl SupplyView {
    pub(crate) fn new(root: String, tree: bool) -> Self {
        Self { root, back: Vec::new(), downstream: false, sel: [0, 0], tree, tree_sel: 0 }
    }
}

/// How many steps the tree view follows the chain.
pub const TREE_DEPTH: usize = supply::TREE_DEPTH;
/// Most neighbours that get live prices, to stay inside free feed limits.
const SUPPLY_PRICED: usize = 20;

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
/// The oil sources update daily or weekly; once an hour is plenty.
const OIL_FRESH_FOR: Duration = Duration::from_secs(60 * 60);
/// New filings appear through the day; ten minutes is plenty.
const CONGRESS_FRESH_FOR: Duration = Duration::from_secs(10 * 60);
/// Written in the config's study list when the Graham line is hidden.
pub const GRAHAM_OFF: &str = "graham-off";
/// FRED updates the bond yield daily.
const BOND_FRESH_FOR: Duration = Duration::from_secs(60 * 60);
const MOVERS_FRESH_FOR: Duration = Duration::from_secs(2 * 60);
const FUNDAMENTALS_FRESH_FOR: Duration = Duration::from_secs(6 * 60 * 60);
/// Reports come out a few times a year; estimates and filings move a bit
/// more often, so check every few hours.
const COMPANY_FRESH_FOR: Duration = Duration::from_secs(4 * 60 * 60);
/// Annual reports and supplier lists change a few times a year.
const FILING_FRESH_FOR: Duration = Duration::from_secs(24 * 60 * 60);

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
            chat: Default::default(),
            confirm_quit: false,
            should_quit: false,
            status: Status {
                text: "Connecting to live prices. Type a ticker to open it, or press ? for help.".into(),
                is_error: false,
                at: Instant::now(),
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
            supply: None,
            filings: HashMap::new(),
            peers: HashMap::new(),
            company: None,
            oil: None,
            oil_data: None,
            macro_data: None,
            congress_data: None,
            bond: None,
            financials: HashMap::new(),
            breakdowns: HashMap::new(),
            gfx: Gfx::text(),
            flow: OrderFlow::default(),
            book_feed: None,
            book_view: BookView::Auto,
            venue_feeds: HashMap::new(),
            tickers: HashMap::new(),
            tickers_for: String::new(),
            anim: Anim::off(),
            tabs: Vec::new(),
            active: 0,
            closed: Vec::new(),
            tab_at: Instant::now() - Duration::from_secs(5),
            hover: None,
            hits: Vec::new(),
            palette_sel: 0,
            palette_at: Instant::now() - Duration::from_secs(5),
            palette_rect: None,
            menu: None,
            drag: None,
            fresh_tab: false,
            round_tabs: false,
            nerd_icons: false,
            palette_cat: Cat::All,
            palette_sub: None,
            logos: HashMap::new(),
        }
        .with_first_tab()
    }

    fn with_first_tab(mut self) -> Self {
        self.tabs = vec![self.snapshot()];
        self
    }

    /// Asks for a ticker's logo once (only when pictures can be shown).
    pub fn want_logo(&mut self, symbol: &str) {
        let s = logo_key(symbol);
        if self.gfx.enabled() && !self.logos.contains_key(&s) {
            self.logos.insert(s.clone(), LogoState::Asked);
            self.outbox.push(Request::Logo { symbol: s });
        }
    }

    pub fn logo(&self, symbol: &str) -> Option<&tiny_skia::Pixmap> {
        match self.logos.get(&logo_key(symbol)) {
            Some(LogoState::Ready(p)) => Some(p),
            _ => None,
        }
    }

    /// Applies one message from the data feeds.
    pub fn on_update(&mut self, u: Update) {
        match u {
            Update::Logo { symbol, logo } => {
                let state =
                    match logo.filter(|l| l.mime == "image/png").and_then(|l| crate::graphics::decode_logo(&l.bytes)) {
                        Some(p) => LogoState::Ready(p),
                        None => LogoState::Missing,
                    };
                self.logos.insert(logo_key(&symbol), state);
            }
            Update::Quote { symbol, price, change_pct, source } => {
                let before = self.quotes.get(&symbol).map(|q| q.price);
                self.anim.on_price(&symbol, before, price);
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
            Update::Filing { symbol, result } => {
                self.filings.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Peers { symbol, result } => {
                self.peers.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Financials { symbol, result } => {
                self.financials.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Breakdown { symbol, result } => {
                self.breakdowns.insert(symbol, Cached::new(loaded(result)));
            }
            Update::Chat { id, event } => self.on_chat(id, event),
            Update::BondYield(result) => self.bond = Some(Cached::new(loaded(result))),
            Update::Oil(result) => {
                // A failed refresh keeps the figures already on screen.
                let keep = result.is_err() && matches!(self.oil_data.as_ref().map(|c| &c.state), Some(Load::Ready(_)));
                if keep {
                    if let Some(c) = &mut self.oil_data {
                        c.at = Instant::now();
                    }
                } else {
                    self.oil_data = Some(Cached::new(loaded(result)));
                }
            }
            Update::Macro(result) => {
                let keep =
                    result.is_err() && matches!(self.macro_data.as_ref().map(|c| &c.state), Some(Load::Ready(_)));
                if keep {
                    if let Some(c) = &mut self.macro_data {
                        c.at = Instant::now();
                    }
                } else {
                    self.macro_data = Some(Cached::new(loaded(result)));
                }
            }
            Update::Congress(result) => {
                let keep =
                    result.is_err() && matches!(self.congress_data.as_ref().map(|c| &c.state), Some(Load::Ready(_)));
                if keep {
                    if let Some(c) = &mut self.congress_data {
                        c.at = Instant::now();
                    }
                } else {
                    self.congress_data = Some(Cached::new(loaded(result)));
                }
            }
            Update::Book { symbol, book, source } => {
                let all = self.book_view == BookView::All;
                if !self.wants(source) {
                    return;
                }
                if let Some(flow) = self.flow_for(&symbol) {
                    let now = Instant::now();
                    let book = if all {
                        flow.venue_books.insert(source, book);
                        let merged = venues::merge(flow.venue_books.iter().map(|(s, b)| (*s, b)));
                        let book = merged.book.clone();
                        flow.merged = Some(merged);
                        book
                    } else {
                        book
                    };
                    if let Some(old) = &flow.book {
                        note_changes(&mut flow.changed, old, &book, now);
                    }
                    flow.book = Some(book);
                    flow.book_source = (!all).then_some(source);
                    flow.book_at = Some(Instant::now());
                }
            }
            Update::Prints { symbol, mut prints, source } => {
                if !self.wants(source) {
                    return;
                }
                for p in &mut prints {
                    p.venue = Some(source);
                }
                if let Some(flow) = self.flow_for(&symbol) {
                    flow.print_source = Some(source);
                    if !prints.is_empty() {
                        // Trades that land within a moment of each other glow together.
                        let now = Instant::now();
                        let earlier = flow
                            .fresh
                            .filter(|(at, _)| now.duration_since(*at) < Duration::from_millis(150))
                            .map_or(0, |(_, n)| n);
                        flow.fresh = Some((now, (earlier + prints.len()).min(MAX_PRINTS)));
                    }
                    for mut p in prints {
                        if p.side == Side::Unknown {
                            let before = flow.prints.front().map(|q| q.price);
                            p.side = book::classify(p.price, flow.book.as_ref(), before);
                            // Same price as the trade before: same side as it.
                            if p.side == Side::Unknown {
                                p.side = flow.prints.front().map_or(Side::Unknown, |q| q.side);
                            }
                        }
                        flow.prints.push_front(p);
                    }
                    flow.prints.truncate(MAX_PRINTS);
                }
            }
            Update::BookFeed(state) => self.book_feed = Some(state),
            Update::VenueFeed(source, state) => {
                if self.book_view == BookView::All {
                    self.venue_feeds.insert(source, state);
                }
            }
            Update::VenueTicker { symbol, source, result } => {
                if symbol == feed_symbol(&self.ticker) {
                    if self.tickers_for != symbol {
                        self.tickers.clear();
                        self.tickers_for = symbol;
                    }
                    // Keep the last good prices through a passing error.
                    let keep = result.is_err() && self.tickers.get(&source).is_some_and(|(_, r)| r.is_ok());
                    if !keep {
                        self.tickers.insert(source, (Instant::now(), result));
                    }
                }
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

    /// True while order book sizes or new trades are still glowing.
    pub fn flow_animating(&self, now: Instant) -> bool {
        self.anim.on
            && self.order_flow().is_some_and(|f| {
                f.changed.values().any(|(at, _)| now.duration_since(*at) < crate::anim::FLASH)
                    || f.fresh.is_some_and(|(at, _)| now.duration_since(at) < crate::anim::FLASH)
            })
    }

    /// The order book panel's data, when it belongs to the open ticker.
    pub fn order_flow(&self) -> Option<&OrderFlow> {
        (self.flow.symbol == feed_symbol(&self.ticker)).then_some(&self.flow)
    }

    /// The order data for `symbol`, starting fresh if the open ticker
    /// changed. None if the data is for a ticker no longer open.
    fn flow_for(&mut self, symbol: &str) -> Option<&mut OrderFlow> {
        let open = feed_symbol(&self.ticker);
        if symbol != open {
            return None;
        }
        if self.flow.symbol != open {
            self.flow = OrderFlow { symbol: open.to_string(), ..OrderFlow::default() };
        }
        Some(&mut self.flow)
    }

    /// The ticker whose order book should stream: the open one, while the
    /// order book is on screen (and not swapped for the price comparison).
    pub fn book_symbol(&self) -> Option<String> {
        let compare = self.book_view == BookView::Compare && crypto::is_crypto(&self.ticker);
        (self.panels().contains(&Panel::Book) && !compare).then(|| feed_symbol(&self.ticker).to_string())
    }

    /// Where the crypto order book should come from.
    pub fn book_from(&self) -> BookFrom {
        match self.book_view {
            BookView::Auto | BookView::Compare => BookFrom::Auto,
            BookView::One(s) => BookFrom::One(s),
            BookView::All => BookFrom::All,
        }
    }

    /// The coin to compare across exchanges, while the comparison is on screen.
    pub fn compare_symbol(&self) -> Option<String> {
        (self.book_view == BookView::Compare && crypto::is_crypto(&self.ticker) && self.panels().contains(&Panel::Book))
            .then(|| feed_symbol(&self.ticker).to_string())
    }

    /// Whether book and trade updates from `source` belong on screen: a
    /// late message from an exchange the panel just switched away from
    /// is dropped. Stock sources always pass.
    fn wants(&self, source: Source) -> bool {
        if venues::venue(source).is_none() {
            return true;
        }
        match self.book_view {
            BookView::One(s) => s == source,
            BookView::Auto => matches!(source, Source::Binance | Source::Coinbase),
            BookView::All => true,
            BookView::Compare => false,
        }
    }

    /// Switches what the crypto order book shows, starting its data fresh.
    pub fn set_book_view(&mut self, view: BookView) {
        if view != self.book_view {
            self.book_view = view;
            self.flow = OrderFlow { symbol: feed_symbol(&self.ticker).to_string(), ..OrderFlow::default() };
            self.book_feed = None;
            self.venue_feeds.clear();
        }
        let what = if crypto::is_crypto(&self.ticker) {
            format!("Order book: {}.", view.label())
        } else {
            format!("Order book: {} (used for coins; stocks show IEX quotes).", view.label())
        };
        self.info(what);
    }

    /// `[` and `]` on the order book: the previous or next source.
    fn step_book_view(&mut self, step: isize) {
        let all = BookView::cycle();
        let i = all.iter().position(|v| *v == self.book_view).unwrap_or(0) as isize;
        let next = all[(i + step).rem_euclid(all.len() as isize) as usize];
        self.set_book_view(next);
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
        self.request_supply();
        self.request_company();
        if self.oil.as_ref().is_some_and(|v| v.congress.is_some()) {
            if due(&mut self.congress_data, CONGRESS_FRESH_FOR) {
                self.outbox.push(Request::Congress);
            }
        } else {
            self.request_oil_or_macro();
        }
        self.request_rest();
    }

    fn request_oil_or_macro(&mut self) {
        match self.oil.as_ref().map(|v| v.page.is_some()) {
            Some(false) if due(&mut self.oil_data, OIL_FRESH_FOR) => self.outbox.push(Request::Oil),
            Some(true) if due(&mut self.macro_data, OIL_FRESH_FOR) => self.outbox.push(Request::Macro),
            _ => {}
        }
    }

    fn request_rest(&mut self) {
        // Company numbers are for stocks; they change slowly.
        if !crypto::is_crypto(&self.ticker)
            && due_in(&mut self.fundamentals, &self.ticker.clone(), FUNDAMENTALS_FRESH_FOR)
        {
            self.outbox.push(Request::Fundamentals { symbol: self.ticker.clone() });
        }
        if !crypto::is_crypto(&self.ticker) && self.study_on_graham() && due(&mut self.bond, BOND_FRESH_FOR) {
            self.outbox.push(Request::BondYield);
        }
    }

    pub fn chart_style(&self) -> ChartStyle {
        ChartStyle::parse(&self.config.chart_style).unwrap_or(ChartStyle::Candles)
    }

    pub fn study_on(&self, s: Study) -> bool {
        self.config.studies.iter().any(|k| Study::parse(k) == Some(s))
    }

    /// Graham's value line is on unless turned off with `study graham`.
    pub fn study_on_graham(&self) -> bool {
        !self.config.studies.iter().any(|k| k == GRAHAM_OFF)
    }

    /// Graham's value per share for the open stock, from the same inputs
    /// as the desktop app: earnings from Finnhub or the SEC filings,
    /// growth from the past five years (0–15%), today's AAA bond yield.
    pub fn graham_value(&self) -> Option<f64> {
        use crate::valuation::{GRAHAM_YIELD, clamp_growth, graham};
        if crypto::is_crypto(&self.ticker) {
            return None;
        }
        let f = match self.ticker_fundamentals() {
            Some(Load::Ready(f)) => Some(f),
            _ => None,
        };
        let fin = match self.ticker_financials() {
            Some(Load::Ready(f)) => Some(f),
            _ => None,
        };
        let eps = f.and_then(|f| f.eps_ttm).or_else(|| {
            let q = &fin?.quarters;
            let last4 = q.get(q.len().checked_sub(4)?..)?;
            last4.iter().map(|p| p.eps).sum::<Option<f64>>()
        })?;
        let growth = f.and_then(|f| f.eps_growth_5y).or_else(|| {
            let ys: Vec<f64> = fin?.years.iter().filter_map(|y| y.eps).collect();
            let (first, last) = (*ys.first()?, *ys.last()?);
            (ys.len() >= 3 && first > 0.0 && last > 0.0)
                .then(|| ((last / first).powf(1.0 / (ys.len() - 1) as f64) - 1.0) * 100.0)
        });
        let y = match self.bond.as_ref().map(|c| &c.state) {
            Some(Load::Ready(b)) => b.percent,
            _ => GRAHAM_YIELD,
        };
        graham(eps, growth.map(clamp_growth).unwrap_or(5.0), y)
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
        for s in self.portfolio.symbols().into_iter().chain([self.ticker.clone()]).chain(self.supply_quotes()) {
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
        } else if self.chat_paste(text) {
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
        if !self.typing {
            self.fresh_tab = false;
        }
        if self.menu.is_some() {
            self.on_menu_key(key);
            return;
        }
        if self.typing {
            self.on_typing_key(key);
            return;
        }
        if self.solo == Some(Panel::Chat) && self.chat_key(key) {
            return;
        }
        if self.on_tab_key(key) {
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
            KeyCode::Char('k' | 'p') if ctrl => self.start_typing(""),
            KeyCode::Char('/' | ':') => self.start_typing(""),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('q') => {
                self.confirm_quit = true;
                self.info("Quit Sontara? Press q again to quit, any other key to stay.");
            }
            KeyCode::Tab => self.cycle_focus(1),
            KeyCode::BackTab => self.cycle_focus(-1),
            KeyCode::F(n) if View::from_key(n).is_some() => self.go_view(View::from_key(n).unwrap()),
            _ if self.focus == Panel::Supply && self.supply.is_some() && self.on_supply_key(key) => {}
            _ if self.focus == Panel::Company && self.company.is_some() && self.on_company_key(key) => {}
            _ if self.focus == Panel::Oil && self.oil.is_some() && self.on_oil_key(key) => {}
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
            KeyCode::Char('[') if self.focus == Panel::Book => self.step_book_view(-1),
            KeyCode::Char(']') if self.focus == Panel::Book => self.step_book_view(1),
            KeyCode::Esc => self.status.text.clear(),
            // Just start typing: letters go straight to the command bar.
            KeyCode::Char(c) if c.is_ascii_alphanumeric() && !ctrl => self.start_typing(&c.to_string()),
            // `+` starts adding to the watchlist, `>` commands, `@` tabs.
            KeyCode::Char(c @ ('+' | '>' | '@')) if !ctrl => self.start_typing(&format!("{c} ")),
            _ => {}
        }
    }

    /// Which view this tab shows, for the F-key bar. None for a view with
    /// no F key (the order book on its own).
    pub fn current_view(&self) -> Option<View> {
        Some(if self.oil.is_some() {
            View::Energy
        } else if self.company.is_some() {
            View::Company
        } else if self.supply.is_some() {
            View::Supply
        } else if self.solo == Some(Panel::Chart) {
            View::Chart
        } else if self.solo == Some(Panel::News) {
            View::News
        } else if self.solo == Some(Panel::Chat) {
            View::Kimi
        } else if self.solo.is_some() {
            return None;
        } else {
            View::Dash
        })
    }

    /// F1 to F6: switch this tab to a view, like the desktop app's dock.
    pub fn go_view(&mut self, v: View) {
        let one_panel = |app: &mut App, p: Panel| {
            app.supply = None;
            app.company = None;
            app.oil = None;
            app.solo = Some(p);
            app.focus = p;
        };
        match v {
            View::Dash => self.run("dashboard"),
            View::Chart => one_panel(self, Panel::Chart),
            View::Company => {
                self.solo = None;
                // Company pages are for stocks: from a coin, the first stock watched.
                let stock = self.config.watchlist.iter().find(|s| !crypto::is_crypto(s)).cloned();
                match stock.filter(|_| crypto::is_crypto(&self.ticker)) {
                    Some(s) => self.run(&format!("company {s}")),
                    None => self.run("company"),
                }
            }
            View::Energy => {
                self.solo = None;
                self.run("macro");
            }
            View::Supply => {
                self.solo = None;
                // A coin has no suppliers: show the AI chip chain instead.
                self.run(if crypto::is_crypto(&self.ticker) { "supply NVDA" } else { "supply" });
            }
            View::News => one_panel(self, Panel::News),
            View::Kimi => one_panel(self, Panel::Chat),
        }
    }

    /// Keys for tabs, which work from anywhere but the palette and forms.
    /// True if the key was used.
    fn on_tab_key(&mut self, key: KeyEvent) -> bool {
        let m = key.modifiers;
        let ctrl = m.contains(KeyModifiers::CONTROL);
        let alt = m.contains(KeyModifiers::ALT);
        let shift = m.contains(KeyModifiers::SHIFT);
        match key.code {
            KeyCode::Char('t' | 'T') if ctrl && shift => self.reopen_tab(),
            KeyCode::Char('T') if ctrl => self.reopen_tab(),
            KeyCode::Char('t') if ctrl => self.ctrl_t(),
            KeyCode::Char('w') if ctrl => self.close_tab(self.active),
            KeyCode::Tab if ctrl && shift => self.cycle_tab(-1),
            KeyCode::BackTab if ctrl => self.cycle_tab(-1),
            KeyCode::Tab if ctrl => self.cycle_tab(1),
            KeyCode::PageDown if ctrl && shift => self.move_tab(1),
            KeyCode::PageUp if ctrl && shift => self.move_tab(-1),
            KeyCode::PageDown if ctrl => self.cycle_tab(1),
            KeyCode::PageUp if ctrl => self.cycle_tab(-1),
            KeyCode::Right if alt && shift => self.move_tab(1),
            KeyCode::Left if alt && shift => self.move_tab(-1),
            KeyCode::Right if alt => self.cycle_tab(1),
            KeyCode::Left if alt => self.cycle_tab(-1),
            // 1 to 8 pick a tab, 9 the last one, as in a web browser.
            KeyCode::Char(c @ '1'..='9') if !ctrl => {
                let n = c as usize - '1' as usize;
                self.switch_tab(if c == '9' { self.tabs.len() - 1 } else { n });
            }
            _ => return false,
        }
        true
    }

    /// Ctrl+T: a new tab on the same ticker, with the palette open to
    /// pick what goes in it.
    fn ctrl_t(&mut self) {
        let before = self.tabs.len();
        self.new_tab(None, None);
        if self.tabs.len() > before {
            self.start_typing("");
            self.fresh_tab = true;
            self.info("New tab. Type a ticker or pick a panel, or press Esc to keep this one.");
        }
    }

    fn on_typing_key(&mut self, key: KeyEvent) {
        let m = key.modifiers;
        let ctrl = m.contains(KeyModifiers::CONTROL);
        let alt = m.contains(KeyModifiers::ALT);
        match key.code {
            // Esc steps back out of a ticker's actions first.
            KeyCode::Esc if self.palette_sub.is_some() => self.palette_back(),
            KeyCode::Esc => self.close_palette(),
            KeyCode::Enter => {
                let new_tab = m.intersects(KeyModifiers::SHIFT | KeyModifiers::ALT | KeyModifiers::CONTROL);
                self.palette_run(new_tab);
            }
            KeyCode::Up => self.move_palette(-1),
            KeyCode::Down => self.move_palette(1),
            KeyCode::Char('p') if ctrl => self.move_palette(-1),
            KeyCode::Char('n') if ctrl => self.move_palette(1),
            KeyCode::PageUp => self.move_palette(-8),
            KeyCode::PageDown => self.move_palette(8),
            KeyCode::Home if ctrl => self.palette_sel = 0,
            KeyCode::End if ctrl => self.move_palette(isize::MAX / 2),
            KeyCode::Char('u') if ctrl => {
                self.input.clear();
                self.palette_sel = 0;
            }
            // Ctrl+S: the highlighted ticker on or off the watchlist; the
            // palette stays open, so several can be starred in a row.
            KeyCode::Char('s') if ctrl => self.palette_star(),
            // Shift+Tab (and Alt+←/→) step through the categories.
            KeyCode::BackTab => self.palette_cat_step(1),
            KeyCode::Right if alt => self.palette_cat_step(1),
            KeyCode::Left if alt => self.palette_cat_step(-1),
            // → lists what can be done with the highlighted ticker.
            KeyCode::Right if self.palette_sub.is_none() => {
                let list = palette::items(self, &self.input);
                if let Some(sym) = list.get(self.palette_sel).and_then(|it| it.symbol.clone()) {
                    self.palette_sub = Some(sym);
                    self.input.clear();
                    self.palette_sel = 0;
                }
            }
            KeyCode::Left if self.palette_sub.is_some() => self.palette_back(),
            KeyCode::Tab => {
                let list = palette::items(self, &self.input);
                let fill = list.get(self.palette_sel).and_then(|it| match (&it.fill, &it.action) {
                    (Some(f), _) => Some(f.clone()),
                    (None, Action::Line(l)) => Some(format!("{l} ")),
                    _ => None,
                });
                if let Some(f) = fill {
                    self.palette_sub = None;
                    self.input = f;
                    self.palette_sel = 0;
                }
            }
            // Backspace with nothing typed steps back: out of a ticker's
            // actions, then out of a category.
            KeyCode::Backspace if self.input.is_empty() => {
                if self.palette_sub.is_some() {
                    self.palette_back();
                } else if self.palette_cat != Cat::All {
                    self.palette_cat = Cat::All;
                    self.palette_sel = 0;
                }
            }
            KeyCode::Backspace => {
                self.input.pop();
                self.palette_sel = 0;
            }
            KeyCode::Char(c) if !ctrl => {
                self.input.push(c);
                self.palette_sel = 0;
            }
            _ => {}
        }
    }

    fn palette_cat_step(&mut self, by: isize) {
        self.palette_sub = None;
        self.palette_cat = self.palette_cat.step(by);
        self.palette_sel = 0;
    }

    /// Out of a ticker's actions, back to the list it came from.
    fn palette_back(&mut self) {
        self.palette_sub = None;
        self.input.clear();
        self.palette_sel = 0;
    }

    /// Ctrl+S or a click on a star: the highlighted ticker on or off the
    /// watchlist.
    fn palette_star(&mut self) {
        let list = palette::items(self, &self.input);
        let sym = list.get(self.palette_sel).and_then(|it| it.symbol.clone()).or_else(|| self.palette_sub.clone());
        match sym {
            Some(s) => self.watch_toggle(&s),
            None => self.info("Ctrl+S works on a ticker: highlight one first."),
        }
        // Keep the highlight in range (a row can change).
        let n = palette::items(self, &self.input).len();
        self.palette_sel = self.palette_sel.min(n.saturating_sub(1));
    }

    pub fn close_palette(&mut self) {
        self.fresh_tab = false;
        self.typing = false;
        self.input.clear();
        self.palette_sel = 0;
        self.palette_cat = Cat::All;
        self.palette_sub = None;
    }

    fn move_palette(&mut self, step: isize) {
        let n = palette::items(self, &self.input).len() as isize;
        if n > 0 {
            self.palette_sel = (self.palette_sel as isize).saturating_add(step).clamp(0, n - 1) as usize;
        }
    }

    /// Runs the highlighted palette row (or what was typed, if nothing
    /// matches). `new_tab`: in a new tab, when the row can.
    fn palette_run(&mut self, new_tab: bool) {
        let list = palette::items(self, &self.input);
        let sel = self.palette_sel;
        // A row that only fills in the box (`Add several tickers`) keeps
        // the palette open.
        if let Some(it) = list.get(sel)
            && it.action == Action::Line(String::new())
            && let Some(f) = &it.fill
        {
            self.palette_sub = None;
            self.input = f.clone();
            self.palette_sel = 0;
            return;
        }
        let line = std::mem::take(&mut self.input);
        let fresh = self.fresh_tab;
        self.close_palette();
        self.fresh_tab = fresh;
        match list.into_iter().nth(sel) {
            Some(it) => match (new_tab, it.new_tab) {
                (true, Some(l)) => self.run(&l),
                _ => self.act(it.action),
            },
            None if !line.trim().is_empty() => self.run(&line),
            None => {}
        }
        self.fresh_tab = false;
    }

    pub fn act(&mut self, a: Action) {
        match a {
            Action::Line(l) => self.run(&l),
            Action::Lines(ls) => {
                for l in ls {
                    self.run(&l);
                }
            }
            Action::Goto(i) => self.switch_tab(i),
            Action::Tab(act, i) => self.tab_act(act, i),
            Action::View(v) => self.go_view(v),
            Action::Actions(s) => {
                self.start_typing("");
                self.palette_sub = Some(s);
            }
        }
    }

    fn on_menu_key(&mut self, key: KeyEvent) {
        let Some(menu) = &mut self.menu else { return };
        let n = menu.items.len();
        match key.code {
            KeyCode::Up => menu.sel = menu.sel.saturating_sub(1),
            KeyCode::Down => menu.sel = (menu.sel + 1).min(n.saturating_sub(1)),
            KeyCode::Enter => {
                let a = menu.items.get(menu.sel).map(|it| it.action.clone());
                self.menu = None;
                if let Some(a) = a {
                    self.act(a);
                }
            }
            _ => self.menu = None,
        }
    }

    /// The topmost clickable thing at `pos`.
    pub fn hit_at(&self, pos: Position) -> Option<Hit> {
        self.hits.iter().rev().find(|(r, _)| r.contains(pos)).map(|(_, h)| *h)
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        use MouseEventKind::{Down, Drag, Moved, ScrollDown, ScrollUp, Up};
        let pos = Position::new(m.column, m.row);
        let hit = self.hit_at(pos);
        match m.kind {
            Moved => {
                self.hover = Some(pos);
                // Hovering a palette or menu row highlights it, as on the web.
                if let Some(Hit::Row(i)) = hit {
                    match &mut self.menu {
                        Some(menu) => menu.sel = i,
                        None if self.typing => self.palette_sel = i,
                        None => {}
                    }
                }
                return;
            }
            Drag(MouseButton::Left) => {
                self.hover = Some(pos);
                if let (Some(from), Some(Hit::Tab(to))) = (self.drag, hit)
                    && from != to
                {
                    self.move_tab_to(from, to);
                    self.drag = Some(to);
                }
                return;
            }
            Up(_) => {
                self.drag = None;
                return;
            }
            _ => {}
        }
        // A menu or the palette takes every click while open; a click
        // anywhere else closes it.
        if let Some(menu) = &self.menu {
            if let (Down(MouseButton::Left), Some(Hit::Row(i))) = (m.kind, hit) {
                let a = menu.items.get(i).map(|it| it.action.clone());
                self.menu = None;
                if let Some(a) = a {
                    self.act(a);
                }
            } else if matches!(m.kind, Down(_)) {
                self.menu = None;
            }
            return;
        }
        if self.typing {
            match (m.kind, hit) {
                (Down(MouseButton::Left), Some(Hit::Row(i))) => {
                    self.palette_sel = i;
                    self.palette_run(m.modifiers.contains(KeyModifiers::CONTROL));
                }
                (Down(MouseButton::Left), Some(Hit::Star(i))) => {
                    self.palette_sel = i;
                    self.palette_star();
                }
                (Down(MouseButton::Left), Some(Hit::Cat(c))) => {
                    self.palette_cat = c;
                    self.palette_sub = None;
                    self.palette_sel = 0;
                }
                (ScrollDown, _) => self.move_palette(1),
                (ScrollUp, _) => self.move_palette(-1),
                (Down(_), _) if !self.palette_rect.is_some_and(|r| r.contains(pos)) => self.close_palette(),
                _ => {}
            }
            return;
        }
        if self.show_help {
            if matches!(m.kind, Down(_)) {
                self.show_help = false;
            }
            return;
        }
        match (m.kind, hit) {
            (Down(MouseButton::Left), Some(Hit::Tab(i))) => {
                self.switch_tab(i);
                self.drag = Some(i);
                return;
            }
            (Down(MouseButton::Left), Some(Hit::TabClose(i))) => return self.close_tab(i),
            (Down(MouseButton::Middle), Some(Hit::Tab(i) | Hit::TabClose(i))) => return self.close_tab(i),
            (Down(MouseButton::Right), Some(Hit::Tab(i) | Hit::TabClose(i))) => {
                let items = palette::tab_menu(self, i);
                self.menu = Some(Menu { at: pos, items, sel: 0 });
                return;
            }
            (Down(MouseButton::Left), Some(Hit::NewTab)) => return self.ctrl_t(),
            (Down(MouseButton::Left), Some(Hit::Search)) => return self.start_typing(""),
            (Down(MouseButton::Left), Some(Hit::Range(r))) => {
                self.range = r;
                self.focus = Panel::Chart;
                return;
            }
            (ScrollDown, Some(Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab)) => return self.cycle_tab(1),
            (ScrollUp, Some(Hit::Tab(_) | Hit::TabClose(_) | Hit::NewTab)) => return self.cycle_tab(-1),
            _ => {}
        }
        let Some(&(panel, rect)) = self.panel_rects.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        // Rows start one line below the panel's top border.
        let watch_row = (panel == Panel::Watchlist && m.row > rect.y)
            .then(|| (m.row - rect.y - 1) as usize)
            .and_then(|r| self.config.watchlist.get(r).cloned().map(|t| (r, t)));
        match m.kind {
            Down(MouseButton::Left) => {
                self.focus = panel;
                if let Some((row, t)) = watch_row {
                    if m.modifiers.contains(KeyModifiers::CONTROL) {
                        // Ctrl+click opens it in a new tab, like a link.
                        self.new_tab(None, Some(t));
                    } else {
                        self.selected = row;
                        self.open_selected();
                    }
                }
            }
            Down(MouseButton::Middle) => {
                if let Some((_, t)) = watch_row {
                    self.new_tab(None, Some(t));
                }
            }
            Down(MouseButton::Right) => {
                if let Some((row, t)) = watch_row {
                    self.selected = row;
                    self.menu = Some(Menu { at: pos, items: palette::ticker_menu(&t), sel: 0 });
                }
            }
            MouseEventKind::ScrollDown if panel == Panel::Chat => self.chat_scroll(-3),
            MouseEventKind::ScrollUp if panel == Panel::Chat => self.chat_scroll(3),
            MouseEventKind::ScrollDown if panel == Panel::Company => self.move_company(1),
            MouseEventKind::ScrollUp if panel == Panel::Company => self.move_company(-1),
            MouseEventKind::ScrollDown if panel == Panel::Oil => self.move_oil(1),
            MouseEventKind::ScrollUp if panel == Panel::Oil => self.move_oil(-1),
            MouseEventKind::ScrollDown if panel == Panel::Supply => self.move_supply(1),
            MouseEventKind::ScrollUp if panel == Panel::Supply => self.move_supply(-1),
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
            Command::WatchAdd(ts) => self.watch_add(&ts),
            Command::WatchRemove(ts) => self.watch_remove(&ts),
            Command::Compare(ts) => self.info(format!("Compare {} is coming in a later step.", ts.join(", "))),
            Command::Movers => self.focus = Panel::Movers,
            Command::Book(t, view) => {
                if let Some(t) = t {
                    self.open(t);
                }
                if let Some(v) = view {
                    self.set_book_view(v);
                }
                if self.solo.is_none() || self.solo == Some(Panel::Book) {
                    self.focus = Panel::Book;
                }
            }
            Command::Theme(t) if t == "dark" || t == "light" => {
                self.config.theme = t.clone();
                self.save_config(format!("Theme set to {t}."));
            }
            Command::Motion(on) => {
                self.config.animations = on;
                self.anim = Anim::new(on);
                self.save_config(if on { "Animations on.".into() } else { "Animations off.".into() });
            }
            Command::Theme(t) => self.error(format!("Unknown theme \"{t}\". Use dark or light.")),
            Command::View(v) => match ChartStyle::parse(&v) {
                Some(style) => {
                    self.config.chart_style = style.key().into();
                    self.save_config(format!("Charts now show as {}.", style.key()));
                }
                None => self.error(format!("Unknown view \"{v}\". Use candles or line.")),
            },
            Command::Study(s) if s == "graham" || s == "value" => {
                let on = !self.study_on_graham();
                if on {
                    self.config.studies.retain(|k| k != GRAHAM_OFF);
                } else {
                    self.config.studies.push(GRAHAM_OFF.into());
                }
                self.save_config(format!("Graham value line {}.", if on { "on" } else { "off" }));
            }
            Command::Study(s) if s == "off" || s == "none" => {
                self.config.studies.clear();
                self.config.studies.push(GRAHAM_OFF.into());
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
                None => self.error(format!(
                    "Unknown study \"{s}\". Use box, ma, bb, sr, fib, cloud, trend, cone, graham, or off."
                )),
            },
            Command::Supply(query, tree) => {
                // A one-panel tab becomes the map.
                if self.solo.is_some_and(|p| p != Panel::Supply) {
                    self.solo = Some(Panel::Supply);
                }
                self.open_supply(query, tree)
            }
            Command::Tab(TabCmd::New(solo, ticker)) => self.new_tab(solo, ticker),
            Command::Tab(TabCmd::Next) => self.cycle_tab(1),
            Command::Tab(TabCmd::Prev) => self.cycle_tab(-1),
            Command::Tab(TabCmd::Go(n)) if n <= self.tabs.len() => self.switch_tab(n - 1),
            Command::Tab(TabCmd::Go(n)) => self.error(format!("There's no tab {n}: {} open.", self.tabs.len())),
            Command::CloseTab => self.close_tab(self.active),
            Command::Reopen => self.reopen_tab(),
            Command::Dashboard => {
                self.solo = None;
                self.supply = None;
                self.company = None;
                self.oil = None;
                self.focus = Panel::Chart;
                self.info(format!("Every panel for {}.", self.ticker));
            }
            Command::Company(t, page) => self.open_company(t, page),
            Command::Congress(page, filter) => {
                if self.solo.is_some_and(|p| p != Panel::Oil) {
                    self.solo = Some(Panel::Oil);
                }
                self.open_congress(page, filter)
            }
            Command::Macro(page) => {
                if self.solo.is_some_and(|p| p != Panel::Oil) {
                    self.solo = Some(Panel::Oil);
                }
                self.open_macro(page)
            }
            Command::Oil(scope) => {
                if self.solo.is_some_and(|p| p != Panel::Oil) {
                    self.solo = Some(Panel::Oil);
                }
                self.open_oil(scope)
            }
            Command::Window(what, ticker) => self.open_window(what, ticker),
            Command::Hold(h) => self.hold(h),
            Command::Keys => self.open_keys(false),
            Command::SecContact(email) => {
                if !(email.contains('@') && email.contains('.')) {
                    return self.error("That doesn't look like an email. Try: sec you@example.com");
                }
                self.config.sec_contact = email;
                // Filings that were refused are asked for again straight away.
                self.filings.retain(|_, c| !matches!(c.state, Load::Failed(_)));
                self.save_config(
                    "Saved. The SEC will see this email with each filing request; nobody else does.".into(),
                );
            }
            Command::Kimi(k) => self.kimi_command(k),
            Command::Help => self.show_help = true,
            Command::Quit => self.should_quit = true,
        }
    }

    fn open(&mut self, ticker: String) {
        if self.solo == Some(Panel::Supply) {
            // A supply-only window: a typed ticker re-centres the map.
            return self.open_supply(Some(ticker), None);
        }
        self.supply = None;
        self.oil = None;
        if self.solo == Some(Panel::Oil) {
            self.solo = None;
        }
        if let Some(v) = &mut self.company
            && ticker != self.ticker
        {
            // The company view stays open and follows the new ticker.
            v.sel = 0;
        }
        if let Some(i) = self.config.watchlist.iter().position(|t| t == &ticker) {
            self.selected = i;
        }
        self.info(format!("Opened {ticker}."));
        self.config.recent.retain(|t| t != &ticker);
        self.config.recent.insert(0, ticker.clone());
        self.config.recent.truncate(8);
        if ticker != self.ticker {
            self.news_selected = 0;
        }
        self.ticker = ticker;
        // A one-panel window keeps its panel.
        self.focus = self.solo.unwrap_or(if self.company.is_some() { Panel::Company } else { Panel::Chart });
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

    pub fn start_typing(&mut self, seed: &str) {
        if !self.typing {
            self.palette_at = Instant::now();
        }
        self.typing = true;
        self.input = seed.to_string();
        self.palette_sel = 0;
        self.menu = None;
    }

    /// Shows only `panel`, full screen. Used for windows opened with `tab`.
    pub fn set_solo(&mut self, panel: Panel) {
        if panel == Panel::Supply && self.supply.is_none() {
            self.open_supply(Some(self.ticker.clone()), None);
        }
        if panel == Panel::Company && self.company.is_none() {
            self.company = Some(CompanyView::default());
        }
        if panel == Panel::Oil && self.oil.is_none() {
            self.oil = Some(OilView::default());
        }
        self.solo = Some(panel);
        self.focus = panel;
        self.info(format!("{} only · q closes this window", panel_title(panel)));
    }

    /// `window`: moves this tab to its own terminal; `window news [T]`
    /// opens one panel (or `dashboard`) there instead.
    fn open_window(&mut self, what: Option<String>, ticker: Option<String>) {
        let Some(what) = what else { return self.pop_out(self.active) };
        let key = match what.as_str() {
            "dashboard" | "all" | "home" => "dashboard".to_string(),
            w => match Panel::parse(w) {
                Some(p) => p.key().to_string(),
                None => {
                    return self.error(
                        "Which panel? Use dashboard, watchlist, portfolio, chart, book, stats, news, movers, supply, company or oil.",
                    );
                }
            },
        };
        let subject = match (&self.supply, key.as_str()) {
            (Some(v), "supply") if ticker.is_none() => v.root.clone(),
            _ => ticker.unwrap_or_else(|| self.ticker.clone()),
        };
        let name = if key == "dashboard" { "Dashboard".to_string() } else { capitalise(&key) };
        match crate::launch::open(&[key, subject.clone()]) {
            Ok(place) => self.info(format!("Opened {name} · {subject} in {place}.")),
            Err(e) => self.error(e),
        }
    }

    fn cycle_focus(&mut self, step: isize) {
        if self.solo.is_some() {
            return;
        }
        let order = self.panels();
        let n = order.len() as isize;
        let i = order.iter().position(|p| *p == self.focus).unwrap_or(0) as isize;
        self.focus = order[((i + step).rem_euclid(n)) as usize];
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

    /// The panels on screen, in Tab order. The supply map replaces the
    /// chart, stats, news and movers while it is open.
    pub fn panels(&self) -> Vec<Panel> {
        if let Some(p) = self.solo {
            return vec![p];
        }
        Panel::ORDER
            .into_iter()
            .filter(|p| match p {
                Panel::Watchlist | Panel::Portfolio => true,
                Panel::Oil => self.oil.is_some(),
                Panel::Supply => self.supply.is_some() && self.oil.is_none(),
                Panel::Company => self.company.is_some() && self.supply.is_none() && self.oil.is_none(),
                _ => self.supply.is_none() && self.company.is_none() && self.oil.is_none(),
            })
            .collect()
    }

    /// Opens the supply chain map on a company (the open ticker if none
    /// is named), as a map or a tree.
    pub(crate) fn open_supply(&mut self, query: Option<String>, tree: Option<bool>) {
        let graph = Graph::curated();
        self.oil = None;
        let query = query.or_else(|| self.supply.as_ref().map(|v| v.root.clone())).unwrap_or(self.ticker.clone());
        let root = match graph.find(&query) {
            Some(c) => c.id.clone(),
            None if crypto::is_crypto(&query) => {
                return self.error(format!("{query} is a coin, so it has no suppliers to map. Try supply NVDA."));
            }
            None => query.to_ascii_uppercase(),
        };
        let tree = tree.or(self.supply.as_ref().map(|v| v.tree)).unwrap_or(false);
        match &mut self.supply {
            Some(v) if v.root == root => v.tree = tree,
            Some(v) => {
                let old = std::mem::replace(v, SupplyView::new(root.clone(), tree));
                v.back = old.back;
                v.back.push(old.root);
            }
            None => self.supply = Some(SupplyView::new(root.clone(), tree)),
        }
        self.company = None;
        self.focus = Panel::Supply;
        if graph.company(&root).is_some() {
            self.info(format!(
                "Supply chain of {}. ↑↓ pick, ←→ suppliers or customers, Enter follow, Backspace back, Space {}.",
                self.supply_company(&root).name,
                if tree { "map" } else { "tree" }
            ));
        } else {
            self.info(format!("{root} isn't in the curated map yet. Reading its annual report from SEC EDGAR…"));
        }
    }

    /// A company by key: from the curated map, else a bare one from its ticker.
    pub fn supply_company(&self, id: &str) -> Company {
        if let Some(c) = Graph::curated().company(id) {
            return c.clone();
        }
        let name = match self.fundamentals.get(id).map(|c| &c.state) {
            Some(Load::Ready(f)) => f.name.clone().unwrap_or_default(),
            _ => String::new(),
        };
        Company::bare(id, &name, "")
    }

    /// The US ticker to look a company up by, if it has one.
    fn quote_of(&self, id: &str) -> Option<String> {
        match Graph::curated().company(id) {
            Some(c) => c.quote.clone(),
            None => Some(id.to_string()),
        }
    }

    pub fn filing_of(&self, id: &str) -> Option<&Load<Filing>> {
        self.quote_of(id).and_then(|q| self.filings.get(&q)).map(|c| &c.state)
    }

    pub fn peers_of(&self, id: &str) -> Option<&Load<Vec<Peer>>> {
        self.quote_of(id).and_then(|q| self.peers.get(&q)).map(|c| &c.state)
    }

    /// Suppliers (upstream) or customers of a company from every source:
    /// the curated map, its own annual report, then Finnhub.
    pub fn supply_edges(&self, id: &str, upstream: bool) -> Vec<Edge> {
        let graph = Graph::curated();
        let mut edges = graph.edges(id, upstream);
        if let Some(Load::Ready(f)) = self.filing_of(id) {
            edges = supply::merge_edges(edges, supply::filing_edges(graph, id, f, upstream));
        }
        if let Some(Load::Ready(p)) = self.peers_of(id) {
            edges = supply::merge(edges, p, id, upstream);
        }
        edges
    }

    /// The tree view's rows: everything upstream, then everything downstream.
    pub fn supply_tree(&self) -> Vec<(bool, TreeRow)> {
        let Some(v) = &self.supply else { return Vec::new() };
        let edges = |id: &str, up: bool| self.supply_edges(id, up);
        let up = supply::tree(&v.root, true, TREE_DEPTH, &edges).into_iter().map(|r| (true, r));
        let down = supply::tree(&v.root, false, TREE_DEPTH, &edges).into_iter().map(|r| (false, r));
        up.chain(down).collect()
    }

    /// The highlighted link, in either view.
    pub fn supply_selected(&self) -> Option<(bool, Edge)> {
        let v = self.supply.as_ref()?;
        if v.tree {
            let rows = self.supply_tree();
            let (up, r) = rows.into_iter().nth(v.tree_sel)?;
            Some((up, r.edge))
        } else {
            let up = !v.downstream;
            let list = self.supply_edges(&v.root, up);
            let i = v.sel[usize::from(v.downstream)].min(list.len().saturating_sub(1));
            list.into_iter().nth(i).map(|e| (up, e))
        }
    }

    /// Asks for the centre company's annual report and Finnhub lists.
    fn request_supply(&mut self) {
        let Some(root) = self.supply.as_ref().map(|v| v.root.clone()) else { return };
        let Some(q) = self.quote_of(&root) else { return };
        if due_in(&mut self.filings, &q, FILING_FRESH_FOR) {
            self.outbox.push(Request::Filing { symbol: q.clone(), contact: self.config.sec_contact() });
        }
        if due_in(&mut self.peers, &q, FILING_FRESH_FOR) {
            self.outbox.push(Request::Peers { symbol: q.clone() });
        }
        // Not curated: get its name from the company profile too.
        if Graph::curated().company(&root).is_none() && due_in(&mut self.fundamentals, &q, FUNDAMENTALS_FRESH_FOR) {
            self.outbox.push(Request::Fundamentals { symbol: q });
        }
    }

    /// US tickers on the open map, centre first, for live prices.
    fn supply_quotes(&self) -> Vec<String> {
        let Some(v) = &self.supply else { return Vec::new() };
        let mut ids = vec![v.root.clone()];
        for up in [true, false] {
            ids.extend(self.supply_edges(&v.root, up).into_iter().map(|e| e.other.id));
        }
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if let Some(q) = self.supply_company(&id).quote
                && !out.contains(&q)
            {
                out.push(q);
            }
        }
        out.truncate(SUPPLY_PRICED);
        out
    }

    /// Keys for the supply map. Returns false for keys it doesn't use.
    fn on_supply_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Up => self.move_supply(-1),
            KeyCode::Down => self.move_supply(1),
            KeyCode::PageUp => self.move_supply(-10),
            KeyCode::PageDown => self.move_supply(10),
            KeyCode::Left | KeyCode::Right => {
                if let Some(v) = &mut self.supply
                    && !v.tree
                {
                    v.downstream = key.code == KeyCode::Right;
                }
            }
            KeyCode::Char(' ') => {
                if let Some(v) = &mut self.supply {
                    v.tree = !v.tree;
                }
            }
            KeyCode::Enter => {
                if let Some((_, e)) = self.supply_selected() {
                    self.open_supply(Some(e.other.id), None);
                }
            }
            KeyCode::Backspace => {
                let prev = self.supply.as_mut().and_then(|v| v.back.pop());
                match prev {
                    Some(p) => {
                        let tree = self.supply.as_ref().is_some_and(|v| v.tree);
                        let back = self.supply.as_ref().map(|v| v.back.clone()).unwrap_or_default();
                        let mut v = SupplyView::new(p, tree);
                        v.back = back;
                        self.supply = Some(v);
                        let name = self.supply.as_ref().map(|v| self.supply_company(&v.root).name).unwrap_or_default();
                        self.info(format!("Back to {name}."));
                    }
                    None => self.info("This is where you started. Esc closes the map."),
                }
            }
            KeyCode::Char('o') if ctrl => self.open_filings(),
            KeyCode::Esc if self.solo.is_none() => {
                self.supply = None;
                self.focus = Panel::Chart;
                self.info("Closed the supply chain map.");
            }
            _ => return false,
        }
        true
    }

    fn move_supply(&mut self, step: isize) {
        self.focus = Panel::Supply;
        let len = match &self.supply {
            Some(v) if v.tree => self.supply_tree().len(),
            Some(v) => self.supply_edges(&v.root, !v.downstream).len(),
            None => return,
        };
        let last = len.saturating_sub(1) as isize;
        if let Some(v) = &mut self.supply {
            let slot = if v.tree { &mut v.tree_sel } else { &mut v.sel[usize::from(v.downstream)] };
            *slot = (*slot as isize + step).clamp(0, last) as usize;
        }
    }

    /// Opens the highlighted company's SEC filings (or the centre
    /// company's latest annual report) in the browser, to check a link.
    fn open_filings(&mut self) {
        let Some(v) = &self.supply else { return };
        let url = match self.supply_selected() {
            Some((_, e)) if e.link.confidence == supply::Confidence::Extracted => match self.filing_of(&v.root) {
                Some(Load::Ready(f)) => Some(f.url.clone()),
                _ => None,
            },
            Some((_, e)) => e.other.filings_url(),
            None => self.supply_company(&v.root).filings_url(),
        };
        match url {
            None => self.error("This company doesn't file with the SEC; its source is named on screen."),
            Some(u) => match crate::launch::open_url(&u) {
                Ok(()) => self.info("Opened the SEC filings in your browser."),
                Err(e) => self.error(e),
            },
        }
    }

    /// Opens the company view on a ticker (the open one if none is named).
    fn open_company(&mut self, ticker: Option<String>, page: Option<CompanyPage>) {
        let ticker = ticker.unwrap_or_else(|| self.ticker.clone());
        if crypto::is_crypto(&ticker) {
            return self.error(format!("{ticker} is a coin: it has no sales or reports. Try company AAPL."));
        }
        self.supply = None;
        self.oil = None;
        // An open view keeps its page unless another is asked for.
        let page = page.or(self.company.as_ref().map(|v| v.page)).unwrap_or_default();
        self.company = Some(CompanyView { sel: 0, page });
        if ticker != self.ticker {
            self.news_selected = 0;
        }
        self.ticker = ticker;
        self.focus = Panel::Company;
        self.info(format!(
            "{} · {}. ← → turns the page, ↑↓ picks a line, Enter opens its source, Esc closes.",
            self.ticker,
            page.name()
        ));
    }

    pub fn ticker_financials(&self) -> Option<&Load<Financials>> {
        self.financials.get(&self.ticker).map(|c| &c.state)
    }

    pub fn ticker_breakdown(&self) -> Option<&Load<Breakdown>> {
        self.breakdowns.get(&self.ticker).map(|c| &c.state)
    }

    fn request_company(&mut self) {
        if self.company.is_none() || crypto::is_crypto(&self.ticker) {
            return;
        }
        let symbol = self.ticker.clone();
        let numbers = due_in(&mut self.financials, &symbol, COMPANY_FRESH_FOR);
        let split = due_in(&mut self.breakdowns, &symbol, COMPANY_FRESH_FOR);
        if numbers || split {
            self.outbox.push(Request::Company { symbol: symbol.clone(), contact: self.config.sec_contact() });
        }
        // Five years of prices, for valuation against the company's own history.
        let key = (symbol.clone(), Range::Year5);
        if due_in(&mut self.charts, &key, chart_fresh_for(Range::Year5)) {
            self.outbox.push(Request::History { symbol, range: Range::Year5 });
        }
    }

    /// The "what's next" list: the company's outlook, its launches and
    /// plans (earnings release first, then product headlines), and recent
    /// filings. The screen and the keys both read it, so they agree.
    pub fn company_feed(&self) -> Vec<FeedItem> {
        use crate::data::financials::is_plan_headline;
        let mut out = Vec::new();
        if let Some(Load::Ready(b)) = self.ticker_breakdown() {
            for q in &b.outlook {
                out.push(FeedItem {
                    section: FeedSection::Outlook,
                    text: q.text.clone(),
                    source: q.source.clone(),
                    date: None,
                    url: q.url.clone(),
                });
            }
            for q in &b.highlights {
                out.push(FeedItem {
                    section: FeedSection::Plans,
                    text: q.text.clone(),
                    source: q.source.clone(),
                    date: None,
                    url: q.url.clone(),
                });
            }
        }
        if let Some(Load::Ready(n)) = self.ticker_news() {
            for h in n.items.iter().filter(|h| is_plan_headline(&h.title)).take(8) {
                out.push(FeedItem {
                    section: FeedSection::Plans,
                    text: h.title.clone(),
                    source: h.publisher.clone(),
                    date: chrono::DateTime::from_timestamp(h.time, 0).map(|d| d.date_naive()),
                    url: h.url.clone(),
                });
            }
        }
        if let Some(Load::Ready(f)) = self.ticker_financials() {
            for e in &f.events {
                out.push(FeedItem {
                    section: FeedSection::Filings,
                    text: e.what.clone(),
                    source: e.form.clone(),
                    date: Some(e.date),
                    url: e.url.clone(),
                });
            }
        }
        out
    }

    /// Keys for the company view. Returns false for keys it doesn't use.
    fn on_company_key(&mut self, key: KeyEvent) -> bool {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Up => self.move_company(-1),
            KeyCode::Down => self.move_company(1),
            KeyCode::Left if key.modifiers.is_empty() => self.turn_company_page(-1),
            KeyCode::Right if key.modifiers.is_empty() => self.turn_company_page(1),
            KeyCode::PageUp => self.move_company(-8),
            KeyCode::PageDown => self.move_company(8),
            KeyCode::Enter => {
                let sel = self.company.as_ref().map_or(0, |v| v.sel);
                match self.company_feed().get(sel).map(|i| i.url.clone()).filter(|u| !u.is_empty()) {
                    Some(url) => match crate::launch::open_url(&url) {
                        Ok(()) => self.info("Opened the source in your browser."),
                        Err(e) => self.error(e),
                    },
                    None => self.error("Nothing to open on this line."),
                }
            }
            KeyCode::Char('o') if ctrl => {
                let url = match self.ticker_financials() {
                    Some(Load::Ready(f)) => Some(f.filings_url.clone()),
                    _ => None,
                };
                match url {
                    Some(u) => match crate::launch::open_url(&u) {
                        Ok(()) => self.info("Opened the SEC filings in your browser."),
                        Err(e) => self.error(e),
                    },
                    None => self.error("The SEC filings haven't loaded yet."),
                }
            }
            KeyCode::Esc if self.solo.is_none() => {
                self.company = None;
                self.focus = Panel::Chart;
                self.info("Closed the company view.");
            }
            _ => return false,
        }
        true
    }

    fn turn_company_page(&mut self, step: isize) {
        let Some(v) = &mut self.company else { return };
        let all = CompanyPage::ALL;
        let i = all.iter().position(|p| *p == v.page).unwrap_or(0) as isize;
        v.page = all[(i + step).rem_euclid(all.len() as isize) as usize];
        let name = v.page.name();
        self.info(format!("{name} · ← → turns the page"));
    }

    fn move_company(&mut self, step: isize) {
        self.focus = Panel::Company;
        let last = self.company_feed().len().saturating_sub(1) as isize;
        if let Some(v) = &mut self.company {
            v.sel = (v.sel as isize + step).clamp(0, last) as usize;
        }
    }

    /// Puts tickers on the watchlist (those not there yet), in order.
    pub fn watch_add(&mut self, ts: &[String]) {
        let new: Vec<String> = ts.iter().filter(|t| !self.config.watchlist.contains(t)).cloned().collect();
        if new.is_empty() {
            let msg = match ts {
                [one] => format!("{one} is already on the watchlist."),
                _ => "They're all on the watchlist already.".into(),
            };
            return self.info(msg);
        }
        self.config.watchlist.extend(new.iter().cloned());
        self.save_config(format!("Added {} to the watchlist.", join_and(&new)));
    }

    /// Takes tickers off the watchlist.
    pub fn watch_remove(&mut self, ts: &[String]) {
        let gone: Vec<String> = ts.iter().filter(|t| self.config.watchlist.contains(t)).cloned().collect();
        if gone.is_empty() {
            let msg = match ts {
                [one] => format!("{one} isn't on the watchlist."),
                _ => "None of them are on the watchlist.".into(),
            };
            return self.error(msg);
        }
        self.config.watchlist.retain(|x| !gone.contains(x));
        self.selected = self.selected.min(self.config.watchlist.len().saturating_sub(1));
        self.save_config(format!("Removed {} from the watchlist.", join_and(&gone)));
    }

    /// On the watchlist: off it; off it: on it.
    pub fn watch_toggle(&mut self, t: &str) {
        let t = vec![t.to_string()];
        if self.config.watchlist.contains(&t[0]) { self.watch_remove(&t) } else { self.watch_add(&t) }
    }

    fn save_config(&mut self, ok: String) {
        match self.config.save() {
            Ok(()) => self.info(ok),
            Err(e) => self.error(format!("{ok} But saving failed: {e:#}")),
        }
    }

    pub(crate) fn info(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: false, at: Instant::now() };
    }

    pub(crate) fn error(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: true, at: Instant::now() };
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

/// Where the oil map is looking, and which country is picked.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OilView {
    /// What the map shows: Europe's fuel, reserves, stocks or oil in the ground.
    pub scope: oil::Scope,
    pub sel: usize,
    /// The macro page, when the view shows one; None is the oil maps.
    pub page: Option<econ::Page>,
    /// The Congress page, when the view shows trades by members of Congress.
    pub congress: Option<congress::Page>,
    /// Only the trades in this stock, on the Congress trades page.
    pub filter: Option<String>,
}

impl App {
    /// Opens the oil map at a scope, or where it was (Europe at first).
    pub(crate) fn open_oil(&mut self, scope: Option<oil::Scope>) {
        self.supply = None;
        self.company = None;
        let scope = scope.or(self.oil.as_ref().map(|v| v.scope)).unwrap_or_default();
        let sel = self.oil.as_ref().filter(|v| v.scope == scope).map_or(0, |v| v.sel);
        self.oil = Some(OilView { scope, sel, ..OilView::default() });
        self.focus = Panel::Oil;
        self.info(format!("{} ↑↓ pick a country, ←→ change map, Esc closes.", scope.about()));
    }

    /// Opens a macro page (growth, prices, jobs…), or where the view was.
    /// Energy is the oil maps.
    pub(crate) fn open_macro(&mut self, page: Option<econ::Page>) {
        let page = page.or(self.oil.as_ref().and_then(|v| v.page)).unwrap_or(econ::Page::Gauge(econ::Gauge::Growth));
        if page == econ::Page::Energy {
            return self.open_oil(None);
        }
        self.supply = None;
        self.company = None;
        let scope = self.oil.as_ref().map(|v| v.scope).unwrap_or_default();
        let sel = self.oil.as_ref().filter(|v| v.page == Some(page)).map_or(0, |v| v.sel);
        self.oil = Some(OilView { scope, sel, page: Some(page), ..OilView::default() });
        self.focus = Panel::Oil;
        let about = match page {
            econ::Page::Gauge(g) => g.about(),
            econ::Page::Europe => "Consumer prices in every European country, month by month (Eurostat).",
            _ => "Armenia: monthly prices and activity from Armstat, yearly figures from the World Bank.",
        };
        self.info(format!("{about} ↑↓ pick a country, ←→ change page, Esc closes."));
    }

    /// Opens trades by members of Congress: a page, and perhaps one stock.
    pub(crate) fn open_congress(&mut self, page: Option<congress::Page>, filter: Option<String>) {
        self.supply = None;
        self.company = None;
        let keep = self.oil.as_ref().filter(|v| v.congress.is_some());
        let page = page.or(keep.and_then(|v| v.congress)).unwrap_or_default();
        let filter = filter.or(keep.and_then(|v| v.filter.clone()));
        let sel = keep.filter(|v| v.congress == Some(page) && v.filter == filter).map_or(0, |v| v.sel);
        let scope = self.oil.as_ref().map(|v| v.scope).unwrap_or_default();
        self.oil = Some(OilView { scope, sel, page: None, congress: Some(page), filter: filter.clone() });
        self.focus = Panel::Oil;
        let about = match &filter {
            Some(t) => format!("Trades in {t} by members of Congress."),
            None => "Stocks bought and sold by members of Congress, as they report them.".to_string(),
        };
        self.info(format!("{about} ↑↓ pick, ←→ change page, Esc closes."));
    }

    /// What the Congress page lists, in order: trade ids, stock symbols or
    /// member names.
    pub fn congress_items(&self) -> Vec<String> {
        let (Some(v), Some(Cached { state: Load::Ready(r), .. })) = (&self.oil, &self.congress_data) else {
            return Vec::new();
        };
        match v.congress {
            Some(congress::Page::Trades) | None => {
                r.of(v.filter.as_deref().unwrap_or("")).map(|t| t.id.clone()).collect()
            }
            Some(congress::Page::Tickers) => r.tickers().into_iter().map(|t| t.ticker).collect(),
            Some(congress::Page::People) => r.people().into_iter().map(|p| p.name).collect(),
        }
    }

    /// Enter on the Congress page: a trade opens its chart, a stock lists
    /// only its trades.
    fn congress_enter(&mut self) {
        let Some(v) = &self.oil else { return };
        let (page, sel) = (v.congress.unwrap_or_default(), v.sel);
        let items = self.congress_items();
        let Some(key) = items.get(sel.min(items.len().saturating_sub(1))).cloned() else { return };
        match page {
            congress::Page::Tickers => self.open_congress(Some(congress::Page::Trades), Some(key)),
            congress::Page::Trades => {
                let sym = match &self.congress_data {
                    Some(Cached { state: Load::Ready(r), .. }) => {
                        r.trades.iter().find(|t| t.id == key).and_then(|t| t.ticker.clone())
                    }
                    _ => None,
                };
                match sym {
                    Some(sym) => self.open(sym),
                    None => self.error("This filing has no ticker to open."),
                }
            }
            congress::Page::People => {}
        }
    }

    /// The countries a macro page lists, in order.
    pub fn macro_items(&self) -> Vec<String> {
        let (Some(v), Some(Cached { state: Load::Ready(r), .. })) = (&self.oil, &self.macro_data) else {
            return Vec::new();
        };
        match v.page {
            Some(econ::Page::Gauge(g)) => r.ranked(g),
            Some(econ::Page::Europe) => r.ranked_places(),
            Some(_) => crate::ui::macro_view::NEIGHBOURS.iter().map(|c| c.to_string()).collect(),
            None => Vec::new(),
        }
    }

    /// The countries the oil map lists, in order: Europe's fuel stocks
    /// (most at risk first) or the strategic reserves (largest first).
    pub fn oil_items(&self) -> Vec<String> {
        if self.oil.as_ref().is_some_and(|v| v.congress.is_some()) {
            return self.congress_items();
        }
        if self.oil.as_ref().is_some_and(|v| v.page.is_some()) {
            return self.macro_items();
        }
        let (Some(v), Some(Cached { state: Load::Ready(r), .. })) = (&self.oil, &self.oil_data) else {
            return Vec::new();
        };
        r.items(v.scope)
    }

    fn on_oil_key(&mut self, key: KeyEvent) -> bool {
        match key.code {
            KeyCode::Up => self.move_oil(-1),
            KeyCode::Down => self.move_oil(1),
            KeyCode::PageUp => self.move_oil(-8),
            KeyCode::PageDown => self.move_oil(8),
            KeyCode::Left | KeyCode::Right
                if key.modifiers.is_empty() && self.oil.as_ref().is_some_and(|v| v.congress.is_some()) =>
            {
                let by = if key.code == KeyCode::Left { -1 } else { 1 };
                let page = self.oil.as_ref().and_then(|v| v.congress).unwrap_or_default().step(by);
                self.open_congress(Some(page), None);
            }
            KeyCode::Enter if self.oil.as_ref().is_some_and(|v| v.congress.is_some()) => self.congress_enter(),
            KeyCode::Esc if self.oil.as_ref().is_some_and(|v| v.congress.is_some() && v.filter.is_some()) => {
                if let Some(v) = &mut self.oil {
                    v.filter = None;
                    v.sel = 0;
                }
                self.info("Showing every stock again.");
            }
            KeyCode::Left | KeyCode::Right if key.modifiers.is_empty() => {
                use crate::ui::macro_view::{Stop, here, step};
                let by = if key.code == KeyCode::Left { -1 } else { 1 };
                match step(here(self), by) {
                    Stop::Page(p) => self.open_macro(Some(p)),
                    Stop::Oil(s) => self.open_oil(Some(s)),
                }
            }
            KeyCode::Esc if self.solo.is_none() => {
                self.oil = None;
                self.focus = Panel::Chart;
                self.info("Closed the macro view.");
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn move_oil(&mut self, step: isize) {
        self.focus = Panel::Oil;
        let last = self.oil_items().len().saturating_sub(1) as isize;
        if let Some(v) = &mut self.oil {
            v.sel = (v.sel as isize + step).clamp(0, last) as usize;
        }
    }
}

fn panel_title(p: Panel) -> &'static str {
    match p {
        Panel::Watchlist => "Watchlist",
        Panel::Portfolio => "Portfolio",
        Panel::Chart => "Chart",
        Panel::Book => "Order book",
        Panel::Stats => "Key stats",
        Panel::News => "News",
        Panel::Movers => "Movers",
        Panel::Supply => "Supply chain",
        Panel::Company => "Company",
        Panel::Oil => "Macro",
        Panel::Chat => "Kimi",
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

/// Coins and their `-USD` pairs share a logo.
fn logo_key(symbol: &str) -> String {
    symbol.trim().trim_end_matches("-USD").to_ascii_uppercase()
}

/// "AAPL", "AAPL and MSFT", "AAPL, MSFT and NVDA".
pub fn join_and(xs: &[String]) -> String {
    match xs {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}
