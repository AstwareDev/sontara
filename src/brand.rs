//! The Sontara logo: a four-point star drawn with one hairline, with a
//! thin cursor stroke at its centre, next to the lowercase wordmark
//! "sontara" (Jost, weight 200) and the spaced word TERMINAL.
//!
//! Brand rules: the star is never filled and never glows; small sizes
//! drop the cursor. The start-up screen draws the star tracing itself,
//! then the wordmark coming in letter by letter. With pictures on
//! (WezTerm) it is drawn in pixels with the real Jost font; otherwise in
//! Braille dots and plain letters.
//!
//! A child of `ui`, so it shares its theme.

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, VariableFont, point};
use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use tiny_skia::Pixmap;

use super::{Theme, mix};
use crate::anim::ease_out_cubic;
use crate::app::App;
use crate::graphics::{Canvas, Slot, rgb, rgba};

/// Jost, by Owen Earl (indestructible type*), under the SIL Open Font
/// License 1.1 (see assets/fonts/OFL.txt). Used only for text drawn as
/// pictures; the terminal's grid keeps its own monospace font.
pub const JOST: &[u8] = include_bytes!("../assets/fonts/Jost-Variable.ttf");

/// Points round the star's outline, starting at the top tip and going
/// clockwise. Unit size: tips at distance 1 from the centre.
pub fn star_points(n: usize) -> Vec<(f32, f32)> {
    // A super-ellipse with the exponent above 2 gives four sharp tips and
    // curved-in sides, like the logo's star.
    const K: f32 = 3.4;
    (0..=n)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_2 - i as f32 / n as f32 * std::f32::consts::TAU;
            let (s, c) = a.sin_cos();
            (c.signum() * c.abs().powf(K), -(s.signum() * s.abs().powf(K)))
        })
        .collect()
}

/// The start-up screen. `p` runs from 0 to 1.
pub fn draw_splash(f: &mut Frame, app: &mut App, t: &Theme, p: f32) {
    let area = f.area();
    app.gfx.paper.set(rgb(t.window));
    let buf = f.buffer_mut();
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            buf[(x, y)].reset();
            buf[(x, y)].set_style(Style::new().bg(t.window));
        }
    }
    // The lockup: star on the left, wordmark on the right.
    let (w, h) = (58u16, 13u16);
    if area.width < 30 || area.height < 8 {
        let x = area.x + area.width.saturating_sub(9) / 2;
        let y = area.y + area.height / 2;
        buf.set_string(x, y, "✧ sontara", Style::new().fg(t.text));
        buf.set_string(x, y, "✧", Style::new().fg(t.accent));
        return;
    }
    let w = w.min(area.width);
    let lock =
        Rect::new(area.x + (area.width - w) / 2, area.y + area.height.saturating_sub(h + 4) / 2, w, h.min(area.height));

    if let Some(mut cv) = app.gfx.canvas(lock) {
        paint_lockup(&mut cv, t, p);
        app.gfx.show(Slot::Splash, lock, cv, f.buffer_mut());
    } else {
        text_lockup(f.buffer_mut(), t, lock, p);
    }

    // A hairline that fills while the feeds connect, and a hint.
    let buf = f.buffer_mut();
    let y = lock.bottom() + 1;
    if y + 2 < area.bottom() {
        let bar_w = 40.min(area.width.saturating_sub(4));
        let x0 = area.x + (area.width - bar_w) / 2;
        let filled = (ease_out_cubic(p) * bar_w as f32) as u16;
        for i in 0..bar_w {
            let color = if i < filled { t.accent } else { t.border };
            buf[(x0 + i, y)].set_char('─').set_fg(color);
        }
        let fade = ((p - 0.35) / 0.3).clamp(0.0, 1.0);
        let hint = "connecting to live prices · any key skips";
        let hx = area.x + area.width.saturating_sub(hint.chars().count() as u16) / 2;
        buf.set_string(hx, y + 2, hint, Style::new().fg(mix(t.window, t.dim, fade)));
    }
}

/// How the parts come in: the star traces itself first, then the cursor,
/// the wordmark letter by letter, and TERMINAL.
struct Timing {
    star: f32,
    cursor: f32,
    word: f32,
    sub: f32,
}

fn timing(p: f32) -> Timing {
    let part = |a: f32, b: f32| ease_out_cubic(((p - a) / (b - a)).clamp(0.0, 1.0));
    Timing { star: part(0.0, 0.45), cursor: part(0.35, 0.5), word: part(0.3, 0.75), sub: part(0.6, 0.85) }
}

/// The lockup as Braille dots and letters, for terminals without pictures.
fn text_lockup(buf: &mut Buffer, t: &Theme, r: Rect, p: f32) {
    let tm = timing(p);
    // The star: 11 rows by 22 columns of Braille, 44 by 44 dots.
    let (cols, rows) = (22u16, 11u16.min(r.height));
    let (dw, dh) = (cols as usize * 2, rows as usize * 4);
    let mut dots = vec![0u8; cols as usize * rows as usize];
    let pts = star_points(720);
    let shown = (pts.len() as f32 * tm.star) as usize;
    let rad = (dw.min(dh) as f32 / 2.0) - 0.6;
    for &(x, y) in &pts[..shown] {
        let dx = (dw as f32 / 2.0 + x * rad).round().clamp(0.0, dw as f32 - 1.0) as usize;
        let dy = (dh as f32 / 2.0 + y * rad).round().clamp(0.0, dh as f32 - 1.0) as usize;
        let bit = match (dx % 2, dy % 4) {
            (0, 0) => 0x01,
            (0, 1) => 0x02,
            (0, 2) => 0x04,
            (1, 0) => 0x08,
            (1, 1) => 0x10,
            (1, 2) => 0x20,
            (0, _) => 0x40,
            _ => 0x80,
        };
        dots[(dy / 4) * cols as usize + dx / 2] |= bit;
    }
    let star_color = mix(t.window, t.accent, tm.star.min(1.0) * 0.6 + 0.4);
    for (i, d) in dots.iter().enumerate() {
        if *d == 0 {
            continue;
        }
        let (x, y) = (r.x + (i % cols as usize) as u16, r.y + (i / cols as usize) as u16);
        if x < r.right() && y < r.bottom() {
            buf[(x, y)].set_char(char::from_u32(0x2800 + *d as u32).unwrap_or(' ')).set_fg(star_color);
        }
    }
    let mid = r.y + rows / 2;
    // The cursor in the star's centre.
    if tm.cursor > 0.0 {
        buf[(r.x + cols / 2, mid)].set_char('│').set_fg(mix(t.window, t.text, tm.cursor));
    }
    // The wordmark, spaced out, then its cursor.
    let word = "s o n t a r a";
    let wx = r.x + cols + 4;
    let letters = word.chars().count() as f32;
    for (i, ch) in word.chars().enumerate() {
        let a = (tm.word * (letters + 4.0) - i as f32).clamp(0.0, 4.0) / 4.0;
        if a > 0.0 && wx + (i as u16) < r.right() {
            buf[(wx + i as u16, mid)].set_char(ch).set_fg(mix(t.window, t.text, a));
        }
    }
    let cx = wx + letters as u16 + 1;
    if tm.word >= 1.0 && cx < r.right() {
        buf[(cx, mid)].set_char('▏').set_fg(t.accent);
    }
    let sub = "T E R M I N A L";
    if mid + 2 < r.bottom() {
        buf.set_string(wx, mid + 2, sub, Style::new().fg(mix(t.window, t.subtitle, tm.sub)));
    }
}

/// The lockup in pixels, with Jost.
fn paint_lockup(cv: &mut Canvas, t: &Theme, p: f32) {
    let tm = timing(p);
    let (w, h) = (cv.width(), cv.height());
    let s = cv.scale;
    // Star: as tall as most of the canvas, on the left.
    let rad = h * 0.36;
    let (cx, cy) = (rad + 4.0 * s, h * 0.46);
    let pts: Vec<(f32, f32)> = star_points(360).into_iter().map(|(x, y)| (cx + x * rad, cy + y * rad)).collect();
    let shown = ((pts.len() as f32 * tm.star) as usize).max(2).min(pts.len());
    if tm.star > 0.0 {
        cv.polyline(&pts[..shown], 1.6 * s, rgba(t.accent, 1.0), None);
    }
    if tm.cursor > 0.0 {
        let ch = rad * 0.3;
        cv.line((cx, cy - ch / 2.0), (cx, cy + ch / 2.0), 1.6 * s, rgba(t.text, tm.cursor), None);
    }
    // Wordmark: lowercase, weight 200, widely spaced.
    let Ok(mut font) = FontRef::try_from_slice(JOST) else { return };
    font.set_variation(b"wght", 200.0);
    let size = rad * 1.25;
    let x0 = cx + rad + 28.0 * s;
    let base = cy + size * 0.36;
    let spacing = size * 0.16;
    let word = "sontara";
    let n = word.chars().count() as f32;
    let mut x = x0;
    for (i, ch) in word.chars().enumerate() {
        let a = (tm.word * (n + 3.0) - i as f32).clamp(0.0, 3.0) / 3.0;
        x = glyph(&mut cv.pixmap, &font, ch, x, base, size, t.text, a) + spacing;
    }
    // The cursor that ends the wordmark.
    if tm.word >= 1.0 {
        let top = base - size * 0.78;
        cv.line((x + spacing * 0.6, top), (x + spacing * 0.6, base + size * 0.08), 2.2 * s, rgba(t.accent, 1.0), None);
    }
    // TERMINAL, small and spaced, under the wordmark.
    font.set_variation(b"wght", 400.0);
    let small = size * 0.24;
    let mut x = x0 + spacing * 0.2;
    for ch in "TERMINAL".chars() {
        x = glyph(&mut cv.pixmap, &font, ch, x, base + size * 0.62, small, t.subtitle, tm.sub) + small * 0.9;
    }
    let _ = w;
}

/// Draws one letter with its baseline at `y`, and returns where the next
/// one starts.
#[allow(clippy::too_many_arguments)]
fn glyph(pm: &mut Pixmap, font: &FontRef, ch: char, x: f32, y: f32, size: f32, color: Color, alpha: f32) -> f32 {
    let scaled = font.as_scaled(PxScale::from(size));
    let id = font.glyph_id(ch);
    let advance = scaled.h_advance(id);
    if alpha <= 0.0 {
        return x + advance;
    }
    let g = id.with_scale_and_position(PxScale::from(size), point(x, y));
    let Some(outline) = font.outline_glyph(g) else { return x + advance };
    let bounds = outline.px_bounds();
    let (r, gr, b) = rgb(color);
    let (pw, ph) = (pm.width() as i32, pm.height() as i32);
    let data = pm.data_mut();
    outline.draw(|gx, gy, cov| {
        let px = bounds.min.x as i32 + gx as i32;
        let py = bounds.min.y as i32 + gy as i32;
        if px < 0 || py < 0 || px >= pw || py >= ph {
            return;
        }
        let a = (cov * alpha).clamp(0.0, 1.0);
        let i = (py * pw + px) as usize * 4;
        // Premultiplied "over".
        let blend = |dst: u8, src: u8| (src as f32 * a + dst as f32 * (1.0 - a)).round() as u8;
        data[i] = blend(data[i], r);
        data[i + 1] = blend(data[i + 1], gr);
        data[i + 2] = blend(data[i + 2], b);
        data[i + 3] = blend(data[i + 3], 255);
    });
    x + advance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn star_has_four_tips_and_closes() {
        let pts = star_points(400);
        let (first, last) = (pts[0], pts[pts.len() - 1]);
        assert!((first.0 - last.0).abs() < 1e-3 && (first.1 - last.1).abs() < 1e-3);
        assert!((first.1 + 1.0).abs() < 1e-3, "starts at the top tip");
        let far = pts.iter().filter(|(x, y)| (x * x + y * y).sqrt() > 0.99).count();
        assert!(far >= 4);
        // The sides curve in: half way between tips it is well inside.
        let (x, y) = pts[50];
        assert!((x * x + y * y).sqrt() < 0.5);
    }

    #[test]
    fn jost_loads_with_its_weights() {
        let mut f = FontRef::try_from_slice(JOST).unwrap();
        f.set_variation(b"wght", 200.0);
        assert!(f.outline_glyph(f.glyph_id('s').with_scale(40.0)).is_some());
    }
}
