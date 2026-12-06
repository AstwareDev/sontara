//! Crypto.com Exchange: `book.{pair}.50` as a snapshot then changes every
//! 100 ms, and `trade.{pair}`. The server sends a heartbeat every 30
//! seconds that must be answered within 5, or it hangs up.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct CryptoCom;

/// Crypto.com asks clients to wait a second after connecting before
/// subscribing (its rate limit counts from the second the connection opened).
pub const SETTLE: Duration = Duration::from_secs(1);

impl Venue for CryptoCom {
    fn source(&self) -> Source {
        Source::CryptoCom
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn keep(&self) -> usize {
        50
    }
    fn connect(&self, coin: &str) -> Connect {
        let pair = format!("{coin}_USDT");
        let nonce = chrono::Utc::now().timestamp_millis();
        let book = serde_json::json!({
            "id": 1,
            "method": "subscribe",
            "params": {
                "channels": [format!("book.{pair}.50")],
                "book_subscription_type": "SNAPSHOT_AND_UPDATE",
                "book_update_frequency": 100,
            },
            "nonce": nonce,
        });
        let trades = serde_json::json!({
            "id": 2, "method": "subscribe", "params": { "channels": [format!("trade.{pair}")] }, "nonce": nonce,
        });
        Connect::Ws {
            url: "wss://stream.crypto.com/exchange/v1/market".into(),
            subscribe: vec![book.to_string(), trades.to_string()],
            ping: None,
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        if v.get("method").and_then(Value::as_str) == Some("public/heartbeat") {
            let id = v.get("id").cloned().unwrap_or(Value::Null);
            return vec![Event::Reply(
                serde_json::json!({ "id": id, "method": "public/respond-heartbeat" }).to_string(),
            )];
        }
        let Some(r) = v.get("result") else { return vec![] };
        let data = r.get("data").and_then(Value::as_array);
        match r.get("channel").and_then(Value::as_str) {
            Some("book") => data
                .into_iter()
                .flatten()
                .map(|d| Event::Snapshot { bids: levels(d.get("bids")), asks: levels(d.get("asks")) })
                .collect(),
            Some("book.update") => data
                .into_iter()
                .flatten()
                .filter_map(|d| d.get("update"))
                .map(|u| Event::Delta { bids: levels(u.get("bids")), asks: levels(u.get("asks")) })
                .collect(),
            // s is the taker's side.
            Some("trade") => {
                let prints: Vec<Print> = data
                    .into_iter()
                    .flatten()
                    .filter_map(|d| {
                        Some(Print {
                            price: field(d, "p")?,
                            size: field(d, "q")?,
                            time_ms: field(d, "t")? as i64,
                            side: taker_side(d.get("s").and_then(Value::as_str)),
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
        vec![format!("https://api.crypto.com/exchange/v1/public/get-tickers?instrument_name={coin}_USDT")]
    }
    /// a = last trade, b = best bid, k = best ask, c = 24h change as a
    /// fraction, v = 24h volume.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let Some(t) = v.get("result").and_then(|r| r.get("data")).and_then(|d| d.get(0)) else {
            return Err("not listed here".into());
        };
        ticker(field(t, "a"), field(t, "b"), field(t, "k"), field(t, "c").map(|f| f * 100.0), field(t, "v"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn heartbeat_book_and_trades() {
        let hb = r#"{"id":1587523073344,"method":"public/heartbeat","code":0}"#;
        assert_eq!(
            CryptoCom.parse(hb),
            [Event::Reply(r#"{"id":1587523073344,"method":"public/respond-heartbeat"}"#.into())]
        );
        let snap = r#"{"id":-1,"method":"subscribe","code":0,"result":{"instrument_name":"BTC_USDT","subscription":"book.BTC_USDT.50","channel":"book","depth":50,"data":[{"asks":[["50126.0","0.4","2"]],"bids":[["50113.5","0.4","3"]],"t":1,"u":1}]}}"#;
        assert_eq!(
            CryptoCom.parse(snap),
            [Event::Snapshot {
                bids: vec![Level { price: 50113.5, size: 0.4 }],
                asks: vec![Level { price: 50126.0, size: 0.4 }]
            }]
        );
        let upd = r#"{"id":-1,"method":"subscribe","code":0,"result":{"instrument_name":"BTC_USDT","subscription":"book.BTC_USDT.50","channel":"book.update","depth":50,"data":[{"update":{"asks":[["50126.000000","0","0"]],"bids":[["50097.0","0.252","1"]]},"t":2,"u":2,"pu":1}]}}"#;
        assert!(matches!(&CryptoCom.parse(upd)[..], [Event::Delta { asks, .. }] if asks[0].size == 0.0));
        let trade = r#"{"id":1,"method":"subscribe","code":0,"result":{"instrument_name":"BTC_USDT","subscription":"trade.BTC_USDT","channel":"trade","data":[{"d":"2030407068","t":1613581138462,"p":"51327.5","q":"0.0001","s":"SELL","i":"BTC_USDT"}]}}"#;
        let [Event::Trades(p)] = &CryptoCom.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms), (Side::Sell, 1613581138462));
    }

    #[test]
    fn ticker() {
        let body = r#"{"id":-1,"method":"public/get-tickers","code":0,"result":{"data":[{"i":"BTC_USDT","h":"102","l":"99","a":"101","v":"10","vv":"1010","c":"0.0236","b":"100.9","k":"101.1","t":1}]}}"#;
        let t = CryptoCom.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.bid, t.ask), (101.0, Some(100.9), Some(101.1)));
        assert!((t.change_pct.unwrap() - 2.36).abs() < 1e-9);
    }
}
