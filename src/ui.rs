//! Drawing. The default "Trader" layout needs about 160 columns; smaller
//! windows fall back to two columns, then to one panel at a time with tabs.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::symbols::Marker;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Axis, Block, BorderType, Chart, Clear, Dataset, GraphType, Paragraph, Wrap};

use crate::app::{App, Badge, Panel};
use crate::command::{self, Range};
use crate::data::{Feed, FeedState};
use crate::keys_form::{FieldStatus, KeysForm};
use crate::sample;
use crate::secrets::{self, KeyName, Origin};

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
            accent: Color::Magenta,
        },
        _ => Theme {
            text: Color::Gray,
            dim: Color::DarkGray,
            title: Color::Cyan,
            border: Color::DarkGray,
            focus: Color::LightRed,
            up: Color::LightGreen,
            down: Color::LightRed,
            accent: Color::Yellow,
        },
    }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let t = theme(&app.config.theme);
    app.panel_rects.clear();

    let [cmd, tape, body, status, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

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
    if area.width >= 160 {
        // Trader: watchlist | chart over stats | news over movers.
        let [left, mid, right] =
            Layout::horizontal([Constraint::Percentage(22), Constraint::Percentage(52), Constraint::Percentage(26)])
                .areas(area);
        let [chart, stats] = Layout::vertical([Constraint::Percentage(68), Constraint::Percentage(32)]).areas(mid);
        let [news, movers] = Layout::vertical([Constraint::Percentage(62), Constraint::Percentage(38)]).areas(right);
        panel(f, app, t, Panel::Watchlist, left);
        panel(f, app, t, Panel::Chart, chart);
        panel(f, app, t, Panel::Stats, stats);
        panel(f, app, t, Panel::News, news);
        panel(f, app, t, Panel::Movers, movers);
    } else if area.width >= 100 {
        // Medium: news and movers share the right column, focus picks one.
        let [left, mid, right] =
            Layout::horizontal([Constraint::Percentage(26), Constraint::Percentage(46), Constraint::Percentage(28)])
                .areas(area);
        let [chart, stats] = Layout::vertical([Constraint::Percentage(68), Constraint::Percentage(32)]).areas(mid);
        panel(f, app, t, Panel::Watchlist, left);
        panel(f, app, t, Panel::Chart, chart);
        panel(f, app, t, Panel::Stats, stats);
        let side = if app.focus == Panel::Movers { Panel::Movers } else { Panel::News };
        panel(f, app, t, side, right);
    } else {
        // Small: one panel at a time, Tab switches.
        let [tabs, main] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
        let spans: Vec<Span> = Panel::ORDER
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

fn panel_name(p: Panel) -> &'static str {
    match p {
        Panel::Watchlist => "Watchlist",
        Panel::Chart => "Chart",
        Panel::Stats => "Key stats",
        Panel::News => "News",
        Panel::Movers => "Movers",
    }
}

/// Draws one panel with its frame, and remembers where it went for the mouse.
fn panel(f: &mut Frame, app: &mut App, t: &Theme, p: Panel, area: Rect) {
    app.panel_rects.push((p, area));
    let focused = app.focus == p;
    let title = match p {
        Panel::Chart => chart_title(app, t),
        Panel::Stats => Line::from(format!(" Key stats · {} ", app.ticker)),
        _ => Line::from(format!(" {} ", panel_name(p))),
    };
    let block = Block::bordered()
        .border_type(if focused { BorderType::Thick } else { BorderType::Rounded })
        .border_style(Style::new().fg(if focused { t.focus } else { t.border }))
        .title(title.fg(t.title).bold());
    let inner = block.inner(area);
    f.render_widget(block, area);

    match p {
        Panel::Watchlist => draw_watchlist(f, app, t, inner),
        Panel::Chart => draw_chart(f, app, t, inner),
        Panel::Stats => draw_stats(f, app, t, inner),
        Panel::News => {
            let lines: Vec<Line> = sample::NEWS
                .iter()
                .map(|(time, head)| {
                    Line::from(vec![Span::styled(format!("{time} "), t.dim), Span::styled(*head, t.text)])
                })
                .collect();
            f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), inner);
        }
        Panel::Movers => {
            let lines: Vec<Line> = sample::MOVERS.iter().map(|(sym, pct)| row(inner.width, sym, "", *pct, t)).collect();
            f.render_widget(Paragraph::new(lines), inner);
        }
    }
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
    let change_w = 10;
    let left_w = w.saturating_sub(change_w).max(sym.len() + price.len() + 1);
    let price_col = left_w.saturating_sub(sym.len());
    Line::from(vec![
        Span::styled(sym.to_string(), t.text),
        Span::styled(format!("{price:>price_col$}"), t.text),
        Span::styled(format!("{change:>change_w$}"), color),
    ])
}

fn draw_watchlist(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let lines: Vec<Line> = app
        .config
        .watchlist
        .iter()
        .enumerate()
        .map(|(i, sym)| {
            let q = app.price(sym);
            let (mark, mark_style) = badge_mark(q.badge, t);
            let mut line = row(area.width.saturating_sub(2), sym, &format_price(q.price), q.change_pct, t);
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

fn draw_chart(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let points = match app.range {
        Range::Day1 => 78,
        Range::Day5 => 120,
        Range::Month1 => 22,
        Range::Month6 => 126,
        Range::Year1 => 252,
        Range::Year5 => 260,
    };
    let q = app.price(&app.ticker);
    let data = sample::history(&format!("{}{}", app.ticker, app.range.label()), q.price, points);
    let (lo, hi) = data.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)));
    let pad = (hi - lo).max(1.0) * 0.08;
    let rising = data.last().map(|p| p.1) >= data.first().map(|p| p.1);

    let [head, plot] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
    let (arrow, color) = if q.change_pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
    f.render_widget(
        Line::from(vec![
            Span::styled(format_price(q.price), Style::new().fg(Color::White).bold()),
            Span::styled(format!("  {arrow} {:+.2}%", q.change_pct), color),
            Span::styled(format!("   {}", badge_text(q.badge)), t.dim),
            Span::styled("  · chart is sample data", t.dim),
        ]),
        head,
    );

    let dataset = Dataset::default()
        .marker(Marker::Braille)
        .graph_type(GraphType::Line)
        .style(Style::new().fg(if rising { t.up } else { t.down }))
        .data(&data);
    let chart = Chart::new(vec![dataset]).x_axis(Axis::default().bounds([0.0, (points - 1) as f64])).y_axis(
        Axis::default().style(Style::new().fg(t.dim)).bounds([lo - pad, hi + pad]).labels([
            format_price(lo),
            format_price((lo + hi) / 2.0),
            format_price(hi),
        ]),
    );
    f.render_widget(chart, plot);
}

fn draw_stats(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let q = app.price(&app.ticker);
    let data = sample::history(&format!("{}1d", app.ticker), q.price, 78);
    let open = data.first().map(|p| p.1).unwrap_or_default();
    let (lo, hi) = data.iter().fold((f64::MAX, f64::MIN), |(lo, hi), (_, y)| (lo.min(*y), hi.max(*y)));
    let pairs = [
        ("Open", format_price(open)),
        ("High", format_price(hi)),
        ("Low", format_price(lo)),
        ("Price", badge_text(q.badge)),
        ("History", "sample data".into()),
    ];
    let lines: Vec<Line> = pairs
        .into_iter()
        .map(|(k, v)| Line::from(vec![Span::styled(format!("{k:<8}"), t.dim), Span::styled(v, t.text)]))
        .collect();
    f.render_widget(Paragraph::new(lines), area);
}

fn draw_tape(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let spans: Vec<Span> = app
        .config
        .watchlist
        .iter()
        .flat_map(|sym| {
            let q = app.price(sym);
            let (arrow, color) = if q.change_pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
            [
                Span::styled(format!(" {sym} "), t.text),
                Span::styled(format!("{} {arrow}  ", format_price(q.price)), color),
            ]
        })
        .collect();
    f.render_widget(Line::from(spans), area);
}

fn draw_command_bar(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if app.typing { t.accent } else { t.border }))
        .title(" Sontara ".fg(t.title).bold());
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
fn draw_suggestions(f: &mut Frame, app: &App, t: &Theme, cmd: Rect) {
    let list: Vec<&command::Spec> =
        if app.input.trim().is_empty() { command::SPECS.iter().collect() } else { command::suggestions(&app.input) };
    if list.is_empty() {
        return;
    }
    let height = (list.len() as u16 + 2).min(f.area().height.saturating_sub(cmd.bottom()));
    let area = Rect { x: cmd.x + 2, y: cmd.bottom(), width: cmd.width.saturating_sub(4).min(72), height };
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
            _ => &[("?", "Help"), ("/", "Command"), ("Tab", "Next panel"), ("q", "Quit")],
        }
    };
    let spans: Vec<Span> = hints
        .iter()
        .flat_map(|(k, v)| {
            [
                Span::styled(format!(" {k} "), Style::new().fg(Color::Black).bg(t.dim)),
                Span::styled(format!(" {v}  "), t.text),
            ]
        })
        .collect();
    f.render_widget(Line::from(spans), area);
}

fn draw_help(f: &mut Frame, t: &Theme) {
    let area = centered(f.area(), 80, 26);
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
        ("↑ ↓  Enter", "Pick a watchlist row and open it"),
        ("← →", "Change chart range"),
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
