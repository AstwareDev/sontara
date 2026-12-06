//! KuCoin: first ask the web API for a websocket address and a one-time
//! token (`bullet-public`, no account needed), then follow the top 50
//! levels (a whole snapshot every 100 ms) and every trade.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Kucoin;

pub const TOKEN_URL: &str = "https://api.kucoin.com/api/v1/bullet-public";

/// Reads the token answer: the address to connect to (token included)
/// and how often to ping.
pub fn bullet(body: &str) -> Result<(String, Duration), String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "unreadable token answer".to_string())?;
    let d = v.get("data").ok_or("no token in the answer")?;
    let token = d.get("token").and_then(Value::as_str).ok_or("no token in the answer")?;
    let server = d.get("instanceServers").and_then(|s| s.get(0)).ok_or("no server in the answer")?;
    let endpoint = server.get("endpoint").and_then(Value::as_str).ok_or("no server in the answer")?;
    let ping = server.get("pingInterval").and_then(Value::as_u64).unwrap_or(18_000);
    let id = chrono::Utc::now().timestamp_millis();
    Ok((format!("{endpoint}?token={token}&connectId={id}"), Duration::from_millis(ping)))
}

pub fn subscribe(coin: &str) -> Vec<String> {
    let pair = format!("{coin}-USDT");
    [format!("/spotMarket/level2Depth50:{pair}"), format!("/market/match:{pair}")]
        .into_iter()
        .enumerate()
        .map(|(i, topic)| {
            serde_json::json!({ "id": (i + 1).to_string(), "type": "subscribe", "topic": topic, "response": true })
                .to_string()
        })
        .collect()
}

pub fn ping() -> String {
    serde_json::json!({ "id": chrono::Utc::now().timestamp_millis().to_string(), "type": "ping" }).to_string()
}

impl Venue for Kucoin {
    fn source(&self) -> Source {
        Source::Kucoin
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn connect(&self, _coin: &str) -> Connect {
        Connect::KucoinToken
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        if v.get("type").and_then(Value::as_str) != Some("message") {
            return vec![];
        }
        let Some(d) = v.get("data") else { return vec![] };
        let topic = v.get("topic").and_then(Value::as_str).unwrap_or_default();
        if topic.starts_with("/spotMarket/level2Depth") {
            return vec![Event::Snapshot { bids: levels(d.get("bids")), asks: levels(d.get("asks")) }];
        }
        if topic.starts_with("/market/match") {
            // `time` is in nanoseconds; `side` is the taker's.
            let p = (|| {
                Some(Print {
                    price: field(d, "price")?,
                    size: field(d, "size")?,
                    time_ms: (field(d, "time")? / 1e6) as i64,
                    side: taker_side(d.get("side").and_then(Value::as_str)),
                    venue: None,
                })
            })();
            return p.map(|p| vec![Event::Trades(vec![p])]).unwrap_or_default();
        }
        vec![]
    }
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        vec![format!("https://api.kucoin.com/api/v1/market/stats?symbol={coin}-USDT")]
    }
    /// buy = best bid, sell = best ask, changeRate a fraction.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let t = v.get("data").ok_or("not listed here")?;
        ticker(
            field(t, "last"),
            field(t, "buy"),
            field(t, "sell"),
            field(t, "changeRate").map(|f| f * 100.0),
            field(t, "vol"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn token_book_and_trades() {
        let body = r#"{"code":"200000","data":{"token":"abc","instanceServers":[{"endpoint":"wss://ws-api-spot.kucoin.com/","encrypt":true,"protocol":"websocket","pingInterval":18000,"pingTimeout":10000}]}}"#;
        let (url, ping) = bullet(body).unwrap();
        assert!(url.starts_with("wss://ws-api-spot.kucoin.com/?token=abc&connectId="));
        assert_eq!(ping, Duration::from_secs(18));
        assert!(subscribe("BTC")[0].contains("/spotMarket/level2Depth50:BTC-USDT"));

        let book = r#"{"topic":"/spotMarket/level2Depth50:BTC-USDT","type":"message","subject":"level2","data":{"asks":[["95964.3","0.08"]],"bids":[["95964.2","1.35"]],"timestamp":1733124805073}}"#;
        assert_eq!(
            Kucoin.parse(book),
            [Event::Snapshot {
                bids: vec![Level { price: 95964.2, size: 1.35 }],
                asks: vec![Level { price: 95964.3, size: 0.08 }]
            }]
        );
        let m = r#"{"type":"message","topic":"/market/match:BTC-USDT","subject":"trade.l3match","data":{"symbol":"BTC-USDT","side":"buy","type":"match","price":"95964.3","size":"0.01","tradeId":"1","time":"1733124805073123456"}}"#;
        let [Event::Trades(p)] = &Kucoin.parse(m)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms), (Side::Buy, 1733124805073));
        assert!(Kucoin.parse(r#"{"id":"1","type":"pong"}"#).is_empty());
    }

    #[test]
    fn ticker() {
        let body = r#"{"code":"200000","data":{"time":1,"symbol":"BTC-USDT","buy":"100.9","sell":"101.1","changeRate":"-0.02","last":"101","vol":"55"}}"#;
        let t = Kucoin.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.ask), (101.0, Some(101.1)));
        assert!((t.change_pct.unwrap() + 2.0).abs() < 1e-9);
        let none = r#"{"code":"200000","data":{"time":1,"symbol":"NOPE-USDT","buy":null,"sell":null,"last":null}}"#;
        assert!(Kucoin.parse_ticker(&[none.into()]).is_err());
    }
}
