//! Investing frameworks ("studies") computed from a chart's candles.
//!
//! - Darvas boxes: after a new high (above the last 50 bars) holds for 3
//!   bars, and the low after it holds for 3 bars, the price is "in a box". A close above the top is a
//!   breakout, a close below the bottom a breakdown.
//! - Moving averages (50 and 200 bars): the trend. The 50 crossing above the
//!   200 is a "golden cross", below it a "death cross".
//! - RSI (14 bars): momentum from 0 to 100. Above 70 is stretched
//!   (overbought), below 30 is washed out (oversold).
//! - Bollinger bands (20 bars, 2 standard deviations): the normal range.
//!   Narrow bands (a squeeze) often come before a big move.
//!
//! Periods are in bars, so on a 1-year daily chart "50" means 50 days.

use crate::data::history::Candle;

/// Which overlays are drawn on the chart. Signals are always computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Study {
    Boxes,
    Averages,
    Bands,
}

impl Study {
    /// The word used in `study box` and in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Study::Boxes => "box",
            Study::Averages => "ma",
            Study::Bands => "bb",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Study::Boxes => "Darvas boxes",
            Study::Averages => "50/200 moving averages",
            Study::Bands => "Bollinger bands",
        }
    }

    pub fn parse(s: &str) -> Option<Study> {
        match s.to_ascii_lowercase().as_str() {
            "box" | "boxes" | "darvas" => Some(Study::Boxes),
            "ma" | "sma" | "average" | "averages" => Some(Study::Averages),
            "bb" | "band" | "bands" | "bollinger" => Some(Study::Bands),
            _ => None,
        }
    }
}

pub const FAST: usize = 50;
pub const SLOW: usize = 200;
const RSI_LEN: usize = 14;
const BAND_LEN: usize = 20;
const BAND_K: f64 = 2.0;
/// Bars a peak or low must hold to count, as in Darvas's own rule.
const HOLD: usize = 3;
/// A breakout on at least this multiple of normal volume counts as confirmed.
const CONFIRM: f64 = 1.5;
/// A box top must be the highest high of this many earlier bars.
const LOOKBACK: usize = 50;

/// Simple moving average of closes; `None` until there are `n` bars.
pub fn sma(candles: &[Candle], n: usize) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(candles.len());
    let mut sum = 0.0;
    for (i, c) in candles.iter().enumerate() {
        sum += c.c;
        if i >= n {
            sum -= candles[i - n].c;
        }
        out.push((n > 0 && i + 1 >= n).then(|| sum / n as f64));
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Band {
    pub lower: f64,
    pub mid: f64,
    pub upper: f64,
}

pub fn bollinger(candles: &[Candle]) -> Vec<Option<Band>> {
    let mid = sma(candles, BAND_LEN);
    mid.iter()
        .enumerate()
        .map(|(i, m)| {
            let m = (*m)?;
            let window = &candles[i + 1 - BAND_LEN..=i];
            let var = window.iter().map(|c| (c.c - m).powi(2)).sum::<f64>() / BAND_LEN as f64;
            let sd = var.sqrt();
            Some(Band { lower: m - BAND_K * sd, mid: m, upper: m + BAND_K * sd })
        })
        .collect()
}

/// Wilder's RSI of the closes, for the latest bar.
pub fn rsi(candles: &[Candle]) -> Option<f64> {
    if candles.len() <= RSI_LEN {
        return None;
    }
    let change = |i: usize| candles[i].c - candles[i - 1].c;
    let (mut gain, mut loss) = (1..=RSI_LEN).fold((0.0, 0.0), |(g, l), i| {
        let d = change(i);
        (g + d.max(0.0), l + (-d).max(0.0))
    });
    gain /= RSI_LEN as f64;
    loss /= RSI_LEN as f64;
    for i in RSI_LEN + 1..candles.len() {
        let d = change(i);
        gain = (gain * (RSI_LEN - 1) as f64 + d.max(0.0)) / RSI_LEN as f64;
        loss = (loss * (RSI_LEN - 1) as f64 + (-d).max(0.0)) / RSI_LEN as f64;
    }
    Some(if loss == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + gain / loss) })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Break {
    Up,
    Down,
}

/// One Darvas box, by candle index. `end` is the bar that broke out of it,
/// or the last bar if the price is still inside.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct DarvasBox {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub bottom: f64,
    pub broke: Option<Break>,
}

pub fn darvas(candles: &[Candle]) -> Vec<DarvasBox> {
    let n = candles.len();
    let mut boxes = Vec::new();
    let mut i = 0;
    'outer: while i < n {
        // 1. The top: a high that the next HOLD bars don't beat.
        let mut top_at = i;
        let mut held = 0;
        let mut j = i + 1;
        while j < n && held < HOLD {
            if candles[j].h > candles[top_at].h {
                top_at = j;
                held = 0;
            } else {
                held += 1;
            }
            j += 1;
        }
        if held < HOLD {
            break;
        }
        let top = candles[top_at].h;
        // Darvas only boxed stocks making new highs: the top must beat the
        // previous LOOKBACK bars. Otherwise keep looking after this peak.
        let before = &candles[top_at.saturating_sub(LOOKBACK)..top_at];
        if before.iter().any(|c| c.h > top) {
            i = top_at + 1;
            continue;
        }

        // 2. The bottom: the lowest low after the top that holds for HOLD
        //    bars. If the top is beaten first, start again from there.
        let mut bottom_at = top_at + 1;
        held = 0;
        let mut k = bottom_at;
        while k < n && held < HOLD {
            if candles[k].h > top {
                i = k;
                continue 'outer;
            }
            if candles[k].l < candles[bottom_at].l {
                bottom_at = k;
                held = 0;
            } else if k > bottom_at {
                held += 1;
            }
            k += 1;
        }
        if held < HOLD || bottom_at >= n {
            break;
        }
        let bottom = candles[bottom_at].l;

        // 3. The box lasts until a close leaves it.
        let mut e = k;
        while e < n && (bottom..=top).contains(&candles[e].c) {
            e += 1;
        }
        let broke = (e < n).then(|| if candles[e].c > top { Break::Up } else { Break::Down });
        boxes.push(DarvasBox { start: top_at, end: e.min(n - 1), top, bottom, broke });
        i = e.max(top_at + 1);
    }
    boxes
}

/// How a reading should be coloured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Tone {
    Good,
    Bad,
    Neutral,
}

/// One plain-language reading for the key stats panel.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Signal {
    pub name: &'static str,
    pub text: String,
    pub tone: Tone,
}

/// Plain-language readings of every framework for the latest bar.
/// `when(i)` formats the date of candle `i` for the text.
pub fn signals(candles: &[Candle], when: impl Fn(usize) -> String) -> Vec<Signal> {
    let Some(last) = candles.last() else { return Vec::new() };
    let price = last.c;
    let mut out = Vec::new();

    // Darvas
    let boxes = darvas(candles);
    out.push(match boxes.last() {
        None => Signal { name: "Darvas", text: "no box yet (needs a new high that holds)".into(), tone: Tone::Neutral },
        Some(b) => match b.broke {
            None => Signal {
                name: "Darvas",
                text: format!("inside box {}–{}", fmt(b.bottom), fmt(b.top)),
                tone: Tone::Neutral,
            },
            Some(dir) => {
                let (verb, level, tone) = match dir {
                    Break::Up => ("broke out above", b.top, Tone::Good),
                    Break::Down => ("fell below", b.bottom, Tone::Bad),
                };
                let base = format!("{verb} {} on {}", fmt(level), when(b.end));
                // Darvas only trusted breakouts on heavy volume.
                let (text, tone) = match volume_ratio(candles, b.end) {
                    Some(r) if r >= CONFIRM => (format!("{base}, on {r:.1}× normal volume (confirmed)"), tone),
                    Some(r) => (format!("{base}, on light volume ({r:.1}×), unconfirmed"), Tone::Neutral),
                    None => (base, tone),
                };
                Signal { name: "Darvas", text, tone }
            }
        },
    });

    // Trend
    let fast = sma(candles, FAST);
    let slow = sma(candles, SLOW);
    out.push(match (fast.last().copied().flatten(), slow.last().copied().flatten()) {
        (Some(f), Some(s)) => {
            let cross = (1..candles.len()).rev().find(|&i| match (fast[i - 1], slow[i - 1], fast[i], slow[i]) {
                (Some(f0), Some(s0), Some(f1), Some(s1)) => (f0 - s0).signum() != (f1 - s1).signum(),
                _ => false,
            });
            let kind = if f > s { "golden cross" } else { "death cross" };
            let text = match cross {
                Some(i) => format!("{kind} on {}, price {} the 50", when(i), above(price, f)),
                None => format!("50 {} 200, price {} the 50", if f > s { "above" } else { "below" }, above(price, f)),
            };
            Signal { name: "Trend", text, tone: if f > s { Tone::Good } else { Tone::Bad } }
        }
        (Some(f), None) => Signal {
            name: "Trend",
            text: format!("price {} the 50-bar average (200 needs a longer range)", above(price, f)),
            tone: if price >= f { Tone::Good } else { Tone::Bad },
        },
        _ => Signal { name: "Trend", text: "needs 50+ bars; try a longer range".into(), tone: Tone::Neutral },
    });

    // RSI
    out.push(match rsi(candles) {
        Some(r) if r >= 70.0 => {
            Signal { name: "RSI 14", text: format!("{r:.0} overbought (stretched)"), tone: Tone::Bad }
        }
        Some(r) if r <= 30.0 => {
            Signal { name: "RSI 14", text: format!("{r:.0} oversold (washed out)"), tone: Tone::Good }
        }
        Some(r) => Signal { name: "RSI 14", text: format!("{r:.0} neutral"), tone: Tone::Neutral },
        None => Signal { name: "RSI 14", text: "needs 15+ bars".into(), tone: Tone::Neutral },
    });

    // Bollinger
    let bands = bollinger(candles);
    out.push(match bands.last().copied().flatten() {
        Some(b) => {
            let width = |b: &Band| (b.upper - b.lower) / b.mid;
            let recent: Vec<f64> = bands.iter().rev().take(120).flatten().map(width).collect();
            let narrowest = recent.iter().copied().fold(f64::MAX, f64::min);
            let squeeze = recent.len() >= 40 && width(&b) <= narrowest * 1.1;
            let (text, tone) = if price > b.upper {
                ("above the upper band (stretched)".to_string(), Tone::Bad)
            } else if price < b.lower {
                ("below the lower band (washed out)".to_string(), Tone::Good)
            } else {
                let pos = (price - b.lower) / (b.upper - b.lower).max(f64::EPSILON);
                (format!("inside, {:.0}% of the way up", pos * 100.0), Tone::Neutral)
            };
            let text = if squeeze { format!("{text}; squeeze, a big move may follow") } else { text };
            Signal { name: "Bollinger", text, tone }
        }
        None => Signal { name: "Bollinger", text: "needs 20+ bars".into(), tone: Tone::Neutral },
    });
    out
}

/// Volume on bar `i` compared with the average of up to 50 bars before it.
/// `None` when the source gives no volume or there's too little history.
pub fn volume_ratio(candles: &[Candle], i: usize) -> Option<f64> {
    let before = &candles[i.saturating_sub(50)..i];
    let avg = before.iter().map(|c| c.v).sum::<f64>() / before.len().max(1) as f64;
    (before.len() >= 10 && avg > 0.0 && candles[i].v > 0.0).then(|| candles[i].v / avg)
}

fn above(price: f64, level: f64) -> &'static str {
    if price >= level { "above" } else { "below" }
}

fn fmt(p: f64) -> String {
    if p >= 1000.0 { format!("{p:.0}") } else { format!("{p:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn closes(v: &[f64]) -> Vec<Candle> {
        v.iter().enumerate().map(|(i, c)| Candle::flat(i as i64, *c)).collect()
    }

    fn bars(v: &[(f64, f64, f64)]) -> Vec<Candle> {
        v.iter().enumerate().map(|(i, &(h, l, c))| Candle { t: i as i64, o: c, h, l, c, v: 0.0 }).collect()
    }

    #[test]
    fn moving_average() {
        let s = sma(&closes(&[1.0, 2.0, 3.0, 4.0]), 2);
        assert_eq!(s, [None, Some(1.5), Some(2.5), Some(3.5)]);
    }

    #[test]
    fn rsi_extremes() {
        let up: Vec<f64> = (0..30).map(|i| i as f64).collect();
        assert_eq!(rsi(&closes(&up)), Some(100.0));
        let down: Vec<f64> = (0..30).map(|i| 100.0 - i as f64).collect();
        assert!(rsi(&closes(&down)).unwrap() < 1.0);
        assert_eq!(rsi(&closes(&[1.0, 2.0])), None);
    }

    #[test]
    fn bollinger_flat_prices_have_no_width() {
        let b = bollinger(&closes(&[5.0; 25]));
        assert_eq!(b[24], Some(Band { lower: 5.0, mid: 5.0, upper: 5.0 }));
        assert_eq!(b[18], None);
    }

    #[test]
    fn darvas_box_and_breakout() {
        // Rise to a peak of 10, hold below it 3 bars, a low of 8 that holds
        // 3 bars, then a close of 11 breaks out.
        let c = bars(&[
            (7.0, 6.0, 7.0),
            (10.0, 8.5, 9.5), // top
            (9.8, 9.0, 9.2),
            (9.5, 8.0, 8.4), // bottom
            (9.0, 8.2, 8.8),
            (9.4, 8.6, 9.0),
            (9.6, 8.7, 9.3),
            (11.5, 9.5, 11.0), // breakout
        ]);
        let b = darvas(&c);
        assert_eq!(b.len(), 1);
        assert_eq!((b[0].start, b[0].end, b[0].top, b[0].bottom), (1, 7, 10.0, 8.0));
        assert_eq!(b[0].broke, Some(Break::Up));
        let s = signals(&c, |i| format!("bar {i}"));
        assert_eq!(s[0].text, "broke out above 10.00 on bar 7");
        assert_eq!(s[0].tone, Tone::Good);
    }

    #[test]
    fn breakouts_need_volume_to_be_confirmed() {
        // 20 quiet bars at 100 shares, a box, then a breakout.
        let mut c: Vec<Candle> = (0..20).map(|i| Candle { v: 100.0, ..Candle::flat(i, 5.0) }).collect();
        let shape =
            [(10.0, 8.5, 9.5), (9.8, 9.0, 9.2), (9.5, 8.0, 8.4), (9.0, 8.2, 8.8), (9.4, 8.6, 9.0), (9.6, 8.7, 9.3)];
        for (h, l, close) in shape {
            c.push(Candle { t: c.len() as i64, o: close, h, l, c: close, v: 100.0 });
        }
        let breakout = |v: f64| {
            let mut c = c.clone();
            c.push(Candle { t: c.len() as i64, o: 9.5, h: 11.5, l: 9.5, c: 11.0, v });
            signals(&c, |i| format!("bar {i}")).remove(0)
        };
        let heavy = breakout(300.0);
        assert!(heavy.text.ends_with("on 3.0× normal volume (confirmed)"), "{}", heavy.text);
        assert_eq!(heavy.tone, Tone::Good);
        let light = breakout(110.0);
        assert!(light.text.ends_with("on light volume (1.1×), unconfirmed"), "{}", light.text);
        assert_eq!(light.tone, Tone::Neutral);
    }

    #[test]
    fn darvas_needs_a_peak_that_holds() {
        let rising: Vec<f64> = (0..20).map(|i| i as f64).collect();
        assert!(darvas(&closes(&rising)).is_empty());
    }

    #[test]
    fn trend_names_the_cross() {
        // 200 bars falling, then a long rise: the 50 ends above the 200.
        let mut v: Vec<f64> = (0..200).map(|i| 300.0 - i as f64).collect();
        v.extend((0..150).map(|i| 100.0 + 2.0 * i as f64));
        let s = signals(&closes(&v), |i| format!("bar {i}"));
        assert_eq!(s[1].tone, Tone::Good);
        assert!(s[1].text.starts_with("golden cross on bar"), "{}", s[1].text);
    }
}
