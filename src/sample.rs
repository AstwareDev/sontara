//! Placeholder market data so the screens can be built and tried before
//! real providers are wired in (Step 3). Everything here is fake and the
//! UI labels it "sample data". This module is deleted once live data lands.

pub struct Quote {
    pub price: f64,
    pub change_pct: f64,
}

/// A stable fake price for any ticker, derived from its letters.
pub fn quote(symbol: &str) -> Quote {
    let h = hash(symbol);
    let price = match symbol {
        "BTC" => 96_420.0,
        "ETH" => 3_612.0,
        _ => 20.0 + (h % 50_000) as f64 / 100.0,
    };
    let change_pct = ((h / 7) % 800) as f64 / 100.0 - 4.0;
    Quote { price, change_pct }
}

pub const NEWS: &[(&str, &str)] = &[
    ("09:42", "Chipmakers lead early gains"),
    ("09:31", "Oil slips as supply rises"),
    ("09:15", "Retail sales beat forecasts"),
    ("08:58", "Bitcoin holds above 95k"),
    ("08:40", "Treasury yields edge lower"),
    ("08:12", "Airline stocks rally on demand"),
];

pub const MOVERS: &[(&str, f64)] = &[("SMCI", 11.2), ("PLTR", 7.8), ("COIN", 6.1), ("INTC", -4.9), ("BA", -3.6)];

fn hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}
