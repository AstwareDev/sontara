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
//! depth.rs (crypto) and stocks.rs (stocks).

use std::collections::BTreeMap;

use serde::Deserialize;

/// How many price levels a side keeps and sends to the screen.
pub const DEPTH: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub price: f64,
    pub size: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// A buyer took a seller's ask: buying pressure.
    Buy,
    /// A seller hit a buyer's bid: selling pressure.
    Sell,
    /// The source doesn't say; the app works it out from the quote.
    Unknown,
}

/// One trade on the tape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Print {
    pub price: f64,
    pub size: f64,
    /// Unix time in milliseconds.
    pub time_ms: i64,
    pub side: Side,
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
                (Some(price), Some(size)) => {
                    Msg::Print(Print { price, size, time_ms: t.t, side: if t.m { Side::Sell } else { Side::Buy } })
                }
                _ => Msg::Other,
            },
            Err(_) => Msg::Other,
        }
    } else {
        Msg::Other
    }
}

// ---------------------------------------------------------------- Coinbase

/// Coinbase: `level2_batch` (no account needed) sends the whole book once,
/// then changes every 50 ms. `matches` sends every trade.
pub fn coinbase_subscribe(symbol: &str) -> String {
    serde_json::json!({
        "type": "subscribe",
        "product_ids": [format!("{symbol}-USD")],
        "channels": ["level2_batch", "matches"],
    })
    .to_string()
}

/// Coinbase sends changes, not whole books, so the book is kept here.
/// Prices are keys: a positive f64's bit pattern sorts like the number,
/// which gives an ordered map without a decimal library.
#[derive(Default)]
pub struct CoinbaseBook {
    bids: BTreeMap<u64, f64>,
    asks: BTreeMap<u64, f64>,
    ready: bool,
}

#[derive(Deserialize)]
struct CbMsg {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    bids: Vec<[String; 2]>,
    #[serde(default)]
    asks: Vec<[String; 2]>,
    #[serde(default)]
    changes: Vec<[String; 3]>,
    price: Option<String>,
    size: Option<String>,
    side: Option<String>,
    time: Option<String>,
}

impl CoinbaseBook {
    /// Applies one message. Returns what changed: the book (after a
    /// snapshot or an update), a trade, or nothing.
    pub fn apply(&mut self, text: &str) -> Msg {
        let Ok(m) = serde_json::from_str::<CbMsg>(text) else { return Msg::Other };
        match m.kind.as_str() {
            "snapshot" => {
                self.bids.clear();
                self.asks.clear();
                for (side, list) in [(true, &m.bids), (false, &m.asks)] {
                    for [p, q] in list {
                        self.set(side, p, q);
                    }
                }
                self.ready = true;
                Msg::Book(self.book())
            }
            "l2update" if self.ready => {
                for [side, p, q] in &m.changes {
                    self.set(side == "buy", p, q);
                }
                Msg::Book(self.book())
            }
            // "side" on a match is the resting (maker) order: a resting
            // sell was taken by a buyer, so the trade is a buy.
            "match" | "last_match" => {
                let (Some(price), Some(size)) = (m.price.as_deref().and_then(num), m.size.as_deref().and_then(num))
                else {
                    return Msg::Other;
                };
                let side = match m.side.as_deref() {
                    Some("sell") => Side::Buy,
                    Some("buy") => Side::Sell,
                    _ => Side::Unknown,
                };
                let time_ms = m
                    .time
                    .as_deref()
                    .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
                    .map(|d| d.timestamp_millis())
                    .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
                Msg::Print(Print { price, size, time_ms, side })
            }
            _ => Msg::Other,
        }
    }

    fn set(&mut self, bid: bool, price: &str, size: &str) {
        let (Some(p), Some(q)) = (num(price), num(size)) else { return };
        if p <= 0.0 {
            return;
        }
        let side = if bid { &mut self.bids } else { &mut self.asks };
        if q > 0.0 {
            side.insert(p.to_bits(), q);
        } else {
            side.remove(&p.to_bits());
        }
    }

    /// The best `DEPTH` levels of each side.
    pub fn book(&self) -> Book {
        let lvl = |(k, v): (&u64, &f64)| Level { price: f64::from_bits(*k), size: *v };
        Book {
            bids: self.bids.iter().rev().take(DEPTH).map(lvl).collect(),
            asks: self.asks.iter().take(DEPTH).map(lvl).collect(),
            full_depth: true,
        }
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
            Msg::Print(Print { price: 96420.20, size: 0.01, time_ms: 1764770000123, side: Side::Buy })
        );
        // The buyer was the maker: a seller hit the bid.
        let sold = trade.replace(r#""m":false"#, r#""m":true"#);
        assert!(matches!(parse_binance(&sold), Msg::Print(Print { side: Side::Sell, .. })));
        assert_eq!(parse_binance(r#"{"result":null,"id":1}"#), Msg::Other);
    }

    #[test]
    fn coinbase_keeps_the_book_in_sync() {
        assert!(coinbase_subscribe("ETH").contains(r#""product_ids":["ETH-USD"]"#));
        let mut cb = CoinbaseBook::default();
        // Updates before the snapshot are ignored.
        assert_eq!(cb.apply(r#"{"type":"l2update","changes":[["buy","1","1"]]}"#), Msg::Other);
        let snap = r#"{"type":"snapshot","product_id":"ETH-USD","bids":[["3600.00","2"],["3599.50","4"]],"asks":[["3600.50","1"],["3601.00","3"]]}"#;
        let Msg::Book(b) = cb.apply(snap) else { panic!() };
        assert_eq!((b.best_bid(), b.best_ask()), (Some(3600.0), Some(3600.5)));

        // A new best bid, the old best ask removed (size 0).
        let upd = r#"{"type":"l2update","product_id":"ETH-USD","time":"2026-12-03T04:00:00Z","changes":[["buy","3600.25","1.5"],["sell","3600.50","0"]]}"#;
        let Msg::Book(b) = cb.apply(upd) else { panic!() };
        assert_eq!(b.bids[0], Level { price: 3600.25, size: 1.5 });
        assert_eq!(b.bids.len(), 3);
        assert_eq!(b.asks, [Level { price: 3601.0, size: 3.0 }]);

        // side is the resting order: a resting sell taken means a buy.
        let m = r#"{"type":"match","trade_id":1,"side":"sell","size":"0.5","price":"3601.00","product_id":"ETH-USD","time":"2026-12-03T04:00:01.500Z"}"#;
        let Msg::Print(p) = cb.apply(m) else { panic!() };
        assert_eq!((p.side, p.size, p.time_ms % 1000), (Side::Buy, 0.5, 500));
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
