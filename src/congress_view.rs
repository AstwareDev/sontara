//! The Congress view: stocks members of the US House and Senate trade, as
//! they report them under the STOCK Act.
//!
//! ```text
//!  Latest trades · Stocks · Members                                   ←→
//!  64 filings · bought $9.3m · sold $4.1m · 11 filed late · Capitol Trades
//!  ┌ newest first ─────────────────────────────────────┐ ┌ picked trade ────────┐
//!  │ 12-09  Priya Raman  D·S·NY  BUY  NVDA  $15k-50k  3d │ │ Priya Raman          │
//!  └──────────────────────────────────────────────────────┘ └──────────────────────┘
//! ```
//!
//! Text only: the figures are the picture. Amounts are the dollar brackets
//! members must use, so sums are estimates (the middle of each bracket).

use std::time::Instant;

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use super::{Theme, clip};
use crate::app::{App, Load};
use crate::congress::{self, Kind, Page, Report, Trade, money};

/// Width of the card on the right.
const SIDE: u16 = 42;

fn kind_color(t: &Theme, k: Kind) -> Color {
    match k {
        Kind::Buy => t.up,
        Kind::Sell => t.down,
        Kind::Exchange => t.dim,
    }
}

fn party_color(t: &Theme, p: &str) -> Color {
    match p {
        "D" => t.accent,
        "R" => t.ma_slow,
        _ => t.dim,
    }
}

/// "12-09" from "2026-12-09".
fn short_date(d: &str) -> &str {
    d.get(5..).unwrap_or(d)
}

pub fn title(app: &App) -> Line<'static> {
    let (page, filter) =
        app.oil.as_ref().map_or((Page::Trades, None), |v| (v.congress.unwrap_or_default(), v.filter.clone()));
    Line::from(match filter {
        Some(f) => format!(" Congress · {} · {f} ", page.name().to_lowercase()),
        None => format!(" Congress · {} ", page.name().to_lowercase()),
    })
}

fn strip(f: &mut Frame, page: Page, t: &Theme, area: Rect) {
    let mut spans = Vec::new();
    for p in Page::ALL {
        let s = format!(" {} ", p.name());
        spans.push(if p == page {
            Span::styled(s, Style::new().fg(t.chip_fg).bg(t.chip_bg).bold())
        } else {
            Span::styled(s, Style::new().fg(t.dim))
        });
    }
    spans.push(Span::styled("  ←→", t.dim));
    f.render_widget(Line::from(spans), area);
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(view) = app.oil.as_ref() else { return };
    let page = view.congress.unwrap_or_default();
    let [strip_row, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
    strip(f, page, t, strip_row);
    let r = match app.congress_data.as_ref().map(|c| &c.state) {
        Some(Load::Ready(r)) => r,
        Some(Load::Failed(e)) => {
            let msg = vec![
                Line::styled("Couldn't load the trades.", Style::new().fg(t.down)),
                Line::styled(e.clone(), t.dim),
                Line::default(),
                Line::styled("Sontara asks again in 30 seconds.", t.dim),
            ];
            return f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), rest);
        }
        _ => {
            let spin = app.anim.spinner(Instant::now());
            return f.render_widget(Line::styled(format!("{spin}Asking Capitol Trades…"), t.dim), rest);
        }
    };
    let items = app.congress_items();
    let sel = view.sel.min(items.len().saturating_sub(1));
    let picked = items.get(sel).cloned().unwrap_or_default();
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(4), Constraint::Length(1)]).areas(rest);
    draw_head(f, r, view.filter.as_deref(), t, head);
    let side_w = if body.width >= 100 { SIDE } else { 0 };
    let [list, side] = Layout::horizontal([Constraint::Min(30), Constraint::Length(side_w)]).areas(body);
    match page {
        Page::Trades => draw_trades(f, r, &items, sel, t, list),
        Page::Tickers => draw_tickers(f, r, &items, sel, t, list),
        Page::People => draw_people(f, r, &items, sel, t, list),
    }
    if side_w > 0 {
        match page {
            Page::Trades => card_trade(f, r, &picked, t, side),
            Page::Tickers => card_ticker(f, r, &picked, t, side),
            Page::People => card_person(f, r, &picked, t, side),
        }
    }
    draw_foot(f, app, r, t, foot);
}

fn draw_head(f: &mut Frame, r: &Report, filter: Option<&str>, t: &Theme, area: Rect) {
    let (buys, sells) = r.flow();
    let mut spans = vec![Span::styled(format!("{} filings", r.trades.len()), Style::new().fg(t.text))];
    let dot = || Span::styled(" · ", t.dim);
    spans.push(dot());
    spans.push(Span::styled(format!("bought {}", money(buys)), Style::new().fg(t.up)));
    spans.push(dot());
    spans.push(Span::styled(format!("sold {}", money(sells)), Style::new().fg(t.down)));
    spans.push(dot());
    spans.push(Span::styled(format!("{} filed late", r.late()), Style::new().fg(t.ma_slow)));
    if let Some((a, b)) = r.span() {
        spans.push(Span::styled(format!(" · filed {a} to {b}"), t.dim));
    }
    if let Some(f) = filter {
        spans.push(Span::styled(format!(" · only {f} (Esc clears)"), Style::new().fg(t.accent)));
    }
    f.render_widget(Line::from(spans), area);
}

/// The first row to show so the picked one stays on screen.
fn window(sel: usize, rows: usize, len: usize) -> usize {
    sel.saturating_sub(rows / 2).min(len.saturating_sub(rows))
}

fn find<'a>(r: &'a Report, id: &str) -> Option<&'a Trade> {
    r.trades.iter().find(|t| t.id == id)
}

fn draw_trades(f: &mut Frame, r: &Report, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let rows = area.height as usize;
    let first = window(sel, rows, items.len());
    let name_w = 20usize;
    let asset_w = (area.width as usize).saturating_sub(7 + name_w + 9 + 4 + 7 + 12 + 6).clamp(8, 28);
    let mut lines = Vec::new();
    for (i, id) in items.iter().enumerate().skip(first).take(rows) {
        let Some(x) = find(r, id) else { continue };
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let who = format!("{}·{}", x.party, if x.chamber == "Senate" { "S" } else { "H" });
        lines.push(Line::from(vec![
            Span::styled(format!("{:<6}", short_date(&x.filed)), base.fg(t.dim)),
            Span::styled(format!("{:<name_w$}", clip(&x.name, name_w - 1)), base.fg(if on { t.title } else { t.text })),
            Span::styled(format!("{who:<4}"), base.fg(party_color(t, &x.party))),
            Span::styled(format!("{:<5}", x.kind.word().to_uppercase()), base.fg(kind_color(t, x.kind)).bold()),
            Span::styled(format!("{:<7}", x.ticker.as_deref().unwrap_or("–")), base.fg(t.title)),
            Span::styled(format!("{:<asset_w$}", clip(&x.asset, asset_w - 1)), base.fg(t.dim)),
            Span::styled(format!("{:>12}", x.range()), base.fg(t.text)),
            Span::styled(
                format!("{:>5}d", x.gap.map_or("–".to_string(), |g| g.to_string())),
                base.fg(if x.late() { t.ma_slow } else { t.dim }),
            ),
        ]));
    }
    if lines.is_empty() {
        lines.push(Line::styled("No trades match.", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// Buys in green and sells in red, side by side, as wide as `w` cells.
fn split_bar(buys: usize, sells: usize, w: usize, t: &Theme) -> Vec<Span<'static>> {
    let total = (buys + sells).max(1);
    let b = (buys * w + total / 2) / total;
    vec![
        Span::styled("█".repeat(b), Style::new().fg(t.up)),
        Span::styled("█".repeat(w - b.min(w)), Style::new().fg(t.down)),
    ]
}

fn signed_money(v: f64) -> String {
    format!("{}{}", if v < 0.0 { "−" } else { "+" }, money(v.abs()))
}

fn draw_tickers(f: &mut Frame, r: &Report, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let rows = area.height as usize;
    let first = window(sel, rows, items.len());
    let all = r.tickers();
    let asset_w = (area.width as usize).saturating_sub(4 + 7 + 14 + 9 + 11 + 6).clamp(8, 26);
    let mut lines = Vec::new();
    for (i, sym) in items.iter().enumerate().skip(first).take(rows) {
        let Some(x) = all.iter().find(|x| &x.ticker == sym) else { continue };
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let mut spans = vec![
            Span::styled(format!("{:>3} ", i + 1), base.fg(t.dim)),
            Span::styled(format!("{:<7}", x.ticker), base.fg(if on { t.title } else { t.text }).bold()),
            Span::styled(format!("{:<asset_w$}", clip(&x.asset, asset_w - 1)), base.fg(t.dim)),
        ];
        spans.extend(
            split_bar(x.buys, x.sells, 10, t)
                .into_iter()
                .map(|s| Span::styled(s.content, s.style.bg(if on { t.raised } else { t.bg }))),
        );
        spans.push(Span::styled(format!(" {:>2}/{:<2}", x.buys, x.sells), base.fg(t.text)));
        spans.push(Span::styled(
            format!("{:>9}", signed_money(x.net)),
            base.fg(if x.net < 0.0 { t.down } else { t.up }),
        ));
        spans.push(Span::styled(format!(" {:>2} people", x.people), base.fg(t.dim)));
        lines.push(Line::from(spans));
    }
    if lines.is_empty() {
        lines.push(Line::styled("No stocks to rank yet.", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_people(f: &mut Frame, r: &Report, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let rows = area.height as usize;
    let first = window(sel, rows, items.len());
    let all = r.people();
    let max = all.first().map_or(1.0, |p| p.volume).max(1.0);
    let mut lines = Vec::new();
    for (i, name) in items.iter().enumerate().skip(first).take(rows) {
        let Some(x) = all.iter().find(|x| &x.name == name) else { continue };
        let on = i == sel;
        let base = if on { Style::new().bg(t.raised) } else { Style::new() };
        let bar_w = 12usize;
        let n = ((x.volume / max) * bar_w as f64).round() as usize;
        lines.push(Line::from(vec![
            Span::styled(format!("{:>3} ", i + 1), base.fg(t.dim)),
            Span::styled(format!("{:<22}", clip(&x.name, 21)), base.fg(if on { t.title } else { t.text })),
            Span::styled(format!("{}·{:<3}", x.party, x.state), base.fg(party_color(t, &x.party))),
            Span::styled(format!("{:<8}", x.chamber), base.fg(t.dim)),
            Span::styled(format!("{}{}", "█".repeat(n), "·".repeat(bar_w - n.min(bar_w))), base.fg(t.accent)),
            Span::styled(format!(" {:>7}", money(x.volume)), base.fg(t.text).bold()),
            Span::styled(format!("  {:>2} buys {:>2} sells", x.buys, x.sells), base.fg(t.dim)),
            Span::styled(if x.late > 0 { format!("  {} late", x.late) } else { String::new() }, base.fg(t.ma_slow)),
        ]));
    }
    if lines.is_empty() {
        lines.push(Line::styled("No members yet.", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn recent(
    r: &Report,
    who: impl Fn(&Trade) -> bool,
    n: usize,
    t: &Theme,
    w: usize,
    show_name: bool,
) -> Vec<Line<'static>> {
    r.trades
        .iter()
        .filter(|x| who(x))
        .take(n)
        .map(|x| {
            let what = if show_name { clip(&x.name, 14) } else { x.ticker.clone().unwrap_or_else(|| "–".into()) };
            Line::from(vec![
                Span::styled(format!("{:<6}", short_date(&x.filed)), t.dim),
                Span::styled(format!("{:<5}", x.kind.word().to_uppercase()), Style::new().fg(kind_color(t, x.kind))),
                Span::styled(format!("{:<w$}", clip(&what, w), w = w.min(15)), Style::new().fg(t.text)),
                Span::styled(format!(" {}", x.range()), t.dim),
            ])
        })
        .collect()
}

fn card_trade(f: &mut Frame, r: &Report, id: &str, t: &Theme, area: Rect) {
    let Some(x) = find(r, id) else { return };
    let w = area.width.saturating_sub(2) as usize;
    let mut lines = vec![
        Line::styled(x.name.clone(), Style::new().fg(t.title).bold()),
        Line::styled(
            format!(
                "{} · {} · {}",
                if x.party == "D" {
                    "Democrat"
                } else if x.party == "R" {
                    "Republican"
                } else {
                    "Independent"
                },
                x.chamber,
                x.state
            ),
            Style::new().fg(party_color(t, &x.party)),
        ),
        Line::default(),
        Line::from(vec![
            Span::styled(format!("{} ", x.kind.word().to_uppercase()), Style::new().fg(kind_color(t, x.kind)).bold()),
            Span::styled(x.ticker.clone().unwrap_or_else(|| "no ticker".into()), Style::new().fg(t.title).bold()),
        ]),
        Line::styled(x.asset.clone(), Style::new().fg(t.text)),
        Line::default(),
        Line::styled(format!("{} (a disclosed range; the true size is unknown)", x.range()), Style::new().fg(t.text)),
        Line::styled(format!("held by: {}", x.owner), t.dim),
        Line::styled(format!("traded {}   filed {}", x.traded, x.filed), t.dim),
    ];
    if let Some(g) = x.gap {
        lines.push(if x.late() {
            Line::styled(
                format!("filed {g} days after: past the {}-day limit", congress::LIMIT_DAYS),
                Style::new().fg(t.ma_slow),
            )
        } else {
            Line::styled(format!("filed {g} days after the trade"), t.dim)
        });
    }
    lines.push(Line::default());
    lines.push(Line::styled(format!("{} on the list", x.name), t.dim));
    lines.extend(recent(r, |y| y.name == x.name, 5, t, w, false));
    if let Some(sym) = &x.ticker {
        lines.push(Line::default());
        lines.push(Line::styled(format!("Others trading {sym}"), t.dim));
        lines.extend(recent(r, |y| y.ticker.as_ref() == Some(sym) && y.id != x.id, 4, t, w, true));
    }
    lines.push(Line::default());
    lines.push(Line::styled("Enter opens the chart", t.dim));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

fn card_ticker(f: &mut Frame, r: &Report, sym: &str, t: &Theme, area: Rect) {
    let Some(x) = r.tickers().into_iter().find(|x| x.ticker == sym) else { return };
    let w = area.width.saturating_sub(2) as usize;
    let mut lines = vec![
        Line::styled(format!("{} · {}", x.ticker, x.asset), Style::new().fg(t.title).bold()),
        Line::default(),
        Line::from(vec![
            Span::styled(format!("{} buys", x.buys), Style::new().fg(t.up)),
            Span::styled("  ", t.dim),
            Span::styled(format!("{} sells", x.sells), Style::new().fg(t.down)),
            Span::styled(format!("  by {} members", x.people), t.dim),
        ]),
        Line::styled(format!("about {} traded, net {}", money(x.volume), signed_money(x.net)), Style::new().fg(t.text)),
        Line::default(),
        Line::styled("Latest", t.dim),
    ];
    lines.extend(recent(r, |y| y.ticker.as_deref() == Some(sym), 9, t, w, true));
    lines.push(Line::default());
    lines.push(Line::styled("Enter lists only these trades", t.dim));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

fn card_person(f: &mut Frame, r: &Report, name: &str, t: &Theme, area: Rect) {
    let Some(x) = r.people().into_iter().find(|x| x.name == name) else { return };
    let w = area.width.saturating_sub(2) as usize;
    let mut lines = vec![
        Line::styled(x.name.clone(), Style::new().fg(t.title).bold()),
        Line::styled(format!("{} · {} · {}", x.party, x.chamber, x.state), Style::new().fg(party_color(t, &x.party))),
        Line::default(),
        Line::styled(
            format!("{} buys, {} sells, about {} traded", x.buys, x.sells, money(x.volume)),
            Style::new().fg(t.text),
        ),
    ];
    if x.late > 0 {
        lines.push(Line::styled(format!("{} filings came after the 45-day limit", x.late), Style::new().fg(t.ma_slow)));
    }
    lines.push(Line::default());
    lines.push(Line::styled("Latest", t.dim));
    lines.extend(recent(r, |y| y.name == name, 10, t, w, false));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

fn draw_foot(f: &mut Frame, app: &App, r: &Report, t: &Theme, area: Rect) {
    let mut spans = Vec::new();
    if app.focus == crate::app::Panel::Oil {
        spans.push(Span::styled("↑↓ pick  ←→ page  Enter open  Esc back  ", t.dim));
    }
    match r.problems.first() {
        Some(p) if r.source.is_empty() || r.source != "Capitol Trades" => {
            spans.push(Span::styled(
                clip(&format!("{p}; showing {}", r.source), area.width as usize),
                Style::new().fg(t.ma_slow),
            ));
        }
        _ => spans
            .push(Span::styled(format!("Data: {}", congress::CREDITS), Style::new().fg(super::mix(t.dim, t.bg, 0.2)))),
    }
    f.render_widget(Line::from(spans), area);
}
