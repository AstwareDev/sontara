//! Alpaca market data: the main source for US stocks.
//!
//! The free plan streams real-time trades from the IEX exchange:
//!   1. Ask the REST API for a "snapshot" of each symbol: the last trade
//!      and yesterday's close (needed to work out the day's change).
//!   2. Open wss://stream.data.alpaca.markets/v2/iex, send the keys, then
//!      subscribe to trades. Every trade then arrives as it happens.
//!
//! Messages always come as JSON arrays of objects with a "T" (type) field.
//!
//! For the ticker that is open, the stream also carries quotes: the best
//! bid and ask on IEX, for the order book panel.

use serde::Deserialize;
use std::collections::HashMap;

use super::book::{Book, Level};

pub const STREAM_URL: &str = "wss://stream.data.alpaca.markets/v2/iex";
const SNAPSHOTS_URL: &str = "https://data.alpaca.markets/v2/stocks/snapshots";

pub fn auth_message(key_id: &str, secret: &str) -> String {
    serde_json::json!({ "action": "auth", "key": key_id, "secret": secret }).to_string()
}

/// Trades for every symbol, plus quotes for the one whose order book is shown.
pub fn subscribe_message(symbols: &[String], quotes: Option<&str>) -> String {
    let mut msg = serde_json::json!({ "action": "subscribe", "trades": symbols });
    if let Some(q) = quotes {
        msg["quotes"] = serde_json::json!([q]);
    }
    msg.to_string()
}

/// Starts or stops quotes for one symbol on an open connection.
pub fn quotes_message(subscribe: bool, symbol: &str) -> String {
    let action = if subscribe { "subscribe" } else { "unsubscribe" };
    serde_json::json!({ "action": action, "quotes": [symbol] }).to_string()
}

/// One side of the book from a quote, or nothing when IEX has no order there.
fn top(price: Option<f64>, size: Option<f64>) -> Vec<Level> {
    match (price, size) {
        (Some(p), s) if p > 0.0 => vec![Level { price: p, size: s.unwrap_or(0.0) }],
        _ => Vec::new(),
    }
}

/// The best bid and ask as a one-level book.
fn quote_book(bp: Option<f64>, bs: Option<f64>, ap: Option<f64>, asz: Option<f64>) -> Book {
    Book { bids: top(bp, bs), asks: top(ap, asz), full_depth: false }
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Authenticated,
    Error(i64),
    Trade {
        symbol: String,
        price: f64,
        size: f64,
        time_ms: i64,
    },
    /// Best bid and ask on IEX.
    Quote {
        symbol: String,
        book: Book,
    },
    Other,
}

#[derive(Deserialize)]
struct Raw {
    #[serde(rename = "T")]
    kind: String,
    #[serde(rename = "S")]
    symbol: Option<String>,
    #[serde(rename = "p")]
    price: Option<f64>,
    #[serde(rename = "s")]
    size: Option<f64>,
    #[serde(rename = "t")]
    time: Option<String>,
    bp: Option<f64>,
    bs: Option<f64>,
    ap: Option<f64>,
    #[serde(rename = "as")]
    asz: Option<f64>,
    msg: Option<String>,
    code: Option<i64>,
}

fn millis(t: Option<&str>) -> i64 {
    t.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|d| d.timestamp_millis())
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis())
}

pub fn parse(text: &str) -> Vec<Msg> {
    let raws: Vec<Raw> = serde_json::from_str(text).unwrap_or_default();
    raws.into_iter()
        .map(|r| match (r.kind.as_str(), r.symbol, r.price) {
            ("success", ..) if r.msg.as_deref() == Some("authenticated") => Msg::Authenticated,
            ("error", ..) => Msg::Error(r.code.unwrap_or(0)),
            ("t", Some(symbol), Some(price)) => {
                Msg::Trade { symbol, price, size: r.size.unwrap_or(0.0), time_ms: millis(r.time.as_deref()) }
            }
            ("q", Some(symbol), _) => Msg::Quote { symbol, book: quote_book(r.bp, r.bs, r.ap, r.asz) },
            _ => Msg::Other,
        })
        .collect()
}

/// Alpaca's error codes, as a sentence that says what to do.
pub fn error_text(code: i64) -> String {
    match code {
        401 | 402 => "Alpaca rejected the keys. Check them with the keys command.".into(),
        406 => {
            "Alpaca allows one live connection per free account. Close other apps or Sontara windows using it.".into()
        }
        409 => "This Alpaca plan can't stream this data.".into(),
        429 => "Too many requests to Alpaca. Waiting before trying again.".into(),
        c => format!("Alpaca error {c}"),
    }
}

#[derive(Deserialize)]
struct Snapshot {
    #[serde(rename = "latestTrade")]
    latest_trade: Option<Px>,
    #[serde(rename = "dailyBar")]
    daily_bar: Option<Bar>,
    #[serde(rename = "prevDailyBar")]
    prev_daily_bar: Option<Bar>,
    #[serde(rename = "latestQuote")]
    latest_quote: Option<Q>,
}
#[derive(Deserialize)]
struct Q {
    bp: Option<f64>,
    bs: Option<f64>,
    ap: Option<f64>,
    #[serde(rename = "as")]
    asz: Option<f64>,
}
#[derive(Deserialize)]
struct Px {
    p: f64,
}
#[derive(Deserialize)]
struct Bar {
    c: f64,
    #[serde(default)]
    v: f64,
}

/// One symbol's snapshot: last price, previous close, and today's volume
/// on the IEX feed (a few percent of the whole market's volume).
#[derive(Debug, Clone, PartialEq)]
pub struct Snap {
    pub symbol: String,
    pub price: f64,
    pub prev: f64,
    pub iex_volume: f64,
    /// The last best bid and ask on IEX, if any.
    pub quote: Option<Book>,
}

pub fn parse_snaps(text: &str) -> Vec<Snap> {
    let map: HashMap<String, Option<Snapshot>> = serde_json::from_str(text).unwrap_or_default();
    let mut out: Vec<_> = map
        .into_iter()
        .filter_map(|(symbol, snap)| {
            let snap = snap?;
            let price = snap.latest_trade.map(|t| t.p).or(snap.daily_bar.as_ref().map(|b| b.c))?;
            let prev = snap.prev_daily_bar.map(|b| b.c).unwrap_or(price);
            let iex_volume = snap.daily_bar.map(|b| b.v).unwrap_or_default();
            let quote = snap.latest_quote.map(|q| quote_book(q.bp, q.bs, q.ap, q.asz));
            Some(Snap { symbol, price, prev, iex_volume, quote })
        })
        .collect();
    out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    out
}

pub async fn snaps(
    client: &reqwest::Client,
    key_id: &str,
    secret: &str,
    symbols: &[String],
) -> Result<Vec<Snap>, String> {
    let resp = client
        .get(SNAPSHOTS_URL)
        .query(&[("symbols", symbols.join(",")), ("feed", "iex".into())])
        .header("APCA-API-KEY-ID", key_id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(super::keycheck::network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_snaps(&resp.text().await.map_err(super::keycheck::network)?)),
        code => Err(error_text(code.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_stream_messages() {
        let msgs = parse(
            r#"[{"T":"success","msg":"authenticated"},{"T":"t","S":"AAPL","i":1,"x":"V","p":231.4,"s":100,"t":"2026-12-02T15:00:00Z"},{"T":"subscription","trades":["AAPL"]}]"#,
        );
        let trade = Msg::Trade { symbol: "AAPL".into(), price: 231.4, size: 100.0, time_ms: 1_796_223_600_000 };
        assert_eq!(msgs, [Msg::Authenticated, trade, Msg::Other]);
        let q = parse(r#"[{"T":"q","S":"AAPL","bx":"V","bp":231.39,"bs":300,"ax":"V","ap":231.42,"as":200}]"#);
        let Msg::Quote { book, .. } = &q[0] else { panic!("{q:?}") };
        assert_eq!((book.best_bid(), book.best_ask(), book.full_depth), (Some(231.39), Some(231.42), false));
        assert!(subscribe_message(&["AAPL".into()], Some("AAPL")).contains(r#""quotes":["AAPL"]"#));
        assert_eq!(parse(r#"[{"T":"error","code":406,"msg":"connection limit exceeded"}]"#), [Msg::Error(406)]);
    }

    #[test]
    fn parses_snapshots_and_skips_unknown_symbols() {
        let body = r#"{"AAPL":{"latestTrade":{"p":231.4},"latestQuote":{"bp":231.3,"bs":1,"ap":0,"as":0},"dailyBar":{"c":231.0},"prevDailyBar":{"c":228.6}},"NOPE":null}"#;
        let snaps = parse_snaps(body);
        assert_eq!(snaps.len(), 1);
        assert_eq!((snaps[0].price, snaps[0].prev), (231.4, 228.6));
        // No ask on IEX right now: that side is empty, not a zero price.
        let q = snaps[0].quote.as_ref().unwrap();
        assert_eq!((q.best_bid(), q.best_ask()), (Some(231.3), None));
    }
}
