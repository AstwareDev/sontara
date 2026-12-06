//! Bybit spot: `orderbook.50` (a snapshot, then changes) and
//! `publicTrade`. Bybit wants a ping every 20 seconds.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Bybit;

impl Venue for Bybit {
    fn source(&self) -> Source {
        Source::Bybit
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn keep(&self) -> usize {
        50
    }
    fn connect(&self, coin: &str) -> Connect {
        let sub = serde_json::json!({
            "op": "subscribe",
            "args": [format!("orderbook.50.{coin}USDT"), format!("publicTrade.{coin}USDT")],
        });
        Connect::Ws {
            url: "wss://stream.bybit.com/v5/public/spot".into(),
            subscribe: vec![sub.to_string()],
            ping: Some((Duration::from_secs(20), r#"{"op":"ping"}"#.into())),
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        let topic = v.get("topic").and_then(Value::as_str).unwrap_or_default();
        if topic.starts_with("orderbook.") {
            let Some(d) = v.get("data") else { return vec![] };
            let (bids, asks) = (levels(d.get("b")), levels(d.get("a")));
            return vec![if v.get("type").and_then(Value::as_str) == Some("snapshot") {
                Event::Snapshot { bids, asks }
            } else {
                Event::Delta { bids, asks }
            }];
        }
        if topic.starts_with("publicTrade.") {
            // S is the taker's side.
            let prints: Vec<Print> = v
                .get("data")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|d| {
                    Some(Print {
                        price: field(d, "p")?,
                        size: field(d, "v")?,
                        time_ms: field(d, "T")? as i64,
                        side: taker_side(d.get("S").and_then(Value::as_str)),
                        venue: None,
                    })
                })
                .collect();
            return if prints.is_empty() { vec![] } else { vec![Event::Trades(prints)] };
        }
        vec![]
    }
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        vec![format!("https://api.bybit.com/v5/market/tickers?category=spot&symbol={coin}USDT")]
    }
    /// `price24hPcnt` is a fraction: 0.0123 is 1.23%.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let Some(t) = v.get("result").and_then(|r| r.get("list")).and_then(|l| l.get(0)) else {
            return Err("not listed here".into());
        };
        ticker(
            field(t, "lastPrice"),
            field(t, "bid1Price"),
            field(t, "ask1Price"),
            field(t, "price24hPcnt").map(|f| f * 100.0),
            field(t, "volume24h"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn book_and_trades() {
        let snap = r#"{"topic":"orderbook.50.BTCUSDT","ts":1765000000000,"type":"snapshot","data":{"s":"BTCUSDT","b":[["96000.1","0.5"]],"a":[["96000.2","1"]],"u":1,"seq":1},"cts":1}"#;
        assert_eq!(
            Bybit.parse(snap),
            [Event::Snapshot {
                bids: vec![Level { price: 96000.1, size: 0.5 }],
                asks: vec![Level { price: 96000.2, size: 1.0 }]
            }]
        );
        assert!(matches!(&Bybit.parse(&snap.replace("snapshot", "delta"))[..], [Event::Delta { .. }]));
        let trade = r#"{"topic":"publicTrade.BTCUSDT","type":"snapshot","ts":1,"data":[{"i":"1","T":1765000000500,"p":"96000.2","v":"0.01","S":"Sell","s":"BTCUSDT","BT":false}]}"#;
        let [Event::Trades(p)] = &Bybit.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].price), (Side::Sell, 96000.2));
        assert!(Bybit.parse(r#"{"success":true,"ret_msg":"pong","op":"ping"}"#).is_empty());
    }

    #[test]
    fn ticker() {
        let body = r#"{"retCode":0,"result":{"category":"spot","list":[{"symbol":"BTCUSDT","bid1Price":"100.9","ask1Price":"101.1","lastPrice":"101","prevPrice24h":"100","price24hPcnt":"0.01","volume24h":"77"}]}}"#;
        let t = Bybit.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.volume), (101.0, Some(77.0)));
        assert!((t.change_pct.unwrap() - 1.0).abs() < 1e-9);
        assert!(
            Bybit.parse_ticker(&[r#"{"retCode":10001,"retMsg":"Not supported symbols","result":{}}"#.into()]).is_err()
        );
    }
}
