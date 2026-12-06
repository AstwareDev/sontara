//! Order book and trade prints: the "who wants to buy, who wants to sell"
//! panel under the chart.
//!
//! Two kinds of data, from whichever source is live:
//! - The **book**: resting orders waiting to trade. Bids are buyers (best,
//!   highest price first), asks are sellers (best, lowest price first).
//!   Crypto exchanges publish many levels of this for free. For US stocks
//!   the free feeds only give the best bid and best ask on one exchange
//!   (IEX), so the book has one level a side and says so on screen.
//! - **Prints** (time and sales): trades that just happened, with the side
//!   that started them when the source says so. A buyer paying the ask is
//!   a buy; a seller hitting the bid is a sell.
//!
//! This file only turns messages into these types. The connections live in
//! depth.rs and venues/ (crypto) and stocks.rs (stocks).

use serde::Deserialize;

/// How many price levels a side keeps and sends to the screen.
pub const DEPTH: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Level {
    pub price: f64,
    pub size: f64,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Book {
    /// Buyers, best (highest) first.
    pub bids: Vec<Level>,
    /// Sellers, best (lowest) first.
    pub asks: Vec<Level>,
    /// False when the source only gives the best bid and ask (US stocks on
    /// free feeds), so the screen doesn't pretend to show depth.
    pub full_depth: bool,
}

impl Book {
    pub fn best_bid(&self) -> Option<f64> {
        self.bids.first().map(|l| l.price)
    }
    pub fn best_ask(&self) -> Option<f64> {
        self.asks.first().map(|l| l.price)
    }
}

/// Which side started a trade.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Side {
    /// A buyer took a seller's ask: buying pressure.
    Buy,
    /// A seller hit a buyer's bid: selling pressure.
    Sell,
    /// The source doesn't say; the app works it out from the quote.
    Unknown,
}

/// One trade on the tape.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Print {
    pub price: f64,
    pub size: f64,
    /// Unix time in milliseconds.
    pub time_ms: i64,
    pub side: Side,
    /// The exchange it happened on, when trades from several are mixed.
    pub venue: Option<crate::data::Source>,
}

/// Guesses the side of a trade whose source doesn't say: at or above the
/// ask is a buy, at or below the bid a sell. Between the two, compare with
/// the trade before (an uptick is a buy). This is the usual "quote rule,
/// then tick rule" used on stock tapes.
pub fn classify(price: f64, book: Option<&Book>, previous: Option<f64>) -> Side {
    if let Some(b) = book {
        if b.best_ask().is_some_and(|a| price >= a) {
            return Side::Buy;
        }
        if b.best_bid().is_some_and(|bid| price <= bid) {
            return Side::Sell;
        }
    }
    match previous {
        Some(p) if price > p => Side::Buy,
        Some(p) if price < p => Side::Sell,
        _ => Side::Unknown,
    }
}

fn num(s: &str) -> Option<f64> {
    s.parse().ok().filter(|v: &f64| v.is_finite())
}

fn levels(raw: &[[String; 2]]) -> Vec<Level> {
    raw.iter()
        .filter_map(|[p, q]| Some(Level { price: num(p)?, size: num(q)? }))
        .filter(|l| l.size > 0.0)
        .take(DEPTH)
        .collect()
}

// ---------------------------------------------------------------- Binance

/// Binance: one combined stream with the top 20 levels ten times a second
/// (already sorted, nothing to keep in sync) and every trade.
pub fn binance_url(symbol: &str) -> String {
    let s = symbol.to_ascii_lowercase();
    format!("wss://stream.binance.com:9443/stream?streams={s}usdt@depth20@100ms/{s}usdt@aggTrade")
}

#[derive(Debug, PartialEq)]
pub enum Msg {
    Book(Book),
    Print(Print),
    Other,
}

#[derive(Deserialize)]
struct BinanceEnvelope {
    stream: String,
    data: serde_json::Value,
}

#[derive(Deserialize)]
struct BinanceDepth {
    bids: Vec<[String; 2]>,
    asks: Vec<[String; 2]>,
}

/// Binance's aggregated trade: p price, q quantity, T time (ms), and m,
/// "the buyer was the maker": true means a seller hit the bid.
#[derive(Deserialize)]
struct BinanceTrade {
    p: String,
    q: String,
    #[serde(rename = "T")]
    t: i64,
    m: bool,
}

pub fn parse_binance(text: &str) -> Msg {
    let Ok(env) = serde_json::from_str::<BinanceEnvelope>(text) else { return Msg::Other };
    if env.stream.contains("@depth") {
        match serde_json::from_value::<BinanceDepth>(env.data) {
            Ok(d) => Msg::Book(Book { bids: levels(&d.bids), asks: levels(&d.asks), full_depth: true }),
            Err(_) => Msg::Other,
        }
    } else if env.stream.ends_with("@aggTrade") {
        match serde_json::from_value::<BinanceTrade>(env.data) {
            Ok(t) => match (num(&t.p), num(&t.q)) {
                (Some(price), Some(size)) => Msg::Print(Print {
                    price,
                    size,
                    time_ms: t.t,
                    side: if t.m { Side::Sell } else { Side::Buy },
                    venue: None,
                }),
                _ => Msg::Other,
            },
            Err(_) => Msg::Other,
        }
    } else {
        Msg::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binance_depth_and_trades() {
        assert_eq!(
            binance_url("BTC"),
            "wss://stream.binance.com:9443/stream?streams=btcusdt@depth20@100ms/btcusdt@aggTrade"
        );
        let depth = r#"{"stream":"btcusdt@depth20@100ms","data":{"lastUpdateId":1,"bids":[["96420.10","0.5"],["96420.00","0"],["96419.90","1.25"]],"asks":[["96420.20","0.75"]]}}"#;
        let Msg::Book(b) = parse_binance(depth) else { panic!("not a book") };
        // Empty levels are dropped.
        assert_eq!(b.bids, [Level { price: 96420.10, size: 0.5 }, Level { price: 96419.90, size: 1.25 }]);
        assert_eq!(b.best_ask(), Some(96420.20));
        assert!(b.full_depth);

        let trade = r#"{"stream":"btcusdt@aggTrade","data":{"e":"aggTrade","s":"BTCUSDT","p":"96420.20","q":"0.010","T":1764770000123,"m":false}}"#;
        assert_eq!(
            parse_binance(trade),
            Msg::Print(Print { price: 96420.20, size: 0.01, time_ms: 1764770000123, side: Side::Buy, venue: None })
        );
        // The buyer was the maker: a seller hit the bid.
        let sold = trade.replace(r#""m":false"#, r#""m":true"#);
        assert!(matches!(parse_binance(&sold), Msg::Print(Print { side: Side::Sell, .. })));
        assert_eq!(parse_binance(r#"{"result":null,"id":1}"#), Msg::Other);
    }

    #[test]
    fn sides_from_quote_then_tick() {
        let book = Book {
            bids: vec![Level { price: 10.0, size: 1.0 }],
            asks: vec![Level { price: 10.1, size: 1.0 }],
            full_depth: false,
        };
        assert_eq!(classify(10.1, Some(&book), None), Side::Buy);
        assert_eq!(classify(10.0, Some(&book), None), Side::Sell);
        assert_eq!(classify(10.05, Some(&book), Some(10.02)), Side::Buy);
        assert_eq!(classify(10.05, Some(&book), Some(10.05)), Side::Unknown);
        assert_eq!(classify(10.05, None, Some(10.08)), Side::Sell);
    }
}
