//! Coinbase Exchange public feed. Free, no account, real-time. The backup
//! for Binance.
//!
//! Connect to wss://ws-feed.exchange.coinbase.com, send one "subscribe"
//! message, then receive a "ticker" message on every trade.

use serde::Deserialize;

pub const URL: &str = "wss://ws-feed.exchange.coinbase.com";

pub fn subscribe(symbols: &[String]) -> String {
    let ids: Vec<String> = symbols.iter().map(|s| format!("{s}-USD")).collect();
    serde_json::json!({ "type": "subscribe", "product_ids": ids, "channels": ["ticker"] }).to_string()
}

#[derive(Deserialize)]
struct Ticker {
    #[serde(rename = "type")]
    kind: String,
    product_id: String,
    price: String,
    open_24h: String,
}

/// Turns one message into (symbol, price, change %), or None if it isn't a ticker.
/// Coinbase sends the price 24 hours ago, so the change is worked out here.
pub fn parse(text: &str) -> Option<(String, f64, f64)> {
    let t: Ticker = serde_json::from_str(text).ok()?;
    if t.kind != "ticker" {
        return None;
    }
    let symbol = t.product_id.strip_suffix("-USD")?.to_string();
    let price: f64 = t.price.parse().ok()?;
    let open: f64 = t.open_24h.parse().ok()?;
    let change = if open > 0.0 { (price - open) / open * 100.0 } else { 0.0 };
    Some((symbol, price, change))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subscribe_message_lists_usd_pairs() {
        let s = subscribe(&["BTC".into(), "ETH".into()]);
        assert!(s.contains(r#""product_ids":["BTC-USD","ETH-USD"]"#), "{s}");
    }

    #[test]
    fn parses_ticker_and_works_out_change() {
        let msg = r#"{"type":"ticker","product_id":"ETH-USD","price":"3636.00","open_24h":"3600.00","volume_24h":"1"}"#;
        let (sym, price, pct) = parse(msg).unwrap();
        assert_eq!((sym.as_str(), price), ("ETH", 3636.0));
        assert!((pct - 1.0).abs() < 1e-9);
        assert_eq!(parse(r#"{"type":"subscriptions","channels":[]}"#), None);
    }
}
