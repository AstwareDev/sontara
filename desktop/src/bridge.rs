//! The link between the data hub and the windows.
//!
//! `Shared` is the app's state, kept by Tauri and handed to every command.
//! `forward` runs on its own thread: it takes each `Update` from the hub
//! and sends it to the windows as an event, in a shape that is easy to
//! read in JavaScript.

use std::collections::{BTreeMap, HashMap};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::{Value, json};
use sontara_core::config::Config;
use sontara_core::data::book::{Book, Print};
use sontara_core::data::history::{self, Candle};
use sontara_core::data::{BookFrom, Feed, FeedState, Hub, Source, Update, crypto, venues};
use sontara_core::portfolio::Portfolio;
use sontara_core::studies::{self, Band, DarvasBox, Signal, Study};
use sontara_core::theories::Mark;
use sontara_core::{Range, sample};
use tauri::{AppHandle, Emitter, Manager};

/// How often gathered prices and books go out: about twelve times a second.
/// Fast enough to feel live, slow enough that a busy book never floods the UI.
const FLUSH: Duration = Duration::from_millis(80);

/// What one window has on screen, so the hub follows only what is shown.
#[derive(Debug, Clone, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wants {
    /// Tickers whose prices the window shows (besides the watchlist).
    #[serde(default)]
    pub quotes: Vec<String>,
    /// The ticker whose order book and trades are open.
    #[serde(default)]
    pub book: Option<String>,
    /// "auto", "all", or an exchange name ("kraken").
    #[serde(default)]
    pub book_from: Option<String>,
    /// The coin whose prices are compared across exchanges.
    #[serde(default)]
    pub compare: Option<String>,
    /// When the window last changed its book or comparison. The newest one
    /// wins, since the hub follows one book at a time.
    #[serde(skip)]
    pub seq: u64,
}

pub struct Shared {
    hub: Mutex<Hub>,
    updates: Mutex<Option<Receiver<Update>>>,
    pub config: Mutex<Config>,
    pub portfolio: Mutex<Portfolio>,
    /// Per window label.
    pub wants: Mutex<BTreeMap<String, Wants>>,
    pub seq: Mutex<u64>,
    /// The latest of everything, for a window that opens later.
    pub quotes: Mutex<HashMap<String, QuoteOut>>,
    pub feeds: Mutex<BTreeMap<String, FeedOut>>,
    /// The order book the hub follows now: its coin or ticker, and where from.
    pub book: Mutex<(Option<String>, BookFrom)>,
    pub logos: crate::logos::Logos,
    /// For logos; the hub has its own.
    pub client: reqwest::Client,
    /// The AAA bond yield for the Graham value, and when it was read.
    pub bond: Mutex<Option<(Instant, sontara_core::data::bonds::BondYield)>>,
    /// Oil stocks and reserves, and when they were read.
    pub oil: Mutex<Option<(Instant, sontara_core::oil::Report)>>,
    /// Growth, prices and jobs (World Bank, Eurostat, Armstat), and when they were read.
    pub economy: Mutex<Option<(Instant, sontara_core::econ::Report)>>,
    /// Stock trades by members of Congress, and when they were read.
    pub congress: Mutex<Option<(Instant, sontara_core::congress::Report)>>,
    /// Supply chain sources per US ticker: the annual report's quotes and
    /// Finnhub's lists, each with when it was read.
    pub filings: Mutex<HashMap<String, Read<sontara_core::data::edgar::Filing>>>,
    pub peers: Mutex<HashMap<String, Read<Vec<sontara_core::supply::Peer>>>>,
    /// A config or portfolio file that could not be read, shown once.
    pub problems: Mutex<Vec<String>>,
}

/// An answer from a slow source, and when it came.
pub type Read<T> = (Instant, Result<T, String>);

/// Locks a mutex, carrying on if a panic elsewhere poisoned it: every value
/// kept here is complete after each write, so it is still good to read.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    pub fn start() -> anyhow::Result<Self> {
        let mut problems = Vec::new();
        let config = Config::load().unwrap_or_else(|e| {
            problems.push(format!("{e:#}. Using the default settings."));
            Config::default()
        });
        let portfolio = Portfolio::load().unwrap_or_else(|e| {
            problems.push(format!("{e:#}"));
            Portfolio::default()
        });
        let followed = followed(&config, &portfolio, &[]);
        let mut hub = Hub::start(crypto::symbols_in(&followed), stocks_in(&followed))?;
        // The forwarding thread owns the receiving end; the hub keeps an
        // empty one in its place.
        let updates = std::mem::replace(&mut hub.updates, mpsc::channel().1);
        Ok(Self {
            hub: Mutex::new(hub),
            updates: Mutex::new(Some(updates)),
            config: Mutex::new(config),
            portfolio: Mutex::new(portfolio),
            wants: Mutex::default(),
            seq: Mutex::new(0),
            quotes: Mutex::default(),
            feeds: Mutex::default(),
            book: Mutex::new((None, BookFrom::Auto)),
            logos: crate::logos::Logos::default(),
            client: sontara_core::data::keycheck::client(),
            bond: Mutex::new(None),
            oil: Mutex::new(None),
            economy: Mutex::new(None),
            congress: Mutex::new(None),
            filings: Mutex::new(HashMap::new()),
            peers: Mutex::new(HashMap::new()),
            problems: Mutex::new(problems),
        })
    }

    pub fn hub(&self) -> MutexGuard<'_, Hub> {
        lock(&self.hub)
    }

    /// Tells the hub what to follow: the union of every window's wants, the
    /// watchlist and the portfolio. The newest book and comparison win.
    pub fn apply_wants(&self) {
        let wants = lock(&self.wants).clone();
        let extra: Vec<String> = wants.values().flat_map(|w| w.quotes.iter().cloned()).collect();
        let list = followed(&lock(&self.config), &lock(&self.portfolio), &extra);
        let newest = wants.values().filter(|w| w.book.is_some() || w.compare.is_some()).max_by_key(|w| w.seq);
        let hub = self.hub();
        hub.set_symbols(crypto::symbols_in(&list), stocks_in(&list));
        let (book, from, compare) = match newest {
            Some(w) => (
                w.book.as_deref().map(feed_symbol),
                book_from(w.book_from.as_deref()),
                w.compare.as_deref().filter(|s| crypto::is_crypto(s)).map(feed_symbol),
            ),
            None => (None, BookFrom::Auto, None),
        };
        *lock(&self.book) = (book.clone(), from);
        hub.set_book_from(from);
        hub.set_book(book);
        hub.set_compare(compare);
    }

    pub fn next_seq(&self) -> u64 {
        let mut n = lock(&self.seq);
        *n += 1;
        *n
    }
}

/// Everything followed, in order, without repeats.
fn followed(config: &Config, portfolio: &Portfolio, extra: &[String]) -> Vec<String> {
    let mut list = config.watchlist.clone();
    for s in portfolio.symbols().into_iter().chain(extra.iter().cloned()) {
        let s = s.trim().to_ascii_uppercase();
        if !s.is_empty() && !list.contains(&s) {
            list.push(s);
        }
    }
    list
}

fn stocks_in(list: &[String]) -> Vec<String> {
    list.iter().filter(|s| !crypto::is_crypto(s)).cloned().collect()
}

/// `BTC-USD` and `BTC` are the same coin to the feeds.
pub fn feed_symbol(s: &str) -> String {
    s.trim_end_matches("-USD").to_string()
}

pub fn book_from(word: Option<&str>) -> BookFrom {
    match word.unwrap_or("auto") {
        "all" => BookFrom::All,
        w => venues::find(w).map(BookFrom::One).unwrap_or(BookFrom::Auto),
    }
}

// ---------------------------------------------------------------------------
// What goes to the windows

#[derive(Debug, Clone, Serialize)]
pub struct QuoteOut {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
    /// "Binance", "Alpaca", … or "sample" for the placeholder shown until
    /// a feed sends the real price.
    pub source: String,
    pub live: bool,
}

impl QuoteOut {
    /// The placeholder price for a ticker no feed has priced yet.
    pub fn sample(symbol: &str) -> Self {
        let q = sample::quote(symbol);
        Self { symbol: symbol.into(), price: q.price, change_pct: q.change_pct, source: "sample".into(), live: false }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FeedOut {
    /// "crypto", "stocks", "book", or an exchange's name.
    pub feed: String,
    /// "connecting", "live" or "down".
    pub state: &'static str,
    pub source: Option<&'static str>,
    /// Why it is down, and when the next try is.
    pub text: Option<String>,
}

fn feed_out(feed: String, s: FeedState) -> FeedOut {
    match s {
        FeedState::Connecting(src) => FeedOut { feed, state: "connecting", source: Some(src.name()), text: None },
        FeedState::Live(src) => FeedOut { feed, state: "live", source: Some(src.name()), text: None },
        FeedState::Down(why) => FeedOut { feed, state: "down", source: None, text: Some(why) },
    }
}

/// A chart and every study drawn on it, worked out here so the web UI
/// and the terminal read the same Darvas boxes and signals.
#[derive(Debug, Serialize)]
pub struct ChartOut {
    pub symbol: String,
    pub range: &'static str,
    pub source: &'static str,
    pub candles: Vec<Candle>,
    /// The first candle to show; the ones before it only warm up the studies.
    pub start: usize,
    pub sma_fast: Vec<Option<f64>>,
    pub sma_slow: Vec<Option<f64>>,
    pub bands: Vec<Option<Band>>,
    pub boxes: Vec<DarvasBox>,
    /// Boxes projected past the last candle, and what they're based on.
    pub outlook: Option<studies::Outlook>,
    /// Each theory's overlay, by its study key ("sr", "fib", "cloud",
    /// "trend", "cone"), in candle indexes; some reach into the future.
    pub theories: std::collections::BTreeMap<&'static str, Vec<Mark>>,
    /// Bars after the last candle the theories were drawn into.
    pub ahead: usize,
    pub rsi: Option<f64>,
    /// Plain-language readings. Only on daily bars (the 1y chart), as the
    /// frameworks are meant to be read.
    pub signals: Vec<Signal>,
}

pub fn chart_out(symbol: String, range: Range, h: history::History) -> ChartOut {
    let c = h.candles;
    let signals = if range == Range::Year1 {
        let mut s = studies::signals(&c, |i| {
            chrono::DateTime::from_timestamp(c[i].t, 0).map(|d| d.format("%b %-d").to_string()).unwrap_or_default()
        });
        s.extend(sontara_core::theories::signals(&c));
        s
    } else {
        Vec::new()
    };
    let start = history::display_start(&c, range);
    let ahead = ((c.len() - start) / 6).clamp(5, 40);
    let theories =
        Study::ALL.into_iter().filter_map(|s| Some((s.key(), s.theory()?.marks(&c, start, ahead)))).collect();
    let boxes = studies::darvas(&c);
    ChartOut {
        symbol,
        range: range.label(),
        source: h.source.name(),
        start,
        sma_fast: studies::sma(&c, studies::FAST),
        sma_slow: studies::sma(&c, studies::SLOW),
        bands: studies::bollinger(&c),
        outlook: studies::outlook(&c, &boxes),
        boxes,
        theories,
        ahead,
        rsi: studies::rsi(&c),
        signals,
        candles: c,
    }
}

#[derive(Clone, Serialize)]
struct BookOut<'a> {
    symbol: &'a str,
    source: &'static str,
    book: &'a Book,
    /// Per level, the exchanges in it, when the book is several merged.
    bid_from: Vec<Vec<&'static str>>,
    ask_from: Vec<Vec<&'static str>>,
}

#[derive(Clone, Serialize)]
struct PrintsOut<'a> {
    symbol: &'a str,
    source: &'static str,
    prints: Vec<PrintOut>,
}

#[derive(Clone, Serialize)]
struct PrintOut {
    price: f64,
    size: f64,
    time_ms: i64,
    side: &'static str,
    venue: Option<&'static str>,
}

fn print_out(p: &Print) -> PrintOut {
    use sontara_core::data::book::Side;
    PrintOut {
        price: p.price,
        size: p.size,
        time_ms: p.time_ms,
        side: match p.side {
            Side::Buy => "buy",
            Side::Sell => "sell",
            Side::Unknown => "unknown",
        },
        venue: p.venue.map(venues::short),
    }
}

/// Starts the thread that sends hub updates to the windows.
pub fn forward(app: AppHandle) {
    let Some(rx) = lock(&app.state::<Shared>().updates).take() else { return };
    std::thread::Builder::new()
        .name("sontara-forward".into())
        .spawn(move || forward_loop(app, rx))
        .expect("could not start the update thread");
}

fn forward_loop(app: AppHandle, rx: Receiver<Update>) {
    let shared = app.state::<Shared>();
    let mut quotes: HashMap<String, QuoteOut> = HashMap::new();
    // The latest book, and while the combined book is open, each exchange's
    // own latest book, merged at each send.
    let mut book: Option<(String, Book, Source)> = None;
    let mut venue_books: HashMap<Source, Book> = HashMap::new();
    let mut following: (Option<String>, BookFrom) = (None, BookFrom::Auto);
    let mut last_flush = Instant::now();
    loop {
        match rx.recv_timeout(FLUSH) {
            Ok(u) => match u {
                Update::Quote { symbol, price, change_pct, source } => {
                    let q = QuoteOut {
                        symbol: symbol.clone(),
                        price,
                        change_pct,
                        source: source.name().into(),
                        live: true,
                    };
                    lock(&shared.quotes).insert(symbol.clone(), q.clone());
                    quotes.insert(symbol, q);
                }
                Update::Book { symbol, book: b, source } => {
                    let now = lock(&shared.book).clone();
                    if now != following {
                        // Switched ticker or exchange: start the book fresh.
                        venue_books.clear();
                        following = now;
                    }
                    if !wanted(&following, &symbol, source) {
                        // A late message from a book no longer on screen.
                    } else if following.1 == BookFrom::All && venues::venue(source).is_some() {
                        venue_books.insert(source, b);
                    } else {
                        book = Some((symbol, b, source));
                    }
                }
                Update::Prints { symbol, prints, source } => {
                    if wanted(&lock(&shared.book), &symbol, source) {
                        let out = PrintsOut {
                            symbol: &symbol,
                            source: source.name(),
                            prints: prints.iter().map(print_out).collect(),
                        };
                        let _ = app.emit("prints", out);
                    }
                }
                Update::Feed(feed, state) => {
                    let name = match feed {
                        Feed::Crypto => "crypto",
                        Feed::Stocks => "stocks",
                    };
                    send_feed(&app, &shared, feed_out(name.into(), state));
                }
                Update::BookFeed(state) => send_feed(&app, &shared, feed_out("book".into(), state)),
                Update::VenueFeed(src, state) => {
                    if !matches!(state, FeedState::Live(_)) {
                        venue_books.remove(&src);
                    }
                    send_feed(&app, &shared, feed_out(src.name().into(), state))
                }
                Update::History { symbol, range, result } => {
                    let payload = match result {
                        Ok(h) => json!({ "ok": chart_out(symbol, range, h) }),
                        Err(e) => json!({ "symbol": symbol, "range": range.label(), "err": e }),
                    };
                    let _ = app.emit("chart", payload);
                }
                Update::VenueTicker { symbol, source, result } => {
                    let payload = match result {
                        Ok(t) => json!({ "symbol": symbol, "venue": source.name(), "ok": t }),
                        Err(e) => json!({ "symbol": symbol, "venue": source.name(), "err": e }),
                    };
                    let _ = app.emit("venue-ticker", payload);
                }
                other => {
                    // News, movers, company numbers, key checks: rare and
                    // already plain data, so they go out as they are.
                    let _ = app.emit("update", to_value(&other));
                }
            },
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if last_flush.elapsed() >= FLUSH {
            last_flush = Instant::now();
            if !quotes.is_empty() {
                let batch: Vec<QuoteOut> = quotes.drain().map(|(_, q)| q).collect();
                let _ = app.emit("quotes", batch);
            }
            if let Some((symbol, b, source)) = book.take() {
                let out =
                    BookOut { symbol: &symbol, source: source.name(), book: &b, bid_from: vec![], ask_from: vec![] };
                let _ = app.emit("book", out);
            }
            if following.1 == BookFrom::All
                && !venue_books.is_empty()
                && let Some(symbol) = following.0.as_deref()
            {
                let merged = venues::merge(venue_books.iter().map(|(s, b)| (*s, b)));
                let names = |bits: &[u16]| -> Vec<Vec<&'static str>> {
                    bits.iter().map(|b| venues::from_bits(*b).map(venues::short).collect()).collect()
                };
                let out = BookOut {
                    symbol,
                    source: "All exchanges",
                    book: &merged.book,
                    bid_from: names(&merged.bid_from),
                    ask_from: names(&merged.ask_from),
                };
                let _ = app.emit("book", out);
            }
        }
    }
}

/// Whether a book or trade update belongs on screen: a late message from an
/// exchange the panel just switched away from is dropped. Stock sources
/// always pass.
fn wanted(following: &(Option<String>, BookFrom), symbol: &str, source: Source) -> bool {
    if following.0.as_deref() != Some(symbol) {
        return false;
    }
    if venues::venue(source).is_none() {
        return true;
    }
    match following.1 {
        BookFrom::One(s) => s == source,
        BookFrom::Auto => matches!(source, Source::Binance | Source::Coinbase),
        BookFrom::All => true,
    }
}

fn send_feed(app: &AppHandle, shared: &Shared, f: FeedOut) {
    lock(&shared.feeds).insert(f.feed.clone(), f.clone());
    let _ = app.emit("feed", f);
}

fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_source_words() {
        assert_eq!(book_from(None), BookFrom::Auto);
        assert_eq!(book_from(Some("all")), BookFrom::All);
        assert_eq!(book_from(Some("kraken")), BookFrom::One(Source::Kraken));
        assert_eq!(book_from(Some("nonsense")), BookFrom::Auto);
    }

    #[test]
    fn only_the_followed_book_gets_through() {
        let auto = (Some("BTC".to_string()), BookFrom::Auto);
        assert!(wanted(&auto, "BTC", Source::Binance));
        assert!(!wanted(&auto, "BTC", Source::Kraken));
        assert!(!wanted(&auto, "ETH", Source::Binance));
        let kraken = (Some("BTC".to_string()), BookFrom::One(Source::Kraken));
        assert!(wanted(&kraken, "BTC", Source::Kraken));
        assert!(!wanted(&kraken, "BTC", Source::Binance));
        let stock = (Some("AAPL".to_string()), BookFrom::Auto);
        assert!(wanted(&stock, "AAPL", Source::Alpaca));
    }

    #[test]
    fn studies_come_with_the_chart() {
        let candles: Vec<Candle> =
            (0..260).map(|i| Candle::flat(1_700_000_000 + i * 86_400, 100.0 + (i as f64 / 9.0).sin() * 10.0)).collect();
        let out = chart_out("AAPL".into(), Range::Year1, history::History { candles, source: Source::Yahoo });
        assert_eq!(out.sma_fast.len(), 260);
        assert!(out.sma_slow[259].is_some());
        assert!(!out.signals.is_empty());
        let json = serde_json::to_value(&out).unwrap();
        assert_eq!(json["range"], "1y");
    }
}
