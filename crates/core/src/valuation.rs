//! Benjamin Graham's value per share, and where the price crossed it.
//!
//!   value = EPS × (8.5 + 2g) × 4.4 ÷ Y
//!
//! - EPS: earnings per share over the last 12 months
//! - g: expected yearly growth in percent (here the past five years',
//!   kept between 0 and 15, as Graham advised against trusting more)
//! - 8.5: the price-to-earnings ratio Graham gave a company with no growth
//! - 4.4: the AAA corporate bond yield when he wrote it (1962)
//! - Y: today's AAA corporate bond yield, in percent
//!
//! On the chart it is a line the price can be above (dearer than the
//! value) or below (cheaper: Graham's "margin of safety").

use crate::data::history::Candle;
use crate::studies::{Signal, Tone};

/// Graham's value, or `None` when earnings aren't positive.
pub fn graham(eps: f64, growth: f64, bond_yield: f64) -> Option<f64> {
    (eps > 0.0 && bond_yield > 0.0 && growth.is_finite()).then(|| eps * (8.5 + 2.0 * growth) * 4.4 / bond_yield)
}

/// The growth figure Graham would accept.
pub fn clamp_growth(g: f64) -> f64 {
    g.clamp(0.0, 15.0)
}

/// Graham's 1962 bond yield, used when today's can't be read.
pub const GRAHAM_YIELD: f64 = 4.4;

/// A close on the other side of the value from the close before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct Cross {
    pub at: usize,
    /// True when the price went from below the value to above it.
    pub up: bool,
}

/// Every bar whose close crossed the value.
pub fn crosses(candles: &[Candle], value: f64) -> Vec<Cross> {
    candles
        .windows(2)
        .enumerate()
        .filter_map(|(i, w)| {
            let (a, b) = (w[0].c >= value, w[1].c >= value);
            (a != b).then_some(Cross { at: i + 1, up: b })
        })
        .collect()
}

/// One reading for Key stats: how far the price is from the value, and
/// when it last crossed.
pub fn signal(candles: &[Candle], value: f64, when: impl Fn(usize) -> String) -> Option<Signal> {
    let price = candles.last()?.c;
    let gap = (price / value - 1.0) * 100.0;
    let side = if gap >= 0.0 {
        format!("price {gap:.0}% above the value {value:.2}")
    } else {
        format!("price {:.0}% below the value {value:.2} (margin of safety)", -gap)
    };
    let text = match crosses(candles, value).last() {
        Some(c) => format!("{side}; crossed {} on {}", if c.up { "above" } else { "below" }, when(c.at)),
        None => side,
    };
    let tone = if gap <= 0.0 {
        Tone::Good
    } else if gap > 50.0 {
        Tone::Bad
    } else {
        Tone::Neutral
    };
    Some(Signal { name: "Graham", text, tone })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formula() {
        // EPS 6, 10% growth, 4.4% yield: 6 × 28.5 = 171.
        assert!((graham(6.0, 10.0, 4.4).unwrap() - 171.0).abs() < 1e-9);
        assert_eq!(graham(-1.0, 10.0, 4.4), None);
        assert_eq!(clamp_growth(40.0), 15.0);
    }

    #[test]
    fn crosses_and_reading() {
        let c: Vec<Candle> =
            [90.0, 95.0, 105.0, 110.0, 98.0].iter().enumerate().map(|(i, p)| Candle::flat(i as i64, *p)).collect();
        let x = crosses(&c, 100.0);
        assert_eq!(x, [Cross { at: 2, up: true }, Cross { at: 4, up: false }]);
        let s = signal(&c, 100.0, |i| format!("bar {i}")).unwrap();
        assert_eq!(s.text, "price 2% below the value 100.00 (margin of safety); crossed below on bar 4");
        assert_eq!(s.tone, Tone::Good);
    }
}
