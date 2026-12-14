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
    Levels,
    Fib,
    Cloud,
    Channel,
    Cone,
}

impl Study {
    /// The word used in `study box` and in the config file.
    pub fn key(self) -> &'static str {
        match self {
            Study::Boxes => "box",
            Study::Averages => "ma",
            Study::Bands => "bb",
            Study::Levels => "sr",
            Study::Fib => "fib",
            Study::Cloud => "cloud",
            Study::Channel => "trend",
            Study::Cone => "cone",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Study::Boxes => "Darvas boxes",
            Study::Averages => "50/200 moving averages",
            Study::Bands => "Bollinger bands",
            Study::Levels => "Support and resistance",
            Study::Fib => "Fibonacci retracement",
            Study::Cloud => "Ichimoku cloud",
            Study::Channel => "Trend channel",
            Study::Cone => "Expected range",
        }
    }

    pub const ALL: [Study; 8] = [
        Study::Boxes,
        Study::Averages,
        Study::Bands,
        Study::Levels,
        Study::Fib,
        Study::Cloud,
        Study::Channel,
        Study::Cone,
    ];

    /// The theory that draws this overlay, for the ones in `theories`.
    pub fn theory(self) -> Option<crate::theories::Theory> {
        use crate::theories::Theory;
        match self {
            Study::Levels => Some(Theory::Levels),
            Study::Fib => Some(Theory::Fib),
            Study::Cloud => Some(Theory::Cloud),
            Study::Channel => Some(Theory::Channel),
            Study::Cone => Some(Theory::Cone),
            _ => None,
        }
    }

    pub fn parse(s: &str) -> Option<Study> {
        match s.to_ascii_lowercase().as_str() {
            "box" | "boxes" | "darvas" => Some(Study::Boxes),
            "ma" | "sma" | "average" | "averages" => Some(Study::Averages),
            "bb" | "band" | "bands" | "bollinger" => Some(Study::Bands),
            "sr" | "levels" | "level" | "support" | "resistance" => Some(Study::Levels),
            "fib" | "fibonacci" | "retracement" => Some(Study::Fib),
            "cloud" | "ichimoku" => Some(Study::Cloud),
            "trend" | "channel" | "regression" => Some(Study::Channel),
            "cone" | "range" | "volatility" => Some(Study::Cone),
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
    Some(rsi_value(gain, loss))
}

/// RSI from the average gain and loss: 100 when it only rose, 50 when nothing moved at all.
fn rsi_value(gain: f64, loss: f64) -> f64 {
    if loss == 0.0 { if gain == 0.0 { 50.0 } else { 100.0 } } else { 100.0 - 100.0 / (1.0 + gain / loss) }
}

/// Wilder's RSI at every bar (None until `n` bars have passed).
pub fn rsi_series(candles: &[Candle], n: usize) -> Vec<Option<f64>> {
    let mut out = vec![None; candles.len()];
    if n == 0 || candles.len() <= n {
        return out;
    }
    let change = |i: usize| candles[i].c - candles[i - 1].c;
    let (mut gain, mut loss) =
        (1..=n).fold((0.0, 0.0), |(g, l), i| (g + change(i).max(0.0), l + (-change(i)).max(0.0)));
    gain /= n as f64;
    loss /= n as f64;
    out[n] = Some(rsi_value(gain, loss));
    for (i, slot) in out.iter_mut().enumerate().skip(n + 1) {
        gain = (gain * (n - 1) as f64 + change(i).max(0.0)) / n as f64;
        loss = (loss * (n - 1) as f64 + (-change(i)).max(0.0)) / n as f64;
        *slot = Some(rsi_value(gain, loss));
    }
    out
}

/// The exponential moving average of the closes at every bar, as the chart draws it
/// (seeded with the first close; None for the first `n - 1` bars).
pub fn ema(candles: &[Candle], n: usize) -> Vec<Option<f64>> {
    let k = 2.0 / (n as f64 + 1.0);
    let mut e: Option<f64> = None;
    candles
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let v = e.map_or(c.c, |p| c.c * k + p * (1.0 - k));
            e = Some(v);
            (i + 1 >= n).then_some(v)
        })
        .collect()
}

/// The volume-weighted average price, starting over each (UTC) day: the usual
/// intraday VWAP. None until a bar with volume has traded that day.
pub fn vwap(candles: &[Candle]) -> Vec<Option<f64>> {
    let (mut day, mut pv, mut v) = (i64::MIN, 0.0, 0.0);
    candles
        .iter()
        .map(|c| {
            if c.t.div_euclid(86_400) != day {
                day = c.t.div_euclid(86_400);
                (pv, v) = (0.0, 0.0);
            }
            pv += (c.h + c.l + c.c) / 3.0 * c.v;
            v += c.v;
            (v > 0.0).then(|| pv / v)
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Break {
    Up,
    Down,
}

/// One box, by candle index. `end` is the bar that broke out of it, or the
/// last bar if the price is still inside.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct DarvasBox {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub bottom: f64,
    pub broke: Option<Break>,
    /// The bar where the bottom had held long enough for the box to count.
    pub formed: usize,
    /// A true Darvas box: its top was a new high. Otherwise it is a plain
    /// trading range, which also forms in falling markets.
    pub new_high: bool,
    /// The price closed back inside within a few bars of leaving: a false
    /// breakout (a "fakeout").
    pub failed: bool,
}

/// Average true range: how far the price normally moves in one bar,
/// gaps included. `None` until there are `n + 1` bars.
pub fn atr(candles: &[Candle], n: usize) -> Vec<Option<f64>> {
    let mut out = Vec::with_capacity(candles.len());
    let mut avg: Option<f64> = None;
    let mut sum = 0.0;
    for (i, c) in candles.iter().enumerate() {
        let tr = match i.checked_sub(1).map(|p| candles[p].c) {
            Some(pc) => (c.h - c.l).max((c.h - pc).abs()).max((c.l - pc).abs()),
            None => c.h - c.l,
        };
        avg = match avg {
            Some(a) => Some((a * (n - 1) as f64 + tr) / n as f64),
            None => {
                sum += tr;
                (i + 1 == n).then(|| sum / n as f64)
            }
        };
        out.push(avg);
    }
    out
}

/// Bars a breakout has to stay out before it counts as real.
const FAKEOUT: usize = 3;
/// Boxes narrower than this many ATRs are noise; taller ones are crashes or
/// spikes rather than a range the price is settling into.
const MIN_ATR: f64 = 0.6;
const MAX_ATR: f64 = 8.0;

/// Finds the boxes, oldest first.
///
/// Darvas's rules, made a little sturdier:
/// 1. Top: a high the next 3 bars don't beat.
/// 2. Bottom: after the top, a low the next 3 bars don't undercut, while
///    no high beats the top. The box now counts ("formed").
/// 3. The box lasts until a close leaves it. Wicks poking out don't count.
/// 4. A close back inside within 3 bars marks the breakout as failed.
///
/// Changes from the strict version: tops that are not new highs still make
/// a box (a trading range, flagged `new_high: false`), so falling and
/// sideways markets get boxes too; boxes thinner than 0.6 ATR (noise) or
/// taller than 8 ATR (a crash, not a range) are skipped.
pub fn darvas(candles: &[Candle]) -> Vec<DarvasBox> {
    let n = candles.len();
    let atrs = atr(candles, 14);
    let mut boxes = Vec::new();
    let mut i = 0;
    'outer: while i < n {
        // 1. The top.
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

        // 2. The bottom. If the top is beaten first, start again from there.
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
        let formed = k - 1;

        // Too thin or too tall for its market: look again after the top.
        if let Some(a) = atrs[formed].filter(|a| *a > 0.0) {
            let h = (top - bottom) / a;
            if !(MIN_ATR..=MAX_ATR).contains(&h) {
                i = top_at + 1;
                continue;
            }
        }
        let before = &candles[top_at.saturating_sub(LOOKBACK)..top_at];
        let new_high = before.len() >= HOLD && before.iter().all(|c| c.h <= top);

        // 3. The box lasts until a close leaves it.
        let mut e = k;
        while e < n && (bottom..=top).contains(&candles[e].c) {
            e += 1;
        }
        let broke = (e < n).then(|| if candles[e].c > top { Break::Up } else { Break::Down });
        // 4. Back inside soon after? Then the breakout failed.
        let failed =
            broke.is_some() && candles[e + 1..n.min(e + 1 + FAKEOUT)].iter().any(|c| (bottom..=top).contains(&c.c));
        boxes.push(DarvasBox { start: top_at, end: e.min(n - 1), top, bottom, broke, formed, new_high, failed });
        i = e.max(top_at + 1);
    }
    boxes
}

/// Which way a projected box assumes the price goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Path {
    Up,
    Down,
    /// The price stays in a range.
    Flat,
}

/// A box drawn into the future: where the price would likely trade if it
/// follows the pattern of this chart's earlier boxes. A guide, not a
/// forecast. Indexes can be past the last candle.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
pub struct Projected {
    pub start: usize,
    pub end: usize,
    pub top: f64,
    pub bottom: f64,
    pub path: Path,
    /// How often boxes in this chart went this way, 0 to 1, when known.
    pub odds: Option<f64>,
    /// 1 for the next box, 2 for the one after (drawn fainter).
    pub step: u8,
}

/// What the earlier boxes say about the next ones.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Outlook {
    pub boxes: Vec<Projected>,
    /// Typical box length in bars, and height as a share of price.
    pub bars: usize,
    pub height: f64,
    /// Breakouts up, out of all finished boxes.
    pub ups: usize,
    pub finished: usize,
    /// Upward breakouts that went on to gain one box height, out of the
    /// ones there was time to judge.
    pub reached: usize,
    pub judged: usize,
    pub text: String,
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    Some(v[v.len() / 2])
}

/// Projects the next boxes from the past ones.
///
/// - Size: the next box is as long and as tall (in percent) as the median
///   box so far, which is steadier than copying the last box. Darvas's stocks climbed in a staircase: each new box sat
///   on top of the last, its floor near the old ceiling.
/// - Inside a box: the box is drawn on to its typical length, then one box
///   above (if it breaks out) and one below (if it breaks down), each with
///   how often boxes in this chart broke that way.
/// - After a breakout: the next step of the staircase, and the one after.
/// - No recent box: a typical-size range around today's price.
pub fn outlook(candles: &[Candle], boxes: &[DarvasBox]) -> Option<Outlook> {
    let n = candles.len();
    let last = boxes.last()?;
    let price = candles.last()?.c;
    let bars = median(boxes.iter().map(|b| (b.end - b.start + 1) as f64).collect())?.clamp(5.0, 40.0) as usize;
    let height = median(boxes.iter().map(|b| (b.top - b.bottom) / ((b.top + b.bottom) / 2.0)).collect())?;
    let done: Vec<&DarvasBox> = boxes.iter().filter(|b| b.broke.is_some() && !b.failed).collect();
    let ups = done.iter().filter(|b| b.broke == Some(Break::Up)).count();
    // Laplace's rule: with no history this is 50/50, and a few boxes only
    // nudge it.
    let p_up = (ups as f64 + 1.0) / (done.len() as f64 + 2.0);
    let (mut reached, mut judged) = (0, 0);
    for b in done.iter().filter(|b| b.broke == Some(Break::Up)) {
        let target = b.top + (b.top - b.bottom);
        let after = &candles[b.end..n.min(b.end + 2 * bars)];
        if after.iter().any(|c| c.h >= target) {
            reached += 1;
            judged += 1;
        } else if b.end + 2 * bars <= n {
            judged += 1;
        }
    }

    let now = n - 1;
    let h_at = |p: f64| p * height;
    let mut out = Vec::new();
    let recent = last.broke.is_none() || now - last.end <= 2 * bars;
    let text = match (last.broke, last.failed) {
        (None, _) | (Some(_), true) if recent => {
            // Still inside (a failed breakout counts as inside).
            let (top, bottom) = (last.top, last.bottom);
            // The next box is typical-sized, not necessarily as tall as
            // this one.
            let h = h_at(top);
            let end = (last.start + bars).max(now + bars / 2);
            out.push(Projected { start: now, end, top, bottom, path: Path::Flat, odds: None, step: 1 });
            out.push(Projected {
                start: end,
                end: end + bars,
                top: top + h,
                bottom: top,
                path: Path::Up,
                odds: Some(p_up),
                step: 1,
            });
            out.push(Projected {
                start: end,
                end: end + bars,
                top: bottom,
                bottom: (bottom - h).max(0.0),
                path: Path::Down,
                odds: Some(1.0 - p_up),
                step: 1,
            });
            format!(
                "inside {}–{}; a close above {} aims for {}, below {} for {}",
                fmt(bottom),
                fmt(top),
                fmt(top),
                fmt(top + h),
                fmt(bottom),
                fmt((bottom - h).max(0.0))
            )
        }
        (Some(dir), false) if recent => {
            // The staircase: the old ceiling becomes the new floor (or the
            // old floor the new ceiling, going down).
            let h = h_at(match dir {
                Break::Up => last.top,
                Break::Down => last.bottom,
            });
            let (path, odds) = match dir {
                Break::Up => (Path::Up, p_up),
                Break::Down => (Path::Down, 1.0 - p_up),
            };
            let mut s = last.end;
            for step in 1..=2u8 {
                let k = step as f64;
                let (bottom, top) = match dir {
                    Break::Up => (last.top + h * (k - 1.0), last.top + h * k),
                    Break::Down => ((last.bottom - h * k).max(0.0), last.bottom - h * (k - 1.0)),
                };
                let e = if step == 1 { (s + bars).max(now + bars / 2) } else { s + bars };
                out.push(Projected { start: s, end: e, top, bottom, path, odds: (step == 1).then_some(odds), step });
                s = e;
            }
            match dir {
                Break::Up => format!(
                    "broke out of {}–{}; next step {}–{}, a close back under {} undoes it",
                    fmt(last.bottom),
                    fmt(last.top),
                    fmt(last.top),
                    fmt(last.top + h),
                    fmt(last.top)
                ),
                Break::Down => format!(
                    "fell out of {}–{}; next step down {}–{}, a close back over {} undoes it",
                    fmt(last.bottom),
                    fmt(last.top),
                    fmt((last.bottom - h).max(0.0)),
                    fmt(last.bottom),
                    fmt(last.bottom)
                ),
            }
        }
        _ => {
            let h = h_at(price);
            out.push(Projected {
                start: now,
                end: now + bars,
                top: price + h / 2.0,
                bottom: price - h / 2.0,
                path: Path::Flat,
                odds: None,
                step: 1,
            });
            format!("no box lately; a typical box here is {:.0}% tall, {} bars long", height * 100.0, bars)
        }
    };
    Some(Outlook { boxes: out, bars, height, ups, finished: done.len(), reached, judged, text })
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
    let kind = |b: &DarvasBox| if b.new_high { "box" } else { "range" };
    out.push(match boxes.last() {
        None => {
            Signal { name: "Darvas", text: "no box yet (needs a high and a low that hold)".into(), tone: Tone::Neutral }
        }
        Some(b) => match b.broke {
            None => Signal {
                name: "Darvas",
                text: format!("inside {} {}–{}", kind(b), fmt(b.bottom), fmt(b.top)),
                tone: Tone::Neutral,
            },
            Some(_) if b.failed => Signal {
                name: "Darvas",
                text: format!(
                    "false breakout on {}: back inside {}–{} within {FAKEOUT} bars",
                    when(b.end),
                    fmt(b.bottom),
                    fmt(b.top)
                ),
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
    if let Some(o) = outlook(candles, &boxes) {
        let odds = if o.finished > 0 {
            format!(" · {} of {} boxes here broke upward", o.ups, o.finished)
        } else {
            String::new()
        };
        out.push(Signal { name: "Next box", text: format!("{}{odds}", o.text), tone: Tone::Neutral });
    }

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
    fn rsi_is_fifty_when_nothing_moves() {
        let flat = closes(&[5.0; 30]);
        assert_eq!(rsi(&flat), Some(50.0));
        let s = rsi_series(&flat, 14);
        assert_eq!(s[13], None);
        assert_eq!(s[14], Some(50.0));
        assert_eq!(s[29], Some(50.0));
    }

    #[test]
    fn the_rsi_series_ends_where_the_single_value_does() {
        let wave: Vec<f64> = (0..60).map(|i| 100.0 + (i as f64 * 0.5).sin() * 5.0 + i as f64 * 0.1).collect();
        let c = closes(&wave);
        assert_eq!(rsi_series(&c, 14).last().copied().flatten(), rsi(&c));
    }

    #[test]
    fn ema_follows_the_closes_and_starts_after_n_bars() {
        let e = ema(&closes(&[10.0, 10.0, 10.0, 20.0]), 3);
        assert_eq!(e[0], None);
        assert_eq!(e[1], None);
        assert_eq!(e[2], Some(10.0));
        // k = 0.5: 20 * 0.5 + 10 * 0.5
        assert_eq!(e[3], Some(15.0));
    }

    #[test]
    fn vwap_starts_over_each_day() {
        let bar = |t: i64, p: f64, v: f64| Candle { t, o: p, h: p, l: p, c: p, v };
        let day = 86_400;
        let cs = [bar(0, 10.0, 1.0), bar(3600, 20.0, 3.0), bar(day, 50.0, 2.0), bar(day + 60, 60.0, 0.0)];
        let w = vwap(&cs);
        assert_eq!(w[0], Some(10.0));
        assert_eq!(w[1], Some(17.5));
        assert_eq!(w[2], Some(50.0));
        assert_eq!(w[3], Some(50.0));
        assert_eq!(vwap(&[bar(0, 10.0, 0.0)])[0], None);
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
    fn a_quick_return_marks_a_false_breakout() {
        let c = bars(&[
            (7.0, 6.0, 7.0),
            (10.0, 8.5, 9.5),
            (9.8, 9.0, 9.2),
            (9.5, 8.0, 8.4),
            (9.0, 8.2, 8.8),
            (9.4, 8.6, 9.0),
            (9.6, 8.7, 9.3),
            (11.5, 9.5, 10.5), // out
            (10.4, 9.0, 9.4),  // back in
        ]);
        let b = darvas(&c);
        assert!(b[0].failed && b[0].broke == Some(Break::Up));
        let s = signals(&c, |i| format!("bar {i}"));
        assert!(s[0].text.starts_with("false breakout on bar 7"), "{}", s[0].text);
    }

    #[test]
    fn outlook_projects_boxes_into_the_future() {
        // Inside a box: the box goes on, with a box above and one below.
        let inside = bars(&[
            (7.0, 6.0, 7.0),
            (10.0, 8.5, 9.5),
            (9.8, 9.0, 9.2),
            (9.5, 8.0, 8.4),
            (9.0, 8.2, 8.8),
            (9.4, 8.6, 9.0),
            (9.6, 8.7, 9.3),
        ]);
        let o = outlook(&inside, &darvas(&inside)).unwrap();
        assert_eq!(o.boxes.len(), 3);
        assert!(o.boxes.iter().all(|b| b.end > inside.len() - 1), "{o:?}");
        let up = o.boxes.iter().find(|b| b.path == Path::Up).unwrap();
        // A typical box here is 2/9 of its price tall (8 to 10 around 9).
        let h = 10.0 * 2.0 / 9.0;
        assert_eq!((up.bottom, up.odds), (10.0, Some(0.5)));
        assert!((up.top - (10.0 + h)).abs() < 1e-9);
        // After a breakout: a staircase of two steps, the first on the old top.
        let mut out = inside.clone();
        out.push(Candle { t: 7, o: 9.5, h: 11.5, l: 9.5, c: 11.0, v: 0.0 });
        out.push(Candle { t: 8, o: 11.0, h: 11.6, l: 10.6, c: 11.2, v: 0.0 });
        let o = outlook(&out, &darvas(&out)).unwrap();
        assert_eq!(o.boxes.len(), 2);
        assert!((o.boxes[0].bottom - 10.0).abs() < 1e-9 && (o.boxes[0].top - (10.0 + h)).abs() < 1e-9);
        assert!((o.boxes[1].top - (10.0 + 2.0 * h)).abs() < 1e-9 && o.boxes[1].step == 2);
        assert!(o.text.starts_with("broke out of 8.00–10.00"), "{}", o.text);
    }

    #[test]
    fn trend_names_the_cross() {
        // 200 bars falling, then a long rise: the 50 ends above the 200.
        let mut v: Vec<f64> = (0..200).map(|i| 300.0 - i as f64).collect();
        v.extend((0..150).map(|i| 100.0 + 2.0 * i as f64));
        let s = signals(&closes(&v), |i| format!("bar {i}"));
        let t = s.iter().find(|x| x.name == "Trend").unwrap();
        assert_eq!(t.tone, Tone::Good);
        assert!(t.text.starts_with("golden cross on bar"), "{}", t.text);
    }
}
