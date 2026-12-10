//! The tools the chat agent can call: read tools give the model data as
//! text, show tools put a widget in the conversation, and `web_search`
//! asks Tavily.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};

use super::{Bar, Context, Level, Metric, Story, Widget};
use crate::Range;
use crate::analyst::{self, Bias, Forecast, Settings};
use crate::data::history::{self, Candle};
use crate::data::stocks::{self, Keys};
use crate::data::{crypto, financials, fundamentals, movers, news};
use crate::{econ, oil};

/// Macro and oil reports are slow to build and change monthly: kept an hour.
const FRESH: Duration = Duration::from_secs(3600);
static ECON: Mutex<Option<(Instant, econ::Report)>> = Mutex::new(None);
static OIL: Mutex<Option<(Instant, oil::Report)>> = Mutex::new(None);

/// What a tool gives back: text for the model, maybe a widget for the
/// person, and a short note for the progress line.
pub struct Out {
    pub text: String,
    pub widget: Option<Widget>,
    pub ok: bool,
    pub note: String,
}

impl Out {
    fn text(text: String, note: impl Into<String>) -> Out {
        Out { text, widget: None, ok: true, note: note.into() }
    }

    fn shown(w: Widget, text: &str, note: impl Into<String>) -> Out {
        Out { text: text.to_string(), widget: Some(w), ok: true, note: note.into() }
    }

    fn fail(msg: impl Into<String>) -> Out {
        let m = msg.into();
        Out { text: format!("Error: {m}"), widget: None, ok: false, note: m }
    }
}

pub struct Env<'a> {
    client: &'a reqwest::Client,
    s: &'a Settings,
    ctx: &'a Context,
    keys: Keys,
}

fn tool(name: &str, about: &str, props: Value, required: &[&str]) -> Value {
    json!({"type": "function", "function": {
        "name": name, "description": about,
        "parameters": {"type": "object", "properties": props, "required": required}
    }})
}

/// The tool list sent to the model.
pub fn definitions(web: bool) -> Value {
    let symbol =
        json!({"type": "string", "description": "Ticker, e.g. AAPL, NVDA, BTC. Defaults to the ticker on screen."});
    let range = json!({"type": "string", "enum": ["1d", "5d", "1m", "6m", "1y", "5y"]});
    let mut list = vec![
        tool(
            "analyze_chart",
            "Read a ticker's daily chart: moves, 52-week range, Graham's value, the readings of every chart theory \
(Darvas boxes, averages, Bollinger, Ichimoku, Fibonacci, Dow, Weinstein, support and resistance) and the last 40 daily candles. Start here for any analysis or prediction.",
            json!({"symbol": symbol}),
            &[],
        ),
        tool(
            "get_chart_data",
            "Price candles for a ticker over a range, summarized (change, high, low) with the latest bars.",
            json!({"symbol": symbol, "range": range}),
            &[],
        ),
        tool("get_news", "Recent headlines for a ticker, newest first.", json!({"symbol": symbol}), &[]),
        tool(
            "get_company",
            "A company's profile and numbers: market cap, P/E, yield, quarterly sales and profit with growth, cash, debt, analyst ratings, next report date. Stocks only.",
            json!({"symbol": symbol}),
            &[],
        ),
        tool(
            "get_macro",
            "Macroeconomic figures (World Bank, Eurostat, Armstat): growth, inflation, unemployment, income, debt, current account. With `country` (name or two-letter code) it gives that country; without, rankings and the euro area and Armenia.",
            json!({"country": {"type": "string"}}),
            &[],
        ),
        tool(
            "get_oil",
            "Oil and fuel: days of fuel cover by European country, strategic reserves, US stocks, the Amsterdam-Rotterdam-Antwerp hub.",
            json!({}),
            &[],
        ),
        tool("get_movers", "Today's top US stock gainers and losers.", json!({}), &[]),
        tool(
            "get_portfolio",
            "The person's watchlist with live prices, and their holdings with cost, value and profit.",
            json!({}),
            &[],
        ),
        tool(
            "show_chart",
            "Show a candlestick chart in the chat, optionally with horizontal lines (support, resistance, targets, entry).",
            json!({
                "symbol": symbol, "range": range, "title": {"type": "string"},
                "levels": {"type": "array", "items": {"type": "object", "required": ["price", "label"],
                    "properties": {"price": {"type": "number"}, "label": {"type": "string"}}}}
            }),
            &[],
        ),
        tool(
            "show_metrics",
            "Show a card of key figures (3 to 8): each with a label, a value as text, and an optional tone (up, down) and note.",
            json!({"title": {"type": "string"}, "items": {"type": "array", "items": {"type": "object",
                "required": ["label", "value"],
                "properties": {"label": {"type": "string"}, "value": {"type": "string"},
                    "tone": {"type": "string", "enum": ["up", "down", "neutral"]}, "note": {"type": "string"}}}}}),
            &["title", "items"],
        ),
        tool(
            "show_table",
            "Show a table: column names and rows of text (at most 8 columns, 30 rows).",
            json!({"title": {"type": "string"}, "columns": {"type": "array", "items": {"type": "string"}},
                "rows": {"type": "array", "items": {"type": "array", "items": {"type": "string"}}}}),
            &["title", "columns", "rows"],
        ),
        tool(
            "show_bars",
            "Show a ranked bar graph: items with a label and a number, plus the unit (e.g. %, days, bn USD).",
            json!({"title": {"type": "string"}, "unit": {"type": "string"},
                "items": {"type": "array", "items": {"type": "object", "required": ["label", "value"],
                    "properties": {"label": {"type": "string"}, "value": {"type": "number"}, "note": {"type": "string"}}}}}),
            &["title", "items"],
        ),
        tool("show_news", "Show a ticker's latest headlines as a list in the chat.", json!({"symbol": symbol}), &[]),
        tool(
            "show_forecast",
            "Show your prediction for a ticker AND draw it as ghost candles on that ticker's chart. Give the bias, \
how sure you are (0-100), a short summary, reasons and risks, and the next daily candles (open, high, low, close), \
the first opening near the last close. Use the requested number of candles (default 10).",
            json!({
                "symbol": symbol,
                "bias": {"type": "string", "enum": ["up", "down", "sideways"]},
                "confidence": {"type": "number"},
                "summary": {"type": "string"},
                "reasons": {"type": "array", "items": {"type": "string"}},
                "risks": {"type": "array", "items": {"type": "string"}},
                "candles": {"type": "array", "items": {"type": "object", "required": ["o", "h", "l", "c"],
                    "properties": {"o": {"type": "number"}, "h": {"type": "number"}, "l": {"type": "number"}, "c": {"type": "number"}}}}
            }),
            &["symbol", "bias", "confidence", "summary", "candles"],
        ),
    ];
    if web {
        list.push(tool(
            "web_search",
            "Search the web (news first) for current facts: events, deals, lawsuits, macro news, anything the other tools lack. Returns snippets with sources.",
            json!({"query": {"type": "string", "description": "Specific, with the company name"},
                "recent": {"type": "string", "enum": ["day", "week", "month"]}}),
            &["query"],
        ));
    }
    Value::Array(list)
}

/// What a tool is doing, in plain words, for the progress line.
pub fn label(name: &str, a: &Value) -> String {
    let sym = a["symbol"].as_str().map(|s| s.to_ascii_uppercase());
    let on = |what: &str| match &sym {
        Some(s) => format!("{what} {s}"),
        None => what.to_string(),
    };
    match name {
        "analyze_chart" => on("Reading the chart of"),
        "get_chart_data" => {
            format!("{}{}", on("Loading prices of"), a["range"].as_str().map(|r| format!(" ({r})")).unwrap_or_default())
        }
        "get_news" => on("Reading the news on"),
        "get_company" => on("Reading the company numbers of"),
        "get_macro" => match a["country"].as_str() {
            Some(c) => format!("Reading the economy of {c}"),
            None => "Reading the world economy".into(),
        },
        "get_oil" => "Reading oil and fuel stocks".into(),
        "get_movers" => "Reading today's movers".into(),
        "get_portfolio" => "Reading your portfolio".into(),
        "web_search" => format!("Searching the web: {}", a["query"].as_str().unwrap_or("…")),
        "show_chart" => on("Drawing a chart of"),
        "show_metrics" => format!("Building a card: {}", a["title"].as_str().unwrap_or("figures")),
        "show_table" => format!("Building a table: {}", a["title"].as_str().unwrap_or("")),
        "show_bars" => format!("Drawing bars: {}", a["title"].as_str().unwrap_or("")),
        "show_news" => on("Listing the headlines of"),
        "show_forecast" => on("Drawing a forecast for"),
        other => other.replace('_', " "),
    }
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().trim_end_matches('%').replace(',', "").parse().ok()))
}

fn cell(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn strings(v: &Value, max: usize) -> Vec<String> {
    v.as_array()
        .map(|a| a.iter().map(cell).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).take(max).collect())
        .unwrap_or_default()
}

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

impl<'a> Env<'a> {
    pub async fn new(client: &'a reqwest::Client, s: &'a Settings, ctx: &'a Context) -> Self {
        let keys = tokio::task::spawn_blocking(stocks::load_keys).await.unwrap_or_default();
        Self { client, s, ctx, keys }
    }

    fn symbol(&self, a: &Value) -> Result<String, String> {
        let t = a["symbol"].as_str().unwrap_or(&self.ctx.symbol).trim().to_ascii_uppercase();
        let ok = !t.is_empty() && t.len() <= 16 && t.chars().all(|c| c.is_ascii_alphanumeric() || ".-^=".contains(c));
        if ok { Ok(t) } else { Err("no ticker given and none is open on screen".into()) }
    }

    fn range(&self, a: &Value) -> Range {
        a["range"].as_str().and_then(Range::parse).or_else(|| Range::parse(&self.ctx.range)).unwrap_or(Range::Month6)
    }

    async fn history(&self, symbol: &str, range: Range) -> Result<Vec<Candle>, String> {
        let h = history::fetch(self.client, symbol, range, self.keys.alpaca.clone()).await?;
        if h.candles.is_empty() { Err(format!("no price data for {symbol}")) } else { Ok(h.candles) }
    }

    /// A year of daily candles.
    async fn daily(&self, symbol: &str) -> Result<Vec<Candle>, String> {
        self.history(symbol, Range::Year1).await
    }

    pub async fn run(&self, name: &str, a: &Value) -> Out {
        let r = match name {
            "analyze_chart" => self.analyze(a).await,
            "get_chart_data" => self.chart_data(a).await,
            "get_news" => self.news(a, false).await,
            "get_company" => self.company(a).await,
            "get_macro" => self.macro_data(a).await,
            "get_oil" => self.oil().await,
            "get_movers" => self.movers().await,
            "get_portfolio" => Ok(self.portfolio()),
            "web_search" => self.search(a).await,
            "show_chart" => self.show_chart(a).await,
            "show_metrics" => Ok(self.show_metrics(a)),
            "show_table" => Ok(self.show_table(a)),
            "show_bars" => Ok(self.show_bars(a)),
            "show_news" => self.news(a, true).await,
            "show_forecast" => self.show_forecast(a).await,
            other => Err(format!("there is no tool called {other}")),
        };
        r.unwrap_or_else(Out::fail)
    }

    // ------------------------------------------------------------- reading

    async fn analyze(&self, a: &Value) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        let c = self.daily(&sym).await?;
        if c.len() < 30 {
            return Err(format!("{sym} has only {} daily bars: too little to analyse", c.len()));
        }
        let graham = self.ctx.graham.filter(|_| self.ctx.symbol == sym);
        let text = analyst::dossier(&sym, &c, graham, crypto::is_crypto(&sym));
        Ok(Out::text(text, format!("{sym}: {} daily bars, last close {}", c.len(), analyst::fmt(c[c.len() - 1].c))))
    }

    async fn chart_data(&self, a: &Value) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        let range = self.range(a);
        let c = self.history(&sym, range).await?;
        let intraday = matches!(range, Range::Day1 | Range::Day5);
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
        t.push_str("Latest bars (time open high low close volume):\n");
        for x in thin(&c, 40) {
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
        Ok(Out::text(t, format!("{sym} {} {}", range.label(), pct((last.c / first.o - 1.0) * 100.0))))
    }

    async fn news(&self, a: &Value, show: bool) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        let n = news::fetch(self.client, &sym, &self.keys).await?;
        if n.items.is_empty() {
            return Ok(Out::text(format!("No headlines found for {sym}."), "no headlines"));
        }
        let mut t = format!("Headlines for {sym}, newest first:\n");
        for h in n.items.iter().take(15) {
            t.push_str(&format!("- {} · {} · {}\n", when(h.time, false), h.publisher, h.title));
        }
        let note = format!("{} headlines", n.items.len().min(15));
        if !show {
            return Ok(Out::text(t, note));
        }
        let items = n
            .items
            .iter()
            .take(8)
            .map(|h| Story { time: h.time, title: h.title.clone(), publisher: h.publisher.clone(), url: h.url.clone() })
            .collect();
        Ok(Out::shown(Widget::News { symbol: sym, items }, "Headlines shown to the person.", note))
    }

    async fn company(&self, a: &Value) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        if crypto::is_crypto(&sym) {
            return Err(format!("{sym} is a coin: company numbers exist for stocks only"));
        }
        let (fund, fin) = tokio::join!(
            fundamentals::fetch(self.client, &sym, self.keys.finnhub.clone()),
            financials::fetch(self.client, &sym, &self.ctx.contact, self.keys.finnhub.clone())
        );
        let mut t = String::new();
        let mut note = String::new();
        match &fund {
            Ok(f) => {
                t.push_str(&format!(
                    "{sym}: {} · {}\n",
                    f.name.as_deref().unwrap_or("?"),
                    f.industry.as_deref().unwrap_or("?")
                ));
                let mut parts = Vec::new();
                if let Some(v) = f.market_cap {
                    parts.push(format!("market cap ${}", big(v * 1e6)));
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
                    parts.push(format!("next earnings {} ({})", e.date, e.when()));
                }
                t.push_str(&parts.join(", "));
                t.push('\n');
                note = f.name.clone().unwrap_or_default();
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
        Ok(Out::text(t, if note.is_empty() { sym } else { note }))
    }

    async fn macro_data(&self, a: &Value) -> Result<Out, String> {
        let cached = ECON.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH);
        let report = match cached {
            Some((_, r)) => r,
            None => {
                let r = econ::fetch(self.client).await?;
                if let Ok(mut g) = ECON.lock() {
                    *g = Some((Instant::now(), r.clone()));
                }
                r
            }
        };
        if report.is_empty() {
            return Err(format!("the economy sources answered with nothing ({})", report.problems.join("; ")));
        }
        let text = macro_text(&report, a["country"].as_str());
        Ok(Out::text(text, "economy figures"))
    }

    async fn oil(&self) -> Result<Out, String> {
        let cached = OIL.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH);
        let report = match cached {
            Some((_, r)) => r,
            None => {
                let r = oil::fetch(self.client).await?;
                if let Ok(mut g) = OIL.lock() {
                    *g = Some((Instant::now(), r.clone()));
                }
                r
            }
        };
        if report.is_empty() {
            return Err(format!("the oil sources answered with nothing ({})", report.problems.join("; ")));
        }
        Ok(Out::text(oil_text(&report), "oil and fuel stocks"))
    }

    async fn movers(&self) -> Result<Out, String> {
        let m = movers::fetch(self.client, self.keys.alpaca.clone()).await?;
        let line = |v: &[movers::Mover]| {
            v.iter()
                .map(|x| format!("{} {} ({:+.1}%)", x.symbol, analyst::fmt(x.price), x.change_pct))
                .collect::<Vec<_>>()
                .join(", ")
        };
        Ok(Out::text(format!("Top gainers: {}\nTop losers: {}\n", line(&m.gainers), line(&m.losers)), "market movers"))
    }

    fn portfolio(&self) -> Out {
        let mut t = String::new();
        if self.ctx.watchlist.is_empty() {
            t.push_str("The watchlist is empty.\n");
        } else {
            t.push_str("Watchlist (price, change today):\n");
            for q in &self.ctx.watchlist {
                t.push_str(&format!(
                    "- {}: {}{}\n",
                    q.symbol,
                    q.price.map(analyst::fmt).unwrap_or("no price yet".into()),
                    q.change_pct.map(|c| format!(" ({c:+.2}%)")).unwrap_or_default()
                ));
            }
        }
        if self.ctx.holdings.is_empty() {
            t.push_str("No holdings recorded.\n");
        } else {
            t.push_str("Holdings (shares, average cost, price, value, profit):\n");
            let mut total = 0.0;
            let mut cost = 0.0;
            for h in &self.ctx.holdings {
                let px =
                    h.price.or_else(|| self.ctx.watchlist.iter().find(|q| q.symbol == h.symbol).and_then(|q| q.price));
                match px {
                    Some(px) => {
                        let (v, c) = (h.shares * px, h.shares * h.avg_cost);
                        total += v;
                        cost += c;
                        t.push_str(&format!(
                            "- {}: {} sh, avg {}, now {}, value {:.0}, profit {:+.0} ({})\n",
                            h.symbol,
                            h.shares,
                            analyst::fmt(h.avg_cost),
                            analyst::fmt(px),
                            v,
                            v - c,
                            if c > 0.0 { pct((v / c - 1.0) * 100.0) } else { "n/a".into() }
                        ));
                    }
                    None => t.push_str(&format!(
                        "- {}: {} sh, avg {}, no live price\n",
                        h.symbol,
                        h.shares,
                        analyst::fmt(h.avg_cost)
                    )),
                }
            }
            t.push_str(&format!("Total value {total:.0}, cost {cost:.0}.\n"));
        }
        Out::text(t, format!("{} watched, {} held", self.ctx.watchlist.len(), self.ctx.holdings.len()))
    }

    async fn search(&self, a: &Value) -> Result<Out, String> {
        let key = self.s.tavily.as_deref().ok_or("web search is not set up: no Tavily key in Settings")?;
        let q = a["query"].as_str().unwrap_or_default().trim();
        if q.is_empty() {
            return Err("no query given".into());
        }
        let text = web_search(self.client, key, q, a["recent"].as_str()).await?;
        Ok(Out::text(text, format!("searched: {q}")))
    }

    // ------------------------------------------------------------- showing

    async fn show_chart(&self, a: &Value) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        let range = self.range(a);
        let c = self.history(&sym, range).await?;
        let levels: Vec<Level> = a["levels"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|x| {
                        Some(Level { price: num(&x["price"]).filter(|p| *p > 0.0)?, label: cell(&x["label"]) })
                    })
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();
        let title = a["title"].as_str().map(str::to_string).unwrap_or_else(|| format!("{sym} · {}", range.label()));
        let last = c[c.len() - 1].c;
        let w =
            Widget::Chart { symbol: sym.clone(), range: range.label().into(), candles: thin(&c, 100), levels, title };
        Ok(Out::shown(
            w,
            &format!("Chart of {sym} shown to the person. Last close {}.", analyst::fmt(last)),
            format!("{sym} chart"),
        ))
    }

    fn show_metrics(&self, a: &Value) -> Out {
        let items: Vec<Metric> = a["items"]
            .as_array()
            .map(|l| {
                l.iter()
                    .map(|x| Metric {
                        label: cell(&x["label"]),
                        value: cell(&x["value"]),
                        tone: match x["tone"].as_str() {
                            Some(t @ ("up" | "down")) => t.to_string(),
                            _ => String::new(),
                        },
                        note: cell(&x["note"]),
                    })
                    .filter(|m| !m.label.is_empty())
                    .take(12)
                    .collect()
            })
            .unwrap_or_default();
        if items.is_empty() {
            return Out::fail("show_metrics needs items with a label and a value");
        }
        let n = items.len();
        Out::shown(
            Widget::Metrics { title: cell(&a["title"]), items },
            "Figures shown to the person.",
            format!("{n} figures"),
        )
    }

    fn show_table(&self, a: &Value) -> Out {
        let columns = strings(&a["columns"], 8);
        let rows: Vec<Vec<String>> = a["rows"]
            .as_array()
            .map(|r| {
                r.iter()
                    .filter_map(|row| row.as_array())
                    .map(|row| row.iter().take(columns.len()).map(cell).collect())
                    .take(30)
                    .collect()
            })
            .unwrap_or_default();
        if columns.is_empty() || rows.is_empty() {
            return Out::fail("show_table needs columns and rows");
        }
        let n = rows.len();
        Out::shown(
            Widget::Table { title: cell(&a["title"]), columns, rows },
            "Table shown to the person.",
            format!("{n} rows"),
        )
    }

    fn show_bars(&self, a: &Value) -> Out {
        let items: Vec<Bar> = a["items"]
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(|x| {
                        Some(Bar { label: cell(&x["label"]), value: num(&x["value"])?, note: cell(&x["note"]) })
                    })
                    .take(25)
                    .collect()
            })
            .unwrap_or_default();
        if items.is_empty() {
            return Out::fail("show_bars needs items with a label and a number");
        }
        let n = items.len();
        Out::shown(
            Widget::Bars { title: cell(&a["title"]), unit: cell(&a["unit"]), items },
            "Bars shown to the person.",
            format!("{n} bars"),
        )
    }

    async fn show_forecast(&self, a: &Value) -> Result<Out, String> {
        let sym = self.symbol(a)?;
        let c = self.daily(&sym).await?;
        let raw: Vec<[f64; 4]> = a["candles"]
            .as_array()
            .map(|l| {
                l.iter().map_while(|x| Some([num(&x["o"])?, num(&x["h"])?, num(&x["l"])?, num(&x["c"])?])).collect()
            })
            .unwrap_or_default();
        let bars = self.s.bars.max(raw.len()).clamp(3, analyst::MAX_BARS);
        let candles = analyst::repair(&raw, &c, crypto::is_crypto(&sym), bars)?;
        let last_close = c[c.len() - 1].c;
        let end = candles[candles.len() - 1].c;
        let f = Forecast {
            symbol: sym.clone(),
            bias: Bias::parse(a["bias"].as_str().unwrap_or("sideways")),
            confidence: num(&a["confidence"]).unwrap_or(50.0).clamp(0.0, 100.0).round() as u8,
            summary: cell(&a["summary"]).trim().to_string(),
            reasons: strings(&a["reasons"], 6),
            risks: strings(&a["risks"], 4),
            candles,
            searches: Vec::new(),
            headlines_read: 0,
            model: self.s.model.clone(),
            made_at: chrono::Utc::now().timestamp(),
        };
        let text = format!(
            "Forecast for {sym} shown to the person and drawn on their chart as ghost candles: {} bars ending near {} (last close {}).",
            f.candles.len(),
            analyst::fmt(end),
            analyst::fmt(last_close)
        );
        let note = format!("{sym}: {} bars, leans {}", f.candles.len(), f.bias.word());
        let recent = c[c.len().saturating_sub(40)..].to_vec();
        Ok(Out::shown(Widget::Forecast { forecast: f, last_close, recent }, &text, note))
    }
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

// -------------------------------------------------------------- Tavily

#[derive(Deserialize)]
struct TavilyHit {
    title: String,
    url: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    published_date: Option<String>,
}

#[derive(Deserialize)]
struct TavilyReply {
    #[serde(default)]
    answer: Option<String>,
    #[serde(default)]
    results: Vec<TavilyHit>,
}

/// A Tavily news-first search, returned as text for the model.
async fn web_search(client: &reqwest::Client, key: &str, query: &str, recent: Option<&str>) -> Result<String, String> {
    let mut body = json!({
        "query": query,
        "topic": "news",
        "search_depth": "basic",
        "max_results": 6,
        "include_answer": true,
    });
    if let Some(r @ ("day" | "week" | "month")) = recent {
        body["time_range"] = json!(r);
    }
    let resp = client
        .post("https://api.tavily.com/search")
        .bearer_auth(key)
        .timeout(Duration::from_secs(40))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    match resp.status().as_u16() {
        200 => {}
        401 => return Err("Tavily rejected the key.".into()),
        429 | 432 | 433 => return Err("Tavily's limit was reached.".into()),
        s => return Err(format!("Tavily answered with error {s}.")),
    }
    let r: TavilyReply = resp.json().await.map_err(|e| e.without_url().to_string())?;
    let mut out = String::new();
    if let Some(a) = r.answer.filter(|a| !a.is_empty()) {
        out.push_str(&format!("Summary: {a}\n\n"));
    }
    for h in r.results {
        let snippet: String = h.content.chars().take(400).collect();
        out.push_str(&format!(
            "- {} ({}){}\n  {}\n",
            h.title,
            h.url,
            h.published_date.map(|d| format!(" {d}")).unwrap_or_default(),
            snippet
        ));
    }
    Ok(if out.is_empty() { "No results.".into() } else { out })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(n: usize) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let c = 100.0 + i as f64;
                Candle { t: i as i64 * 86_400, o: c, h: c + 2.0, l: c - 2.0, c: c + 1.0, v: 10.0 }
            })
            .collect()
    }

    #[test]
    fn thinning_keeps_the_extremes() {
        let c = candles(250);
        let t = thin(&c, 100);
        assert!(t.len() <= 100);
        assert_eq!(t[0].o, c[0].o);
        assert_eq!(t[t.len() - 1].c, c[249].c);
        assert_eq!(t.iter().map(|x| x.h).fold(f64::MIN, f64::max), 351.0);
    }

    #[test]
    fn tool_list_has_a_name_and_schema_each() {
        for web in [false, true] {
            let defs = definitions(web);
            let list = defs.as_array().unwrap();
            assert_eq!(list.iter().any(|t| t["function"]["name"] == "web_search"), web);
            for t in list {
                assert!(t["function"]["name"].is_string() && t["function"]["parameters"]["type"] == "object");
                // Every tool has a label too.
                assert!(!label(t["function"]["name"].as_str().unwrap(), &json!({})).is_empty());
            }
        }
    }

    #[test]
    fn labels_say_what_is_happening() {
        assert_eq!(label("analyze_chart", &json!({"symbol": "aapl"})), "Reading the chart of AAPL");
        assert_eq!(label("web_search", &json!({"query": "NVDA lawsuit"})), "Searching the web: NVDA lawsuit");
    }

    #[test]
    fn numbers_come_from_text_too() {
        assert_eq!(num(&json!("12.5%")), Some(12.5));
        assert_eq!(num(&json!(3)), Some(3.0));
        assert_eq!(num(&json!("n/a")), None);
        assert_eq!(big(1_500_000_000.0), "1.50B");
    }
}
