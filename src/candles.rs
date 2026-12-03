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
use crate::studies::{Band, DarvasBox};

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
}

/// Everything to draw, all indexed like `candles`.
pub struct ChartData<'a> {
    pub candles: &'a [Candle],
    pub style: ChartStyle,
    pub ma_fast: Option<&'a [Option<f64>]>,
    pub ma_slow: Option<&'a [Option<f64>]>,
    pub bands: Option<&'a [Option<Band>]>,
    pub boxes: &'a [DarvasBox],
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
    let groups = buckets(n, plot.width as usize);
    // With few candles, leave a gap column between them so they read as bars.
    let step = if groups.len() * 2 <= plot.width as usize { 2 } else { 1 };
    let bucket_x = |b: usize| plot.x + (b * step) as u16;
    let x_of = |i: usize| bucket_x(groups.partition_point(|g| g.end <= i).min(groups.len() - 1));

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
    dots.draw(buf, &taken);

    price_tag(data, c, plot, frac, rows, rising, buf);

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
        let per = n.div_ceil((w / 3.0).max(1.0) as usize).max(1);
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
        let slot = w / merged.len().max(1) as f32;
        let cx = move |i: usize| ((i / per) as f32 + 0.5) * slot;

        // Grid lines on the label rows, and the line above the volume pane.
        for r in self.label_rows {
            let gy = (*r as f32 + 0.5) * cell_h;
            cv.line((0.0, gy), (w, gy), 1.0, rgba(c.grid, 1.0), None);
        }
        if self.vol_rows > 0 {
            cv.line((0.0, plot_h), (w, plot_h), 1.0, rgba(c.grid, 1.0), None);
        }

        // Darvas boxes: a faint fill with dashed top and bottom.
        for b in data.boxes {
            let (x0, x1) = (cx(b.start) - slot / 2.0, cx(b.end) + slot / 2.0);
            let (y0, y1) = (y(b.top), y(b.bottom));
            cv.rect(x0, y0, x1 - x0, y1 - y0, rgba(c.boxes, 0.09));
            cv.line((x0, y0), (x1, y0), 1.0, rgba(c.boxes, 0.9), Some((4.0, 3.0)));
            cv.line((x0, y1), (x1, y1), 1.0, rgba(c.boxes, 0.9), Some((4.0, 3.0)));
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

    /// A straight line between two dots (Bresenham).
    fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        let (dx, dy) = ((x1 - x0).abs(), -(y1 - y0).abs());
        let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
        let (mut x, mut y, mut err) = (x0, y0, dx + dy);
        loop {
            self.set(x, y, color);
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
        let data = ChartData {
            candles: shown,
            style: ChartStyle::Candles,
            ma_fast: Some(&fast),
            ma_slow: Some(&slow),
            bands: Some(&bands),
            boxes: &boxes,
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
    fn merges_candles_when_columns_run_out() {
        assert_eq!(per_column(251, 70), 4);
        assert_eq!(per_column(10, 70), 1);
        assert_eq!(per_column(0, 0), 1);
        let g = buckets(10, 4);
        assert_eq!(g, [0..2, 2..5, 5..7, 7..10]);
        assert_eq!(buckets(3, 10), [0..1, 1..2, 2..3]);
    }
}
