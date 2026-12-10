//! What the web UI can ask for. Each `#[tauri::command]` is called from
//! JavaScript with `invoke("name", { args })`.
//!
//! Slow work (charts, news, company numbers) is only *requested* here; the
//! answer arrives later as an event, so no call ever waits on the network.

use serde::Serialize;
use sontara_core::data::{Request, crypto, venues};
use sontara_core::portfolio::Holding;
use sontara_core::secrets::{self, KeyName, Origin};
use sontara_core::studies::Study;
use sontara_core::{Range, config::Config};
use tauri::{AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder, Window};
use tauri_plugin_opener::OpenerExt;

use crate::bridge::{FeedOut, QuoteOut, Shared, Wants, feed_symbol, lock};

type Res<T> = Result<T, String>;

fn ticker(s: &str) -> Res<String> {
    let t = s.trim().to_ascii_uppercase();
    let ok = !t.is_empty() && t.len() <= 16 && t.chars().all(|c| c.is_ascii_alphanumeric() || ".-^=".contains(c));
    if ok { Ok(t) } else { Err(format!("\"{s}\" is not a ticker")) }
}

fn save_config(shared: &Shared) -> Res<()> {
    lock(&shared.config).save().map_err(|e| format!("{e:#}"))
}

// ---------------------------------------------------------------------------
// Start-up

#[derive(Serialize)]
pub struct Boot {
    version: &'static str,
    watchlist: Vec<String>,
    studies: Vec<&'static str>,
    chart_style: String,
    sec_contact: String,
    quotes: Vec<QuoteOut>,
    feeds: Vec<FeedOut>,
    /// The ten exchanges the order book can follow, in menu order.
    venues: Vec<VenueInfo>,
    /// Coins Sontara knows by name, for search.
    coins: Vec<(String, &'static str)>,
    /// Settings or portfolio files that could not be read.
    problems: Vec<String>,
    /// Whether any market data key is set (if not, the UI offers setup).
    has_keys: bool,
}

#[derive(Serialize)]
pub struct VenueInfo {
    name: &'static str,
    short: &'static str,
}

/// Everything a window needs to draw its first frame.
#[tauri::command]
pub fn boot(shared: State<'_, Shared>) -> Boot {
    let config = lock(&shared.config).clone();
    let live = lock(&shared.quotes).clone();
    let mut symbols = config.watchlist.clone();
    symbols.extend(lock(&shared.portfolio).symbols());
    let quotes = symbols
        .iter()
        .map(|s| live.get(s.trim_end_matches("-USD")).cloned().unwrap_or_else(|| QuoteOut::sample(s)))
        .chain(live.values().cloned())
        .collect();
    Boot {
        version: env!("CARGO_PKG_VERSION"),
        studies: config.studies.iter().filter_map(|s| Study::parse(s)).map(Study::key).collect(),
        chart_style: config.chart_style.clone(),
        sec_contact: config.sec_contact.clone(),
        watchlist: config.watchlist,
        quotes,
        feeds: lock(&shared.feeds).values().cloned().collect(),
        venues: venues::ALL.into_iter().map(|s| VenueInfo { name: s.name(), short: venues::short(s) }).collect(),
        coins: crypto_names(),
        problems: std::mem::take(&mut *lock(&shared.problems)),
        has_keys: KeyName::ALL.into_iter().any(|k| matches!(secrets::load(k), Ok(Some(_)))),
    }
}

fn crypto_names() -> Vec<(String, &'static str)> {
    sontara_core::names::COINS.into_iter().filter_map(|c| crypto::name(c).map(|n| (c.to_string(), n))).collect()
}

/// What this window shows. The hub follows the union of all windows.
#[tauri::command]
pub fn set_wants(window: Window, shared: State<'_, Shared>, mut wants: Wants) {
    let label = window.label().to_string();
    {
        let mut all = lock(&shared.wants);
        let before = all.get(&label);
        let moved =
            before.is_none_or(|b| b.book != wants.book || b.book_from != wants.book_from || b.compare != wants.compare);
        wants.seq = match (moved, before) {
            (false, Some(b)) => b.seq,
            _ => shared.next_seq(),
        };
        wants.quotes = wants.quotes.iter().filter_map(|s| ticker(s).ok()).map(|s| feed_symbol(&s)).collect();
        all.insert(label, wants);
    }
    shared.apply_wants();
}

/// A window closed: stop following what only it showed.
pub fn window_closed(window: &Window) {
    let shared = window.state::<Shared>();
    lock(&shared.wants).remove(window.label());
    shared.apply_wants();
}

// ---------------------------------------------------------------------------
// Requests answered by events

/// Price history for a chart. Answered by a `chart` event that carries the
/// candles and every study.
#[tauri::command]
pub fn chart(shared: State<'_, Shared>, symbol: String, range: String) -> Res<()> {
    let range = Range::parse(&range).ok_or_else(|| format!("unknown range {range}"))?;
    shared.hub().request(Request::History { symbol: ticker(&symbol)?, range });
    Ok(())
}

#[tauri::command]
pub fn news(shared: State<'_, Shared>, symbol: String) -> Res<()> {
    shared.hub().request(Request::News { symbol: ticker(&symbol)? });
    Ok(())
}

#[tauri::command]
pub fn movers(shared: State<'_, Shared>) {
    shared.hub().request(Request::Movers);
}

#[tauri::command]
pub fn fundamentals(shared: State<'_, Shared>, symbol: String) -> Res<()> {
    let symbol = ticker(&symbol)?;
    if !crypto::is_crypto(&symbol) {
        shared.hub().request(Request::Fundamentals { symbol });
    }
    Ok(())
}

/// Sales, profits, filings and plans: a quick `Financials` update, then a
/// slower `Breakdown`.
#[tauri::command]
pub fn company(shared: State<'_, Shared>, symbol: String) -> Res<()> {
    let contact = lock(&shared.config).sec_contact();
    shared.hub().request(Request::Company { symbol: ticker(&symbol)?, contact });
    Ok(())
}

// ---------------------------------------------------------------------------
// Watchlist and settings (saved to the same config.toml as the terminal app)

#[tauri::command]
pub fn watch_add(shared: State<'_, Shared>, symbol: String) -> Res<Vec<String>> {
    let symbol = ticker(&symbol)?;
    {
        let mut c = lock(&shared.config);
        if !c.watchlist.contains(&symbol) {
            c.watchlist.push(symbol);
        }
    }
    save_config(&shared)?;
    shared.apply_wants();
    Ok(lock(&shared.config).watchlist.clone())
}

#[tauri::command]
pub fn watch_remove(shared: State<'_, Shared>, symbol: String) -> Res<Vec<String>> {
    lock(&shared.config).watchlist.retain(|s| !s.eq_ignore_ascii_case(&symbol));
    save_config(&shared)?;
    shared.apply_wants();
    Ok(lock(&shared.config).watchlist.clone())
}

/// Several tickers onto the watchlist at once (from the command palette:
/// `+ NVDA AMD TSM`). Those already on it are left where they are.
#[tauri::command]
pub fn watch_add_many(shared: State<'_, Shared>, symbols: Vec<String>) -> Res<Vec<String>> {
    let list = symbols.iter().map(|s| ticker(s)).collect::<Res<Vec<String>>>()?;
    {
        let mut c = lock(&shared.config);
        for s in list {
            if !c.watchlist.contains(&s) {
                c.watchlist.push(s);
            }
        }
    }
    save_config(&shared)?;
    shared.apply_wants();
    Ok(lock(&shared.config).watchlist.clone())
}

/// Several tickers off the watchlist at once.
#[tauri::command]
pub fn watch_remove_many(shared: State<'_, Shared>, symbols: Vec<String>) -> Res<Vec<String>> {
    lock(&shared.config).watchlist.retain(|s| !symbols.iter().any(|x| s.eq_ignore_ascii_case(x)));
    save_config(&shared)?;
    shared.apply_wants();
    Ok(lock(&shared.config).watchlist.clone())
}

/// Moves a ticker to a new place in the watchlist (drag and drop).
#[tauri::command]
pub fn watch_move(shared: State<'_, Shared>, symbol: String, to: usize) -> Res<Vec<String>> {
    {
        let mut c = lock(&shared.config);
        if let Some(from) = c.watchlist.iter().position(|s| *s == symbol) {
            let s = c.watchlist.remove(from);
            let to = to.min(c.watchlist.len());
            c.watchlist.insert(to, s);
        }
    }
    save_config(&shared)?;
    Ok(lock(&shared.config).watchlist.clone())
}

#[tauri::command]
pub fn set_studies(shared: State<'_, Shared>, studies: Vec<String>) -> Res<()> {
    let mut config = lock(&shared.config);
    // The terminal's "Graham line off" setting lives in the same list.
    let graham_off = config.studies.iter().any(|k| k == "graham-off");
    config.studies = studies.iter().filter_map(|s| Study::parse(s)).map(|s| s.key().to_string()).collect();
    if graham_off {
        config.studies.push("graham-off".into());
    }
    drop(config);
    save_config(&shared)
}

#[tauri::command]
pub fn set_chart_style(shared: State<'_, Shared>, style: String) -> Res<()> {
    if style != "candles" && style != "line" {
        return Err(format!("unknown chart style {style}"));
    }
    lock(&shared.config).chart_style = style;
    save_config(&shared)
}

#[tauri::command]
pub fn set_sec_contact(shared: State<'_, Shared>, contact: String) -> Res<()> {
    lock(&shared.config).sec_contact = contact.trim().to_string();
    save_config(&shared)
}

// ---------------------------------------------------------------------------
// API keys (kept in the system keyring, never in a file)

#[derive(Serialize)]
pub struct KeyInfo {
    key: KeyName,
    label: &'static str,
    hint: &'static str,
    /// The key with all but its ends hidden, if set.
    masked: Option<String>,
    /// "keyring" or "env" (an environment variable, which wins).
    origin: Option<&'static str>,
    error: Option<String>,
}

#[tauri::command]
pub fn keys() -> Vec<KeyInfo> {
    KeyName::ALL
        .into_iter()
        .map(|key| {
            let (masked, origin, error) = match secrets::load(key) {
                Ok(Some((v, o))) => (
                    Some(secrets::mask(&v)),
                    Some(match o {
                        Origin::Keyring => "keyring",
                        Origin::Env => "env",
                    }),
                    None,
                ),
                Ok(None) => (None, None, None),
                Err(e) => (None, None, Some(e)),
            };
            KeyInfo { key, label: key.label(), hint: key.hint(), masked, origin, error }
        })
        .collect()
}

/// Saves the keys that were typed (blank ones are left as they are), tests
/// them, and reconnects the stock feed. Test results arrive as `KeyCheck`
/// updates.
#[tauri::command]
pub async fn save_keys(
    shared: State<'_, Shared>,
    alpaca_id: String,
    alpaca_secret: String,
    finnhub: String,
) -> Res<()> {
    let typed =
        [(KeyName::AlpacaId, &alpaca_id), (KeyName::AlpacaSecret, &alpaca_secret), (KeyName::Finnhub, &finnhub)];
    for (name, value) in typed {
        if !value.trim().is_empty() {
            secrets::save(name, value)?;
        }
    }
    let value = |k| secrets::load(k).ok().flatten().map(|(v, _)| v);
    let hub = shared.hub();
    if let (Some(key_id), Some(secret)) = (value(KeyName::AlpacaId), value(KeyName::AlpacaSecret)) {
        hub.request(Request::CheckAlpaca { key_id, secret });
    }
    if let Some(key) = value(KeyName::Finnhub) {
        hub.request(Request::CheckFinnhub { key });
    }
    hub.request(Request::ReloadKeys);
    Ok(())
}

// ---------------------------------------------------------------------------
// Portfolio (record-keeping only: Sontara never places trades)

#[derive(Serialize)]
pub struct PortfolioOut {
    holdings: Vec<Holding>,
    realized: f64,
}

fn portfolio_out(shared: &Shared) -> PortfolioOut {
    let p = lock(&shared.portfolio);
    PortfolioOut { holdings: p.holdings.clone(), realized: p.realized }
}

fn save_portfolio(shared: &Shared) -> Res<PortfolioOut> {
    lock(&shared.portfolio).save().map_err(|e| format!("{e:#}"))?;
    shared.apply_wants();
    Ok(portfolio_out(shared))
}

/// The price to book a trade at when none is typed: the live one.
fn price_now(shared: &Shared, symbol: &str) -> Res<f64> {
    lock(&shared.quotes)
        .get(&feed_symbol(symbol))
        .filter(|q| q.live)
        .map(|q| q.price)
        .ok_or_else(|| format!("No live price for {symbol} yet. Type the price you paid."))
}

#[tauri::command]
pub fn portfolio(shared: State<'_, Shared>) -> PortfolioOut {
    portfolio_out(&shared)
}

#[tauri::command]
pub fn hold_add(shared: State<'_, Shared>, symbol: String, shares: f64, price: Option<f64>) -> Res<PortfolioOut> {
    let symbol = ticker(&symbol)?;
    if !(shares.is_finite() && shares > 0.0) {
        return Err("Shares must be more than zero.".into());
    }
    let price = match price {
        Some(p) if p.is_finite() && p > 0.0 => p,
        _ => price_now(&shared, &symbol)?,
    };
    lock(&shared.portfolio).add(&symbol, shares, price);
    save_portfolio(&shared)
}

#[tauri::command]
pub fn hold_sell(
    shared: State<'_, Shared>,
    symbol: String,
    shares: Option<f64>,
    price: Option<f64>,
) -> Res<PortfolioOut> {
    let symbol = ticker(&symbol)?;
    let price = match price {
        Some(p) if p.is_finite() && p > 0.0 => p,
        _ => price_now(&shared, &symbol)?,
    };
    lock(&shared.portfolio).sell(&symbol, shares, price)?;
    save_portfolio(&shared)
}

#[tauri::command]
pub fn hold_remove(shared: State<'_, Shared>, symbol: String) -> Res<PortfolioOut> {
    lock(&shared.portfolio).remove(&symbol);
    save_portfolio(&shared)
}

// ---------------------------------------------------------------------------
// Windows and links

/// Opens a panel in a window of its own (any panel, any ticker). Async, as
/// creating a window from a plain command can stall on Windows.
#[tauri::command]
pub async fn open_window(
    app: AppHandle,
    panel: String,
    symbol: Option<String>,
    x: Option<f64>,
    y: Option<f64>,
) -> Res<()> {
    const PANELS: [&str; 15] = [
        "chart",
        "book",
        "trades",
        "news",
        "stats",
        "company",
        "movers",
        "watchlist",
        "portfolio",
        "dashboard",
        "oil",
        "macro",
        "congress",
        "supply",
        "chat",
    ];
    if !PANELS.contains(&panel.as_str()) {
        return Err(format!("unknown panel {panel}"));
    }
    let symbol = symbol.map(|s| ticker(&s)).transpose()?;
    let n = app.webview_windows().len();
    let label = format!("panel-{panel}-{n}-{}", chrono::Utc::now().timestamp_millis());
    let mut url = format!("index.html?panel={panel}");
    if let Some(s) = &symbol {
        url.push_str(&format!("&symbol={s}"));
    }
    let title = match &symbol {
        Some(s) => format!("{s} · {panel} · Sontara"),
        None => format!("{panel} · Sontara"),
    };
    let mut b = WebviewWindowBuilder::new(&app, label, WebviewUrl::App(url.into()))
        .title(title)
        .inner_size(
            if matches!(panel.as_str(), "dashboard" | "oil" | "macro" | "congress" | "supply") {
                1280.0
            } else if panel == "chat" {
                900.0
            } else {
                760.0
            },
            if matches!(panel.as_str(), "dashboard" | "oil" | "macro" | "congress" | "supply") {
                800.0
            } else if panel == "chat" {
                760.0
            } else {
                540.0
            },
        )
        .min_inner_size(320.0, 240.0)
        // Sontara draws its own title bar.
        .decorations(false)
        // Lets the page's own drag and drop (tabs, watchlist rows) work on
        // Windows, where the file-drop handler would otherwise take it.
        .disable_drag_drop_handler()
        .background_color(tauri::window::Color(4, 4, 7, 255));
    // A tab torn off the tab strip opens where it was dropped.
    if let (Some(x), Some(y)) = (x, y)
        && x.is_finite()
        && y.is_finite()
    {
        b = b.position((x - 120.0).max(0.0), (y - 20.0).max(0.0));
    }
    b.build().map_err(|e| e.to_string())?;
    Ok(())
}

/// Opens a news story or filing in the system browser. Only web links.
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> Res<()> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("Only web links can be opened.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Search

#[derive(Serialize)]
pub struct Hit {
    symbol: String,
    name: String,
    kind: &'static str,
}

/// Tickers matching what was typed: the watchlist and the portfolio, then
/// well-known companies and coins by ticker or name ("apple" finds AAPL),
/// then the typed text itself as a ticker.
#[tauri::command]
pub fn search(shared: State<'_, Shared>, query: String) -> Vec<Hit> {
    let q = query.trim().to_ascii_uppercase();
    let mut hits: Vec<Hit> = Vec::new();
    let mut push = |symbol: String, name: String, kind| {
        if !hits.iter().any(|h| h.symbol == symbol) {
            hits.push(Hit { symbol, name, kind });
        }
    };
    let name = |s: &str| sontara_core::names::name(s).unwrap_or("").to_string();
    let config: Config = lock(&shared.config).clone();
    let lower = q.to_ascii_lowercase();
    for s in config.watchlist.iter().chain(lock(&shared.portfolio).symbols().iter()) {
        let n = name(s);
        if s.contains(&q) || (lower.len() >= 2 && n.to_ascii_lowercase().contains(&lower)) {
            push(s.clone(), n, "watchlist");
        }
    }
    for (t, n) in sontara_core::names::search(&q, 8) {
        push(t.to_string(), n.to_string(), if crypto::is_crypto(t) { "crypto" } else { "stock" });
    }
    if let Ok(t) = ticker(&q) {
        let kind = if crypto::is_crypto(&t) { "crypto" } else { "ticker" };
        let n = name(&t);
        push(t, n, kind);
    }
    hits.truncate(14);
    hits
}

// ---------------------------------------------------------------------------
// Logos

/// A ticker's logo as a `data:` address, or None if no source has one.
/// Downloaded once, then read from the disk cache.
#[tauri::command]
pub async fn logo(shared: State<'_, Shared>, symbol: String) -> Res<Option<String>> {
    let symbol = ticker(&symbol)?;
    Ok(shared.logos.get(&shared.client, &symbol).await)
}

/// Fuel stocks, strategic reserves and hub stocks (EuroOilWatch,
/// UKOilWatch, World Oil Monitor), read at most once an hour. A failed
/// refresh keeps the last good figures.
#[tauri::command]
pub async fn oil(shared: State<'_, Shared>) -> Res<sontara_core::oil::Report> {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(3600);
    let cached = lock(&shared.oil).clone();
    if let Some((at, r)) = &cached
        && at.elapsed() < FRESH
    {
        return Ok(r.clone());
    }
    match sontara_core::oil::fetch(&shared.client).await {
        Ok(r) => {
            *lock(&shared.oil) = Some((std::time::Instant::now(), r.clone()));
            Ok(r)
        }
        Err(e) => cached.map(|(_, r)| r).ok_or(e),
    }
}

/// Growth, prices, jobs and more (World Bank, Eurostat, Armstat), read at
/// most once an hour. A failed refresh keeps the last good figures.
#[tauri::command]
pub async fn economy(shared: State<'_, Shared>) -> Res<sontara_core::econ::Report> {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(3600);
    let cached = lock(&shared.economy).clone();
    if let Some((at, r)) = &cached
        && at.elapsed() < FRESH
    {
        return Ok(r.clone());
    }
    match sontara_core::econ::fetch(&shared.client).await {
        Ok(r) => {
            *lock(&shared.economy) = Some((std::time::Instant::now(), r.clone()));
            Ok(r)
        }
        Err(e) => cached.map(|(_, r)| r).ok_or(e),
    }
}

/// Stock trades by members of Congress (Capitol Trades, or the Congress
/// Trading Monitor when it is down), read at most every ten minutes. A
/// failed refresh keeps the last good list.
#[tauri::command]
pub async fn congress(shared: State<'_, Shared>) -> Res<sontara_core::congress::Report> {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(600);
    let cached = lock(&shared.congress).clone();
    if let Some((at, r)) = &cached
        && at.elapsed() < FRESH
    {
        return Ok(r.clone());
    }
    match sontara_core::congress::fetch(&shared.client).await {
        Ok(r) => {
            *lock(&shared.congress) = Some((std::time::Instant::now(), r.clone()));
            Ok(r)
        }
        Err(e) => cached.map(|(_, r)| r).ok_or(e),
    }
}

/// A company's supply chain: the curated map, plus its latest annual
/// report (SEC EDGAR) and Finnhub's lists when they answer. Those two are
/// read at most once an hour (a failure is tried again after ten minutes)
/// and are asked for at the same time. `name` names a company the curated
/// map doesn't know, from its profile.
#[tauri::command]
pub async fn supply(
    shared: State<'_, Shared>,
    symbol: String,
    name: Option<String>,
) -> Res<sontara_core::supply::Chain> {
    use sontara_core::supply::{Chain, Graph};
    use std::time::{Duration, Instant};
    const FRESH: Duration = Duration::from_secs(3600);
    const RETRY: Duration = Duration::from_secs(600);
    let graph = Graph::curated();
    let query = symbol.trim();
    if query.is_empty() {
        return Err("Which company? Type a ticker or a name.".into());
    }
    let root = match graph.find(query) {
        Some(c) => c.id.clone(),
        None => ticker(query)?,
    };
    if crypto::is_crypto(&root) {
        return Err(format!("{root} is a coin, so it has no suppliers to map."));
    }
    // Private companies and foreign-only listings have no SEC filings.
    let quote = match graph.company(&root) {
        Some(c) => c.quote.clone(),
        None => Some(root.clone()),
    };
    let fresh = |at: &Instant, ok: bool| at.elapsed() < if ok { FRESH } else { RETRY };
    let (mut filing, mut peers) = (None, None);
    if let Some(q) = &quote {
        filing = lock(&shared.filings).get(q).filter(|(at, r)| fresh(at, r.is_ok())).map(|(_, r)| r.clone());
        peers = lock(&shared.peers).get(q).filter(|(at, r)| fresh(at, r.is_ok())).map(|(_, r)| r.clone());
        let ask_filing = filing.is_none().then(|| {
            let (client, q, contact) = (shared.client.clone(), q.clone(), lock(&shared.config).sec_contact());
            tauri::async_runtime::spawn(async move { sontara_core::data::edgar::fetch(&client, &q, &contact).await })
        });
        let ask_peers = peers.is_none().then(|| {
            let (client, q) = (shared.client.clone(), q.clone());
            tauri::async_runtime::spawn(async move {
                let key = tauri::async_runtime::spawn_blocking(sontara_core::data::stocks::load_keys)
                    .await
                    .map(|k| k.finnhub)
                    .unwrap_or_default();
                sontara_core::data::supply::fetch(&client, &q, key).await
            })
        });
        if let Some(h) = ask_filing {
            let r = h.await.unwrap_or_else(|e| Err(format!("The filing reader stopped: {e}")));
            lock(&shared.filings).insert(q.clone(), (Instant::now(), r.clone()));
            filing = Some(r);
        }
        if let Some(h) = ask_peers {
            let r = h.await.unwrap_or_else(|e| Err(format!("The Finnhub request stopped: {e}")));
            lock(&shared.peers).insert(q.clone(), (Instant::now(), r.clone()));
            peers = Some(r);
        }
    }
    Ok(Chain::build(graph, &root, name.as_deref().unwrap_or(""), filing.as_ref(), peers.as_ref()))
}

/// The country outlines the oil map is drawn from (see tools/worldmap.py).
#[tauri::command]
pub fn world_map() -> &'static str {
    sontara_core::oil::map::SOURCE
}

// ---------------------------------------------------------------------------
// The Kimi chat: tabs of conversation, an agent with tools, and its settings

/// What the agent is told about the screen: the ticker, the watchlist with
/// live prices, the holdings.
fn chat_context(shared: &Shared, symbol: &str, range: &str, graham: Option<f64>) -> sontara_core::chat::Context {
    use sontara_core::chat::{Context, Holding, Quote};
    let quotes = lock(&shared.quotes);
    let price = |s: &str| quotes.get(&feed_symbol(s)).map(|q| q.price);
    let config = lock(&shared.config);
    let watchlist = config
        .watchlist
        .iter()
        .map(|s| {
            let q = quotes.get(&feed_symbol(s));
            Quote { symbol: s.clone(), price: q.map(|q| q.price), change_pct: q.map(|q| q.change_pct) }
        })
        .collect();
    let holdings = lock(&shared.portfolio)
        .holdings
        .iter()
        .map(|h| Holding { symbol: h.symbol.clone(), shares: h.shares, avg_cost: h.avg_cost, price: price(&h.symbol) })
        .collect();
    Context {
        symbol: symbol.to_string(),
        range: range.to_string(),
        watchlist,
        holdings,
        graham,
        studies: config.studies.clone(),
        contact: config.sec_contact(),
    }
}

async fn tavily_key() -> Option<String> {
    tauri::async_runtime::spawn_blocking(|| secrets::load(KeyName::Tavily).ok().flatten().map(|(k, _)| k))
        .await
        .unwrap_or(None)
}

/// Says something in chat `id`. The answer arrives as `Chat` updates: text
/// as it is written, tools as they run, widgets as they are ready.
/// `graham` is the value per share the web UI already worked out, if any.
#[tauri::command]
pub async fn chat_send(
    shared: State<'_, Shared>,
    id: u64,
    text: String,
    symbol: String,
    range: String,
    graham: Option<f64>,
) -> Res<()> {
    if text.trim().is_empty() {
        return Err("Nothing to send.".into());
    }
    let symbol = if symbol.trim().is_empty() { String::new() } else { ticker(&symbol)? };
    let tavily = tavily_key().await;
    let settings = lock(&shared.config).analyst(tavily);
    let context = chat_context(&shared, &symbol, &range, graham);
    shared.hub().request(Request::Chat { id, text, settings, context: Box::new(context) });
    Ok(())
}

/// Stops the answer being written in chat `id`.
#[tauri::command]
pub fn chat_stop(shared: State<'_, Shared>, id: u64) {
    shared.hub().request(Request::ChatStop { id });
}

/// Forgets chat `id`'s conversation (a new chat, or a closed tab).
#[tauri::command]
pub fn chat_reset(shared: State<'_, Shared>, id: u64) {
    shared.hub().request(Request::ChatReset { id });
}

#[derive(Serialize)]
pub struct AiSettings {
    url: String,
    model: String,
    effort: String,
    bars: usize,
    /// The Tavily key with all but its ends hidden, if set.
    tavily: Option<String>,
    /// True when an environment variable sets the Tavily key (it wins).
    tavily_env: bool,
    default_url: &'static str,
    default_model: &'static str,
    default_effort: &'static str,
}

/// The chat's settings, for the settings window.
#[tauri::command]
pub fn ai_settings(shared: State<'_, Shared>) -> AiSettings {
    let c = lock(&shared.config);
    let key = secrets::load(KeyName::Tavily).ok().flatten();
    AiSettings {
        url: c.ai_url.clone(),
        model: c.ai_model.clone(),
        effort: c.ai_effort.clone(),
        bars: c.ai_bars,
        tavily: key.as_ref().map(|(k, _)| secrets::mask(k)),
        tavily_env: matches!(key, Some((_, Origin::Env))),
        default_url: sontara_core::analyst::DEFAULT_URL,
        default_model: sontara_core::analyst::DEFAULT_MODEL,
        default_effort: sontara_core::analyst::DEFAULT_EFFORT,
    }
}

fn check_ai(url: &str, effort: &str) -> Res<String> {
    let url = url.trim().trim_end_matches('/').to_string();
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return Err("The gateway address must start with https:// (or http://).".into());
    }
    if !["none", "low", "medium", "high", "max"].contains(&effort) {
        return Err(format!("\"{effort}\" is not an effort. Use none, low, high or max."));
    }
    Ok(url)
}

/// Saves the chat's settings. A blank `tavily` leaves the saved key alone.
#[tauri::command]
pub fn save_ai_settings(
    shared: State<'_, Shared>,
    url: String,
    model: String,
    effort: String,
    bars: usize,
    tavily: String,
) -> Res<()> {
    let url = check_ai(&url, &effort)?;
    if model.trim().is_empty() {
        return Err("Pick or type a model name.".into());
    }
    if !tavily.trim().is_empty() {
        secrets::save(KeyName::Tavily, &tavily)?;
    }
    {
        let mut c = lock(&shared.config);
        c.ai_url = url;
        c.ai_model = model.trim().to_string();
        c.ai_effort = effort;
        c.ai_bars = bars.clamp(3, sontara_core::analyst::MAX_BARS);
    }
    save_config(&shared)
}

/// The models the gateway offers, for the model picker.
#[tauri::command]
pub async fn ai_models(url: String) -> Res<Vec<String>> {
    let url = check_ai(&url, "low")?;
    sontara_core::chat::models(&sontara_core::chat::client(), &url).await
}

/// Tries the gateway with the settings as typed (not yet saved).
#[tauri::command]
pub async fn ai_test(url: String, model: String, effort: String) -> Res<String> {
    let url = check_ai(&url, &effort)?;
    let settings =
        sontara_core::analyst::Settings { url, model: model.trim().to_string(), effort, bars: 10, tavily: None };
    sontara_core::chat::ping(&sontara_core::chat::client(), &settings).await
}

/// Saves the Tavily key that lets the chat search the web ("" to keep the old one).
#[tauri::command]
pub fn save_tavily_key(key: String) -> Res<()> {
    if key.trim().is_empty() {
        return Ok(());
    }
    secrets::save(KeyName::Tavily, &key)
}

/// The AAA corporate bond yield (FRED), read at most once an hour.
#[tauri::command]
pub async fn bond_yield(shared: State<'_, Shared>) -> Res<sontara_core::data::bonds::BondYield> {
    const FRESH: std::time::Duration = std::time::Duration::from_secs(3600);
    if let Some((at, y)) = lock(&shared.bond).clone()
        && at.elapsed() < FRESH
    {
        return Ok(y);
    }
    let y = sontara_core::data::bonds::aaa(&shared.client).await?;
    *lock(&shared.bond) = Some((std::time::Instant::now(), y.clone()));
    Ok(y)
}
