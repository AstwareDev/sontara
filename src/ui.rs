//! Drawing. The default "Trader" layout needs about 160 columns; smaller
//! windows fall back to two columns, then to one panel at a time with tabs.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};
use std::time::Instant;

use crate::app::{App, Badge, ChartState, Load, Panel, format_money, signed_money};
use crate::candles::{self, ChartStyle};
use crate::command::{self, Range};
use crate::data::history::{self, Candle};
use crate::data::{Feed, FeedState};
use crate::keys_form::{FieldStatus, KeysForm};
use crate::portfolio;
use crate::secrets::{self, KeyName, Origin};
use crate::studies::{self, Study, Tone};

#[path = "supply_view.rs"]
mod supply_view;

#[path = "book_view.rs"]
mod book_view;

#[path = "company_view.rs"]
mod company_view;

/// Colours for one theme. Everything reads its colours from here.
struct Theme {
    text: Color,
    dim: Color,
    title: Color,
    border: Color,
    focus: Color,
    up: Color,
    down: Color,
    accent: Color,
    /// Darvas boxes, moving averages and Bollinger bands on the chart.
    boxes: Color,
    ma_fast: Color,
    ma_slow: Color,
    band: Color,
    /// Faint chart grid lines and the inside of Darvas boxes.
    grid: Color,
    box_fill: Color,
    vol_up: Color,
    vol_down: Color,
    /// The window background (what the terminal is set to).
    bg: Color,
    /// Titles of panels that don't have focus.
    subtitle: Color,
    /// Key hints in the footer: the key's chip.
    chip_fg: Color,
    chip_bg: Color,
    /// Behind a price for a moment after it ticks up or down.
    flash_up: Color,
    flash_down: Color,
}

fn theme(name: &str) -> Theme {
    match name {
        "light" => Theme {
            text: Color::Black,
            dim: Color::DarkGray,
            title: Color::Blue,
            border: Color::Gray,
            focus: Color::Red,
            up: Color::Green,
            down: Color::Red,
            accent: Color::Rgb(196, 98, 0),
            boxes: Color::Rgb(196, 98, 0),
            ma_fast: Color::Rgb(30, 90, 200),
            ma_slow: Color::Rgb(140, 50, 170),
            band: Color::Rgb(150, 150, 170),
            grid: Color::Rgb(225, 225, 225),
            box_fill: Color::Rgb(255, 241, 220),
            vol_up: Color::Rgb(160, 210, 180),
            vol_down: Color::Rgb(230, 170, 170),
            bg: Color::Rgb(255, 255, 255),
            subtitle: Color::Rgb(70, 70, 70),
            chip_fg: Color::Rgb(120, 60, 0),
            chip_bg: Color::Rgb(246, 228, 196),
            flash_up: Color::Rgb(190, 238, 208),
            flash_down: Color::Rgb(250, 200, 200),
        },
        // Amber on charcoal: warm, easy on the eyes, and the colour people
        // expect from a market terminal.
        _ => Theme {
            text: Color::Rgb(218, 218, 212),
            dim: Color::Rgb(118, 118, 118),
            title: Color::Rgb(255, 170, 0),
            border: Color::Rgb(68, 68, 68),
            focus: Color::Rgb(255, 170, 0),
            up: Color::Rgb(38, 208, 124),
            down: Color::Rgb(255, 84, 84),
            accent: Color::Rgb(255, 170, 0),
            boxes: Color::Rgb(255, 170, 0),
            ma_fast: Color::Rgb(92, 166, 255),
            ma_slow: Color::Rgb(196, 128, 255),
            band: Color::Rgb(96, 96, 120),
            grid: Color::Rgb(44, 44, 44),
            box_fill: Color::Rgb(38, 30, 12),
            vol_up: Color::Rgb(34, 96, 66),
            vol_down: Color::Rgb(118, 46, 46),
            bg: Color::Rgb(20, 20, 20),
            subtitle: Color::Rgb(176, 172, 160),
            chip_fg: Color::Rgb(255, 190, 70),
            chip_bg: Color::Rgb(56, 42, 12),
            flash_up: Color::Rgb(18, 104, 62),
            flash_down: Color::Rgb(128, 34, 34),
        },
    }
}

/// A colour part way from `a` to `b` (0 is `a`, 1 is `b`). Named colours
/// can't be blended, so they switch half way.
fn mix(a: Color, b: Color, t: f32) -> Color {
    let t = t.clamp(0.0, 1.0);
    match (a, b) {
        (Color::Rgb(r1, g1, b1), Color::Rgb(r2, g2, b2)) => {
            let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
            Color::Rgb(m(r1, r2), m(g1, g2), m(b1, b2))
        }
        _ if t < 0.5 => a,
        _ => b,
    }
}

/// The style of a price that may have just ticked: a green or red glow
/// behind it that fades, and the text brightened while it glows.
fn price_style(app: &App, t: &Theme, symbol: &str, base: Style, now: Instant) -> Style {
    match app.anim.flash(symbol, now) {
        Some((up, s)) => {
            let glow = if up { t.flash_up } else { t.flash_down };
            let fg = if up { t.up } else { t.down };
            base.bg(mix(t.bg, glow, s)).fg(mix(base.fg.unwrap_or(t.text), mix(fg, Color::White, 0.35), s))
        }
        None => base,
    }
}

/// Gives the price in span `i` of a watchlist-style row its glow, on the
/// digits and a space either side only, so the glow reads as a chip.
fn glow_price(line: &mut Line<'static>, i: usize, app: &App, t: &Theme, symbol: &str, now: Instant) {
    let base = line.spans[i].style;
    let style = price_style(app, t, symbol, base, now);
    if style == base {
        return;
    }
    let text = line.spans[i].content.to_string();
    let digits = text.trim_start().to_string();
    let pad = text.len() - digits.len();
    // The space after the digits comes out of the next column's padding.
    let next_pads = line.spans.get(i + 1).is_some_and(|n| n.content.starts_with(' '));
    if pad == 0 || !next_pads {
        line.spans[i].style = style;
        return;
    }
    let next = line.spans[i + 1].content.to_string();
    line.spans[i + 1].content = next[1..].to_string().into();
    line.spans[i] = Span::styled(format!(" {digits} "), style);
    line.spans.insert(i, Span::styled(" ".repeat(pad - 1), base));
}

/// The terminal background each theme expects. Pictures sent as Sixel are
/// painted onto it, since Sixel has no soft transparency.
pub fn background(theme_name: &str) -> (u8, u8, u8) {
    if theme_name == "light" { (255, 255, 255) } else { (20, 20, 20) }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let t = theme(&app.config.theme);
    app.panel_rects.clear();
    let now = Instant::now();
    if let Some(p) = app.anim.splash(now) {
        return draw_splash(f, &t, p);
    }
    app.anim.note_focus(panel_name(app.focus));
    if app.company.is_some() && app.supply.is_none() {
        // The company view's bars grow in when it opens or changes ticker.
        if let Some(Load::Ready(_)) = app.ticker_financials() {
            app.anim.note_chart((app.ticker.clone(), "company", ""));
        }
    } else if let Some(ChartState::Ready(_)) = app.chart(app.range) {
        app.anim.note_chart((app.ticker.clone(), app.range.label(), app.chart_style().key()));
    }

    let [cmd, tape, body, status, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    // Popups drawn this frame. Panels underneath fall back to text, since
    // a picture would cover the popup.
    app.gfx.avoid.clear();
    if app.typing {
        app.gfx.avoid.extend(suggestions_rect(app, f.area(), cmd));
    }
    if app.show_help {
        app.gfx.avoid.push(centered(f.area(), 84, 32));
    }
    if app.keys_form.is_some() {
        app.gfx.avoid.push(centered(f.area(), 84, 22));
    }

    draw_command_bar(f, app, &t, cmd);
    draw_tape(f, app, &t, tape);
    draw_body(f, app, &t, body);
    draw_status(f, app, &t, status);
    draw_footer(f, app, &t, footer);

    if app.typing {
        draw_suggestions(f, app, &t, cmd);
    }
    if app.show_help {
        draw_help(f, &t);
    }
    if let Some(form) = &app.keys_form {
        draw_keys_form(f, form, &t);
    }
}

fn draw_keys_form(f: &mut Frame, form: &KeysForm, t: &Theme) {
    let area = centered(f.area(), 84, 22);
    let mut lines = vec![
        Line::styled("Connect your free data accounts", Style::new().fg(t.title).bold()),
        Line::styled("Paste each key and press Enter. Keys go into your system keyring, never into a file.", t.dim),
        Line::raw(""),
    ];
    for (i, k) in KeyName::ALL.into_iter().enumerate() {
        let here = i == form.field;
        let typed = &form.input[i];
        let (status, style) = match &form.status[i] {
            FieldStatus::Missing => ("not set".to_string(), Style::new().fg(t.dim)),
            FieldStatus::Stored(Origin::Keyring, m) => (format!("saved {m}"), Style::new().fg(t.text)),
            FieldStatus::Stored(Origin::Env, m) => (format!("from environment variable {m}"), Style::new().fg(t.text)),
            FieldStatus::Checking => ("checking…".to_string(), Style::new().fg(t.accent)),
            FieldStatus::Works => ("✓ works".to_string(), Style::new().fg(t.up).bold()),
            FieldStatus::Rejected(_) => ("✗ rejected".to_string(), Style::new().fg(t.down).bold()),
            FieldStatus::KeyringError(_) => ("✗ keyring problem".to_string(), Style::new().fg(t.down).bold()),
        };
        let field = if typed.is_empty() {
            Span::styled(if here { "▌" } else { "" }, t.accent)
        } else {
            Span::styled(format!("{}{}", secrets::mask(typed), if here { "▌" } else { "" }), t.text)
        };
        lines.push(Line::from(vec![
            Span::styled(if here { "› " } else { "  " }, t.accent),
            Span::styled(format!("{:<19}", k.label()), Style::new().fg(if here { t.title } else { t.text }).bold()),
            Span::styled("[ ", t.dim),
            field,
            Span::styled(" ]  ", t.dim),
            Span::styled(status, style),
        ]));
        lines.push(Line::styled(format!("                     {}", k.hint()), t.dim));
    }
    lines.push(Line::raw(""));
    // The first problem, in full, so it can be acted on.
    let problem = form.status.iter().find_map(|s| match s {
        FieldStatus::Rejected(e) | FieldStatus::KeyringError(e) => Some(e.clone()),
        _ => None,
    });
    if let Some(p) = problem {
        lines.push(Line::styled(p, Style::new().fg(t.down)));
    } else if form.status.iter().all(|s| *s == FieldStatus::Works) {
        lines.push(Line::styled("All keys work. Press Esc to start.", Style::new().fg(t.up).bold()));
    } else {
        lines.push(Line::styled("You can skip any key: crypto works without one.", t.dim));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled(" Tab ", Style::new().fg(Color::Black).bg(t.dim)),
        Span::styled(" Next field  ", t.text),
        Span::styled(" Enter ", Style::new().fg(Color::Black).bg(t.dim)),
        Span::styled(" Save and test  ", t.text),
        Span::styled(" Ctrl+U ", Style::new().fg(Color::Black).bg(t.dim)),
        Span::styled(" Clear field  ", t.text),
        Span::styled(" Esc ", Style::new().fg(Color::Black).bg(t.dim)),
        Span::styled(" Close", t.text),
    ]));
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).wrap(Wrap { trim: false }).block(
            Block::bordered()
                .border_type(BorderType::Thick)
                .border_style(Style::new().fg(t.title))
                .title(" API keys ".fg(t.title).bold()),
        ),
        area,
    );
}

fn draw_body(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    if let Some(p) = app.solo {
        // A window opened with `tab`: one panel, full size.
        panel(f, app, t, p, area);
    } else if area.width >= 100 && app.supply.is_some() {
        // The supply map takes the middle and right columns; the watchlist
        // and portfolio stay for quick switching.
        let [left, map] = Layout::horizontal([Constraint::Percentage(22), Constraint::Percentage(78)]).areas(area);
        let [watch, holdings] = Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(left);
        panel(f, app, t, Panel::Watchlist, watch);
        panel(f, app, t, Panel::Portfolio, holdings);
        panel(f, app, t, Panel::Supply, map);
    } else if area.width >= 200 && app.company.is_some() {
        // The company view, like the supply map, takes the middle and
        // right columns. Below 200 columns it needs the whole width.
        let [left, view] = Layout::horizontal([Constraint::Percentage(16), Constraint::Percentage(84)]).areas(area);
        let [watch, holdings] = Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(left);
        panel(f, app, t, Panel::Watchlist, watch);
        panel(f, app, t, Panel::Portfolio, holdings);
        panel(f, app, t, Panel::Company, view);
    } else if area.width >= 100 && app.company.is_some() {
        panel(f, app, t, Panel::Company, area);
    } else if area.width >= 160 {
        // Trader: watchlist | chart over the order book | stats, news, movers.
        let [left, mid, right] =
            Layout::horizontal([Constraint::Percentage(22), Constraint::Percentage(52), Constraint::Percentage(26)])
                .areas(area);
        let [chart, book] = Layout::vertical([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(mid);
        let [stats, news, movers] = Layout::vertical([
            Constraint::Length(stats_height(right.height)),
            Constraint::Fill(1),
            Constraint::Length(8),
        ])
        .areas(right);
        let [watch, holdings] = Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(left);
        panel(f, app, t, Panel::Watchlist, watch);
        panel(f, app, t, Panel::Portfolio, holdings);
        panel(f, app, t, Panel::Chart, chart);
        panel(f, app, t, Panel::Book, book);
        panel(f, app, t, Panel::Stats, stats);
        panel(f, app, t, Panel::News, news);
        panel(f, app, t, Panel::Movers, movers);
    } else if area.width >= 100 {
        // Medium: chart over the order book; stats on the right over news
        // or movers (focus picks which).
        let [left, mid, right] =
            Layout::horizontal([Constraint::Percentage(24), Constraint::Percentage(48), Constraint::Percentage(28)])
                .areas(area);
        let [chart, book] = Layout::vertical([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(mid);
        let [stats, side_area] =
            Layout::vertical([Constraint::Length(stats_height(right.height)), Constraint::Fill(1)]).areas(right);
        let [watch, holdings] = Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(left);
        panel(f, app, t, Panel::Watchlist, watch);
        panel(f, app, t, Panel::Portfolio, holdings);
        panel(f, app, t, Panel::Chart, chart);
        panel(f, app, t, Panel::Book, book);
        panel(f, app, t, Panel::Stats, stats);
        let side = if app.focus == Panel::Movers { Panel::Movers } else { Panel::News };
        panel(f, app, t, side, side_area);
    } else {
        // Small: one panel at a time, Tab switches.
        let [tabs, main] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
        let spans: Vec<Span> = app
            .panels()
            .iter()
            .enumerate()
            .flat_map(|(i, p)| {
                let label = format!(" {} {} ", i + 1, panel_name(*p));
                let s = if *p == app.focus {
                    Span::styled(label, Style::new().fg(Color::Black).bg(t.title).bold())
                } else {
                    Span::styled(label, Style::new().fg(t.dim))
                };
                [s, Span::raw(" ")]
            })
            .collect();
        f.render_widget(Line::from(spans), tabs);
        panel(f, app, t, app.focus, main);
    }
}

/// Key stats in a side column: its numbers and signals need about 19 rows,
/// but never more than half the column.
fn stats_height(column: u16) -> u16 {
    19.min(column / 2).max(8)
}

fn panel_name(p: Panel) -> &'static str {
    match p {
        Panel::Watchlist => "Watchlist",
        Panel::Portfolio => "Portfolio",
        Panel::Chart => "Chart",
        Panel::Book => "Order book",
        Panel::Stats => "Key stats",
        Panel::News => "News",
        Panel::Movers => "Movers",
        Panel::Supply => "Supply chain",
        Panel::Company => "Company",
    }
}

/// Draws one panel with its frame, and remembers where it went for the mouse.
fn panel(f: &mut Frame, app: &mut App, t: &Theme, p: Panel, area: Rect) {
    app.panel_rects.push((p, area));
    let focused = app.focus == p;
    let title = match p {
        Panel::Chart => chart_title(app, t),
        Panel::Stats => match app.ticker_fundamentals() {
            Some(Load::Ready(f)) if f.name.is_some() => {
                let name = f.name.clone().unwrap_or_default();
                let industry = f.industry.as_deref().map(|i| format!(" · {i}")).unwrap_or_default();
                Line::from(format!(" Key stats · {} · {name}{industry} ", app.ticker))
            }
            _ => Line::from(format!(" Key stats · {} ", app.ticker)),
        },
        Panel::News => match app.ticker_news() {
            Some(Load::Ready(n)) => Line::from(format!(" News · {} · {} ", app.ticker, n.source.name())),
            _ => Line::from(format!(" News · {} ", app.ticker)),
        },
        Panel::Movers => match &app.movers {
            Some(c) if matches!(c.state, Load::Ready(_)) => Line::from(" Movers · US market "),
            _ => Line::from(" Movers · your watchlist "),
        },
        Panel::Supply => supply_view::title(app, t),
        Panel::Company => company_view::title(app),
        Panel::Book => book_view::title(app),
        _ => Line::from(format!(" {} ", panel_name(p))),
    };
    // The focused panel's border fades in to amber; the others stay quiet,
    // with lighter titles, so the eye lands on the one taking keys.
    let border = if focused { mix(t.border, t.focus, app.anim.focus(Instant::now())) } else { t.border };
    let block = Block::bordered()
        .border_type(if focused { BorderType::Thick } else { BorderType::Rounded })
        .border_style(Style::new().fg(border))
        .title(title.fg(if focused { t.title } else { t.subtitle }).bold());
    let inner = block.inner(area);
    f.render_widget(block, area);

    match p {
        Panel::Watchlist => draw_watchlist(f, app, t, inner),
        Panel::Portfolio => draw_portfolio(f, app, t, inner),
        Panel::Chart => draw_chart(f, app, t, inner),
        Panel::Stats => draw_stats(f, app, t, inner),
        Panel::News => draw_news(f, app, t, inner),
        Panel::Movers => draw_movers(f, app, t, inner),
        Panel::Supply => supply_view::draw(f, app, t, inner),
        Panel::Company => company_view::draw(f, app, t, inner),
        Panel::Book => book_view::draw(f, app, t, inner),
    }
}

/// Headlines, newest first: "14:05 Title · Publisher". Older than today shows the date.
/// One headline per row ("14:05  Title…"), newest first. The selected
/// story is shown in full at the bottom, with its publisher; Enter opens it.
fn draw_news(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let n = match app.ticker_news() {
        Some(Load::Ready(n)) if !n.items.is_empty() => n,
        Some(Load::Failed(e)) => {
            let msg = Line::styled(e.clone(), Style::new().fg(t.down));
            return f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), area);
        }
        _ => {
            let spin = app.anim.spinner(Instant::now());
            return f.render_widget(Line::styled(format!("{spin}Loading news for {}…", app.ticker), t.dim), area);
        }
    };
    let sel = app.news_selected.min(n.items.len() - 1);
    let focused = app.focus == Panel::News;
    // The detail box under the list: full title, publisher, hint.
    let detail_h = if focused && area.height >= 8 { 4 } else { 0 };
    let [list, detail] = Layout::vertical([Constraint::Min(1), Constraint::Length(detail_h)]).areas(area);

    let today = chrono::Local::now().date_naive();
    let rows = list.height as usize;
    let first = sel.saturating_sub(rows.saturating_sub(1));
    let width = list.width as usize;
    let lines: Vec<Line> = n
        .items
        .iter()
        .enumerate()
        .skip(first)
        .take(rows)
        .map(|(i, h)| {
            let when = chrono::DateTime::from_timestamp(h.time, 0).map(|d| d.with_timezone(&chrono::Local));
            let stamp = match when {
                Some(d) if d.date_naive() == today => d.format("%H:%M").to_string(),
                Some(d) => d.format("%b %d").to_string(),
                None => String::new(),
            };
            let title = clip(&h.title, width.saturating_sub(8));
            let line = Line::from(vec![Span::styled(format!("{stamp:<6}  "), t.dim), Span::styled(title, t.text)]);
            if focused && i == sel { line.patch_style(Style::new().add_modifier(Modifier::REVERSED)) } else { line }
        })
        .collect();
    f.render_widget(Paragraph::new(lines), list);

    if detail_h > 0 {
        let h = &n.items[sel];
        let mut text = vec![Line::styled(h.title.clone(), Style::new().fg(t.text).bold())];
        let mut meta = vec![];
        if !h.publisher.is_empty() {
            meta.push(Span::styled(format!("{} · ", h.publisher), t.dim));
        }
        if !h.url.is_empty() {
            meta.push(Span::styled("Enter opens it in your browser", Style::new().fg(t.accent)));
        }
        text.push(Line::from(meta));
        let block = Block::new().borders(ratatui::widgets::Borders::TOP).border_style(Style::new().fg(t.border));
        f.render_widget(Paragraph::new(text).wrap(Wrap { trim: true }).block(block), detail);
    }
}

/// Cuts text to `max` characters, ending with "…" when it was cut.
fn clip(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

/// Market-wide gainers and losers when Alpaca keys are set; otherwise the
/// watchlist ranked by the size of today's move.
fn draw_movers(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let w = area.width;
    let lines: Vec<Line> = match app.movers.as_ref().map(|c| &c.state) {
        Some(Load::Ready(m)) => {
            let each = (area.height as usize / 2).max(1);
            m.gainers
                .iter()
                .take(each)
                .chain(m.losers.iter().take(each))
                .map(|x| row(w, &x.symbol, &format_price(x.price), x.change_pct, t))
                .collect()
        }
        _ => {
            let list = app.watchlist_movers();
            if list.is_empty() {
                vec![Line::styled("Waiting for prices…", t.dim)]
            } else {
                let mut lines: Vec<Line> = list
                    .iter()
                    .take(area.height.saturating_sub(1).max(1) as usize)
                    .map(|(sym, pct)| {
                        let mut line = row(w, sym, &format_price(app.price(sym).price), *pct, t);
                        glow_price(&mut line, 1, app, t, sym, Instant::now());
                        line
                    })
                    .collect();
                lines.push(Line::styled("Add Alpaca keys for whole-market movers.", t.dim));
                lines
            }
        }
    };
    f.render_widget(Paragraph::new(lines), area);
}

fn chart_title(app: &App, t: &Theme) -> Line<'static> {
    let mut spans = vec![Span::raw(format!(" {} ", app.ticker))];
    for r in Range::ALL {
        let label = format!(" {} ", r.label());
        spans.push(if r == app.range {
            Span::styled(label, Style::new().fg(Color::Black).bg(t.accent))
        } else {
            Span::styled(label, Style::new().fg(t.dim).remove_modifier(Modifier::BOLD))
        });
    }
    spans.push(Span::raw(" "));
    Line::from(spans)
}

/// One "SYMBOL    price    ▲ +1.24%" row: name left, change right-aligned,
/// price right-aligned in the middle so the columns line up.
fn row(width: u16, sym: &str, price: &str, pct: f64, t: &Theme) -> Line<'static> {
    let (arrow, color) = if pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
    let change = format!("{arrow} {pct:+.2}%");
    let w = width as usize;
    let change_w = (change.chars().count() + 1).max(10);
    let left_w = w.saturating_sub(change_w).max(sym.len() + price.len() + 1);
    let price_col = left_w.saturating_sub(sym.len());
    Line::from(vec![
        Span::styled(sym.to_string(), t.text),
        Span::styled(format!("{price:>price_col$}"), t.text),
        Span::styled(format!("{change:>change_w$}"), color),
    ])
}

fn draw_watchlist(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let now = Instant::now();
    let lines: Vec<Line> = app
        .config
        .watchlist
        .iter()
        .enumerate()
        .map(|(i, sym)| {
            let q = app.price(sym);
            let (mark, mark_style) = badge_mark(q.badge, t);
            let mut line = row(area.width.saturating_sub(2), sym, &format_price(q.price), q.change_pct, t);
            glow_price(&mut line, 1, app, t, sym, now);
            line.spans.insert(0, Span::styled(format!("{mark} "), mark_style));
            if i == app.selected { line.patch_style(Style::new().add_modifier(Modifier::REVERSED)) } else { line }
        })
        .collect();
    let mut lines = lines;
    if lines.is_empty() {
        lines.push(Line::styled("Empty. Type: watch add AAPL", t.dim));
    }
    f.render_widget(Paragraph::new(lines), area);
}

/// Holdings valued at live prices: a summary, then one entry per holding
/// (two lines when narrow, a table when wide).
fn draw_portfolio(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let p = &app.portfolio;
    if p.holdings.is_empty() {
        let lines = vec![
            Line::styled("No holdings yet. Record one:", t.dim),
            Line::styled("hold add AAPL 10 @ 180", Style::new().fg(t.accent)),
            Line::styled("Sontara keeps the record; it doesn't trade.", t.dim),
        ];
        return f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
    }
    let money = |v: f64| Style::new().fg(if v >= 0.0 { t.up } else { t.down });
    let rows: Vec<_> = p
        .holdings
        .iter()
        .map(|h| {
            let q = app.price(&h.symbol);
            // Until a real price arrives, value the holding at cost rather
            // than at a placeholder price.
            let (price, change) = if q.badge == Badge::Sample { (h.avg_cost, 0.0) } else { (q.price, q.change_pct) };
            (h, q.badge, portfolio::value(h, price, change), price)
        })
        .collect();
    let value: f64 = rows.iter().map(|r| r.2.value).sum();
    let cost: f64 = rows.iter().map(|r| r.2.cost).sum();
    let today: f64 = rows.iter().map(|r| r.2.today).sum();
    let pnl = value - cost;
    let pnl_pct = if cost > 0.0 { pnl / cost * 100.0 } else { 0.0 };
    let mut lines = vec![
        Line::from(vec![
            Span::styled("Value  ", t.dim),
            Span::styled(format_money(value), Style::new().fg(t.text).bold()),
            Span::styled("   Today ", t.dim),
            Span::styled(signed_money(today), money(today)),
        ]),
        Line::from(vec![
            Span::styled("P/L    ", t.dim),
            Span::styled(format!("{} ({pnl_pct:+.1}%)", signed_money(pnl)), money(pnl)),
        ]),
    ];
    if p.realized != 0.0 {
        lines.push(Line::from(vec![
            Span::styled("Realized ", t.dim),
            Span::styled(signed_money(p.realized), money(p.realized)),
        ]));
    }
    lines.push(Line::raw(""));
    let focused = app.focus == Panel::Portfolio;
    let wide = area.width >= 70;
    if wide {
        lines.push(Line::styled(
            format!(
                "{:<8}{:>10}{:>12}{:>12}{:>14}{:>14}{:>9}",
                "", "Shares", "Avg cost", "Price", "Value", "P/L", "P/L %"
            ),
            t.dim,
        ));
    }
    for (i, (h, badge, v, price)) in rows.iter().enumerate() {
        let (mark, mark_style) = badge_mark(*badge, t);
        let mut entry: Vec<Line> = if wide {
            vec![Line::from(vec![
                Span::styled(format!("{mark} "), mark_style),
                Span::styled(format!("{:<6}", h.symbol), t.text),
                Span::styled(
                    format!(
                        "{:>10}{:>12}{:>12}{:>14}",
                        portfolio::trim(h.shares),
                        format_money(h.avg_cost),
                        format_price(*price),
                        format_money(v.value)
                    ),
                    t.text,
                ),
                Span::styled(format!("{:>14}{:>+8.1}%", signed_money(v.pnl), v.pnl_pct), money(v.pnl)),
            ])]
        } else {
            let mut top = row(area.width.saturating_sub(2), &h.symbol, &format_money(v.value), v.pnl_pct, t);
            top.spans.insert(0, Span::styled(format!("{mark} "), mark_style));
            let detail = Line::from(vec![
                Span::styled(format!("  {} @ {}  ", portfolio::trim(h.shares), format_money(h.avg_cost)), t.dim),
                Span::styled(signed_money(v.pnl), money(v.pnl)),
            ]);
            vec![top, detail]
        };
        if focused && i == app.pf_selected {
            entry = entry.into_iter().map(|l| l.patch_style(Style::new().add_modifier(Modifier::REVERSED))).collect();
        }
        lines.extend(entry);
    }
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_chart(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let q = app.price(&app.ticker);
    let [head, plot] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
    let (arrow, color) = if q.change_pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
    let mut spans = vec![
        Span::styled(
            format!(" {} ", format_price(q.price)),
            price_style(app, t, &app.ticker, Style::new().fg(t.text).bold(), Instant::now()),
        ),
        Span::styled(format!("  {arrow} {:+.2}%", q.change_pct), color),
        Span::styled(format!("   {}", badge_text(q.badge)), t.dim),
    ];

    let Some(all) = shown_candles(app, app.range) else {
        let msg = match app.chart(app.range) {
            Some(ChartState::Failed(e)) => Line::styled(e.clone(), Style::new().fg(t.down)),
            _ => {
                Line::styled(format!("{}Loading {} chart…", app.anim.spinner(Instant::now()), app.range.label()), t.dim)
            }
        };
        f.render_widget(Line::from(spans), head);
        f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), plot);
        return;
    };
    // Daily and weekly charts come with ~200 warm-up bars in front, so the
    // averages and boxes are right from the first bar drawn.
    let from = history::display_start(&all, app.range);
    let candles = &all[from..];
    if let Some(ChartState::Ready(h)) = app.chart(app.range) {
        spans.push(Span::styled(format!("  · chart: {}", h.source.name()), t.dim));
    }
    let style = app.chart_style();
    let per = candles::per_column(candles.len(), plot.width.saturating_sub(candles::AXIS_W));
    if per > 1 && style == ChartStyle::Candles {
        spans.push(Span::styled(format!(" · ≈{per} bars per candle"), t.dim));
    }
    // Darvas boxes and the 50/200 averages are daily (or weekly) tools.
    let daily = matches!(app.range, Range::Month6 | Range::Year1 | Range::Year5);
    let ma = app.study_on(Study::Averages) && daily;
    let boxes_on = app.study_on(Study::Boxes) && daily;
    let legend = |on: bool, text: &'static str, color: Color| on.then(|| Span::styled(text, Style::new().fg(color)));
    spans.extend(
        [
            legend(ma, "  ━ 50", t.ma_fast),
            legend(ma, " ━ 200", t.ma_slow),
            legend(app.study_on(Study::Bands), "  ━ bands", t.band),
            legend(boxes_on, "  ▢ box", t.boxes),
            legend(
                !daily && (app.study_on(Study::Averages) || app.study_on(Study::Boxes)),
                "  boxes and averages: 6m, 1y, 5y",
                t.dim,
            ),
        ]
        .into_iter()
        .flatten(),
    );
    f.render_widget(Line::from(spans), head);

    let fast = ma.then(|| studies::sma(&all, studies::FAST)[from..].to_vec());
    let slow = ma.then(|| studies::sma(&all, studies::SLOW)[from..].to_vec());
    let bands = app.study_on(Study::Bands).then(|| studies::bollinger(&all)[from..].to_vec());
    let boxes: Vec<studies::DarvasBox> = if boxes_on {
        studies::darvas(&all)
            .into_iter()
            .filter(|b| b.end >= from)
            .map(|b| studies::DarvasBox { start: b.start.max(from) - from, end: b.end - from, ..b })
            .collect()
    } else {
        Vec::new()
    };
    let n = candles.len();
    let x_labels = [0, n / 2, n - 1].into_iter().map(|i| (i, time_label(candles[i].t, app.range))).collect();
    let data = candles::ChartData {
        candles,
        style,
        ma_fast: fast.as_deref(),
        ma_slow: slow.as_deref(),
        bands: bands.as_deref(),
        boxes: &boxes,
        x_labels,
        price_label: format_price,
        reveal: app.anim.reveal(Instant::now()),
    };
    let colors = candles::Colors {
        up: t.up,
        down: t.down,
        axis: t.dim,
        grid: t.grid,
        boxes: t.boxes,
        box_fill: t.box_fill,
        ma_fast: t.ma_fast,
        ma_slow: t.ma_slow,
        band: t.band,
        vol_up: t.vol_up,
        vol_down: t.vol_down,
    };
    candles::render(&data, &colors, plot, f.buffer_mut(), Some(&app.gfx));
}

/// The candles for a range, with the live price folded into the newest one.
fn shown_candles(app: &App, range: Range) -> Option<Vec<Candle>> {
    let Some(ChartState::Ready(h)) = app.chart(range) else { return None };
    let mut candles = h.candles.clone();
    let q = app.price(&app.ticker);
    if let (Some(last), Badge::Live(_)) = (candles.last_mut(), q.badge) {
        last.c = q.price;
        last.h = last.h.max(q.price);
        last.l = last.l.min(q.price);
    }
    (!candles.is_empty()).then_some(candles)
}

/// Axis dates in the computer's own time zone.
fn time_label(unix: i64, range: Range) -> String {
    let Some(dt) = chrono::DateTime::from_timestamp(unix, 0) else { return String::new() };
    let local = dt.with_timezone(&chrono::Local);
    let fmt = match range {
        Range::Day1 => "%H:%M",
        Range::Day5 => "%a %H:%M",
        Range::Month1 | Range::Month6 | Range::Year1 => "%b %d",
        Range::Year5 => "%b %Y",
    };
    local.format(fmt).to_string()
}

/// Today's numbers on the left, and what each investing framework says
/// about the chart on the right (or below, when narrow).
fn draw_stats(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let q = app.price(&app.ticker);
    let dash = || "—".to_string();
    let (open, high, low) = match shown_candles(app, Range::Day1) {
        Some(c) => {
            let hi = c.iter().map(|k| k.h).fold(f64::MIN, f64::max);
            let lo = c.iter().map(|k| k.l).fold(f64::MAX, f64::min);
            (format_price(c[0].o), format_price(hi), format_price(lo))
        }
        None => (dash(), dash(), dash()),
    };
    let mut pairs = vec![("Open", open), ("High", high), ("Low", low)];
    let fundamentals = match app.ticker_fundamentals() {
        Some(Load::Ready(f)) => Some(f),
        _ => None,
    };
    // 52-week range: Finnhub's when there is one, otherwise from daily bars.
    let week52 = fundamentals.and_then(|f| f.week52).or_else(|| {
        let c = shown_candles(app, Range::Year1)?;
        let from = history::display_start(&c, Range::Year1);
        let year = &c[from..];
        Some((year.iter().map(|k| k.l).fold(f64::MAX, f64::min), year.iter().map(|k| k.h).fold(f64::MIN, f64::max)))
    });
    pairs.push((
        "52 weeks",
        week52.map(|(lo, hi)| format!("{} – {}", format_price(lo), format_price(hi))).unwrap_or_else(dash),
    ));
    let is_stock = !crate::data::crypto::is_crypto(&app.ticker);
    if is_stock {
        let f = fundamentals;
        let opt = |v: Option<String>| v.unwrap_or_else(dash);
        pairs.push(("Mkt cap", opt(f.and_then(|f| f.market_cap).map(|c| format!("${}", candles::short_number(c))))));
        pairs.push(("P/E", opt(f.and_then(|f| f.pe).map(|p| format!("{p:.1}")))));
        pairs.push(("Div yield", opt(f.and_then(|f| f.dividend_yield).map(|d| format!("{d:.2}%")))));
        let earnings = match f {
            Some(f) => match &f.earnings {
                Some(e) => format!("{} {}", e.date.format("%b %d"), e.when()).trim_end().to_string(),
                None => "none in the next 4 months".into(),
            },
            None => dash(),
        };
        pairs.push(("Earnings", earnings));
    }
    pairs.push(("Price", badge_text(q.badge)));
    let mut left: Vec<Line> = pairs
        .into_iter()
        .map(|(k, v)| Line::from(vec![Span::styled(format!("{k:<10}"), t.dim), Span::styled(v, t.text)]))
        .collect();
    if is_stock && let Some(Load::Failed(e)) = app.ticker_fundamentals() {
        left.push(Line::styled(e.clone(), t.dim));
    }

    // Signals always read daily bars (the 1y chart and its warm-up), as
    // Darvas and the 50/200 averages are meant to, whatever chart is shown.
    let mut right = vec![Line::styled("Signals · daily bars", Style::new().fg(t.title).bold())];
    match shown_candles(app, Range::Year1) {
        Some(c) => {
            let when = |i: usize| time_label(c[i].t, Range::Year1);
            for s in studies::signals(&c, when) {
                let color = match s.tone {
                    Tone::Good => t.up,
                    Tone::Bad => t.down,
                    Tone::Neutral => t.text,
                };
                right.push(Line::from(vec![
                    Span::styled(format!("{:<10}", s.name), t.dim),
                    Span::styled(s.text, Style::new().fg(color)),
                ]));
            }
        }
        None => right.push(Line::styled("loading daily history…", t.dim)),
    }

    if area.width >= 70 {
        let [l, r] = Layout::horizontal([Constraint::Length(34), Constraint::Min(20)]).areas(area);
        f.render_widget(Paragraph::new(left).wrap(Wrap { trim: true }), l);
        f.render_widget(Paragraph::new(right).wrap(Wrap { trim: true }), r);
    } else {
        let mut lines = left;
        lines.push(Line::raw(""));
        lines.extend(right);
        f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
    }
}

/// The ticker tape: "AAPL 231.42 ▲0.84%  │  MSFT …". Prices glow when
/// they tick. When it is wider than the window it scrolls slowly, like the
/// tape on a trading floor; otherwise it stands still.
fn draw_tape(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let now = Instant::now();
    let mut spans: Vec<Span> = Vec::new();
    for (i, sym) in app.config.watchlist.iter().enumerate() {
        let q = app.price(sym);
        let (arrow, color) = if q.change_pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
        if i > 0 {
            spans.push(Span::styled(" │ ", t.border));
        }
        spans.push(Span::styled(format!(" {sym} "), Style::new().fg(t.text).bold()));
        spans.push(Span::styled(
            format!("{} ", format_price(q.price)),
            price_style(app, t, sym, Style::new().fg(t.text), now),
        ));
        spans.push(Span::styled(format!("{arrow}{:.2}% ", q.change_pct.abs()), color));
    }
    let line = Line::from(spans);
    let width = line.width();
    let scrolls = app.anim.on && width > area.width as usize;
    app.anim.tape_scrolls.set(scrolls);
    if !scrolls {
        return f.render_widget(line, area);
    }
    // Lay the tape out twice, end to end, and show a moving window of it.
    let gap = Span::styled("   ◆   ", t.accent);
    let mut cells: Vec<(String, Style)> = Vec::new();
    for s in line.spans.iter().chain(std::iter::once(&gap)) {
        for ch in s.content.chars() {
            cells.push((ch.to_string(), s.style));
        }
    }
    let len = cells.len();
    let offset = (app.anim.clock(now) * crate::anim::TAPE_SPEED) as usize % len.max(1);
    let buf = f.buffer_mut();
    for x in 0..area.width as usize {
        let (sym, style) = &cells[(offset + x) % len];
        buf[(area.x + x as u16, area.y)].set_symbol(sym).set_style(*style);
    }
}

fn draw_command_bar(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let mut block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if app.typing { t.accent } else { t.border }))
        .title(Line::from(vec![
            Span::styled(" ◆ ", t.accent),
            Span::styled("SONTARA ", Style::new().fg(t.title).bold()),
        ]));
    // The local time on the right, when there's room for it.
    if area.width >= 60 {
        let clock = chrono::Local::now().format(" %a %d %b  %H:%M:%S ").to_string();
        block = block.title(Line::styled(clock, t.dim).right_aligned());
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    let line = if app.typing {
        Line::from(vec![Span::styled("› ", t.accent), Span::styled(app.input.clone(), t.text)])
    } else {
        Line::from(vec![
            Span::styled("› ", t.dim),
            Span::styled("Type a ticker or command   ", t.dim),
            Span::styled("Ctrl+K", t.text),
            Span::styled(" lists every command", t.dim),
        ])
    };
    f.render_widget(line, inner);
    if app.typing {
        f.set_cursor_position((inner.x + 2 + app.input.chars().count() as u16, inner.y));
    }
}

/// Autocomplete list under the command bar. Empty input shows every command.
fn suggestion_list(app: &App) -> Vec<&'static command::Spec> {
    if app.input.trim().is_empty() { command::SPECS.iter().collect() } else { command::suggestions(&app.input) }
}

/// Where the autocomplete list goes, if it has anything to show.
fn suggestions_rect(app: &App, screen: Rect, cmd: Rect) -> Option<Rect> {
    let n = suggestion_list(app).len() as u16;
    if n == 0 {
        return None;
    }
    let height = (n + 2).min(screen.height.saturating_sub(cmd.bottom()));
    Some(Rect { x: cmd.x + 2, y: cmd.bottom(), width: cmd.width.saturating_sub(4).min(72), height })
}

fn draw_suggestions(f: &mut Frame, app: &App, t: &Theme, cmd: Rect) {
    let list = suggestion_list(app);
    let Some(area) = suggestions_rect(app, f.area(), cmd) else { return };
    let lines: Vec<Line> = list
        .iter()
        .map(|s| {
            Line::from(vec![
                Span::styled(format!("{:<20}", s.usage), Style::new().fg(t.accent)),
                Span::styled(s.about, t.text),
            ])
        })
        .collect();
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_style(Style::new().fg(t.accent))
                .title(" Tab completes · Enter runs · Esc cancels ".fg(t.dim)),
        ),
        area,
    );
}

fn draw_status(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let mut spans = Vec::new();
    for feed in [Feed::Stocks, Feed::Crypto] {
        let name = feed.name();
        let (text, style) = match app.feeds.get(&feed) {
            None => (format!("{name}: waiting"), Style::new().fg(t.dim)),
            Some(FeedState::Connecting(s)) => {
                (format!("{name}: connecting to {}…", s.name()), Style::new().fg(t.accent))
            }
            Some(FeedState::Live(s)) => (format!("● {name} live · {}", s.name()), Style::new().fg(t.up)),
            Some(FeedState::Down(_)) => (format!("● {name} offline"), Style::new().fg(t.down)),
        };
        spans.push(Span::styled(text, style));
        spans.push(Span::raw("  "));
    }
    let feed = Line::from(spans);
    let feed_w = feed.width() as u16;
    let [left, right] = Layout::horizontal([Constraint::Min(0), Constraint::Length(feed_w)]).areas(area);
    let style = if app.status.is_error { Style::new().fg(t.down).bold() } else { Style::new().fg(t.dim) };
    f.render_widget(Line::styled(format!(" {}", app.status.text), style), left);
    f.render_widget(feed, right);
}

/// One-character marker in front of watchlist rows: ● live, ◌ stale, · sample.
fn badge_mark(b: Badge, t: &Theme) -> (&'static str, Style) {
    match b {
        Badge::Live(_) => ("●", Style::new().fg(t.up)),
        Badge::Stale(_) => ("◌", Style::new().fg(t.accent)),
        Badge::Sample => ("·", Style::new().fg(t.dim)),
    }
}

fn badge_text(b: Badge) -> String {
    match b {
        Badge::Live(s) => format!("live · {}", s.name()),
        Badge::Stale(s) => format!("last known · {} (feed reconnecting)", s.name()),
        Badge::Sample => "sample data".into(),
    }
}

/// Key hints for what works right now, so nobody has to memorise them.
fn draw_footer(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let hints: &[(&str, &str)] = if app.typing {
        &[("Enter", "Run"), ("Tab", "Complete"), ("Esc", "Cancel")]
    } else {
        match app.focus {
            Panel::Watchlist => &[
                ("?", "Help"),
                ("/", "Command"),
                ("↑↓", "Select"),
                ("Enter", "Open"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            Panel::Chart => &[("?", "Help"), ("/", "Command"), ("←→", "Range"), ("Tab", "Next panel"), ("q", "Quit")],
            Panel::Portfolio => &[
                ("?", "Help"),
                ("/", "Command"),
                ("↑↓", "Select"),
                ("Enter", "Open"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            Panel::News => &[
                ("?", "Help"),
                ("/", "Command"),
                ("↑↓", "Story"),
                ("Enter", "Open in browser"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            _ => &[("?", "Help"), ("/", "Command"), ("Tab", "Next panel"), ("q", "Quit")],
        }
    };
    let spans: Vec<Span> = hints
        .iter()
        // One-panel windows have no other panel to move to.
        .filter(|(k, _)| !(app.solo.is_some() && !app.typing && *k == "Tab"))
        .flat_map(|(k, v)| {
            [
                Span::styled(format!(" {k} "), Style::new().fg(t.chip_fg).bg(t.chip_bg).bold()),
                Span::styled(format!(" {v}  "), t.subtitle),
            ]
        })
        .collect();
    f.render_widget(Line::from(spans), area);
}

fn draw_help(f: &mut Frame, t: &Theme) {
    let area = centered(f.area(), 84, 32);
    let mut lines = vec![Line::styled("Commands (type them in the bar at the top)", Style::new().fg(t.title).bold())];
    for s in command::SPECS {
        let alias = if s.alias.is_empty() { String::new() } else { format!("[{}]", s.alias) };
        lines.push(Line::from(vec![
            Span::styled(format!("  {:<20}", s.usage), Style::new().fg(t.accent)),
            Span::styled(format!("{alias:<7}"), t.dim),
            Span::styled(s.about, t.text),
        ]));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled("Keys", Style::new().fg(t.title).bold()));
    for (k, v) in [
        ("/  Ctrl+K", "Type a command (or just start typing a ticker)"),
        ("Tab", "Next panel (Shift+Tab goes back)"),
        ("↑ ↓  Enter", "Pick a watchlist row or a story, and open it"),
        ("← →", "Change chart range"),
        (
            "Order book",
            "Asks red above, bids green below, bars show size; trades ▲ bought at the ask, ▼ sold at the bid",
        ),
        ("Supply map", "↑↓ pick, ←→ side, Enter follow, Backspace back, Space tree, Ctrl+O filings"),
        ("Mouse", "Click a panel or a watchlist row; scroll the watchlist"),
        ("● ◌ ·", "Price is live, last known (feed reconnecting), or sample data"),
        ("q", "Quit (asks first)"),
    ] {
        lines.push(Line::from(vec![Span::styled(format!("  {k:<14}"), t.accent), Span::styled(v, t.text)]));
    }
    f.render_widget(Clear, area);
    f.render_widget(
        Paragraph::new(lines).block(
            Block::bordered()
                .border_type(BorderType::Thick)
                .border_style(Style::new().fg(t.title))
                .title(" Help · press any key to close ".fg(t.title).bold()),
        ),
        area,
    );
}

/// The start-up screen: the SONTARA wordmark sweeps in letter by letter
/// in amber, with a thin bar filling underneath while the feeds connect.
fn draw_splash(f: &mut Frame, t: &Theme, p: f32) {
    use crate::anim::ease_out_cubic;
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(t.bg)), area);
    // Five rows per letter, drawn with half blocks so they look smooth.
    const WORD: [&str; 5] = [
        "▄▀▀▀▀ ▄▀▀▀▄ █▄  █ ▀▀█▀▀ ▄▀▀▀▄ █▀▀▀▄ ▄▀▀▀▄",
        "█     █   █ █▀▄ █   █   █   █ █   █ █   █",
        " ▀▀▀▄ █   █ █ ▀▄█   █   █▀▀▀█ █▀▀▀▄ █▀▀▀█",
        "    █ █   █ █  ▀█   █   █   █ █  ▀▄ █   █",
        "▀▀▀▀   ▀▀▀  ▀   ▀   ▀   ▀   ▀ ▀   ▀ ▀   ▀",
    ];
    let w = WORD[0].chars().count() as u16;
    let h = WORD.len() as u16 + 6;
    if area.width < w + 2 || area.height < h {
        let line = Line::styled("SONTARA", Style::new().fg(t.title).bold()).centered();
        return f.render_widget(line, Rect { y: area.y + area.height / 2, height: 1, ..area });
    }
    let x0 = area.x + (area.width - w) / 2;
    let y0 = area.y + (area.height - h) / 2;
    // A bright edge sweeps across; letters behind it settle to amber.
    let sweep = ease_out_cubic((p / 0.6).min(1.0)) * (w as f32 + 8.0);
    let bright = mix(t.title, Color::Rgb(255, 236, 190), 0.8);
    let buf = f.buffer_mut();
    for (row, text) in WORD.iter().enumerate() {
        for (col, ch) in text.chars().enumerate() {
            if ch == ' ' {
                continue;
            }
            let d = sweep - col as f32;
            if d < 0.0 {
                continue;
            }
            let color = mix(bright, t.title, (d / 8.0).min(1.0));
            let color = mix(t.bg, color, (d / 2.0).min(1.0));
            buf[(x0 + col as u16, y0 + row as u16)].set_char(ch).set_fg(color);
        }
    }
    let fade_in = ((p - 0.35) / 0.3).clamp(0.0, 1.0);
    let tag = "M A R K E T   T E R M I N A L";
    let tag_x = x0 + (w.saturating_sub(tag.chars().count() as u16)) / 2;
    buf.set_string(tag_x, y0 + 6, tag, Style::new().fg(mix(t.bg, t.subtitle, fade_in)));
    // The loading bar, in thin half-cell steps.
    let bar_w = w as usize;
    let halves = (ease_out_cubic(p) * bar_w as f32 * 2.0) as usize;
    let filled = "━".repeat(halves / 2) + if halves % 2 == 1 { "╸" } else { "" };
    let rest = "─".repeat(bar_w.saturating_sub(filled.chars().count()));
    buf.set_string(x0, y0 + 8, &filled, Style::new().fg(t.accent));
    buf.set_string(x0 + filled.chars().count() as u16, y0 + 8, rest, Style::new().fg(t.grid));
    let hint = "connecting to live prices · any key skips";
    let hint_x = x0 + (w.saturating_sub(hint.chars().count() as u16)) / 2;
    buf.set_string(hint_x, y0 + 10, hint, Style::new().fg(mix(t.bg, t.dim, fade_in)));
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

fn format_price(p: f64) -> String {
    if p >= 10_000.0 {
        let whole = p.round() as u64;
        let s = whole.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        out
    } else {
        format!("{p:.2}")
    }
}
