//! Crypto exchanges as one family: the same three things from each one,
//! using only their free public market data (no account, no keys).
//!
//! - **Book**: resting buy and sell orders, live over a websocket.
//! - **Trades**: every trade as it happens, on the same connection.
//! - **Ticker**: last price, best bid and ask, 24-hour change and volume,
//!   from a plain web request. The exchange comparison uses these.
//!
//! Each exchange lives in its own file and fills in the `Venue` trait:
//! where to connect, what to send, and how to read what comes back. The
//! connection loop (`run.rs`) and the order book keeping (`LevelBook`
//! below) are shared, so adding an exchange is one small file.
//!
//! Sontara only reads market data. Nothing here can place an order.

pub mod binance;
pub mod bitget;
pub mod bybit;
pub mod coinbase;
pub mod cryptocom;
pub mod gate;
pub mod kraken;
pub mod kucoin;
pub mod mexc;
pub mod okx;
pub mod run;

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::Value;

use super::Source;
use super::book::{Book, DEPTH, Level, Print, Side};

/// Every exchange Sontara reads, in the order the comparison lists them.
pub const ALL: [Source; 10] = [
    Source::Binance,
    Source::Coinbase,
    Source::Kraken,
    Source::Okx,
    Source::Bybit,
    Source::Kucoin,
    Source::Gate,
    Source::Bitget,
    Source::CryptoCom,
    Source::Mexc,
];

/// How to reach an exchange's live book and trades.
pub enum Connect {
    /// A websocket: open the address, send each message, then read.
    Ws {
        url: String,
        subscribe: Vec<String>,
        /// Some exchanges hang up unless they hear from us: what to send
        /// and how often.
        ping: Option<(Duration, String)>,
    },
    /// KuCoin hands out a websocket address and a one-time token from a
    /// web request first (see kucoin.rs).
    KucoinToken,
    /// No websocket we can read (MEXC's is protobuf only): ask for the
    /// book and recent trades over the web every second or so.
    Poll { book: String, trades: String },
}

/// What one websocket message (or one poll) said.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The whole book (or its top part): replaces what we had.
    Snapshot { bids: Vec<Level>, asks: Vec<Level> },
    /// Changed levels only; a size of 0 removes the level.
    Delta { bids: Vec<Level>, asks: Vec<Level> },
    /// Trades, any order.
    Trades(Vec<Print>),
    /// Something to send straight back (Crypto.com's heartbeat).
    Reply(String),
}

/// Price summary for one coin on one exchange.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize)]
pub struct Ticker {
    pub last: f64,
    pub bid: Option<f64>,
    pub ask: Option<f64>,
    /// Change over 24 hours, in percent. Kraken's is since midnight UTC.
    pub change_pct: Option<f64>,
    /// Traded in 24 hours, in the coin.
    pub volume: Option<f64>,
}

/// One exchange. Every method is plain data in, data out, so each one
/// is easy to test with a saved message.
pub trait Venue: Sync {
    fn source(&self) -> Source;
    /// What the coin is priced in here: "USD" or "USDT".
    fn quote(&self) -> &'static str;
    /// How deep a book this exchange's feed keeps. Levels beyond it are
    /// dropped after each change, as the exchange itself does.
    fn keep(&self) -> usize {
        DEPTH
    }
    fn connect(&self, coin: &str) -> Connect;
    /// Reads one message. Unknown messages give nothing.
    fn parse(&self, text: &str) -> Vec<Event>;
    /// Web addresses for the ticker; most need one, Coinbase two.
    fn ticker_urls(&self, coin: &str) -> Vec<String>;
    /// Reads the answers to `ticker_urls`, in the same order.
    fn parse_ticker(&self, bodies: &[String]) -> Result<Ticker, String>;
}

/// The exchange for a source, if it is one.
pub fn venue(source: Source) -> Option<&'static dyn Venue> {
    Some(match source {
        Source::Binance => &binance::Binance,
        Source::Coinbase => &coinbase::Coinbase,
        Source::Kraken => &kraken::Kraken,
        Source::Okx => &okx::Okx,
        Source::Bybit => &bybit::Bybit,
        Source::Kucoin => &kucoin::Kucoin,
        Source::Gate => &gate::Gate,
        Source::Bitget => &bitget::Bitget,
        Source::CryptoCom => &cryptocom::CryptoCom,
        Source::Mexc => &mexc::Mexc,
        Source::Alpaca | Source::Finnhub | Source::Yahoo => return None,
    })
}

/// Finds an exchange by what a person might type: "okx", "gate.io",
/// "crypto.com". Only whole names, so a coin's ticker (GT, CRO, MX) is
/// never mistaken for an exchange.
pub fn find(word: &str) -> Option<Source> {
    let w: String = word.to_ascii_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    Some(match w.as_str() {
        "binance" => Source::Binance,
        "coinbase" => Source::Coinbase,
        "kraken" => Source::Kraken,
        "okx" | "okex" => Source::Okx,
        "bybit" => Source::Bybit,
        "kucoin" => Source::Kucoin,
        "gate" | "gateio" => Source::Gate,
        "bitget" => Source::Bitget,
        "cryptocom" | "cdc" => Source::CryptoCom,
        "mexc" => Source::Mexc,
        _ => return None,
    })
}

/// Three letters per exchange, for tight columns.
pub fn short(source: Source) -> &'static str {
    match source {
        Source::Binance => "BNC",
        Source::Coinbase => "CBS",
        Source::Kraken => "KRK",
        Source::Okx => "OKX",
        Source::Bybit => "BYB",
        Source::Kucoin => "KUC",
        Source::Gate => "GAT",
        Source::Bitget => "BGT",
        Source::CryptoCom => "CDC",
        Source::Mexc => "MXC",
        Source::Alpaca => "ALP",
        Source::Finnhub => "FHB",
        Source::Yahoo => "YAH",
    }
}

// ------------------------------------------------------------ reading helpers

/// A number that may arrive as a string ("96420.1") or a JSON number.
pub(crate) fn num(v: &Value) -> Option<f64> {
    let n = match v {
        Value::String(s) => s.parse().ok()?,
        Value::Number(n) => n.as_f64()?,
        _ => return None,
    };
    n.is_finite().then_some(n)
}

/// A field that may be missing, null, or a number in either form.
pub(crate) fn field(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(num)
}

/// Book levels in any of the shapes exchanges use: `[["price","size"]]`,
/// `[["price","size","orders",...]]` or `[{"price":1.0,"qty":2.0}]`.
/// Zero sizes are kept: in a change they mean "remove this level".
pub(crate) fn levels(v: Option<&Value>) -> Vec<Level> {
    let Some(Value::Array(rows)) = v else { return Vec::new() };
    rows.iter()
        .filter_map(|row| {
            let (p, q) = match row {
                Value::Array(a) => (a.first()?, a.get(1)?),
                Value::Object(o) => (o.get("price")?, o.get("qty").or_else(|| o.get("size"))?),
                _ => return None,
            };
            let (price, size) = (num(p)?, num(q)?);
            (price > 0.0 && size >= 0.0).then_some(Level { price, size })
        })
        .collect()
}

/// "buy"/"Buy"/"BUY" is a buyer who took an ask; "sell" a seller who hit
/// a bid. Used for exchanges that report the taker's side.
pub(crate) fn taker_side(s: Option<&str>) -> Side {
    match s.map(str::to_ascii_lowercase).as_deref() {
        Some("buy" | "b") => Side::Buy,
        Some("sell" | "s") => Side::Sell,
        _ => Side::Unknown,
    }
}

pub(crate) fn json(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok()
}

/// Reads one web answer, saying what went wrong in plain words.
pub(crate) fn body_json(bodies: &[String], i: usize) -> Result<Value, String> {
    let b = bodies.get(i).ok_or("no answer")?;
    serde_json::from_str(b).map_err(|_| "unreadable answer".to_string())
}

/// Builds a ticker from a last price that must be there and the rest.
pub(crate) fn ticker(
    last: Option<f64>,
    bid: Option<f64>,
    ask: Option<f64>,
    change_pct: Option<f64>,
    volume: Option<f64>,
) -> Result<Ticker, String> {
    let last = last.filter(|p| *p > 0.0).ok_or("not listed here")?;
    let pos = |o: Option<f64>| o.filter(|p| *p > 0.0);
    Ok(Ticker { last, bid: pos(bid), ask: pos(ask), change_pct, volume })
}

/// Percent change from an opening price.
pub(crate) fn change_from(last: Option<f64>, open: Option<f64>) -> Option<f64> {
    match (last, open) {
        (Some(l), Some(o)) if o > 0.0 => Some((l - o) / o * 100.0),
        _ => None,
    }
}

// ------------------------------------------------------------ the book

/// A book kept up to date from snapshots and changes. Prices are map keys:
/// a positive f64's bit pattern sorts like the number, so the map stays in
/// price order without a decimal library.
#[derive(Default)]
pub struct LevelBook {
    bids: BTreeMap<u64, f64>,
    asks: BTreeMap<u64, f64>,
    ready: bool,
    keep: usize,
}

impl LevelBook {
    pub fn new(keep: usize) -> Self {
        Self { keep, ..Self::default() }
    }

    /// Applies a snapshot or a change. Returns true when the book changed
    /// and is worth showing. Changes before the first snapshot are ignored.
    pub fn apply(&mut self, e: &Event) -> bool {
        match e {
            Event::Snapshot { bids, asks } => {
                self.bids.clear();
                self.asks.clear();
                self.set(true, bids);
                self.set(false, asks);
                self.ready = true;
            }
            Event::Delta { bids, asks } if self.ready => {
                self.set(true, bids);
                self.set(false, asks);
            }
            _ => return false,
        }
        self.trim();
        true
    }

    fn set(&mut self, bid: bool, levels: &[Level]) {
        let side = if bid { &mut self.bids } else { &mut self.asks };
        for l in levels {
            if l.size > 0.0 {
                side.insert(l.price.to_bits(), l.size);
            } else {
                side.remove(&l.price.to_bits());
            }
        }
    }

    /// Drops levels past the depth the exchange keeps, so a level the
    /// exchange stopped telling us about can't linger at the far end.
    fn trim(&mut self) {
        if self.keep == 0 {
            return;
        }
        while self.bids.len() > self.keep {
            self.bids.pop_first();
        }
        while self.asks.len() > self.keep {
            self.asks.pop_last();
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

/// One book made of several exchanges' books: sizes at the same price add
/// up, and each level remembers which exchanges are in it.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize)]
pub struct Merged {
    pub book: Book,
    /// Per level of `book.bids` / `book.asks`: the exchanges there, as
    /// bits of `ALL` (bit 0 is Binance).
    pub bid_from: Vec<u16>,
    pub ask_from: Vec<u16>,
}

pub fn bit(source: Source) -> u16 {
    ALL.iter().position(|s| *s == source).map_or(0, |i| 1 << i)
}

/// The exchanges in a set of bits, in `ALL` order.
pub fn from_bits(bits: u16) -> impl Iterator<Item = Source> {
    ALL.into_iter().enumerate().filter(move |(i, _)| bits & (1 << i) != 0).map(|(_, s)| s)
}

/// Merges books. Each level keeps its exact price (exchanges use
/// different price steps); the top `DEPTH` of each side are kept.
pub fn merge<'a>(books: impl IntoIterator<Item = (Source, &'a Book)>) -> Merged {
    let mut bids: BTreeMap<u64, (f64, u16)> = BTreeMap::new();
    let mut asks: BTreeMap<u64, (f64, u16)> = BTreeMap::new();
    for (src, b) in books {
        for (side, levels) in [(&mut bids, &b.bids), (&mut asks, &b.asks)] {
            for l in levels {
                let e = side.entry(l.price.to_bits()).or_insert((0.0, 0));
                e.0 += l.size;
                e.1 |= bit(src);
            }
        }
    }
    let lvl = |(k, (size, _)): (&u64, &(f64, u16))| Level { price: f64::from_bits(*k), size: *size };
    Merged {
        book: Book {
            bids: bids.iter().rev().take(DEPTH).map(lvl).collect(),
            asks: asks.iter().take(DEPTH).map(lvl).collect(),
            full_depth: true,
        },
        bid_from: bids.values().rev().take(DEPTH).map(|(_, b)| *b).collect(),
        ask_from: asks.values().take(DEPTH).map(|(_, b)| *b).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn l(price: f64, size: f64) -> Level {
        Level { price, size }
    }

    #[test]
    fn reads_levels_in_every_shape() {
        let v: Value = serde_json::from_str(r#"[["10.5","2"],["10.4","0","1","3"]]"#).unwrap();
        assert_eq!(levels(Some(&v)), [l(10.5, 2.0), l(10.4, 0.0)]);
        let v: Value = serde_json::from_str(r#"[{"price":10.5,"qty":2.25}]"#).unwrap();
        assert_eq!(levels(Some(&v)), [l(10.5, 2.25)]);
        assert!(levels(None).is_empty());
    }

    #[test]
    fn book_follows_snapshots_and_changes() {
        let mut b = LevelBook::new(3);
        assert!(!b.apply(&Event::Delta { bids: vec![l(1.0, 1.0)], asks: vec![] }), "no snapshot yet");
        b.apply(&Event::Snapshot { bids: vec![l(10.0, 1.0), l(9.0, 1.0)], asks: vec![l(11.0, 1.0)] });
        b.apply(&Event::Delta { bids: vec![l(10.5, 2.0), l(9.0, 0.0), l(8.0, 1.0), l(7.0, 1.0)], asks: vec![] });
        let book = b.book();
        // 9 removed; 7 trimmed past the three levels kept.
        assert_eq!(book.bids, [l(10.5, 2.0), l(10.0, 1.0), l(8.0, 1.0)]);
        assert_eq!(book.asks, [l(11.0, 1.0)]);
    }

    #[test]
    fn merging_adds_sizes_and_remembers_exchanges() {
        let a = Book { bids: vec![l(100.0, 1.0), l(99.0, 1.0)], asks: vec![l(101.0, 1.0)], full_depth: true };
        let b = Book { bids: vec![l(100.0, 2.0)], asks: vec![l(100.5, 3.0)], full_depth: true };
        let m = merge([(Source::Kraken, &a), (Source::Okx, &b)]);
        assert_eq!(m.book.bids, [l(100.0, 3.0), l(99.0, 1.0)]);
        assert_eq!(m.book.asks, [l(100.5, 3.0), l(101.0, 1.0)]);
        assert_eq!(from_bits(m.bid_from[0]).collect::<Vec<_>>(), [Source::Kraken, Source::Okx]);
        assert_eq!(from_bits(m.ask_from[0]).collect::<Vec<_>>(), [Source::Okx]);
    }

    #[test]
    fn exchange_names_people_type() {
        assert_eq!(find("Gate.io"), Some(Source::Gate));
        assert_eq!(find("crypto.com"), Some(Source::CryptoCom));
        assert_eq!(find("OKX"), Some(Source::Okx));
        assert_eq!(find("nasdaq"), None);
        for s in ALL {
            assert_eq!(venue(s).map(|v| v.source()), Some(s));
            assert_eq!(find(s.name()), Some(s), "{}", s.name());
        }
    }
}
