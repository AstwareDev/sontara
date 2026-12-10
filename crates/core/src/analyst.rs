//! What the chat agent knows about a chart, and the forecast it can draw.
//!
//! The chat (see `chat.rs`) calls these when the model asks to analyse a
//! ticker or to draw its prediction: `dossier` is the text the model reads
//! (daily candles, the readings of every chart theory, Graham's value), and
//! `repair` turns the candles it predicts into ones that look like candles,
//! so the chart can draw them as ghosts after today. Nothing here is a
//! promise: a forecast is a model's best guess, and is labelled so.

use serde::Serialize;

use crate::data::history::Candle;
use crate::{studies, theories};

pub const DEFAULT_URL: &str = "https://nvidia-nim.astware.dev/v1";
pub const DEFAULT_MODEL: &str = "moonshotai/kimi-k3.1-pro";
pub const DEFAULT_EFFORT: &str = "low";
/// How many candles a forecast has, unless the settings say otherwise.
pub const DEFAULT_BARS: usize = 10;
pub const MAX_BARS: usize = 30;

/// Where and how to ask. Comes from the config (the keys are separate).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub url: String,
    pub model: String,
    pub effort: String,
    pub bars: usize,
    /// Tavily's key; without one the analyst never searches the web.
    pub tavily: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bias {
    Up,
    Down,
    Sideways,
}

impl Bias {
    pub fn word(self) -> &'static str {
        match self {
            Bias::Up => "up",
            Bias::Down => "down",
            Bias::Sideways => "sideways",
        }
    }

    pub fn parse(s: &str) -> Bias {
        let s = s.to_ascii_lowercase();
        if s.contains("up") || s.contains("bull") || s.contains("rise") {
            Bias::Up
        } else if s.contains("down") || s.contains("bear") || s.contains("fall") {
            Bias::Down
        } else {
            Bias::Sideways
        }
    }
}

/// What the analyst concluded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Forecast {
    pub symbol: String,
    pub bias: Bias,
    /// 0 to 100: how sure the model says it is.
    pub confidence: u8,
    pub summary: String,
    pub reasons: Vec<String>,
    pub risks: Vec<String>,
    /// The next candles, one per trading day after the last real one.
    pub candles: Vec<Candle>,
    /// Web searches it ran.
    pub searches: Vec<String>,
    pub headlines_read: usize,
    pub model: String,
    /// Unix seconds when the forecast was made.
    pub made_at: i64,
}

/// The text the model reads about a ticker: moves, theory readings and
/// the latest daily candles. `candles` are daily, oldest first.
pub fn dossier(symbol: &str, candles: &[Candle], graham: Option<f64>, crypto: bool) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let date =
        |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let Some(last) = candles.last() else { return s };
    let _ = writeln!(s, "Ticker: {symbol}{}", if crypto { " (crypto, trades every day)" } else { "" });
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
    } else if v.abs() >= 1.0 {
        format!("{v:.3}")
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

/// Turns the model's predicted `[open, high, low, close]` rows into candles
/// that follow the last real one: each may not stray further than a few
/// typical days' moves from the previous close, wicks cover the bodies, and
/// the first opens at the last close. `candles` are daily, oldest first.
pub fn repair(raw: &[[f64; 4]], candles: &[Candle], crypto: bool, bars: usize) -> Result<Vec<Candle>, String> {
    let last = *candles.last().ok_or("No candles.")?;
    let sigma = daily_move(candles).unwrap_or(0.02);
    let reach = (sigma * 4.0).clamp(0.01, 0.25);
    let mut out: Vec<Candle> = Vec::new();
    let mut prev = last.c;
    let mut t = last.t;
    for [o, h, l, c] in raw.iter().copied().take(bars.clamp(1, MAX_BARS)) {
        if ![o, h, l, c].iter().all(|x| x.is_finite() && *x > 0.0) {
            break;
        }
        let (min, max) = (prev * (1.0 - reach), prev * (1.0 + reach));
        let o = o.clamp(min, max);
        let c = c.clamp(min, max);
        let h = h.max(o).max(c).min(max * (1.0 + sigma));
        let l = l.min(o).min(c).max(min * (1.0 - sigma));
        t = next_bar(t, crypto);
        out.push(Candle { t, o, h: h.max(o).max(c), l: l.min(o).min(c), c, v: 0.0 });
        prev = c;
    }
    if out.len() < 3 {
        return Err("Too few usable candles to draw (need at least 3 with positive numbers).".into());
    }
    out[0].o = last.c;
    out[0].h = out[0].h.max(last.c);
    out[0].l = out[0].l.min(last.c);
    Ok(out)
}

/// The next trading day's timestamp (weekends skipped unless it is crypto).
fn next_bar(t: i64, crypto: bool) -> i64 {
    use chrono::Datelike;
    const DAY: i64 = 86_400;
    let mut n = t + DAY;
    if !crypto {
        while let Some(d) = chrono::DateTime::from_timestamp(n, 0) {
            if d.weekday().number_from_monday() <= 5 {
                break;
            }
            n += DAY;
        }
    }
    n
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
    fn bias_words_are_understood() {
        assert_eq!(Bias::parse("Bullish"), Bias::Up);
        assert_eq!(Bias::parse("bearish"), Bias::Down);
        assert_eq!(Bias::parse("flat"), Bias::Sideways);
    }

    #[test]
    fn repairs_a_forecast() {
        let c = candles(80);
        let last = c.last().unwrap().c;
        let raw = [
            [last, last * 1.01, last * 0.99, last * 1.005],
            [last * 1.005, 9999.0, 0.1, last * 1.01],
            [last * 1.01, last * 1.02, last * 1.0, last * 1.012],
        ];
        let out = repair(&raw, &c, false, 10).unwrap();
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].o, last);
        for (k, p) in out.iter().zip(std::iter::once(&c[c.len() - 1]).chain(out.iter())) {
            assert!(k.h >= k.o.max(k.c) && k.l <= k.o.min(k.c));
            assert!(k.h < p.c * 1.4 && k.l > p.c * 0.6, "wild wicks are pulled in");
        }
        assert!(out.windows(2).all(|w| w[1].t > w[0].t));
    }

    #[test]
    fn too_few_candles_is_an_error() {
        let c = candles(80);
        assert!(repair(&[[1.0, 1.0, 1.0, 1.0]], &c, false, 10).is_err());
        assert!(repair(&[], &c, false, 10).is_err());
    }

    #[test]
    fn weekends_are_skipped_for_stocks_only() {
        let friday = 1_767_571_200 + 4 * 86_400;
        assert_eq!(next_bar(friday, false), friday + 3 * 86_400);
        assert_eq!(next_bar(friday, true), friday + 86_400);
    }

    #[test]
    fn the_dossier_carries_the_chart() {
        let c = candles(80);
        let d = dossier("TEST", &c, Some(90.0), false);
        assert!(d.contains("Ticker: TEST") && d.contains("Graham value"));
        assert!(d.contains("Darvas") && d.contains("Last 40 daily candles"));
    }
}
