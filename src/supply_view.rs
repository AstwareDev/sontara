//! Drawing the supply chain map (a child of `ui`, so it shares its theme).
//!
//! Map view: suppliers on the left, the company in the middle, customers
//! on the right, joined by box-drawing lines that show the direction goods
//! flow. Tree view: the whole chain, several steps up and down.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph, Wrap};

use super::{Theme, clip, format_price};
use crate::app::{App, Badge, Load, Panel};
use crate::graphics::{Slot, rgba};
use crate::supply::{Company, Confidence, Edge, Graph, Sector, Strength};

pub fn title(app: &App, t: &Theme) -> Line<'static> {
    let Some(v) = &app.supply else { return Line::from(" Supply chain ") };
    let name = app.supply_company(&v.root).name;
    let tab = |label: &'static str, on: bool| {
        if on {
            Span::styled(format!(" {label} "), Style::new().fg(Color::Black).bg(t.accent))
        } else {
            Span::styled(format!(" {label} "), Style::new().fg(t.dim).remove_modifier(Modifier::BOLD))
        }
    };
    Line::from(vec![
        Span::raw(format!(" Supply chain · {name} ")),
        tab("map", !v.tree),
        tab("tree", v.tree),
        Span::raw(" "),
    ])
}

/// A country code in full, for the centre card.
fn country_name(code: &str) -> &str {
    match code {
        "US" => "United States",
        "TW" => "Taiwan",
        "JP" => "Japan",
        "KR" => "South Korea",
        "CN" => "China",
        "NL" => "Netherlands",
        "DE" => "Germany",
        "GB" => "United Kingdom",
        "IN" => "India",
        "AU" => "Australia",
        "TH" => "Thailand",
        other => other,
    }
}

/// One colour per kind of business, so the chain reads at a glance.
fn sector_color(s: Sector, t: &Theme) -> Color {
    let light = matches!(t.bg, Color::Rgb(r, _, _) if r > 128);
    let (dark, lite) = match s {
        Sector::Lab => ((196, 128, 255), (120, 50, 190)),
        Sector::Cloud => ((92, 166, 255), (30, 90, 200)),
        Sector::Site => ((200, 160, 110), (130, 90, 40)),
        Sector::Power => ((240, 210, 80), (160, 120, 0)),
        Sector::Servers => ((165, 165, 175), (90, 90, 100)),
        Sector::Assembly => ((185, 175, 140), (110, 100, 60)),
        Sector::Devices => ((235, 235, 235), (40, 40, 40)),
        Sector::Auto => ((255, 190, 140), (170, 90, 30)),
        Sector::Components => ((220, 175, 60), (140, 100, 0)),
        Sector::Display => ((115, 135, 255), (40, 60, 190)),
        Sector::Battery => ((235, 150, 80), (170, 80, 10)),
        Sector::Materials => ((160, 160, 205), (80, 80, 140)),
        Sector::Telecom => ((210, 130, 210), (140, 50, 140)),
        Sector::Chips => ((255, 128, 96), (200, 70, 40)),
        Sector::Memory => ((240, 120, 170), (180, 40, 110)),
        Sector::Foundry => ((150, 160, 255), (70, 80, 200)),
        Sector::Equipment => ((176, 208, 96), (90, 120, 20)),
        Sector::Other => ((140, 140, 140), (110, 110, 110)),
    };
    let (r, g, b) = if light { lite } else { dark };
    Color::Rgb(r, g, b)
}

fn confidence_style(c: Confidence, t: &Theme) -> Style {
    match c {
        Confidence::Filed => Style::new().fg(t.up),
        Confidence::Announced => Style::new().fg(t.text),
        Confidence::Extracted => Style::new().fg(t.ma_fast),
        Confidence::Reported | Confidence::Inferred => Style::new().fg(t.dim),
        Confidence::Finnhub => Style::new().fg(t.ma_slow),
    }
}

fn strength_style(s: Strength, t: &Theme) -> Style {
    match s {
        Strength::Critical => Style::new().fg(t.accent),
        Strength::Major => Style::new().fg(t.text),
        Strength::Minor => Style::new().fg(t.dim),
    }
}

/// A live (or last known) price and change, or None for private companies
/// and ones no feed has priced yet. Sample prices are never shown here.
fn price_spans(app: &App, c: &Company, t: &Theme) -> Vec<Span<'static>> {
    let Some(q) = &c.quote else { return Vec::new() };
    let p = app.price(q);
    if p.badge == Badge::Sample {
        return Vec::new();
    }
    let (arrow, color) = if p.change_pct >= 0.0 { ("▲", t.up) } else { ("▼", t.down) };
    vec![
        Span::styled(format_price(p.price), t.text),
        Span::styled(format!(" {arrow}{:.1}%", p.change_pct.abs()), color),
    ]
}

fn width(spans: &[Span]) -> usize {
    spans.iter().map(|s| s.width()).sum()
}

/// Left spans, a gap, then right spans, exactly `w` wide. The left side is
/// cut first when space runs out.
fn fit(mut left: Vec<Span<'static>>, right: Vec<Span<'static>>, w: usize) -> Line<'static> {
    let rw = width(&right);
    let room = w.saturating_sub(rw + 1);
    let mut used = 0;
    let mut cut = Vec::new();
    for s in left.drain(..) {
        let sw = s.width();
        if used + sw <= room {
            used += sw;
            cut.push(s);
        } else {
            let keep = room.saturating_sub(used);
            if keep > 0 {
                cut.push(Span::styled(clip(&s.content, keep), s.style));
                used += keep;
            }
            break;
        }
    }
    cut.push(Span::raw(" ".repeat(w.saturating_sub(used + rw))));
    cut.extend(right);
    Line::from(cut)
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(v) = &app.supply else {
        let msg = vec![
            Line::styled("See who a company depends on, and who depends on it.", t.text),
            Line::styled("Type supply NVDA, supply anthropic, or supply TSM tree.", t.dim),
        ];
        return f.render_widget(Paragraph::new(msg), area);
    };
    let detail_h = if area.height >= 24 {
        6
    } else if area.height >= 16 {
        4
    } else {
        0
    };
    let foot_h = if area.height >= 12 { 2 } else { 0 };
    let [crumbs, body, detail, foot] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(4),
        Constraint::Length(detail_h),
        Constraint::Length(foot_h),
    ])
    .areas(area);

    draw_crumbs(f, app, t, crumbs);
    if v.tree {
        draw_tree(f, app, t, body);
    } else {
        draw_map(f, app, t, body);
    }
    if detail_h > 0 {
        draw_detail(f, app, t, detail);
    }
    if foot_h > 0 {
        draw_foot(f, app, t, foot);
    }
}

/// "Anthropic › Amazon (AWS) › NVIDIA": where you came from.
fn draw_crumbs(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(v) = &app.supply else { return };
    let mut spans = Vec::new();
    let skip = v.back.len().saturating_sub(4);
    if skip > 0 {
        spans.push(Span::styled("… › ", t.dim));
    }
    for id in v.back.iter().skip(skip) {
        spans.push(Span::styled(app.supply_company(id).name, t.dim));
        spans.push(Span::styled(" › ", t.dim));
    }
    let root = app.supply_company(&v.root);
    spans.push(Span::styled(root.name.clone(), Style::new().fg(t.title).bold()));
    let hint = if app.focus == Panel::Supply {
        if v.back.is_empty() { "Enter follows a link" } else { "Backspace goes back" }
    } else {
        "Tab here to explore"
    };
    let line = fit(spans, vec![Span::styled(hint, t.dim)], area.width as usize);
    f.render_widget(line, area);
}

/// The box-drawing character joining lines that come from the given sides.
fn junction(left: bool, right: bool, up: bool, down: bool) -> char {
    match (left, right, up, down) {
        (true, true, true, true) => '┼',
        (true, true, false, true) => '┬',
        (true, true, true, false) => '┴',
        (false, true, true, true) => '├',
        (true, false, true, true) => '┤',
        (false, true, false, true) => '╭',
        (true, false, false, true) => '╮',
        (false, true, true, false) => '╰',
        (true, false, true, false) => '╯',
        (_, _, true, _) | (_, _, _, true) => '│',
        (true, _, _, _) | (_, true, _, _) => '─',
        _ => ' ',
    }
}

/// Map view. Each side lists its companies; lines run from each one into
/// a shared trunk and on to the centre card.
fn draw_map(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(v) = &app.supply else { return };
    let root = app.supply_company(&v.root);
    let ups = app.supply_edges(&v.root, true);
    let downs = app.supply_edges(&v.root, false);

    let card_w = (area.width / 4).clamp(24, 34).min(area.width);
    // Drawn as pictures, the links are curves and get a little more room.
    let conn_w = if app.gfx.enabled() && area.width >= 90 { 8 } else { 4 };
    let side_w = area.width.saturating_sub(card_w + conn_w * 2) / 2;
    let [left, lconn, mid, rconn, right] = Layout::horizontal([
        Constraint::Length(side_w),
        Constraint::Length(conn_w),
        Constraint::Length(card_w),
        Constraint::Length(conn_w),
        Constraint::Min(0),
    ])
    .areas(area);

    // Headers.
    let focused = app.focus == Panel::Supply;
    let header = |label: String, on: bool| {
        let style = if on && focused { Style::new().fg(t.title).bold() } else { Style::new().fg(t.dim) };
        Line::styled(label, style)
    };
    f.render_widget(header(format!("◀ DEPENDS ON · {}", ups.len()), !v.downstream), Rect { height: 1, ..left });
    f.render_widget(
        header(format!("DEPENDED ON BY · {} ▶", downs.len()), v.downstream).right_aligned(),
        Rect { height: 1, ..right },
    );
    let rows = Rect { y: area.y + 1, height: area.height.saturating_sub(1), ..area };

    // The centre card, vertically centred.
    let card_h = 8.min(rows.height);
    let card = Rect { x: mid.x, y: rows.y + (rows.height - card_h) / 2, width: card_w, height: card_h };
    let center_row = card.y + card_h / 2;
    draw_card(f, app, t, &root, ups.len(), downs.len(), card);
    // Under the card: the company's own note, if there is room.
    let below = Rect { y: card.bottom(), height: rows.bottom().saturating_sub(card.bottom()), ..mid };
    if below.height >= 2
        && let Some(note) = &root.note
    {
        let p = Paragraph::new(Line::styled(note.clone(), t.dim)).wrap(Wrap { trim: true });
        f.render_widget(p, Rect { y: below.y + 1, height: below.height - 1, ..below });
    }

    for (side, edges, nodes, conn) in [(false, &ups, left, lconn), (true, &downs, right, rconn)] {
        let rows_area = Rect { x: nodes.x, width: nodes.width, ..rows };
        let sel = v.sel[usize::from(side)].min(edges.len().saturating_sub(1));
        let active = side == v.downstream;
        let anchors = draw_side(f, app, t, edges, sel, active && focused, rows_area);
        let conn = Rect { x: conn.x, width: conn.width, ..rows };
        let colors: Vec<Color> = edges.iter().map(|e| sector_color(e.other.sector, t)).collect();
        if !draw_links_px(f, app, t, &anchors, &colors, sel, center_row, side, conn) {
            draw_trunk(f, t, &anchors, sel, center_row, side, conn);
        }
        if edges.is_empty() {
            let msg = if side { "No customers on record" } else { "No suppliers on record" };
            let y = rows.y + rows.height / 2;
            f.render_widget(Line::styled(msg, t.dim).centered(), Rect { y, height: 1, ..rows_area });
        }
    }
}

/// The company card in the middle of the map.
fn draw_card(f: &mut Frame, app: &App, t: &Theme, c: &Company, ups: usize, downs: usize, area: Rect) {
    let inner_w = area.width.saturating_sub(4) as usize;
    let mut lines = vec![Line::styled(clip(&c.name, inner_w), Style::new().fg(t.title).bold())];
    if !c.role.is_empty() {
        lines.push(Line::styled(clip(&c.role, inner_w), t.text));
    }
    let mut listing: Vec<String> = [c.quote.clone(), c.listing.clone()].into_iter().flatten().collect();
    if listing.is_empty() {
        listing.push("private".into());
    }
    if let Some(cc) = &c.country {
        listing.push(country_name(cc).to_string());
    }
    lines.push(Line::styled(listing.join(" · "), t.dim));
    let price = price_spans(app, c, t);
    lines.push(if price.is_empty() { Line::styled("no live price", t.dim) } else { Line::from(price) });
    lines.push(Line::from(vec![
        Span::styled(format!("{ups}"), Style::new().fg(t.text).bold()),
        Span::styled(" suppliers · ", t.dim),
        Span::styled(format!("{downs}"), Style::new().fg(t.text).bold()),
        Span::styled(" customers", t.dim),
    ]));
    lines.push(Line::styled(format!("▍{}", c.sector.label()), sector_color(c.sector, t)));
    let block = Block::bordered()
        .border_type(BorderType::Thick)
        .border_style(Style::new().fg(t.focus))
        .padding(ratatui::widgets::Padding::horizontal(1));
    f.render_widget(Paragraph::new(lines).block(block), area);
}

/// One side's companies. Two lines each when there is room (name, then
/// what they supply), else one. Returns the screen row of each shown
/// company's first line, with its index, for the connecting lines.
fn draw_side(
    f: &mut Frame,
    app: &App,
    t: &Theme,
    edges: &[Edge],
    sel: usize,
    active: bool,
    area: Rect,
) -> Vec<(usize, u16)> {
    if edges.is_empty() || area.height == 0 {
        return Vec::new();
    }
    let h = area.height as usize;
    let w = area.width as usize;
    // What each screen row shows: a group heading, or a company's first
    // or second line. Two lines per company when everything fits.
    #[derive(Clone, Copy, PartialEq)]
    enum Row {
        Head(usize),
        Node(usize, bool),
    }
    let layout = |per: usize| {
        let mut rows = Vec::new();
        for (i, e) in edges.iter().enumerate() {
            if i == 0 || edges[i - 1].group() != e.group() {
                rows.push(Row::Head(i));
            }
            rows.push(Row::Node(i, true));
            if per == 2 {
                rows.push(Row::Node(i, false));
            }
        }
        rows
    };
    let mut rows = layout(2);
    if rows.len() > h {
        rows = layout(1);
    }
    // Keep the highlighted company in view.
    let at = rows.iter().position(|r| *r == Row::Node(sel, true)).unwrap_or(0);
    let first = at.saturating_sub(h.saturating_sub(2)).min(rows.len().saturating_sub(h));
    let shown = rows.len().saturating_sub(first).min(h);
    let top = area.y + ((h - shown) / 2) as u16;
    let mut anchors = Vec::new();
    for (k, row) in rows.iter().skip(first).take(shown).enumerate() {
        let y = top + k as u16;
        let at = Rect { x: area.x, y, width: area.width, height: 1 };
        match *row {
            Row::Head(i) => {
                let group = edges[i].group();
                let count = edges.iter().filter(|e| e.group() == group).count();
                let label = vec![
                    Span::styled(group.to_uppercase(), Style::new().fg(t.title).add_modifier(Modifier::DIM)),
                    Span::styled(format!(" · {count}"), t.dim),
                ];
                let line = fit(label, vec![], w);
                f.render_widget(line, at);
            }
            Row::Node(i, true) => {
                anchors.push((i, y));
                let e = &edges[i];
                let c = &e.other;
                let mut left = vec![
                    Span::styled("▍", sector_color(c.sector, t)),
                    Span::styled(c.name.clone(), Style::new().fg(t.text).bold()),
                ];
                if let Some(cc) = &c.country {
                    left.push(Span::styled(format!(" {cc}"), t.dim));
                }
                let mut right = price_spans(app, c, t);
                if !right.is_empty() {
                    right.push(Span::raw("  "));
                }
                right.push(Span::styled(e.link.strength.meter(), strength_style(e.link.strength, t)));
                right.push(Span::raw(" "));
                right.push(Span::styled(e.link.confidence.glyph(), confidence_style(e.link.confidence, t)));
                let mut line = fit(left, right, w);
                if i == sel {
                    line = if active {
                        line.patch_style(Style::new().bg(t.box_fill))
                    } else {
                        line.patch_style(Style::new().add_modifier(Modifier::UNDERLINED))
                    };
                }
                f.render_widget(line, at);
            }
            Row::Node(i, false) => {
                let e = &edges[i];
                let mut detail = vec![Span::raw("  ")];
                if let Some(share) = &e.link.share {
                    detail.push(Span::styled(format!("{share} · "), Style::new().fg(t.accent)));
                }
                detail.push(Span::styled(e.link.what.clone(), t.dim));
                f.render_widget(fit(detail, vec![], w), at);
            }
        }
    }
    // Scroll marks when the list is longer than the space.
    if first > 0 {
        f.render_widget(Line::styled("▲ more", t.dim).right_aligned(), Rect { height: 1, ..area });
    }
    if first + shown < rows.len() {
        let y = area.bottom() - 1;
        f.render_widget(Line::styled("▼ more", t.dim).right_aligned(), Rect { y, height: 1, ..area });
    }
    anchors
}

/// The lines between one side and the centre card: a short line out of
/// each company, a vertical trunk, and an arrow showing which way goods go.
fn draw_trunk(
    f: &mut Frame,
    t: &Theme,
    anchors: &[(usize, u16)],
    sel: usize,
    center: u16,
    right_side: bool,
    area: Rect,
) {
    if anchors.is_empty() {
        return;
    }
    let ys: Vec<u16> = anchors.iter().map(|a| a.1).collect();
    let top = ys.iter().copied().chain([center]).min().unwrap_or(center);
    let bottom = ys.iter().copied().chain([center]).max().unwrap_or(center);
    let line_style = Style::new().fg(t.dim);
    let hot = Style::new().fg(t.accent).bold();
    let sel_y = anchors.iter().find(|a| a.0 == sel).map(|a| a.1);
    for y in top..=bottom {
        if y < area.y || y >= area.bottom() {
            continue;
        }
        let node = ys.contains(&y);
        let mid = y == center;
        let up = y > top;
        let down = y < bottom;
        let node_style = if Some(y) == sel_y { hot } else { line_style };
        // Left side:  [node]──┤▶[card]     Right side:  [card]─├──▶[node]
        let spans = if right_side {
            let j = junction(mid, node, up, down);
            vec![
                Span::styled(if mid { "─" } else { " " }, line_style),
                Span::styled(j.to_string(), line_style),
                Span::styled(if node { "─" } else { " " }, node_style),
                Span::styled(if node { "▶" } else { " " }, node_style),
            ]
        } else {
            let j = junction(node, mid, up, down);
            vec![
                Span::styled(if node { "──" } else { "  " }, node_style),
                Span::styled(j.to_string(), line_style),
                Span::styled(if mid { "▶" } else { " " }, Style::new().fg(t.focus)),
            ]
        };
        f.render_widget(Line::from(spans), Rect { y, height: 1, ..area });
    }
}

/// The links as a picture: a smooth curve from each company to the card,
/// in the colour of that company's business, with the highlighted one in
/// amber. Arrows point the way goods flow. Returns false when pictures
/// are off here, so the caller draws the text version.
#[allow(clippy::too_many_arguments)]
fn draw_links_px(
    f: &mut Frame,
    app: &App,
    t: &Theme,
    anchors: &[(usize, u16)],
    colors: &[Color],
    sel: usize,
    center: u16,
    right_side: bool,
    area: Rect,
) -> bool {
    if anchors.is_empty() {
        return false;
    }
    let Some(mut cv) = app.gfx.canvas(area) else { return false };
    let row_h = cv.height() / area.height as f32;
    let y_of = |row: u16| (row.saturating_sub(area.y) as f32 + 0.5) * row_h;
    let (w, cy) = (cv.width(), y_of(center));
    let pad = 2.0 * cv.scale;
    // The highlighted link last, so it sits on top.
    let mut order: Vec<&(usize, u16)> = anchors.iter().collect();
    order.sort_by_key(|a| a.0 == sel);
    for &&(i, row) in &order {
        let hot = i == sel;
        let color = if hot { rgba(t.accent, 1.0) } else { rgba(colors.get(i).copied().unwrap_or(t.dim), 0.6) };
        let width = if hot { 2.2 } else { 1.2 };
        let (a, b) = if right_side { ((pad, cy), (w - pad, y_of(row))) } else { ((pad, y_of(row)), (w - pad, cy)) };
        // On the left every curve ends at the card, so only one arrow is drawn.
        let arrow = right_side || hot || anchors.len() == 1;
        cv.curve(a, b, width, color, arrow);
    }
    let slot = if right_side { Slot::SupplyRight } else { Slot::SupplyLeft };
    app.gfx.show(slot, area, cv, f.buffer_mut());
    true
}

/// Tree view: the root, then everything upstream, then downstream.
fn draw_tree(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(v) = &app.supply else { return };
    let root = app.supply_company(&v.root);
    let rows = app.supply_tree();
    let w = area.width as usize;
    let focused = app.focus == Panel::Supply;

    // Lines to draw, with the tree row each one belongs to (headers have none).
    let mut lines: Vec<(Option<usize>, Line)> = Vec::new();
    let n_up = rows.iter().filter(|r| r.0).count();
    let header = |text: String| Line::styled(text, Style::new().fg(t.title).bold());
    lines.push((
        None,
        header(format!("▲ UPSTREAM · what {} depends on, {} steps deep", root.name, crate::app::TREE_DEPTH)),
    ));
    if n_up == 0 {
        lines.push((None, Line::styled("   nothing on record", t.dim)));
    }
    for (i, (up, r)) in rows.iter().enumerate() {
        if i == n_up {
            lines.push((None, Line::raw("")));
            lines.push((None, header(format!("▼ DOWNSTREAM · who depends on {}", root.name))));
        }
        let _ = up;
        let c = &r.edge.other;
        let mut left = vec![
            Span::styled(format!(" {} ", r.prefix), Style::new().fg(t.border)),
            Span::styled("▍", sector_color(c.sector, t)),
            Span::styled(c.name.clone(), Style::new().fg(if r.repeat { t.dim } else { t.text }).bold()),
        ];
        if r.repeat {
            left.push(Span::styled(" ↺ shown above", t.dim));
        } else {
            if let Some(cc) = &c.country {
                left.push(Span::styled(format!(" {cc}"), t.dim));
            }
            left.push(Span::styled(
                format!("  {} · ", r.edge.group()),
                Style::new().fg(t.title).add_modifier(Modifier::DIM),
            ));
            left.push(Span::styled(r.edge.link.what.clone(), t.dim));
        }
        let mut right = price_spans(app, c, t);
        if !right.is_empty() {
            right.push(Span::raw("  "));
        }
        right.push(Span::styled(r.edge.link.strength.meter(), strength_style(r.edge.link.strength, t)));
        right.push(Span::raw(" "));
        right.push(Span::styled(r.edge.link.confidence.glyph(), confidence_style(r.edge.link.confidence, t)));
        let mut line = fit(left, right, w);
        if i == v.tree_sel && focused {
            line = line.patch_style(Style::new().bg(t.box_fill));
        }
        lines.push((Some(i), line));
    }
    if rows.len() == n_up {
        lines.push((None, Line::raw("")));
        lines.push((None, header(format!("▼ DOWNSTREAM · who depends on {}", root.name))));
        lines.push((None, Line::styled("   nothing on record", t.dim)));
    }

    let h = area.height as usize;
    let at = lines.iter().position(|(i, _)| *i == Some(v.tree_sel)).unwrap_or(0);
    let first = at.saturating_sub(h.saturating_sub(3)).min(lines.len().saturating_sub(h));
    let shown: Vec<Line> = lines.into_iter().skip(first).take(h).map(|(_, l)| l).collect();
    f.render_widget(Paragraph::new(shown), area);
}

/// The highlighted link in full: what flows, how much it matters, how sure
/// we are, and where it comes from.
fn draw_detail(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let block = Block::new().borders(Borders::TOP).border_style(Style::new().fg(t.border));
    let Some((_, e)) = app.supply_selected() else {
        let msg = Line::styled("Nothing highlighted.", t.dim);
        return f.render_widget(Paragraph::new(msg).block(block), area);
    };
    let l = &e.link;
    let name = |id: &str| app.supply_company(id).name;
    let mut lines = vec![Line::from(vec![
        Span::styled(name(&l.from), Style::new().fg(t.text).bold()),
        Span::styled(" ──▶ ", Style::new().fg(t.accent)),
        Span::styled(name(&l.to), Style::new().fg(t.text).bold()),
        Span::styled("   ", t.dim),
        Span::styled(format!("{} {}", l.strength.meter(), l.strength.label()), strength_style(l.strength, t)),
        Span::styled("  ", t.dim),
        Span::styled(format!("{} {}", l.confidence.glyph(), l.confidence.label()), confidence_style(l.confidence, t)),
        Span::styled(if l.date.is_empty() { String::new() } else { format!("  · {}", l.date) }, t.dim),
    ])];
    let mut what = vec![];
    if let Some(share) = &l.share {
        what.push(Span::styled(format!("{share}. "), Style::new().fg(t.accent).bold()));
    }
    what.push(Span::styled(l.what.clone(), t.text));
    lines.push(Line::from(what));
    lines.push(Line::from(vec![
        Span::styled("Source: ", t.dim),
        Span::styled(l.source.clone(), t.text),
        Span::styled(format!(" ({})", l.confidence.explain()), t.dim),
    ]));
    lines.push(Line::styled(
        format!("Enter: centre on {} · Ctrl+O: SEC filings · Space: map/tree · Esc: close", e.other.name),
        t.dim,
    ));
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }).block(block), area);
}

/// The legend, and the state of each source.
fn draw_foot(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let Some(v) = &app.supply else { return };
    let [legend, sources] = Layout::vertical([Constraint::Length(1), Constraint::Length(1)]).areas(area);
    let mut spans = Vec::new();
    for c in Confidence::ALL {
        spans.push(Span::styled(format!("{} ", c.glyph()), confidence_style(c, t)));
        spans.push(Span::styled(format!("{}  ", c.label()), t.dim));
    }
    spans.push(Span::raw(" "));
    for s in [Strength::Critical, Strength::Major, Strength::Minor] {
        spans.push(Span::styled(format!("{} ", s.meter()), strength_style(s, t)));
        spans.push(Span::styled(format!("{}  ", s.label()), t.dim));
    }
    f.render_widget(Line::from(spans), legend);

    let sec = match app.filing_of(&v.root) {
        None if app.supply_company(&v.root).quote.is_none() => "no SEC filings (private)".to_string(),
        None | Some(Load::Loading) => "reading the latest annual report…".to_string(),
        Some(Load::Ready(fl)) => format!("{} filed {}, {} quotes", fl.form, fl.date, fl.findings.len()),
        Some(Load::Failed(e)) => e.clone(),
    };
    let finnhub = match app.peers_of(&v.root) {
        None if app.supply_company(&v.root).quote.is_none() => "not for private companies".to_string(),
        None => "waiting…".to_string(),
        Some(Load::Loading) => "loading…".to_string(),
        Some(Load::Ready(p)) => format!("{} companies", p.len()),
        Some(Load::Failed(e)) => e.clone(),
    };
    let line = Line::from(vec![
        Span::styled("Curated map ", t.dim),
        Span::styled(Graph::curated().as_of.clone(), t.text),
        Span::styled(" · SEC EDGAR: ", t.dim),
        Span::styled(sec, t.text),
        Span::styled(" · Finnhub: ", t.dim),
        Span::styled(finnhub, t.text),
    ]);
    f.render_widget(fit(line.spans, vec![], sources.width as usize), sources);
}
