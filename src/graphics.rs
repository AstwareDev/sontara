//! Real pixels in the terminal, for terminals that can show images.
//!
//! Most of Sontara is text. Charts and maps look much better as pictures,
//! and modern terminals can show pictures through an escape code:
//!
//! - **Kitty graphics** (kitty, Ghostty, WezTerm with
//!   `enable_kitty_graphics`): we send a PNG and tell the terminal which
//!   cells to stretch it over. Sontara's device runs WezTerm set up for
//!   this, so it is the main path.
//! - **Sixel** (WezTerm, foot, mlterm, Windows Terminal 1.22+): an
//!   older format that paints pixels straight into the cells. We reduce
//!   the picture to 255 colours first, as Sixel needs.
//! - **Text**: everything else keeps the box-drawing and Braille drawing.
//!
//! How it fits with ratatui, which only knows about text cells:
//!
//! 1. While drawing, a panel asks [`Gfx::canvas`] for a blank picture the
//!    size of its area. If pixels are off, it gets `None` and draws text.
//! 2. It paints the picture with [`Canvas`] and hands it to [`Gfx::show`],
//!    which blanks those cells and marks them "skip", so ratatui never
//!    writes text over the picture.
//! 3. After ratatui has written the frame, [`Screen::present`] sends only
//!    the pictures that changed. A picture that went away (another panel
//!    opened, a popup appeared) makes the next frame redraw everything, so
//!    no stale pixels are left behind.
//!
//! The order book panel uses the same path for its depth chart
//! ([`depth_chart`], `Slot::OrderBook`).

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::io::{self, Write};

use ratatui::buffer::{Buffer, CellDiffOption};
use ratatui::layout::{Rect, Size};
use ratatui::style::Color;
use tiny_skia::{FillRule, LineCap, Paint, PathBuilder, Pixmap, Stroke, StrokeDash, Transform};

/// How pictures reach the terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Protocol {
    Kitty,
    Sixel,
    Text,
}

impl Protocol {
    pub fn name(self) -> &'static str {
        match self {
            Self::Kitty => "kitty",
            Self::Sixel => "sixel",
            Self::Text => "text",
        }
    }
}

/// Picks the protocol. `setting` is the `graphics` line of config.toml
/// ("auto", "kitty", "sixel" or "text"); the `SONTARA_GRAPHICS`
/// environment variable wins over it. `env` reads environment variables,
/// so tests can pretend to be any terminal.
pub fn detect(setting: &str, windows: bool, env: impl Fn(&str) -> Option<String>) -> Protocol {
    let wanted = env("SONTARA_GRAPHICS").filter(|v| !v.trim().is_empty()).unwrap_or_else(|| setting.to_string());
    match wanted.trim().to_ascii_lowercase().as_str() {
        "kitty" => return Protocol::Kitty,
        "sixel" => return Protocol::Sixel,
        "text" | "off" | "none" => return Protocol::Text,
        _ => {}
    }
    // tmux and screen swallow image escape codes unless set up for them.
    if env("TMUX").is_some() || env("STY").is_some() {
        return Protocol::Text;
    }
    // On Windows the console layer in between doesn't pass Kitty codes on.
    if windows {
        return Protocol::Text;
    }
    let term = env("TERM").unwrap_or_default().to_ascii_lowercase();
    let program = env("TERM_PROGRAM").unwrap_or_default().to_ascii_lowercase();
    // WezTerm always speaks Sixel, but its Kitty support may be switched
    // off (`enable_kitty_graphics`), so plain WezTerm gets Sixel. The
    // device's config turns Kitty on and sets SONTARA_GRAPHICS=kitty.
    let wezterm = program == "wezterm" || env("WEZTERM_PANE").is_some();
    if term == "xterm-kitty" || env("KITTY_WINDOW_ID").is_some() || program == "ghostty" || term == "xterm-ghostty" {
        Protocol::Kitty
    } else if wezterm || term.starts_with("foot") || term.contains("mlterm") || term.contains("sixel") {
        Protocol::Sixel
    } else {
        Protocol::Text
    }
}

/// Pixel size of one terminal cell, when the terminal reports it.
pub fn cell_size() -> Option<(u16, u16)> {
    let s = ratatui::crossterm::terminal::window_size().ok()?;
    if s.width == 0 || s.height == 0 || s.columns == 0 || s.rows == 0 {
        return None;
    }
    Some((s.width / s.columns, s.height / s.rows))
}

/// Which picture this is. Each slot holds at most one picture at a time,
/// and a new picture in a slot replaces the old one in place.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    Chart,
    SupplyLeft,
    SupplyRight,
    /// For the order book panel (depth chart).
    OrderBook,
    /// The company view: sales and profit bars, and the margin lines.
    CompanyBars,
    CompanyMargins,
    /// The company view's third and fourth charts (pages with four).
    CompanyThird,
    CompanyFourth,
    /// The oil view: the map and the row of tanks.
    OilMap,
    OilTanks,
    /// A ticker logo on row `n` of the command palette.
    Logo(u8),
}

impl Slot {
    /// The picture's number in the terminal (Kitty image id).
    pub fn id(self) -> u32 {
        match self {
            Slot::Chart => 1,
            Slot::SupplyLeft => 2,
            Slot::SupplyRight => 3,
            Slot::OrderBook => 4,
            Slot::CompanyBars => 5,
            Slot::CompanyMargins => 6,
            Slot::CompanyThird => 7,
            Slot::CompanyFourth => 8,
            Slot::OilMap => 9,
            Slot::OilTanks => 10,
            Slot::Logo(n) => 100 + n as u32,
        }
    }
}

pub struct Picture {
    pub slot: Slot,
    /// The cells it covers.
    pub rect: Rect,
    pub pixmap: Pixmap,
}

/// What drawing code sees: whether pixels are on, and where pictures go.
pub struct Gfx {
    pub protocol: Protocol,
    /// Pixels per cell (width, height).
    pub cell: (u16, u16),
    /// Areas covered by popups this frame. Panels under them draw text, so
    /// the popup stays readable.
    pub avoid: Vec<Rect>,
    /// The panel colour pictures are painted on (set by `ui` each frame).
    pub paper: std::cell::Cell<(u8, u8, u8)>,
    pictures: RefCell<Vec<Picture>>,
}

/// A guess for terminals that don't report their size in pixels. Kitty
/// pictures are stretched to fit the cells anyway.
const DEFAULT_CELL: (u16, u16) = (10, 20);

impl Gfx {
    pub fn new(protocol: Protocol) -> Self {
        Self {
            protocol,
            cell: DEFAULT_CELL,
            avoid: Vec::new(),
            paper: std::cell::Cell::new((10, 10, 15)),
            pictures: RefCell::new(Vec::new()),
        }
    }

    pub fn text() -> Self {
        Self::new(Protocol::Text)
    }

    /// Reads the cell size again (the window or font may have changed).
    /// Sixel needs the exact size, so without it Sixel turns itself off.
    pub fn refresh_cell_size(&mut self) {
        match (cell_size(), self.protocol) {
            (Some(c), _) => self.cell = c,
            (None, Protocol::Sixel) => self.protocol = Protocol::Text,
            (None, _) => {}
        }
    }

    pub fn enabled(&self) -> bool {
        self.protocol != Protocol::Text
    }

    /// A blank canvas the size of `area` in pixels, or None when this area
    /// should be drawn as text.
    pub fn canvas(&self, area: Rect) -> Option<Canvas> {
        if !self.enabled() || area.width < 2 || area.height < 2 || self.avoid.iter().any(|r| r.intersects(area)) {
            return None;
        }
        let w = area.width as u32 * self.cell.0 as u32;
        let h = area.height as u32 * self.cell.1 as u32;
        // About 4K wide is plenty; bigger means a terminal reported nonsense.
        if w > 8192 || h > 8192 {
            return None;
        }
        Pixmap::new(w, h).map(|mut p| {
            // Painted onto the panel colour, so the picture blends in with
            // the panel around it whatever the terminal's own background.
            let (r, g, b) = self.paper.get();
            p.fill(tiny_skia::Color::from_rgba8(r, g, b, 255));
            Canvas { pixmap: p, scale: (self.cell.1 as f32 / 20.0).max(1.0), paper: (r, g, b) }
        })
    }

    /// A canvas for a picture inside a popup (a logo in the palette): the
    /// popup's own pictures are drawn even while panels under it are text.
    pub fn canvas_on_top(&self, area: Rect, paper: (u8, u8, u8)) -> Option<Canvas> {
        if !self.enabled() || area.width == 0 || area.height == 0 {
            return None;
        }
        let w = area.width as u32 * self.cell.0 as u32;
        let h = area.height as u32 * self.cell.1 as u32;
        if w > 2048 || h > 2048 {
            return None;
        }
        Pixmap::new(w, h).map(|mut p| {
            p.fill(tiny_skia::Color::from_rgba8(paper.0, paper.1, paper.2, 255));
            Canvas { pixmap: p, scale: (self.cell.1 as f32 / 20.0).max(1.0), paper }
        })
    }

    /// Shows `canvas` over `area`, and keeps ratatui from writing there.
    pub fn show(&self, slot: Slot, area: Rect, canvas: Canvas, buf: &mut Buffer) {
        let area = area.intersection(buf.area);
        for y in area.top()..area.bottom() {
            for x in area.left()..area.right() {
                // Keep the panel's background behind the picture, so its
                // see-through parts match the rest of the panel.
                let bg = buf[(x, y)].bg;
                buf[(x, y)].reset();
                buf[(x, y)].set_bg(bg);
                buf[(x, y)].set_diff_option(CellDiffOption::Skip);
            }
        }
        let mut pics = self.pictures.borrow_mut();
        pics.retain(|p| p.slot != slot);
        pics.push(Picture { slot, rect: area, pixmap: canvas.pixmap });
    }

    /// The pictures drawn this frame, for [`Screen::present`].
    pub fn take(&self) -> Vec<Picture> {
        std::mem::take(&mut *self.pictures.borrow_mut())
    }
}

/// A picture being painted. Coordinates are in pixels from the top left.
/// `scale` grows line widths on high-resolution screens.
pub struct Canvas {
    pub pixmap: Pixmap,
    pub scale: f32,
    /// The colour it was painted onto.
    pub paper: (u8, u8, u8),
}

/// A colour with transparency, from a theme colour.
pub fn rgba(c: Color, alpha: f32) -> tiny_skia::Color {
    let (r, g, b) = rgb(c);
    tiny_skia::Color::from_rgba8(r, g, b, (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

/// The red, green and blue of a theme colour. Named colours get the
/// values most terminals use.
pub fn rgb(c: Color) -> (u8, u8, u8) {
    match c {
        Color::Rgb(r, g, b) => (r, g, b),
        Color::Black => (0, 0, 0),
        Color::Red => (205, 49, 49),
        Color::Green => (13, 160, 80),
        Color::Yellow => (200, 170, 0),
        Color::Blue => (36, 114, 200),
        Color::Magenta => (188, 63, 188),
        Color::Cyan => (17, 168, 205),
        Color::Gray => (190, 190, 190),
        Color::DarkGray => (110, 110, 110),
        Color::LightRed => (241, 76, 76),
        Color::LightGreen => (35, 209, 139),
        Color::LightYellow => (245, 245, 67),
        Color::LightBlue => (59, 142, 234),
        Color::LightMagenta => (214, 112, 214),
        Color::LightCyan => (41, 184, 219),
        Color::White => (240, 240, 240),
        Color::Indexed(_) | Color::Reset => (128, 128, 128),
    }
}

fn paint(color: tiny_skia::Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color);
    p.anti_alias = true;
    p
}

impl Canvas {
    pub fn width(&self) -> f32 {
        self.pixmap.width() as f32
    }

    pub fn height(&self) -> f32 {
        self.pixmap.height() as f32
    }

    /// A filled rectangle. Snaps to whole pixels so bars stay crisp.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: tiny_skia::Color) {
        let (x0, y0) = (x.round(), y.round());
        let (x1, y1) = ((x + w).round().max(x0 + 1.0), (y + h).round().max(y0 + 1.0));
        if let Some(r) = tiny_skia::Rect::from_ltrb(x0, y0, x1, y1) {
            let mut p = paint(color);
            p.anti_alias = false;
            self.pixmap.fill_rect(r, &p, Transform::identity(), None);
        }
    }

    /// A smooth line through the points. `dash` is (on, off) in pixels.
    pub fn polyline(&mut self, pts: &[(f32, f32)], width: f32, color: tiny_skia::Color, dash: Option<(f32, f32)>) {
        if pts.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        for p in &pts[1..] {
            pb.line_to(p.0, p.1);
        }
        let Some(path) = pb.finish() else { return };
        let stroke = Stroke {
            width: width * self.scale,
            line_cap: LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            dash: dash.and_then(|(on, off)| StrokeDash::new(vec![on * self.scale, off * self.scale], 0.0)),
            ..Stroke::default()
        };
        self.pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
    }

    /// A straight line, nudged onto the pixel grid when it's level or
    /// upright so 1-pixel lines don't smear over two rows.
    pub fn line(
        &mut self,
        a: (f32, f32),
        b: (f32, f32),
        width: f32,
        color: tiny_skia::Color,
        dash: Option<(f32, f32)>,
    ) {
        let snap = |v: f32| v.floor() + 0.5;
        let (a, b) = if a.1 == b.1 {
            ((a.0, snap(a.1)), (b.0, snap(b.1)))
        } else if a.0 == b.0 {
            ((snap(a.0), a.1), (snap(b.0), b.1))
        } else {
            (a, b)
        };
        self.polyline(&[a, b], width, color, dash);
    }

    /// The area between two lines that share x positions (`upper` and
    /// `lower` hold (x, y) pairs).
    pub fn fill_between(&mut self, upper: &[(f32, f32)], lower: &[(f32, f32)], color: tiny_skia::Color) {
        if upper.len() < 2 || lower.len() < 2 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(upper[0].0, upper[0].1);
        for p in &upper[1..] {
            pb.line_to(p.0, p.1);
        }
        for p in lower.iter().rev() {
            pb.line_to(p.0, p.1);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            self.pixmap.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
        }
    }

    /// A gentle S-curve from `a` to `b`, leaving and arriving level, with
    /// an arrowhead at `b` when `arrow` is set.
    pub fn curve(&mut self, a: (f32, f32), b: (f32, f32), width: f32, color: tiny_skia::Color, arrow: bool) {
        let mid = (a.0 + b.0) / 2.0;
        let head = if arrow { 5.0 * self.scale * (b.0 - a.0).signum() } else { 0.0 };
        let end = (b.0 - head, b.1);
        let mut pb = PathBuilder::new();
        pb.move_to(a.0, a.1);
        pb.cubic_to(mid, a.1, mid, end.1, end.0, end.1);
        if let Some(path) = pb.finish() {
            let stroke = Stroke { width: width * self.scale, line_cap: LineCap::Round, ..Stroke::default() };
            self.pixmap.stroke_path(&path, &paint(color), &stroke, Transform::identity(), None);
        }
        if arrow {
            let h = 3.5 * self.scale;
            let mut pb = PathBuilder::new();
            pb.move_to(b.0, b.1);
            pb.line_to(end.0, b.1 - h);
            pb.line_to(end.0, b.1 + h);
            pb.close();
            if let Some(path) = pb.finish() {
                self.pixmap.fill_path(&path, &paint(color), FillRule::Winding, Transform::identity(), None);
            }
        }
    }
}

/// Market depth for the order book panel: cumulative size on each side of
/// the mid price, as two filled steps. `bids` and `asks` are (price, size),
/// best price first.
pub fn depth_chart(canvas: &mut Canvas, bids: &[(f64, f64)], asks: &[(f64, f64)], up: Color, down: Color) {
    let (Some(bb), Some(ba)) = (bids.first(), asks.first()) else { return };
    let lo = bids.last().map_or(bb.0, |b| b.0);
    let hi = asks.last().map_or(ba.0, |a| a.0);
    let total = |side: &[(f64, f64)]| side.iter().map(|l| l.1).sum::<f64>();
    let max = total(bids).max(total(asks));
    if hi <= lo || max <= 0.0 {
        return;
    }
    let (w, h) = (canvas.width(), canvas.height());
    let x = |p: f64| ((p - lo) / (hi - lo)) as f32 * w;
    let y = |s: f64| h - (s / max) as f32 * (h - 2.0);
    for (side, color) in [(bids, up), (asks, down)] {
        let mut pts = vec![(x(side[0].0), h)];
        let mut sum = 0.0;
        for l in side {
            pts.push((x(l.0), y(sum)));
            sum += l.1;
            pts.push((x(l.0), y(sum)));
        }
        let floor: Vec<(f32, f32)> = pts.iter().map(|p| (p.0, h)).collect();
        canvas.fill_between(&pts, &floor, rgba(color, 0.22));
        canvas.polyline(&pts, 1.5, rgba(color, 1.0), None);
    }
}

/// A logo, ready to draw: decoded once and shrunk to at most 96 pixels.
/// Only PNG logos are drawn as pictures; others get the letter badge.
pub fn decode_logo(bytes: &[u8]) -> Option<Pixmap> {
    let mut p = Pixmap::decode_png(bytes).ok()?;
    // Halve step by step, so a big logo shrinks smoothly.
    while p.width().max(p.height()) > 96 {
        let (w, h) = ((p.width() / 2).max(1), (p.height() / 2).max(1));
        let mut half = Pixmap::new(w, h)?;
        let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bilinear, ..Default::default() };
        half.draw_pixmap(0, 0, p.as_ref(), &paint, Transform::from_scale(0.5, 0.5), None);
        p = half;
    }
    Some(p)
}

/// A round badge holding `logo` on a light disc (as the desktop app shows
/// them), centred in the canvas.
pub fn logo_badge(canvas: &mut Canvas, logo: &Pixmap) {
    let (w, h) = (canvas.width(), canvas.height());
    let d = w.min(h) - 2.0 * canvas.scale;
    let (cx, cy) = (w / 2.0, h / 2.0);
    let Some(circle) = PathBuilder::from_circle(cx, cy, d / 2.0) else { return };
    let mut disc = Paint::default();
    disc.set_color_rgba8(0xf4, 0xf3, 0xef, 255);
    disc.anti_alias = true;
    canvas.pixmap.fill_path(&circle, &disc, FillRule::Winding, Transform::identity(), None);
    let Some(mut mask) = tiny_skia::Mask::new(canvas.pixmap.width(), canvas.pixmap.height()) else { return };
    mask.fill_path(&circle, FillRule::Winding, true, Transform::identity());
    // The logo fits inside the disc with a little room.
    let inner = d * 0.74;
    let k = inner / logo.width().max(logo.height()) as f32;
    let (lw, lh) = (logo.width() as f32 * k, logo.height() as f32 * k);
    let t = Transform::from_scale(k, k).post_translate(cx - lw / 2.0, cy - lh / 2.0);
    let paint = tiny_skia::PixmapPaint { quality: tiny_skia::FilterQuality::Bicubic, ..Default::default() };
    canvas.pixmap.draw_pixmap(0, 0, logo.as_ref(), &paint, t, Some(&mask));
}

/// Sends pictures to the terminal and remembers what is on screen.
pub struct Screen {
    protocol: Protocol,
    /// What each slot shows now: where, and a fingerprint of the pixels.
    shown: HashMap<Slot, (Rect, u64)>,
    size: Size,
    /// Background for Sixel, which can't blend soft edges with the screen.
    sixel_bg: (u8, u8, u8),
}

impl Screen {
    pub fn new(protocol: Protocol, sixel_bg: (u8, u8, u8)) -> Self {
        Self { protocol, shown: HashMap::new(), size: Size::default(), sixel_bg }
    }

    /// Call after ratatui drew a frame. Returns true when a picture was
    /// taken away, so the caller should clear the screen before the next
    /// frame to bring the text underneath back.
    pub fn present(&mut self, pictures: Vec<Picture>, size: Size, out: &mut impl Write) -> io::Result<bool> {
        if self.protocol == Protocol::Text {
            return Ok(false);
        }
        if size != self.size {
            // The terminal was resized and ratatui cleared the screen.
            self.size = size;
            self.forget(out)?;
        }
        let mut redraw = false;
        let gone: Vec<Slot> = self.shown.keys().filter(|s| !pictures.iter().any(|p| p.slot == **s)).copied().collect();
        for slot in gone {
            self.shown.remove(&slot);
            if self.protocol == Protocol::Kitty {
                write!(out, "\x1b_Ga=d,d=I,i={},q=2\x1b\\", slot.id())?;
            }
            redraw = true;
        }
        for p in pictures {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            p.pixmap.data().hash(&mut h);
            let print = h.finish();
            match self.shown.get(&p.slot) {
                Some(&(r, f)) if r == p.rect && f == print => continue,
                // Sixel paints into cells; moving a picture leaves old pixels.
                Some(&(r, _)) if r != p.rect && self.protocol == Protocol::Sixel => redraw = true,
                _ => {}
            }
            // Save the cursor, go to the top-left cell, draw, come back.
            write!(out, "\x1b7\x1b[{};{}H", p.rect.y + 1, p.rect.x + 1)?;
            match self.protocol {
                Protocol::Kitty => kitty(out, &p)?,
                Protocol::Sixel => out.write_all(&sixel(&p.pixmap, self.sixel_bg))?,
                Protocol::Text => {}
            }
            write!(out, "\x1b8")?;
            self.shown.insert(p.slot, (p.rect, print));
        }
        out.flush()?;
        if redraw {
            self.forget(out)?;
        }
        Ok(redraw)
    }

    /// Takes every picture off the screen (and out of the terminal's
    /// memory), so the next frame sends them all again.
    pub fn forget(&mut self, out: &mut impl Write) -> io::Result<()> {
        if self.protocol == Protocol::Kitty {
            write!(out, "\x1b_Ga=d,d=A,q=2\x1b\\")?;
            out.flush()?;
        }
        self.shown.clear();
        Ok(())
    }
}

/// Kitty graphics: a PNG, sent in 4096-byte base64 pieces, stretched over
/// `c` columns and `r` rows. `q=2` keeps the terminal from replying (a
/// reply would arrive as fake key presses). `C=1` leaves the cursor put.
fn kitty(out: &mut impl Write, p: &Picture) -> io::Result<()> {
    let png = p.pixmap.encode_png().map_err(io::Error::other)?;
    let data = base64(&png);
    let chunks: Vec<&[u8]> = data.as_bytes().chunks(4096).collect();
    for (i, chunk) in chunks.iter().enumerate() {
        let more = u8::from(i + 1 < chunks.len());
        if i == 0 {
            write!(
                out,
                "\x1b_Ga=T,f=100,t=d,i={},p=1,c={},r={},C=1,q=2,m={more};",
                p.slot.id(),
                p.rect.width,
                p.rect.height
            )?;
        } else {
            write!(out, "\x1b_Gm={more},q=2;")?;
        }
        out.write_all(chunk)?;
        out.write_all(b"\x1b\\")?;
    }
    Ok(())
}

pub fn base64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                s.push(A[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// Sixel: the picture is blended onto `bg` (the terminal's background),
/// cut down to the 255 most used colours, then written six pixel rows at a
/// time. See the "VT330/VT340 Programmer Reference Manual", chapter 14.
pub fn sixel(pixmap: &Pixmap, bg: (u8, u8, u8)) -> Vec<u8> {
    let (w, h) = (pixmap.width() as usize, pixmap.height() as usize);
    // Each pixel as a 5-6-5 colour bucket.
    let mut buckets: Vec<Option<u16>> = Vec::with_capacity(w * h);
    let mut count = vec![0u32; 1 << 16];
    for px in pixmap.pixels() {
        // Every pixel is painted, blank ones in the background colour, so a
        // new picture fully covers the last one.
        let a = px.alpha();
        // Pixels are stored premultiplied: colour already scaled by alpha.
        let blend = |c: u8, b: u8| (c as u32 + b as u32 * (255 - a as u32) / 255).min(255) as u16;
        let (r, g, b) = (blend(px.red(), bg.0), blend(px.green(), bg.1), blend(px.blue(), bg.2));
        let key = (r >> 3) << 11 | (g >> 2) << 5 | b >> 3;
        count[key as usize] += 1;
        buckets.push(Some(key));
    }
    let mut used: Vec<u16> = (0..=u16::MAX).filter(|k| count[*k as usize] > 0).collect();
    used.sort_by_key(|k| std::cmp::Reverse(count[*k as usize]));
    used.truncate(255);
    let rgb_of =
        |k: u16| (((k >> 11) & 31) as i32 * 255 / 31, ((k >> 5) & 63) as i32 * 255 / 63, (k & 31) as i32 * 255 / 31);
    let palette: Vec<(i32, i32, i32)> = used.iter().map(|k| rgb_of(*k)).collect();
    // Each bucket's nearest palette colour, worked out once.
    let mut nearest: HashMap<u16, u8> = HashMap::new();
    let mut index = |k: u16| -> u8 {
        *nearest.entry(k).or_insert_with(|| {
            let c = rgb_of(k);
            let d = |p: &(i32, i32, i32)| (p.0 - c.0).pow(2) + (p.1 - c.1).pow(2) + (p.2 - c.2).pow(2);
            (0..palette.len()).min_by_key(|i| d(&palette[*i])).unwrap_or(0) as u8
        })
    };
    let pixels: Vec<Option<u8>> = buckets.into_iter().map(|b| b.map(&mut index)).collect();

    let mut out = Vec::with_capacity(w * h / 4);
    out.extend_from_slice(format!("\x1bP0;1;0q\"1;1;{w};{h}").as_bytes());
    for (i, (r, g, b)) in palette.iter().enumerate() {
        out.extend_from_slice(format!("#{i};2;{};{};{}", r * 100 / 255, g * 100 / 255, b * 100 / 255).as_bytes());
    }
    for band in (0..h).step_by(6) {
        let rows = (h - band).min(6);
        let mut colors: Vec<u8> =
            (band..band + rows).flat_map(|y| pixels[y * w..(y + 1) * w].iter().flatten().copied()).collect();
        colors.sort_unstable();
        colors.dedup();
        for (n, &c) in colors.iter().enumerate() {
            if n > 0 {
                out.push(b'$'); // back to the start of this band
            }
            out.extend_from_slice(format!("#{c}").as_bytes());
            let mut run = (0u8, 0usize);
            let flush = |out: &mut Vec<u8>, (ch, len): (u8, usize)| {
                if len > 3 {
                    out.extend_from_slice(format!("!{len}").as_bytes());
                    out.push(ch);
                } else {
                    out.extend(std::iter::repeat_n(ch, len));
                }
            };
            for x in 0..w {
                let mut bits = 0u8;
                for dy in 0..rows {
                    if pixels[(band + dy) * w + x] == Some(c) {
                        bits |= 1 << dy;
                    }
                }
                let ch = b'?' + bits;
                if ch == run.0 {
                    run.1 += 1;
                } else {
                    flush(&mut out, run);
                    run = (ch, 1);
                }
            }
            flush(&mut out, run);
        }
        out.push(b'-'); // next band
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env<'a>(vars: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |k| vars.iter().find(|v| v.0 == k).map(|v| v.1.to_string())
    }

    #[test]
    fn detects_terminals() {
        assert_eq!(detect("auto", false, env(&[("TERM_PROGRAM", "WezTerm")])), Protocol::Sixel);
        let device = env(&[("TERM_PROGRAM", "WezTerm"), ("SONTARA_GRAPHICS", "kitty")]);
        assert_eq!(detect("auto", false, device), Protocol::Kitty);
        assert_eq!(detect("auto", false, env(&[("TERM", "xterm-kitty")])), Protocol::Kitty);
        assert_eq!(detect("auto", false, env(&[("TERM", "foot")])), Protocol::Sixel);
        assert_eq!(detect("auto", false, env(&[("TERM", "xterm-256color")])), Protocol::Text);
        // tmux hides the real terminal, so stay with text.
        assert_eq!(detect("auto", false, env(&[("TERM_PROGRAM", "WezTerm"), ("TMUX", "x")])), Protocol::Text);
        // The setting and the environment variable win.
        assert_eq!(detect("text", false, env(&[("TERM_PROGRAM", "WezTerm")])), Protocol::Text);
        assert_eq!(detect("text", false, env(&[("SONTARA_GRAPHICS", "sixel")])), Protocol::Sixel);
        assert_eq!(detect("auto", true, env(&[("TERM_PROGRAM", "WezTerm")])), Protocol::Text);
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b"Man"), "TWFu");
        assert_eq!(base64(b"Ma"), "TWE=");
        assert_eq!(base64(b"M"), "TQ==");
    }

    #[test]
    fn pictures_skip_their_cells_and_resend_only_on_change() {
        let mut gfx = Gfx::new(Protocol::Kitty);
        gfx.cell = (8, 16);
        let area = Rect::new(2, 1, 10, 4);
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 8));
        let mut c = gfx.canvas(area).unwrap();
        assert_eq!((c.pixmap.width(), c.pixmap.height()), (80, 64));
        c.line((0.0, 10.0), (79.0, 10.0), 1.0, rgba(Color::Red, 1.0), None);
        gfx.show(Slot::Chart, area, c, &mut buf);
        assert_eq!(buf[(2, 1)].diff_option, CellDiffOption::Skip);
        assert_eq!(buf[(1, 1)].diff_option, CellDiffOption::None);

        let mut screen = Screen::new(Protocol::Kitty, (0, 0, 0));
        let size = Size::new(20, 8);
        let mut out = Vec::new();
        assert!(!screen.present(gfx.take(), size, &mut out).unwrap());
        let sent = String::from_utf8_lossy(&out).to_string();
        assert!(sent.contains("a=T,f=100") && sent.contains("c=10,r=4"));

        // Same picture again: nothing sent.
        let c = gfx.canvas(area).unwrap();
        gfx.show(Slot::Chart, area, c, &mut buf);
        let mut again = Vec::new();
        let c2 = gfx.take();
        // (a blank picture differs from the one with a line, so it is sent)
        assert!(!screen.present(c2, size, &mut again).unwrap());
        assert!(!again.is_empty());
        let c = gfx.canvas(area).unwrap();
        gfx.show(Slot::Chart, area, c, &mut buf);
        let mut same = Vec::new();
        screen.present(gfx.take(), size, &mut same).unwrap();
        assert!(same.is_empty(), "unchanged pictures are not sent again");

        // Gone: deleted, and the caller is told to redraw.
        let mut out = Vec::new();
        assert!(screen.present(Vec::new(), size, &mut out).unwrap());
        assert!(String::from_utf8_lossy(&out).contains("a=d,d=I,i=1"));
    }

    #[test]
    fn popups_turn_pixels_off_underneath() {
        let mut gfx = Gfx::new(Protocol::Kitty);
        gfx.avoid.push(Rect::new(0, 0, 5, 5));
        assert!(gfx.canvas(Rect::new(3, 3, 10, 10)).is_none());
        assert!(gfx.canvas(Rect::new(6, 6, 10, 10)).is_some());
        assert!(Gfx::text().canvas(Rect::new(6, 6, 10, 10)).is_none());
    }

    #[test]
    fn sixel_output_is_well_formed() {
        let mut c = Canvas { pixmap: Pixmap::new(20, 13).unwrap(), scale: 1.0, paper: (0, 0, 0) };
        c.rect(2.0, 2.0, 8.0, 8.0, rgba(Color::Rgb(154, 134, 255), 1.0));
        c.polyline(&[(0.0, 12.0), (19.0, 0.0)], 1.0, rgba(Color::Rgb(38, 208, 124), 1.0), None);
        let s = String::from_utf8(sixel(&c.pixmap, (20, 20, 20))).unwrap();
        assert!(s.starts_with("\x1bP0;1;0q\"1;1;20;13#0;2;"));
        assert!(s.ends_with("-\x1b\\"));
        assert_eq!(s.matches('-').count(), 3, "13 rows make 3 bands of 6");
    }

    #[test]
    fn depth_chart_draws_both_sides() {
        let mut c = Canvas { pixmap: Pixmap::new(100, 40).unwrap(), scale: 1.0, paper: (0, 0, 0) };
        let bids = [(99.0, 5.0), (98.0, 10.0)];
        let asks = [(101.0, 4.0), (102.0, 12.0)];
        depth_chart(&mut c, &bids, &asks, Color::Green, Color::Red);
        let painted = c.pixmap.pixels().iter().filter(|p| p.alpha() > 0).count();
        assert!(painted > 400);
    }
}
