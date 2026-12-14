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
        // Roughly where they trade, so a placeholder never looks absurd.
        "GC=F" => 3_700.0,
        "SI=F" => 43.0,
        "PL=F" => 1_280.0,
        "PA=F" => 900.0,
        "HG=F" => 5.4,
        "DX-Y.NYB" => 105.0,
        "EURUSD=X" => 1.08,
        "GBPUSD=X" => 1.29,
        "USDJPY=X" => 161.0,
        "USDCHF=X" => 0.86,
        "AUDUSD=X" => 0.65,
        "USDCAD=X" => 1.44,
        "NZDUSD=X" => 0.54,
        s if crate::data::fx::is_fx(s) => 1.0,
        _ => 20.0 + (h % 50_000) as f64 / 100.0,
    };
    // Currencies and metals move a fraction of what stocks do in a day.
    let spread = if crate::data::fx::is_fx(symbol) { 100 } else { 800 };
    let change_pct = ((h / 7) % spread) as f64 / 100.0 - spread as f64 / 200.0;
    Quote { price, change_pct }
}

fn hash(s: &str) -> u64 {
    s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}
