//! A price chart drawn with text characters, made to look smooth.
//!
//! Candles use thin box-drawing strokes (┃ body, │ wick) and the half-cell
//! versions (╹ ╻ ╿ ╽ ╵ ╷), so every row of the terminal holds two price
//! levels. Lines (moving averages, bands, the close in line mode) use
//! Braille dots, which give each cell a 2×4 grid. Darvas boxes are tinted
//! backgrounds with dotted edges. Nothing is drawn as solid blocks, which is
//! what makes terminal charts look pixelated.
//!
//! When the terminal can show pictures (see `graphics`), the plot and the
//! volume pane are painted as one real image instead, with anti-aliased
//! lines and true candle widths. The price axis and dates stay as text
//! either way, so they are as sharp as the rest of the screen.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};

use crate::data::history::Candle;
use crate::graphics::{Canvas, Gfx, Slot, rgba};
use crate::studies::{Band, DarvasBox, Path, Projected};
use crate::theories::{Ink, Mark};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartStyle {
    Candles,
    Line,
}

impl ChartStyle {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "candles" | "candle" | "candlestick" | "candlesticks" => Some(Self::Candles),
            "line" => Some(Self::Line),
            _ => None,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::Candles => "candles",
            Self::Line => "line",
        }
    }
}

pub struct Colors {
    pub up: Color,
    pub down: Color,
    pub axis: Color,
    pub grid: Color,
    pub boxes: Color,
    pub box_fill: Color,
    pub ma_fast: Color,
    pub ma_slow: Color,
    pub band: Color,
    /// Volume bars, muted so they don't compete with the candles.
    pub vol_up: Color,
    pub vol_down: Color,
    /// Fibonacci lines, the trend channel, the expected-range cone and the
    /// Graham value line.
    pub fib: Color,
    pub channel: Color,
    pub cone: Color,
    pub graham: Color,
    /// The panel colour, which tints are mixed towards.
    pub paper: Color,
}

impl Colors {
    fn ink(&self, ink: Ink) -> Color {
        match ink {
            Ink::Support | Ink::CloudUp => self.up,
            Ink::Resistance | Ink::CloudDown => self.down,
            Ink::Fib => self.fib,
            Ink::Channel => self.channel,
            Ink::Cone => self.cone,
        }
    }

    fn path(&self, p: Path) -> Color {
        match p {
            Path::Up => self.up,
            Path::Down => self.down,
            Path::Flat => self.boxes,
        }
    }
}

/// Cuts a line at bar `max`, so nothing is drawn past the chart's end.
fn clip(x0: f64, y0: f64, x1: f64, y1: f64, max: f64) -> Option<(f64, f64, f64, f64)> {
    if x0 > max {
        return None;
    }
    if x1 <= max || x1 == x0 {
        return Some((x0, y0, x1.min(max), y1));
    }
    Some((x0, y0, max, y0 + (y1 - y0) * (max - x0) / (x1 - x0)))
}

/// `a` faded towards `paper`: 0 is all paper, 1 all `a`. Only for RGB.
pub fn mix(a: Color, paper: Color, alpha: f32) -> Color {
    match (a, paper) {
        (Color::Rgb(r, g, b), Color::Rgb(pr, pg, pb)) => {
            let m = |x: u8, y: u8| (y as f32 + (x as f32 - y as f32) * alpha).round() as u8;
            Color::Rgb(m(r, pr), m(g, pg), m(b, pb))
        }
        _ => paper,
    }
}

/// Everything to draw, all indexed like `candles`.
pub struct ChartData<'a> {
    pub candles: &'a [Candle],
    pub style: ChartStyle,
    pub ma_fast: Option<&'a [Option<f64>]>,
    pub ma_slow: Option<&'a [Option<f64>]>,
    pub bands: Option<&'a [Option<Band>]>,
    pub boxes: &'a [DarvasBox],
    /// Boxes projected past the last candle, and the theories' overlays.
    pub projected: &'a [Projected],
    /// The AI analyst's forecast: candles after the last real one, drawn
    /// as ghosts (outlined, see-through).
    pub ghosts: &'a [Candle],
    pub marks: &'a [Mark],
    /// Graham's value per share: a line the price is above or below, with
    /// a dot where a close crossed it.
    pub graham: Option<f64>,
    /// Empty bars to leave after the last candle, for what's projected.
    pub future: usize,
    /// Labels for the x axis: (candle index, text).
    pub x_labels: Vec<(usize, String)>,
    pub price_label: fn(f64) -> String,
    /// How much of the chart to draw from the left, 0 to 1. Below 1 while
    /// a new chart sweeps in; 1 otherwise.
    pub reveal: f32,
}

/// About how many bars share one column when there are more bars than
/// columns, rounded for the header ("≈3 bars per candle"). 1 means none.
pub fn per_column(n: usize, cols: u16) -> usize {
    let cols = (cols as usize).max(1);
    if n <= cols { 1 } else { (n as f64 / cols as f64).round().max(2.0) as usize }
}

/// Which candles go in each column: every column gets its share, so the
/// chart always fills the width.
fn buckets(n: usize, cols: usize) -> Vec<std::ops::Range<usize>> {
    if n <= cols {
        return (0..n).map(|i| i..i + 1).collect();
    }
    (0..cols).map(|x| x * n / cols..(x + 1) * n / cols).filter(|r| !r.is_empty()).collect()
}

/// Width of the price axis on the right.
pub const AXIS_W: u16 = 11;

/// Draws the chart. With `gfx` and a terminal that shows pictures, the
/// plot is a real image; otherwise it is text.
pub fn render(data: &ChartData, c: &Colors, area: Rect, buf: &mut Buffer, gfx: Option<&Gfx>) {
    if area.width < AXIS_W + 4 || area.height < 3 || data.candles.is_empty() {
        return;
    }
    let full = Rect { width: area.width - AXIS_W, height: area.height - 1, ..area };
    // Volume gets the bottom fifth when the source reports it and there's room.
    let has_volume = data.candles.iter().any(|k| k.v > 0.0);
    let vol_h = if has_volume && full.height >= 12 { (full.height / 5).max(2) } else { 0 };
    let plot = Rect { height: full.height - vol_h, ..full };
    let vol_area = Rect { y: plot.bottom(), height: vol_h, ..full };
    let n = data.candles.len();
    // Columns cover the candles and the empty future after them.
    let all_groups = buckets(n + data.future, plot.width as usize);
    // With few candles, leave a gap column between them so they read as bars.
    let step = if all_groups.len() * 2 <= plot.width as usize { 2 } else { 1 };
    let bucket_x = |b: usize| plot.x + (b * step) as u16;
    let x_of = |i: usize| bucket_x(all_groups.partition_point(|g| g.end <= i).min(all_groups.len() - 1));
    // A fractional or future bar index, to a column.
    let x_at = |x: f64| x_of(x.max(0.0).round() as usize).min(plot.right() - 1);
    let groups: Vec<std::ops::Range<usize>> =
        all_groups.iter().filter(|g| g.start < n).map(|g| g.start..g.end.min(n)).collect();

    // Merge candles into one per column.
    let buckets: Vec<Candle> = groups
        .iter()
        .map(|g| &data.candles[g.clone()])
        .map(|ch| Candle {
            t: ch[0].t,
            o: ch[0].o,
            c: ch[ch.len() - 1].c,
            h: ch.iter().map(|k| k.h).fold(f64::MIN, f64::max),
            l: ch.iter().map(|k| k.l).fold(f64::MAX, f64::min),
            v: ch.iter().map(|k| k.v).sum(),
        })
        .collect();

    // Price range, including whatever overlays are shown.
    let mut lo = f64::MAX;
    let mut hi = f64::MIN;
    let mut see = |v: f64| {
        if v.is_finite() {
            lo = lo.min(v);
            hi = hi.max(v);
        }
    };
    for k in &buckets {
        match data.style {
            ChartStyle::Candles => {
                see(k.h);
                see(k.l);
            }
            ChartStyle::Line => see(k.c),
        }
    }
    for line in [data.ma_fast, data.ma_slow].into_iter().flatten() {
        line.iter().flatten().for_each(|v| see(*v));
    }
    if let Some(b) = data.bands {
        b.iter().flatten().for_each(|b| {
            see(b.lower);
            see(b.upper);
        });
    }
    for b in data.projected.iter().filter(|b| b.start < n + data.future) {
        see(b.top);
        see(b.bottom);
    }
    for g in data.ghosts {
        see(g.h);
        see(g.l);
    }
    for m in data.marks {
        m.prices().into_iter().for_each(&mut see);
    }
    // Graham's value joins the scale only when it is near the price; when
    // it is far off, its tag sits on the axis edge instead.
    if let Some(g) = data.graham
        && hi > lo
    {
        let span = hi - lo;
        if g < hi + span * 0.35 && g > lo - span * 0.35 {
            lo = lo.min(g);
            hi = hi.max(g);
        }
    }
    if hi <= lo {
        hi = lo + lo.abs().max(1.0) * 0.01;
        lo -= lo.abs().max(1.0) * 0.01;
    }
    let pad = (hi - lo) * 0.04;
    let (lo, hi) = (lo - pad, hi + pad);
    let rows = plot.height as f64;
    // 0.0 at the top of the plot, 1.0 at the bottom.
    let frac = |p: f64| ((hi - p) / (hi - lo)).clamp(0.0, 0.999_999);

    // --- price grid and axis labels
    let label_rows: Vec<u16> = {
        let n = (plot.height / 4).clamp(2, 6);
        (0..n).map(|i| plot.y + (i * (plot.height - 1)) / (n - 1)).collect()
    };
    for &y in &label_rows {
        let p = hi - (y - plot.y) as f64 / rows * (hi - lo) - (hi - lo) / rows / 2.0;
        buf.set_string(plot.right() + 1, y, (data.price_label)(p), Style::new().fg(c.axis));
    }
    let rising = data.candles.last().map(|k| k.c) >= data.candles.first().map(|k| k.o);

    // --- as a picture, when the terminal can show one
    let pixel_area = Rect { height: plot.height + vol_h, ..plot };
    if let Some(gfx) = gfx
        && let Some(mut canvas) = gfx.canvas(pixel_area)
    {
        let rel_rows: Vec<u16> = label_rows.iter().map(|y| y - plot.y).collect();
        let px =
            Pixels { lo, hi, cols: plot.width, plot_rows: plot.height, vol_rows: vol_h, label_rows: &rel_rows, rising };
        let slot_cols = px.paint(&mut canvas, data, c);
        if data.reveal < 1.0 {
            wipe(&mut canvas, data.reveal, c.boxes);
        }
        gfx.show(Slot::Chart, pixel_area, canvas, buf);
        if vol_h > 0 {
            let max_v = data.candles.iter().map(|k| k.v).fold(0.0, f64::max);
            buf.set_string(
                plot.right() + 1,
                vol_area.y,
                format!("Vol {}", short_number(max_v)),
                Style::new().fg(c.axis),
            );
        }
        price_tag(data, c, plot, frac, rows, rising, buf);
        graham_tag(data, c, plot, lo, hi, buf);
        time_labels(
            data,
            c,
            plot,
            full.bottom(),
            |i| plot.x + slot_cols(i).min(plot.width.saturating_sub(1) as f32) as u16,
            buf,
        );
        return;
    }
    for &y in &label_rows {
        for x in plot.x..plot.right() {
            buf[(x, y)].set_symbol("┈").set_fg(c.grid);
        }
    }

    // --- Darvas boxes: tinted background, dotted edges
    let mut dots = Dots::new(plot);
    for b in data.boxes {
        let x0 = x_of(b.start);
        let x1 = x_of(b.end).max(x0);
        let y0 = plot.y + (frac(b.top) * rows) as u16;
        let y1 = plot.y + (frac(b.bottom) * rows) as u16;
        for y in y0..=y1.min(plot.bottom() - 1) {
            for x in x0..=x1.min(plot.right() - 1) {
                buf[(x, y)].set_bg(c.box_fill);
            }
        }
        let (sx0, sx1) = ((x0 - plot.x) as i32 * 2, (x1 - plot.x) as i32 * 2 + 1);
        let sy = |p: f64| (frac(p) * rows * 4.0) as i32;
        dots.line(sx0, sy(b.top), sx1, sy(b.top), c.boxes);
        dots.line(sx0, sy(b.bottom), sx1, sy(b.bottom), c.boxes);
    }
    let sy = |p: f64| (frac(p) * rows * 4.0) as i32;
    let sx = |x: u16| (x - plot.x) as i32 * 2;
    let row = |p: f64| plot.y + (frac(p) * rows) as u16;

    // --- areas (the cloud, the cone): a tint behind each column
    for m in data.marks {
        let Mark::Area { xs, top, bottom, ink } = m else { continue };
        let last_bar = (n + data.future) as f64 - 1.0;
        let keep = xs.iter().take_while(|x| **x <= last_bar).count();
        let (xs, top, bottom) = (&xs[..keep], &top[..keep], &bottom[..keep]);
        let tint = mix(c.ink(*ink), c.paper, if *ink == Ink::Cone { 0.10 } else { 0.16 });
        for k in 0..xs.len() {
            let x = x_at(xs[k]);
            let next = xs.get(k + 1).map(|v| x_at(*v)).unwrap_or(x);
            for col in x..=next.max(x) {
                for y in row(top[k])..=row(bottom[k]).min(plot.bottom() - 1) {
                    buf[(col.min(plot.right() - 1), y)].set_bg(tint);
                }
            }
        }
        for edge in [top, bottom] {
            for k in 1..xs.len() {
                dots.line(
                    sx(x_at(xs[k - 1])),
                    sy(edge[k - 1]),
                    sx(x_at(xs[k])),
                    sy(edge[k]),
                    mix(c.ink(*ink), c.paper, 0.6),
                );
            }
        }
    }

    // --- the future: a faint line where today ends
    if data.future > 0 {
        let now = x_of(n - 1) + 1;
        if now < plot.right() {
            for y in plot.y..plot.bottom() {
                if buf[(now, y)].symbol() == " " {
                    buf[(now, y)].set_symbol("┊").set_fg(c.grid);
                }
            }
        }
    }

    // --- projected boxes: dotted outlines, the likelier side brighter
    let mut odds_labels: Vec<(u16, u16, String, Color)> = Vec::new();
    for b in data.projected {
        let last_bar = n + data.future - 1;
        if b.start > last_bar {
            continue;
        }
        let (x0, x1) = (x_at(b.start as f64), x_at(b.end.min(last_bar) as f64));
        let color = if b.step > 1 { mix(c.path(b.path), c.paper, 0.55) } else { c.path(b.path) };
        let (t, bo) = (sy(b.top), sy(b.bottom));
        let (l, r) = (sx(x0), sx(x1) + 1);
        // Every other dot, so it reads as dashed: not a real box yet.
        for xx in (l..=r).step_by(2) {
            dots.set(xx, t, color);
            dots.set(xx, bo, color);
        }
        for yy in (t..=bo).step_by(2) {
            dots.set(l, yy, color);
            dots.set(r, yy, color);
        }
        if let Some(p) = b.odds {
            let arrow = match b.path {
                Path::Up => "↑",
                Path::Down => "↓",
                Path::Flat => "",
            };
            let y = if b.path == Path::Down { row(b.bottom).saturating_sub(1) } else { row(b.top) + 1 };
            odds_labels.push((x0 + 1, y, format!("{arrow}{:.0}%", p * 100.0), color));
        }
    }

    // --- theory lines (levels, Fibonacci, the channel)
    let mut line_labels: Vec<(u16, u16, String, Color)> = Vec::new();
    for m in data.marks {
        let Mark::Line { x0, y0, x1, y1, ink, dashed, label } = m else { continue };
        let Some((x0, y0, x1, y1)) = clip(*x0, *y0, *x1, *y1, (n + data.future) as f64 - 1.0) else { continue };
        let (x0, y0, x1, y1) = (&x0, &y0, &x1, &y1);
        let color = c.ink(*ink);
        let (a, b) = ((sx(x_at(*x0)), sy(*y0)), (sx(x_at(*x1)) + 1, sy(*y1)));
        if *dashed {
            dots.dashed(a.0, a.1, b.0, b.1, color);
        } else {
            dots.line(a.0, a.1, b.0, b.1, color);
        }
        if let Some(text) = label {
            let x = x_at(*x1).saturating_sub(text.chars().count() as u16).max(plot.x);
            line_labels.push((x, row(*y1).saturating_sub(1).max(plot.y), text.clone(), color));
        }
    }

    // --- Graham's value: a dashed line, a dot where a close crossed it
    let graham_row = data.graham.filter(|g| *g <= hi && *g >= lo).map(|g| {
        let y = sy(g);
        dots.dashed(0, y, plot.width as i32 * 2 - 1, y, c.graham);
        row(g)
    });

    // --- lines: bands, then averages, then the close in line mode
    let plot_line = |dots: &mut Dots, values: &dyn Fn(usize) -> Option<f64>, color: Color| {
        let mut prev: Option<(i32, i32)> = None;
        for (b, g) in groups.iter().enumerate() {
            // A column shows its bucket's last value.
            let i = g.end - 1;
            let Some(v) = values(i) else {
                prev = None;
                continue;
            };
            let p = ((bucket_x(b) - plot.x) as i32 * 2, (frac(v) * rows * 4.0) as i32);
            match prev {
                Some(q) => dots.line(q.0, q.1, p.0, p.1, color),
                None => dots.line(p.0, p.1, p.0, p.1, color),
            }
            prev = Some(p);
        }
    };
    if let Some(bands) = data.bands {
        plot_line(&mut dots, &|i| bands[i].map(|b| b.upper), c.band);
        plot_line(&mut dots, &|i| bands[i].map(|b| b.lower), c.band);
    }
    if let Some(v) = data.ma_slow {
        plot_line(&mut dots, &|i| v[i], c.ma_slow);
    }
    if let Some(v) = data.ma_fast {
        plot_line(&mut dots, &|i| v[i], c.ma_fast);
    }
    if data.style == ChartStyle::Line {
        let candles = data.candles;
        plot_line(&mut dots, &|i| Some(candles[i].c), if rising { c.up } else { c.down });
    }

    // --- candles, drawn over the dots
    let mut taken = vec![false; plot.width as usize * plot.height as usize];
    if data.style == ChartStyle::Candles {
        for (b, k) in buckets.iter().enumerate() {
            let x = bucket_x(b);
            if x >= plot.right() {
                break;
            }
            let half = |p: f64| (frac(p) * rows * 2.0) as usize;
            let (wick_top, wick_bot) = (half(k.h), half(k.l));
            let (body_top, body_bot) = (half(k.o.max(k.c)), half(k.o.min(k.c)));
            let color = if k.c >= k.o { c.up } else { c.down };
            for row in wick_top / 2..=wick_bot / 2 {
                let part = |h: usize| {
                    if (body_top..=body_bot).contains(&h) {
                        2
                    } else if (wick_top..=wick_bot).contains(&h) {
                        1
                    } else {
                        0
                    }
                };
                let sym = match (part(row * 2), part(row * 2 + 1)) {
                    (2, 2) => "┃",
                    (1, 1) => "│",
                    (2, 0) => "╹",
                    (0, 2) => "╻",
                    (1, 0) => "╵",
                    (0, 1) => "╷",
                    (2, 1) => "╿",
                    (1, 2) => "╽",
                    _ => continue,
                };
                let y = plot.y + row as u16;
                buf[(x, y)].set_symbol(sym).set_fg(color);
                taken[(y - plot.y) as usize * plot.width as usize + (x - plot.x) as usize] = true;
            }
        }
    }
    // --- the analyst's ghost candles: same strokes, faded, in the future
    for (i, k) in data.ghosts.iter().enumerate() {
        let x = x_at((n + i) as f64);
        if x >= plot.right() {
            break;
        }
        let half = |p: f64| (frac(p) * rows * 2.0) as usize;
        let (wick_top, wick_bot) = (half(k.h), half(k.l));
        let (body_top, body_bot) = (half(k.o.max(k.c)), half(k.o.min(k.c)));
        let color = mix(if k.c >= k.o { c.up } else { c.down }, c.paper, 0.6);
        for row in wick_top / 2..=wick_bot / 2 {
            let part = |h: usize| {
                if (body_top..=body_bot).contains(&h) {
                    2
                } else if (wick_top..=wick_bot).contains(&h) {
                    1
                } else {
                    0
                }
            };
            let sym = match (part(row * 2), part(row * 2 + 1)) {
                (2, 2) => "┇",
                (1, 1) => "╎",
                (2, 0) => "╹",
                (0, 2) => "╻",
                (1, 0) => "╵",
                (0, 1) => "╷",
                (2, 1) => "╿",
                (1, 2) => "╽",
                _ => continue,
            };
            let y = plot.y + row as u16;
            buf[(x, y)].set_symbol(sym).set_fg(color);
            taken[(y - plot.y) as usize * plot.width as usize + (x - plot.x) as usize] = true;
        }
    }
    dots.draw(buf, &taken);
    for (x, y, text, color) in line_labels.into_iter().chain(odds_labels) {
        if y < plot.bottom() && x < plot.right() {
            let room = (plot.right() - x) as usize;
            buf.set_string(x, y, text.chars().take(room).collect::<String>(), Style::new().fg(color));
        }
    }
    // The future's label, at the top right of today's line.
    let now = x_of(n - 1) + 1;
    if data.future > 0 && now < plot.right() {
        let room = plot.right() - now - 1;
        let label = if !data.ghosts.is_empty() && room >= 6 {
            "AI guess"
        } else if room >= 10 {
            "projected"
        } else {
            "next"
        };
        if room as usize >= label.len() {
            buf.set_string(now + 1, plot.y, label, Style::new().fg(c.axis));
        }
    }
    if let (Some(g), Some(y)) = (data.graham, graham_row) {
        for x in crate::valuation::crosses(data.candles, g) {
            let col = x_of(x.at);
            if col < plot.right() {
                buf[(col, y)].set_symbol(if x.up { "▲" } else { "▼" }).set_fg(if x.up { c.up } else { c.down });
            }
        }
        if plot.width > 20 {
            buf.set_string(plot.x + 1, y.saturating_sub(1).max(plot.y), "Graham value", Style::new().fg(c.graham));
        }
    }

    price_tag(data, c, plot, frac, rows, rising, buf);
    graham_tag(data, c, plot, lo, hi, buf);

    // --- volume: thin bars, two levels per row, like the candles
    if vol_h > 0 {
        let max_v = buckets.iter().map(|k| k.v).fold(0.0, f64::max);
        for (b, k) in buckets.iter().enumerate() {
            let x = bucket_x(b);
            if x >= vol_area.right() || max_v <= 0.0 {
                break;
            }
            let halves = ((k.v / max_v) * vol_h as f64 * 2.0).round() as u16;
            let color = if k.c >= k.o { c.vol_up } else { c.vol_down };
            for h in 0..halves.div_ceil(2) {
                let y = vol_area.bottom() - 1 - h;
                let sym = if h * 2 + 1 == halves { "╻" } else { "┃" };
                buf[(x, y)].set_symbol(sym).set_fg(color);
            }
        }
        buf.set_string(plot.right() + 1, vol_area.y, format!("Vol {}", short_number(max_v)), Style::new().fg(c.axis));
    }

    // A chart sweeping in: blank what the sweep hasn't reached yet, with
    // a faint violet edge where it is.
    if data.reveal < 1.0 {
        let cut = plot.x + (data.reveal.clamp(0.0, 1.0) * plot.width as f32) as u16;
        for y in plot.y..vol_area.bottom() {
            for x in cut..plot.right() {
                buf[(x, y)].reset();
            }
            if cut < plot.right() {
                buf[(cut, y)].set_symbol("▏").set_fg(c.boxes);
            }
        }
    }

    time_labels(data, c, plot, full.bottom(), x_of, buf);
}

/// Clears the canvas right of `frac` of its width (back to the panel
/// colour) and draws a soft violet edge there, for a chart sweeping in.
fn wipe(cv: &mut Canvas, frac: f32, edge: Color) {
    let w = cv.pixmap.width() as usize;
    let cut = ((frac.clamp(0.0, 1.0) * w as f32) as usize).min(w);
    let (r, g, b) = cv.paper;
    let data = cv.pixmap.data_mut();
    for row in data.chunks_mut(w * 4) {
        for px in row[cut * 4..].chunks_mut(4) {
            px.copy_from_slice(&[r, g, b, 255]);
        }
    }
    let (x, h) = (cut as f32, cv.height());
    for (i, a) in [0.10f32, 0.22, 0.45].into_iter().enumerate() {
        let dx = x - 6.0 + i as f32 * 2.5;
        cv.line((dx, 0.0), (dx, h), 2.0, rgba(edge, a), None);
    }
    cv.line((x, 0.0), (x, h), 1.5 * cv.scale, rgba(edge, 0.85), None);
}

/// The last price, highlighted on the axis.
fn price_tag(
    data: &ChartData,
    c: &Colors,
    plot: Rect,
    frac: impl Fn(f64) -> f64,
    rows: f64,
    rising: bool,
    buf: &mut Buffer,
) {
    if let Some(k) = data.candles.last() {
        let y = plot.y + (frac(k.c) * rows) as u16;
        let color = if rising { c.up } else { c.down };
        let text = format!(" {:<w$}", (data.price_label)(k.c), w = (AXIS_W - 1) as usize);
        buf.set_string(plot.right(), y, text, Style::new().fg(Color::Black).bg(color));
    }
}

/// Graham's value on the price axis; at the top or bottom edge with an
/// arrow when it is off the chart.
fn graham_tag(data: &ChartData, c: &Colors, plot: Rect, lo: f64, hi: f64, buf: &mut Buffer) {
    let Some(g) = data.graham else { return };
    let label = (data.price_label)(g);
    let (y, text) = if g > hi {
        (plot.y, format!("▲{label}"))
    } else if g < lo {
        (plot.bottom() - 1, format!("▼{label}"))
    } else {
        (
            plot.y + (((hi - g) / (hi - lo)) * plot.height as f64).min(plot.height as f64 - 1.0) as u16,
            format!(" {label}"),
        )
    };
    // The last price's tag wins its row.
    if let Some(k) = data.candles.last()
        && plot.y + (((hi - k.c) / (hi - lo)) * plot.height as f64) as u16 == y
    {
        return;
    }
    let text = format!("{:<w$}", text, w = AXIS_W as usize);
    buf.set_string(plot.right(), y, text, Style::new().fg(Color::Black).bg(c.graham));
}

/// Dates under the chart. `x_of` gives the column of a candle.
fn time_labels(data: &ChartData, c: &Colors, plot: Rect, y: u16, x_of: impl Fn(usize) -> u16, buf: &mut Buffer) {
    let mut next_free = plot.x;
    for (i, text) in &data.x_labels {
        let x = x_of(*i).min(plot.right().saturating_sub(text.chars().count() as u16));
        if x >= next_free {
            buf.set_string(x, y, text, Style::new().fg(c.axis));
            next_free = x + text.chars().count() as u16 + 2;
        }
    }
}

/// The chart as a picture. Prices map to pixels the same way they map to
/// text rows, so the grid lines sit exactly on their axis labels.
struct Pixels<'a> {
    lo: f64,
    hi: f64,
    cols: u16,
    plot_rows: u16,
    vol_rows: u16,
    /// Grid rows, counted from the top of the plot.
    label_rows: &'a [u16],
    rising: bool,
}

impl Pixels<'_> {
    /// Paints everything, and returns where each candle landed, in columns
    /// from the left of the plot (for the date labels).
    fn paint(&self, cv: &mut Canvas, data: &ChartData, c: &Colors) -> impl Fn(usize) -> f32 + use<> {
        let (w, h) = (cv.width(), cv.height());
        let cell_h = h / (self.plot_rows + self.vol_rows) as f32;
        let plot_h = self.plot_rows as f32 * cell_h;
        let (lo, hi) = (self.lo, self.hi);
        let y = move |p: f64| ((hi - p) / (hi - lo)) as f32 * plot_h;

        // Merge candles only when they'd be thinner than 3 pixels each.
        let n = data.candles.len();
        let total = n + data.future;
        let per = total.div_ceil((w / 3.0).max(1.0) as usize).max(1);
        let merged: Vec<Candle> = data
            .candles
            .chunks(per)
            .map(|ch| Candle {
                t: ch[0].t,
                o: ch[0].o,
                c: ch[ch.len() - 1].c,
                h: ch.iter().map(|k| k.h).fold(f64::MIN, f64::max),
                l: ch.iter().map(|k| k.l).fold(f64::MAX, f64::min),
                v: ch.iter().map(|k| k.v).sum(),
            })
            .collect();
        let slot = w / total.div_ceil(per).max(1) as f32;
        let cx = move |i: usize| ((i / per) as f32 + 0.5) * slot;
        // A fractional or future bar index, to pixels.
        let fx = move |x: f64| ((x.max(0.0) / per as f64) as f32 + 0.5) * slot;

        // Grid lines on the label rows, and the line above the volume pane.
        for r in self.label_rows {
            let gy = (*r as f32 + 0.5) * cell_h;
            cv.line((0.0, gy), (w, gy), 1.0, rgba(c.grid, 1.0), None);
        }
        if self.vol_rows > 0 {
            cv.line((0.0, plot_h), (w, plot_h), 1.0, rgba(c.grid, 1.0), None);
        }

        // Areas: the Ichimoku cloud and the expected-range cone.
        for m in data.marks {
            if let Mark::Area { xs, top, bottom, ink } = m {
                let keep = xs.iter().take_while(|x| **x <= (total - 1) as f64).count();
                let (xs, top, bottom) = (&xs[..keep], &top[..keep], &bottom[..keep]);
                let up: Vec<(f32, f32)> = xs.iter().zip(top).map(|(x, p)| (fx(*x), y(*p))).collect();
                let dn: Vec<(f32, f32)> = xs.iter().zip(bottom).map(|(x, p)| (fx(*x), y(*p))).collect();
                let col = c.ink(*ink);
                cv.fill_between(&up, &dn, rgba(col, if *ink == Ink::Cone { 0.09 } else { 0.14 }));
                cv.polyline(&up, 1.0, rgba(col, 0.45), None);
                cv.polyline(&dn, 1.0, rgba(col, 0.45), None);
            }
        }

        // The future: a faint wash right of today, edged with a dashed line.
        if data.future > 0 && n > 0 {
            let x = cx(n - 1) + slot / 2.0;
            cv.rect(x, 0.0, w - x, plot_h, rgba(c.grid, 0.35));
            cv.line((x, 0.0), (x, plot_h), 1.0, rgba(c.axis, 0.5), Some((3.0, 4.0)));
        }

        // Darvas boxes: a faint fill with dashed top and bottom.
        for b in data.boxes {
            let (x0, x1) = (cx(b.start) - slot / 2.0, cx(b.end) + slot / 2.0);
            let (y0, y1) = (y(b.top), y(b.bottom));
            cv.rect(x0, y0, x1 - x0, y1 - y0, rgba(c.boxes, 0.09));
            cv.line((x0, y0), (x1, y0), 1.0, rgba(c.boxes, 0.9), Some((4.0, 3.0)));
            cv.line((x0, y1), (x1, y1), 1.0, rgba(c.boxes, 0.9), Some((4.0, 3.0)));
        }

        // Projected boxes: dashed outlines in the colour of their path,
        // brighter for the likelier side, fainter further out.
        for b in data.projected.iter().filter(|b| b.start < total) {
            let (x0, x1) = (fx(b.start as f64) - slot / 2.0, fx(b.end.min(total - 1) as f64) + slot / 2.0);
            let (y0, y1) = (y(b.top), y(b.bottom));
            let strength = match (b.step, b.odds) {
                (1, Some(p)) => 0.45 + 0.5 * p as f32,
                (1, None) => 0.8,
                _ => 0.4,
            };
            let col = c.path(b.path);
            cv.rect(x0, y0, x1 - x0, y1 - y0, rgba(col, 0.06 * strength + 0.02));
            let dash = Some((5.0, 4.0));
            cv.polyline(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1), (x0, y0)], 1.2, rgba(col, strength), dash);
            // How likely, as a bar along the box's inner edge: a full bar
            // is 100%.
            if let Some(p) = b.odds {
                let edge = if b.path == Path::Down { y1 - 3.0 } else { y0 + 3.0 };
                cv.line((x0 + 3.0, edge), (x0 + 3.0 + (x1 - x0 - 6.0) * p as f32, edge), 2.0, rgba(col, 0.8), None);
            }
        }

        // The analyst's ghost candles: see-through bodies with a dashed
        // outline, so they never pass for real prices.
        {
            let body = (slot * 0.66).floor().max(1.0);
            let wick = cv.scale.round().max(1.0);
            for (i, k) in data.ghosts.iter().enumerate() {
                if n + i >= total {
                    break;
                }
                let x = fx((n + i) as f64);
                let col = if k.c >= k.o { c.up } else { c.down };
                cv.rect(x - wick / 2.0, y(k.h), wick, y(k.l) - y(k.h), rgba(col, 0.55));
                let (top, bot) = (y(k.o.max(k.c)), y(k.o.min(k.c)));
                let bot = bot.max(top + 1.0);
                cv.rect(x - body / 2.0, top, body, bot - top, rgba(col, 0.22));
                let (l, r) = (x - body / 2.0, x + body / 2.0);
                cv.polyline(&[(l, top), (r, top), (r, bot), (l, bot), (l, top)], 1.1, rgba(col, 0.9), Some((3.0, 2.0)));
            }
        }

        // A line through one value per merged candle, broken where a value
        // is missing (an average needs 50 bars before it starts).
        let series = |values: &dyn Fn(usize) -> Option<f64>| -> Vec<Vec<(f32, f32)>> {
            let mut runs = vec![Vec::new()];
            for s in 0..merged.len() {
                let i = ((s + 1) * per).min(n) - 1;
                match values(i) {
                    Some(v) if v.is_finite() => runs.last_mut().unwrap().push((cx(i), y(v))),
                    _ if !runs.last().unwrap().is_empty() => runs.push(Vec::new()),
                    _ => {}
                }
            }
            runs
        };
        if let Some(bands) = data.bands {
            let up = series(&|i| bands[i].map(|b| b.upper));
            let dn = series(&|i| bands[i].map(|b| b.lower));
            for (u, d) in up.iter().zip(&dn) {
                cv.fill_between(u, d, rgba(c.band, 0.18));
                cv.polyline(u, 1.0, rgba(c.band, 0.9), None);
                cv.polyline(d, 1.0, rgba(c.band, 0.9), None);
            }
        }
        for (line, color) in [(data.ma_slow, c.ma_slow), (data.ma_fast, c.ma_fast)] {
            if let Some(v) = line {
                for run in series(&|i| v[i]) {
                    cv.polyline(&run, 1.6, rgba(color, 1.0), None);
                }
            }
        }

        // Theory lines: levels, Fibonacci, the trend channel.
        for m in data.marks {
            if let Mark::Line { x0, y0, x1, y1, ink, dashed, .. } = m
                && (x0 != x1 || y0 != y1)
                && let Some((x0, y0, x1, y1)) = clip(*x0, *y0, *x1, *y1, (total - 1) as f64)
            {
                let (x0, y0, x1, y1) = (&x0, &y0, &x1, &y1);
                let dash = dashed.then_some((5.0, 4.0));
                let a = if *ink == Ink::Fib { 0.7 } else { 0.9 };
                cv.line((fx(*x0), y(*y0)), (fx(*x1), y(*y1)), 1.2, rgba(c.ink(*ink), a), dash);
            }
        }

        // Graham's value: a dashed line, with the zone under it (at or
        // below the value) washed faintly, and a dot where a close crossed.
        if let Some(g) = data.graham
            && g <= hi
            && g >= lo
        {
            let gy = y(g);
            cv.rect(0.0, gy, w, (plot_h - gy).max(0.0), rgba(c.graham, 0.05));
            cv.line((0.0, gy), (w, gy), 1.4, rgba(c.graham, 0.95), Some((7.0, 5.0)));
        }

        let trend = if self.rising { c.up } else { c.down };
        match data.style {
            ChartStyle::Line => {
                let candles = data.candles;
                for run in series(&|i| Some(candles[i].c)) {
                    let floor: Vec<(f32, f32)> = run.iter().map(|p| (p.0, plot_h)).collect();
                    cv.fill_between(&run, &floor, rgba(trend, 0.10));
                    cv.polyline(&run, 1.8, rgba(trend, 1.0), None);
                }
            }
            ChartStyle::Candles => {
                let body = (slot * 0.66).floor().max(1.0);
                let wick = cv.scale.round().max(1.0);
                for (s, k) in merged.iter().enumerate() {
                    let x = (s as f32 + 0.5) * slot;
                    let color = rgba(if k.c >= k.o { c.up } else { c.down }, 1.0);
                    cv.rect(x - wick / 2.0, y(k.h), wick, y(k.l) - y(k.h), color);
                    let (top, bot) = (y(k.o.max(k.c)), y(k.o.min(k.c)));
                    cv.rect(x - body / 2.0, top, body, (bot - top).max(1.0), color);
                }
            }
        }

        // Where a close crossed Graham's value: a square on the line, green
        // going above, red going below. Drawn over the candles.
        if let Some(g) = data.graham.filter(|g| *g <= hi && *g >= lo) {
            let gy = y(g);
            for x in crate::valuation::crosses(data.candles, g) {
                let px = cx(x.at);
                let col = rgba(if x.up { c.up } else { c.down }, 1.0);
                let r = 3.5 * cv.scale;
                cv.rect(px - r, gy - r, r * 2.0, r * 2.0, rgba(c.graham, 1.0));
                cv.rect(px - r + 1.5, gy - r + 1.5, r * 2.0 - 3.0, r * 2.0 - 3.0, col);
            }
        }

        // Volume bars along the bottom.
        if self.vol_rows > 0 {
            let max_v = merged.iter().map(|k| k.v).fold(0.0, f64::max);
            let room = h - plot_h - 2.0;
            if max_v > 0.0 {
                let bar = (slot * 0.66).floor().max(1.0);
                for (s, k) in merged.iter().enumerate() {
                    let bh = (k.v / max_v) as f32 * room;
                    let x = (s as f32 + 0.5) * slot;
                    let color = if k.c >= k.o { c.vol_up } else { c.vol_down };
                    cv.rect(x - bar / 2.0, h - bh, bar, bh, rgba(color, 1.0));
                }
            }
        }

        // The last price as a dashed line across, to meet its axis tag.
        if let Some(k) = data.candles.last() {
            let ly = (((hi - k.c) / (hi - lo)) as f32 * self.plot_rows as f32).floor().min(self.plot_rows as f32 - 1.0);
            let ly = (ly + 0.5) * cell_h;
            cv.line((0.0, ly), (w, ly), 1.0, rgba(trend, 0.55), Some((2.0, 3.0)));
        }

        let cols = self.cols as f32;
        move |i: usize| cx(i) / w * cols
    }
}

/// 12_300_000 → "12.3M".
pub fn short_number(v: f64) -> String {
    let a = v.abs();
    if a >= 1e12 {
        format!("{:.2}T", v / 1e12)
    } else if a >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if a >= 1e3 {
        format!("{:.1}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// A Braille canvas: each cell is 2 dots wide and 4 dots tall.
struct Dots {
    area: Rect,
    bits: Vec<u8>,
    color: Vec<Option<Color>>,
}

impl Dots {
    fn new(area: Rect) -> Self {
        let n = area.width as usize * area.height as usize;
        Self { area, bits: vec![0; n], color: vec![None; n] }
    }

    fn set(&mut self, sx: i32, sy: i32, color: Color) {
        let (w, h) = (self.area.width as i32, self.area.height as i32);
        if sx < 0 || sy < 0 || sx >= w * 2 || sy >= h * 4 {
            return;
        }
        let cell = (sy / 4 * w + sx / 2) as usize;
        const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        self.bits[cell] |= BITS[(sx % 2) as usize][(sy % 4) as usize];
        self.color[cell] = Some(color);
    }

    /// A line with every other pair of dots left out.
    fn dashed(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        let mut k = 0;
        self.walk(x0, y0, x1, y1, |d, x, y| {
            if k % 4 < 2 {
                d.set(x, y, color);
            }
            k += 1;
        });
    }

    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        self.walk(x0, y0, x1, y1, |d, x, y| d.set(x, y, color));
    }

    /// Visits every dot on a straight line between two dots (Bresenham).
    fn walk(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, mut f: impl FnMut(&mut Self, i32, i32)) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            f(self, x, y);
            if x == x1 && y == y1 {
                break;
            }
            let e2 = 2 * err;
            if e2 >= dy {
                err += dy;
                x += sx;
            }
            if e2 <= dx {
                err += dx;
                y += sy;
            }
        }
    }

    fn draw(&self, buf: &mut Buffer, taken: &[bool]) {
        for (i, (&bits, color)) in self.bits.iter().zip(&self.color).enumerate() {
            if bits == 0 || taken[i] {
                continue;
            }
            let x = self.area.x + (i % self.area.width as usize) as u16;
            let y = self.area.y + (i / self.area.width as usize) as u16;
            let ch = char::from_u32(0x2800 + bits as u32).unwrap_or(' ');
            let cell = &mut buf[(x, y)];
            cell.set_char(ch);
            if let Some(c) = color {
                cell.set_fg(*c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn colors() -> Colors {
        let c = Color::Reset;
        Colors {
            up: c,
            down: c,
            axis: c,
            grid: c,
            boxes: c,
            box_fill: c,
            ma_fast: c,
            ma_slow: c,
            band: c,
            vol_up: c,
            vol_down: c,
            fib: c,
            channel: c,
            cone: c,
            graham: c,
            paper: c,
        }
    }

    fn screen(data: &ChartData, w: u16, h: u16) -> String {
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        render(data, &colors(), area, &mut buf, None);
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>() + "\n").collect()
    }

    #[test]
    fn candles_use_thin_strokes_and_half_cells() {
        let candles: Vec<Candle> = (0..30)
            .map(|i| {
                let base = 100.0 + (i as f64 * 0.7).sin() * 10.0;
                let c = base + if i % 2 == 0 { 2.0 } else { -2.0 };
                Candle { t: i, o: base, c, h: base + 4.0, l: base - 4.0, v: 1000.0 + i as f64 * 100.0 }
            })
            .collect();
        let data = ChartData {
            candles: &candles,
            style: ChartStyle::Candles,
            ma_fast: None,
            ma_slow: None,
            bands: None,
            boxes: &[],
            projected: &[],
            ghosts: &[],
            marks: &[],
            graham: None,
            future: 0,
            x_labels: vec![(0, "Jan 01".into()), (29, "Jan 30".into())],
            price_label: |p| format!("{p:.2}"),
            reveal: 1.0,
        };
        let s = screen(&data, 80, 16);
        println!("{s}");
        assert!(s.contains('┃') && s.contains('│'));
        assert!(!s.contains('█'), "no solid blocks");
        assert!(s.contains("Jan 01") && s.contains("Jan 30"));
        assert!(s.contains("Vol 3.9K"), "volume pane with its scale");
        assert_eq!(short_number(12_300_000.0), "12.3M");

        // Half way through sweeping in: candles on the left, none on the right.
        let half = ChartData { reveal: 0.5, x_labels: vec![], ..data };
        let s = screen(&half, 80, 16);
        let plot_w = 80 - AXIS_W as usize;
        let rows: Vec<Vec<char>> = s.lines().map(|l| l.chars().collect()).collect();
        let has = |r: std::ops::Range<usize>| rows.iter().any(|l| l[r.clone()].iter().any(|c| "┃│╹╻╿╽╵╷".contains(*c)));
        assert!(has(0..plot_w / 2 - 1), "{s}");
        assert!(!has(plot_w / 2 + 1..plot_w), "{s}");
        assert!(s.contains('▏'), "the sweep's edge shows");
    }

    #[test]
    fn analyst_ghosts_draw_in_the_future_and_widen_the_scale() {
        let candles: Vec<Candle> = (0..30)
            .map(|i| {
                let base = 100.0 + i as f64 * 0.3;
                Candle { t: i, o: base, c: base + 1.0, h: base + 2.0, l: base - 2.0, v: 1000.0 }
            })
            .collect();
        // A forecast that climbs well above anything seen so far.
        let ghosts: Vec<Candle> = (0..8)
            .map(|i| {
                let o = 110.0 + i as f64 * 3.0;
                Candle { t: 30 + i, o, c: o + 2.0, h: o + 3.5, l: o - 1.0, v: 0.0 }
            })
            .collect();
        let mk = |g: &[Candle]| {
            let data = ChartData {
                candles: &candles,
                style: ChartStyle::Candles,
                ma_fast: None,
                ma_slow: None,
                bands: None,
                boxes: &[],
                projected: &[],
                ghosts: g,
                marks: &[],
                graham: None,
                future: g.len(),
                x_labels: vec![],
                price_label: |p| format!("{p:.0}"),
                reveal: 1.0,
            };
            screen(&data, 80, 16)
        };
        let with = mk(&ghosts);
        println!("{with}");
        assert!(with.contains("AI guess"), "the future is labelled");
        assert!(with.contains('┇') || with.contains('╎'), "ghosts use dotted strokes");
        let without = mk(&[]);
        assert!(!without.contains('┇') && !without.contains("AI guess"));
        let top = |s: &str| s.lines().next().unwrap().split_whitespace().last().unwrap().parse::<f64>().unwrap();
        assert!(top(&with) > top(&without) + 10.0, "the price scale grows to hold the forecast");
    }

    #[test]
    fn pixel_chart_is_a_picture_with_text_axes() {
        use crate::graphics::{Gfx, Protocol};
        use crate::studies;
        let candles: Vec<Candle> = (0..400)
            .map(|i| {
                let f = i as f64;
                let base = 100.0 + f * 0.08 + (f * 0.11).sin() * 6.0 + (f * 0.031).cos() * 9.0;
                let c = base + (f * 1.7).sin() * 1.5;
                Candle {
                    t: i,
                    o: base,
                    c,
                    h: base.max(c) + 1.2,
                    l: base.min(c) - 1.2,
                    v: 1000.0 + (f * 0.9).sin().abs() * 3000.0,
                }
            })
            .collect();
        let from = 200;
        let fast = studies::sma(&candles, studies::FAST)[from..].to_vec();
        let slow = studies::sma(&candles, studies::SLOW)[from..].to_vec();
        let bands = studies::bollinger(&candles)[from..].to_vec();
        let boxes: Vec<DarvasBox> = studies::darvas(&candles)
            .into_iter()
            .filter(|b| b.end >= from)
            .map(|b| DarvasBox { start: b.start.max(from) - from, end: b.end - from, ..b })
            .collect();
        let shown = &candles[from..];
        let projected: Vec<Projected> = studies::outlook(&candles, &studies::darvas(&candles))
            .unwrap()
            .boxes
            .into_iter()
            .map(|b| Projected { start: b.start - from, end: b.end - from, ..b })
            .collect();
        let mut marks = Vec::new();
        for th in crate::theories::Theory::ALL {
            marks.extend(th.marks(&candles, from, 30));
        }
        marks.iter_mut().for_each(|m| m.shift(from as f64));
        let future = projected.iter().map(|b| b.end + 1 - shown.len()).max().unwrap_or(0).max(30);
        let tip = *shown.last().unwrap();
        let ghosts: Vec<Candle> = (0..10)
            .scan(tip.c, |p, i| {
                let o = *p;
                let c = o * (1.0 + 0.006 * if i % 3 == 2 { -0.8 } else { 1.0 });
                *p = c;
                Some(Candle { t: 400 + i, o, c, h: o.max(c) * 1.004, l: o.min(c) * 0.996, v: 0.0 })
            })
            .collect();
        let data = ChartData {
            candles: shown,
            style: ChartStyle::Candles,
            ma_fast: Some(&fast),
            ma_slow: Some(&slow),
            bands: Some(&bands),
            boxes: &boxes,
            projected: &projected,
            ghosts: &ghosts,
            marks: &marks,
            graham: Some(shown[shown.len() / 2].c),
            future,
            x_labels: vec![(0, "Jan 01".into()), (199, "Jul 19".into())],
            price_label: |p| format!("{p:.2}"),
            reveal: 1.0,
        };
        let mut gfx = Gfx::new(Protocol::Kitty);
        gfx.cell = (10, 20);
        let area = Rect::new(0, 0, 110, 30);
        let mut buf = Buffer::empty(area);
        let dark = |r, g, b| Color::Rgb(r, g, b);
        let colors = Colors {
            up: dark(38, 208, 124),
            down: dark(255, 84, 84),
            axis: dark(118, 118, 118),
            grid: dark(44, 44, 44),
            boxes: dark(154, 134, 255),
            box_fill: dark(38, 30, 12),
            ma_fast: dark(92, 166, 255),
            ma_slow: dark(196, 128, 255),
            band: dark(96, 96, 120),
            vol_up: dark(34, 96, 66),
            vol_down: dark(118, 46, 46),
            fib: dark(226, 182, 96),
            channel: dark(196, 198, 206),
            cone: dark(134, 146, 190),
            graham: dark(112, 136, 255),
            paper: dark(15, 17, 20),
        };
        render(&data, &colors, area, &mut buf, Some(&gfx));
        let pics = gfx.take();
        assert_eq!(pics.len(), 1);
        let p = &pics[0];
        assert_eq!(p.rect, Rect::new(0, 0, 110 - AXIS_W, 29));
        assert_eq!(p.pixmap.width(), (110 - AXIS_W) as u32 * 10);
        let text: String =
            (0..30).map(|y| (0..110).map(|x| buf[(x, y)].symbol().to_string()).collect::<String>()).collect();
        assert!(text.contains("Jan 01") && text.contains("Vol "), "axes stay as text");
        assert!(!text.contains('┃'), "no text candles under the picture");
        if let Ok(dir) = std::env::var("SONTARA_SNAPSHOT") {
            let mut img = tiny_skia::Pixmap::new(p.pixmap.width(), p.pixmap.height()).unwrap();
            img.fill(tiny_skia::Color::from_rgba8(20, 20, 20, 255));
            img.draw_pixmap(0, 0, p.pixmap.as_ref(), &Default::default(), tiny_skia::Transform::identity(), None);
            img.save_png(format!("{dir}/chart-pixels.png")).unwrap();
        }
    }

    #[test]
    fn text_chart_shows_projections_theories_and_graham() {
        use crate::studies;
        let candles: Vec<Candle> = (0..300)
            .map(|i| {
                let f = i as f64;
                let base = 100.0 + f * 0.01 + (f * 0.09).sin() * 8.0;
                Candle { t: i, o: base - 0.5, c: base + 0.5, h: base + 1.5, l: base - 1.5, v: 1000.0 }
            })
            .collect();
        let projected = studies::outlook(&candles, &studies::darvas(&candles)).unwrap().boxes;
        let mut marks = crate::theories::Theory::Levels.marks(&candles, 0, 20);
        marks.extend(crate::theories::Theory::Cone.marks(&candles, 0, 20));
        let data = ChartData {
            candles: &candles,
            style: ChartStyle::Candles,
            ma_fast: None,
            ma_slow: None,
            bands: None,
            boxes: &[],
            projected: &projected,
            ghosts: &[],
            marks: &marks,
            graham: Some(101.0),
            future: 40,
            x_labels: vec![],
            price_label: |p| format!("{p:.2}"),
            reveal: 1.0,
        };
        let s = screen(&data, 120, 30);
        println!("{s}");
        assert!(s.contains("projected"), "the future is marked");
        assert!(s.contains("Graham value") && (s.contains('▲') || s.contains('▼')), "line and crosses");
        assert!(s.contains("support ×") || s.contains("resistance ×"), "level labels");
        assert!(s.contains('%'), "odds on the projected boxes");
    }

    #[test]
    fn merges_candles_when_columns_run_out() {
        assert_eq!(per_column(251, 70), 4);
        assert_eq!(per_column(10, 70), 1);
        assert_eq!(per_column(0, 0), 1);
        let g = buckets(10, 4);
        assert_eq!(g, [0..2, 2..5, 5..7, 7..10]);
        assert_eq!(buckets(3, 10), [0..1, 1..2, 2..3]);
    }
}
