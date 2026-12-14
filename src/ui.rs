//! Drawing. The default "Trader" layout needs about 160 columns; smaller
//! windows fall back to two columns, then to one panel at a time with tabs.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Padding, Paragraph, Wrap};
use std::time::Instant;

use crate::app::{App, Badge, ChartState, Load, Panel, format_money, signed_money};
use crate::candles::{self, ChartStyle};
use crate::command::{self, Range};
use crate::data::history::{self, Candle};
use crate::data::{Feed, FeedState, fx};
use crate::keys_form::{FieldStatus, KeysForm};
use crate::portfolio;
use crate::secrets::{self, KeyName, Origin};
use crate::studies::{self, Study, Tone};

#[path = "supply_view.rs"]
mod supply_view;

#[path = "book_view.rs"]
mod book_view;

#[path = "chrome.rs"]
pub(crate) mod chrome;
#[path = "company_view.rs"]
mod company_view;
#[path = "congress_view.rs"]
mod congress_view;
#[path = "macro_view.rs"]
pub(crate) mod macro_view;
#[path = "oil_view.rs"]
mod oil_view;

/// Colours for one theme. Everything reads its colours from here.
pub(crate) struct Theme {
    pub(crate) text: Color,
    pub(crate) dim: Color,
    pub(crate) title: Color,
    pub(crate) border: Color,
    pub(crate) focus: Color,
    pub(crate) up: Color,
    pub(crate) down: Color,
    pub(crate) accent: Color,
    /// Darvas boxes, moving averages and Bollinger bands on the chart.
    pub(crate) boxes: Color,
    pub(crate) ma_fast: Color,
    pub(crate) ma_slow: Color,
    pub(crate) band: Color,
    /// Faint chart grid lines and the inside of Darvas boxes.
    pub(crate) grid: Color,
    pub(crate) box_fill: Color,
    pub(crate) vol_up: Color,
    pub(crate) vol_down: Color,
    /// Fibonacci lines, the trend channel, the expected-range cone and
    /// Graham's value on the chart.
    pub(crate) fib: Color,
    pub(crate) channel: Color,
    pub(crate) cone: Color,
    pub(crate) graham: Color,
    /// Inside the panels (cards). Flashes and glows fade from this.
    pub(crate) bg: Color,
    /// Around the panels: the window itself, the top bar and the footer.
    pub(crate) window: Color,
    /// Popups, hovered rows and the search box: one step lighter.
    pub(crate) raised: Color,
    /// Titles of panels that don't have focus.
    pub(crate) subtitle: Color,
    /// Key hints in the footer, the active tab and selected rows.
    pub(crate) chip_fg: Color,
    pub(crate) chip_bg: Color,
    /// Behind a price for a moment after it ticks up or down.
    pub(crate) flash_up: Color,
    pub(crate) flash_down: Color,
}

/// The UI signal colour: focus, the logo, links. Night theme.
pub const SIGNAL: Color = Color::Rgb(90, 109, 255);
/// The signal colour on the day theme.
pub const SIGNAL_DAY: Color = Color::Rgb(51, 82, 232);

pub(crate) fn theme(name: &str) -> Theme {
    match name {
        // Day: chalk paper, ink text, the signal blue.
        "light" => Theme {
            text: Color::Rgb(18, 20, 24),
            dim: Color::Rgb(99, 103, 111),
            title: SIGNAL_DAY,
            border: Color::Rgb(203, 200, 192),
            focus: SIGNAL_DAY,
            up: Color::Rgb(15, 122, 72),
            down: Color::Rgb(200, 56, 47),
            accent: SIGNAL_DAY,
            boxes: Color::Rgb(122, 79, 214),
            ma_fast: Color::Rgb(51, 82, 232),
            ma_slow: Color::Rgb(217, 98, 42),
            band: Color::Rgb(160, 158, 150),
            grid: Color::Rgb(236, 234, 229),
            box_fill: Color::Rgb(238, 236, 252),
            vol_up: Color::Rgb(178, 216, 196),
            vol_down: Color::Rgb(236, 188, 184),
            fib: Color::Rgb(168, 116, 18),
            channel: Color::Rgb(84, 86, 96),
            cone: Color::Rgb(104, 116, 156),
            graham: SIGNAL_DAY,
            bg: Color::Rgb(255, 255, 255),
            window: Color::Rgb(244, 243, 239),
            raised: Color::Rgb(236, 234, 229),
            subtitle: Color::Rgb(79, 83, 92),
            chip_fg: Color::Rgb(38, 62, 200),
            chip_bg: Color::Rgb(226, 230, 252),
            flash_up: Color::Rgb(196, 232, 212),
            flash_down: Color::Rgb(246, 206, 202),
        },
        // Night: near-black graphite, chalk text, the signal blue.
        _ => Theme {
            text: Color::Rgb(238, 236, 231),
            dim: Color::Rgb(128, 133, 143),
            title: SIGNAL,
            border: Color::Rgb(27, 30, 37),
            focus: SIGNAL,
            up: Color::Rgb(58, 207, 133),
            down: Color::Rgb(255, 107, 107),
            accent: SIGNAL,
            boxes: Color::Rgb(139, 151, 255),
            ma_fast: Color::Rgb(139, 151, 255),
            ma_slow: Color::Rgb(138, 143, 153),
            band: Color::Rgb(72, 78, 92),
            grid: Color::Rgb(21, 24, 30),
            box_fill: Color::Rgb(18, 20, 40),
            vol_up: Color::Rgb(30, 70, 52),
            vol_down: Color::Rgb(78, 42, 44),
            fib: Color::Rgb(200, 137, 58),
            channel: Color::Rgb(196, 198, 206),
            cone: Color::Rgb(138, 143, 153),
            graham: SIGNAL,
            bg: Color::Rgb(15, 17, 21),
            window: Color::Rgb(10, 11, 14),
            raised: Color::Rgb(22, 25, 32),
            subtitle: Color::Rgb(166, 170, 178),
            chip_fg: Color::Rgb(196, 206, 255),
            chip_bg: Color::Rgb(26, 32, 88),
            flash_up: Color::Rgb(20, 92, 62),
            flash_down: Color::Rgb(116, 38, 42),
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
    // Pictures sit inside the panels, so this is the panels' colour.
    if theme_name == "light" { (253, 252, 255) } else { (10, 10, 15) }
}

pub fn draw(f: &mut Frame, app: &mut App) {
    let t = theme(&app.config.theme);
    app.panel_rects.clear();
    app.hits.clear();
    app.palette_rect = None;
    app.gfx.paper.set(crate::graphics::rgb(t.bg));
    let now = Instant::now();
    app.anim.note_focus(panel_name(app.focus));
    chrome::paint_window(f.buffer_mut(), &t);

    let [top, tape, body, status, footer] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(f.area());

    // Popups drawn this frame. Panels underneath fall back to text, since
    // a picture would cover the popup (and wouldn't dim with the rest).
    let modal = app.typing || app.show_help || app.keys_form.is_some();
    app.gfx.avoid.clear();
    if modal {
        app.gfx.avoid.push(f.area());
    }
    if let Some(m) = &app.menu {
        app.gfx.avoid.push(Rect::new(m.at.x.saturating_sub(50), m.at.y.saturating_sub(12), 100, 24));
    }

    chrome::draw_top_bar(f, app, &t, top);
    draw_tape(f, app, &t, tape);
    draw_body(f, app, &t, body);
    chrome::fade_in(f.buffer_mut(), &t, body, app.anim.since(app.tab_at, chrome::TAB_FADE, now));
    draw_status(f, app, &t, status);
    draw_footer(f, app, &t, footer);

    if modal {
        let p = if app.typing { app.anim.since(app.palette_at, chrome::PALETTE_IN, now) } else { 1.0 };
        chrome::backdrop(f.buffer_mut(), &t, p);
    }
    if app.typing {
        chrome::draw_palette(f, app, &t);
    }
    if app.show_help {
        draw_help(f, &t);
    }
    if let Some(form) = &app.keys_form {
        draw_keys_form(f, form, &t);
    }
    if app.menu.is_some() {
        chrome::draw_menu(f, app, &t);
    }
}

fn draw_keys_form(f: &mut Frame, form: &KeysForm, t: &Theme) {
    let area = centered(f.area(), 84, 29);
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
    // How to get the key the cursor is in.
    let which = KeyName::ALL[form.field];
    lines.push(Line::styled(format!(" How to get the {} ", which.label()), Style::new().fg(t.accent).bold()));
    for step in which.steps().into_iter().filter(|s| !s.is_empty()) {
        lines.push(Line::styled(format!("  {step}"), t.text));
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
    } else if area.width >= 120 && app.oil.is_some() {
        // The oil map takes the middle and right columns, like the supply map.
        let [left, map] = Layout::horizontal([Constraint::Percentage(18), Constraint::Percentage(82)]).areas(area);
        let [watch, holdings] = Layout::vertical([Constraint::Percentage(45), Constraint::Percentage(55)]).areas(left);
        panel(f, app, t, Panel::Watchlist, watch);
        panel(f, app, t, Panel::Portfolio, holdings);
        panel(f, app, t, Panel::Oil, map);
    } else if app.oil.is_some() {
        panel(f, app, t, Panel::Oil, area);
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
                let _ = i;
                let label = format!(" {} ", panel_name(*p));
                let s = if *p == app.focus {
                    Span::styled(label, Style::new().fg(t.chip_fg).bg(t.chip_bg).bold())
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
        Panel::Oil => "Macro",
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
        Panel::Oil if app.oil.as_ref().is_some_and(|v| v.congress.is_some()) => congress_view::title(app),
        Panel::Oil if app.oil.as_ref().is_some_and(|v| v.page.is_some()) => macro_view::title(app),
        Panel::Oil => oil_view::title(app),
        Panel::Book => book_view::title(app),
        _ => Line::from(format!(" {} ", panel_name(p))),
    };
    // Panels are cards. The focused one's border fades in to violet; a
    // hovered one lights up a little; the rest stay quiet.
    let hover = chrome::is_hovered(app, area);
    let border = if focused {
        mix(t.border, t.focus, app.anim.focus(Instant::now()))
    } else if hover {
        mix(t.border, t.focus, 0.35)
    } else {
        t.border
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(border))
        .style(Style::new().bg(t.bg))
        .padding(Padding::horizontal(1))
        .title(title.fg(if focused { t.title } else { t.subtitle }).bold());
    let inner = block.inner(area);
    f.render_widget(block, area);
    // The chart's ranges in its title are buttons.
    if p == Panel::Chart {
        let mut x = area.x + 1 + format!(" {} ", app.ticker).chars().count() as u16;
        for r in Range::ALL {
            let rect = Rect::new(x, area.y, 4, 1).intersection(area);
            if r != app.range && chrome::is_hovered(app, rect) {
                f.buffer_mut().set_style(rect, Style::new().fg(t.text).bg(t.raised));
            }
            app.hits.push((rect, crate::app::Hit::Range(r)));
            x += 4;
        }
    }

    match p {
        Panel::Watchlist => draw_watchlist(f, app, t, inner),
        Panel::Portfolio => draw_portfolio(f, app, t, inner),
        Panel::Chart => draw_chart(f, app, t, inner),
        Panel::Stats => draw_stats(f, app, t, inner),
        Panel::News => draw_news(f, app, t, inner),
        Panel::Movers => draw_movers(f, app, t, inner),
        Panel::Supply => supply_view::draw(f, app, t, inner),
        Panel::Company => company_view::draw(f, app, t, inner),
        Panel::Oil if app.oil.as_ref().is_some_and(|v| v.congress.is_some()) => congress_view::draw(f, app, t, inner),
        Panel::Oil if app.oil.as_ref().is_some_and(|v| v.page.is_some()) => macro_view::draw(f, app, t, inner),
        Panel::Oil => oil_view::draw(f, app, t, inner),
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
                .map(|x| row(w, &x.symbol, &format_price_for(&x.symbol, x.price), x.change_pct, t))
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
                        let mut line = row(w, sym, &format_price_for(sym, app.price(sym).price), *pct, t);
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
            Span::styled(label, Style::new().fg(t.chip_fg).bg(t.chip_bg))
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
    let w = width as usize;
    // Narrow columns drop the arrow; the colour still says which way.
    let change = if w < 26 { format!("{pct:+.2}%") } else { format!("{arrow} {pct:+.2}%") };
    let change_w = (change.chars().count() + 1).max(if w < 26 { 7 } else { 10 });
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
    let hover = chrome::hover_row(app, area).map(|r| r as usize);
    let lines: Vec<Line> = app
        .config
        .watchlist
        .iter()
        .enumerate()
        .map(|(i, sym)| {
            let q = app.price(sym);
            let (mark, mark_style) = badge_mark(q.badge, t);
            let mut line = row(area.width.saturating_sub(3), sym, &format_price_for(sym, q.price), q.change_pct, t);
            glow_price(&mut line, 1, app, t, sym, now);
            line.spans.insert(0, Span::styled(format!("{mark} "), mark_style));
            // The open row is highlighted, with a violet bar on its left;
            // the row under the mouse lights up.
            let selected = i == app.selected;
            line.spans.insert(0, Span::styled(if selected { "▌" } else { " " }, Style::new().fg(t.accent)));
            if selected {
                let w = line.width();
                let fill = (area.width as usize).saturating_sub(w);
                line.spans.push(Span::raw(" ".repeat(fill)));
                line.patch_style(Style::new().bg(t.chip_bg))
            } else if hover == Some(i) {
                let w = line.width();
                line.spans.push(Span::raw(" ".repeat((area.width as usize).saturating_sub(w))));
                line.patch_style(Style::new().bg(t.raised))
            } else {
                line
            }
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
            format!(" {} ", format_price_for(&app.ticker, q.price)),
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
    let graham = app.study_on_graham().then(|| app.graham_value()).flatten();
    let legend = |on: bool, text: &'static str, color: Color| on.then(|| Span::styled(text, Style::new().fg(color)));
    spans.extend(
        [
            legend(graham.is_some(), "  ┄ Graham", t.graham),
            legend(ma, "  ━ 50", t.ma_fast),
            legend(ma, " ━ 200", t.ma_slow),
            legend(app.study_on(Study::Bands), "  ━ bands", t.band),
            legend(boxes_on, "  ▢ box ⬚ next", t.boxes),
            legend(app.study_on(Study::Levels), "  ━ levels", t.up),
            legend(app.study_on(Study::Fib), "  ┅ fib", t.fib),
            legend(app.study_on(Study::Cloud), "  ▒ cloud", t.up),
            legend(app.study_on(Study::Channel), "  ╱ trend", t.channel),
            legend(app.study_on(Study::Cone), "  ◁ range", t.cone),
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
    // Room after today for what's projected: about a sixth of the chart.
    // When bars share columns, at least a dozen or so columns, so it reads.
    let ahead = (n / 6).clamp(5, 40).max(per * 16);
    let mut future = 0;
    let projected: Vec<studies::Projected> = if boxes_on {
        let full = studies::darvas(&all);
        studies::outlook(&all, &full)
            .map(|o| o.boxes)
            .unwrap_or_default()
            .into_iter()
            .filter(|b| b.end >= from)
            .map(|b| studies::Projected { start: b.start.max(from) - from, end: b.end - from, ..b })
            .collect()
    } else {
        Vec::new()
    };
    for b in &projected {
        future = future.max((b.end + 1).saturating_sub(n));
    }
    let mut marks = Vec::new();
    for s in Study::ALL {
        if let Some(th) = s.theory().filter(|_| app.study_on(s)) {
            let mut m = th.marks(&all, from, ahead);
            m.iter_mut().for_each(|m| m.shift(from as f64));
            marks.extend(m);
            future = future.max(match th {
                crate::theories::Theory::Cloud => crate::theories::CLOUD_AHEAD,
                crate::theories::Theory::Levels | crate::theories::Theory::Fib => 0,
                _ => ahead,
            });
        }
    }
    let future = future.min(n);
    let x_labels = [0, n / 2, n - 1].into_iter().map(|i| (i, time_label(candles[i].t, app.range))).collect();
    let data = candles::ChartData {
        candles,
        style,
        ma_fast: fast.as_deref(),
        ma_slow: slow.as_deref(),
        bands: bands.as_deref(),
        boxes: &boxes,
        projected: &projected,
        ghosts: &[],
        marks: &marks,
        graham,
        future,
        x_labels,
        price_label: price_label_for(&app.ticker),
        reveal: 1.0,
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
        fib: t.fib,
        channel: t.channel,
        cone: t.cone,
        graham: t.graham,
        paper: t.bg,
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
            // Darvas and its next box first, then Graham's value, then the
            // rest, so the most used readings show in a small panel.
            let mut all = studies::signals(&c, when);
            if let Some(g) = app.graham_value() {
                let at = all.iter().position(|s| s.name == "Trend").unwrap_or(all.len());
                all.splice(at..at, crate::valuation::signal(&c, g, when));
            }
            all.extend(crate::theories::signals(&c));
            for s in all {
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
/// they tick. It stands still; when it is wider than the window the end
/// is cut off.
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
            format!("{} ", format_price_for(sym, q.price)),
            price_style(app, t, sym, Style::new().fg(t.text), now),
        ));
        spans.push(Span::styled(format!("{arrow}{:.2}% ", q.change_pct.abs()), color));
    }
    let line = Line::from(spans);
    f.render_widget(line, area);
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
    chrome::status_message(f, app, t, left);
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
        // The palette shows its own keys.
        &[]
    } else {
        match app.focus {
            Panel::Watchlist => &[
                ("?", "Help"),
                ("Ctrl+K", "Search"),
                ("↑↓", "Select"),
                ("Enter", "Open"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            Panel::Chart => {
                &[("?", "Help"), ("Ctrl+K", "Search"), ("←→", "Range"), ("Tab", "Next panel"), ("q", "Quit")]
            }
            Panel::Portfolio => &[
                ("?", "Help"),
                ("Ctrl+K", "Search"),
                ("↑↓", "Select"),
                ("Enter", "Open"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            Panel::News => &[
                ("?", "Help"),
                ("Ctrl+K", "Search"),
                ("↑↓", "Story"),
                ("Enter", "Open in browser"),
                ("Tab", "Next panel"),
                ("q", "Quit"),
            ],
            _ => &[("?", "Help"), ("Ctrl+K", "Search"), ("Tab", "Next panel"), ("q", "Quit")],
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
    let line = Line::from(spans);
    // The F-key bar on the right, when there's room: the terminal's dock.
    let current = app.current_view();
    let fkeys: Vec<Span> = crate::app::View::ALL
        .iter()
        .enumerate()
        .flat_map(|(i, v)| {
            let on = Some(*v) == current;
            let key = if on { Style::new().fg(t.window).bg(t.accent).bold() } else { Style::new().fg(t.dim) };
            let label = if on { Style::new().fg(t.text).bold() } else { Style::new().fg(t.subtitle) };
            [Span::styled(format!(" F{} ", i + 1), key), Span::styled(format!("{} ", v.label()), label)]
        })
        .collect();
    let tabs = Line::from(fkeys);
    if !app.typing && area.width as usize >= line.width() + tabs.width() + 4 {
        let w = tabs.width() as u16;
        let [l, r] = Layout::horizontal([Constraint::Min(0), Constraint::Length(w)]).areas(area);
        f.render_widget(line, l);
        f.render_widget(tabs, r);
    } else {
        f.render_widget(line, area);
    }
}

fn draw_help(f: &mut Frame, t: &Theme) {
    let screen = f.area();
    let two = screen.width >= 120;
    let area = centered(screen, if two { 132 } else { 84 }, 36);
    let head = |s: &str| Line::styled(s.to_string(), Style::new().fg(t.title).bold());
    let mut cmds = vec![head("Commands"), Line::styled("Type them after Ctrl+K, or just start typing", t.dim)];
    for s in command::SPECS {
        let alias = if s.alias.is_empty() { String::new() } else { format!("[{}]", s.alias) };
        cmds.push(Line::from(vec![
            Span::styled(format!("  {:<20}", s.usage), Style::new().fg(t.accent)),
            Span::styled(format!("{alias:<7}"), t.dim),
            Span::styled(s.about, t.text),
        ]));
    }
    let key = |k: &str, v: &str| {
        Line::from(vec![Span::styled(format!("  {k:<16}"), t.accent), Span::styled(v.to_string(), t.text)])
    };
    let mut keys = vec![
        head("Tabs"),
        key("Ctrl+T", "New tab (then type what goes in it)"),
        key("Ctrl+W", "Close the tab · reopen brings it back"),
        key("1-8  9", "Go to tab 1-8 · the last tab (also Alt+1-9)"),
        key("Ctrl+Tab  Alt+→", "Next tab (Ctrl+Shift+Tab, Alt+← back)"),
        key("Alt+Shift+← →", "Move the tab left or right"),
        key("Mouse", "Click a tab, drag it, middle-click closes,"),
        key("", "right-click for duplicate or its own window"),
        Line::raw(""),
        head("Keys"),
        key("F1-F6", "Dash, Chart, Company, Macro, Supply, News"),
        key("Ctrl+K  /", "Search everything: tickers, companies, views, tabs"),
        key("  in search", "Ctrl+S watchlist, → a ticker's actions, Shift+Tab category"),
        key("  NVDA AMD", "Several tickers: add all to the watchlist (+ adds, - removes)"),
        key("Tab", "Next panel (Shift+Tab goes back)"),
        key("↑ ↓  Enter", "Pick a row or a story, and open it"),
        key("← →", "Change chart range (or click 1d 5d 1m…)"),
        key("Ctrl+Click", "A watchlist ticker opens in a new tab"),
        key("Supply map", "↑↓ pick, ←→ side, Enter follow, Backspace back,"),
        key("", "Space tree, Ctrl+O filings"),
        key("Order book", "Asks red above, bids green below; ▲ bought, ▼ sold"),
        key("● ◌ ·", "Price is live, last known, or sample data"),
        key("q", "Quit (asks first)"),
    ];
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(t.accent))
        .style(Style::new().bg(t.raised))
        .title(" Help · press any key to close ".fg(t.title).bold());
    f.render_widget(Clear, area);
    let inner = block.inner(area);
    f.render_widget(block, area);
    if two {
        let [l, r] = Layout::horizontal([Constraint::Percentage(56), Constraint::Percentage(44)]).areas(inner);
        f.render_widget(Paragraph::new(cmds), l);
        f.render_widget(Paragraph::new(keys), r);
    } else {
        cmds.push(Line::raw(""));
        cmds.append(&mut keys);
        f.render_widget(Paragraph::new(cmds), inner);
    }
}

pub(crate) fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let w = w.min(area.width);
    let h = h.min(area.height);
    Rect { x: area.x + (area.width - w) / 2, y: area.y + (area.height - h) / 2, width: w, height: h }
}

/// The chart axis's way of writing a price: more decimals for currencies and metals.
fn price_label_for(symbol: &str) -> fn(f64) -> String {
    match fx::kind(symbol) {
        Some(fx::Kind::Currency) => |p| format!("{p:.d$}", d = fx::digits("EURUSD=X", p).unwrap_or(2)),
        Some(fx::Kind::Metal) => |p| format!("{p:.d$}", d = fx::digits("GC=F", p).unwrap_or(2)),
        None => format_price,
    }
}

/// A price as its market writes it: currencies and metals need more decimals than a share.
pub(crate) fn format_price_for(symbol: &str, p: f64) -> String {
    match fx::digits(symbol, p) {
        Some(d) => format!("{p:.d$}"),
        None => format_price(p),
    }
}

pub(crate) fn format_price(p: f64) -> String {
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
