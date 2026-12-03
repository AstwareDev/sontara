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
use crate::app::{App, Badge, CompanyPage, FeedSection, Load, Panel};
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
    let page = app.company.as_ref().map(|v| v.page).unwrap_or_default();

    let [head, pages, _, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Length(1), Constraint::Min(4)])
            .areas(area);
    draw_head(f, fin, t, head);
    draw_pages(f, fin, t, page, pages);

    let blocks: Vec<Block> = match page {
        CompanyPage::Overview => overview(app, t, fin),
        CompanyPage::Cash => cash_page(app, t, fin),
        CompanyPage::Market => market_page(app, t, fin),
    };
    lay_out(f, body, blocks);
}

/// One part of a page: which column it goes in (0, 1 or 2), how much of
/// the column's height it wants, and how to draw it.
type DrawFn<'a> = Box<dyn Fn(&mut Frame, Rect) + 'a>;

struct Block<'a> {
    col: usize,
    height: Constraint,
    draw: DrawFn<'a>,
}

fn block<'a>(col: usize, height: Constraint, draw: impl Fn(&mut Frame, Rect) + 'a) -> Block<'a> {
    Block { col, height, draw: Box::new(draw) }
}

/// Three columns on a wide window, two on a medium one, one on a narrow
/// one: blocks meant for a column that isn't there join the last one.
fn lay_out(f: &mut Frame, body: Rect, blocks: Vec<Block>) {
    let cols: Vec<Rect> = if body.width >= 150 {
        let [a, _, b, _, c] = Layout::horizontal([
            Constraint::Percentage(43),
            Constraint::Length(3),
            Constraint::Percentage(30),
            Constraint::Length(3),
            Constraint::Fill(1),
        ])
        .areas(body);
        vec![a, b, c]
    } else if body.width >= 96 {
        let [a, _, b] =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Length(3), Constraint::Fill(1)]).areas(body);
        vec![a, b]
    } else {
        vec![body]
    };
    for (i, col) in cols.iter().enumerate() {
        let last = i == cols.len() - 1;
        // On a short window the blocks that don't fit leave out, last first:
        // charts need about 8 rows to read.
        let need = |b: &Block| match b.height {
            Constraint::Length(n) | Constraint::Min(n) => n,
            _ => 8,
        };
        let mut room = col.height;
        let mine: Vec<&Block> = blocks
            .iter()
            .filter(|b| b.col == i || (last && b.col > i))
            .enumerate()
            .take_while(|(k, b)| {
                let want = need(b) + u16::from(*k > 0);
                let fits = want <= room || *k == 0;
                room = room.saturating_sub(want);
                fits
            })
            .map(|(_, b)| b)
            .collect();
        if mine.is_empty() {
            continue;
        }
        // A blank row between blocks, so sections read apart.
        let mut constraints = Vec::new();
        for (k, b) in mine.iter().enumerate() {
            if k > 0 {
                constraints.push(Constraint::Length(1));
            }
            constraints.push(b.height);
        }
        let areas = Layout::vertical(constraints).split(*col);
        for (k, b) in mine.iter().enumerate() {
            (b.draw)(f, areas[k * 2]);
        }
    }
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
        spans.push(Span::styled("   gross margin ", t.dim));
        spans.push(Span::styled(format!("{m:.1}%"), Style::new().fg(t.text).bold()));
    }
    let month = chrono::Month::try_from(fin.fy_end_month as u8).map(|m| m.name()).unwrap_or("December");
    spans.push(Span::styled(
        format!(
            "   quarter ended {} · fiscal year ends in {month} · from SEC filings{}",
            last.end.format("%b %-d, %Y"),
            if fin.currency != "USD" { format!(" · in {}", fin.currency) } else { String::new() }
        ),
        t.dim,
    ));
    f.render_widget(Line::from(spans), area);
}

/// The page tabs: "Overview  Cash & shareholders  Valuation & Wall Street".
fn draw_pages(f: &mut Frame, fin: &Financials, t: &Theme, page: CompanyPage, area: Rect) {
    let mut spans = Vec::new();
    for p in CompanyPage::ALL {
        if p == page {
            spans.push(Span::styled(format!(" {} ", p.name()), Style::new().fg(t.chip_fg).bg(t.chip_bg).bold()));
        } else {
            spans.push(Span::styled(format!(" {} ", p.name()), t.subtitle));
        }
        spans.push(Span::raw(" "));
    }
    spans.push(Span::styled("  ← → turns the page", t.dim));
    if fin.quarters.iter().rev().take(QUARTERS).any(|q| q.derived) {
        spans.push(Span::styled(" · Q4 = full year minus 9 months", t.dim));
    }
    f.render_widget(Line::from(spans), area);
}

fn section_head(title: &str, t: &Theme) -> Span<'static> {
    Span::styled(title.to_string(), Style::new().fg(t.title).bold())
}

/// A section's first line: its title, and a quiet note after it.
fn heading(title: &str, note: &str, t: &Theme) -> Line<'static> {
    Line::from(vec![section_head(title, t), Span::styled(format!("   {note}"), t.dim)])
}

/// The latest quarters (up to 12), oldest first, with their index in
/// `fin.quarters` for growth against a year before.
fn recent(fin: &Financials) -> Vec<(usize, &Period)> {
    let from = fin.quarters.len().saturating_sub(QUARTERS);
    fin.quarters.iter().enumerate().skip(from).collect()
}

fn quarter_labels(fin: &Financials, q: &[(usize, &Period)]) -> Vec<String> {
    q.iter().map(|(_, p)| fin.quarter_label(p.end)).collect()
}

// ---------------------------------------------------------------------------
// Pages

fn overview<'a>(app: &'a App, t: &'a Theme, fin: &'a Financials) -> Vec<Block<'a>> {
    let q = recent(fin);
    let labels = quarter_labels(fin, &q);
    let cur = fin.currency.clone();
    let sales = Chart {
        title: "Sales and profit by quarter",
        kind: Kind::Bars,
        series: vec![
            Series { name: "sales", color: t.accent, values: q.iter().map(|(_, p)| p.revenue).collect() },
            Series { name: "profit", color: t.up, values: q.iter().map(|(_, p)| p.net).collect() },
        ],
        labels: labels.clone(),
        above: Some(q.iter().map(|(i, _)| fin.yoy(*i, |p| p.revenue)).collect()),
        above_name: "sales y/y",
        down_is_good: false,
        fmt: Box::new(move |v| money(v, &cur)),
        slot: Slot::CompanyBars,
        reference: None,
    };
    let margins = Chart {
        title: "Margins",
        kind: Kind::Lines,
        series: vec![
            Series { name: "gross", color: t.accent, values: q.iter().map(|(_, p)| p.margin(p.gross)).collect() },
            Series {
                name: "operating",
                color: t.ma_fast,
                values: q.iter().map(|(_, p)| p.margin(p.operating)).collect(),
            },
            Series { name: "net", color: t.up, values: q.iter().map(|(_, p)| p.margin(p.net)).collect() },
        ],
        labels,
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: Box::new(|v| format!("{v:.0}%")),
        slot: Slot::CompanyMargins,
        reference: None,
    };
    vec![
        block(0, Constraint::Fill(3), move |f, a| draw_chart(f, app, t, &sales, a)),
        block(0, Constraint::Fill(2), move |f, a| draw_chart(f, app, t, &margins, a)),
        block(1, Constraint::Length(9), move |f, a| draw_numbers(f, app, t, fin, a)),
        block(1, Constraint::Fill(1), move |f, a| draw_split(f, app, t, fin, a)),
        block(2, Constraint::Fill(1), move |f, a| draw_feed(f, app, t, fin, a)),
    ]
}

fn cash_page<'a>(app: &'a App, t: &'a Theme, fin: &'a Financials) -> Vec<Block<'a>> {
    let q = recent(fin);
    let labels = quarter_labels(fin, &q);
    let cur = fin.currency.clone();
    let money_fmt = move |c: String| -> Box<dyn Fn(f64) -> String> { Box::new(move |v| money(v, &c)) };
    let flow = Chart {
        title: "Cash flow by quarter",
        kind: Kind::Bars,
        series: vec![
            Series { name: "from operations", color: t.accent, values: q.iter().map(|(_, p)| p.cash_ops).collect() },
            Series { name: "free cash", color: t.up, values: q.iter().map(|(_, p)| p.free_cash()).collect() },
        ],
        labels: labels.clone(),
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: money_fmt(cur.clone()),
        slot: Slot::CompanyBars,
        reference: None,
    };
    let balance = Chart {
        title: "Cash and debt",
        kind: Kind::Lines,
        series: vec![
            Series { name: "cash", color: t.up, values: q.iter().map(|(_, p)| p.cash).collect() },
            Series { name: "debt", color: t.down, values: q.iter().map(|(_, p)| p.debt).collect() },
        ],
        labels: labels.clone(),
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: money_fmt(cur.clone()),
        slot: Slot::CompanyMargins,
        reference: None,
    };
    let returned = Chart {
        title: "Paid to shareholders",
        kind: Kind::Bars,
        series: vec![
            Series { name: "buybacks", color: t.accent, values: q.iter().map(|(_, p)| p.buybacks).collect() },
            Series { name: "dividends", color: t.ma_slow, values: q.iter().map(|(_, p)| p.dividends).collect() },
        ],
        labels: labels.clone(),
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: money_fmt(cur.clone()),
        slot: Slot::CompanyThird,
        reference: None,
    };
    let shares = Chart {
        title: "Share count",
        kind: Kind::Lines,
        series: vec![Series { name: "diluted", color: t.ma_fast, values: q.iter().map(|(_, p)| p.shares).collect() }],
        labels,
        above: Some(q.iter().map(|(i, _)| fin.yoy(*i, |p| p.shares)).collect()),
        above_name: "y/y",
        down_is_good: true,
        fmt: Box::new(short_number),
        slot: Slot::CompanyFourth,
        reference: None,
    };
    vec![
        block(0, Constraint::Fill(3), move |f, a| draw_chart(f, app, t, &flow, a)),
        block(0, Constraint::Fill(2), move |f, a| draw_chart(f, app, t, &balance, a)),
        block(1, Constraint::Fill(3), move |f, a| draw_chart(f, app, t, &returned, a)),
        block(1, Constraint::Fill(2), move |f, a| draw_chart(f, app, t, &shares, a)),
        block(2, Constraint::Fill(1), move |f, a| draw_cash_summary(f, t, fin, a)),
    ]
}

fn market_page<'a>(app: &'a App, t: &'a Theme, fin: &'a Financials) -> Vec<Block<'a>> {
    let v = valuation(app, fin);
    let median = |xs: &[Option<f64>]| {
        let mut h: Vec<f64> = xs.iter().take(xs.len().saturating_sub(1)).flatten().copied().collect();
        h.sort_by(f64::total_cmp);
        (!h.is_empty()).then(|| h[h.len() / 2])
    };
    let ps_median = median(&v.ps);
    let pe_median = median(&v.pe);
    let times = |x: f64| format!("{x:.1}×");
    let ps = Chart {
        title: "Price to sales, against its own history",
        kind: Kind::Lines,
        series: vec![Series { name: "P/S", color: t.accent, values: v.ps.clone() }],
        labels: v.labels.clone(),
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: Box::new(times),
        slot: Slot::CompanyBars,
        reference: ps_median.map(|m| (m, format!("median {m:.1}×"))),
    };
    let pe = Chart {
        title: "Price to earnings",
        kind: Kind::Lines,
        series: vec![Series { name: "P/E", color: t.ma_fast, values: v.pe.clone() }],
        labels: v.labels.clone(),
        above: None,
        above_name: "",
        down_is_good: false,
        fmt: Box::new(times),
        slot: Slot::CompanyMargins,
        reference: pe_median.map(|m| (m, format!("median {m:.1}×"))),
    };
    let sign = currency_sign(&fin.currency).to_string();
    let eps = Chart {
        title: "Earnings per share against forecasts",
        kind: Kind::Bars,
        series: vec![
            Series {
                name: "forecast",
                color: t.band,
                values: fin.surprises.iter().map(|s| Some(s.estimate)).collect(),
            },
            Series { name: "actual", color: t.up, values: fin.surprises.iter().map(|s| Some(s.actual)).collect() },
        ],
        labels: fin.surprises.iter().map(|s| fin.quarter_label(s.period)).collect(),
        above: Some(fin.surprises.iter().map(|s| growth(s.actual, s.estimate)).collect()),
        above_name: "beat",
        down_is_good: false,
        fmt: Box::new(move |v| format!("{sign}{v:.2}")),
        slot: Slot::CompanyThird,
        reference: None,
    };
    let has_eps = !fin.surprises.is_empty();
    let has_history = v.ps.iter().flatten().count() >= 2;
    let mut blocks = Vec::new();
    if has_history {
        blocks.push(block(0, Constraint::Fill(1), move |f, a| draw_chart(f, app, t, &ps, a)));
        blocks.push(block(0, Constraint::Fill(1), move |f, a| draw_chart(f, app, t, &pe, a)));
    } else {
        blocks.push(block(0, Constraint::Fill(1), move |f, a| {
            let spin = app.anim.spinner(Instant::now());
            let lines = vec![
                heading("Price to sales, against its own history", "", t),
                Line::styled(
                    match app.chart(crate::command::Range::Year5) {
                        Some(Load::Failed(e)) => format!("Couldn't load price history: {e}"),
                        _ if fin.currency != "USD" => "Reports in another currency, so the ratios are left out.".into(),
                        _ => format!("{spin}Loading five years of prices…"),
                    },
                    t.dim,
                ),
            ];
            f.render_widget(Paragraph::new(lines), a);
        }));
    }
    if has_eps {
        blocks.push(block(1, Constraint::Fill(1), move |f, a| draw_chart(f, app, t, &eps, a)));
    }
    blocks.push(block(1, Constraint::Fill(1), move |f, a| draw_ratings(f, t, fin, a)));
    blocks.push(block(2, Constraint::Length(9), move |f, a| draw_value_summary(f, app, t, fin, a)));
    blocks.push(block(2, Constraint::Fill(1), move |f, a| draw_insiders(f, app, t, fin, a)));
    blocks
}

// ---------------------------------------------------------------------------
// Charts

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bars,
    Lines,
}

struct Series {
    name: &'static str,
    color: Color,
    values: Vec<Option<f64>>,
}

/// A chart over a row of periods: grouped bars or lines, a value axis on
/// the left, period names underneath, and optionally a % change row above
/// and a dashed reference line (a median).
struct Chart {
    title: &'static str,
    kind: Kind,
    series: Vec<Series>,
    labels: Vec<String>,
    /// A % shown above each period (growth, or a beat), and what it means.
    above: Option<Vec<Option<f64>>>,
    above_name: &'static str,
    /// True when a fall is the good direction (fewer shares).
    down_is_good: bool,
    fmt: Box<dyn Fn(f64) -> String>,
    slot: Slot,
    reference: Option<(f64, String)>,
}

fn draw_chart(f: &mut Frame, app: &App, t: &Theme, c: &Chart, area: Rect) {
    if area.height < 4 || area.width < AXIS + 8 {
        return;
    }
    // Title, then a legend: each series with its latest value. The legend
    // moves to its own line when it doesn't fit beside the title.
    let mut legend: Vec<Span> = Vec::new();
    for s in &c.series {
        let latest = s.values.iter().rev().flatten().next().map(|v| (c.fmt)(*v)).unwrap_or_default();
        legend.push(Span::styled(format!("   ━ {} ", s.name), Style::new().fg(s.color)));
        legend.push(Span::styled(latest, Style::new().fg(t.text).bold()));
    }
    if let Some((_, name)) = &c.reference {
        legend.push(Span::styled(format!("   ┄ {name}"), t.dim));
    }
    let legend_w: usize = legend.iter().map(|s| s.content.chars().count()).sum();
    let beside = c.title.chars().count() + legend_w <= area.width as usize;
    let own_line = !beside && area.height >= 8;
    let has_above = c.above.is_some() && area.height >= 6;
    let [title, legend_row, above_row, plot_row, labels_row] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(u16::from(own_line)),
        Constraint::Length(u16::from(has_above)),
        Constraint::Min(2),
        Constraint::Length(1),
    ])
    .areas(area);
    let mut head = vec![section_head(c.title, t)];
    if beside {
        head.extend(legend);
    } else if own_line {
        if let Some(first) = legend.first_mut() {
            first.content = first.content.trim_start().to_string().into();
        }
        f.render_widget(Line::from(legend), legend_row);
    }
    f.render_widget(Line::from(head), title);
    let [axis, plot] = Layout::horizontal([Constraint::Length(AXIS), Constraint::Min(4)]).areas(plot_row);

    // As many periods as fit, newest last.
    let total = c.labels.len();
    if total == 0 {
        return;
    }
    let n = total.min((plot.width / 5).max(1) as usize);
    let from = total - n;
    let vals = |s: &Series| s.values.iter().skip(from).copied().collect::<Vec<Option<f64>>>();
    let series: Vec<(Color, Vec<Option<f64>>)> = c.series.iter().map(|s| (s.color, vals(s))).collect();

    let mut all: Vec<f64> = series.iter().flat_map(|(_, v)| v.iter().flatten().copied()).collect();
    if let Some((r, _)) = c.reference {
        all.push(r);
    }
    if all.is_empty() {
        let msg = Line::styled("Not in this company's reports.", t.dim);
        return f.render_widget(Paragraph::new(msg), plot_row);
    }
    let (mut lo, mut hi) = all.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    if c.kind == Kind::Bars {
        lo = lo.min(0.0);
        hi = hi.max(0.0);
    }
    let span = (hi - lo).max(hi.abs().max(1e-9) * 0.1);
    hi += span * 0.08;
    if c.kind == Kind::Lines || lo < 0.0 {
        lo -= span * 0.08;
    }
    let last = n - 1;
    let slot = plot.width as f32 / n as f32;

    // Axis values: top, bottom, and zero when it's inside.
    let buf = f.buffer_mut();
    let axis_at = |buf: &mut Buffer, y: u16, v: f64| {
        let s = (c.fmt)(v);
        buf.set_string(axis.x, y, format!("{s:>w$} ", w = (AXIS - 1) as usize), Style::new().fg(t.dim));
    };
    let row_of = |v: f64| -> u16 {
        let frac = (v - lo) / (hi - lo);
        plot.bottom() - 1 - ((frac * (plot.height - 1) as f64).round() as u16).min(plot.height - 1)
    };
    axis_at(buf, plot.y, hi);
    axis_at(buf, plot.bottom() - 1, lo);
    if lo < 0.0 && hi > 0.0 {
        let y = row_of(0.0);
        if y > plot.y + 1 && y + 2 < plot.bottom() {
            axis_at(buf, y, 0.0);
        }
    }
    if has_above {
        buf.set_string(axis.x, above_row.y, format!("{:>w$} ", c.above_name, w = (AXIS - 1) as usize), t.dim);
    }

    // Changes above, period names below.
    for k in 0..n {
        let x0 = plot.x + (k as f32 * slot) as u16;
        let w = slot as u16;
        let centre = |s: &str| x0 + w.saturating_sub(s.chars().count() as u16) / 2;
        if has_above && let Some(Some(g)) = c.above.as_ref().and_then(|a| a.get(from + k)) {
            let s = if w >= 6 {
                pct(*g)
            } else if g.abs() >= 10.0 {
                format!("{g:+.0}")
            } else {
                format!("{g:+.1}")
            };
            buf.set_string(centre(&s), above_row.y, &s, Style::new().fg(tone(t, if c.down_is_good { -g } else { *g })));
        }
        if w < 7 && (last - k) % 2 == 1 {
            continue;
        }
        let full = &c.labels[from + k];
        let s = if (w as usize) > full.chars().count() { full.clone() } else { short_label(full) };
        let style = if k == last { Style::new().fg(t.text).bold() } else { Style::new().fg(t.dim) };
        buf.set_string(centre(&s), labels_row.y, clip(&s, w as usize), style);
    }

    if let Some(mut cv) = app.gfx.canvas(plot) {
        let (w, h) = (cv.width(), cv.height());
        let pad = if c.kind == Kind::Lines { 4.0 * cv.scale } else { 0.0 };
        let y = |v: f64| pad + ((hi - v) / (hi - lo)) as f32 * (h - 2.0 * pad);
        cv.line((0.0, y(hi)), (w, y(hi)), 1.0, rgba(t.grid, 1.0), Some((3.0, 4.0)));
        cv.line((0.0, y((hi + lo) / 2.0)), (w, y((hi + lo) / 2.0)), 1.0, rgba(t.grid, 1.0), Some((3.0, 4.0)));
        if lo < 0.0 && hi > 0.0 || c.kind == Kind::Bars {
            cv.line((0.0, y(0.0)), (w, y(0.0)), 1.0, rgba(t.dim, 0.8), None);
        }
        if let Some((r, _)) = c.reference {
            cv.line((0.0, y(r)), (w, y(r)), 1.5, rgba(t.subtitle, 0.8), Some((6.0, 5.0)));
        }
        let sw = w / n as f32;
        match c.kind {
            Kind::Bars => {
                let k = series.len().max(1) as f32;
                let group = sw * 0.74;
                let bw = group / k;
                for i in 0..n {
                    let fade = if i == last { 1.0 } else { 0.62 };
                    let left = i as f32 * sw + (sw - group) / 2.0;
                    for (j, (color, values)) in series.iter().enumerate() {
                        let Some(v) = values[i] else { continue };
                        let color = if v < 0.0 { t.down } else { *color };
                        let (top, bottom) = if v >= 0.0 { (y(v), y(0.0)) } else { (y(0.0), y(v)) };
                        let x = left + j as f32 * bw;
                        cv.rect(x, top, (bw * 0.86).max(2.0), (bottom - top).max(1.0), rgba(color, fade));
                    }
                }
            }
            Kind::Lines => {
                for (color, values) in &series {
                    let pts: Vec<(f32, f32)> = values
                        .iter()
                        .enumerate()
                        .filter_map(|(k, v)| Some((k as f32 * sw + sw / 2.0, y((*v)?))))
                        .collect();
                    // A soft wash under a lone line makes it read as an area.
                    if series.len() == 1 && pts.len() >= 2 {
                        let floor: Vec<(f32, f32)> = pts.iter().map(|p| (p.0, h)).collect();
                        cv.fill_between(&pts, &floor, rgba(*color, 0.12));
                    }
                    cv.polyline(&pts, 2.0, rgba(*color, 0.95), None);
                    for p in &pts {
                        let r = 2.0 * cv.scale;
                        cv.rect(p.0 - r, p.1 - r, 2.0 * r, 2.0 * r, rgba(*color, 1.0));
                    }
                }
            }
        }
        app.gfx.show(c.slot, plot, cv, buf);
        return;
    }

    // Text: thin strokes for bars, Braille for lines.
    if let Some((r, _)) = c.reference {
        let y = row_of(r);
        for x in plot.left()..plot.right() {
            buf[(x, y)].set_symbol("┄").set_fg(t.dim);
        }
    }
    match c.kind {
        Kind::Bars => {
            let halves = plot.height as f64 * 2.0;
            let pos = |v: f64| ((v - lo) / (hi - lo) * halves).round() as i32;
            for i in 0..n {
                let x0 = plot.x + (i as f32 * slot) as u16;
                let mid = x0 + (slot as u16).saturating_sub(series.len() as u16) / 2;
                for (j, (color, values)) in series.iter().enumerate() {
                    let Some(v) = values[i] else { continue };
                    let color = if v < 0.0 { t.down } else { *color };
                    let color = if i == last { color } else { mix(color, t.bg, 0.35) };
                    stroke(buf, plot, mid + j as u16, pos(0.0), pos(v), color);
                }
            }
        }
        Kind::Lines => {
            let mut dots = Dots::new(plot);
            let dh = plot.height as i32 * 4;
            let dy = |v: f64| ((hi - v) / (hi - lo) * (dh - 1) as f64).round() as i32;
            for (color, values) in &series {
                let pts: Vec<(i32, i32)> = values
                    .iter()
                    .enumerate()
                    .filter_map(|(k, v)| Some((((k as f32 + 0.5) * slot * 2.0) as i32, dy((*v)?))))
                    .collect();
                for w in pts.windows(2) {
                    dots.line(w[0], w[1], *color);
                }
                if pts.len() == 1 {
                    dots.set(pts[0].0, pts[0].1, *color);
                }
            }
            dots.draw(buf);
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

// ---------------------------------------------------------------------------
// Cash and shareholders

fn draw_cash_summary(f: &mut Frame, t: &Theme, fin: &Financials, area: Rect) {
    let cur = fin.currency.as_str();
    let last = fin.quarters.last().expect("checked by draw");
    let width = area.width as usize;
    let mut lines = vec![heading("In plain words", "the last 12 months", t), Line::raw("")];
    let say = |lines: &mut Vec<Line<'static>>, label: &str, value: String, color: Color, text: String| {
        lines.push(Line::from(vec![
            Span::styled(format!("{label:<14}"), t.dim),
            Span::styled(value, Style::new().fg(color).bold()),
        ]));
        for l in wrap(&text, width.saturating_sub(2), 3) {
            lines.push(Line::styled(format!("  {l}"), t.subtitle));
        }
        lines.push(Line::raw(""));
    };

    let sales = fin.ttm(|p| p.revenue);
    let free = fin.ttm(|p| p.free_cash());
    if let Some(fc) = free {
        let margin = sales.filter(|s| *s > 0.0).map(|s| fc / s * 100.0);
        let text = match margin {
            Some(m) if fc > 0.0 => {
                format!("Kept {} of every 100 in sales as cash after paying for buildings and equipment.", m.round())
            }
            _ if fc <= 0.0 => "Spent more cash than the business brought in.".into(),
            _ => String::new(),
        };
        say(&mut lines, "Free cash", money(fc, cur), tone(t, fc), text);
    }
    if let (Some(c), Some(d)) = (last.cash, last.debt) {
        let net = c - d;
        let text = if net >= 0.0 {
            format!("Holds {} cash and investments, more than its {} of debt.", money(c, cur), money(d, cur))
        } else {
            format!("Owes {} in debt against {} of cash and investments.", money(d, cur), money(c, cur))
        };
        say(&mut lines, if net >= 0.0 { "Net cash" } else { "Net debt" }, money(net.abs(), cur), tone(t, net), text);
    } else if let Some(c) = last.cash {
        say(&mut lines, "Cash", money(c, cur), t.text, "Cash and short-term investments; no debt reported.".into());
    }
    let buybacks = fin.ttm(|p| Some(p.buybacks.unwrap_or(0.0))).filter(|v| *v > 0.0);
    let dividends = fin.ttm(|p| Some(p.dividends.unwrap_or(0.0))).filter(|v| *v > 0.0);
    let paid = buybacks.unwrap_or(0.0) + dividends.unwrap_or(0.0);
    if paid > 0.0 {
        let mut text = match (buybacks, dividends) {
            (Some(b), Some(d)) => format!("{} buying back shares and {} in dividends.", money(b, cur), money(d, cur)),
            (Some(b), None) => format!("{} buying back its own shares.", money(b, cur)),
            (None, Some(d)) => format!("{} in dividends.", money(d, cur)),
            _ => String::new(),
        };
        if let Some(fc) = free.filter(|v| *v > 0.0) {
            text.push_str(&format!(" That is {:.0}% of its free cash.", paid / fc * 100.0));
        }
        say(&mut lines, "Paid out", money(paid, cur), t.accent, text);
    } else {
        say(&mut lines, "Paid out", "nothing".into(), t.dim, "No buybacks or dividends in the last year.".into());
    }
    let q = fin.quarters.len();
    if let Some(g) = fin.yoy(q - 1, |p| p.shares) {
        let text = if g > 0.5 {
            "More shares than a year ago, so each share owns a little less of the company (often stock pay for staff)."
        } else if g < -0.5 {
            "Fewer shares than a year ago, so each share owns a little more of the company."
        } else {
            "About the same number of shares as a year ago."
        };
        let color = if g > 0.5 {
            t.down
        } else if g < -0.5 {
            t.up
        } else {
            t.text
        };
        say(&mut lines, "Share count", pct(g), color, text.into());
    }
    f.render_widget(Paragraph::new(lines), area);
}

// ---------------------------------------------------------------------------
// Valuation and Wall Street

/// Price to sales and price to earnings at each quarter's end, from the
/// five-year price history and that quarter's diluted share count, then
/// one more point for now, from the live price.
struct Valuation {
    labels: Vec<String>,
    ps: Vec<Option<f64>>,
    pe: Vec<Option<f64>>,
}

fn valuation(app: &App, fin: &Financials) -> Valuation {
    let mut v = Valuation { labels: vec![], ps: vec![], pe: vec![] };
    if fin.currency != "USD" {
        return v;
    }
    let Some(Load::Ready(history)) = app.chart(crate::command::Range::Year5) else {
        return v;
    };
    let candles = &history.candles;
    let close_on = |d: NaiveDate| -> Option<f64> {
        let t = d.and_hms_opt(23, 59, 59)?.and_utc().timestamp();
        let i = candles.partition_point(|c| c.t <= t);
        let c = candles.get(i.checked_sub(1)?)?;
        // A gap of more than two weeks means the history doesn't reach back.
        (t - c.t < 14 * 86_400).then_some(c.c)
    };
    let ttm_at = |i: usize, pick: fn(&Period) -> Option<f64>| -> Option<f64> {
        (i >= 3).then(|| fin.quarters[i - 3..=i].iter().map(pick).sum::<Option<f64>>()).flatten()
    };
    let ratio = |cap: f64, den: Option<f64>| den.filter(|d| *d > 0.0).map(|d| cap / d);
    for (i, p) in recent(fin) {
        let cap = close_on(p.end).zip(p.shares).map(|(c, s)| c * s);
        v.labels.push(fin.quarter_label(p.end));
        v.ps.push(cap.and_then(|c| ratio(c, ttm_at(i, |p| p.revenue))));
        v.pe.push(cap.and_then(|c| ratio(c, ttm_at(i, |p| p.net))));
    }
    let price = app.price(&app.ticker);
    let shares = fin.shares.map(|s| s.0).or(fin.quarters.last().and_then(|p| p.shares));
    if price.badge != Badge::Sample
        && let Some(s) = shares
    {
        let cap = price.price * s;
        v.labels.push("now".into());
        v.ps.push(ratio(cap, fin.ttm(|p| p.revenue)));
        v.pe.push(ratio(cap, fin.ttm(|p| p.net)));
    }
    v
}

fn draw_value_summary(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    let v = valuation(app, fin);
    let mut lines = vec![heading("Cheap or dear?", "against its own past", t), Line::raw("")];
    let width = area.width as usize;
    let mut judge = |name: &str, xs: &[Option<f64>]| {
        let Some(Some(now)) = xs.last() else { return };
        let mut past: Vec<f64> = xs[..xs.len() - 1].iter().flatten().copied().collect();
        if past.len() < 3 {
            return;
        }
        past.sort_by(f64::total_cmp);
        let median = past[past.len() / 2];
        let diff = (now / median - 1.0) * 100.0;
        let word = if diff > 15.0 {
            "above"
        } else if diff < -15.0 {
            "below"
        } else {
            "near"
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{name:<19}"), t.dim),
            Span::styled(format!("{now:.1}×"), Style::new().fg(t.text).bold()),
        ]));
        lines.push(Line::styled(
            format!("  {word} its usual {median:.1}×"),
            Style::new().fg(if word == "near" { t.subtitle } else { tone(t, -diff) }),
        ));
    };
    judge("Price to sales", &v.ps);
    judge("Price to earnings", &v.pe);
    if lines.len() == 2 {
        lines.push(Line::styled("Needs a live price and a few years of reports.", t.dim));
    }
    lines.push(Line::raw(""));
    for l in wrap(
        "Usual = the median over the last three years. Peers, price targets and fund ownership need paid data, so they're left out.",
        width,
        4,
    ) {
        lines.push(Line::styled(l, t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// What analysts say, month by month: a bar split into strong buy, buy,
/// hold, sell and strong sell.
fn draw_ratings(f: &mut Frame, t: &Theme, fin: &Financials, area: Rect) {
    let mut lines = Vec::new();
    let Some(latest) = fin.ratings.last() else {
        lines.push(heading("What analysts say", "", t));
        lines.push(Line::styled(
            if fin.surprises.is_empty() {
                "Add a free Finnhub key (keys command) to see analyst ratings."
            } else {
                "No analyst ratings for this company."
            },
            t.dim,
        ));
        return f.render_widget(Paragraph::new(lines), area);
    };
    lines.push(heading(
        "What analysts say",
        &format!("{} analysts, {:.0}% say buy", latest.total(), latest.buy_share() * 100.0),
        t,
    ));
    let colors = [t.up, mix(t.up, t.bg, 0.45), t.dim, mix(t.down, t.bg, 0.45), t.down];
    lines.push(Line::from(
        ["strong buy", "buy", "hold", "sell", "strong sell"]
            .iter()
            .zip(colors)
            .flat_map(|(n, c)| [Span::styled("■", Style::new().fg(c)), Span::styled(format!("{n} "), t.dim)])
            .collect::<Vec<_>>(),
    ));
    let bar_w = (area.width as usize).saturating_sub(12).max(10);
    let room = (area.height as usize).saturating_sub(3);
    let most = fin.ratings.iter().map(|r| r.total()).max().unwrap_or(1).max(1);
    for r in fin.ratings.iter().rev().take(room).rev() {
        let mut spans = vec![Span::styled(format!("{:<7} ", r.month.format("%b %y")), t.dim)];
        let width = (bar_w as f64 * r.total() as f64 / most as f64).round() as usize;
        let counts = [r.strong_buy, r.buy, r.hold, r.sell, r.strong_sell];
        let mut used = 0usize;
        let mut acc = 0u32;
        for (n, c) in counts.iter().zip(colors) {
            acc += n;
            let end = (width as f64 * acc as f64 / r.total().max(1) as f64).round() as usize;
            if end > used {
                spans.push(Span::styled("█".repeat(end - used), Style::new().fg(c)));
                used = end;
            }
        }
        spans.push(Span::styled(format!(" {}", r.total()), t.dim));
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_insiders(f: &mut Frame, app: &App, t: &Theme, fin: &Financials, area: Rect) {
    let _ = app;
    let cur = fin.currency.as_str();
    let width = area.width as usize;
    let mut lines = Vec::new();
    if fin.insiders.is_empty() {
        lines.push(heading("Insider trades", "last 6 months", t));
        lines.push(Line::styled(
            if fin.surprises.is_empty() && fin.ratings.is_empty() {
                "Add a free Finnhub key (keys command) to see insider trades."
            } else {
                "No open-market buys or sales by insiders in six months."
            },
            t.dim,
        ));
        return f.render_widget(Paragraph::new(lines), area);
    }
    let (bought, sold) = fin.insiders.iter().fold((0.0, 0.0), |(b, s), x| match x.value() {
        Some(v) if v > 0.0 => (b + v, s),
        Some(v) => (b, s - v),
        None => (b, s),
    });
    lines.push(heading("Insider trades", "last 6 months", t));
    lines.push(Line::from(vec![
        Span::styled("bought ", t.dim),
        Span::styled(money(bought, cur), Style::new().fg(t.up).bold()),
        Span::styled("   sold ", t.dim),
        Span::styled(money(sold, cur), Style::new().fg(t.down).bold()),
    ]));
    for l in wrap("Sales are often pre-planned or for taxes; buys with their own money say more.", width, 3) {
        lines.push(Line::styled(l, t.dim));
    }
    lines.push(Line::raw(""));
    let name_w = width.saturating_sub(23).clamp(8, 28);
    for x in &fin.insiders {
        let (word, color) = if x.shares > 0.0 { ("bought", t.up) } else { ("sold  ", t.down) };
        let mut spans = vec![
            Span::styled(format!("{} ", x.date.format("%b %d")), t.dim),
            Span::styled(format!("{:<w$} ", clip(&tidy_person(&x.name), name_w), w = name_w), t.text),
            Span::styled(format!("{word} "), Style::new().fg(color)),
        ];
        spans.push(Span::styled(
            x.value().map(|v| money(v.abs(), cur)).unwrap_or_else(|| short_number(x.shares.abs())),
            Style::new().fg(color).bold(),
        ));
        lines.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// "HUANG JEN HSUN" → "Huang Jen Hsun"; names already in mixed case stay.
fn tidy_person(name: &str) -> String {
    if name.chars().any(|c| c.is_lowercase()) {
        return name.to_string();
    }
    name.split_whitespace()
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(first) => first.to_uppercase().chain(c.flat_map(|c| c.to_lowercase())).collect(),
                None => String::new(),
            }
        })
        .collect::<Vec<String>>()
        .join(" ")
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
