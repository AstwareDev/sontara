//! Drawing the order book panel (a child of `ui`, so it shares its theme).
//!
//! Left: the ladder. Sellers' asks on top (cheapest nearest the middle),
//! the spread in the middle, buyers' bids below. A thin bar after each
//! level shows how much is waiting there, so walls of orders stand out.
//! Right: time and sales, the newest trade on top, green when a buyer paid
//! the ask and red when a seller hit the bid. Bottom: who has been more
//! aggressive over the last few hundred trades.
//!
//! US stocks on free data have no ladder, only the best bid and ask on IEX,
//! and the panel says so instead of drawing a fake one.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};

use std::time::Instant;

use super::{Theme, mix};
use crate::anim;
use crate::app::{App, BookView, MAX_PRINTS, OrderFlow, format_money};
use crate::candles::short_number;
use crate::data::book::{Book, Level, Print, Side};
use crate::data::venues::{self, Ticker};
use crate::data::{Feed, FeedState, Source, crypto};
use crate::graphics;

pub fn title(app: &App) -> Line<'static> {
    let crypto = crypto::is_crypto(&app.ticker);
    if crypto {
        match app.book_view {
            BookView::Compare => return Line::from(format!(" Exchanges · {} · [ ] switch ", app.ticker)),
            BookView::All => {
                let live = app.venue_feeds.values().filter(|s| matches!(s, FeedState::Live(_))).count();
                return Line::from(format!(
                    " Order book · {} · all exchanges · {live}/{} live · [ ] switch ",
                    app.ticker,
                    venues::ALL.len()
                ));
            }
            BookView::One(s) => {
                let quote = venues::venue(s).map_or("", |v| v.quote());
                return Line::from(format!(" Order book · {}/{quote} · {} · [ ] switch ", app.ticker, s.name()));
            }
            BookView::Auto => {}
        }
    }
    let source = app.order_flow().and_then(|f| f.book_source.or(f.print_source));
    let what = if crypto { "Order book" } else { "Quotes & trades" };
    match source {
        Some(Source::Alpaca) => Line::from(format!(" {what} · {} · Alpaca IEX ", app.ticker)),
        Some(s) => Line::from(format!(" {what} · {} · {} ", app.ticker, s.name())),
        None => Line::from(format!(" {what} · {} ", app.ticker)),
    }
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    if area.height < 3 || area.width < 20 {
        return;
    }
    if app.book_view == BookView::Compare && crypto::is_crypto(&app.ticker) {
        return draw_compare(f, app, t, area);
    }
    let flow = app.order_flow();
    let share = flow.and_then(OrderFlow::buy_share);
    let pressure_h = u16::from(share.is_some() && area.height >= 8);
    let [body, pressure] = Layout::vertical([Constraint::Min(2), Constraint::Length(pressure_h)]).areas(area);

    // Nothing yet: one message across the panel.
    if flow.is_none_or(|f| f.book.is_none() && f.prints.is_empty()) {
        let msg = waiting_text(app, true);
        return f.render_widget(Paragraph::new(msg.styled(t)).wrap(Wrap { trim: true }), body);
    }

    // Side by side when there is room, else the ladder over the tape. The
    // tape takes what its columns need; the ladder and its bars get the rest.
    let tape_w = flow.map_or(30, |fl| tape_width(fl, app.book_view == BookView::All));
    let (ladder, tape) = if body.width >= tape_w + 24 {
        let [l, gap, r] =
            Layout::horizontal([Constraint::Min(24), Constraint::Length(2), Constraint::Length(tape_w)]).areas(body);
        for y in gap.y..gap.bottom() {
            f.buffer_mut()[(gap.x, y)].set_symbol("│").set_fg(t.border);
        }
        (l, r)
    } else {
        let [l, r] = Layout::vertical([Constraint::Percentage(55), Constraint::Min(3)]).areas(body);
        (l, r)
    };

    match flow.and_then(|f| f.book.as_ref()) {
        Some(b) if b.full_depth => {
            let ladder = draw_depth(f, app, b, t, ladder);
            draw_ladder(f, app, b, t, ladder);
        }
        Some(b) => draw_top(f, b, flow.and_then(|f| f.book_at), t, ladder),
        None => {
            let msg = waiting_text(app, true);
            f.render_widget(Paragraph::new(msg.styled(t)).wrap(Wrap { trim: true }), ladder);
        }
    }
    match flow.filter(|f| !f.prints.is_empty()) {
        Some(fl) => draw_tape(f, app, fl, t, tape),
        None => {
            let msg = waiting_text(app, false);
            f.render_widget(Paragraph::new(msg.styled(t)).wrap(Wrap { trim: true }), tape);
        }
    }
    if let (Some(share), 1) = (share, pressure_h) {
        let n = flow.map_or(0, |f| f.prints.len());
        f.render_widget(pressure_line(share, n, pressure.width, t), pressure);
    }
}

/// The coin's price on every exchange, side by side: last trade, how far
/// it is from the middle of the pack, best bid and ask, spread, 24-hour
/// change and volume. The cheapest place to buy (lowest ask) and the best
/// place to sell (highest bid) are marked in the accent colour.
fn draw_compare(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let coin = app.ticker.trim_end_matches("-USD");
    let ok: Vec<(Source, &Ticker)> = venues::ALL
        .into_iter()
        .filter_map(|s| match app.tickers.get(&s) {
            Some((_, Ok(tk))) if app.tickers_for == coin => Some((s, tk)),
            _ => None,
        })
        .collect();
    if app.tickers_for != coin || app.tickers.is_empty() {
        let msg = format!("Asking {} exchanges for {coin}'s price…", venues::ALL.len());
        return f.render_widget(Paragraph::new(Line::styled(msg, t.dim)), area);
    }
    let mut lasts: Vec<f64> = ok.iter().map(|(_, tk)| tk.last).collect();
    lasts.sort_by(f64::total_cmp);
    let median = lasts.get(lasts.len() / 2).copied();
    let best_ask = ok.iter().filter_map(|(s, tk)| tk.ask.map(|a| (*s, a))).min_by(|a, b| a.1.total_cmp(&b.1));
    let best_bid = ok.iter().filter_map(|(s, tk)| tk.bid.map(|b| (*s, b))).max_by(|a, b| a.1.total_cmp(&b.1));

    let wide = area.width as usize >= 53 + 3 * 9;
    let pw = ok
        .iter()
        .flat_map(|(_, tk)| [Some(tk.last), tk.bid, tk.ask])
        .flatten()
        .map(|p| book_price(p).len())
        .max()
        .unwrap_or(8)
        .max(5);
    let mut head =
        format!("{:<11}{:<5} {:>pw$} {:>7}  {:>pw$} {:>pw$}", "Exchange", "Pair", "Last", "vs mid", "Bid", "Ask");
    if wide {
        head.push_str(&format!(" {:>7} {:>7} {:>8}", "Spread", "24h", "Volume"));
    }
    let mut lines = vec![Line::styled(head, t.dim)];
    for s in venues::ALL {
        let quote = venues::venue(s).map_or("", |v| v.quote());
        let name = Span::styled(format!("{:<11}", s.name()), Style::new().fg(t.text));
        let pair = Span::styled(format!("{quote:<5} "), t.dim);
        let tk = match app.tickers.get(&s) {
            Some((_, Ok(tk))) => tk,
            Some((_, Err(e))) => {
                lines.push(Line::from(vec![name, pair, Span::styled(e.clone(), t.dim)]));
                continue;
            }
            None => {
                lines.push(Line::from(vec![name, pair, Span::styled("asking…", t.dim)]));
                continue;
            }
        };
        let diff = median.filter(|m| *m > 0.0).map(|m| (tk.last - m) / m * 100.0);
        let diff_style = match diff {
            Some(d) if d > 0.005 => Style::new().fg(t.up),
            Some(d) if d < -0.005 => Style::new().fg(t.down),
            _ => Style::new().fg(t.dim),
        };
        let opt = |p: Option<f64>| p.map_or("—".to_string(), book_price);
        let mark = |best: Option<(Source, f64)>, base: ratatui::style::Color| {
            if best.is_some_and(|(b, _)| b == s) {
                Style::new().fg(t.accent).add_modifier(Modifier::BOLD)
            } else {
                Style::new().fg(base)
            }
        };
        let mut spans = vec![
            name,
            pair,
            Span::styled(format!("{:>pw$}", book_price(tk.last)), Style::new().fg(t.text).bold()),
            Span::styled(
                format!(
                    " {:>7}",
                    diff.map_or("—".into(), |d| if d.abs() < 0.005 { "0.00%".into() } else { format!("{d:+.2}%") })
                ),
                diff_style,
            ),
            Span::raw("  "),
            Span::styled(format!("{:>pw$}", opt(tk.bid)), mark(best_bid, t.up)),
            Span::raw(" "),
            Span::styled(format!("{:>pw$}", opt(tk.ask)), mark(best_ask, t.down)),
        ];
        if wide {
            let spread = match (tk.bid, tk.ask) {
                (Some(b), Some(a)) if a > 0.0 => format!("{:.3}%", (a - b) / ((a + b) / 2.0) * 100.0),
                _ => "—".into(),
            };
            let (chg, chg_style) = match tk.change_pct {
                Some(c) => (format!("{c:+.2}%"), Style::new().fg(if c >= 0.0 { t.up } else { t.down })),
                None => ("—".into(), Style::new().fg(t.dim)),
            };
            spans.push(Span::styled(format!(" {spread:>7}"), t.dim));
            spans.push(Span::styled(format!(" {chg:>7}"), chg_style));
            spans.push(Span::styled(format!(" {:>8}", tk.volume.map_or("—".into(), short_number)), t.dim));
        }
        lines.push(Line::from(spans));
    }
    if let (Some((bs, bid)), Some((as_, ask))) = (best_bid, best_ask) {
        let gap = (bid - ask) / ask * 100.0;
        let what = if gap > 0.0 { format!(" · gap {gap:.3}%") } else { String::new() };
        lines.push(Line::from(vec![
            Span::styled("Cheapest ask ", t.dim),
            Span::styled(format!("{} {}", as_.name(), book_price(ask)), Style::new().fg(t.accent)),
            Span::styled(" · highest bid ", t.dim),
            Span::styled(format!("{} {}", bs.name(), book_price(bid)), Style::new().fg(t.accent)),
            Span::styled(what, t.dim),
        ]));
    }
    lines.push(Line::styled("USDT counted as 1 USD · Kraken's 24h is since midnight UTC · every 5s", t.dim));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), area);
}

/// What to say while there is no book (or no trades), depending on the
/// feed that would send them.
enum Waiting {
    Dim(String),
    Bad(String),
}

impl Waiting {
    fn styled(self, t: &Theme) -> Vec<Line<'static>> {
        match self {
            Waiting::Dim(s) => vec![Line::styled(s, t.dim)],
            Waiting::Bad(s) => vec![Line::styled(s, Style::new().fg(t.down))],
        }
    }
}

fn waiting_text(app: &App, book: bool) -> Waiting {
    if crypto::is_crypto(&app.ticker) && app.book_view == BookView::All {
        let down: Vec<String> = app
            .venue_feeds
            .iter()
            .filter(|(_, st)| matches!(st, FeedState::Down(_)))
            .map(|(s, _)| s.name().to_string())
            .collect();
        return if down.len() == venues::ALL.len() {
            Waiting::Bad("No exchange could be reached. Check the internet connection.".into())
        } else if book {
            Waiting::Dim(format!("Connecting to {} exchanges…", venues::ALL.len()))
        } else {
            Waiting::Dim("Waiting for trades…".into())
        };
    }
    if crypto::is_crypto(&app.ticker) {
        return match &app.book_feed {
            Some(FeedState::Down(msg)) => Waiting::Bad(msg.clone()),
            Some(FeedState::Connecting(s)) => Waiting::Dim(format!("Connecting to {}…", s.name())),
            _ if book => Waiting::Dim("Waiting for the order book…".into()),
            _ => Waiting::Dim("Waiting for trades…".into()),
        };
    }
    match app.feeds.get(&Feed::Stocks) {
        Some(FeedState::Live(Source::Alpaca)) if book => Waiting::Dim(
            "Waiting for a quote from IEX. Outside US market hours there may be none until the open.".into(),
        ),
        Some(FeedState::Live(Source::Alpaca | Source::Finnhub)) if !book => {
            Waiting::Dim("No trades yet. Stocks trade 9:30 to 16:00 New York time.".into())
        }
        Some(FeedState::Live(Source::Finnhub)) => Waiting::Dim(
            "Finnhub sends trades, not bids and asks. Free Alpaca keys add the best bid and ask (type keys).".into(),
        ),
        Some(FeedState::Live(Source::Yahoo)) | None if book => Waiting::Dim(
            "Bids, asks and live trades for stocks need a free Alpaca key (or Finnhub for trades). Type keys to add one."
                .into(),
        ),
        Some(FeedState::Live(_)) | None => Waiting::Dim(String::new()),
        Some(FeedState::Connecting(s)) => Waiting::Dim(format!("Connecting to {}…", s.name())),
        Some(FeedState::Down(msg)) => Waiting::Bad(msg.clone()),
    }
}

/// Market depth as a picture under the ladder, when the terminal shows
/// pictures and the panel is tall enough: total size waiting at each price,
/// bids in green rising to the left, asks in red rising to the right.
/// Returns the space left for the ladder.
fn draw_depth(f: &mut Frame, app: &App, b: &Book, t: &Theme, area: Rect) -> Rect {
    if area.height < 18 || b.bids.is_empty() || b.asks.is_empty() {
        return area;
    }
    let h = (area.height / 4).clamp(4, 8);
    let [ladder, _, chart] =
        Layout::vertical([Constraint::Min(10), Constraint::Length(1), Constraint::Length(h)]).areas(area);
    let Some(mut cv) = app.gfx.canvas(chart) else { return area };
    let side = |levels: &[Level]| levels.iter().map(|l| (l.price, l.size)).collect::<Vec<_>>();
    graphics::depth_chart(&mut cv, &side(&b.bids), &side(&b.asks), t.up, t.down);
    app.gfx.show(graphics::Slot::OrderBook, chart, cv, f.buffer_mut());
    ladder
}

/// The full ladder: asks above, spread, bids below.
fn draw_ladder(f: &mut Frame, app: &App, b: &Book, t: &Theme, area: Rect) {
    let now = Instant::now();
    // A size that just changed flashes: green when orders were added,
    // red when they were pulled or filled.
    let changed = app.order_flow().map(|fl| &fl.changed).filter(|_| app.anim.on);
    let size_style = |l: &Level| {
        let base = Style::new().fg(t.text);
        match changed.and_then(|c| c.get(&l.price.to_bits())) {
            Some((at, grew)) => {
                let s = anim::fade(now.saturating_duration_since(*at), anim::FLASH);
                if s <= 0.0 {
                    return base;
                }
                let glow = if *grew { t.flash_up } else { t.flash_down };
                base.bg(mix(t.bg, glow, s * 0.85))
            }
            None => base,
        }
    };
    let per_side = (area.height.saturating_sub(2) / 2) as usize;
    if per_side == 0 {
        return;
    }
    let asks: Vec<&Level> = b.asks.iter().take(per_side).collect();
    let bids: Vec<&Level> = b.bids.iter().take(per_side).collect();
    let shown = || asks.iter().chain(bids.iter());
    let dp = size_decimals(shown().map(|l| &l.size));
    let pw = shown().map(|l| book_price(l.price).len()).max().unwrap_or(6).max(5);
    let sw = shown().map(|l| size(l.size, dp).len()).max().unwrap_or(4).max(4);
    let max = shown().map(|l| l.size).fold(0.0, f64::max);
    // The combined book says which exchanges each level comes from.
    let merged = app.order_flow().and_then(|fl| fl.merged.as_ref()).filter(|_| app.book_view == BookView::All);
    let tag_w = if merged.is_some() { 8 } else { 0 };
    let bar_w = (area.width as usize).saturating_sub(pw + sw + 3 + tag_w);
    let tag = |bits: Option<&u16>| -> String {
        let names: Vec<&str> = bits.map(|b| venues::from_bits(*b).map(venues::short).collect()).unwrap_or_default();
        match names.as_slice() {
            [] => String::new(),
            [one] => one.to_string(),
            [first, rest @ ..] => format!("{first}+{}", rest.len()),
        }
    };

    let row = |l: &Level, i: usize, bid: bool, color, bar_color| {
        let best = i == 0;
        let mut style = Style::new().fg(color);
        if best {
            style = style.add_modifier(Modifier::BOLD);
        }
        let frac = if max > 0.0 { l.size / max } else { 0.0 };
        let mut spans = vec![
            Span::styled(format!("{:>pw$}", book_price(l.price)), style),
            Span::raw(" "),
            Span::styled(format!("{:>sw$}", size(l.size, dp)), size_style(l)),
            Span::raw("  "),
        ];
        if let Some(m) = merged {
            let from = if bid { m.bid_from.get(i) } else { m.ask_from.get(i) };
            spans.push(Span::styled(format!("{:<7} ", tag(from)), t.dim));
        }
        spans.push(Span::styled(bar(frac, bar_w), Style::new().fg(bar_color)));
        Line::from(spans)
    };

    let head = if merged.is_some() {
        format!("{:>pw$} {:>sw$}  Exchange", "Price", "Size")
    } else {
        format!("{:>pw$} {:>sw$}", "Price", "Size")
    };
    let mut lines = vec![Line::styled(head, t.dim)];
    // Leave blank rows above the asks when the book is thin, so the
    // spread stays in the middle.
    lines.extend((asks.len()..per_side).map(|_| Line::raw("")));
    for (i, l) in asks.iter().enumerate().rev() {
        lines.push(row(l, i, false, t.down, t.vol_down));
    }
    lines.push(spread_line(b, t));
    for (i, l) in bids.iter().enumerate() {
        lines.push(row(l, i, true, t.up, t.vol_up));
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn spread_line(b: &Book, t: &Theme) -> Line<'static> {
    match (b.best_bid(), b.best_ask()) {
        // Several exchanges merged can overlap: one sells below where
        // another buys. Say so plainly instead of showing a negative spread.
        (Some(bid), Some(ask)) if bid > ask => {
            let dp = price_decimals(ask);
            Line::from(vec![
                Span::styled("── exchanges overlap by ", t.dim),
                Span::styled(format!("{:.dp$}", bid - ask), Style::new().fg(t.accent)),
                Span::styled(format!(" · {:.3}% ──", (bid - ask) / ask * 100.0), t.dim),
            ])
        }
        (Some(bid), Some(ask)) => {
            let spread = ask - bid;
            let mid = (ask + bid) / 2.0;
            let dp = price_decimals(mid);
            Line::from(vec![
                Span::styled("── spread ", t.dim),
                Span::styled(format!("{spread:.dp$}"), Style::new().fg(t.accent)),
                Span::styled(format!(" · {:.3}% ──", spread / mid * 100.0), t.dim),
            ])
        }
        _ => Line::styled("── one side of the book is empty ──", t.dim),
    }
}

/// Stocks on free data: the best bid and ask on IEX, with their sizes.
fn draw_top(f: &mut Frame, b: &Book, at: Option<std::time::Instant>, t: &Theme, area: Rect) {
    let half = (area.width as usize / 2).saturating_sub(1).max(10);
    let dp = size_decimals(b.bids.iter().chain(&b.asks).map(|l| &l.size));
    let side = |l: Option<&Level>| match l {
        Some(l) => format!("{} × {}", book_price(l.price), size(l.size, dp)),
        None => "none".into(),
    };
    let (bs, asz) = (b.bids.first().map_or(0.0, |l| l.size), b.asks.first().map_or(0.0, |l| l.size));
    let max = bs.max(asz);
    let frac = |s: f64| if max > 0.0 { s / max } else { 0.0 };
    let mut lines = vec![
        Line::from(vec![Span::styled(format!("{:<half$}", "Bid"), t.dim), Span::styled("Ask", t.dim)]),
        Line::from(vec![
            Span::styled(format!("{:<half$}", side(b.bids.first())), Style::new().fg(t.up).bold()),
            Span::styled(side(b.asks.first()), Style::new().fg(t.down).bold()),
        ]),
        Line::from(vec![
            Span::styled(format!("{:<half$}", bar(frac(bs), half.saturating_sub(2))), t.vol_up),
            Span::styled(bar(frac(asz), half.saturating_sub(2)), t.vol_down),
        ]),
        spread_line(b, t),
    ];
    if let Some(at) = at {
        let secs = at.elapsed().as_secs();
        let age = if secs < 2 { "quote just now".to_string() } else { format!("quote {secs}s ago") };
        lines.push(Line::styled(age, t.dim));
    }
    lines.push(Line::styled(
        "IEX's best bid and ask only: free stock data has no deeper book. Crypto shows the full ladder.",
        t.dim,
    ));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

/// Time and sales, newest first. Trades several times the usual size are
/// marked ◆ so block trades jump out.
fn draw_tape(f: &mut Frame, app: &App, flow: &OrderFlow, t: &Theme, area: Rect) {
    // The trades that just landed glow for a moment, then settle.
    let now = Instant::now();
    let fresh = flow.fresh.filter(|_| app.anim.on).and_then(|(at, n)| {
        let s = anim::fade(now.saturating_duration_since(at), anim::FLASH);
        (s > 0.0).then_some((n, s))
    });
    let rows = area.height.saturating_sub(1) as usize;
    let shown: Vec<&Print> = flow.prints.iter().take(rows).collect();
    let mixed = app.book_view == BookView::All;
    let avg = flow.prints.iter().map(|p| p.size).sum::<f64>() / flow.prints.len().max(1) as f64;
    let dp = size_decimals(shown.iter().map(|p| &p.size));
    let pw = shown.iter().map(|p| book_price(p.price).len()).max().unwrap_or(6).max(5);
    let sw = shown.iter().map(|p| size(p.size, dp).len()).max().unwrap_or(4).max(4);
    let mut lines = vec![Line::styled(format!("{:<8}  {:>pw$} {:>sw$}", "Time", "Price", "Size"), t.dim)];
    for (i, p) in shown.into_iter().enumerate() {
        let (arrow, color) = match p.side {
            Side::Buy => ("▲", t.up),
            Side::Sell => ("▼", t.down),
            Side::Unknown => (" ", t.text),
        };
        let big = flow.prints.len() >= 20 && p.size >= avg * 4.0;
        let when = chrono::DateTime::from_timestamp_millis(p.time_ms)
            .map(|d| d.with_timezone(&chrono::Local).format("%H:%M:%S").to_string())
            .unwrap_or_default();
        let mut size_style = Style::new().fg(t.text);
        if big {
            size_style = size_style.fg(t.accent).add_modifier(Modifier::BOLD);
        }
        let glow = fresh.filter(|(n, _)| i < *n).map(|(_, s)| {
            let tint = match p.side {
                Side::Buy => t.flash_up,
                Side::Sell => t.flash_down,
                Side::Unknown => t.grid,
            };
            mix(t.bg, tint, s * 0.7)
        });
        let line = Line::from(vec![
            Span::styled(format!("{when:<8}  "), t.dim),
            Span::styled(format!("{:>pw$}", book_price(p.price)), Style::new().fg(color)),
            Span::styled(format!(" {:>sw$}", size(p.size, dp)), size_style),
            Span::styled(format!(" {arrow}"), Style::new().fg(color)),
            Span::styled(if big { " ◆" } else { "  " }, Style::new().fg(t.accent)),
            Span::styled(if mixed { p.venue.map_or("", venues::short) } else { "" }, t.dim),
        ]);
        lines.push(match glow {
            Some(bg) => line.patch_style(Style::new().bg(bg)),
            None => line,
        });
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// Columns of the tape: time, price, size, arrow and the ◆ mark.
fn tape_width(flow: &OrderFlow, mixed: bool) -> u16 {
    let recent = || flow.prints.iter().take(60);
    let dp = size_decimals(recent().map(|p| &p.size));
    let pw = recent().map(|p| book_price(p.price).len()).max().unwrap_or(6).max(5);
    let sw = recent().map(|p| size(p.size, dp).len()).max().unwrap_or(4).max(4);
    (8 + 2 + pw + 1 + sw + 4 + if mixed { 4 } else { 0 }) as u16
}

/// "Buyers 62% ━━━━━━━━╸──── 38% Sellers · last 300 trades"
fn pressure_line(share: f64, trades: usize, width: u16, t: &Theme) -> Line<'static> {
    let buy = (share * 100.0).round() as u32;
    let label_l = format!("Buyers {buy}% ");
    let label_r = format!(" {}% Sellers", 100 - buy);
    let note = format!(" · last {} trades", trades.min(MAX_PRINTS));
    let fixed = label_l.chars().count() + label_r.chars().count() + note.chars().count();
    let w = (width as usize).saturating_sub(fixed).clamp(4, 40);
    let halves = (share * w as f64 * 2.0).round() as usize;
    let left: String = "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" };
    let right_w = w.saturating_sub(left.chars().count());
    Line::from(vec![
        Span::styled(label_l, Style::new().fg(t.up)),
        Span::styled(left, Style::new().fg(t.up)),
        Span::styled("─".repeat(right_w), Style::new().fg(t.down)),
        Span::styled(label_r, Style::new().fg(t.down)),
        Span::styled(note, t.dim),
    ])
}

/// A thin horizontal bar, half a cell at a time: "━━━╸".
fn bar(frac: f64, width: usize) -> String {
    let halves = (frac.clamp(0.0, 1.0) * width as f64 * 2.0).round() as usize;
    let halves = if frac > 0.0 { halves.max(1) } else { 0 };
    "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" }
}

/// Prices with enough decimals for the instrument: 96,420.10, 231.42,
/// 2.3415, 0.00001234.
pub fn book_price(p: f64) -> String {
    if p.abs() >= 1000.0 {
        format_money(p)
    } else {
        let dp = price_decimals(p);
        format!("{p:.dp$}")
    }
}

/// How many decimals a column of sizes needs, so the column lines up:
/// none for whole shares, more for small coin amounts.
fn size_decimals<'a>(sizes: impl Iterator<Item = &'a f64>) -> usize {
    let mut dp = 0;
    for &s in sizes {
        if s >= 1000.0 || s.fract() == 0.0 {
            continue;
        }
        dp = dp.max(if s >= 1.0 {
            3
        } else if s >= 0.001 {
            4
        } else {
            6
        });
    }
    dp
}

/// A size with the column's decimals; very large ones shortened (2.5M).
fn size(s: f64, dp: usize) -> String {
    if s >= 100_000.0 { short_number(s) } else { format!("{s:.dp$}") }
}

/// Decimals that suit a price: 2 for most, more for coins under $10.
fn price_decimals(p: f64) -> usize {
    let a = p.abs();
    if a >= 10.0 {
        2
    } else if a >= 1.0 {
        4
    } else if a > 0.0 {
        ((-a.log10()).floor() as usize + 4).min(10)
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_and_sizes_read_well() {
        assert_eq!(book_price(96420.1), "96,420.10");
        assert_eq!(book_price(231.42), "231.42");
        assert_eq!(book_price(2.34151), "2.3415");
        assert_eq!(book_price(0.0000123456), "0.00001235");
        assert_eq!(size_decimals([300.0, 100.0].iter()), 0);
        assert_eq!(size_decimals([1.25, 3.0].iter()), 3);
        assert_eq!(size_decimals([1.25, 0.0123].iter()), 4);
        assert_eq!(size(1.0, 4), "1.0000");
        assert_eq!(size(2_500_000.0, 0), "2.5M");
    }

    #[test]
    fn bars_use_half_cells() {
        assert_eq!(bar(1.0, 4), "━━━━");
        assert_eq!(bar(0.5, 3), "━╸");
        assert_eq!(bar(0.01, 10), "╸", "any size shows at least a sliver");
        assert_eq!(bar(0.0, 10), "");
    }
}
