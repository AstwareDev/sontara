//! MEXC: its websocket now sends protobuf only, so Sontara asks the web
//! API for the top 20 levels and the latest trades about once a second.

use serde_json::Value;

use super::{Connect, Event, Ticker, Venue, body_json, field, json, levels, ticker};
use crate::data::Source;
use crate::data::book::{Print, Side};

pub struct Mexc;

const API: &str = "https://api.mexc.com/api/v3";

impl Venue for Mexc {
    fn source(&self) -> Source {
        Source::Mexc
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn connect(&self, coin: &str) -> Connect {
        Connect::Poll {
            book: format!("{API}/depth?symbol={coin}USDT&limit=20"),
            trades: format!("{API}/trades?symbol={coin}USDT&limit=30"),
        }
    }
    /// A book answer is an object with bids and asks; a trades answer is a
    /// list. isBuyerMaker true means a seller hit the bid.
    fn parse(&self, text: &str) -> Vec<Event> {
        match json(text) {
            Some(v @ Value::Object(_)) if v.get("bids").is_some() => {
                vec![Event::Snapshot { bids: levels(v.get("bids")), asks: levels(v.get("asks")) }]
            }
            Some(Value::Array(list)) => {
                let prints: Vec<Print> = list
                    .iter()
                    .filter_map(|d| {
                        Some(Print {
                            price: field(d, "price")?,
                            size: field(d, "qty")?,
                            time_ms: field(d, "time")? as i64,
                            side: match d.get("isBuyerMaker").and_then(Value::as_bool) {
                                Some(true) => Side::Sell,
                                Some(false) => Side::Buy,
                                None => Side::Unknown,
                            },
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
        vec![format!("{API}/ticker/24hr?symbol={coin}USDT")]
    }
    /// Unlike Binance, MEXC's `priceChangePercent` is a fraction.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        ticker(
            field(&v, "lastPrice"),
            field(&v, "bidPrice"),
            field(&v, "askPrice"),
            field(&v, "priceChangePercent").map(|f| f * 100.0),
            field(&v, "volume"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn book_and_trades_from_the_web_api() {
        let book = r#"{"lastUpdateId":1,"bids":[["96000.1","0.5"]],"asks":[["96000.2","1"]]}"#;
        assert!(matches!(&Mexc.parse(book)[..], [Event::Snapshot { .. }]));
        let trades = r#"[{"id":null,"price":"96000.2","qty":"0.01","quoteQty":"960","time":1765000000000,"isBuyerMaker":true,"isBestMatch":true}]"#;
        let [Event::Trades(p)] = &Mexc.parse(trades)[..] else { panic!() };
        assert_eq!(p[0].side, Side::Sell);
    }

    #[test]
    fn ticker_change_is_a_fraction() {
        let body = r#"{"symbol":"BTCUSDT","priceChange":"184.34","priceChangePercent":"0.00400048","lastPrice":"46263.71","bidPrice":"46260.38","askPrice":"46260.41","volume":"2322.37"}"#;
        let t = Mexc.parse_ticker(&[body.into()]).unwrap();
        assert!((t.change_pct.unwrap() - 0.400048).abs() < 1e-9);
        assert!(Mexc.parse_ticker(&[r#"{"code":-1121,"msg":"Invalid symbol."}"#.into()]).is_err());
    }
}
