//! The parts of the screen around the panels, made to feel like a web
//! app: the top bar with tabs and a search box, the command palette, the
//! right-click menus, the dimmed backdrop behind popups, the message that
//! slides in on the status bar, and the fade between tabs.
//!
//! A child of `ui`, so it shares its theme. Everything clickable is
//! recorded in `app.hits` as it is drawn, so the mouse always matches
//! what is on screen.

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Position, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::Line;
use ratatui::widgets::{Block, BorderType, Clear};
use std::time::{Duration, Instant};

use super::{Theme, mix};
use crate::anim::ease_out_cubic;
use crate::app::{App, Hit};
use crate::palette::{self, Item};

/// How long the fade between tabs takes.
pub const TAB_FADE: Duration = Duration::from_millis(200);
/// How long the palette takes to slide down.
pub const PALETTE_IN: Duration = Duration::from_millis(160);
/// How long a message shows as a highlighted chip on the status bar,
/// before it settles into plain text.
pub const TOAST: Duration = Duration::from_millis(4000);
const TOAST_IN: Duration = Duration::from_millis(260);
const TOAST_OUT: Duration = Duration::from_millis(700);

/// True while a transition here is moving, so the screen redraws often.
pub fn moving(app: &App, now: Instant) -> bool {
    if !app.anim.on {
        return false;
    }
    let age = |at: Instant| now.saturating_duration_since(at);
    let toast = age(app.status.at);
    age(app.tab_at) < TAB_FADE
        || (app.typing && age(app.palette_at) < PALETTE_IN)
        || toast < TOAST_IN
        || (toast > TOAST - TOAST_OUT && toast < TOAST)
}

fn hovered(app: &App, r: Rect) -> bool {
    app.hover.is_some_and(|p| r.contains(p))
}

fn put(buf: &mut Buffer, x: u16, y: u16, text: &str, style: Style, right: u16) -> u16 {
    let mut x = x;
    for ch in text.chars() {
        if x >= right {
            break;
        }
        buf[(x, y)].set_char(ch).set_style(style);
        x += 1;
    }
    x
}

/// Shortens `s` to `max` characters with an ellipsis.
fn fit(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    if max <= 1 {
        return "…".chars().take(max).collect();
    }
    s.chars().take(max - 1).collect::<String>() + "…"
}

/// The top bar: the logo, the tabs, a + button, the search box and the
/// clock, on one line.
pub fn draw_top_bar(f: &mut Frame, app: &mut App, t: &Theme, area: Rect) {
    let buf = f.buffer_mut();
    let right_edge = area.right();
    for x in area.left()..right_edge {
        buf[(x, area.y)].set_char(' ').set_style(Style::new().bg(t.window));
    }
    let y = area.y;
    let bar = Style::new().bg(t.window);

    // The logo: the level mark (a tank, part full) and the wordmark.
    let mut x = area.x + 1;
    x = put(buf, x, y, "◒", bar.fg(t.accent), right_edge);
    if area.width >= 50 {
        x = put(buf, x + 1, y, "sontara", bar.fg(t.text), right_edge);
    }
    x += 2;

    // The right side, laid out first so the tabs know how much room is left.
    let clock = chrono::Local::now().format("%H:%M:%S").to_string();
    let show_clock = area.width >= 70;
    let search_label = if area.width >= 150 {
        " ⌕  Search tickers, tabs, commands     Ctrl K "
    } else if area.width >= 110 {
        " ⌕  Search     Ctrl K "
    } else {
        " ⌕ "
    };
    let search_w = search_label.chars().count() as u16;
    let clock_w = if show_clock { clock.chars().count() as u16 + 2 } else { 0 };
    let right_w = search_w + clock_w + 1;
    let tabs_end = right_edge.saturating_sub(right_w + 1);

    // Tabs, then the + button.
    let n = app.tabs.len();
    let titles: Vec<String> = (0..n).map(|i| app.tab_title(i)).collect();
    let changes: Vec<Option<f64>> = (0..n)
        .map(|i| {
            app.tab_ticker(i)
                .map(|tk| app.price(&tk))
                .filter(|p| p.badge != crate::app::Badge::Sample)
                .map(|p| p.change_pct)
        })
        .collect();
    let caps = app.round_tabs;
    let cap_w: u16 = if caps { 2 } else { 0 };
    // Each tab: " title  +1.2%  × " plus the rounded ends.
    let change_text = |c: Option<f64>| c.map(|c| format!(" {c:+.1}%")).unwrap_or_default();
    let natural: Vec<u16> = (0..n)
        .map(|i| (titles[i].chars().count() + change_text(changes[i]).chars().count()) as u16 + 4 + cap_w)
        .collect();
    let room = tabs_end.saturating_sub(x).saturating_sub(4);
    let total: u16 = natural.iter().map(|w| w + 1).sum();
    // Too many to fit: titles shrink evenly; past that, tabs far from the
    // active one are left off (‹ › show how many).
    let max_title = if total <= room {
        usize::MAX
    } else {
        let per = (room / n.max(1) as u16).saturating_sub(5 + cap_w) as usize;
        per.max(4)
    };
    let width_of = |i: usize| -> u16 {
        let title = fit(&titles[i], max_title).chars().count();
        let change = if max_title == usize::MAX { change_text(changes[i]).chars().count() } else { 0 };
        (title + change) as u16 + 4 + cap_w + 1
    };
    let (mut first, mut last) = (app.active, app.active);
    let mut used = width_of(app.active);
    loop {
        let mut grew = false;
        if last + 1 < n && used + width_of(last + 1) + 2 <= room {
            last += 1;
            used += width_of(last);
            grew = true;
        }
        if first > 0 && used + width_of(first - 1) + 2 <= room {
            first -= 1;
            used += width_of(first);
            grew = true;
        }
        if !grew {
            break;
        }
    }
    let now = Instant::now();
    if first > 0 {
        x = put(buf, x, y, &format!("‹{first} "), bar.fg(t.dim), tabs_end);
    }
    for i in first..=last {
        let active = i == app.active;
        let w = width_of(i) - 1;
        let rect = Rect::new(x, y, w.min(tabs_end.saturating_sub(x)), 1);
        if rect.width == 0 {
            break;
        }
        let hover = hovered(app, rect);
        let fill = if active {
            // The active tab's colour comes up as the tab fades in.
            mix(t.raised, t.chip_bg, app.anim.since(app.tab_at, TAB_FADE, now))
        } else if hover || app.drag == Some(i) {
            t.raised
        } else {
            t.window
        };
        let pill = Style::new().bg(fill);
        let mut cx = x;
        if caps {
            cx = put(buf, cx, y, "\u{e0b6}", Style::new().fg(fill).bg(t.window), right_edge);
        }
        let title_style = if active {
            pill.fg(t.chip_fg).add_modifier(Modifier::BOLD)
        } else {
            pill.fg(if hover { t.text } else { t.subtitle })
        };
        cx = put(buf, cx, y, " ", pill, right_edge);
        cx = put(buf, cx, y, &fit(&titles[i], max_title), title_style, right_edge);
        if max_title == usize::MAX
            && let Some(c) = changes[i]
        {
            let color = if c >= 0.0 { t.up } else { t.down };
            cx = put(buf, cx, y, &change_text(Some(c)), pill.fg(color), right_edge);
        }
        cx = put(buf, cx, y, " ", pill, right_edge);
        // The close button shows on the active and the hovered tab.
        let close = Rect::new(cx, y, 1, 1);
        let close_style = if hovered(app, close) {
            pill.fg(t.down).add_modifier(Modifier::BOLD)
        } else if active || hover {
            pill.fg(t.dim)
        } else {
            pill.fg(fill)
        };
        cx = put(buf, cx, y, "×", close_style, right_edge);
        cx = put(buf, cx, y, " ", pill, right_edge);
        if caps {
            put(buf, cx, y, "\u{e0b4}", Style::new().fg(fill).bg(t.window), right_edge);
        }
        app.hits.push((rect, Hit::Tab(i)));
        if active || hover {
            app.hits.push((close, Hit::TabClose(i)));
        }
        x += w + 1;
    }
    if last + 1 < n {
        x = put(buf, x, y, &format!("{}›", n - last - 1), bar.fg(t.dim), tabs_end);
        x += 1;
    }
    let plus = Rect::new(x, y, 3, 1);
    if plus.right() <= tabs_end + 3 {
        let style = if hovered(app, plus) { Style::new().bg(t.raised).fg(t.text) } else { bar.fg(t.dim) };
        put(buf, x, y, " + ", style.add_modifier(Modifier::BOLD), right_edge);
        app.hits.push((plus, Hit::NewTab));
    }

    // The search box and the clock.
    let sx = right_edge.saturating_sub(right_w);
    let search = Rect::new(sx, y, search_w, 1);
    let style = Style::new().bg(if hovered(app, search) || app.typing { t.chip_bg } else { t.raised });
    let mut cx = sx;
    for (i, part) in search_label.split("  ").enumerate() {
        let st = match i {
            0 => style.fg(t.accent),
            1 if search_w > 20 && !part.trim().starts_with("Ctrl") => style.fg(t.dim),
            _ => style.fg(t.subtitle),
        };
        if i > 0 {
            cx = put(buf, cx, y, "  ", style, right_edge);
        }
        cx = put(buf, cx, y, part, st, right_edge);
    }
    app.hits.push((search, Hit::Search));
    if show_clock {
        put(buf, sx + search_w + 2, y, &clock, bar.fg(t.dim), right_edge);
    }
}

/// Dims everything already drawn, behind a popup. `p` (0 to 1) is how far
/// the dimming has come in.
pub fn backdrop(buf: &mut Buffer, t: &Theme, p: f32) {
    let shade = mix(t.window, Color::Rgb(0, 0, 0), 0.4);
    let area = buf.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let c = &mut buf[(x, y)];
            let bg = if c.bg == Color::Reset { t.window } else { c.bg };
            let fg = if c.fg == Color::Reset { t.text } else { c.fg };
            c.bg = mix(bg, shade, 0.6 * p);
            c.fg = mix(fg, shade, 0.7 * p);
        }
    }
}

/// The fade between tabs: the body comes up from the window colour.
pub fn fade_in(buf: &mut Buffer, t: &Theme, area: Rect, p: f32) {
    if p >= 1.0 {
        return;
    }
    let area = area.intersection(buf.area);
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let c = &mut buf[(x, y)];
            let bg = if c.bg == Color::Reset { t.window } else { c.bg };
            let fg = if c.fg == Color::Reset { t.text } else { c.fg };
            c.fg = mix(bg, fg, p);
            c.bg = mix(t.window, bg, p);
        }
    }
}

/// Where the palette goes: near the top, centred, like a web app's.
pub fn palette_rect(screen: Rect) -> Rect {
    let w = screen.width.saturating_sub(4).min(92);
    let h = screen.height.saturating_sub(4).min(26);
    Rect {
        x: screen.x + (screen.width - w) / 2,
        y: screen.y + 2.min(screen.height.saturating_sub(h)),
        width: w,
        height: h,
    }
}

/// One line of the palette's list: a group heading or a row.
enum Row {
    Heading(&'static str),
    Item(usize),
}

pub fn draw_palette(f: &mut Frame, app: &mut App, t: &Theme) {
    let screen = f.area();
    let full = palette_rect(screen);
    if full.width < 20 || full.height < 6 {
        return;
    }
    let now = Instant::now();
    let p = app.anim.since(app.palette_at, PALETTE_IN, now);
    let items = palette::items(app, &app.input);
    let sel = app.palette_sel.min(items.len().saturating_sub(1));

    let mut rows = Vec::new();
    let mut group = "";
    for (i, it) in items.iter().enumerate() {
        if it.group != group {
            group = it.group;
            rows.push(Row::Heading(group));
        }
        rows.push(Row::Item(i));
    }
    // Box: border, search line, rule, list, rule, key hints, border.
    let list_h = (full.height - 6).min(rows.len().max(1) as u16);
    let height = list_h + 6;
    let slide = ((1.0 - p) * 2.0).round() as u16;
    let area = Rect { y: full.y.saturating_sub(slide).max(screen.y), height, ..full };
    app.palette_rect = Some(area);

    let surface = t.raised;
    let base = Style::new().bg(surface).fg(t.text);
    f.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(base.fg(mix(t.border, t.accent, 0.5 * p)))
        .style(base);
    let inner = block.inner(area);
    f.render_widget(block, area);
    let buf = f.buffer_mut();
    let right = inner.right();

    // The search line.
    let y = inner.y;
    let mut x = put(buf, inner.x + 1, y, "⌕  ", base.fg(t.accent), right);
    if app.input.is_empty() {
        let hint = if app.tabs.len() > 1 || !app.closed.is_empty() {
            "Type a ticker, a tab, an action or a command"
        } else {
            "Type a ticker or a command, or pick from the list"
        };
        put(buf, x, y, hint, base.fg(t.dim), right.saturating_sub(6));
        f.set_cursor_position((x, y));
    } else {
        let shown = fit(&app.input, (right.saturating_sub(x + 8)) as usize);
        x = put(f.buffer_mut(), x, y, &shown, base.fg(t.text), right);
        f.set_cursor_position((x, y));
    }
    let buf = f.buffer_mut();
    put(buf, right.saturating_sub(5), y, " Esc ", Style::new().bg(t.chip_bg).fg(t.chip_fg), right);
    for (yy, ch) in [(inner.y + 1, '─'), (inner.bottom().saturating_sub(2), '─')] {
        for xx in inner.left()..inner.right() {
            buf[(xx, yy)].set_char(ch).set_style(base.fg(t.border));
        }
    }

    // The list, scrolled so the highlighted row shows.
    let sel_row = rows.iter().position(|r| matches!(r, Row::Item(i) if *i == sel)).unwrap_or(0);
    let top = (sel_row + 1).saturating_sub(list_h as usize);
    // Keep its heading in view when scrolled to the top of a group.
    let top = if top > 0 && matches!(rows.get(top.saturating_sub(1)), Some(Row::Heading(_))) && sel_row == top {
        top - 1
    } else {
        top
    };
    let list_y = inner.y + 2;
    if items.is_empty() {
        let msg = if app.input.trim().is_empty() { "" } else { "Nothing matches. Enter runs it as a command." };
        put(buf, inner.x + 2, list_y, msg, base.fg(t.dim), right);
    }
    for (row_i, row) in rows.iter().enumerate().skip(top).take(list_h as usize) {
        let ry = list_y + (row_i - top) as u16;
        match row {
            Row::Heading(name) => {
                put(buf, inner.x + 2, ry, &name.to_uppercase(), base.fg(t.dim).add_modifier(Modifier::BOLD), right);
            }
            Row::Item(i) => {
                let r = Rect::new(inner.x, ry, inner.width, 1);
                draw_item(buf, t, &items[*i], r, *i == sel, surface);
                app.hits.push((r, Hit::Row(*i)));
            }
        }
    }

    // Key hints.
    let hy = inner.bottom().saturating_sub(1);
    let mut hx = inner.x + 1;
    let shift_enter = items.get(sel).is_some_and(|it| it.new_tab.is_some());
    let mut hints = vec![("↑↓", "Move"), ("↵", "Open")];
    if shift_enter {
        hints.push(("⇧↵", "New tab"));
    }
    hints.extend([("Tab", "Fill in"), ("Esc", "Close")]);
    for (k, v) in hints {
        hx = put(buf, hx, hy, &format!(" {k} "), Style::new().bg(t.chip_bg).fg(t.chip_fg), right);
        hx = put(buf, hx, hy, &format!(" {v}  "), base.fg(t.dim), right);
    }
}

/// One row of the palette or a menu: icon, label, and a hint on the right.
fn draw_item(buf: &mut Buffer, t: &Theme, it: &Item, r: Rect, selected: bool, surface: Color) {
    let bg = if selected { t.chip_bg } else { surface };
    let base = Style::new().bg(bg);
    for x in r.left()..r.right() {
        buf[(x, r.y)].set_char(' ').set_style(base);
    }
    let right = r.right();
    put(buf, r.x, r.y, if selected { "▌" } else { " " }, base.fg(t.accent), right);
    let mut x = put(buf, r.x + 2, r.y, it.icon, base.fg(if selected { t.accent } else { t.dim }), right);
    let hint_w = it.hint.chars().count() as u16;
    let label_room = r.width.saturating_sub(7 + hint_w.min(r.width / 2)) as usize;
    x = put(buf, x + 2, r.y, &fit(&it.label, label_room), base.fg(if selected { t.text } else { t.subtitle }), right);
    let _ = x;
    if !it.hint.is_empty() && r.width > 30 {
        let hint = fit(&it.hint, (r.width / 2) as usize);
        let hx = right.saturating_sub(hint.chars().count() as u16 + 2);
        let color = match it.change {
            Some(c) if c >= 0.0 => t.up,
            Some(_) => t.down,
            None => t.dim,
        };
        put(buf, hx, r.y, &hint, base.fg(color), right);
    }
}

/// A right-click menu, opened where the mouse was.
pub fn draw_menu(f: &mut Frame, app: &mut App, t: &Theme) {
    let Some(menu) = &app.menu else { return };
    let screen = f.area();
    let w = menu
        .items
        .iter()
        .map(|it| it.label.chars().count() + it.hint.chars().count() + 10)
        .max()
        .unwrap_or(20)
        .clamp(20, 48) as u16;
    let h = menu.items.len() as u16 + 2;
    let x = menu.at.x.min(screen.right().saturating_sub(w));
    let y = if menu.at.y + 1 + h <= screen.bottom() { menu.at.y + 1 } else { menu.at.y.saturating_sub(h) };
    let area = Rect::new(x, y, w.min(screen.width), h.min(screen.height));
    let surface = t.raised;
    f.render_widget(Clear, area);
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(t.border).bg(surface))
        .style(Style::new().bg(surface));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let items = menu.items.clone();
    let sel = menu.sel;
    let buf = f.buffer_mut();
    let mut hits = Vec::new();
    for (i, it) in items.iter().enumerate().take(inner.height as usize) {
        let r = Rect::new(inner.x, inner.y + i as u16, inner.width, 1);
        draw_item(buf, t, it, r, i == sel, surface);
        hits.push((r, Hit::Row(i)));
    }
    app.hits.extend(hits);
}

/// The status bar's message. A new one slides in as a highlighted chip,
/// stays a few seconds, then settles into plain text.
pub fn status_message(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let now = Instant::now();
    let age = now.saturating_duration_since(app.status.at);
    let text = app.status.text.as_str();
    let plain = if app.status.is_error { Style::new().fg(t.down).bold() } else { Style::new().fg(t.dim) };
    if !app.anim.on || age >= TOAST || text.is_empty() {
        return f.render_widget(Line::styled(format!(" {text}"), plain), area);
    }
    let slide = ease_out_cubic((age.as_secs_f32() / TOAST_IN.as_secs_f32()).min(1.0));
    let out = ((age.as_secs_f32() - (TOAST - TOAST_OUT).as_secs_f32()) / TOAST_OUT.as_secs_f32()).clamp(0.0, 1.0);
    let (chip, icon, icon_color) = if app.status.is_error {
        (mix(t.window, t.flash_down, 0.8), "!", t.down)
    } else {
        (t.chip_bg, "●", t.accent)
    };
    let bg = mix(chip, t.window, out);
    let fg = mix(t.text, plain.fg.unwrap_or(t.dim), out);
    let msg = format!(" {icon} {} ", fit(text, area.width.saturating_sub(6) as usize));
    let w = (msg.chars().count() as u16).min(area.width.saturating_sub(2));
    // Slides in from the left, a few cells.
    let x = area.x + 1 + ((1.0 - slide) * 6.0) as u16;
    let buf = f.buffer_mut();
    let right = area.right();
    for (cx, (i, ch)) in (x..right).zip(msg.chars().take(w as usize).enumerate()) {
        let color = if i == 1 { mix(icon_color, fg, out) } else { fg };
        let c = &mut buf[(cx, area.y)];
        c.set_char(ch).set_style(Style::new().fg(mix(t.window, color, slide)).bg(mix(t.window, bg, slide)));
    }
}

/// Paints the window colour under everything, so the gaps between panels
/// match whatever the terminal's own background is.
pub fn paint_window(buf: &mut Buffer, t: &Theme) {
    let area = buf.area;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buf[(x, y)].set_style(Style::new().bg(t.window));
        }
    }
}

/// Is the mouse over `area`?
pub fn is_hovered(app: &App, area: Rect) -> bool {
    hovered(app, area)
}

/// The row of `area` the mouse is on, if any.
pub fn hover_row(app: &App, area: Rect) -> Option<u16> {
    app.hover.filter(|p| area.contains(Position::new(p.x, p.y))).map(|p| p.y - area.y)
}
