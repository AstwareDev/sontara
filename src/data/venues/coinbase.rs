//! Coinbase Exchange: `level2_batch` sends the whole book once, then the
//! changes every 50 ms; `matches` sends every trade. No account needed.

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, change_from, field, json, levels, ticker};
use crate::data::Source;
use crate::data::book::{Level, Print, Side};

pub struct Coinbase;

pub const URL: &str = "wss://ws-feed.exchange.coinbase.com";

impl Venue for Coinbase {
    fn source(&self) -> Source {
        Source::Coinbase
    }
    fn quote(&self) -> &'static str {
        "USD"
    }
    /// Coinbase sends the full book; keep all of it.
    fn keep(&self) -> usize {
        0
    }
    fn connect(&self, coin: &str) -> Connect {
        let sub = serde_json::json!({
            "type": "subscribe",
            "product_ids": [format!("{coin}-USD")],
            "channels": ["level2_batch", "matches"],
        });
        Connect::Ws { url: URL.into(), subscribe: vec![sub.to_string()], ping: None }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        match v.get("type").and_then(Value::as_str) {
            Some("snapshot") => vec![Event::Snapshot { bids: levels(v.get("bids")), asks: levels(v.get("asks")) }],
            Some("l2update") => {
                let (mut bids, mut asks) = (Vec::new(), Vec::new());
                for c in v.get("changes").and_then(Value::as_array).into_iter().flatten() {
                    let side = c.get(0).and_then(Value::as_str);
                    let (Some(price), Some(size)) = (c.get(1).and_then(super::num), c.get(2).and_then(super::num))
                    else {
                        continue;
                    };
                    let l = Level { price, size };
                    if side == Some("buy") { bids.push(l) } else { asks.push(l) }
                }
                vec![Event::Delta { bids, asks }]
            }
            // "side" on a match is the resting (maker) order: a resting
            // sell was taken by a buyer, so the trade is a buy.
            Some("match" | "last_match") => {
                let (Some(price), Some(size)) = (field(&v, "price"), field(&v, "size")) else { return vec![] };
                let side = match v.get("side").and_then(Value::as_str) {
                    Some("sell") => Side::Buy,
                    Some("buy") => Side::Sell,
                    _ => Side::Unknown,
                };
                let time_ms = v
                    .get("time")
                    .and_then(Value::as_str)
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|d| d.timestamp_millis())
                    .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
                vec![Event::Trades(vec![Print { price, size, time_ms, side, venue: None }])]
            }
            _ => vec![],
        }
    }
    /// The ticker has the price, bid and ask; the 24-hour stats have the
    /// opening price for the change.
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        let base = format!("https://api.exchange.coinbase.com/products/{coin}-USD");
        vec![format!("{base}/ticker"), format!("{base}/stats")]
    }
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let t = body_json(bodies, 0)?;
        let s = body_json(bodies, 1).unwrap_or(Value::Null);
        let last = field(&t, "price");
        ticker(last, field(&t, "bid"), field(&t, "ask"), change_from(last, field(&s, "open")), field(&t, "volume"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::venues::LevelBook;

    #[test]
    fn keeps_the_book_in_sync() {
        let Connect::Ws { subscribe, .. } = Coinbase.connect("ETH") else { panic!() };
        assert!(subscribe[0].contains(r#""product_ids":["ETH-USD"]"#));
        let mut b = LevelBook::new(Coinbase.keep());
        let snap = r#"{"type":"snapshot","product_id":"ETH-USD","bids":[["3600.00","2"],["3599.50","4"]],"asks":[["3600.50","1"],["3601.00","3"]]}"#;
        for e in Coinbase.parse(snap) {
            b.apply(&e);
        }
        let upd = r#"{"type":"l2update","product_id":"ETH-USD","time":"2026-12-03T04:00:00Z","changes":[["buy","3600.25","1.5"],["sell","3600.50","0"]]}"#;
        for e in Coinbase.parse(upd) {
            b.apply(&e);
        }
        let book = b.book();
        assert_eq!(book.bids[0], Level { price: 3600.25, size: 1.5 });
        assert_eq!(book.bids.len(), 3);
        assert_eq!(book.asks, [Level { price: 3601.0, size: 3.0 }]);

        let m = r#"{"type":"match","trade_id":1,"side":"sell","size":"0.5","price":"3601.00","product_id":"ETH-USD","time":"2026-12-03T04:00:01.500Z"}"#;
        let [Event::Trades(p)] = &Coinbase.parse(m)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].size, p[0].time_ms % 1000), (Side::Buy, 0.5, 500));
    }

    #[test]
    fn ticker_with_change_from_the_open() {
        let t = Coinbase
            .parse_ticker(&[
                r#"{"trade_id":1,"price":"101.00","size":"1","bid":"100.99","ask":"101.01","volume":"5000"}"#.into(),
                r#"{"open":"100.00","high":"102","low":"99","last":"101.00","volume":"5000"}"#.into(),
            ])
            .unwrap();
        assert_eq!((t.last, t.ask), (101.0, Some(101.01)));
        assert!((t.change_pct.unwrap() - 1.0).abs() < 1e-9);
        assert!(Coinbase.parse_ticker(&[r#"{"message":"NotFound"}"#.into(), "{}".into()]).is_err());
    }
}
