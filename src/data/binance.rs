//! Binance public market stream. Free, no account, real-time.
//!
//! One websocket carries the 24-hour ticker for every symbol we ask for:
//! wss://stream.binance.com:9443/stream?streams=btcusdt@ticker/ethusdt@ticker
//!
//! Note: binance.com refuses connections from some countries (notably the
//! US). That is one reason Coinbase is the backup.

use serde::Deserialize;

pub fn url(symbols: &[String]) -> String {
    let streams: Vec<String> = symbols.iter().map(|s| format!("{}usdt@ticker", s.to_ascii_lowercase())).collect();
    format!("wss://stream.binance.com:9443/stream?streams={}", streams.join("/"))
}

#[derive(Deserialize)]
struct Envelope {
    data: Ticker,
}

/// Binance's field names are single letters: s = symbol, c = last price,
/// P = 24h change in percent. Numbers arrive as strings.
#[derive(Deserialize)]
struct Ticker {
    s: String,
    c: String,
    #[serde(rename = "P")]
    p: String,
}

/// Turns one message into (symbol, price, change %), or None if it isn't a ticker.
pub fn parse(text: &str) -> Option<(String, f64, f64)> {
    let env: Envelope = serde_json::from_str(text).ok()?;
    let symbol = env.data.s.strip_suffix("USDT")?.to_string();
    Some((symbol, env.data.c.parse().ok()?, env.data.p.parse().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_combined_stream_url() {
        let u = url(&["BTC".into(), "ETH".into()]);
        assert_eq!(u, "wss://stream.binance.com:9443/stream?streams=btcusdt@ticker/ethusdt@ticker");
    }

    #[test]
    fn parses_ticker_message() {
        let msg = r#"{"stream":"btcusdt@ticker","data":{"e":"24hrTicker","s":"BTCUSDT","c":"96420.10","P":"1.850","o":"94700.00"}}"#;
        assert_eq!(parse(msg), Some(("BTC".into(), 96420.10, 1.85)));
        assert_eq!(parse(r#"{"result":null,"id":1}"#), None);
    }
}
