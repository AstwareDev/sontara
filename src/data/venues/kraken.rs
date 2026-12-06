//! Kraken (websocket v2): the book 25 levels deep (a snapshot, then
//! changes) and every trade. Prices arrive as JSON numbers here.
//!
//! The web API still calls Bitcoin XBT and Dogecoin XDG; the websocket
//! uses BTC and DOGE.

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, change_from, json, levels, num, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Kraken;

const DEPTH: usize = 25;

impl Venue for Kraken {
    fn source(&self) -> Source {
        Source::Kraken
    }
    fn quote(&self) -> &'static str {
        "USD"
    }
    /// Kraken stops sending levels that fall past the depth asked for, so
    /// the book must be cut there too.
    fn keep(&self) -> usize {
        DEPTH
    }
    fn connect(&self, coin: &str) -> Connect {
        let symbol = format!("{coin}/USD");
        let book = serde_json::json!({
            "method": "subscribe",
            "params": { "channel": "book", "symbol": [symbol], "depth": DEPTH },
        });
        let trade = serde_json::json!({
            "method": "subscribe",
            "params": { "channel": "trade", "symbol": [symbol] },
        });
        Connect::Ws {
            url: "wss://ws.kraken.com/v2".into(),
            subscribe: vec![book.to_string(), trade.to_string()],
            ping: None,
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        let data = v.get("data").and_then(Value::as_array);
        match (v.get("channel").and_then(Value::as_str), v.get("type").and_then(Value::as_str)) {
            (Some("book"), Some(kind)) => data
                .into_iter()
                .flatten()
                .map(|d| {
                    let (bids, asks) = (levels(d.get("bids")), levels(d.get("asks")));
                    if kind == "snapshot" { Event::Snapshot { bids, asks } } else { Event::Delta { bids, asks } }
                })
                .collect(),
            (Some("trade"), _) => {
                let prints: Vec<Print> = data
                    .into_iter()
                    .flatten()
                    .filter_map(|d| {
                        let time_ms = d
                            .get("timestamp")
                            .and_then(Value::as_str)
                            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                            .map(|t| t.timestamp_millis())?;
                        Some(Print {
                            price: d.get("price").and_then(num)?,
                            size: d.get("qty").and_then(num)?,
                            time_ms,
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
        let rest = match coin {
            "BTC" => "XBT",
            "DOGE" => "XDG",
            c => c,
        };
        vec![format!("https://api.kraken.com/0/public/Ticker?pair={rest}USD")]
    }
    /// a = ask, b = bid, c = last trade, v = volume [today, 24h], o = the
    /// price at midnight UTC. Each is a list; the price comes first.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        if let Some(e) = v.get("error").and_then(Value::as_array).and_then(|e| e.first()).and_then(Value::as_str) {
            return Err(if e.contains("Unknown asset pair") { "not listed here".into() } else { e.to_string() });
        }
        let Some(t) = v.get("result").and_then(Value::as_object).and_then(|r| r.values().next()) else {
            return Err("not listed here".into());
        };
        let first = |k: &str| t.get(k).and_then(|a| a.get(0)).and_then(num);
        let last = first("c");
        let volume = t.get("v").and_then(|a| a.get(1)).and_then(num);
        ticker(last, first("b"), first("a"), change_from(last, t.get("o").and_then(num)), volume)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn book_and_trades() {
        let snap = r#"{"channel":"book","type":"snapshot","data":[{"symbol":"BTC/USD","bids":[{"price":96000.1,"qty":0.5}],"asks":[{"price":96000.2,"qty":1.25}],"checksum":1,"timestamp":"2026-12-06T10:00:00.000000Z"}]}"#;
        assert_eq!(
            Kraken.parse(snap),
            [Event::Snapshot {
                bids: vec![Level { price: 96000.1, size: 0.5 }],
                asks: vec![Level { price: 96000.2, size: 1.25 }]
            }]
        );
        let upd = r#"{"channel":"book","type":"update","data":[{"symbol":"BTC/USD","bids":[{"price":96000.1,"qty":0}],"asks":[],"checksum":2}]}"#;
        assert!(matches!(&Kraken.parse(upd)[..], [Event::Delta { bids, .. }] if bids[0].size == 0.0));

        let trade = r#"{"channel":"trade","type":"update","data":[{"symbol":"BTC/USD","side":"sell","price":96000.0,"qty":0.01,"ord_type":"market","trade_id":4,"timestamp":"2026-12-06T10:00:01.250000Z"}]}"#;
        let [Event::Trades(p)] = &Kraken.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms % 1000), (Side::Sell, 250));
        assert!(Kraken.parse(r#"{"channel":"heartbeat"}"#).is_empty());
    }

    #[test]
    fn ticker_and_old_names() {
        assert!(Kraken.ticker_urls("BTC")[0].ends_with("pair=XBTUSD"));
        let body = r#"{"error":[],"result":{"XXBTZUSD":{"a":["101.0","1","1.000"],"b":["100.9","2","2.000"],"c":["101.0","0.1"],"v":["10","250.5"],"o":"100.0"}}}"#;
        let t = Kraken.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.bid, t.ask, t.volume), (101.0, Some(100.9), Some(101.0), Some(250.5)));
        assert!((t.change_pct.unwrap() - 1.0).abs() < 1e-9);
        let err = Kraken.parse_ticker(&[r#"{"error":["EQuery:Unknown asset pair"]}"#.into()]);
        assert_eq!(err, Err("not listed here".into()));
    }
}
