//! Gate.io: the top 20 levels (a whole snapshot every 100 ms) and every
//! trade on the v4 websocket. Each request carries the time in seconds.

use std::time::Duration;

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, taker_side, ticker};
use crate::data::Source;
use crate::data::book::Print;

pub struct Gate;

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Venue for Gate {
    fn source(&self) -> Source {
        Source::Gate
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn connect(&self, coin: &str) -> Connect {
        let pair = format!("{coin}_USDT");
        let book = serde_json::json!({
            "time": now(), "channel": "spot.order_book", "event": "subscribe", "payload": [pair, "20", "100ms"],
        });
        let trades = serde_json::json!({
            "time": now(), "channel": "spot.trades", "event": "subscribe", "payload": [pair],
        });
        Connect::Ws {
            url: "wss://api.gateio.ws/ws/v4/".into(),
            subscribe: vec![book.to_string(), trades.to_string()],
            ping: Some((Duration::from_secs(20), r#"{"channel":"spot.ping"}"#.into())),
        }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        let Some(v) = json(text) else { return vec![] };
        if v.get("event").and_then(Value::as_str) != Some("update") {
            return vec![];
        }
        let Some(r) = v.get("result") else { return vec![] };
        match v.get("channel").and_then(Value::as_str) {
            Some("spot.order_book") => {
                vec![Event::Snapshot { bids: levels(r.get("bids")), asks: levels(r.get("asks")) }]
            }
            Some("spot.trades") => {
                // create_time_ms is a string with a fraction: "1606292218213.4578".
                let p = (|| {
                    Some(Print {
                        price: field(r, "price")?,
                        size: field(r, "amount")?,
                        time_ms: field(r, "create_time_ms")? as i64,
                        side: taker_side(r.get("side").and_then(Value::as_str)),
                        venue: None,
                    })
                })();
                p.map(|p| vec![Event::Trades(vec![p])]).unwrap_or_default()
            }
            _ => vec![],
        }
    }
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        vec![format!("https://api.gateio.ws/api/v4/spot/tickers?currency_pair={coin}_USDT")]
    }
    /// `change_percentage` is already in percent.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        let Some(t) = v.get(0) else { return Err("not listed here".into()) };
        ticker(
            field(t, "last"),
            field(t, "highest_bid"),
            field(t, "lowest_ask"),
            field(t, "change_percentage"),
            field(t, "base_volume"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn book_and_trades() {
        let book = r#"{"time":1606295412,"time_ms":1606295412213,"channel":"spot.order_book","event":"update","result":{"t":1606295412123,"lastUpdateId":48791820,"s":"BTC_USDT","bids":[["19079.55","0.0195"]],"asks":[["19080.24","0.1638"]]}}"#;
        assert_eq!(
            Gate.parse(book),
            [Event::Snapshot {
                bids: vec![Level { price: 19079.55, size: 0.0195 }],
                asks: vec![Level { price: 19080.24, size: 0.1638 }]
            }]
        );
        let trade = r#"{"time":1606292218,"time_ms":1606292218231,"channel":"spot.trades","event":"update","result":{"id":309143071,"create_time":1606292218,"create_time_ms":"1606292218213.4578","side":"sell","currency_pair":"GT_USDT","amount":"16.47","price":"0.4705"}}"#;
        let [Event::Trades(p)] = &Gate.parse(trade)[..] else { panic!() };
        assert_eq!((p[0].side, p[0].time_ms, p[0].size), (Side::Sell, 1606292218213, 16.47));
        assert!(
            Gate.parse(r#"{"time":1,"channel":"spot.order_book","event":"subscribe","result":{"status":"success"}}"#)
                .is_empty()
        );
    }

    #[test]
    fn ticker() {
        let body = r#"[{"currency_pair":"BTC_USDT","last":"101","lowest_ask":"101.1","highest_bid":"100.9","change_percentage":"-8.91","base_volume":"656"}]"#;
        let t = Gate.parse_ticker(&[body.into()]).unwrap();
        assert_eq!((t.last, t.change_pct, t.volume), (101.0, Some(-8.91), Some(656.0)));
        assert!(Gate.parse_ticker(&[r#"{"label":"INVALID_CURRENCY_PAIR","message":"x"}"#.into()]).is_err());
    }
}
