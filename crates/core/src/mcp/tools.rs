//! The tools Sontara offers to an AI assistant over MCP.
//!
//! Every tool only reads: prices, charts, news, company numbers, macro and
//! oil figures, Congress trades, the saved watchlist and portfolio. Nothing
//! here places an order, writes a file or changes a setting.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::Range;
use crate::analyst;
use crate::config::Config;
use crate::congress;
use crate::data::history::{self, Candle};
use crate::data::stocks::{self, Keys};
use crate::data::{bonds, crypto, financials, fundamentals, fx, keycheck, movers, news, yahoo};
use crate::portfolio::{self, Portfolio};
use crate::valuation::{GRAHAM_YIELD, clamp_growth, graham};
use crate::{econ, oil};

/// Macro, oil and Congress reports are slow to build and change slowly: kept an hour.
const FRESH: Duration = Duration::from_secs(3600);
static ECON: Mutex<Option<(Instant, econ::Report)>> = Mutex::new(None);
static OIL: Mutex<Option<(Instant, oil::Report)>> = Mutex::new(None);
static CONGRESS: Mutex<Option<(Instant, congress::Report)>> = Mutex::new(None);

mod analysis;
mod chain;
mod lookup;
mod politics;

/// What a tool answers: the text an assistant reads, and the same facts as
/// structured data for clients that can use it (`structuredContent`).
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub text: String,
    pub data: Option<Value>,
}

impl Answer {
    pub fn new(text: impl Into<String>, data: Value) -> Self {
        Self { text: text.into(), data: Some(data) }
    }
}

impl From<String> for Answer {
    fn from(text: String) -> Self {
        Self { text, data: None }
    }
}

/// How many symbols one `get_quote` call may ask for.
const MAX_SYMBOLS: usize = 20;

/// The names of every tool, in the order they are listed.
pub const NAMES: &[&str] = &[
    "get_quote",
    "get_chart_data",
    "analyze_chart",
    "get_news",
    "get_company",
    "get_graham_value",
    "get_macro",
    "get_oil",
    "get_movers",
    "get_congress_trades",
    "get_portfolio",
    "search_symbol",
    "get_supply_chain",
    "get_member_profile",
    "get_trump_trades",
    "get_whales",
    "get_big_transfers",
    "get_btc_richlist",
    "get_crypto_treasuries",
    "investigate_btc_address",
    "compare_macro",
];

fn tool(name: &str, title: &str, about: &str, props: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "title": title,
        "description": about,
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        },
        "annotations": {
            "title": title,
            "readOnlyHint": true,
            "destructiveHint": false,
            "idempotentHint": true,
            "openWorldHint": true
        }
    })
}

/// The tool list for `tools/list`.
pub fn definitions() -> Vec<Value> {
    let symbol = json!({"type": "string", "description": "Ticker, e.g. AAPL, NVDA, BTC, ETH; a currency pair such as EURUSD or USDJPY; or a metal: XAU (gold), XAG (silver), XPT (platinum), XPD (palladium), HG=F (copper).", "minLength": 1, "maxLength": 16});
    let range = json!({"type": "string", "enum": ["1d", "5d", "1m", "6m", "1y", "5y"], "default": "6m",
        "description": "How far back: 1 day, 5 days, 1 month, 6 months, 1 year or 5 years."});
    let mut list = vec![
        tool(
            "get_quote",
            "Live quotes",
            "Latest price, previous close and change today for up to 20 tickers (stocks, ETFs, crypto, currency pairs such as EURUSD, and metals such as XAU for gold or XAG for silver) at once. Metals are front-month futures prices.",
            json!({"symbols": {"type": "array", "items": {"type": "string"}, "minItems": 1, "maxItems": MAX_SYMBOLS,
                "description": "Tickers, e.g. [\"AAPL\", \"BTC\", \"EURUSD\", \"XAU\"]."}}),
            &["symbols"],
        ),
        tool(
            "get_chart_data",
            "Price candles",
            "Price candles for one ticker over a range: the change, high and low, the chart's EMA 20/50/200 and RSI 14 (plus VWAP for intraday ranges) at the last bar, and up to 40 latest bars (time, open, high, low, close, volume).",
            json!({"symbol": symbol, "range": range}),
            &["symbol"],
        ),
        tool(
            "analyze_chart",
            "Chart analysis",
            "A technical read of one ticker's daily chart: moves over 5 days to a year, the 52-week range, Graham's value (stocks), \
EMA 20/50/200 and RSI 14 (and which way RSI is turning), the readings of every chart theory (Darvas boxes and their projections, moving averages, Bollinger, Ichimoku, Fibonacci, Dow, Weinstein, support and resistance) and the last 40 daily candles. \
It states what the chart shows and does not predict. Start here for any analysis.",
            json!({"symbol": symbol}),
            &["symbol"],
        ),
        tool(
            "get_news",
            "Headlines",
            "Up to 15 recent headlines for a ticker, newest first, with publisher and link.",
            json!({"symbol": symbol}),
            &["symbol"],
        ),
        tool(
            "get_company",
            "Company numbers",
            "A company's profile and numbers: market cap, P/E, dividend yield, beta, 52-week range, EPS and growth, quarterly sales and profit with growth, cash, debt, buybacks, analyst ratings and the next report date. Stocks only.",
            json!({"symbol": symbol}),
            &["symbol"],
        ),
        tool(
            "get_graham_value",
            "Graham value",
            "Benjamin Graham's value per share for a stock, EPS x (8.5 + 2 x growth) x 4.4 / AAA bond yield, with every input shown and how far the price is from it (a margin of safety when the price is below). Stocks only.",
            json!({"symbol": symbol}),
            &["symbol"],
        ),
        tool(
            "get_macro",
            "Macro figures",
            "Macroeconomic figures from the World Bank, Eurostat and Armstat: growth, inflation, unemployment, income, debt, current account. With `country` (a name or a two-letter code) it gives that country; without, the euro area, Armenia and rankings.",
            json!({"country": {"type": "string", "description": "Country name or two-letter code, e.g. \"Germany\" or \"DE\"."}}),
            &[],
        ),
        tool(
            "get_oil",
            "Oil and fuel",
            "Oil and fuel: days of fuel cover by European country, strategic reserves, US stocks, and the Amsterdam-Rotterdam-Antwerp hub.",
            json!({}),
            &[],
        ),
        tool("get_movers", "Market movers", "Today's top US stock gainers and losers.", json!({}), &[]),
        tool(
            "get_congress_trades",
            "Congress trades",
            "Stock trades reported by members of the US Congress, newest first (the latest page of filings). Filter by ticker, member name, buy or sell, and how many days back. For one member's profile use get_member_profile; for the President use get_trump_trades.",
            json!({
                "ticker": {"type": "string", "description": "Only this stock, e.g. NVDA."},
                "member": {"type": "string", "description": "Part of a member's name, e.g. \"Pelosi\"."},
                "kind": {"type": "string", "enum": ["buy", "sell", "exchange"]},
                "days": {"type": "integer", "minimum": 1, "maximum": 365, "default": 30, "description": "Trades made in the last N days."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 25}
            }),
            &[],
        ),
        tool(
            "get_portfolio",
            "Watchlist and portfolio",
            "The watchlist and the holdings saved in Sontara, with live prices, cost, value, profit and today's change.",
            json!({}),
            &[],
        ),
    ];
    list.extend(lookup::definitions());
    list.extend(politics::definitions());
    list.extend(chain::definitions());
    list.extend(analysis::definitions());
    list
}

/// Each tool's name and a one-line description, for apps that list what the
/// server can do (the desktop Settings page).
pub fn summaries() -> Vec<(String, String)> {
    definitions()
        .iter()
        .map(|d| {
            let about = d["description"].as_str().unwrap_or_default();
            let first = about.split_once(". ").map_or(about, |(a, _)| a).trim_end_matches('.');
            (d["name"].as_str().unwrap_or_default().to_string(), first.to_string())
        })
        .collect()
}

/// Whether `s` can be a ticker: letters, digits and `.-^=`, at most 16.
fn valid_symbol(s: &str) -> bool {
    !s.is_empty() && s.len() <= 16 && s.chars().all(|c| c.is_ascii_alphanumeric() || ".-^=".contains(c))
}

fn symbol_of(a: &Value) -> Result<String, String> {
    let t = a["symbol"].as_str().ok_or("`symbol` is required, e.g. \"AAPL\"")?.trim().to_ascii_uppercase();
    // "EUR/USD" and "XAUUSD" name a currency pair or a metal; Yahoo's own symbol is what is asked for.
    let t = fx::resolve(&t).unwrap_or(t);
    if valid_symbol(&t) { Ok(t) } else { Err(format!("`{t}` is not a ticker")) }
}

fn symbols_of(a: &Value) -> Result<Vec<String>, String> {
    let raw: Vec<String> = match &a["symbols"] {
        Value::Array(l) => l.iter().filter_map(|v| v.as_str().map(str::to_string)).collect(),
        Value::String(s) => s.split(',').map(str::to_string).collect(),
        _ => return Err("`symbols` is required: a list of tickers, e.g. [\"AAPL\", \"BTC\"]".into()),
    };
    let mut out: Vec<String> = Vec::new();
    for s in raw.iter().map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty()) {
        let s = fx::resolve(&s).unwrap_or(s);
        if !valid_symbol(&s) {
            return Err(format!("`{s}` is not a ticker"));
        }
        if !out.contains(&s) {
            out.push(s);
        }
    }
    match out.len() {
        0 => Err("`symbols` is empty".into()),
        n if n > MAX_SYMBOLS => Err(format!("at most {MAX_SYMBOLS} symbols at a time, got {n}")),
        _ => Ok(out),
    }
}

fn range_of(a: &Value) -> Result<Range, String> {
    match a["range"].as_str() {
        None => Ok(Range::Month6),
        Some(r) => {
            Range::parse(r.trim()).ok_or_else(|| format!("`range` must be one of 1d, 5d, 1m, 6m, 1y, 5y, not `{r}`"))
        }
    }
}

/// An optional whole number argument, kept between `lo` and `hi`.
fn int_of(a: &Value, key: &str, default: i64, lo: i64, hi: i64) -> Result<i64, String> {
    match &a[key] {
        Value::Null => Ok(default),
        v => v.as_i64().map(|n| n.clamp(lo, hi)).ok_or_else(|| format!("`{key}` must be a whole number")),
    }
}

/// The TLS provider the HTTP client needs. Installing it twice is harmless.
fn install_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// What Yahoo calls `symbol`: a coin is BTC-USD there, while plain BTC is an unrelated fund.
fn quote_symbol(symbol: &str) -> String {
    if crypto::is_crypto(symbol) { format!("{}-USD", symbol.trim_end_matches("-USD")) } else { symbol.to_string() }
}

/// Graham's value and what it was worked out from.
struct GrahamInputs {
    eps: f64,
    growth: Option<f64>,
    used_growth: f64,
    yield_pct: f64,
    yield_date: Option<String>,
    value: Option<f64>,
}

/// What a call needs: one HTTP client, the saved keys and the SEC contact.
pub struct Env {
    client: reqwest::Client,
    keys: Keys,
    contact: String,
}

impl Env {
    /// An Env with no keys and no network use of its own, for tests.
    #[cfg(test)]
    pub(crate) fn offline() -> Self {
        install_tls();
        Self { client: keycheck::client(), keys: Keys::default(), contact: String::new() }
    }

    pub async fn new() -> Self {
        install_tls();
        let keys = tokio::task::spawn_blocking(stocks::load_keys).await.unwrap_or_default();
        let contact = Config::load().unwrap_or_default().sec_contact();
        Self { client: keycheck::client(), keys, contact }
    }

    /// Runs tool `name`. The text is what the assistant reads; an error is
    /// a sentence the assistant can act on.
    pub async fn run(&self, name: &str, a: &Value) -> Result<Answer, String> {
        match name {
            "get_quote" => self.quote(a).await,
            "get_chart_data" => self.chart_data(a).await,
            "analyze_chart" => self.analyze(a).await,
            "get_news" => self.news(a).await.map(Answer::from),
            "get_company" => self.company(a).await.map(Answer::from),
            "get_graham_value" => self.graham_value(a).await.map(Answer::from),
            "get_macro" => self.macro_data(a).await.map(Answer::from),
            "get_oil" => self.oil().await.map(Answer::from),
            "get_movers" => self.movers().await.map(Answer::from),
            "get_congress_trades" => self.congress(a).await.map(Answer::from),
            "get_portfolio" => self.portfolio().await.map(Answer::from),
            "search_symbol" => self.search_symbol(a).await,
            "get_supply_chain" => self.supply_chain(a).await,
            "get_member_profile" => self.member_profile(a).await,
            "get_trump_trades" => self.trump_trades(a).await,
            "get_whales" => self.whales(a).await,
            "get_big_transfers" => self.big_transfers(a).await,
            "get_btc_richlist" => self.richlist(a).await,
            "get_crypto_treasuries" => self.treasuries(a).await,
            "investigate_btc_address" => self.investigate(a).await,
            "compare_macro" => self.compare_macro(a).await,
            other => Err(format!("there is no tool called {other}")),
        }
    }

    /// (price, previous close) for a stock or a coin.
    async fn price_of(&self, symbol: &str) -> Result<Option<(f64, f64)>, String> {
        yahoo::quote(&self.client, &quote_symbol(symbol)).await
    }

    async fn history(&self, symbol: &str, range: Range) -> Result<Vec<Candle>, String> {
        let h = history::fetch(&self.client, symbol, range, self.keys.alpaca.clone()).await?;
        if h.candles.is_empty() { Err(format!("no price data for {symbol}")) } else { Ok(h.candles) }
    }

    /// A year of daily candles.
    async fn daily(&self, symbol: &str) -> Result<Vec<Candle>, String> {
        self.history(symbol, Range::Year1).await
    }

    // ------------------------------------------------------------- tools

    async fn quote(&self, a: &Value) -> Result<Answer, String> {
        let list = symbols_of(a)?;
        let answers = futures_util::future::join_all(list.iter().map(|s| self.price_of(s))).await;
        let mut t = String::from("Symbol: price (change today), previous close\n");
        let mut found = 0;
        let mut rows: Vec<Value> = Vec::new();
        for (s, r) in list.iter().zip(answers) {
            match r {
                Ok(Some((price, prev))) => {
                    found += 1;
                    let change_pct = (prev > 0.0).then(|| (price / prev - 1.0) * 100.0);
                    let change = change_pct.map_or_else(|| "n/a".to_string(), pct);
                    t.push_str(&format!(
                        "{s}: {} ({change}), previous close {}\n",
                        analyst::fmt(price),
                        analyst::fmt(prev)
                    ));
                    rows.push(json!({"symbol": s, "price": price, "previous_close": prev, "change_pct": change_pct}));
                }
                Ok(None) => {
                    t.push_str(&format!("{s}: not found\n"));
                    rows.push(json!({"symbol": s, "error": "not found"}));
                }
                Err(e) => {
                    t.push_str(&format!("{s}: unavailable ({e})\n"));
                    rows.push(json!({"symbol": s, "error": e}));
                }
            }
        }
        if found == 0 { Err(format!("no quotes came back:\n{t}")) } else { Ok(Answer::new(t, json!({"quotes": rows}))) }
    }

    async fn news(&self, a: &Value) -> Result<String, String> {
        let sym = symbol_of(a)?;
        let n = news::fetch(&self.client, &sym, &self.keys).await?;
        if n.items.is_empty() {
            return Ok(format!("No headlines found for {sym}."));
        }
        let mut t = format!("Headlines for {sym}, newest first:\n");
        for h in n.items.iter().take(15) {
            t.push_str(&format!("- {} · {} · {} <{}>\n", when(h.time, false), h.publisher, h.title, h.url));
        }
        Ok(t)
    }

    /// Graham's value and everything it was worked out from. The inputs are
    /// the same the apps use: earnings from Finnhub or the SEC filings,
    /// growth over five years (0-15%), today's AAA bond yield.
    async fn graham_inputs(&self, sym: &str) -> Result<GrahamInputs, String> {
        if crypto::is_crypto(sym) {
            return Err(format!("{sym} is a coin: Graham's value is for stocks only"));
        }
        if fx::is_fx(sym) {
            return Err(format!("{sym} is {}: Graham's value is for stocks only", fx::describe(sym)));
        }
        let (fund, fin, bond) = tokio::join!(
            fundamentals::fetch(&self.client, sym, self.keys.finnhub.clone()),
            financials::fetch(&self.client, sym, &self.contact, self.keys.finnhub.clone()),
            // The bond yield is a nicety: a slow answer is not worth a long wait.
            async {
                tokio::time::timeout(Duration::from_secs(6), bonds::aaa(&self.client))
                    .await
                    .map_err(|_| "timed out".to_string())?
            }
        );
        let (f, fin) = (fund.ok(), fin.ok());
        let eps = f
            .as_ref()
            .and_then(|f| f.eps_ttm)
            .or_else(|| {
                let q = &fin.as_ref()?.quarters;
                let last4 = q.get(q.len().checked_sub(4)?..)?;
                last4.iter().map(|p| p.eps).sum::<Option<f64>>()
            })
            .ok_or_else(|| format!("no earnings per share found for {sym}"))?;
        let growth = f.as_ref().and_then(|f| f.eps_growth_5y).or_else(|| {
            let ys: Vec<f64> = fin.as_ref()?.years.iter().filter_map(|y| y.eps).collect();
            let (first, last) = (*ys.first()?, *ys.last()?);
            (ys.len() >= 3 && first > 0.0 && last > 0.0)
                .then(|| ((last / first).powf(1.0 / (ys.len() - 1) as f64) - 1.0) * 100.0)
        });
        let (yield_pct, yield_date) = match bond {
            Ok(b) => (b.percent, Some(b.date)),
            Err(_) => (GRAHAM_YIELD, None),
        };
        let used_growth = growth.map(clamp_growth).unwrap_or(5.0);
        Ok(GrahamInputs { eps, growth, used_growth, yield_pct, yield_date, value: graham(eps, used_growth, yield_pct) })
    }

    async fn graham_value(&self, a: &Value) -> Result<String, String> {
        let sym = symbol_of(a)?;
        let g = self.graham_inputs(&sym).await?;
        let price = self.price_of(&sym).await.ok().flatten().map(|(p, _)| p);
        let Some(value) = g.value else {
            return Err(format!(
                "{sym} has no positive earnings per share ({}): Graham's value does not apply",
                analyst::fmt(g.eps)
            ));
        };
        let mut t = format!("Graham value for {sym}: {} per share.\n", analyst::fmt(value));
        t.push_str(&format!("Earnings per share (12 months): {}\n", analyst::fmt(g.eps)));
        match g.growth {
            Some(v) => t.push_str(&format!(
                "Earnings growth over 5 years: {v:.1}% a year, used as {:.1}% (Graham accepts 0 to 15)\n",
                g.used_growth
            )),
            None => t.push_str("Earnings growth: not available, 5.0% assumed\n"),
        }
        match &g.yield_date {
            Some(d) => t.push_str(&format!("AAA corporate bond yield: {:.2}% ({d})\n", g.yield_pct)),
            None => t.push_str(&format!(
                "AAA corporate bond yield: today's could not be read, Graham's 1962 {GRAHAM_YIELD}% used\n"
            )),
        }
        match price {
            Some(p) => t.push_str(&format!(
                "Price now: {} ({} the value: {})\n",
                analyst::fmt(p),
                if p <= value { "below" } else { "above" },
                pct((p / value - 1.0) * 100.0)
            )),
            None => t.push_str("Price now: unavailable\n"),
        }
        Ok(t)
    }

    async fn analyze(&self, a: &Value) -> Result<Answer, String> {
        let sym = symbol_of(a)?;
        let c = self.daily(&sym).await?;
        if c.len() < 30 {
            return Err(format!("{sym} has only {} daily bars: too little to analyse", c.len()));
        }
        let graham = if fx::is_fx(&sym) { None } else { self.graham_inputs(&sym).await.ok().and_then(|g| g.value) };
        let note = if crypto::is_crypto(&sym) {
            Some("crypto, trades every day".to_string())
        } else if fx::is_fx(&sym) {
            let what = fx::name(&sym).map(|n| format!("{n}, ")).unwrap_or_default();
            Some(format!("{what}{}, trades five days a week; metals are futures prices", fx::describe(&sym)))
        } else {
            None
        };
        Ok(Answer::new(analyst::dossier(&sym, &c, graham, note.as_deref()), analyst::summary(&sym, &c, graham)))
    }

    async fn congress(&self, a: &Value) -> Result<String, String> {
        let ticker = a["ticker"].as_str().map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty());
        let member = a["member"].as_str().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        let kind = a["kind"].as_str().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        if let Some(k) = &kind
            && !["buy", "sell", "exchange"].contains(&k.as_str())
        {
            return Err(format!("`kind` must be buy, sell or exchange, not `{k}`"));
        }
        let days = int_of(a, "days", 30, 1, 365)?;
        let limit = int_of(a, "limit", 25, 1, 100)? as usize;
        let cached = CONGRESS.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH);
        let report = match cached {
            Some((_, r)) => r,
            None => {
                let r = congress::fetch(&self.client).await?;
                if let Ok(mut g) = CONGRESS.lock() {
                    *g = Some((Instant::now(), r.clone()));
                }
                r
            }
        };
        let cutoff = (chrono::Utc::now().date_naive() - chrono::Duration::days(days)).format("%Y-%m-%d").to_string();
        let hits: Vec<&congress::Trade> = report
            .trades
            .iter()
            .filter(|t| t.traded.as_str() >= cutoff.as_str())
            .filter(|t| ticker.as_ref().is_none_or(|k| t.ticker.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(k))))
            .filter(|t| member.as_ref().is_none_or(|m| t.name.to_lowercase().contains(m)))
            .filter(|t| kind.as_ref().is_none_or(|k| t.kind.word().eq_ignore_ascii_case(k)))
            .collect();
        let mut t = format!("Source: {}. {} trades in the last {days} days match", report.source, hits.len());
        if hits.len() > limit {
            t.push_str(&format!(" (showing the newest {limit})"));
        }
        t.push_str(
            ".\nFormat: traded, filed, member (party, chamber, state), asset, kind, size, owner, filing delay.\n",
        );
        for x in hits.iter().take(limit) {
            t.push_str(&format!(
                "- {}, filed {}, {} ({}, {} {}), {}{}, {}, {}, {}, {}\n",
                x.traded,
                x.filed,
                x.name,
                x.party,
                x.chamber,
                x.state,
                x.ticker.as_deref().map(|k| format!("{k} ")).unwrap_or_default(),
                x.asset,
                x.kind.word(),
                x.range(),
                x.owner,
                match x.gap {
                    Some(g) if x.late() => format!("{g} days late (limit {})", congress::LIMIT_DAYS),
                    Some(g) => format!("{g} days"),
                    None => "delay unknown".into(),
                }
            ));
        }
        for p in &report.problems {
            t.push_str(&format!("Note: {p}\n"));
        }
        Ok(t)
    }

    async fn portfolio(&self) -> Result<String, String> {
        let folio = tokio::task::spawn_blocking(Portfolio::load)
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("could not read the portfolio: {e}"))?;
        let watch = Config::load().map(|c| c.watchlist).unwrap_or_default();
        let mut all: Vec<String> = watch.clone();
        for h in &folio.holdings {
            if !all.contains(&h.symbol) {
                all.push(h.symbol.clone());
            }
        }
        let answers = futures_util::future::join_all(all.iter().map(|s| self.price_of(s))).await;
        let quotes: std::collections::HashMap<&str, (f64, f64)> =
            all.iter().zip(answers).filter_map(|(s, r)| Some((s.as_str(), r.ok().flatten()?))).collect();
        let change = |q: &(f64, f64)| if q.1 > 0.0 { (q.0 / q.1 - 1.0) * 100.0 } else { 0.0 };

        let mut t = String::new();
        if watch.is_empty() {
            t.push_str("The watchlist is empty.\n");
        } else {
            t.push_str("Watchlist (price, change today):\n");
            for s in &watch {
                match quotes.get(s.as_str()) {
                    Some(q) => t.push_str(&format!("- {s}: {} ({})\n", analyst::fmt(q.0), pct(change(q)))),
                    None => t.push_str(&format!("- {s}: no price\n")),
                }
            }
        }
        if folio.holdings.is_empty() {
            t.push_str("No holdings recorded.\n");
        } else {
            t.push_str("Holdings (shares, average cost, price, value, profit, today):\n");
            let (mut total, mut cost, mut today) = (0.0, 0.0, 0.0);
            for h in &folio.holdings {
                match quotes.get(h.symbol.as_str()) {
                    Some(q) => {
                        let v = portfolio::value(h, q.0, change(q));
                        total += v.value;
                        cost += v.cost;
                        today += v.today;
                        t.push_str(&format!(
                            "- {}: {} sh, avg {}, now {}, value {:.0}, profit {:+.0} ({}), today {:+.0}\n",
                            h.symbol,
                            portfolio::trim(h.shares),
                            analyst::fmt(h.avg_cost),
                            analyst::fmt(q.0),
                            v.value,
                            v.pnl,
                            pct(v.pnl_pct),
                            v.today
                        ));
                    }
                    None => t.push_str(&format!(
                        "- {}: {} sh, avg {}, no live price\n",
                        h.symbol,
                        portfolio::trim(h.shares),
                        analyst::fmt(h.avg_cost)
                    )),
                }
            }
            t.push_str(&format!("Total value {total:.0}, cost {cost:.0}, today {today:+.0}.\n"));
        }
        if folio.realized != 0.0 {
            t.push_str(&format!("Profit already taken by selling: {:+.0}.\n", folio.realized));
        }
        Ok(t)
    }

    async fn chart_data(&self, a: &Value) -> Result<Answer, String> {
        let sym = symbol_of(a)?;
        let range = range_of(a)?;
        let c = self.history(&sym, range).await?;
        let intraday = matches!(range, Range::Day1 | Range::Day5 | Range::Month1);
        let (first, last) = (c[0], c[c.len() - 1]);
        let hi = c.iter().map(|x| x.h).fold(f64::MIN, f64::max);
        let lo = c.iter().map(|x| x.l).fold(f64::MAX, f64::min);
        let mut t = format!(
            "{sym} {}: {} bars from {} to {}. First open {}, last close {} ({}). High {}, low {}.\n",
            range.label(),
            c.len(),
            when(first.t, intraday),
            when(last.t, intraday),
            analyst::fmt(first.o),
            analyst::fmt(last.c),
            pct((last.c / first.o - 1.0) * 100.0),
            analyst::fmt(hi),
            analyst::fmt(lo),
        );
        // The chart's EMA, VWAP (intraday only: it starts over each day) and RSI, at the last bar.
        let ind = analyst::indicators(&c);
        let line = ind.text(last.c);
        if !line.is_empty() {
            t.push_str(&format!("Indicators at the last bar: {line}"));
            if let Some(v) = ind.vwap_today.filter(|_| intraday) {
                t.push_str(&format!(
                    "; VWAP today {} (price {:+.1}% from it)",
                    analyst::fmt(v),
                    (last.c / v - 1.0) * 100.0
                ));
            }
            t.push_str(".\n");
        }
        t.push_str("Latest bars (time open high low close volume):\n");
        let bars = thin(&c, 40);
        for x in &bars {
            t.push_str(&format!(
                "{} {} {} {} {} {}\n",
                when(x.t, intraday),
                analyst::fmt(x.o),
                analyst::fmt(x.h),
                analyst::fmt(x.l),
                analyst::fmt(x.c),
                analyst::short(x.v)
            ));
        }
        let data = json!({
            "symbol": sym, "range": range.label(), "bars": c.len(),
            "first_open": first.o, "last_close": last.c, "change_pct": (last.c / first.o - 1.0) * 100.0,
            "high": hi, "low": lo,
            "indicators": {"ema20": ind.ema20, "ema50": ind.ema50, "ema200": ind.ema200, "rsi14": ind.rsi14,
                "vwap_today": ind.vwap_today.filter(|_| intraday)},
            "candles": bars.iter().map(|x| json!({"time": when(x.t, intraday), "open": x.o, "high": x.h, "low": x.l, "close": x.c, "volume": x.v})).collect::<Vec<_>>(),
        });
        Ok(Answer::new(t, data))
    }

    async fn company(&self, a: &Value) -> Result<String, String> {
        let sym = symbol_of(a)?;
        if crypto::is_crypto(&sym) {
            return Err(format!("{sym} is a coin: company numbers exist for stocks only"));
        }
        if fx::is_fx(&sym) {
            return Err(format!("{sym} is {}: company numbers exist for stocks only", fx::describe(&sym)));
        }
        let (fund, fin) = tokio::join!(
            fundamentals::fetch(&self.client, &sym, self.keys.finnhub.clone()),
            financials::fetch(&self.client, &sym, &self.contact, self.keys.finnhub.clone())
        );
        let mut t = String::new();
        match &fund {
            Ok(f) => {
                t.push_str(&format!(
                    "{sym}: {} · {}\n",
                    f.name.as_deref().unwrap_or("?"),
                    f.industry.as_deref().unwrap_or("?")
                ));
                let mut parts = Vec::new();
                if let Some(v) = f.market_cap {
                    parts.push(format!("market cap ${}", big(v)));
                }
                if let Some(v) = f.pe {
                    parts.push(format!("P/E {v:.1}"));
                }
                if let Some(v) = f.dividend_yield {
                    parts.push(format!("dividend yield {v:.2}%"));
                }
                if let Some(v) = f.beta {
                    parts.push(format!("beta {v:.2}"));
                }
                if let Some((lo, hi)) = f.week52 {
                    parts.push(format!("52-week {} to {}", analyst::fmt(lo), analyst::fmt(hi)));
                }
                if let Some(v) = f.eps_ttm {
                    parts.push(format!("EPS (12m) {v:.2}"));
                }
                if let Some(v) = f.eps_growth_5y {
                    parts.push(format!("EPS growth 5y {v:.1}%/yr"));
                }
                if let Some(e) = &f.earnings {
                    parts.push(match e.when() {
                        "" => format!("next earnings {}", e.date),
                        when => format!("next earnings {} ({when})", e.date),
                    });
                }
                t.push_str(&parts.join(", "));
                t.push('\n');
            }
            Err(e) => t.push_str(&format!("(profile unavailable: {e})\n")),
        }
        match &fin {
            Ok(f) => {
                let cur = &f.currency;
                if let Some(v) = f.ttm(|p| p.revenue) {
                    t.push_str(&format!("Sales, last 12 months: {cur} {}", big(v)));
                    if let Some(n) = f.ttm(|p| p.net) {
                        t.push_str(&format!(", net profit {cur} {}", big(n)));
                    }
                    t.push('\n');
                }
                t.push_str("Latest quarters (sales, net profit, EPS, sales growth vs a year earlier):\n");
                let n = f.quarters.len();
                for i in n.saturating_sub(6)..n {
                    let p = &f.quarters[i];
                    t.push_str(&format!(
                        "- {} ({}): sales {}, net {}, EPS {}, growth {}\n",
                        f.quarter_label(p.end),
                        p.end,
                        p.revenue.map(big).unwrap_or("?".into()),
                        p.net.map(big).unwrap_or("?".into()),
                        p.eps.map(|v| format!("{v:.2}")).unwrap_or("?".into()),
                        f.yoy(i, |q| q.revenue).map(pct).unwrap_or("?".into()),
                    ));
                }
                if let Some(p) = f.quarters.last() {
                    t.push_str(&format!(
                        "Balance sheet at {}: cash {}, debt {}. Buybacks {}, dividends {} in the quarter.\n",
                        p.end,
                        p.cash.map(big).unwrap_or("?".into()),
                        p.debt.map(big).unwrap_or("?".into()),
                        p.buybacks.map(big).unwrap_or("?".into()),
                        p.dividends.map(big).unwrap_or("?".into()),
                    ));
                }
                if let Some(r) = f.ratings.last() {
                    t.push_str(&format!(
                        "Analyst ratings ({}): {} strong buy, {} buy, {} hold, {} sell, {} strong sell.\n",
                        r.month, r.strong_buy, r.buy, r.hold, r.sell, r.strong_sell
                    ));
                }
                match &f.next_report {
                    Some(financials::NextReport::Scheduled(e)) => {
                        t.push_str(&format!("Next report: {} (expects EPS {:?}).\n", e.date, e.eps));
                    }
                    Some(financials::NextReport::Expected(d)) => {
                        t.push_str(&format!("Next report expected about {d}.\n"))
                    }
                    None => {}
                }
                for n in &f.notes {
                    t.push_str(&format!("Note: {n}\n"));
                }
            }
            Err(e) => t.push_str(&format!("(financials unavailable: {e})\n")),
        }
        if fund.is_err() && fin.is_err() {
            return Err(format!("no company data for {sym}"));
        }
        Ok(t)
    }

    /// The macro figures, kept an hour.
    async fn econ_report(&self) -> Result<econ::Report, String> {
        let cached = ECON.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH);
        let report = match cached {
            Some((_, r)) => r,
            None => {
                let r = econ::fetch(&self.client).await?;
                if let Ok(mut g) = ECON.lock() {
                    *g = Some((Instant::now(), r.clone()));
                }
                r
            }
        };
        if report.is_empty() {
            return Err(format!("the economy sources answered with nothing ({})", report.problems.join("; ")));
        }
        Ok(report)
    }

    async fn macro_data(&self, a: &Value) -> Result<String, String> {
        let report = self.econ_report().await?;
        Ok(macro_text(&report, a["country"].as_str()))
    }

    async fn oil(&self) -> Result<String, String> {
        let cached = OIL.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH);
        let report = match cached {
            Some((_, r)) => r,
            None => {
                let r = oil::fetch(&self.client).await?;
                if let Ok(mut g) = OIL.lock() {
                    *g = Some((Instant::now(), r.clone()));
                }
                r
            }
        };
        if report.is_empty() {
            return Err(format!("the oil sources answered with nothing ({})", report.problems.join("; ")));
        }
        Ok(oil_text(&report))
    }

    async fn movers(&self) -> Result<String, String> {
        let m = movers::fetch(&self.client, self.keys.alpaca.clone()).await?;
        let line = |v: &[movers::Mover]| {
            v.iter()
                .map(|x| format!("{} {} ({:+.1}%)", x.symbol, analyst::fmt(x.price), x.change_pct))
                .collect::<Vec<_>>()
                .join(", ")
        };
        Ok(format!("Top gainers: {}\nTop losers: {}\n", line(&m.gainers), line(&m.losers)))
    }
}

// ---------------------------------------------------------------- helpers

fn big(v: f64) -> String {
    let a = v.abs();
    let (d, u) = if a >= 1e12 {
        (1e12, "T")
    } else if a >= 1e9 {
        (1e9, "B")
    } else if a >= 1e6 {
        (1e6, "M")
    } else {
        return format!("{v:.0}");
    };
    format!("{:.2}{u}", v / d)
}

fn pct(v: f64) -> String {
    format!("{v:+.1}%")
}

fn when(t: i64, intraday: bool) -> String {
    let Some(d) = chrono::DateTime::from_timestamp(t, 0) else { return String::new() };
    d.format(if intraday { "%m-%d %H:%M" } else { "%Y-%m-%d" }).to_string()
}

/// Merges candles into at most `max` bigger ones, so a chart widget stays small.
fn thin(c: &[Candle], max: usize) -> Vec<Candle> {
    if c.len() <= max {
        return c.to_vec();
    }
    let step = c.len().div_ceil(max);
    c.chunks(step)
        .map(|g| Candle {
            t: g[0].t,
            o: g[0].o,
            h: g.iter().map(|x| x.h).fold(f64::MIN, f64::max),
            l: g.iter().map(|x| x.l).fold(f64::MAX, f64::min),
            c: g[g.len() - 1].c,
            v: g.iter().map(|x| x.v).sum(),
        })
        .collect()
}

// ---------------------------------------------------------------- text

fn macro_text(r: &econ::Report, country: Option<&str>) -> String {
    use std::fmt::Write;
    let mut t = String::new();
    let figure = |g: econ::Gauge, s: &econ::Series| {
        let l = s.latest()?;
        let change = s.change().map(|c| format!(", change {c:+.1}")).unwrap_or_default();
        Some(format!("{} {} ({}){change}", g.name(), econ::number(l.value, g.unit()), econ::period_name(&l.period)))
    };
    if let Some(q) = country.map(|c| c.trim().to_lowercase()).filter(|c| !c.is_empty()) {
        let nation = r.nations.iter().find(|n| n.code.to_lowercase() == q || n.name.to_lowercase().contains(&q));
        if let Some(n) = nation {
            let _ = writeln!(t, "{} ({}):", n.name, n.code);
            for g in econ::Gauge::ALL {
                if let Some(s) = n.get(g)
                    && let Some(f) = figure(g, s)
                {
                    let _ = writeln!(t, "- {f}");
                }
            }
        }
        if let Some(p) = r.places.iter().find(|p| p.code.to_lowercase() == q || p.name.to_lowercase().contains(&q))
            && let Some(l) = p.series.latest()
        {
            let _ = writeln!(
                t,
                "{} consumer prices (Eurostat): {} ({})",
                p.name,
                econ::number(l.value, &p.series.unit),
                econ::period_name(&l.period)
            );
        }
        if q == "am" || q.contains("armenia") {
            for s in &r.armenia {
                if let Some(l) = s.latest() {
                    let _ = writeln!(
                        t,
                        "- Armstat {}: {} ({})",
                        s.label,
                        econ::number(l.value, &s.unit),
                        econ::period_name(&l.period)
                    );
                }
            }
        }
        if t.is_empty() {
            let _ = writeln!(
                t,
                "No figures for \"{q}\". The report covers {} countries by name or two-letter code.",
                r.nations.len()
            );
        }
        return t;
    }
    for g in econ::Gauge::ALL {
        let ranked = r.ranked(g);
        if ranked.is_empty() {
            continue;
        }
        let show = |code: &String| {
            let (v, p) = r.figure(g, code)?;
            Some(
                format!("{} {}", econ::nation_name(code).unwrap_or(code), econ::number(v, g.unit())).replace("  ", " ")
                    + &format!(" ({p})"),
            )
        };
        let top: Vec<String> = ranked.iter().take(5).filter_map(show).collect();
        let low: Vec<String> = ranked.iter().rev().take(5).filter_map(show).collect();
        let _ = writeln!(t, "{} ({}) highest: {}", g.name(), g.unit(), top.join("; "));
        let _ = writeln!(t, "   lowest: {}", low.join("; "));
        if let Some(m) = r.median(g) {
            let _ = writeln!(t, "   median {}", econ::number(m, g.unit()));
        }
    }
    for s in r.euro.iter().chain(r.armenia.iter()) {
        if let Some(l) = s.latest() {
            let _ = writeln!(t, "{}: {} ({})", s.label, econ::number(l.value, &s.unit), econ::period_name(&l.period));
        }
    }
    t
}

fn oil_text(r: &oil::Report) -> String {
    use std::fmt::Write;
    let mut t = String::new();
    if let Some(e) = &r.eu_average {
        let d = |v: Option<f64>| v.map(|x| format!("{x:.0}")).unwrap_or("?".into());
        let _ = writeln!(
            t,
            "EU average days of cover ({}): petrol {}, diesel {}, jet {} ({}; legal minimum 90).",
            e.period,
            d(e.petrol),
            d(e.diesel),
            d(e.jet),
            e.level.name()
        );
    }
    let _ = writeln!(t, "Fuel cover by country, lowest first (days, level):");
    for c in r.countries.iter().take(12) {
        let _ = writeln!(
            t,
            "- {} ({}): {} days, {}",
            c.name,
            c.period,
            c.average_days.map(|d| format!("{d:.0}")).unwrap_or("?".into()),
            c.level.name()
        );
    }
    let _ = writeln!(t, "Strategic reserves, largest first (million barrels, days of imports):");
    for s in r.reserves.iter().take(10) {
        let _ = writeln!(
            t,
            "- {}: {:.0} Mbbl{}{} ({}, {})",
            s.country,
            s.mbbl,
            s.days_imports.map(|d| format!(", {d:.0} days")).unwrap_or_default(),
            if s.estimated { " est." } else { "" },
            s.holder,
            s.as_of
        );
    }
    if let Some(us) = &r.us {
        if let Some((d, v)) = us.spr.last() {
            let _ = writeln!(
                t,
                "US Strategic Petroleum Reserve: {v:.0} Mbbl on {d} (capacity {:.0}).",
                oil::SPR_CAPACITY_MBBL
            );
        }
        for w in &us.commercial {
            let _ = writeln!(
                t,
                "US {}: {:.0} Mbbl on {}{}",
                w.label,
                w.value,
                w.date,
                w.prev.map(|p| format!(" ({:+.1} on the week)", w.value - p)).unwrap_or_default()
            );
        }
    }
    if let Some(h) = &r.hub {
        let _ = writeln!(t, "{} hub, week ending {}:", h.name, h.week_ending);
        for s in &h.stocks {
            let _ = writeln!(
                t,
                "- {}: {} t{}",
                s.product,
                s.tonnes.map(|x| format!("{x:.0}")).unwrap_or("?".into()),
                s.change_pct.map(|c| format!(" ({c:+.1}%)")).unwrap_or_default()
            );
        }
    }
    for p in &r.problems {
        let _ = writeln!(t, "(source problem: {p})");
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle { t: i as i64 * 86_400, o: c, h: c + 1.0, l: c - 1.0, c: c + 0.5, v: 10.0 }
            })
            .collect()
    }

    fn env() -> Env {
        Env::offline()
    }

    #[test]
    fn thinning_keeps_the_extremes() {
        let c = candles(100);
        let t = thin(&c, 10);
        assert!(t.len() <= 10);
        assert_eq!(t[0].o, c[0].o);
        assert_eq!(t.last().unwrap().c, c.last().unwrap().c);
        assert_eq!(t.iter().map(|x| x.h).fold(f64::MIN, f64::max), 200.0);
    }

    #[test]
    fn every_tool_has_a_name_schema_and_read_only_hint() {
        let defs = definitions();
        assert_eq!(defs.len(), NAMES.len());
        for (d, name) in defs.iter().zip(NAMES) {
            assert_eq!(d["name"], *name);
            assert!(!d["description"].as_str().unwrap().is_empty());
            assert_eq!(d["inputSchema"]["type"], "object");
            assert_eq!(d["annotations"]["readOnlyHint"], true);
            assert_eq!(d["annotations"]["destructiveHint"], false);
            for r in d["inputSchema"]["required"].as_array().unwrap() {
                assert!(d["inputSchema"]["properties"][r.as_str().unwrap()].is_object(), "{name} requires {r}");
            }
        }
    }

    #[test]
    fn symbols_are_checked() {
        assert_eq!(symbol_of(&json!({"symbol": " aapl "})).unwrap(), "AAPL");
        assert_eq!(symbol_of(&json!({"symbol": "BRK.B"})).unwrap(), "BRK.B");
        assert_eq!(symbol_of(&json!({"symbol": "eur/usd"})).unwrap(), "EURUSD=X");
        assert_eq!(symbol_of(&json!({"symbol": "xau"})).unwrap(), "GC=F");
        assert_eq!(symbols_of(&json!({"symbols": "AAPL, xagusd,EURUSD"})).unwrap(), ["AAPL", "SI=F", "EURUSD=X"]);
        assert!(symbol_of(&json!({})).is_err());
        assert!(symbol_of(&json!({"symbol": ""})).is_err());
        assert!(symbol_of(&json!({"symbol": "AAPL; DROP"})).is_err());
        assert!(symbol_of(&json!({"symbol": "A".repeat(17)})).is_err());
        assert!(symbol_of(&json!({"symbol": 5})).is_err());
    }

    #[test]
    fn symbol_lists_are_deduplicated_and_capped() {
        assert_eq!(symbols_of(&json!({"symbols": ["aapl", "AAPL", "btc"]})).unwrap(), ["AAPL", "BTC"]);
        assert_eq!(symbols_of(&json!({"symbols": "aapl, msft"})).unwrap(), ["AAPL", "MSFT"]);
        assert!(symbols_of(&json!({"symbols": []})).is_err());
        assert!(symbols_of(&json!({})).is_err());
        assert!(symbols_of(&json!({"symbols": ["<script>"]})).is_err());
        let many: Vec<String> = (0..=MAX_SYMBOLS).map(|i| format!("T{i}")).collect();
        assert!(symbols_of(&json!({"symbols": many})).is_err());
    }

    #[test]
    fn coins_are_quoted_as_usd_pairs() {
        assert_eq!(quote_symbol("BTC"), "BTC-USD");
        assert_eq!(quote_symbol("ETH-USD"), "ETH-USD");
        assert_eq!(quote_symbol("AAPL"), "AAPL");
        assert_eq!(quote_symbol("BRK.B"), "BRK.B");
    }

    #[test]
    fn ranges_default_and_reject() {
        assert_eq!(range_of(&json!({})).unwrap(), Range::Month6);
        assert_eq!(range_of(&json!({"range": "1Y"})).unwrap(), Range::Year1);
        assert!(range_of(&json!({"range": "10y"})).is_err());
    }

    #[test]
    fn whole_numbers_are_clamped() {
        assert_eq!(int_of(&json!({}), "days", 30, 1, 365).unwrap(), 30);
        assert_eq!(int_of(&json!({"days": 9999}), "days", 30, 1, 365).unwrap(), 365);
        assert_eq!(int_of(&json!({"days": -4}), "days", 30, 1, 365).unwrap(), 1);
        assert!(int_of(&json!({"days": "x"}), "days", 30, 1, 365).is_err());
    }

    #[test]
    fn a_market_cap_in_dollars_reads_in_trillions() {
        // Fundamentals keep the cap in dollars already.
        assert_eq!(big(3_266_857_200_000.0), "3.27T");
    }

    #[test]
    fn numbers_are_written_short() {
        assert_eq!(big(1_500_000_000.0), "1.50B");
        assert_eq!(big(2_000_000_000_000.0), "2.00T");
        assert_eq!(pct(1.234), "+1.2%");
    }

    #[tokio::test]
    async fn bad_arguments_fail_before_any_network_call() {
        let env = env();
        assert!(env.run("nope", &json!({})).await.unwrap_err().contains("no tool"));
        assert!(env.run("get_chart_data", &json!({"symbol": "x y"})).await.is_err());
        assert!(env.run("get_chart_data", &json!({"symbol": "AAPL", "range": "9y"})).await.is_err());
        assert!(env.run("get_quote", &json!({"symbols": []})).await.is_err());
    }
}
