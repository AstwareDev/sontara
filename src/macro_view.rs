//! The macro view: how economies are doing, country by country.
//!
//! ```text
//!  Growth Prices Jobs Income Debt Balance │ Europe Armenia │ Energy      ←→
//!  How much more an economy produced than the year before …   median 2.8 · 36 countries · 2024
//!  ┌ countries, best first ────────────────────────────┐ ┌ picked country ─────────┐
//!  │  1 🇬🇪 Georgia        9.4  ██████████  ⣀⣤⣶⣿⣿⣶  +1.2│ │ Georgia                 │
//!  │  2 🇦🇲 Armenia        5.9  ██████░░░░  …           │ │ Growth 9.4%  ⣀⣤⣶⣿       │
//!  └────────────────────────────────────────────────────┘ │ Prices 1.1%  …          │
//!                                                          └─────────────────────────┘
//! ```
//!
//! Text only: the figures are the picture. Oil is the last stop on the
//! strip, and `←→` walks on into its four maps.

use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::oil_view::{flagged, spark};
use super::{Theme, clip, mix};
use crate::app::{App, Load, Panel};
use crate::econ::{self, Gauge, Page, Report, Series};
use crate::oil::Scope;

/// Width of the card on the right.
const SIDE: u16 = 44;
/// Neighbours shown beside Armenia.
pub const NEIGHBOURS: [&str; 6] = ["AM", "GE", "AZ", "TR", "IR", "RU"];

/// One stop on the strip: a macro page or one of the oil maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Page(Page),
    Oil(Scope),
}

/// Every stop, left to right: six gauges, Europe, Armenia, four oil maps.
pub fn stops() -> Vec<Stop> {
    let mut v: Vec<Stop> = Gauge::ALL.into_iter().map(|g| Stop::Page(Page::Gauge(g))).collect();
    v.push(Stop::Page(Page::Europe));
    v.push(Stop::Page(Page::Armenia));
    v.extend(Scope::ALL.into_iter().map(Stop::Oil));
    v
}

/// Where the open view is on the strip.
pub fn here(app: &App) -> Stop {
    match app.oil.as_ref() {
        Some(v) => match v.page {
            Some(p) => Stop::Page(p),
            None => Stop::Oil(v.scope),
        },
        None => Stop::Page(Page::Gauge(Gauge::Growth)),
    }
}

/// The stop `by` places along, wrapping round.
pub fn step(from: Stop, by: isize) -> Stop {
    let all = stops();
    let i = all.iter().position(|s| *s == from).unwrap_or(0) as isize;
    all[(i + by).rem_euclid(all.len() as isize) as usize]
}

fn short(p: Page) -> &'static str {
    match p {
        Page::Gauge(Gauge::Growth) => "Growth",
        Page::Gauge(Gauge::Inflation) => "Prices",
        Page::Gauge(Gauge::Jobs) => "Jobs",
        Page::Gauge(Gauge::Income) => "Income",
        Page::Gauge(Gauge::Debt) => "Debt",
        Page::Gauge(Gauge::Balance) => "Balance",
        Page::Europe => "Europe",
        Page::Armenia => "Armenia",
        Page::Energy => "Energy",
    }
}

/// The row of chips along the top, on the macro pages and the oil maps.
pub fn strip(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let at = here(app);
    let chip = |on: bool, s: &str| {
        if on {
            Span::styled(format!(" {s} "), Style::new().fg(t.chip_fg).bg(t.chip_bg).bold())
        } else {
            Span::styled(format!(" {s} "), Style::new().fg(t.dim))
        }
    };
    let bar = || Span::styled("│", Style::new().fg(t.border));
    let mut spans = Vec::new();
    for g in Gauge::ALL {
        spans.push(chip(at == Stop::Page(Page::Gauge(g)), short(Page::Gauge(g))));
    }
    spans.push(bar());
    spans.push(chip(at == Stop::Page(Page::Europe), "Europe"));
    spans.push(chip(at == Stop::Page(Page::Armenia), "Armenia"));
    spans.push(bar());
    let energy = matches!(at, Stop::Oil(_));
    spans.push(chip(energy, "Energy"));
    spans.push(Span::styled("  ←→", t.dim));
    f.render_widget(Line::from(spans), area);
}

pub fn title(app: &App) -> Line<'static> {
    let page = app.oil.as_ref().and_then(|v| v.page).unwrap_or(Page::Gauge(Gauge::Growth));
    Line::from(match page {
        Page::Gauge(g) => format!(" Macro · {} ", g.name().to_lowercase()),
        Page::Europe => " Macro · prices in Europe, month by month ".to_string(),
        Page::Armenia => " Macro · Armenia ".to_string(),
        Page::Energy => " Macro · energy ".to_string(),
    })
}

// ------------------------------------------------------------------ colour

fn mix3(a: Color, b: Color, c: Color, x: f64) -> Color {
    if x < 0.5 { mix(a, b, (x * 2.0) as f32) } else { mix(b, c, ((x - 0.5) * 2.0) as f32) }
}

/// Good news green, bad news red, in between dim. Prices are best near 2%.
fn tone(t: &Theme, g: Gauge, v: f64, all: &[f64]) -> Color {
    let x = econ::rank_of(all, v);
    match g {
        Gauge::Growth | Gauge::Balance => mix3(t.down, t.dim, t.up, x),
        Gauge::Jobs | Gauge::Debt => mix3(t.down, t.dim, t.up, 1.0 - x),
        Gauge::Inflation => {
            let off = ((v - 2.0).abs() / 8.0).clamp(0.0, 1.0);
            mix3(t.up, t.dim, t.down, off)
        }
        Gauge::Income => mix(t.dim, t.accent, x as f32),
    }
}

fn signed(d: f64) -> String {
    let s = format!("{:.1}", d.abs());
    if d > 0.049 {
        format!("+{s}")
    } else if d < -0.049 {
        format!("−{s}")
    } else {
        " 0.0".to_string()
    }
}

/// A figure and its unit sign: "3.2%", "US$47 213".
fn figure(v: f64, unit: &str) -> String {
    match unit {
        "US$" => format!("${}", econ::number(v, unit)),
        _ => format!("{}%", econ::number(v, unit)),
    }
}

/// A bar for `v` against the largest figure, in eighths of a cell.
fn bar(v: f64, max: f64, width: usize, col: Color, t: &Theme) -> Vec<Span<'static>> {
    const PART: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths = ((v.abs() / max.max(1e-9)).clamp(0.0, 1.0) * width as f64 * 8.0).round() as usize;
    (0..width)
        .map(|i| {
            let n = eighths.saturating_sub(i * 8).min(8);
            match n {
                8 => Span::styled("█", Style::new().fg(col)),
                0 => Span::styled("·", Style::new().fg(t.border)),
                n => Span::styled(PART[n].to_string(), Style::new().fg(col)),
            }
        })
        .collect()
}

fn spark1(values: &[f64], w: usize) -> String {
    spark(values, w, 1).into_iter().next().unwrap_or_default()
}

// ------------------------------------------------------------------- draw

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(view) = app.oil.as_ref() else { return };
    let [strip_row, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
    strip(f, app, t, strip_row);
    let r = match app.macro_data.as_ref().map(|c| &c.state) {
        Some(Load::Ready(r)) => r,
        Some(Load::Failed(e)) => {
            let msg = vec![
                Line::styled("Couldn't load the macro figures.", Style::new().fg(t.down)),
                Line::styled(e.clone(), t.dim),
                Line::default(),
                Line::styled("Sontara asks again in 30 seconds.", t.dim),
            ];
            return f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), rest);
        }
        _ => {
            let spin = app.anim.spinner(Instant::now());
            return f.render_widget(
                Line::styled(format!("{spin}Asking the World Bank, Eurostat and Armstat…"), t.dim),
                rest,
            );
        }
    };
    let page = view.page.unwrap_or(Page::Gauge(Gauge::Growth));
    let items = app.macro_items();
    let sel = view.sel.min(items.len().saturating_sub(1));
    let picked = items.get(sel).cloned().unwrap_or_default();
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(4), Constraint::Length(1)]).areas(rest);
    match page {
        Page::Gauge(g) => {
            draw_head_world(f, r, g, t, head);
            let side_w = if body.width >= 100 { SIDE } else { 0 };
            let [list, side] = Layout::horizontal([Constraint::Min(30), Constraint::Length(side_w)]).areas(body);
            draw_world(f, r, g, &items, sel, t, list);
            if side_w > 0 {
                draw_nation_card(f, r, g, &picked, t, side);
            }
        }
        Page::Europe => {
            draw_head_europe(f, r, t, head);
            let side_w = if body.width >= 100 { SIDE } else { 0 };
            let [list, side] = Layout::horizontal([Constraint::Min(30), Constraint::Length(side_w)]).areas(body);
            draw_europe(f, r, &items, sel, t, list);
            if side_w > 0 {
                draw_europe_card(f, r, &picked, t, side);
            }
        }
        Page::Armenia | Page::Energy => {
            draw_head_armenia(f, r, t, head);
            draw_armenia(f, r, sel, t, body);
        }
    }
    draw_foot(f, app, r, t, foot);
}

fn draw_head_world(f: &mut Frame, r: &Report, g: Gauge, t: &Theme, area: Rect) {
    let mut spans = vec![Span::styled(g.about().to_string(), Style::new().fg(t.text))];
    if let Some(m) = r.median(g) {
        spans.push(Span::styled(
            format!(
                "   median {} · {} countries · {}",
                figure(m, g.unit()),
                r.spread(g).len(),
                r.latest_year(g).unwrap_or_default()
            ),
            t.dim,
        ));
    }
    f.render_widget(Line::from(spans), area);
}

fn draw_head_europe(f: &mut Frame, r: &Report, t: &Theme, area: Rect) {
    let mut spans = vec![Span::styled(
        "How much more consumer prices cost than a year ago (Eurostat HICP).",
        Style::new().fg(t.text),
    )];
    if let Some(p) = r.euro.first().and_then(|s| s.latest()) {
        spans.push(Span::styled(
            format!("   euro area {}% · {}", econ::number(p.value, "%"), econ::period_name(&p.period)),
            t.dim,
        ));
    }
    f.render_widget(Line::from(spans), area);
}

fn draw_head_armenia(f: &mut Frame, r: &Report, t: &Theme, area: Rect) {
    let n = r.armenia.len();
    let text = if n == 0 {
        "Armstat has not answered; the World Bank's yearly figures are below.".to_string()
    } else {
        "Monthly prices and activity from Armstat, then the World Bank's yearly figures beside Armenia's neighbours."
            .to_string()
    };
    f.render_widget(Line::styled(text, Style::new().fg(t.text)), area);
}

/// The first row to show so the picked one stays on screen.
fn window(sel: usize, rows: usize, len: usize) -> usize {
    sel.saturating_sub(rows / 2).min(len.saturating_sub(rows))
}

fn draw_world(f: &mut Frame, r: &Report, g: Gauge, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let spread = r.spread(g);
    let max = spread.iter().fold(0.0_f64, |a, v| a.max(v.abs()));
    let rows = area.height as usize;
    let first = window(sel, rows, items.len());
    let name_w = 24usize;
    let spark_w = 12usize;
    let bar_w = (area.width as usize).saturating_sub(5 + name_w + 9 + spark_w + 9).clamp(0, 30);
    let mut lines = Vec::new();
    for (i, code) in items.iter().enumerate().skip(first).take(rows) {
        let Some(n) = r.nation(code) else { continue };
        let Some(s) = n.get(g) else { continue };
        let Some(p) = s.latest() else { continue };
        let col = tone(t, g, p.value, &spread);
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let mut spans = vec![
            Span::styled(format!("{:>3} ", i + 1), base.fg(t.dim)),
            Span::styled(
                format!("{:<name_w$}", clip(&flagged(code, &n.name), name_w)),
                base.fg(if on { t.title } else { t.text }),
            ),
            Span::styled(format!("{:>9}", figure(p.value, g.unit())), base.fg(col).bold()),
            Span::styled("  ", base),
        ];
        spans.extend(
            bar(p.value, max, bar_w, col, t)
                .into_iter()
                .map(|s| Span::styled(s.content, s.style.bg(if on { t.raised } else { t.bg }))),
        );
        spans.push(Span::styled(format!("  {}", spark1(&s.values(), spark_w)), base.fg(t.dim)));
        let d = s.change().map(signed).unwrap_or_default();
        spans.push(Span::styled(format!(" {d:>6}"), base.fg(t.dim)));
        lines.push(Line::from(spans));
    }
    if lines.is_empty() {
        lines.push(Line::styled("No country has a figure for this yet.", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// One sentence on what the latest figure says.
pub fn reading(g: Gauge, name: &str, s: &Series) -> String {
    let (Some(p), prev) = (s.latest(), s.before()) else { return String::new() };
    let when = econ::period_name(&p.period);
    let v = figure(p.value, g.unit());
    let mut text = match g {
        Gauge::Growth => format!("{name}'s economy grew {v} in {when}"),
        Gauge::Inflation if p.value < 0.0 => {
            format!("Prices in {name} fell {} in {when}", figure(p.value.abs(), g.unit()))
        }
        Gauge::Inflation => format!("Prices in {name} rose {v} in {when}"),
        Gauge::Jobs => format!("{v} of {name}'s workforce had no job in {when}"),
        Gauge::Income => format!("{name} produced {v} per person in {when}"),
        Gauge::Debt => format!("{name}'s government owed {v} of a year's output in {when}"),
        Gauge::Balance => format!("{name}'s current account stood at {v} of output in {when}"),
    };
    if let Some(q) = prev {
        let d = p.value - q.value;
        let how = if d.abs() < 0.05 {
            "the same as".to_string()
        } else if g == Gauge::Income {
            format!("{} {} on the year before", if d > 0.0 { "up" } else { "down" }, figure(d.abs(), "US$"))
        } else {
            format!("{} points {} than", econ::number(d.abs(), "%"), if d > 0.0 { "higher" } else { "lower" })
        };
        let then = if g == Gauge::Income { String::new() } else { format!(" {}", econ::period_name(&q.period)) };
        text.push_str(&format!(", {how}{then}"));
    }
    text.push('.');
    if g == Gauge::Inflation {
        text.push_str(" Central banks mostly aim for about 2%.");
    }
    text
}

fn draw_nation_card(f: &mut Frame, r: &Report, g: Gauge, code: &str, t: &Theme, area: Rect) {
    let Some(n) = r.nation(code) else { return };
    let w = area.width.saturating_sub(2) as usize;
    let mut lines = vec![Line::styled(flagged(code, &n.name), Style::new().fg(t.title).bold()), Line::default()];
    for gg in Gauge::ALL {
        let Some(s) = n.get(gg) else { continue };
        let Some(p) = s.latest() else { continue };
        let col = tone(t, gg, p.value, &r.spread(gg));
        let on = gg == g;
        lines.push(Line::from(vec![
            Span::styled(format!("{} ", if on { "▸" } else { " " }), Style::new().fg(t.accent)),
            Span::styled(format!("{:<16}", gg.name()), Style::new().fg(if on { t.title } else { t.dim })),
            Span::styled(format!("{:>9}", figure(p.value, gg.unit())), Style::new().fg(col).bold()),
            Span::styled(format!("  {}", spark1(&s.values(), 8)), t.dim),
        ]));
    }
    if let Some(s) = n.get(g) {
        lines.push(Line::default());
        lines.push(Line::styled(format!("{} · {}", g.name(), g.unit()), t.dim));
        let h = 5usize;
        for l in spark(&s.values(), w.min(40), h) {
            lines.push(Line::styled(l, Style::new().fg(t.accent)));
        }
        if let (Some(a), Some(b)) = (s.points.first(), s.points.last()) {
            lines.push(Line::styled(
                format!("{}{:>w2$}", a.period, b.period, w2 = w.min(40).saturating_sub(a.period.len())),
                t.dim,
            ));
        }
        lines.push(Line::default());
        lines.push(Line::styled(reading(g, &n.name, s), Style::new().fg(t.text)));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

fn draw_europe(f: &mut Frame, r: &Report, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let spread = r.place_spread();
    let max = spread.iter().fold(0.0_f64, |a, v| a.max(v.abs()));
    let rows = area.height as usize;
    let first = window(sel, rows, items.len());
    let name_w = 20usize;
    let spark_w = 14usize;
    let bar_w = (area.width as usize).saturating_sub(5 + name_w + 9 + spark_w + 18).clamp(0, 30);
    let mut lines = Vec::new();
    for (i, code) in items.iter().enumerate().skip(first).take(rows) {
        let Some(pl) = r.place(code) else { continue };
        let Some(p) = pl.series.latest() else { continue };
        let col = tone(t, Gauge::Inflation, p.value, &spread);
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let mut spans = vec![
            Span::styled(format!("{:>3} ", i + 1), base.fg(t.dim)),
            Span::styled(
                format!("{:<name_w$}", clip(&flagged(code, &pl.name), name_w)),
                base.fg(if on { t.title } else { t.text }),
            ),
            Span::styled(format!("{:>8}", figure(p.value, "%")), base.fg(col).bold()),
            Span::styled("  ", base),
        ];
        spans.extend(
            bar(p.value, max, bar_w, col, t)
                .into_iter()
                .map(|s| Span::styled(s.content, s.style.bg(if on { t.raised } else { t.bg }))),
        );
        spans.push(Span::styled(format!("  {}", spark1(&pl.series.values(), spark_w)), base.fg(t.dim)));
        spans.push(Span::styled(format!(" {:>6}", signed(pl.series.change().unwrap_or(0.0))), base.fg(t.dim)));
        spans.push(Span::styled(format!("  {}", econ::period_name(&p.period)), base.fg(t.dim)));
        lines.push(Line::from(spans));
    }
    if lines.is_empty() {
        lines.push(Line::styled("Eurostat has not answered for the countries yet.", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_europe_card(f: &mut Frame, r: &Report, code: &str, t: &Theme, area: Rect) {
    let w = area.width.saturating_sub(2) as usize;
    let mut lines = vec![Line::styled("Euro area", Style::new().fg(t.title).bold()), Line::default()];
    for s in &r.euro {
        let Some(p) = s.latest() else { continue };
        lines.push(Line::from(vec![
            Span::styled(
                format!(
                    "{:<21}",
                    clip(s.label.trim_start_matches("Euro-area ").trim_end_matches(", year on year"), 20)
                ),
                t.dim,
            ),
            Span::styled(format!("{:>7}", figure(p.value, "%")), Style::new().fg(t.text).bold()),
            Span::styled(format!("  {}", spark1(&s.values(), 10)), t.dim),
        ]));
    }
    if let Some(pl) = r.place(code) {
        lines.push(Line::default());
        lines.push(Line::styled(flagged(code, &pl.name), Style::new().fg(t.title).bold()));
        lines.push(Line::styled("prices, year on year · %", t.dim));
        for l in spark(&pl.series.values(), w.min(40), 5) {
            lines.push(Line::styled(l, Style::new().fg(t.accent)));
        }
        if let (Some(a), Some(b)) = (pl.series.points.first(), pl.series.points.last()) {
            let (a, b) = (econ::period_name(&a.period), econ::period_name(&b.period));
            lines.push(Line::styled(format!("{a}{:>w2$}", b, w2 = w.min(40).saturating_sub(a.len())), t.dim));
        }
        lines.push(Line::default());
        lines.push(Line::styled(reading(Gauge::Inflation, &pl.name, &pl.series), Style::new().fg(t.text)));
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

fn draw_armenia(f: &mut Frame, r: &Report, sel: usize, t: &Theme, area: Rect) {
    let top_h =
        if r.armenia.is_empty() { 0 } else { (area.height * 2 / 5).clamp(8, 16).min(area.height.saturating_sub(12)) };
    let [top, table] = Layout::vertical([Constraint::Length(top_h), Constraint::Min(4)]).areas(area);
    if top_h > 0 {
        let n = r.armenia.len() as u32;
        let cols = Layout::horizontal((0..n).map(|_| Constraint::Ratio(1, n))).split(top);
        for (s, a) in r.armenia.iter().zip(cols.iter()) {
            let mut lines = vec![Line::styled(s.label.clone(), Style::new().fg(t.title).bold())];
            if let Some(p) = s.latest() {
                lines.push(Line::from(vec![
                    Span::styled(figure(p.value, "%"), Style::new().fg(t.text).bold()),
                    Span::styled(format!("  {} · {}", econ::period_name(&p.period), s.source), t.dim),
                ]));
            }
            let w = (a.width as usize).saturating_sub(2).min(60);
            for l in spark(&s.values(), w, (top_h as usize).saturating_sub(4).max(3)) {
                lines.push(Line::styled(l, Style::new().fg(t.accent)));
            }
            if let (Some(x), Some(y)) = (s.points.first(), s.points.last()) {
                let (x, y) = (econ::period_name(&x.period), econ::period_name(&y.period));
                lines.push(Line::styled(format!("{x}{:>w2$}", y, w2 = w.saturating_sub(x.len())), t.dim));
            }
            f.render_widget(Paragraph::new(lines), *a);
        }
    }
    // The World Bank's yearly figures beside the neighbours.
    let mut lines = vec![Line::from(
        std::iter::once(Span::styled(format!("{:<20}", "Armenia and neighbours"), Style::new().fg(t.dim)))
            .chain(
                Gauge::ALL
                    .iter()
                    .map(|g| Span::styled(format!("{:>10}", short(Page::Gauge(*g))), Style::new().fg(t.dim))),
            )
            .collect::<Vec<_>>(),
    )];
    for (i, code) in NEIGHBOURS.iter().enumerate() {
        let Some(n) = r.nation(code) else { continue };
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let mut spans = vec![Span::styled(
            format!("{:<20}", clip(&flagged(code, &n.name), 19)),
            base.fg(if on { t.title } else { t.text }),
        )];
        for g in Gauge::ALL {
            match n.get(g).and_then(|s| s.latest()) {
                Some(p) => spans.push(Span::styled(
                    format!("{:>10}", figure(p.value, g.unit())),
                    base.fg(tone(t, g, p.value, &r.spread(g))),
                )),
                None => spans.push(Span::styled(format!("{:>10}", "–"), base.fg(t.dim))),
            }
        }
        lines.push(Line::from(spans));
    }
    if let Some(n) = NEIGHBOURS.get(sel).and_then(|c| r.nation(c)) {
        lines.push(Line::default());
        for g in Gauge::ALL {
            if let Some(s) = n.get(g) {
                lines.push(Line::styled(reading(g, &n.name, s), Style::new().fg(t.dim)));
            }
        }
    }
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), table);
}

fn draw_foot(f: &mut Frame, app: &App, r: &Report, t: &Theme, area: Rect) {
    let mut spans = Vec::new();
    if app.focus == Panel::Oil {
        spans.push(Span::styled("↑↓ country  ←→ page  Esc close  ", t.dim));
    }
    match r.problems.first() {
        Some(p) => spans.push(Span::styled(clip(p, area.width as usize), Style::new().fg(t.ma_slow))),
        None => spans.push(Span::styled(format!("Data: {}", econ::CREDITS), Style::new().fg(mix(t.dim, t.bg, 0.2)))),
    }
    f.render_widget(Line::from(spans), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_walks_macro_then_oil_and_wraps() {
        let first = stops()[0];
        assert_eq!(first, Stop::Page(Page::Gauge(Gauge::Growth)));
        assert_eq!(step(first, -1), Stop::Oil(Scope::Ground), "left of the first is the last oil map");
        assert_eq!(step(Stop::Page(Page::Armenia), 1), Stop::Oil(Scope::Europe));
        assert_eq!(step(Stop::Oil(Scope::Ground), 1), first);
    }

    #[test]
    fn reading_says_what_changed() {
        let r = econ::sample();
        let n = r.nation("AM").unwrap();
        let s = n.get(Gauge::Inflation).unwrap();
        let text = reading(Gauge::Inflation, "Armenia", s);
        assert!(text.starts_with("Prices in Armenia r") || text.starts_with("Prices in Armenia fell"), "{text}");
        assert!(text.contains("about 2%"));
    }
}
