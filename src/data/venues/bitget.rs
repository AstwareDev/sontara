//! Bitget spot (v2 public websocket): `books15`, the top 15 levels sent
//! whole each time, and `trade`. Bitget wants "ping" every 30 seconds.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Bitget;

impl Venue for Bitget {
    fn source(&self) -> Source {
        Source::Bitget
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn connect(&self, coin: &str) -> Connect {
        let inst = format!("{coin}USDT");
        let sub = serde_json::json!({
            "op": "subscribe",
            "args": [
                { "instType": "SPOT", "channel": "books15", "instId": inst },
                { "instType": "SPOT", "channel": "trade", "instId": inst },
            ],
        });
        Connect::Ws {
            url: "wss://ws.bitget.com/v2/ws/public".into(),
            subscribe: vec![sub.to_string()],
            ping: Some((Duration::from_secs(25), "ping".into())),
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        let data = v.get("data").and_then(Value::as_array);
        match v.get("arg").and_then(|a| a.get("channel")).and_then(Value::as_str) {
            Some("books15") => data
                .into_iter()
                .flatten()
                .map(|d| Event::Snapshot { bids: levels(d.get("bids")), asks: levels(d.get("asks")) })
                .collect(),
            Some("trade") => {
                let prints: Vec<Print> = data
                    .into_iter()
                    .flatten()
                    .filter_map(|d| {
                        Some(Print {
                            price: field(d, "price")?,
                            size: field(d, "size")?,
                            time_ms: field(d, "ts")? as i64,
                            side: taker_side(d.get("side").and_then(Value::as_str)),
                            venue: None,
                        })
                    })
                    .collect();
                if prints.is_empty() { vec![] } else { vec![Event::Trades(prints)] }
            }
            _ => vec![],
        }
    }
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        vec![format!("https://api.bitget.com/api/v2/spot/market/tickers?symbol={coin}USDT")]
    }
    /// `change24h` is a fraction: 0.01 is 1%.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let Some(t) = v.get("data").and_then(|d| d.get(0)) else { return Err("not listed here".into()) };
        ticker(
            field(t, "lastPr"),
            field(t, "bidPr"),
            field(t, "askPr"),
            field(t, "change24h").map(|f| f * 100.0),
            field(t, "baseVolume"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::Side;

    #[test]
    fn book_and_trades() {
        let book = r#"{"action":"snapshot","arg":{"instType":"SPOT","channel":"books15","instId":"BTCUSDT"},"data":[{"asks":[["26274.9","0.0009"]],"bids":[["26274.8","0.0009"]],"ts":"1695710946294","seq":1}],"ts":1}"#;
        assert!(
            matches!(&Bitget.parse(book)[..], [Event::Snapshot { bids, asks }] if bids.len() == 1 && asks.len() == 1)
        );
        let trade = r#"{"action":"snapshot","arg":{"instType":"SPOT","channel":"trade","instId":"BTCUSDT"},"data":[{"ts":"1695709835822","price":"26293.4","size":"0.0013","side":"buy","tradeId":"1"}],"ts":1}"#;
        let [Event::Trades(p)] = &Bitget.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms), (Side::Buy, 1695709835822));
        assert!(Bitget.parse("pong").is_empty());
    }

    #[test]
    fn ticker() {
        let body = r#"{"code":"00000","msg":"success","data":[{"symbol":"BTCUSDT","lastPr":"101","bidPr":"100.9","askPr":"101.1","change24h":"0.00069","baseVolume":"12"}]}"#;
        let t = Bitget.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.bid), (101.0, Some(100.9)));
        assert!((t.change_pct.unwrap() - 0.069).abs() < 1e-9);
        assert!(
            Bitget.parse_ticker(&[r#"{"code":"40034","msg":"Parameter does not exist","data":null}"#.into()]).is_err()
        );
    }
}
