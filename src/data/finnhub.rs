//! Finnhub: the backup source for US stocks (and, later, news).
//!
//! Yesterday's close comes from the REST "quote" endpoint, then live trades
//! arrive over wss://ws.finnhub.io. Finnhub's websocket only accepts the
//! key in the address; it is never printed or logged.

use serde::Deserialize;

pub fn stream_url(key: &str) -> String {
    format!("wss://ws.finnhub.io?token={key}")
}

pub fn subscribe_message(symbol: &str) -> String {
    serde_json::json!({ "type": "subscribe", "symbol": symbol }).to_string()
}

#[derive(Deserialize)]
struct Envelope {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    data: Vec<Trade>,
}

/// s symbol, p price, v shares, t time in milliseconds.
#[derive(Deserialize)]
struct Trade {
    s: String,
    p: f64,
    #[serde(default)]
    v: f64,
    #[serde(default)]
    t: i64,
}

/// Trades in one message, as (symbol, price, shares, time in ms). Pings and
/// other messages give none.
pub fn parse(text: &str) -> Vec<(String, f64, f64, i64)> {
    match serde_json::from_str::<Envelope>(text) {
        Ok(env) if env.kind == "trade" => env.data.into_iter().map(|t| (t.s, t.p, t.v, t.t)).collect(),
        _ => Vec::new(),
    }
}

#[derive(Deserialize)]
struct Quote {
    c: f64,
    pc: f64,
}

/// (last price, previous close). Finnhub answers zeros for unknown symbols.
pub fn parse_quote(text: &str) -> Option<(f64, f64)> {
    let q: Quote = serde_json::from_str(text).ok()?;
    (q.c > 0.0).then_some((q.c, if q.pc > 0.0 { q.pc } else { q.c }))
}

pub async fn quote(client: &reqwest::Client, key: &str, symbol: &str) -> Result<Option<(f64, f64)>, String> {
    let resp = client
        .get("https://finnhub.io/api/v1/quote")
        .query(&[("symbol", symbol)])
        .header("X-Finnhub-Token", key)
        .send()
        .await
        .map_err(super::keycheck::network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_quote(&resp.text().await.map_err(super::keycheck::network)?)),
        401 | 403 => Err("Finnhub rejected the key. Check it with the keys command.".into()),
        429 => Err("Finnhub's free limit was reached. Waiting before trying again.".into()),
        c => Err(format!("Finnhub error {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_trades_and_ignores_pings() {
        let msg = r#"{"type":"trade","data":[{"s":"AAPL","p":231.4,"t":1,"v":10},{"s":"MSFT","p":418.9,"t":1,"v":5}]}"#;
        assert_eq!(parse(msg), [("AAPL".to_string(), 231.4, 10.0, 1), ("MSFT".to_string(), 418.9, 5.0, 1)]);
        assert!(parse(r#"{"type":"ping"}"#).is_empty());
    }

    #[test]
    fn parses_quote_and_rejects_unknown() {
        assert_eq!(parse_quote(r#"{"c":231.4,"d":2.8,"pc":228.6,"t":1}"#), Some((231.4, 228.6)));
        assert_eq!(parse_quote(r#"{"c":0,"d":null,"pc":0,"t":0}"#), None);
    }
}
