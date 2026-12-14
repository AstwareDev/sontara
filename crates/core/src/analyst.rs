//! What an assistant reads about a chart.
//!
//! The MCP server (see `mcp`) gives these to whatever AI client is connected:
//! `dossier` is the text it reads (daily candles, the readings of every chart
//! theory, Graham's value). Nothing here predicts anything: it only states
//! what the chart shows.

use crate::data::history::Candle;
use crate::{studies, theories};

/// Moving averages and momentum at the latest bar, as the chart's EMA, VWAP and RSI draw them.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Indicators {
    pub ema20: Option<f64>,
    pub ema50: Option<f64>,
    pub ema200: Option<f64>,
    /// Wilder's RSI over 14 bars; 50 when nothing moved.
    pub rsi14: Option<f64>,
    /// The RSI five bars earlier, to show which way momentum is turning.
    pub rsi14_5_bars_ago: Option<f64>,
    /// The volume-weighted average price of the latest day, when it has volume.
    pub vwap_today: Option<f64>,
}

pub fn indicators(candles: &[Candle]) -> Indicators {
    let last = |v: Vec<Option<f64>>| v.last().copied().flatten();
    let rsi = studies::rsi_series(candles, 14);
    Indicators {
        ema20: last(studies::ema(candles, 20)),
        ema50: last(studies::ema(candles, 50)),
        ema200: last(studies::ema(candles, 200)),
        rsi14: rsi.last().copied().flatten(),
        rsi14_5_bars_ago: rsi.len().checked_sub(6).and_then(|i| rsi[i]),
        vwap_today: last(studies::vwap(candles)),
    }
}

impl Indicators {
    /// One line: where the price stands against each average, and the RSI.
    pub fn text(&self, close: f64) -> String {
        let mut parts: Vec<String> = Vec::new();
        for (name, v) in [("EMA 20", self.ema20), ("EMA 50", self.ema50), ("EMA 200", self.ema200)] {
            if let Some(e) = v.filter(|e| *e > 0.0) {
                parts.push(format!(
                    "{name} {} (price {:+.1}% {})",
                    fmt(e),
                    (close / e - 1.0) * 100.0,
                    if close >= e { "above" } else { "below" }
                ));
            }
        }
        if let Some(r) = self.rsi14 {
            let read = if r >= 70.0 {
                "overbought"
            } else if r <= 30.0 {
                "oversold"
            } else {
                "neutral"
            };
            let trend = match self.rsi14_5_bars_ago {
                Some(p) if r > p + 1.0 => format!(", rising from {p:.0} five bars ago"),
                Some(p) if r < p - 1.0 => format!(", falling from {p:.0} five bars ago"),
                Some(p) => format!(", {p:.0} five bars ago"),
                None => String::new(),
            };
            parts.push(format!("RSI 14 {r:.0} ({read}{trend})"));
        }
        parts.join("; ")
    }
}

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
    let ind = indicators(candles);
    let line = ind.text(last.c);
    if !line.is_empty() {
        let _ = writeln!(s, "Averages and momentum: {line}.");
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

/// The same facts as the dossier, as data: moves, range, indicators, every
/// reading and the latest daily candles.
pub fn summary(symbol: &str, candles: &[Candle], graham: Option<f64>) -> serde_json::Value {
    use serde_json::json;
    let Some(last) = candles.last() else { return json!({"symbol": symbol}) };
    let closes: Vec<f64> = candles.iter().map(|c| c.c).collect();
    let back = |n: usize| closes.len().checked_sub(n + 1).map(|i| (last.c / closes[i] - 1.0) * 100.0);
    let year = &candles[candles.len().saturating_sub(252)..];
    let (hi, lo) = year.iter().fold((f64::MIN, f64::MAX), |(h, l), c| (h.max(c.h), l.min(c.l)));
    let when = |i: usize| {
        chrono::DateTime::from_timestamp(candles[i].t, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
    };
    let readings: Vec<_> = studies::signals(candles, when)
        .into_iter()
        .map(|s| json!({"name": s.name, "text": s.text, "tone": format!("{:?}", s.tone).to_lowercase()}))
        .chain(
            theories::signals(candles)
                .into_iter()
                .map(|s| json!({"name": s.name, "text": s.text, "tone": format!("{:?}", s.tone).to_lowercase()})),
        )
        .collect();
    json!({
        "symbol": symbol,
        "last_close": last.c,
        "last_bar": chrono::DateTime::from_timestamp(last.t, 0).map(|d| d.format("%Y-%m-%d").to_string()),
        "moves_pct": {"5d": back(5), "1m": back(21), "3m": back(63), "1y": back(252)},
        "range_52w": {"low": lo, "high": hi},
        "typical_daily_move_pct": daily_move(candles).map(|s| s * 100.0),
        "graham_value": graham,
        "indicators": indicators(candles),
        "readings": readings,
        "candles": candles[candles.len().saturating_sub(40)..].iter().map(|c| json!({
            "time": chrono::DateTime::from_timestamp(c.t, 0).map(|d| d.format("%Y-%m-%d").to_string()),
            "open": c.o, "high": c.h, "low": c.l, "close": c.c, "volume": c.v})).collect::<Vec<_>>(),
    })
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
    fn indicators_read_the_averages_and_momentum() {
        let c = candles(260);
        let i = indicators(&c);
        assert!(i.ema20.is_some() && i.ema50.is_some() && i.ema200.is_some());
        assert!(i.rsi14.is_some() && i.rsi14_5_bars_ago.is_some());
        assert!(i.text(c.last().unwrap().c).contains("EMA 200"));
        // Too few bars for the slow averages: they are simply left out.
        let short = indicators(&candles(30));
        assert!(short.ema200.is_none() && short.ema20.is_some());
        let flat: Vec<Candle> = (0..40).map(|i| Candle::flat(i as i64 * 86_400, 10.0)).collect();
        assert_eq!(indicators(&flat).rsi14, Some(50.0));
    }

    #[test]
    fn the_summary_matches_the_dossier() {
        let c = candles(120);
        let s = summary("TEST", &c, Some(90.0));
        assert_eq!(s["symbol"], "TEST");
        assert_eq!(s["candles"].as_array().unwrap().len(), 40);
        assert_eq!(s["graham_value"], 90.0);
        assert!(s["indicators"]["ema20"].is_number());
        assert!(!s["readings"].as_array().unwrap().is_empty());
        assert!(dossier("TEST", &c, Some(90.0), None).contains("Averages and momentum:"));
    }

    #[test]
    fn the_dossier_carries_the_chart() {
        let c = candles(80);
        let d = dossier("TEST", &c, Some(90.0), None);
        assert!(d.contains("Ticker: TEST") && d.contains("Graham value"));
        assert!(d.contains("Darvas") && d.contains("Last 40 daily candles"));
    }
}
