//! OKX: the `books` channel (a snapshot of up to 400 levels, then
//! changes) and `trades`, on the public websocket. OKX hangs up after 30
//! seconds of silence from us, so we say "ping" now and then.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, change_from, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Okx;

impl Venue for Okx {
    fn source(&self) -> Source {
        Source::Okx
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn keep(&self) -> usize {
        400
    }
    fn connect(&self, coin: &str) -> Connect {
        let inst = format!("{coin}-USDT");
        let sub = serde_json::json!({
            "op": "subscribe",
            "args": [
                { "channel": "books", "instId": inst },
                { "channel": "trades", "instId": inst },
            ],
        });
        Connect::Ws {
            url: "wss://ws.okx.com:8443/ws/v5/public".into(),
            subscribe: vec![sub.to_string()],
            ping: Some((Duration::from_secs(20), "ping".into())),
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        let data = v.get("data").and_then(Value::as_array);
        match v.get("arg").and_then(|a| a.get("channel")).and_then(Value::as_str) {
            Some("books") => {
                let snapshot = v.get("action").and_then(Value::as_str) == Some("snapshot");
                data.into_iter()
                    .flatten()
                    .map(|d| {
                        let (bids, asks) = (levels(d.get("bids")), levels(d.get("asks")));
                        if snapshot { Event::Snapshot { bids, asks } } else { Event::Delta { bids, asks } }
                    })
                    .collect()
            }
            Some("trades") => {
                let prints: Vec<Print> = data
                    .into_iter()
                    .flatten()
                    .filter_map(|d| {
                        Some(Print {
                            price: field(d, "px")?,
                            size: field(d, "sz")?,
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
        vec![format!("https://www.okx.com/api/v5/market/ticker?instId={coin}-USDT")]
    }
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let Some(t) = v.get("data").and_then(|d| d.get(0)) else { return Err("not listed here".into()) };
        let last = field(t, "last");
        ticker(last, field(t, "bidPx"), field(t, "askPx"), change_from(last, field(t, "open24h")), field(t, "vol24h"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn book_and_trades() {
        let snap = r#"{"arg":{"channel":"books","instId":"BTC-USDT"},"action":"snapshot","data":[{"asks":[["96000.2","0.5","0","3"]],"bids":[["96000.1","1.5","0","2"]],"ts":"1765000000000","checksum":0,"seqId":1}]}"#;
        assert_eq!(
            Okx.parse(snap),
            [Event::Snapshot {
                bids: vec![Level { price: 96000.1, size: 1.5 }],
                asks: vec![Level { price: 96000.2, size: 0.5 }]
            }]
        );
        let upd = snap.replace("snapshot", "update");
        assert!(matches!(&Okx.parse(&upd)[..], [Event::Delta { .. }]));
        let trade = r#"{"arg":{"channel":"trades","instId":"BTC-USDT"},"data":[{"instId":"BTC-USDT","tradeId":"1","px":"96000.1","sz":"0.02","side":"buy","ts":"1765000000123"}]}"#;
        let [Event::Trades(p)] = &Okx.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms), (Side::Buy, 1765000000123));
        assert!(Okx.parse("pong").is_empty());
        assert!(Okx.parse(r#"{"event":"subscribe","arg":{"channel":"books","instId":"BTC-USDT"}}"#).is_empty());
    }

    #[test]
    fn ticker() {
        let body = r#"{"code":"0","msg":"","data":[{"instId":"BTC-USDT","last":"101","askPx":"101.1","bidPx":"100.9","open24h":"100","vol24h":"1234"}]}"#;
        let t = Okx.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.bid, t.volume), (101.0, Some(100.9), Some(1234.0)));
        assert!(
            Okx.parse_ticker(&[r#"{"code":"51001","msg":"Instrument ID does not exist","data":[]}"#.into()]).is_err()
        );
    }
}
