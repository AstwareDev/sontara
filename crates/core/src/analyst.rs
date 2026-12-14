//! What an assistant reads about a chart.
//!
//! The MCP server (see `mcp`) gives these to whatever AI client is connected:
//! `dossier` is the text it reads (daily candles, the readings of every chart
//! theory, Graham's value). Nothing here predicts anything: it only states
//! what the chart shows.

use crate::data::history::Candle;
use crate::{studies, theories};

/// The text an assistant reads about a ticker: moves, theory readings and
/// the latest daily candles. `candles` are daily, oldest first.
pub fn dossier(symbol: &str, candles: &[Candle], graham: Option<f64>, note: Option<&str>) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let date =
        |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let Some(last) = candles.last() else { return s };
    let _ = writeln!(s, "Ticker: {symbol}{}", note.map(|n| format!(" ({n})")).unwrap_or_default());
    let _ = writeln!(s, "Latest daily bar: {}. Last close: {}.\n", date(last.t), fmt(last.c));

    let closes: Vec<f64> = candles.iter().map(|c| c.c).collect();
    let back = |n: usize| closes.len().checked_sub(n + 1).map(|i| (last.c / closes[i] - 1.0) * 100.0);
    let mut moves = Vec::new();
    for (name, n) in [("5d", 5), ("1m", 21), ("3m", 63), ("1y", 252)] {
        if let Some(p) = back(n) {
            moves.push(format!("{name} {p:+.1}%"));
        }
    }
    let year = &candles[candles.len().saturating_sub(252)..];
    let (hi, lo) = year.iter().fold((f64::MIN, f64::MAX), |(h, l), c| (h.max(c.h), l.min(c.l)));
    let _ = writeln!(s, "Moves: {}. 52-week range {} to {}.", moves.join(", "), fmt(lo), fmt(hi));
    if let Some(sigma) = daily_move(candles) {
        let _ = writeln!(s, "Typical daily move (close to close): {:.2}%.", sigma * 100.0);
    }
    if let Some(g) = graham {
        let _ =
            writeln!(s, "Graham value per share: {} (price is {:+.0}% from it).", fmt(g), (last.c / g - 1.0) * 100.0);
    }

    let _ = writeln!(s, "\nChart theory readings:");
    let when = |i: usize| date(candles[i].t);
    for sig in studies::signals(candles, when) {
        let _ = writeln!(s, "- {}: {}", sig.name, sig.text);
    }
    for sig in theories::signals(candles) {
        let _ = writeln!(s, "- {}: {}", sig.name, sig.text);
    }
    if let Some(o) = studies::outlook(candles, &studies::darvas(candles)) {
        let _ = writeln!(s, "- Projected boxes: {}", o.text);
    }

    let _ = writeln!(s, "\nLast 40 daily candles (date open high low close volume):");
    for c in &candles[candles.len().saturating_sub(40)..] {
        let _ = writeln!(s, "{} {} {} {} {} {}", date(c.t), fmt(c.o), fmt(c.h), fmt(c.l), fmt(c.c), short(c.v));
    }
    s
}

pub fn fmt(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("{v:.2}")
    } else if v.abs() >= 10.0 {
        format!("{v:.3}")
    } else if v.abs() >= 1.0 {
        // Four, so a currency pair reads 1.0791 and not 1.079.
        format!("{v:.4}")
    } else {
        format!("{v:.5}")
    }
}

pub fn short(v: f64) -> String {
    if v >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// Standard deviation of daily close-to-close returns over the last 60 bars.
pub fn daily_move(candles: &[Candle]) -> Option<f64> {
    let tail = &candles[candles.len().saturating_sub(61)..];
    let r: Vec<f64> = tail.windows(2).filter(|w| w[0].c > 0.0).map(|w| w[1].c / w[0].c - 1.0).collect();
    if r.len() < 5 {
        return None;
    }
    let mean = r.iter().sum::<f64>() / r.len() as f64;
    Some((r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / r.len() as f64).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(n: usize) -> Vec<Candle> {
        // 2026-01-05 is a Monday.
        (0..n)
            .map(|i| {
                let c = 100.0 + (i as f64 * 0.7).sin() * 3.0 + i as f64 * 0.1;
                Candle { t: 1_767_571_200 + i as i64 * 86_400, o: c - 0.4, h: c + 1.0, l: c - 1.0, c, v: 1e6 }
            })
            .collect()
    }

    #[test]
    fn the_dossier_carries_the_chart() {
        let c = candles(80);
        let d = dossier("TEST", &c, Some(90.0), None);
        assert!(d.contains("Ticker: TEST") && d.contains("Graham value"));
        assert!(d.contains("Darvas") && d.contains("Last 40 daily candles"));
    }
}
