//! The oil view: fuel stocks and strategic reserves on a map, with tanks.
//!
//! ```text
//!  Europe · Reserves · Stocks · In the ground   ● safe ● watch …   2026-09
//!  ┌──────────────── map ─────────────────┐ ┌── picked country ───────┐
//!  │  countries tinted by days of cover,   │ │ Croatia · critical      │
//!  │  a marker on each one                 │ │ Petrol ▕██████┆   ▏ 42d │
//!  │                                       │ │ US SPR ⣀⡠⠤⠒ 270 M bbl  │
//!  └───────────────────────────────────────┘ └─────────────────────────┘
//!   ╭──╮ ╭──╮ ╭──╮ ╭──╮   a tank per country, filled to its days of cover
//!   │▆▆│ │██│ │  │ │▂▂│   (Europe) or its barrels (the world maps)
//!   🇬🇧 25 🇭🇷 34 …   under each a flag
//! ```
//!
//! Where the terminal shows pictures (WezTerm), the map and tanks are drawn
//! as pixels; elsewhere with Braille dots and box drawing.

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;

use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Wrap};
use tiny_skia::{FillRule, Paint, PathBuilder, Stroke, Transform};

use super::{Theme, clip, mix};
use crate::app::{App, Load, Panel};
use crate::graphics::{Canvas, Slot, rgba};
use crate::oil::map::{self, View};
use crate::oil::{self, Country, Level, Report, Scope};

/// Width of the card on the right.
const SIDE: u16 = 40;
/// Rows for the row of tanks (tank and label).
const TANKS: u16 = 9;
/// Columns per tank in the row.
const TANK_W: u16 = 7;
/// Europe's tanks are full at this many days, so the 90-day line sits
/// three quarters of the way up.
const FULL_DAYS: f64 = 120.0;

pub fn title(app: &App) -> Line<'static> {
    let scope = app.oil.as_ref().map_or(Scope::Europe, |v| v.scope);
    Line::from(match scope {
        Scope::Europe => " Oil · days of fuel in stock, Europe ",
        Scope::Reserves => " Oil · strategic reserves around the world ",
        Scope::Stocks => " Oil · oil in storage around the world ",
        Scope::Ground => " Oil · proved reserves, oil still in the ground ",
    })
}

/// Each world map has its own colour: signal blue for reserves, amber for
/// oil in storage, copper for oil in the ground.
pub fn scope_color(t: &Theme, scope: Scope) -> Color {
    match scope {
        Scope::Europe | Scope::Reserves => t.accent,
        Scope::Stocks => STOCKS,
        Scope::Ground => t.ma_slow,
    }
}

/// Amber, as in the desktop app's --warn.
const STOCKS: Color = Color::Rgb(232, 176, 74);

/// A country's flag and name: "🇷🇺 Russia".
pub fn flagged(code: &str, name: &str) -> String {
    let f = oil::flag(code);
    if f.is_empty() { name.to_string() } else { format!("{f} {name}") }
}

pub fn level_color(t: &Theme, l: Level) -> Color {
    match l {
        Level::Safe => t.up,
        Level::Watch => t.ma_slow,
        Level::Warning => mix(t.ma_slow, t.down, 0.5),
        Level::Critical => t.down,
        Level::Unknown => t.dim,
    }
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(view) = app.oil.as_ref() else { return };
    // The macro strip on top: oil is its Energy page.
    let [strip_row, area] = Layout::vertical([Constraint::Length(1), Constraint::Min(3)]).areas(area);
    super::macro_view::strip(f, app, t, strip_row);
    let r = match app.oil_data.as_ref().map(|c| &c.state) {
        Some(Load::Ready(r)) => r,
        Some(Load::Failed(e)) => {
            let msg = vec![
                Line::styled("Couldn't load the oil figures.", Style::new().fg(t.down)),
                Line::styled(e.clone(), t.dim),
                Line::default(),
                Line::styled("Sontara asks again in 30 seconds.", t.dim),
            ];
            return f.render_widget(Paragraph::new(msg).wrap(Wrap { trim: true }), area);
        }
        _ => {
            let spin = app.anim.spinner(Instant::now());
            return f.render_widget(
                Line::styled(format!("{spin}Asking EuroOilWatch, UKOilWatch and World Oil Monitor…"), t.dim),
                area,
            );
        }
    };
    let scope = view.scope;
    let items = r.items(scope);
    let sel = view.sel.min(items.len().saturating_sub(1));
    let picked = items.get(sel).cloned().unwrap_or_default();

    let [head, body, tanks, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(6),
        Constraint::Length(if area.height >= 24 { TANKS } else { 0 }),
        Constraint::Length(1),
    ])
    .areas(area);
    draw_head(f, r, scope, t, head);
    let side_w = if body.width >= 100 { SIDE } else { 0 };
    let [map_area, _, side] =
        Layout::horizontal([Constraint::Min(20), Constraint::Length(side_w.min(1)), Constraint::Length(side_w)])
            .areas(body);
    draw_map(f, app, r, scope, &picked, t, map_area);
    if side_w > 0 {
        draw_side(f, app, r, scope, &picked, t, side);
    }
    if tanks.height > 0 {
        draw_tanks(f, app, r, scope, &items, sel, t, tanks);
    }
    draw_foot(f, app, r, t, foot);
}

fn draw_head(f: &mut Frame, r: &Report, scope: Scope, t: &Theme, area: Rect) {
    let chip = |on: bool, s: &str| {
        if on {
            Span::styled(format!(" {s} "), Style::new().fg(t.chip_fg).bg(t.chip_bg).bold())
        } else {
            Span::styled(format!(" {s} "), Style::new().fg(t.dim))
        }
    };
    let mut spans: Vec<Span> = Scope::ALL.iter().map(|s| chip(*s == scope, s.name())).collect();
    spans.push(Span::styled("  ←→  ", t.dim));
    let col = scope_color(t, scope);
    let legend = |text: &str| vec![Span::styled("● ", Style::new().fg(col)), Span::styled(text.to_string(), t.dim)];
    match scope {
        Scope::Reserves => spans.extend(legend("bubble: reserve size · government and agency stocks")),
        Scope::Stocks => spans.extend(legend("bubble: crude and fuels in storage · JODI, monthly")),
        Scope::Ground => spans.extend(legend("shade: proved reserves, oil still in the ground · EIA")),
        Scope::Europe => {}
    }
    if scope == Scope::Europe {
        for l in [Level::Safe, Level::Watch, Level::Warning, Level::Critical] {
            spans.push(Span::styled("● ", Style::new().fg(level_color(t, l))));
            spans.push(Span::styled(format!("{}  ", l.name()), t.dim));
        }
        if let Some(a) = &r.eu_average {
            spans.push(Span::styled(
                format!("EU average {}d petrol · {}d diesel · {}d jet", days(a.petrol), days(a.diesel), days(a.jet)),
                Style::new().fg(t.text),
            ));
        }
    }
    f.render_widget(Line::from(spans), area);
}

fn days(d: Option<f64>) -> String {
    d.map_or("–".into(), |d| format!("{d:.0}"))
}

// -------------------------------------------------------------------- map

/// The view for this scope, grown to fill `w` × `h` square units.
fn map_view(scope: Scope, w: f32, h: f32) -> View {
    let world = scope.world();
    if world { View::WORLD } else { View::EUROPE }.fit(w, h)
}

type Rasters = HashMap<(u16, u16, bool), std::rc::Rc<Vec<i16>>>;

/// What each Braille dot of a map this size covers: a country index, or
/// -1 for sea. Worked out once per size, since it takes a moment.
fn raster(w: u16, h: u16, scope: Scope) -> std::rc::Rc<Vec<i16>> {
    let world = scope.world();
    thread_local! {
        static CACHE: RefCell<Rasters> = RefCell::new(HashMap::new());
    }
    CACHE.with(|c| {
        if let Some(v) = c.borrow().get(&(w, h, world)) {
            return v.clone();
        }
        let (dw, dh) = (w as usize * 2, h as usize * 4);
        let v = map_view(scope, dw as f32, dh as f32);
        let wmap = map::world();
        let mut out = vec![-1i16; dw * dh];
        for y in 0..dh {
            for x in 0..dw {
                let (lon, lat) = v.unproject(x as f32 + 0.5, y as f32 + 0.5, dw as f32, dh as f32);
                if let Some(i) = wmap.at(lon, lat) {
                    out[y * dw + x] = i as i16;
                }
            }
        }
        let rc = std::rc::Rc::new(out);
        let mut cache = c.borrow_mut();
        if cache.len() > 8 {
            cache.clear();
        }
        cache.insert((w, h, world), rc.clone());
        rc
    })
}

/// The colour a country is tinted on the map, or None when it has nothing.
/// On the world maps the shade grows with the figure, so the big holders
/// stand out; a country with only a note gets a faint wash.
fn tint(r: &Report, scope: Scope, code: &str, t: &Theme) -> Option<Color> {
    if scope == Scope::Europe {
        return r.country(code).map(|c| level_color(t, c.level));
    }
    let col = scope_color(t, scope);
    match r.figure(scope, code) {
        Some(v) => Some(mix(mix(t.bg, t.dim, 0.3), col, (0.3 + 0.7 * (v / r.top(scope)).sqrt()) as f32)),
        None if r.note(code).is_some() => Some(mix(t.bg, t.dim, 0.55)),
        None => None,
    }
}

/// A bubble's radius, as a share of the map's height.
fn bubble(r: &Report, scope: Scope, mbbl: f64) -> f32 {
    (0.012 + 0.07 * (mbbl / r.top(scope)).sqrt()) as f32
}

#[allow(clippy::too_many_arguments)]
fn draw_map(f: &mut Frame, app: &App, r: &Report, scope: Scope, picked: &str, t: &Theme, area: Rect) {
    if area.width < 10 || area.height < 4 {
        return;
    }
    if let Some(mut cv) = app.gfx.canvas(area) {
        paint_map(&mut cv, r, scope, picked, t);
        app.gfx.show(Slot::OilMap, area, cv, f.buffer_mut());
        return;
    }
    let wmap = map::world();
    let dots = raster(area.width, area.height, scope);
    let dw = area.width as usize * 2;
    let buf = f.buffer_mut();
    // Braille dot bits, by (column, row) inside the cell.
    const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
    let land = mix(t.border, t.dim, 0.25);
    for cy in 0..area.height as usize {
        for cx in 0..area.width as usize {
            let mut bits = 0u8;
            let mut votes: Vec<(i16, u8)> = Vec::new();
            for (dx, col) in BITS.iter().enumerate() {
                for (dy, bit) in col.iter().enumerate() {
                    let i = dots[(cy * 4 + dy) * dw + cx * 2 + dx];
                    if i >= 0 {
                        bits |= bit;
                        match votes.iter_mut().find(|v| v.0 == i) {
                            Some(v) => v.1 += 1,
                            None => votes.push((i, 1)),
                        }
                    }
                }
            }
            if bits == 0 {
                continue;
            }
            let has_data = votes.iter().any(|(i, _)| tint(r, scope, &wmap.shapes[*i as usize].code, t).is_some());
            if !has_data {
                // Land without figures gets a lighter dot texture, so the
                // countries that have them stand out.
                bits &= if cy % 2 == 0 { 0b0101_0001 } else { 0b1000_1010 };
                if bits == 0 {
                    continue;
                }
            }
            // The cell takes the colour of a country with figures, if any.
            let colour = votes
                .iter()
                .filter_map(|(i, n)| {
                    let code = &wmap.shapes[*i as usize].code;
                    let c = tint(r, scope, code, t)?;
                    let c = if code == picked {
                        mix(c, Color::White, 0.25)
                    } else if scope.world() {
                        c
                    } else {
                        mix(t.bg, c, 0.55)
                    };
                    Some((*n, c))
                })
                .max_by_key(|(n, _)| *n)
                .map_or(land, |(_, c)| c);
            let ch = char::from_u32(0x2800 + bits as u32).unwrap_or(' ');
            let cell = &mut buf[(area.x + cx as u16, area.y + cy as u16)];
            cell.set_char(ch).set_fg(colour);
        }
    }
    markers_text(buf, r, scope, picked, t, area);
}

/// Markers and short labels ("HR 34d") over the Braille map, skipping
/// labels that would run into one already drawn.
fn markers_text(buf: &mut Buffer, r: &Report, scope: Scope, picked: &str, t: &Theme, area: Rect) {
    let v = map_view(scope, area.width as f32 * 2.0, area.height as f32 * 4.0);
    let wmap = map::world();
    let mut taken: Vec<Rect> = Vec::new();
    let mut put = |code: &str, label: String, colour: Color, first: bool| {
        let Some(s) = wmap.find(code) else { return };
        let (x, y) = v.project(s.marker.0, s.marker.1, area.width as f32, area.height as f32);
        if x < 0.0 || y < 0.0 || x >= area.width as f32 || y >= area.height as f32 {
            return;
        }
        let (cx, cy) = (area.x + x as u16, area.y + y as u16);
        let mark = if first { "◆" } else { "●" };
        let text = format!("{mark}{label}");
        let w = (text.chars().count() as u16).min(area.right().saturating_sub(cx));
        let rect = Rect::new(cx, cy, w, 1);
        let fits = first
            || !taken.iter().any(|o| o.intersects(Rect::new(rect.x.saturating_sub(1), rect.y, rect.width + 2, 1)));
        let style = Style::new().fg(colour);
        if fits {
            buf.set_stringn(cx, cy, &text, w as usize, if first { style.bold().bg(t.chip_bg) } else { style });
            taken.push(rect);
        } else if !taken.iter().any(|o| o.intersects(Rect::new(cx, cy, 1, 1))) {
            buf.set_stringn(cx, cy, mark, 1, style);
        }
    };
    // The picked one first, so its label always shows.
    let label = |code: &str| -> Option<(String, Color)> {
        if scope.world() {
            let v = r.figure(scope, code)?;
            return Some((format!("{code} {}", short(v)), scope_color(t, scope)));
        }
        let c = r.country(code)?;
        Some((format!("{code} {}", c.average_days.map_or("–".into(), |d| format!("{d:.0}d"))), level_color(t, c.level)))
    };
    if let Some((l, c)) = label(picked) {
        put(picked, l, mix(c, Color::White, 0.3), true);
    }
    // Labels for the biggest holders only, so the world maps stay readable.
    let codes = r.items(scope);
    for code in codes.iter().take(if scope.world() { 30 } else { 60 }).filter(|c| c.as_str() != picked) {
        if let Some((l, c)) = label(code) {
            put(code, l, c, false);
        }
    }
}

fn paint(c: tiny_skia::Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c);
    p.anti_alias = true;
    p
}

fn circle(
    cv: &mut Canvas,
    x: f32,
    y: f32,
    r: f32,
    fill: Option<tiny_skia::Color>,
    ring: Option<(tiny_skia::Color, f32)>,
) {
    let Some(path) = PathBuilder::from_circle(x, y, r.max(0.5)) else { return };
    if let Some(c) = fill {
        cv.pixmap.fill_path(&path, &paint(c), FillRule::Winding, Transform::identity(), None);
    }
    if let Some((c, w)) = ring {
        let s = Stroke { width: w * cv.scale, ..Stroke::default() };
        cv.pixmap.stroke_path(&path, &paint(c), &s, Transform::identity(), None);
    }
}

/// The map as a picture: countries filled by level, thin borders, markers.
fn paint_map(cv: &mut Canvas, r: &Report, scope: Scope, picked: &str, t: &Theme) {
    let world = scope.world();
    let (w, h) = (cv.width(), cv.height());
    let v = map_view(scope, w, h);
    let wmap = map::world();
    let land = rgba(mix(t.bg, t.dim, 0.3), 1.0);
    let border = rgba(t.bg, 0.9);
    let outline = Stroke { width: 0.7 * cv.scale, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
    // A faint graticule, every 10° in Europe and 30° on the world map.
    let step = if world { 30.0 } else { 10.0 };
    let grid = rgba(t.grid, 1.0);
    let mut lon = (v.west / step).ceil() * step;
    while lon < v.east {
        let (x, _) = v.project(lon, 0.0, w, h);
        cv.line((x, 0.0), (x, h), 1.0, grid, None);
        lon += step;
    }
    let mut lat = (v.south / step).ceil() * step;
    while lat < v.north {
        let (_, y) = v.project(0.0, lat, w, h);
        cv.line((0.0, y), (w, y), 1.0, grid, None);
        lat += step;
    }
    for s in &wmap.shapes {
        let b = s.bbox;
        let (x0, y1) = v.project(b[0], b[1], w, h);
        let (x1, y0) = v.project(b[2], b[3], w, h);
        if x1 < 0.0 || y1 < 0.0 || x0 > w || y0 > h {
            continue;
        }
        let mut pb = PathBuilder::new();
        for ring in &s.rings {
            for (i, &(lon, lat)) in ring.iter().enumerate() {
                let (x, y) = v.project(lon, lat, w, h);
                if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
            }
            pb.close();
        }
        let Some(path) = pb.finish() else { continue };
        let fill = match tint(r, scope, &s.code, t) {
            Some(c) if s.code == picked => rgba(mix(c, Color::White, 0.2), 0.95),
            Some(c) if world => rgba(c, 1.0),
            Some(c) => rgba(mix(t.bg, c, 0.55), 1.0),
            None => land,
        };
        cv.pixmap.fill_path(&path, &paint(fill), FillRule::EvenOdd, Transform::identity(), None);
        let edge = if s.code == picked { rgba(Color::White, 0.9) } else { border };
        let st = if s.code == picked { Stroke { width: 1.4 * cv.scale, ..outline.clone() } } else { outline.clone() };
        cv.pixmap.stroke_path(&path, &paint(edge), &st, Transform::identity(), None);
    }
    // Markers: bubbles for reserves and stocks, a ring on the picked
    // country in the ground, level dots in Europe.
    if matches!(scope, Scope::Reserves | Scope::Stocks) {
        let col = scope_color(t, scope);
        for code in r.items(scope) {
            let Some(mbbl) = r.figure(scope, &code) else { continue };
            let Some(s) = wmap.find(&code) else { continue };
            let (px, py) = v.project(s.marker.0, s.marker.1, w, h);
            let rad = bubble(r, scope, mbbl) * h;
            let on = code == picked;
            circle(
                cv,
                px,
                py,
                rad,
                Some(rgba(col, if on { 0.55 } else { 0.28 })),
                Some((rgba(col, 0.95), if on { 2.0 } else { 1.0 })),
            );
            circle(cv, px, py, 2.2 * cv.scale, Some(rgba(Color::White, 0.9)), None);
        }
    } else if scope == Scope::Ground {
        if let Some(s) = wmap.find(picked) {
            let (px, py) = v.project(s.marker.0, s.marker.1, w, h);
            circle(cv, px, py, 9.0 * cv.scale, None, Some((rgba(Color::White, 0.9), 1.5)));
            circle(cv, px, py, 2.6 * cv.scale, Some(rgba(Color::White, 0.95)), None);
        }
    } else {
        for c in &r.countries {
            let Some(s) = wmap.find(&c.code) else { continue };
            let (px, py) = v.project(s.marker.0, s.marker.1, w, h);
            let col = level_color(t, c.level);
            let on = c.code == picked;
            if on {
                circle(cv, px, py, 9.0 * cv.scale, Some(rgba(col, 0.25)), Some((rgba(Color::White, 0.9), 1.5)));
            }
            circle(cv, px, py, 3.6 * cv.scale, Some(rgba(col, 1.0)), Some((rgba(t.bg, 1.0), 1.2)));
        }
    }
}

// ------------------------------------------------------------------- side

/// A horizontal tank: filled to `share`, with a mark at `line`.
fn bar(share: f64, line: Option<f64>, width: usize, colour: Color, t: &Theme) -> Vec<Span<'static>> {
    const PART: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths = (share.clamp(0.0, 1.0) * width as f64 * 8.0).round() as usize;
    let mark = line.map(|l| ((l * width as f64).round() as usize).min(width.saturating_sub(1)));
    let mut out = vec![Span::styled("▕", Style::new().fg(t.dim))];
    for i in 0..width {
        let filled = eighths.saturating_sub(i * 8).min(8);
        let (ch, fg) = match filled {
            8 => ('█', colour),
            0 if mark == Some(i) => ('┆', t.dim),
            0 => ('·', t.border),
            n => (PART[n], colour),
        };
        out.push(Span::styled(ch.to_string(), Style::new().fg(fg).bg(t.grid)));
    }
    out.push(Span::styled("▏", Style::new().fg(t.dim)));
    out
}

/// Values as a Braille line `w` cells wide and `h` tall.
pub(super) fn spark(values: &[f64], w: usize, h: usize) -> Vec<String> {
    if values.len() < 2 || w == 0 || h == 0 {
        return vec![String::new(); h];
    }
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(*v), b.max(*v)));
    let span = (hi - lo).max(1e-9);
    let (dw, dh) = (w * 2, h * 4);
    let mut grid = vec![0u8; w * h];
    const BITS: [[u8; 4]; 2] = [[0x01, 0x02, 0x04, 0x40], [0x08, 0x10, 0x20, 0x80]];
    let mut last: Option<usize> = None;
    for x in 0..dw {
        let i = x * (values.len() - 1) / (dw - 1).max(1);
        let y = ((hi - values[i]) / span * (dh - 1) as f64).round() as usize;
        // Join to the last point so steep drops stay a line.
        let (a, b) = match last {
            Some(p) => (p.min(y), p.max(y)),
            None => (y, y),
        };
        for yy in a..=b {
            grid[(yy / 4) * w + x / 2] |= BITS[x % 2][yy % 4];
        }
        last = Some(y);
    }
    (0..h)
        .map(|r| grid[r * w..(r + 1) * w].iter().map(|b| char::from_u32(0x2800 + *b as u32).unwrap_or(' ')).collect())
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn draw_side(f: &mut Frame, app: &App, r: &Report, scope: Scope, picked: &str, t: &Theme, area: Rect) {
    let _ = app;
    let w = area.width.saturating_sub(1) as usize;
    let mut lines: Vec<Line> = Vec::new();
    let name = r
        .country(picked)
        .map(|c| c.name.clone())
        .or_else(|| r.reserve(picked).map(|x| x.country.clone()))
        .unwrap_or_else(|| map::world().name(picked).to_string());
    let mut head =
        vec![Span::styled(clip(&flagged(picked, &name), w.saturating_sub(14)), Style::new().fg(t.title).bold())];
    if let Some(c) = r.country(picked) {
        head.push(Span::raw("  "));
        head.push(Span::styled(
            format!(" {} ", c.level.name()),
            Style::new().fg(t.bg).bg(level_color(t, c.level)).bold(),
        ));
    }
    lines.push(Line::from(head));
    // Everything known about the country, this map's figure first.
    let order: [Scope; 4] = match scope {
        Scope::Europe => [Scope::Europe, Scope::Reserves, Scope::Stocks, Scope::Ground],
        Scope::Reserves => [Scope::Reserves, Scope::Stocks, Scope::Ground, Scope::Europe],
        Scope::Stocks => [Scope::Stocks, Scope::Reserves, Scope::Ground, Scope::Europe],
        Scope::Ground => [Scope::Ground, Scope::Reserves, Scope::Stocks, Scope::Europe],
    };
    for part in order {
        let more = match part {
            Scope::Europe => r.country(picked).map(|c| country_lines(c, w, t)),
            Scope::Reserves => r.reserve(picked).map(|x| reserve_lines(r, x, w, t)),
            Scope::Stocks => r.stock(picked).map(|x| stock_lines(r, x, w, t)),
            Scope::Ground => r.proved(picked).map(|x| ground_lines(r, x, w, t)),
        };
        if let Some(more) = more {
            if part != Scope::Europe {
                lines.push(Line::default());
            }
            lines.extend(more);
        }
    }
    if let Some(n) = r.note(picked) {
        lines.push(Line::default());
        // Wrapped by hand, so it can sit among the other lines.
        let mut row = String::new();
        let mut out = Vec::new();
        for word in n.text.split_whitespace() {
            if !row.is_empty() && row.chars().count() + 1 + word.chars().count() >= w {
                out.push(std::mem::take(&mut row));
            }
            if !row.is_empty() {
                row.push(' ');
            }
            row.push_str(word);
        }
        out.push(row);
        lines.extend(out.into_iter().map(|l| Line::styled(l, Style::new().fg(t.subtitle))));
    }
    if !r.knows(picked) {
        lines.push(Line::styled("No figures for this country.", t.dim));
    }
    if scope.world() || picked == "US" {
        if picked == "US"
            && let Some(us) = &r.us
        {
            lines.push(Line::default());
            lines.extend(us_lines(us, w, t));
        }
    } else if let Some(h) = &r.hub {
        lines.push(Line::default());
        lines.extend(hub_lines(h, w, t));
    }
    f.render_widget(Paragraph::new(lines), area.inner(ratatui::layout::Margin { horizontal: 1, vertical: 0 }));
}

/// Million barrels, short: 1.4k, 714, 82, 0.8.
fn short(mbbl: f64) -> String {
    if mbbl >= 1000.0 { format!("{:.1}k", mbbl / 1000.0).replace(".0k", "k") } else { oil::amount(mbbl) }
}

fn rank(items: &[String], code: &str) -> String {
    items.iter().position(|c| c == code).map_or(String::new(), |i| format!(" · #{}", i + 1))
}

fn reserve_lines(r: &Report, x: &oil::Reserve, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let col = scope_color(t, Scope::Reserves);
    let mut out = vec![Line::styled("Strategic reserve", Style::new().fg(t.subtitle).bold())];
    let mut l = vec![
        Span::styled(oil::amount(x.mbbl), Style::new().fg(t.text).bold()),
        Span::styled(" million barrels", t.dim),
    ];
    if let Some(d) = x.days_imports {
        l.push(Span::styled(format!(" · {d:.0} days of imports"), t.dim));
    }
    out.push(Line::from(l));
    let mut b = bar(x.mbbl / r.top(Scope::Reserves), None, w.saturating_sub(10), col, t);
    b.push(Span::styled(" of top", t.dim));
    out.push(Line::from(b));
    out.push(Line::styled(clip(&x.holder, w), t.dim));
    let est = if x.estimated { " · estimate" } else { "" };
    out.push(Line::styled(clip(&format!("{} · {}{est}", x.as_of, x.source), w), t.dim));
    out
}

fn stock_lines(r: &Report, x: &oil::Stock, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let col = scope_color(t, Scope::Stocks);
    let mut out = vec![Line::styled("Oil in storage", Style::new().fg(t.subtitle).bold())];
    out.push(Line::from(vec![
        Span::styled(oil::amount(x.total_mbbl()), Style::new().fg(t.text).bold()),
        Span::styled(format!(" million barrels{}", rank(&r.items(Scope::Stocks), &x.code)), t.dim),
    ]));
    let total = x.total_mbbl().max(1e-9);
    let bw = w.saturating_sub(18).max(6);
    for (label, v) in [("Crude", x.crude_kbbl), ("Fuels", x.products_kbbl)] {
        let mut l = vec![Span::styled(format!("{label:<7}"), Style::new().fg(t.text))];
        l.extend(bar(v.unwrap_or(0.0) / 1000.0 / total, None, bw, col, t));
        l.push(Span::styled(v.map_or("  not reported".into(), |v| format!(" {}", oil::amount(v / 1000.0))), t.dim));
        out.push(Line::from(l));
    }
    let vals: Vec<f64> = x.history.iter().map(|p| p.1).collect();
    if vals.len() >= 3 {
        let first = vals[0];
        let last = vals[vals.len() - 1];
        let ch = if first > 0.0 { (last / first - 1.0) * 100.0 } else { 0.0 };
        for (i, s) in spark(&vals, w.saturating_sub(9), 2).into_iter().enumerate() {
            let lab = match i {
                0 => Span::styled(format!(" {:>+5.1}%", ch), Style::new().fg(if ch >= 0.0 { t.up } else { t.down })),
                _ => Span::styled(format!(" {}m", vals.len()), t.dim),
            };
            out.push(Line::from(vec![Span::styled(s, Style::new().fg(col)), lab]));
        }
    }
    out.push(Line::styled(clip(&format!("{} · {}", x.month, oil::world_data::JODI_CREDIT), w), t.dim));
    out
}

fn ground_lines(r: &Report, x: &oil::Proved, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let col = scope_color(t, Scope::Ground);
    let mut out = vec![Line::styled("In the ground (proved)", Style::new().fg(t.subtitle).bold())];
    out.push(Line::from(vec![
        Span::styled(oil::amount(x.mbbl), Style::new().fg(t.text).bold()),
        Span::styled(format!(" million barrels{}", rank(&r.items(Scope::Ground), &x.code)), t.dim),
    ]));
    let mut b = bar(x.mbbl / r.top(Scope::Ground), None, w.saturating_sub(10), col, t);
    b.push(Span::styled(" of top", t.dim));
    out.push(Line::from(b));
    out.push(Line::styled(clip(&format!("{} · {}", x.year, oil::world_data::PROVED_CREDIT), w), t.dim));
    out
}

fn country_lines(c: &Country, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out = Vec::new();
    let avg = c.average_days.map_or("not reported".to_string(), |d| format!("{d:.1} days"));
    out.push(Line::from(vec![
        Span::styled("Average cover ", t.dim),
        Span::styled(avg, Style::new().fg(level_color(t, c.level)).bold()),
    ]));
    out.push(Line::styled(clip(&format!("{} · {}", c.period, short_source(&c.source)), w), t.dim));
    out.push(Line::default());
    let bw = w.saturating_sub(18).max(6);
    for fu in &c.fuels {
        let share = fu.days.map_or(0.0, |d| d / FULL_DAYS);
        let mut l = vec![Span::styled(format!("{:<11}", clip(&fu.label, 11)), Style::new().fg(t.text))];
        l.extend(bar(share, Some(oil::REFERENCE_DAYS / FULL_DAYS), bw, level_color(t, fu.level), t));
        l.push(Span::styled(
            fu.days.map_or("  –".into(), |d| format!(" {d:>3.0}d")),
            Style::new().fg(level_color(t, fu.level)),
        ));
        out.push(Line::from(l));
        if let (Some(s), Some(u)) = (fu.stock_kt, fu.use_kt) {
            out.push(Line::styled(
                format!("{:11}{} kt held · {} kt used a month", "", oil::amount(s), oil::amount(u))
                    .replace(" used a month", "/month"),
                Style::new().fg(mix(t.dim, t.bg, 0.3)),
            ));
        }
    }
    let note = if c.code == "GB" {
        "┆ 90-day IEA line (not the UK's legal test)"
    } else {
        "┆ 90-day line: the EU's minimum stock"
    };
    out.push(Line::styled(clip(note, w), t.dim));
    out
}

fn short_source(s: &str) -> String {
    s.split(" Table").next().unwrap_or(s).split(" nrg_").next().unwrap_or(s).to_string()
}

fn us_lines(us: &oil::Us, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![Line::styled("United States · SPR", Style::new().fg(t.subtitle).bold())];
    if let Some((date, v)) = us.spr.last() {
        let share = v / oil::SPR_CAPACITY_MBBL;
        out.push(Line::from(vec![
            Span::styled(format!("{v:.1}"), Style::new().fg(t.text).bold()),
            Span::styled(format!(" M bbl · {:.0}% full · {date}", share * 100.0), t.dim),
        ]));
        let mut b = bar(share, None, w.saturating_sub(12), t.accent, t);
        b.push(Span::styled(format!(" {:.0} cap", oil::SPR_CAPACITY_MBBL), t.dim));
        out.push(Line::from(b));
        let vals: Vec<f64> = us.spr.iter().map(|p| p.1).collect();
        let years = us.spr.len() / 52;
        for (i, s) in spark(&vals, w.saturating_sub(4), 3).into_iter().enumerate() {
            let lab = if i == 0 { format!("{years}y") } else { String::new() };
            out.push(Line::from(vec![
                Span::styled(s, Style::new().fg(t.accent)),
                Span::styled(format!(" {lab}"), t.dim),
            ]));
        }
    }
    if !us.commercial.is_empty() {
        out.push(Line::styled("Commercial stocks (EIA, weekly)", Style::new().fg(t.subtitle)));
        for wk in &us.commercial {
            let ch = wk.prev.map(|p| wk.value - p);
            let (arrow, col) = match ch {
                Some(c) if c > 0.0 => (format!("▲{c:.1}"), t.up),
                Some(c) if c < 0.0 => (format!("▼{:.1}", -c), t.down),
                _ => ("".into(), t.dim),
            };
            out.push(Line::from(vec![
                Span::styled(format!("{:<20}", clip(&wk.label, 20)), Style::new().fg(t.text)),
                Span::styled(format!("{:>7.1}", wk.value), Style::new().fg(t.text)),
                Span::styled(format!(" {arrow}"), Style::new().fg(col)),
            ]));
        }
    }
    out
}

fn hub_lines(h: &oil::Hub, w: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out = vec![
        Line::styled("ARA hub stocks", Style::new().fg(t.subtitle).bold()),
        Line::styled(clip(&format!("Amsterdam–Rotterdam–Antwerp · {}", h.week_ending), w), t.dim),
    ];
    for s in &h.stocks {
        let amount = s.tonnes.map_or("    –".into(), |x| format!("{:>5}", oil::amount(x / 1000.0)));
        let (arrow, col) = match (s.change_pct, s.direction.as_deref()) {
            (Some(c), _) if c > 0.0 => (format!("▲{c:.1}%"), t.up),
            (Some(c), _) if c < 0.0 => (format!("▼{:.1}%", -c), t.down),
            (None, Some("down")) => ("▼".into(), t.down),
            (None, Some("up")) => ("▲".into(), t.up),
            _ => (String::new(), t.dim),
        };
        out.push(Line::from(vec![
            Span::styled(format!("{:<10}", clip(&s.product, 10)), Style::new().fg(t.text)),
            Span::styled(amount, Style::new().fg(t.text)),
            Span::styled(" kt ", t.dim),
            Span::styled(arrow, Style::new().fg(col)),
        ]));
        if let Some(n) = &s.note {
            out.push(Line::styled(clip(&format!("{:10}{n}", ""), w), Style::new().fg(mix(t.dim, t.bg, 0.3))));
        }
    }
    out
}

// ------------------------------------------------------------------ tanks

/// One tank's fill (0–1), the reference line (if any), its colour and label.
fn tank_of(r: &Report, scope: Scope, code: &str, t: &Theme) -> (f64, Option<f64>, Color, String) {
    let flag = oil::flag(code);
    let tag = if flag.is_empty() { code.to_string() } else { flag };
    if scope.world() {
        return match r.figure(scope, code) {
            Some(v) => (v / r.top(scope), None, scope_color(t, scope), format!("{tag} {}", short(v))),
            None => (0.0, None, t.dim, format!("{tag} –")),
        };
    }
    match r.country(code) {
        Some(c) => (
            c.average_days.map_or(0.0, |d| d / FULL_DAYS),
            Some(oil::REFERENCE_DAYS / FULL_DAYS),
            level_color(t, c.level),
            format!("{tag} {}", c.average_days.map_or("–".into(), |d| format!("{d:.0}"))),
        ),
        None => (0.0, None, t.dim, tag),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_tanks(f: &mut Frame, app: &App, r: &Report, scope: Scope, items: &[String], sel: usize, t: &Theme, area: Rect) {
    let per_row = (area.width / TANK_W).max(1) as usize;
    // Keep the picked tank in view.
    let first = sel.saturating_sub(per_row / 2).min(items.len().saturating_sub(per_row));
    let shown = &items[first..(first + per_row).min(items.len())];
    let [tanks, labels] = Layout::vertical([Constraint::Length(area.height - 1), Constraint::Length(1)]).areas(area);
    let pixels = app.gfx.canvas(tanks);
    let buf_area = tanks;
    if let Some(mut cv) = pixels {
        let cw = cv.width() / tanks.width as f32;
        let ch = cv.height();
        for (i, code) in shown.iter().enumerate() {
            let (fill, line, col, _) = tank_of(r, scope, code, t);
            let x = i as f32 * TANK_W as f32 * cw;
            paint_tank(
                &mut cv,
                x + cw * 0.9,
                4.0,
                TANK_W as f32 * cw - cw * 1.8,
                ch - 8.0,
                fill,
                line,
                col,
                code == &items[sel],
                t,
            );
        }
        app.gfx.show(Slot::OilTanks, buf_area, cv, f.buffer_mut());
    } else {
        let buf = f.buffer_mut();
        for (i, code) in shown.iter().enumerate() {
            let (fill, line, col, _) = tank_of(r, scope, code, t);
            let x = tanks.x + i as u16 * TANK_W + 1;
            text_tank(buf, Rect::new(x, tanks.y, TANK_W - 2, tanks.height), fill, line, col, code == &items[sel], t);
        }
    }
    let buf = f.buffer_mut();
    for (i, code) in shown.iter().enumerate() {
        let (_, _, col, label) = tank_of(r, scope, code, t);
        let on = code == &items[sel];
        let x = labels.x + i as u16 * TANK_W;
        let style = if on { Style::new().fg(t.chip_fg).bg(t.chip_bg).bold() } else { Style::new().fg(col) };
        let text = format!("{:^w$}", clip(&label, TANK_W as usize), w = TANK_W as usize);
        buf.set_stringn(x, labels.y, text, TANK_W as usize, style);
    }
}

/// A tank in box drawing: rounded lid, eighth-blocks for the oil level,
/// a dotted line for the reference.
#[allow(clippy::too_many_arguments)]
fn text_tank(buf: &mut Buffer, a: Rect, fill: f64, line: Option<f64>, col: Color, on: bool, t: &Theme) {
    if a.height < 3 || a.width < 3 {
        return;
    }
    let edge = Style::new().fg(if on { Color::White } else { mix(t.border, t.dim, 0.5) });
    let inner_h = (a.height - 2) as usize;
    let inner_w = (a.width - 2) as usize;
    buf.set_string(a.x, a.y, format!("╭{}╮", "─".repeat(inner_w)), edge);
    buf.set_string(a.x, a.bottom() - 1, format!("╰{}╯", "─".repeat(inner_w)), edge);
    const LEVEL: [char; 9] = [' ', '▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let eighths = (fill.clamp(0.0, 1.0) * inner_h as f64 * 8.0).round() as usize;
    let mark = line.map(|l| inner_h - 1 - ((l * inner_h as f64) as usize).min(inner_h - 1));
    for row in 0..inner_h {
        let y = a.y + 1 + row as u16;
        buf.set_string(a.x, y, "│", edge);
        buf.set_string(a.right() - 1, y, "│", edge);
        let from_bottom = inner_h - 1 - row;
        let n = eighths.saturating_sub(from_bottom * 8).min(8);
        let (ch, fg) = if n == 0 && mark == Some(row) { ('┄', t.dim) } else { (LEVEL[n], col) };
        let s = ch.to_string().repeat(inner_w);
        buf.set_string(a.x + 1, y, s, Style::new().fg(fg).bg(t.grid));
    }
}

/// A tank as a picture: a cylinder with an oval lid, oil with a lit
/// surface, and a dashed reference line.
#[allow(clippy::too_many_arguments)]
fn paint_tank(
    cv: &mut Canvas,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    fill: f64,
    line: Option<f64>,
    col: Color,
    on: bool,
    t: &Theme,
) {
    let ry = (w * 0.16).min(h * 0.08);
    let body_top = y + ry;
    let body_bot = y + h - ry;
    let body_h = body_bot - body_top;
    let shell = |top: f32, bot: f32| {
        let mut pb = PathBuilder::new();
        pb.move_to(x, top);
        pb.line_to(x, bot);
        pb.quad_to(x + w / 2.0, bot + 2.0 * ry, x + w, bot);
        pb.line_to(x + w, top);
        pb.quad_to(x + w / 2.0, top + 2.0 * ry, x, top);
        pb.close();
        pb.finish()
    };
    let oval = |cy: f32| {
        let r = tiny_skia::Rect::from_xywh(x, cy - ry, w, 2.0 * ry)?;
        PathBuilder::from_oval(r)
    };
    let id = Transform::identity();
    // The empty tank.
    if let Some(p) = shell(body_top, body_bot) {
        cv.pixmap.fill_path(&p, &paint(rgba(t.grid, 1.0)), FillRule::Winding, id, None);
    }
    // The oil, with a lighter surface on top.
    let level = body_bot - body_h * fill.clamp(0.0, 1.0) as f32;
    if fill > 0.0 {
        if let Some(p) = shell(level, body_bot) {
            let dark = mix(col, t.bg, 0.45);
            let grad = tiny_skia::LinearGradient::new(
                tiny_skia::Point::from_xy(x, 0.0),
                tiny_skia::Point::from_xy(x + w, 0.0),
                vec![
                    tiny_skia::GradientStop::new(0.0, rgba(dark, 1.0)),
                    tiny_skia::GradientStop::new(0.35, rgba(col, 1.0)),
                    tiny_skia::GradientStop::new(1.0, rgba(dark, 1.0)),
                ],
                tiny_skia::SpreadMode::Pad,
                id,
            );
            let pt = match grad {
                Some(shader) => Paint { shader, anti_alias: true, ..Paint::default() },
                None => paint(rgba(col, 1.0)),
            };
            cv.pixmap.fill_path(&p, &pt, FillRule::Winding, id, None);
        }
        if let Some(p) = oval(level) {
            cv.pixmap.fill_path(&p, &paint(rgba(mix(col, Color::White, 0.35), 1.0)), FillRule::Winding, id, None);
        }
    }
    if let Some(l) = line {
        let ly = body_bot - body_h * l as f32;
        cv.line((x + 2.0, ly), (x + w - 2.0, ly), 1.0, rgba(t.text, 0.55), Some((3.0, 3.0)));
    }
    // The shell and the lid.
    let edge = if on { rgba(Color::White, 0.95) } else { rgba(mix(t.border, t.dim, 0.5), 1.0) };
    let st = Stroke { width: if on { 1.6 } else { 1.0 } * cv.scale, ..Stroke::default() };
    if let Some(p) = shell(body_top, body_bot) {
        cv.pixmap.stroke_path(&p, &paint(edge), &st, id, None);
    }
    if let Some(p) = oval(body_top) {
        cv.pixmap.fill_path(&p, &paint(rgba(mix(t.bg, t.border, 0.6), 1.0)), FillRule::Winding, id, None);
        cv.pixmap.stroke_path(&p, &paint(edge), &st, id, None);
    }
}

fn draw_foot(f: &mut Frame, app: &App, r: &Report, t: &Theme, area: Rect) {
    let focused = app.focus == Panel::Oil;
    let mut spans = Vec::new();
    if focused {
        spans.push(Span::styled("↑↓ country  ←→ map  Esc close  ", t.dim));
    }
    match r.problems.first() {
        Some(p) => spans.push(Span::styled(p.clone(), Style::new().fg(t.ma_slow))),
        None => spans.push(Span::styled(format!("Data: {}", oil::CREDITS), Style::new().fg(mix(t.dim, t.bg, 0.2)))),
    }
    f.render_widget(Line::from(spans), area);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spark_draws_a_joined_line() {
        let s = spark(&[1.0, 2.0, 3.0, 2.0, 1.0], 4, 2);
        assert_eq!(s.len(), 2);
        assert!(s.iter().all(|l| l.chars().count() == 4));
        assert!(s.concat().chars().any(|c| c != '\u{2800}'));
    }
}
