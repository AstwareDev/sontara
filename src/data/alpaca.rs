//! Alpaca market data: the main source for US stocks.
//!
//! The free plan streams real-time trades from the IEX exchange:
//!   1. Ask the REST API for a "snapshot" of each symbol: the last trade
//!      and yesterday's close (needed to work out the day's change).
//!   2. Open wss://stream.data.alpaca.markets/v2/iex, send the keys, then
//!      subscribe to trades. Every trade then arrives as it happens.
//!
//! Messages always come as JSON arrays of objects with a "T" (type) field.

use serde::Deserialize;
use std::collections::HashMap;

pub const STREAM_URL: &str = "wss://stream.data.alpaca.markets/v2/iex";
const SNAPSHOTS_URL: &str = "https://data.alpaca.markets/v2/stocks/snapshots";

pub fn auth_message(key_id: &str, secret: &str) -> String {
    serde_json::json!({ "action": "auth", "key": key_id, "secret": secret }).to_string()
}

pub fn subscribe_message(symbols: &[String]) -> String {
    serde_json::json!({ "action": "subscribe", "trades": symbols }).to_string()
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Authenticated,
    Error(i64),
    Trade { symbol: String, price: f64 },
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
    msg: Option<String>,
    code: Option<i64>,
}

pub fn parse(text: &str) -> Vec<Msg> {
    let raws: Vec<Raw> = serde_json::from_str(text).unwrap_or_default();
    raws.into_iter()
        .map(|r| match (r.kind.as_str(), r.symbol, r.price) {
            ("success", ..) if r.msg.as_deref() == Some("authenticated") => Msg::Authenticated,
            ("error", ..) => Msg::Error(r.code.unwrap_or(0)),
            ("t", Some(symbol), Some(price)) => Msg::Trade { symbol, price },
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
            Some(Snap { symbol, price, prev, iex_volume })
        })
        .collect();
    out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
    out
}

/// (symbol, last price, previous close) for every symbol Alpaca knows.
pub fn parse_snapshots(text: &str) -> Vec<(String, f64, f64)> {
    parse_snaps(text).into_iter().map(|s| (s.symbol, s.price, s.prev)).collect()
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

pub async fn snapshots(
    client: &reqwest::Client,
    key_id: &str,
    secret: &str,
    symbols: &[String],
) -> Result<Vec<(String, f64, f64)>, String> {
    let resp = client
        .get(SNAPSHOTS_URL)
        .query(&[("symbols", symbols.join(",")), ("feed", "iex".into())])
        .header("APCA-API-KEY-ID", key_id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(super::keycheck::network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_snapshots(&resp.text().await.map_err(super::keycheck::network)?)),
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
        assert_eq!(msgs, [Msg::Authenticated, Msg::Trade { symbol: "AAPL".into(), price: 231.4 }, Msg::Other]);
        assert_eq!(parse(r#"[{"T":"error","code":406,"msg":"connection limit exceeded"}]"#), [Msg::Error(406)]);
    }

    #[test]
    fn parses_snapshots_and_skips_unknown_symbols() {
        let body =
            r#"{"AAPL":{"latestTrade":{"p":231.4},"dailyBar":{"c":231.0},"prevDailyBar":{"c":228.6}},"NOPE":null}"#;
        assert_eq!(parse_snapshots(body), [("AAPL".to_string(), 231.4, 228.6)]);
    }
}
