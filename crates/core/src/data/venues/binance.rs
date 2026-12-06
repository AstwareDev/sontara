//! Binance: the top 20 levels ten times a second and every trade, on one
//! public stream. binance.com refuses some countries (notably the US).

use super::{Connect, Event, Ticker, Venue, body_json, field, ticker};
use crate::data::Source;
use crate::data::book::{self, Msg};

pub struct Binance;

impl Venue for Binance {
    fn source(&self) -> Source {
        Source::Binance
    }
    fn quote(&self) -> &'static str {
        "USDT"
    }
    fn connect(&self, coin: &str) -> Connect {
        Connect::Ws { url: book::binance_url(coin), subscribe: vec![], ping: None }
    }
    fn parse(&self, text: &str) -> Vec<Event> {
        match book::parse_binance(text) {
            Msg::Book(b) => vec![Event::Snapshot { bids: b.bids, asks: b.asks }],
            Msg::Print(p) => vec![Event::Trades(vec![p])],
            Msg::Other => vec![],
        }
    }
    fn ticker_urls(&self, coin: &str) -> Vec<String> {
        vec![format!("https://api.binance.com/api/v3/ticker/24hr?symbol={coin}USDT")]
    }
    /// `priceChangePercent` is already in percent here.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String> {
        let v = body_json(bodies, 0)?;
        ticker(
            field(&v, "lastPrice"),
            field(&v, "bidPrice"),
            field(&v, "askPrice"),
            field(&v, "priceChangePercent"),
            field(&v, "volume"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticker() {
        let t = Binance
            .parse_ticker(&[r#"{"symbol":"BTCUSDT","lastPrice":"96420.1","bidPrice":"96420.0","askPrice":"96420.2","priceChangePercent":"1.85","volume":"12000.5"}"#.into()])
            .unwrap();
        assert_eq!((t.last, t.bid, t.change_pct), (96420.1, Some(96420.0), Some(1.85)));
        assert!(Binance.parse_ticker(&[r#"{"code":-1121,"msg":"Invalid symbol."}"#.into()]).is_err());
    }
}
