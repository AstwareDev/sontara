//! A placeholder price, shown (marked ·) only until a feed sends the real
//! one, so the screen never sits empty while it connects.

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

fn hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}
