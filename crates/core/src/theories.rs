//! Trading theories that can be worked out from the candles alone, drawn
//! on the chart as overlays, each with a plain-language reading.
//!
//! - Support and resistance: prices where the chart turned more than once.
//!   Buyers stepped in at a support before; sellers at a resistance.
//! - Fibonacci retracement: after a big move, pullbacks often pause near
//!   38.2%, 50% or 61.8% of it.
//! - Ichimoku cloud (Goichi Hosoda): a band built from the middle of recent
//!   ranges and pushed 26 bars into the future. Price above the cloud is an
//!   uptrend, below a downtrend, inside undecided; the cloud ahead shows
//!   where support or resistance will be.
//! - Trend channel: the straight line that best fits the last 100 closes,
//!   with lines two standard deviations either side, drawn on into the
//!   future. If the trend holds, the price should stay between them.
//! - Expected range: how far the price usually moves, from its own recent
//!   swings (volatility), as a cone into the future. About 2 days in 3 end
//!   inside the inner cone, 19 in 20 inside the outer one, if the next
//!   weeks are like the last ones.
//! - Dow theory: an uptrend makes higher highs and higher lows, a
//!   downtrend lower highs and lower lows.
//! - Weinstein's stages: against the 30-week (150-day) average, a stock is
//!   basing (1), advancing (2), topping (3) or declining (4).
//!
//! None of these predict anything for sure. They show what traders using
//! each theory would be watching.
//!
//! Every overlay is a list of [`Mark`]s in candle-index units (x can run
//! past the last candle, into the future), so each screen only needs to
//! know how to draw a line, an area and a box.

use crate::data::history::Candle;
use crate::studies::{Signal, Tone, atr, sma};

/// What a mark is, which sets its colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Ink {
    Support,
    Resistance,
    Fib,
    CloudUp,
    CloudDown,
    Channel,
    Cone,
}

/// One shape to draw. `x` is a candle index (fractional, may be in the
/// future), `y` a price.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "kind")]
pub enum Mark {
    Line {
        x0: f64,
        y0: f64,
        x1: f64,
        y1: f64,
        ink: Ink,
        dashed: bool,
        label: Option<String>,
    },
    /// The space between two lines that share their x values.
    Area {
        xs: Vec<f64>,
        top: Vec<f64>,
        bottom: Vec<f64>,
        ink: Ink,
    },
}

impl Mark {
    /// Moves every x left by `by` bars, for a chart that starts at `by`.
    pub fn shift(&mut self, by: f64) {
        match self {
            Mark::Line { x0, x1, .. } => {
                *x0 -= by;
                *x1 -= by;
            }
            Mark::Area { xs, .. } => xs.iter_mut().for_each(|x| *x -= by),
        }
    }

    /// Every price in the mark, for fitting the chart's scale.
    pub fn prices(&self) -> Vec<f64> {
        match self {
            Mark::Line { y0, y1, .. } => vec![*y0, *y1],
            Mark::Area { top, bottom, .. } => top.iter().chain(bottom).copied().collect(),
        }
    }
}

/// The overlays the theories can draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Theory {
    Levels,
    Fib,
    Cloud,
    Channel,
    Cone,
}

impl Theory {
    pub const ALL: [Theory; 5] = [Theory::Levels, Theory::Fib, Theory::Cloud, Theory::Channel, Theory::Cone];

    pub fn marks(self, candles: &[Candle], from: usize, ahead: usize) -> Vec<Mark> {
        match self {
            Theory::Levels => levels(candles, from, ahead),
            Theory::Fib => fibonacci(candles, from, ahead),
            Theory::Cloud => cloud(candles, from),
            Theory::Channel => channel(candles, ahead),
            Theory::Cone => cone(candles, ahead),
        }
    }
}

/// Bars on each side a swing high or low must beat.
const SWING: usize = 5;

/// Swing highs and lows: bars whose high (low) beats the `SWING` bars on
/// either side. Returns (index, price, is_high), oldest first.
pub fn swings(candles: &[Candle]) -> Vec<(usize, f64, bool)> {
    let n = candles.len();
    let mut out = Vec::new();
    for i in SWING..n.saturating_sub(SWING) {
        let around = || (i - SWING..=i + SWING).filter(move |&j| j != i);
        if around().all(|j| candles[j].h < candles[i].h) {
            out.push((i, candles[i].h, true));
        }
        if around().all(|j| candles[j].l > candles[i].l) {
            out.push((i, candles[i].l, false));
        }
    }
    out
}

/// A price level the chart turned at more than once.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Level {
    pub price: f64,
    pub touches: usize,
    pub first: usize,
}

/// Support and resistance: swing points within half an ATR of each other
/// are one level. Levels touched twice or more, nearest the price first;
/// at most three above and three below.
pub fn find_levels(candles: &[Candle], from: usize) -> (Vec<Level>, Vec<Level>) {
    let Some(last) = candles.last() else { return (vec![], vec![]) };
    let Some(a) = atr(candles, 14).last().copied().flatten() else { return (vec![], vec![]) };
    let mut pts: Vec<(usize, f64)> =
        swings(candles).into_iter().filter(|s| s.0 >= from.saturating_sub(60)).map(|s| (s.0, s.1)).collect();
    pts.sort_by(|x, y| x.1.total_cmp(&y.1));
    let mut levels: Vec<(Vec<f64>, usize)> = Vec::new();
    for (i, p) in pts {
        match levels.last_mut() {
            Some((ps, first)) if p - ps[0] <= a * 0.5 => {
                ps.push(p);
                *first = (*first).min(i);
            }
            _ => levels.push((vec![p], i)),
        }
    }
    let price = last.c;
    let mut out: Vec<Level> = levels
        .into_iter()
        .filter(|(ps, _)| ps.len() >= 2)
        .map(|(ps, first)| Level { price: ps.iter().sum::<f64>() / ps.len() as f64, touches: ps.len(), first })
        .collect();
    out.sort_by(|x, y| (x.price - price).abs().total_cmp(&(y.price - price).abs()));
    let above: Vec<Level> = out.iter().filter(|l| l.price > price).take(3).cloned().collect();
    let below: Vec<Level> = out.iter().filter(|l| l.price <= price).take(3).cloned().collect();
    (below, above)
}

fn levels(candles: &[Candle], from: usize, ahead: usize) -> Vec<Mark> {
    let n = candles.len() as f64;
    let (below, above) = find_levels(candles, from);
    let line = |l: &Level, ink: Ink, word: &str| Mark::Line {
        x0: l.first.max(from) as f64,
        y0: l.price,
        x1: n - 1.0 + ahead as f64,
        y1: l.price,
        ink,
        dashed: false,
        label: Some(format!("{word} ×{}", l.touches)),
    };
    below
        .iter()
        .map(|l| line(l, Ink::Support, "support"))
        .chain(above.iter().map(|l| line(l, Ink::Resistance, "resistance")))
        .collect()
}

/// The ratios traders watch, as shares of the move.
pub const FIB: [f64; 7] = [0.0, 0.236, 0.382, 0.5, 0.618, 0.786, 1.0];

/// The big move the retracement is measured on: the highest high and the
/// lowest low on the chart, from whichever came first to the other.
/// Returns (start index, start price, end index, end price).
pub fn swing_move(candles: &[Candle], from: usize) -> Option<(usize, f64, usize, f64)> {
    let shown = candles.get(from..)?;
    let (hi_at, hi) = shown.iter().enumerate().map(|(i, c)| (i + from, c.h)).max_by(|a, b| a.1.total_cmp(&b.1))?;
    let (lo_at, lo) = shown.iter().enumerate().map(|(i, c)| (i + from, c.l)).min_by(|a, b| a.1.total_cmp(&b.1))?;
    (hi > lo).then_some(if lo_at < hi_at { (lo_at, lo, hi_at, hi) } else { (hi_at, hi, lo_at, lo) })
}

fn fibonacci(candles: &[Candle], from: usize, ahead: usize) -> Vec<Mark> {
    let Some((s, sp, e, ep)) = swing_move(candles, from) else { return vec![] };
    let n = candles.len() as f64;
    FIB.iter()
        .map(|&r| {
            // A retracement goes back from the end of the move.
            let p = ep - (ep - sp) * r;
            Mark::Line {
                x0: s.min(e) as f64,
                y0: p,
                x1: n - 1.0 + ahead as f64,
                y1: p,
                ink: Ink::Fib,
                dashed: !(r == 0.382 || r == 0.5 || r == 0.618),
                label: Some(format!("{:.1}%", r * 100.0)),
            }
        })
        .collect()
}

/// Ichimoku's periods (Hosoda's own, for daily bars).
const TENKAN: usize = 9;
const KIJUN: usize = 26;
const SENKOU_B: usize = 52;
/// How far ahead the cloud is drawn.
pub const CLOUD_AHEAD: usize = 26;

fn mid_range(candles: &[Candle], i: usize, n: usize) -> Option<f64> {
    let w = candles.get((i + 1).checked_sub(n)?..=i)?;
    let hi = w.iter().map(|c| c.h).fold(f64::MIN, f64::max);
    let lo = w.iter().map(|c| c.l).fold(f64::MAX, f64::min);
    Some((hi + lo) / 2.0)
}

/// The cloud's two edges at each bar, the last 26 of them in the future:
/// (x, span A, span B).
pub fn ichimoku(candles: &[Candle]) -> Vec<(usize, f64, f64)> {
    (0..candles.len())
        .filter_map(|i| {
            let a = (mid_range(candles, i, TENKAN)? + mid_range(candles, i, KIJUN)?) / 2.0;
            let b = mid_range(candles, i, SENKOU_B)?;
            Some((i + CLOUD_AHEAD, a, b))
        })
        .collect()
}

fn cloud(candles: &[Candle], from: usize) -> Vec<Mark> {
    let pts: Vec<(usize, f64, f64)> = ichimoku(candles).into_iter().filter(|p| p.0 >= from).collect();
    // One area per stretch where the cloud keeps its colour.
    let mut out = Vec::new();
    let mut run: Vec<(usize, f64, f64)> = Vec::new();
    let flush = |run: &mut Vec<(usize, f64, f64)>, out: &mut Vec<Mark>| {
        if run.len() >= 2 {
            let up = run.iter().map(|p| p.1 - p.2).sum::<f64>() >= 0.0;
            out.push(Mark::Area {
                xs: run.iter().map(|p| p.0 as f64).collect(),
                top: run.iter().map(|p| p.1.max(p.2)).collect(),
                bottom: run.iter().map(|p| p.1.min(p.2)).collect(),
                ink: if up { Ink::CloudUp } else { Ink::CloudDown },
            });
        }
        if let Some(last) = run.last().copied() {
            run.clear();
            run.push(last);
        }
    };
    for p in pts {
        if let Some(q) = run.last()
            && (q.1 >= q.2) != (p.1 >= p.2)
        {
            run.push(p);
            flush(&mut run, &mut out);
            continue;
        }
        run.push(p);
    }
    flush(&mut run, &mut out);
    out
}

/// Bars the trend channel is fitted to.
pub const CHANNEL_BARS: usize = 100;

/// The best-fit line through the last closes: (first index, price there,
/// price change per bar, standard deviation around the line).
pub fn regression(candles: &[Candle]) -> Option<(usize, f64, f64, f64)> {
    let n = candles.len();
    let m = CHANNEL_BARS.min(n);
    if m < 20 {
        return None;
    }
    let s = n - m;
    let ys: Vec<f64> = candles[s..].iter().map(|c| c.c).collect();
    let mx = (m - 1) as f64 / 2.0;
    let my = ys.iter().sum::<f64>() / m as f64;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (x, y) in ys.iter().enumerate() {
        sxy += (x as f64 - mx) * (y - my);
        sxx += (x as f64 - mx).powi(2);
    }
    let slope = sxy / sxx;
    let a = my - slope * mx;
    let sd = (ys.iter().enumerate().map(|(x, y)| (y - (a + slope * x as f64)).powi(2)).sum::<f64>() / m as f64).sqrt();
    Some((s, a, slope, sd))
}

fn channel(candles: &[Candle], ahead: usize) -> Vec<Mark> {
    let Some((s, a, slope, sd)) = regression(candles) else { return vec![] };
    let n = candles.len();
    let at = |i: f64| a + slope * (i - s as f64);
    let (x0, xn, x1) = (s as f64, (n - 1) as f64, (n - 1 + ahead) as f64);
    let mut out = Vec::new();
    for (k, label) in [(0.0, "trend"), (2.0, "+2σ"), (-2.0, "−2σ")] {
        let off = k * sd;
        let line = |x0: f64, x1: f64, dashed: bool, label: Option<String>| Mark::Line {
            x0,
            y0: at(x0) + off,
            x1,
            y1: at(x1) + off,
            ink: Ink::Channel,
            dashed,
            label,
        };
        out.push(line(x0, xn, k != 0.0, None));
        // On into the future, dashed: the trend if it holds.
        if ahead > 0 {
            out.push(line(xn, x1, true, Some(label.into())));
        }
    }
    out
}

/// Daily log-return volatility over the last 60 bars.
pub fn volatility(candles: &[Candle]) -> Option<f64> {
    let n = candles.len();
    if n < 21 {
        return None;
    }
    let r: Vec<f64> = candles[n.saturating_sub(61)..].windows(2).map(|w| (w[1].c / w[0].c).ln()).collect();
    let m = r.iter().sum::<f64>() / r.len() as f64;
    Some((r.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (r.len() - 1) as f64).sqrt())
}

fn cone(candles: &[Candle], ahead: usize) -> Vec<Mark> {
    let (Some(sd), Some(last)) = (volatility(candles), candles.last()) else { return vec![] };
    if ahead == 0 {
        return vec![];
    }
    let n = candles.len() - 1;
    let xs: Vec<f64> = (0..=ahead).map(|h| (n + h) as f64).collect();
    let edge = |k: f64| -> (Vec<f64>, Vec<f64>) {
        (0..=ahead)
            .map(|h| {
                let w = k * sd * (h as f64).sqrt();
                (last.c * w.exp(), last.c * (-w).exp())
            })
            .unzip()
    };
    let (t2, b2) = edge(2.0);
    let (t1, b1) = edge(1.0);
    let end = (n + ahead) as f64;
    let label = |p: f64, text: &str| Mark::Line {
        x0: end,
        y0: p,
        x1: end,
        y1: p,
        ink: Ink::Cone,
        dashed: false,
        label: Some(text.into()),
    };
    vec![
        Mark::Area { xs: xs.clone(), top: t2.clone(), bottom: b2.clone(), ink: Ink::Cone },
        Mark::Area { xs, top: t1.clone(), bottom: b1.clone(), ink: Ink::Cone },
        label(t2[ahead], "95%"),
        label(t1[ahead], "68%"),
        label(b1[ahead], "68%"),
        label(b2[ahead], "95%"),
    ]
}

/// Plain-language readings of each theory for the latest bar.
pub fn signals(candles: &[Candle]) -> Vec<Signal> {
    let Some(last) = candles.last() else { return vec![] };
    let price = last.c;
    let n = candles.len();
    let mut out = Vec::new();
    let p = fmt;

    // Dow theory: the last two swing highs and lows.
    let sw = swings(candles);
    let highs: Vec<f64> = sw.iter().filter(|s| s.2).map(|s| s.1).collect();
    let lows: Vec<f64> = sw.iter().filter(|s| !s.2).map(|s| s.1).collect();
    if let ([.., h1, h2], [.., l1, l2]) = (highs.as_slice(), lows.as_slice()) {
        let (text, tone) = match (h2 > h1, l2 > l1) {
            (true, true) => ("uptrend: higher highs and higher lows", Tone::Good),
            (false, false) => ("downtrend: lower highs and lower lows", Tone::Bad),
            (true, false) => ("widening: a higher high but a lower low", Tone::Neutral),
            (false, true) => ("narrowing: a lower high but a higher low", Tone::Neutral),
        };
        out.push(Signal { name: "Dow", text: text.into(), tone });
    }

    // Weinstein: the 150-day (30-week) average and its slope.
    let ma = sma(candles, 150);
    if let (Some(m), Some(m0)) = (ma[n - 1], n.checked_sub(21).and_then(|i| ma[i])) {
        let slope = (m / m0 - 1.0) * 100.0;
        let flat = slope.abs() < 1.5;
        // Where the price came from: below today's average 120 bars ago
        // means it has risen into this flat spell.
        let rose = n >= 120 && candles[n - 120].c < m;
        let (text, tone) = match (price >= m, flat) {
            (true, false) if slope > 0.0 => ("stage 2, advancing: above a rising 30-week average", Tone::Good),
            (false, false) if slope < 0.0 => ("stage 4, declining: below a falling 30-week average", Tone::Bad),
            (_, true) if rose => ("stage 3, topping: the 30-week average has flattened after a rise", Tone::Neutral),
            (_, true) => ("stage 1, basing: the 30-week average has flattened after a fall", Tone::Neutral),
            (true, false) => ("above a falling 30-week average: a possible turn up", Tone::Neutral),
            (false, false) => ("below a rising 30-week average: a possible turn down", Tone::Neutral),
        };
        out.push(Signal { name: "Weinstein", text: text.into(), tone });
    }

    // Support and resistance.
    let (below, above) = find_levels(candles, n.saturating_sub(250));
    let text = match (below.first(), above.first()) {
        (Some(s), Some(r)) => {
            format!("support {} (×{}), resistance {} (×{})", p(s.price), s.touches, p(r.price), r.touches)
        }
        (Some(s), None) => format!("support {} (×{}), no resistance above: at highs", p(s.price), s.touches),
        (None, Some(r)) => format!("resistance {} (×{}), no support below", p(r.price), r.touches),
        (None, None) => "no level touched twice yet".into(),
    };
    out.push(Signal { name: "Levels", text, tone: Tone::Neutral });

    // Fibonacci.
    if let Some((_, sp, _, ep)) = swing_move(candles, n.saturating_sub(250)) {
        let back = (ep - price) / (ep - sp);
        let near = FIB.iter().min_by(|a, b| (*a - back).abs().total_cmp(&(*b - back).abs())).copied().unwrap_or(0.0);
        let dir = if ep > sp { "rise" } else { "fall" };
        let text = if back.abs() < 0.03 {
            format!("at the end of the {dir} from {} to {}", p(sp), p(ep))
        } else {
            format!(
                "{:.0}% back from the {dir} {}→{}, near the {:.1}% line ({})",
                back * 100.0,
                p(sp),
                p(ep),
                near * 100.0,
                p(ep - (ep - sp) * near)
            )
        };
        out.push(Signal { name: "Fibonacci", text, tone: Tone::Neutral });
    }

    // Ichimoku.
    let ich = ichimoku(candles);
    let now = ich.iter().find(|p| p.0 == n - 1);
    let ahead = ich.last();
    if let (Some(&(_, a, b)), Some(&(_, fa, fb))) = (now, ahead) {
        let (top, bot) = (a.max(b), a.min(b));
        let (pos, tone) = if price > top {
            ("above the cloud (uptrend)", Tone::Good)
        } else if price < bot {
            ("below the cloud (downtrend)", Tone::Bad)
        } else {
            ("inside the cloud (undecided)", Tone::Neutral)
        };
        let future = if fa >= fb { "the cloud ahead is green" } else { "the cloud ahead is red" };
        out.push(Signal { name: "Ichimoku", text: format!("{pos}; {future}"), tone });
    }

    // Trend channel.
    if let Some((s, a, slope, sd)) = regression(candles) {
        let mid = a + slope * (n - 1 - s) as f64;
        let per_month = slope * 21.0 / mid * 100.0;
        let z = if sd > 0.0 { (price - mid) / sd } else { 0.0 };
        let place = if z > 1.5 {
            "near the top of its channel"
        } else if z < -1.5 {
            "near the bottom of its channel"
        } else {
            "inside its channel"
        };
        let tone = if per_month > 0.5 {
            Tone::Good
        } else if per_month < -0.5 {
            Tone::Bad
        } else {
            Tone::Neutral
        };
        out.push(Signal { name: "Channel", text: format!("{per_month:+.1}% a month trend, price {place}"), tone });
    }

    // Expected range.
    if let Some(sd) = volatility(candles) {
        let w = sd * 21f64.sqrt();
        out.push(Signal {
            name: "Range",
            text: format!(
                "in a month: likely {}–{} (2 in 3), {}–{} (19 in 20)",
                p(price * (-w).exp()),
                p(price * w.exp()),
                p(price * (-2.0 * w).exp()),
                p(price * (2.0 * w).exp())
            ),
            tone: Tone::Neutral,
        });
    }
    out
}

fn fmt(p: f64) -> String {
    if p >= 1000.0 { format!("{p:.0}") } else { format!("{p:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wave(n: usize, trend: f64) -> Vec<Candle> {
        (0..n)
            .map(|i| {
                let f = i as f64;
                let c = 100.0 + f * trend + (f * 0.25).sin() * 5.0;
                Candle { t: i as i64, o: c - 0.3, h: c + 1.0, l: c - 1.0, c, v: 1000.0 }
            })
            .collect()
    }

    #[test]
    fn swings_find_the_turns() {
        let s = swings(&wave(100, 0.0));
        assert!(s.iter().filter(|s| s.2).count() >= 3);
        assert!(s.iter().filter(|s| !s.2).count() >= 3);
    }

    #[test]
    fn levels_cluster_repeated_turns() {
        let (below, above) = find_levels(&wave(200, 0.0), 0);
        assert!(!below.is_empty() && !above.is_empty());
        assert!(above[0].touches >= 2);
        assert!((above[0].price - 106.0).abs() < 1.5, "{:?}", above[0]);
    }

    #[test]
    fn channel_follows_a_rising_line() {
        let (_, a, slope, sd) = regression(&wave(150, 0.5)).unwrap();
        assert!((slope - 0.5).abs() < 0.1, "{slope}");
        assert!(sd < 5.0 && a > 100.0);
        let m = channel(&wave(150, 0.5), 20);
        assert_eq!(m.len(), 6);
    }

    #[test]
    fn cloud_reaches_into_the_future() {
        let c = wave(120, 0.3);
        let ich = ichimoku(&c);
        assert_eq!(ich.last().unwrap().0, 119 + CLOUD_AHEAD);
        let marks = cloud(&c, 0);
        let max_x = marks
            .iter()
            .filter_map(|m| match m {
                Mark::Area { xs, .. } => xs.last().copied(),
                _ => None,
            })
            .fold(0.0, f64::max);
        assert_eq!(max_x, (119 + CLOUD_AHEAD) as f64);
    }

    #[test]
    fn cone_widens_with_time() {
        let m = cone(&wave(100, 0.2), 10);
        let Mark::Area { top, bottom, .. } = &m[0] else { panic!() };
        assert_eq!(top[0], bottom[0]);
        assert!(top[10] - bottom[10] > top[2] - bottom[2]);
    }

    #[test]
    fn fib_lines_span_the_move() {
        let c = wave(100, 1.0);
        let (_, sp, _, ep) = swing_move(&c, 0).unwrap();
        assert!(ep > sp);
        let m = fibonacci(&c, 0, 5);
        assert_eq!(m.len(), FIB.len());
    }

    #[test]
    fn readings_name_the_trend() {
        let s = signals(&wave(300, 0.4));
        let get = |n: &str| s.iter().find(|x| x.name == n).map(|x| x.text.clone()).unwrap_or_default();
        assert!(get("Dow").starts_with("uptrend"), "{s:?}");
        assert!(get("Weinstein").starts_with("stage 2"), "{s:?}");
        assert!(get("Channel").contains("a month trend"), "{s:?}");
        assert!(get("Ichimoku").contains("cloud"), "{s:?}");
    }
}
