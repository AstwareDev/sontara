//! Drawing the company view (a child of `ui`, so it shares its theme).
//!
//! Left: sales and profit by quarter as bars, and the three margins as
//! lines underneath, on the same quarters so they line up. Right: the key
//! numbers (with a live market value from the live price), revenue split
//! by product, segment and region, and "what's next": the next report and
//! what analysts expect, the company's own outlook, its launches and plans,
//! and recent filings, each with its source.
//!
//! On terminals that show pictures the bars and lines are drawn as real
//! pixels; elsewhere they use the same thin strokes and Braille as the
//! price chart.

use std::time::Instant;

use chrono::{NaiveDate, Utc};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::{Theme, clip, mix};
use crate::app::{App, Badge, FeedSection, Load, Panel};
use crate::candles::short_number;
use crate::data::financials::{Breakdown, Financials, NextReport, Period, growth};
use crate::graphics::{Slot, rgba};

/// Quarters on the charts, at most.
const QUARTERS: usize = 12;
/// Width of the value axis left of the charts.
const AXIS: u16 = 8;

pub fn title(app: &App) -> Line<'static> {
    // Finnhub's name reads best ("NVIDIA Corp"); the SEC's is often in capitals.
    let name = match (app.ticker_fundamentals(), app.ticker_financials()) {
        (Some(Load::Ready(f)), _) if f.name.is_some() => format!(" · {}", f.name.clone().unwrap_or_default()),
        (_, Some(Load::Ready(f))) if !f.name.is_empty() => format!(" · {}", tidy_name(&f.name)),
        _ => String::new(),
    };
    Line::from(format!(" Company · {}{name} ", app.ticker))
}

/// "APPLE INC" → "Apple Inc": the SEC's names are often in capitals.
fn tidy_name(name: &str) -> String {
    if name.chars().any(|c| c.is_lowercase()) {
        return name.to_string();
    }
    name.split(' ')
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) if w.len() > 3 || w == "INC" || w == "CO" => f.to_string() + &c.as_str().to_lowercase(),
                _ => w.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn currency_sign(code: &str) -> &'static str {
    match code {
        "USD" => "$",
        "EUR" => "€",
        "GBP" => "£",
        "JPY" | "CNY" => "¥",
        _ => "",
    }
}

/// "$102.5B", "-$1.2B", "TWD 868.5B".
fn money(v: f64, currency: &str) -> String {
    let sign = currency_sign(currency);
    let minus = if v < 0.0 { "-" } else { "" };
    if sign.is_empty() {
        format!("{minus}{currency} {}", short_number(v.abs()))
    } else {
        format!("{minus}{sign}{}", short_number(v.abs()))
    }
}

fn pct(v: f64) -> String {
    format!("{v:+.1}%")
}

fn tone(t: &Theme, v: f64) -> Color {
    if v >= 0.0 { t.up } else { t.down }
}

/// "Q3 FY25" → "Q3'25", for tight columns.
fn short_label(label: &str) -> String {
    let (q, y) = label.split_once(' ').unwrap_or((label, ""));
    let y = y.trim_start_matches("FY");
    let y = if y.len() == 4 { &y[2..] } else { y };
    format!("{q}'{y}")
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let fin = match app.ticker_financials() {
        Some(Load::Ready(fin)) => fin,
        Some(Load::Failed(e)) => {
            let lines = vec![
                Line::styled(format!("Couldn't load {}'s reports: {e}", app.ticker), Style::new().fg(t.down)),
                Line::raw(""),
                Line::styled("Numbers come from SEC EDGAR, which covers companies listed in the US.", t.dim),
                Line::styled("Funds, coins and some foreign companies have no reports there.", t.dim),
            ];
            return f.render_widget(Paragraph::new(lines), area);
        }
        _ => {
            let spin = app.anim.spinner(Instant::now());
            let lines = vec![
                Line::styled(format!("{spin}Reading {}'s reports from SEC EDGAR…", app.ticker), t.dim),
                Line::styled("Sales and profit by quarter, then revenue by product and region.", t.dim),
            ];
            return f.render_widget(Paragraph::new(lines), area);
        }
    };
    if fin.quarters.is_empty() {
        let msg = Line::styled("This company's reports have no quarterly figures Sontara can read.", t.dim);
        return f.render_widget(Paragraph::new(msg), area);
    }

    let [head, body] = Layout::vertical([Constraint::Length(2), Constraint::Min(4)]).areas(area);
    draw_head(f, fin, t, head);

    if body.width >= 150 {
        // Wide: charts | numbers and the revenue split | what's next.
        let [left, _, mid, _, right] = Layout::horizontal([
            Constraint::Percentage(44),
            Constraint::Length(2),
            Constraint::Percentage(29),
            Constraint::Length(2),
            Constraint::Fill(1),
        ])
        .areas(body);
        let [bars, _, margins] =
            Layout::vertical([Constraint::Fill(3), Constraint::Length(1), Constraint::Fill(2)]).areas(left);
        draw_bars(f, app, t, fin, bars);
        draw_margins(f, app, t, fin, margins);
        let [numbers, split] = Layout::vertical([Constraint::Length(9), Constraint::Fill(1)]).areas(mid);
        draw_numbers(f, app, t, fin, numbers);
        draw_split(f, app, t, fin, split);
        draw_feed(f, app, t, fin, right);
    } else if body.width >= 96 {
        let [left, _, right] =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Length(2), Constraint::Fill(1)]).areas(body);
        let [bars, _, margins] =
            Layout::vertical([Constraint::Fill(3), Constraint::Length(1), Constraint::Fill(2)]).areas(left);
        draw_bars(f, app, t, fin, bars);
        draw_margins(f, app, t, fin, margins);
        let split_h = split_height(app, right.height);
        let [numbers, split, feed] =
            Layout::vertical([Constraint::Length(9), Constraint::Length(split_h), Constraint::Fill(1)]).areas(right);
        draw_numbers(f, app, t, fin, numbers);
        draw_split(f, app, t, fin, split);
        draw_feed(f, app, t, fin, feed);
    } else {
        // One column: the chart first, then as much of the rest as fits.
        let h = body.height;
        let bars_h = (h * 9 / 20).clamp(6, 14).min(h);
        let numbers_h = 9.min(h - bars_h);
        let split_h = split_height(app, h).min(h - bars_h - numbers_h);
        let [bars, numbers, split, feed] = Layout::vertical([
            Constraint::Length(bars_h),
            Constraint::Length(numbers_h),
            Constraint::Length(split_h),
            Constraint::Fill(1),
        ])
        .areas(body);
        draw_bars(f, app, t, fin, bars);
        draw_numbers(f, app, t, fin, numbers);
        draw_split(f, app, t, fin, split);
        draw_feed(f, app, t, fin, feed);
    }
}

/// Room for the revenue split: its rows, but at most a third of the column.
fn split_height(app: &App, column: u16) -> u16 {
    let rows = match app.ticker_breakdown() {
        Some(Load::Ready(b)) if !b.groups.is_empty() => {
            1 + b.groups.iter().take(2).map(|g| g.slices.len() as u16 + 1).sum::<u16>() + 1
        }
        _ => 3,
    };
    rows.min(column * 2 / 5).max(3)
}

fn draw_head(f: &mut Frame, fin: &Financials, t: &Theme, area: Rect) {
    let last = fin.quarters.last().expect("checked by draw");
    let label = fin.quarter_label(last.end);
    let mut spans = vec![Span::styled(format!("{label} "), Style::new().fg(t.title).bold())];
    if let Some(r) = last.revenue {
        spans.push(Span::styled("sales ", t.dim));
        spans.push(Span::styled(money(r, &fin.currency), Style::new().fg(t.text).bold()));
        if let Some(g) = fin.yoy(fin.quarters.len() - 1, |p| p.revenue) {
            spans.push(Span::styled(format!(" {}", pct(g)), tone(t, g)));
        }
    }
    if let Some(n) = last.net {
        spans.push(Span::styled("   profit ", t.dim));
        spans.push(Span::styled(money(n, &fin.currency), Style::new().fg(tone(t, n)).bold()));
    }
    if let Some(m) = last.margin(last.gross) {
        spans.push(Span::styled(format!("   gross margin {m:.1}%"), t.text));
    }
    let month = chrono::Month::try_from(fin.fy_end_month as u8).map(|m| m.name()).unwrap_or("December");
    let sub = format!(
        "Quarter ended {} · fiscal year ends in {month} · figures from the company's SEC filings{}",
        last.end.format("%b %-d, %Y"),
        if fin.currency != "USD" { format!(" · reported in {}", fin.currency) } else { String::new() }
    );
    f.render_widget(Paragraph::new(vec![Line::from(spans), Line::styled(sub, t.dim)]), area);
}

/// The quarters shown on both charts, oldest first, with their index in
/// `fin.quarters` (for growth against a year before).
fn shown(fin: &Financials, plot_width: u16) -> Vec<(usize, &Period)> {
    let fit = (plot_width / 5).max(1) as usize;
    let n = fin.quarters.len().min(QUARTERS).min(fit);
    let from = fin.quarters.len() - n;
    fin.quarters.iter().enumerate().skip(from).collect()
}

fn section_head(title: &str, t: &Theme) -> Span<'static> {
    Span::styled(title.to_string(), Style::new().fg(t.title).bold())
}

fn draw_bars(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    if area.height < 5 {
        return;
    }
    let net_color = t.up;
    let derived = fin.quarters.iter().rev().take(QUARTERS).any(|q| q.derived);
    let mut head = vec![
        section_head("Sales and profit by quarter", t),
        Span::styled("  ━ ", Style::new().fg(t.accent)),
        Span::styled("sales", t.dim),
        Span::styled(" ━ ", Style::new().fg(net_color)),
        Span::styled("profit", t.dim),
    ];
    let used: usize = head.iter().map(|s| s.content.chars().count()).sum();
    let note = "  · Q4 = full year minus 9 months";
    if derived && used + note.len() <= area.width as usize {
        head.push(Span::styled(note, t.dim));
    }
    let [title, growth_row, plot_row, labels] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(2), Constraint::Length(1)])
            .areas(area);
    f.render_widget(Line::from(head), title);
    let [axis, plot] = Layout::horizontal([Constraint::Length(AXIS), Constraint::Min(4)]).areas(plot_row);
    let quarters = shown(fin, plot.width);
    let n = quarters.len();
    let slot = plot.width as f32 / n as f32;

    let rev: Vec<f64> = quarters.iter().map(|(_, p)| p.revenue.unwrap_or(0.0)).collect();
    let net: Vec<Option<f64>> = quarters.iter().map(|(_, p)| p.net).collect();
    let top = rev.iter().copied().chain(net.iter().flatten().copied()).fold(0.0, f64::max).max(1.0) * 1.08;
    let bottom = net.iter().flatten().copied().fold(0.0, f64::min) * 1.15;
    let reveal = app.anim.reveal(Instant::now()) as f64;

    // Axis: top, middle and zero; "vs a year before" beside the growth row.
    let buf = f.buffer_mut();
    buf.set_string(axis.x, growth_row.y, format!("{:>w$} ", "y/y", w = (AXIS - 1) as usize), Style::new().fg(t.dim));
    let row_of = |v: f64| -> u16 {
        let frac = (v - bottom) / (top - bottom);
        plot.bottom() - 1 - ((frac * (plot.height - 1) as f64).round() as u16).min(plot.height - 1)
    };
    for v in [top / 1.08, top / 2.16, 0.0] {
        let s = money(v, &fin.currency);
        let y = row_of(v);
        buf.set_string(axis.x, y, format!("{s:>w$} ", w = (AXIS - 1) as usize), Style::new().fg(t.dim));
    }

    // Growth over the bars, quarter names under them.
    let last = n - 1;
    for (k, (i, p)) in quarters.iter().enumerate() {
        let x0 = plot.x + (k as f32 * slot) as u16;
        let w = slot as u16;
        let centre = |s: &str| x0 + w.saturating_sub(s.chars().count() as u16) / 2;
        if let Some(g) = fin.yoy(*i, |p| p.revenue) {
            let s = if w >= 6 { pct(g) } else { format!("{g:+.0}") };
            buf.set_string(centre(&s), growth_row.y, &s, Style::new().fg(tone(t, g)));
        }
        // Every other name when they'd touch; always the latest.
        if w < 7 && (last - k) % 2 == 1 {
            continue;
        }
        let full = fin.quarter_label(p.end);
        let s = if w as usize > full.len() { full } else { short_label(&full) };
        let style = if k == last { Style::new().fg(t.text).bold() } else { Style::new().fg(t.dim) };
        buf.set_string(centre(&s), labels.y, clip(&s, w as usize), style);
    }

    if let Some(mut cv) = app.gfx.canvas(plot) {
        let (w, h) = (cv.width(), cv.height());
        let y = |v: f64| (h as f64 * (1.0 - (v - bottom) / (top - bottom))) as f32;
        let zero = y(0.0);
        // Faint guides at the axis values.
        for v in [top / 1.08, top / 2.16] {
            cv.line((0.0, y(v)), (w, y(v)), 1.0, rgba(t.grid, 1.0), Some((3.0, 4.0)));
        }
        let sw = w / n as f32;
        for k in 0..n {
            let fade = if k == last { 1.0 } else { 0.62 };
            let x = k as f32 * sw;
            let rw = (sw * 0.42).max(2.0);
            let gap = (sw * 0.06).max(1.0);
            let left = x + (sw - rw * 1.7 - gap) / 2.0;
            let r = rev[k] * reveal;
            cv.rect(left, y(r), rw, zero - y(r), rgba(t.accent, fade));
            if let Some(nv) = net[k] {
                let nv = nv * reveal;
                let color = if nv >= 0.0 { net_color } else { t.down };
                let (top_y, bottom_y) = if nv >= 0.0 { (y(nv), zero) } else { (zero, y(nv)) };
                cv.rect(left + rw + gap, top_y, rw * 0.7, bottom_y - top_y, rgba(color, fade));
            }
        }
        cv.line((0.0, zero), (w, zero), 1.0, rgba(t.dim, 0.8), None);
        app.gfx.show(Slot::CompanyBars, plot, cv, buf);
        return;
    }

    // Text: thin strokes with half-cell ends, like the candles.
    let halves = plot.height as f64 * 2.0;
    let pos = |v: f64| ((v - bottom) / (top - bottom) * halves).round() as i32;
    for k in 0..n {
        let x0 = plot.x + (k as f32 * slot) as u16;
        let mid = x0 + (slot as u16).saturating_sub(1) / 2;
        let dim_old = |c: Color| if k == last { c } else { mix(c, t.bg, 0.35) };
        stroke(buf, plot, mid, pos(0.0), pos(rev[k] * reveal), dim_old(t.accent));
        if let Some(nv) = net[k] {
            let c = if nv >= 0.0 { net_color } else { t.down };
            stroke(buf, plot, mid + 1, pos(0.0), pos(nv * reveal), dim_old(c));
        }
    }
}

/// A vertical bar in column `x` between two heights given in half cells
/// from the bottom of `plot`.
fn stroke(buf: &mut Buffer, plot: Rect, x: u16, a: i32, b: i32, color: Color) {
    if x >= plot.right() {
        return;
    }
    let (lo, hi) = (a.min(b), a.max(b));
    for r in 0..plot.height as i32 {
        let lower = (2 * r) >= lo && (2 * r) < hi;
        let upper = (2 * r + 1) >= lo && (2 * r + 1) < hi;
        let ch = match (lower, upper) {
            (true, true) => "┃",
            (true, false) => "╻",
            (false, true) => "╹",
            _ => continue,
        };
        let y = plot.bottom() - 1 - r as u16;
        buf[(x, y)].set_symbol(ch).set_fg(color);
    }
}

fn draw_margins(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    if area.height < 4 {
        return;
    }
    let [title, plot_row] = Layout::vertical([Constraint::Length(1), Constraint::Min(2)]).areas(area);
    let [axis, plot] = Layout::horizontal([Constraint::Length(AXIS), Constraint::Min(4)]).areas(plot_row);
    let quarters = shown(fin, plot.width);
    let n = quarters.len();
    let lines: [(&str, Color, Vec<Option<f64>>); 3] = [
        ("gross", t.accent, quarters.iter().map(|(_, p)| p.margin(p.gross)).collect()),
        ("operating", t.ma_fast, quarters.iter().map(|(_, p)| p.margin(p.operating)).collect()),
        ("net", t.up, quarters.iter().map(|(_, p)| p.margin(p.net)).collect()),
    ];
    let mut head = vec![section_head("Margins", t)];
    for (name, color, values) in &lines {
        if let Some(v) = values.last().copied().flatten() {
            head.push(Span::styled(format!("  ━ {name} "), Style::new().fg(*color)));
            head.push(Span::styled(format!("{v:.1}%"), Style::new().fg(t.text).bold()));
            // Against the same quarter a year before (four back).
            if let Some(before) = values.len().checked_sub(5).and_then(|i| values[i]) {
                let d = v - before;
                head.push(Span::styled(format!(" {d:+.1}"), tone(t, d)));
            }
        }
    }
    f.render_widget(Line::from(head), title);

    let all: Vec<f64> = lines.iter().flat_map(|l| l.2.iter().flatten().copied()).collect();
    if all.is_empty() {
        let msg = Line::styled("No profit lines in the reports to work margins out from.", t.dim);
        return f.render_widget(Paragraph::new(msg), plot);
    }
    let hi = (all.iter().copied().fold(f64::MIN, f64::max).clamp(-100.0, 100.0) / 10.0).ceil() * 10.0;
    let lo = (all.iter().copied().fold(f64::MAX, f64::min).clamp(-100.0, 100.0).min(0.0) / 10.0).floor() * 10.0;
    let hi = if hi <= lo { lo + 10.0 } else { hi };
    let buf = f.buffer_mut();
    for v in [hi, lo] {
        let y = if v == hi { plot.y } else { plot.bottom() - 1 };
        buf.set_string(axis.x, y, format!("{:>w$} ", format!("{v:.0}%"), w = (AXIS - 1) as usize), t.dim);
    }
    if lo < 0.0 {
        let frac = hi / (hi - lo);
        let y = plot.y + ((plot.height - 1) as f64 * frac).round() as u16;
        if y > plot.y && y < plot.bottom() - 1 {
            buf.set_string(axis.x, y, format!("{:>w$} ", "0%", w = (AXIS - 1) as usize), t.dim);
        }
    }
    let slot = plot.width as f32 / n as f32;
    let reveal = app.anim.reveal(Instant::now());
    let shown_n = ((n as f32 * reveal).ceil() as usize).clamp(1, n);

    if let Some(mut cv) = app.gfx.canvas(plot) {
        let (w, h) = (cv.width(), cv.height());
        let pad = 4.0 * cv.scale;
        let y = |v: f64| pad + ((hi - v) / (hi - lo)) as f32 * (h - 2.0 * pad);
        let sw = w / n as f32;
        if lo < 0.0 {
            cv.line((0.0, y(0.0)), (w, y(0.0)), 1.0, rgba(t.dim, 0.7), Some((3.0, 4.0)));
        }
        cv.line((0.0, y(hi)), (w, y(hi)), 1.0, rgba(t.grid, 1.0), Some((3.0, 4.0)));
        for (_, color, values) in &lines {
            let pts: Vec<(f32, f32)> = values
                .iter()
                .enumerate()
                .take(shown_n)
                .filter_map(|(k, v)| Some((k as f32 * sw + sw / 2.0, y((*v)?))))
                .collect();
            cv.polyline(&pts, 2.0, rgba(*color, 0.95), None);
            for p in &pts {
                cv.rect(p.0 - 2.0 * cv.scale, p.1 - 2.0 * cv.scale, 4.0 * cv.scale, 4.0 * cv.scale, rgba(*color, 1.0));
            }
        }
        app.gfx.show(Slot::CompanyMargins, plot, cv, buf);
        return;
    }

    // Text: Braille lines through each quarter's centre.
    let mut dots = Dots::new(plot);
    let (dw, dh) = (plot.width as i32 * 2, plot.height as i32 * 4);
    let dy = |v: f64| ((hi - v) / (hi - lo) * (dh - 1) as f64).round() as i32;
    for (_, color, values) in &lines {
        let pts: Vec<(i32, i32)> = values
            .iter()
            .enumerate()
            .take(shown_n)
            .filter_map(|(k, v)| Some((((k as f32 + 0.5) * slot * 2.0) as i32, dy((*v)?))))
            .collect();
        for w in pts.windows(2) {
            dots.line(w[0], w[1], *color);
        }
        if pts.len() == 1 {
            dots.set(pts[0].0, pts[0].1, *color);
        }
    }
    let _ = dw;
    dots.draw(buf);
}

/// A small Braille canvas: each cell is 2 dots wide and 4 tall.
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

    fn set(&mut self, x: i32, y: i32, color: Color) {
        let (w, h) = (self.area.width as i32, self.area.height as i32);
        if x < 0 || y < 0 || x >= w * 2 || y >= h * 4 {
            return;
        }
        let i = (y / 4 * w + x / 2) as usize;
        const BIT: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
        self.bits[i] |= BIT[(x % 2) as usize][(y % 4) as usize];
        self.color[i] = Some(color);
    }

    fn line(&mut self, a: (i32, i32), b: (i32, i32), color: Color) {
        let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
        for s in 0..=steps {
            let x = a.0 + (b.0 - a.0) * s / steps;
            let y = a.1 + (b.1 - a.1) * s / steps;
            self.set(x, y, color);
        }
    }

    fn draw(&self, buf: &mut Buffer) {
        let w = self.area.width as usize;
        for (i, bits) in self.bits.iter().enumerate() {
            if *bits == 0 {
                continue;
            }
            let (x, y) = (self.area.x + (i % w) as u16, self.area.y + (i / w) as u16);
            let ch = char::from_u32(0x2800 + *bits as u32).unwrap_or(' ');
            let cell = &mut buf[(x, y)];
            cell.set_char(ch);
            if let Some(c) = self.color[i] {
                cell.set_fg(c);
            }
        }
    }
}

/// The four quarters before the latest four, added up.
fn prior_ttm(fin: &Financials, pick: impl Fn(&Period) -> Option<f64>) -> Option<f64> {
    let q = fin.quarters.len();
    if q < 8 {
        return None;
    }
    fin.quarters[q - 8..q - 4].iter().map(pick).sum()
}

fn draw_numbers(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    let q = fin.quarters.len();
    let last = &fin.quarters[q - 1];
    let cur = fin.currency.as_str();
    let label = fin.quarter_label(last.end);
    let mut rows: Vec<Line> = vec![Line::from(vec![
        section_head("Key numbers", t),
        Span::styled(format!("   {label} and the last 12 months"), t.dim),
    ])];
    let row = |name: String, value: String, extra: Vec<Span<'static>>| {
        let mut spans = vec![Span::styled(format!("{name:<22}"), t.dim), Span::styled(format!("{value:<9}"), t.text)];
        spans.extend(extra);
        Line::from(spans)
    };
    let change = |g: Option<f64>, what: &str| match g {
        Some(g) => vec![Span::styled(pct(g), tone(t, g)), Span::styled(format!(" {what}"), t.dim)],
        None => vec![],
    };
    let dash = || "—".to_string();
    let opt = |v: Option<f64>| v.map(|v| money(v, cur)).unwrap_or_else(dash);

    rows.push(row(format!("Sales, {label}"), opt(last.revenue), change(fin.yoy(q - 1, |p| p.revenue), "in a year")));
    let ttm_rev = fin.ttm(|p| p.revenue);
    rows.push(row(
        "Sales, 12 months".into(),
        opt(ttm_rev),
        change(ttm_rev.zip(prior_ttm(fin, |p| p.revenue)).and_then(|(a, b)| growth(a, b)), "in a year"),
    ));
    let eps_sign = currency_sign(cur);
    rows.push(row(
        "Earnings per share".into(),
        last.eps.map(|e| format!("{eps_sign}{e:.2}")).unwrap_or_else(dash),
        change(fin.yoy(q - 1, |p| p.eps), "in a year"),
    ));
    let rnd = fin.ttm(|p| p.rnd);
    rows.push(row(
        "R&D, 12 months".into(),
        opt(rnd),
        rnd.zip(ttm_rev)
            .map(|(r, s)| vec![Span::styled(format!("{:.1}% of sales", r / s * 100.0), t.dim)])
            .unwrap_or_default(),
    ));
    rows.push(row("Free cash, 12 months".into(), opt(fin.ttm(|p| p.free_cash())), vec![]));

    // A live market value: the live price times the shares on the latest
    // report's cover page. Moves with every tick.
    let price = app.price(&app.ticker);
    let live = price.badge != Badge::Sample;
    match (fin.shares, cur, live) {
        (Some((shares, _)), "USD", true) => {
            let cap = price.price * shares;
            rows.push(row(
                "Market value".into(),
                money(cap, cur),
                vec![Span::styled(
                    format!(
                        "{} shares × {} price",
                        short_number(shares),
                        if matches!(price.badge, Badge::Live(_)) { "live" } else { "last" }
                    ),
                    t.dim,
                )],
            ));
            let ratio = |den: Option<f64>| den.filter(|d| *d > 0.0).map(|d| format!("{:.1}×", cap / d));
            let ps = ratio(ttm_rev);
            let pe = ratio(fin.ttm(|p| p.net));
            rows.push(Line::from(vec![
                Span::styled(format!("{:<22}", "Price to sales"), t.dim),
                Span::styled(format!("{:<9}", ps.unwrap_or_else(dash)), t.text),
                Span::styled("to earnings ", t.dim),
                Span::styled(pe.unwrap_or_else(|| "— (no profit)".into()), t.text),
            ]));
        }
        (Some(_), "USD", false) => {
            rows.push(row("Market value".into(), dash(), vec![Span::styled("waiting for a live price", t.dim)]))
        }
        (_, c, _) if c != "USD" => rows.push(row(
            "Market value".into(),
            dash(),
            vec![Span::styled(format!("reports in {c}; ratios left out"), t.dim)],
        )),
        _ => {}
    }
    f.render_widget(Paragraph::new(rows), area);
}

/// "Q4 FY25", "FY25" or "6 months to Jun 28", for a split's period.
fn period_name(fin: &Financials, end: NaiveDate, months: u32) -> String {
    match months {
        3 => fin.quarter_label(end),
        12 => {
            let q = fin.quarter_label(end);
            let year = q.split_once(' ').map_or(q.as_str(), |(_, y)| y).to_string();
            if year.starts_with("FY") { year } else { format!("FY{year}") }
        }
        m => format!("{m} months to {}", end.format("%b %-d, %Y")),
    }
}

fn draw_split(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    let mut lines = vec![];
    match app.ticker_breakdown() {
        Some(Load::Ready(b)) if !b.groups.is_empty() => {
            let period = b.end.map(|e| period_name(fin, e, b.months)).unwrap_or_default();
            lines.push(Line::from(vec![
                section_head("Where sales come from", t),
                Span::styled(format!("   {period} · {}", b.form), t.dim),
            ]));
            for (i, g) in b.groups.iter().enumerate() {
                if i > 0 {
                    lines.push(Line::raw(""));
                }
                split_rows(&mut lines, g, fin, t, area.width);
            }
        }
        Some(Load::Ready(b)) => {
            lines.push(Line::from(section_head("Where sales come from", t)));
            for n in &b.notes {
                lines.push(Line::styled(n.clone(), t.dim));
            }
        }
        Some(Load::Failed(e)) => {
            lines.push(Line::from(section_head("Where sales come from", t)));
            lines.push(Line::styled(e.clone(), t.dim));
        }
        _ => {
            lines.push(Line::from(section_head("Where sales come from", t)));
            let spin = app.anim.spinner(Instant::now());
            lines
                .push(Line::styled(format!("{spin}Reading the latest report for sales by product and region…"), t.dim));
        }
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn split_rows(
    lines: &mut Vec<Line<'static>>,
    g: &crate::data::financials::Group,
    fin: &Financials,
    t: &Theme,
    width: u16,
) {
    let sum: f64 = g.slices.iter().map(|s| s.value).sum();
    let whole = g.total.filter(|t| *t >= sum * 0.98).unwrap_or(sum);
    // The biggest slice fills the bar; the others are drawn to scale.
    let biggest = g.slices.iter().map(|s| s.value).fold(0.0, f64::max).max(1.0);
    let name_w = 18usize;
    let tail_w = 22usize;
    let bar_w = (width as usize).saturating_sub(name_w + tail_w + 1).clamp(4, 40);
    let name_w = (width as usize).saturating_sub(bar_w + tail_w + 1).clamp(name_w, 26);
    lines.push(Line::styled(g.title.to_string(), Style::new().fg(t.subtitle).bold()));
    for s in &g.slices {
        let share = s.value / whole;
        let halves = ((s.value / biggest * bar_w as f64 * 2.0).round() as usize).max(1);
        let bar = "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" };
        let pad = bar_w.saturating_sub(bar.chars().count());
        let mut spans = vec![
            Span::styled(format!("{:<name_w$}", clip(&s.name, name_w - 1)), t.text),
            Span::styled(bar, Style::new().fg(t.accent)),
            Span::raw(" ".repeat(pad + 1)),
            Span::styled(format!("{:>4.0}% ", share * 100.0), Style::new().fg(t.text).bold()),
            Span::styled(format!("{:>8} ", money(s.value, &fin.currency)), t.dim),
        ];
        if let Some(g) = s.prior.and_then(|p| growth(s.value, p)) {
            spans.push(Span::styled(format!("{:>6}", format!("{g:+.0}%")), tone(t, g)));
        }
        lines.push(Line::from(spans));
    }
}

/// Words wrapped to `width`, at most `max` lines; "…" marks a cut.
fn wrap(text: &str, width: usize, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.len() > max {
        out.truncate(max);
        let last = out.pop().unwrap_or_default();
        let room = width.saturating_sub(2);
        out.push(clip(&last, room + 1).trim_end_matches('…').to_string() + " …");
    }
    out.into_iter().map(|l| clip(&l, width)).collect()
}

fn draw_feed(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    if area.height == 0 {
        return;
    }
    let today = Utc::now().date_naive();
    let width = area.width.saturating_sub(3) as usize;
    let mut lines: Vec<Line> = vec![Line::from(section_head("What's next", t))];

    match &fin.next_report {
        Some(NextReport::Scheduled(e)) => {
            let days = (e.date - today).num_days();
            let when = match e.hour.as_str() {
                "bmo" => " before the open",
                "amc" => " after the close",
                "dmh" => " during the day",
                _ => "",
            };
            lines.push(Line::from(vec![
                Span::styled("Next results     ", t.dim),
                Span::styled(e.date.format("%a %b %-d").to_string(), Style::new().fg(t.title).bold()),
                Span::styled(format!(" · in {days} days"), t.text),
            ]));
            if !when.is_empty() {
                lines.push(Line::styled(format!("                {when}"), t.dim));
            }
            if let Some(r) = e.revenue {
                let mut expect = vec![
                    Span::styled("Analysts expect  ", t.dim),
                    Span::styled(format!("sales {}", money(r, &fin.currency)), t.text),
                ];
                // Against the same quarter a year before.
                let year_ago = fin.quarters.iter().rev().find(|p| ((e.date - p.end).num_days() - 365 + 30).abs() <= 45);
                if let Some(g) = year_ago.and_then(|p| p.revenue).and_then(|b| growth(r, b)) {
                    expect.push(Span::styled(format!(" {}", pct(g)), tone(t, g)));
                }
                lines.push(Line::from(expect));
            }
            if let Some(eps) = e.eps {
                let lead = if e.revenue.is_some() { "                 " } else { "Analysts expect  " };
                lines.push(Line::from(vec![
                    Span::styled(lead, t.dim),
                    Span::styled(format!("EPS {}{eps:.2}", currency_sign(&fin.currency)), t.text),
                ]));
            }
        }
        Some(NextReport::Expected(d)) => lines.push(Line::from(vec![
            Span::styled("Next results  ", t.dim),
            Span::styled(format!("around {}", d.format("%b %-d")), Style::new().fg(t.title).bold()),
            Span::styled(" · a year after the same report last year", t.dim),
        ])),
        None => {}
    }
    if !fin.surprises.is_empty() {
        let mut s = vec![Span::styled("EPS vs forecast  ", t.dim)];
        for x in fin.surprises.iter().rev().take(4).rev() {
            let d = growth(x.actual, x.estimate).unwrap_or(x.actual - x.estimate);
            let mark = if x.actual >= x.estimate { "▲" } else { "▼" };
            s.push(Span::styled(format!("{mark}{d:+.0}% "), tone(t, x.actual - x.estimate)));
        }
        lines.push(Line::from(s));
    }

    // The selectable list.
    let feed = app.company_feed();
    let sel = app.company.as_ref().map_or(0, |v| v.sel).min(feed.len().saturating_sub(1));
    let focused = app.focus == Panel::Company;
    let mut sel_line = 0;
    let mut section = None;
    let breakdown = match app.ticker_breakdown() {
        Some(Load::Ready(b)) => Some(b),
        _ => None,
    };
    let mut shown_sections = Vec::new();
    for (i, item) in feed.iter().enumerate() {
        if section != Some(item.section) {
            section = Some(item.section);
            shown_sections.push(item.section);
            lines.push(Line::raw(""));
            lines.push(Line::styled(section_title(item.section).to_string(), Style::new().fg(t.subtitle).bold()));
        }
        let here = i == sel && focused;
        let marker = Span::styled(if here { "› " } else { "  " }, Style::new().fg(t.accent).bold());
        let text_style = if here { Style::new().fg(t.title) } else { Style::new().fg(t.text) };
        if i == sel {
            sel_line = lines.len();
        }
        match item.section {
            FeedSection::Filings => {
                let date = item.date.map(|d| d.format("%b %-d").to_string()).unwrap_or_default();
                lines.push(Line::from(vec![
                    marker,
                    Span::styled(format!("{date:<7}"), t.dim),
                    Span::styled(clip(&item.text, width.saturating_sub(9 + item.source.len())), text_style),
                    Span::styled(format!("  {}", item.source), t.dim),
                ]));
            }
            _ => {
                let max = if item.section == FeedSection::Outlook { 3 } else { 2 };
                let body = if item.section == FeedSection::Outlook {
                    format!("“{}”", item.text)
                } else {
                    item.text.clone()
                };
                for (k, l) in wrap(&body, width, max).into_iter().enumerate() {
                    let lead = if k == 0 { marker.clone() } else { Span::raw("  ") };
                    lines.push(Line::from(vec![lead, Span::styled(l, text_style)]));
                }
                let date = item.date.map(|d| format!(" · {}", d.format("%b %-d"))).unwrap_or_default();
                lines.push(Line::styled(format!("    {}{date}", item.source), t.dim));
            }
        }
    }
    // Say plainly when a section has nothing, so an empty space isn't a mystery.
    if let Some(b) = breakdown
        && !shown_sections.contains(&FeedSection::Outlook)
    {
        lines.push(Line::raw(""));
        lines.push(Line::styled(section_title(FeedSection::Outlook).to_string(), Style::new().fg(t.subtitle).bold()));
        lines.push(Line::styled(no_outlook(b), t.dim));
    }
    if !shown_sections.contains(&FeedSection::Plans) && breakdown.is_some() {
        lines.push(Line::raw(""));
        lines.push(Line::styled(section_title(FeedSection::Plans).to_string(), Style::new().fg(t.subtitle).bold()));
        lines.push(Line::styled("No launches or plans in the latest release or headlines.", t.dim));
    }
    for n in fin.notes.iter().chain(breakdown.map(|b| b.notes.iter()).into_iter().flatten()) {
        lines.push(Line::styled(n.clone(), t.dim));
    }

    // Keep the highlighted line in view.
    let h = area.height as usize;
    let offset = if focused && sel_line + 3 > h { (sel_line + 3 - h).min(lines.len().saturating_sub(h)) } else { 0 };
    f.render_widget(Paragraph::new(lines).scroll((offset as u16, 0)), area);
}

fn section_title(s: FeedSection) -> &'static str {
    match s {
        FeedSection::Outlook => "Outlook · the company's own words",
        FeedSection::Plans => "Products and plans",
        FeedSection::Filings => "Recent filings",
    }
}

fn no_outlook(b: &Breakdown) -> String {
    if b.notes.iter().any(|n| n.starts_with("No earnings release")) {
        "No earnings release in recent filings to read an outlook from.".into()
    } else {
        "The latest earnings release gives no figures for the months ahead (many companies only do so on the call)."
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_money_and_labels() {
        assert_eq!(money(102_466e6, "USD"), "$102.5B");
        assert_eq!(money(-1.25e9, "USD"), "-$1.2B");
        assert_eq!(money(868.5e9, "TWD"), "TWD 868.5B");
        assert_eq!(short_label("Q3 FY25"), "Q3'25");
        assert_eq!(short_label("Q4 2025"), "Q4'25");
        assert_eq!(tidy_name("NVIDIA CORP"), "Nvidia Corp");
        assert_eq!(tidy_name("Apple Inc."), "Apple Inc.");
    }

    #[test]
    fn wraps_and_clips() {
        let w = wrap("one two three four five six", 9, 2);
        assert_eq!(w, ["one two", "three …"]);
        assert_eq!(wrap("short", 20, 2), ["short"]);
    }
}
