//! Motion: short animations that make changes easy to follow.
//!
//! - A price flashes green or red for a moment when it ticks up or down.
//! - A chart sweeps in from the left when it opens or changes range.
//! - The focused panel's border fades in to violet.
//! - Tabs fade in when switched; the palette slides down; messages
//!   slide in on the status bar, then settle.
//! - The ticker tape scrolls when it is wider than the window.
//! - Order book sizes flash when they change; new trades glow as they land.
//! - A short start-up screen with the Sontara wordmark.
//!
//! Everything here is time-based and only says "how far along" something
//! is (0 to 1); drawing code in `ui` turns that into colours. Turned off,
//! every animation reads as finished, so the screen looks exactly as it
//! did before. `animations = false` in config.toml or
//! `SONTARA_ANIMATIONS=0` turns them off; so does the `motion off` command.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// How long a price flash lasts.
pub const FLASH: Duration = Duration::from_millis(900);
/// How long a chart takes to sweep in.
pub const REVEAL: Duration = Duration::from_millis(520);
/// How long a focused border takes to fade in.
pub const FOCUS: Duration = Duration::from_millis(220);
/// How long the start-up screen shows (any key skips it).
pub const SPLASH: Duration = Duration::from_millis(1700);
/// Ticker tape speed when it scrolls, in cells per second.
pub const TAPE_SPEED: f32 = 7.0;

/// A price's last move.
#[derive(Debug, Clone, Copy)]
struct Tick {
    up: bool,
    at: Instant,
}

/// What identifies "the same chart": when this changes, it sweeps in again.
pub type ChartKey = (String, &'static str, &'static str);

pub struct Anim {
    /// Off: every animation reads as done.
    pub on: bool,
    started: Instant,
    /// When the start-up screen ends, if it is showing.
    splash_until: Option<Instant>,
    ticks: HashMap<String, Tick>,
    chart: Option<ChartKey>,
    chart_at: Instant,
    focus: Option<String>,
    focus_at: Instant,
    /// Set while drawing when the ticker tape is too long and scrolls.
    pub tape_scrolls: Cell<bool>,
}

impl Default for Anim {
    fn default() -> Self {
        Self::off()
    }
}

impl Anim {
    /// No motion: what tests and `motion off` use.
    pub fn off() -> Self {
        let long_ago = Instant::now().checked_sub(Duration::from_secs(60)).unwrap_or_else(Instant::now);
        Self {
            on: false,
            started: long_ago,
            splash_until: None,
            ticks: HashMap::new(),
            chart: None,
            chart_at: long_ago,
            focus: None,
            focus_at: long_ago,
            tape_scrolls: Cell::new(false),
        }
    }

    pub fn new(on: bool) -> Self {
        Self { on, started: Instant::now(), ..Self::off() }
    }

    /// Whether the setting and the environment allow motion.
    /// `SONTARA_ANIMATIONS=0` (or off/false/no) wins over the setting.
    pub fn wanted(setting: bool, env: Option<String>) -> bool {
        match env.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if matches!(v.as_str(), "0" | "off" | "false" | "no") => false,
            Some(v) if matches!(v.as_str(), "1" | "on" | "true" | "yes") => true,
            _ => setting,
        }
    }

    pub fn show_splash(&mut self) {
        if self.on {
            self.splash_until = Some(Instant::now() + SPLASH);
        }
    }

    /// How far along the start-up screen is (0 to 1), while it shows.
    pub fn splash(&self, now: Instant) -> Option<f32> {
        let until = self.splash_until?;
        if !self.on || now >= until {
            return None;
        }
        let left = until.duration_since(now).as_secs_f32();
        Some((1.0 - left / SPLASH.as_secs_f32()).clamp(0.0, 1.0))
    }

    /// Ends the start-up screen. True if it was showing.
    pub fn skip_splash(&mut self) -> bool {
        let showing = self.splash(Instant::now()).is_some();
        self.splash_until = None;
        showing
    }

    /// A new price for `symbol`. Remembers which way it moved.
    pub fn on_price(&mut self, symbol: &str, before: Option<f64>, after: f64) {
        if let Some(b) = before
            && b != after
            && b.is_finite()
            && after.is_finite()
        {
            self.ticks.insert(symbol.to_string(), Tick { up: after > b, at: Instant::now() });
        }
    }

    /// Whether `symbol` just ticked up (true) or down (false), and how
    /// strongly to show it (1 right after the tick, fading to 0).
    pub fn flash(&self, symbol: &str, now: Instant) -> Option<(bool, f32)> {
        if !self.on {
            return None;
        }
        let key = symbol.trim_end_matches("-USD");
        let t = self.ticks.get(key)?;
        let s = fade(now.saturating_duration_since(t.at), FLASH);
        (s > 0.0).then_some((t.up, s))
    }

    /// Call while drawing with the chart on screen. A new ticker, range or
    /// style, or a chart that just finished loading, starts a sweep.
    pub fn note_chart(&mut self, key: ChartKey) {
        if self.chart.as_ref() != Some(&key) {
            self.chart = Some(key);
            self.chart_at = Instant::now();
        }
    }

    /// How much of the chart to show, 0 to 1, eased.
    pub fn reveal(&self, now: Instant) -> f32 {
        if !self.on {
            return 1.0;
        }
        ease_out_cubic(progress(now.saturating_duration_since(self.chart_at), REVEAL))
    }

    pub fn note_focus(&mut self, name: &str) {
        if self.focus.as_deref() != Some(name) {
            // The first panel focused at start-up doesn't fade.
            let first = self.focus.is_none();
            self.focus = Some(name.to_string());
            self.focus_at = if first { Instant::now() - FOCUS } else { Instant::now() };
        }
    }

    /// How far the focused border has faded in, 0 to 1.
    pub fn focus(&self, now: Instant) -> f32 {
        if !self.on {
            return 1.0;
        }
        ease_out_cubic(progress(now.saturating_duration_since(self.focus_at), FOCUS))
    }

    /// How far a transition that started `at` is, 0 to 1, eased. Off:
    /// always finished.
    pub fn since(&self, at: Instant, total: Duration, now: Instant) -> f32 {
        if !self.on {
            return 1.0;
        }
        ease_out_cubic(progress(now.saturating_duration_since(at), total))
    }

    /// Seconds since start, for things that move all the time.
    pub fn clock(&self, now: Instant) -> f32 {
        now.saturating_duration_since(self.started).as_secs_f32()
    }

    /// A small spinner for "loading" messages, or nothing when off.
    pub fn spinner(&self, now: Instant) -> &'static str {
        const FRAMES: [&str; 10] = ["⠋ ", "⠙ ", "⠹ ", "⠸ ", "⠼ ", "⠴ ", "⠦ ", "⠧ ", "⠇ ", "⠏ "];
        if !self.on {
            return "";
        }
        FRAMES[(self.clock(now) * 12.0) as usize % FRAMES.len()]
    }

    /// True while something is moving, so the screen should redraw often.
    pub fn busy(&self, now: Instant) -> bool {
        if !self.on {
            return false;
        }
        self.splash(now).is_some()
            || self.reveal(now) < 1.0
            || self.focus(now) < 1.0
            || self.ticks.values().any(|t| now.saturating_duration_since(t.at) < FLASH)
    }

    /// True when something moves slowly all the time (the tape), so the
    /// screen should redraw a little more often than usual.
    pub fn idle_motion(&self) -> bool {
        self.on && self.tape_scrolls.get()
    }
}

/// Test helpers: put an animation at a chosen point in time.
#[cfg(test)]
impl Anim {
    pub fn set_splash(&mut self, p: f32) {
        self.splash_until = Some(Instant::now() + SPLASH.mul_f32(1.0 - p.clamp(0.0, 1.0)));
    }

    pub fn set_reveal(&mut self, elapsed: Duration) {
        self.chart_at = Instant::now().checked_sub(elapsed).unwrap_or(self.chart_at);
    }

    /// Every price tick happened `ago`.
    pub fn set_tick_age(&mut self, ago: Duration) {
        let at = Instant::now().checked_sub(ago).unwrap_or_else(Instant::now);
        for t in self.ticks.values_mut() {
            t.at = at;
        }
    }
}

/// 0 at the start, 1 once `total` has passed.
pub fn progress(elapsed: Duration, total: Duration) -> f32 {
    (elapsed.as_secs_f32() / total.as_secs_f32()).clamp(0.0, 1.0)
}

/// 1 at the start, fading to 0 once `total` has passed. Eased, so it
/// holds bright for a moment and then lets go.
pub fn fade(elapsed: Duration, total: Duration) -> f32 {
    let p = progress(elapsed, total);
    1.0 - ease_in_quad(p)
}

pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

fn ease_in_quad(t: f32) -> f32 {
    t * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_means_everything_is_finished() {
        let mut a = Anim::off();
        a.on_price("AAPL", Some(1.0), 2.0);
        a.note_chart(("AAPL".into(), "1y", "candles"));
        let now = Instant::now();
        assert_eq!(a.flash("AAPL", now), None);
        assert_eq!(a.reveal(now), 1.0);
        assert_eq!(a.focus(now), 1.0);
        assert!(!a.busy(now));
        assert_eq!(a.spinner(now), "");
    }

    #[test]
    fn price_flash_fades_and_knows_direction() {
        let mut a = Anim::new(true);
        a.on_price("BTC", Some(100.0), 101.0);
        let now = Instant::now();
        let (up, s) = a.flash("BTC-USD", now).unwrap();
        assert!(up && s > 0.9);
        assert!(a.busy(now));
        assert_eq!(a.flash("BTC", now + FLASH), None);
        a.on_price("BTC", Some(101.0), 100.5);
        assert!(!a.flash("BTC", Instant::now()).unwrap().0);
        // The first price, or the same price again, isn't a move.
        a.on_price("ETH", None, 3000.0);
        a.on_price("SOL", Some(5.0), 5.0);
        assert_eq!(a.flash("ETH", now), None);
        assert_eq!(a.flash("SOL", now), None);
    }

    #[test]
    fn chart_sweeps_in_once_per_change() {
        let mut a = Anim::new(true);
        let key = || ("AAPL".to_string(), "1y", "candles");
        a.note_chart(key());
        let now = Instant::now();
        assert!(a.reveal(now) < 0.5);
        assert_eq!(a.reveal(now + REVEAL), 1.0);
        // Drawing the same chart again doesn't restart it.
        let at = a.chart_at;
        a.note_chart(key());
        assert_eq!(a.chart_at, at);
    }

    #[test]
    fn environment_wins_over_setting() {
        assert!(!Anim::wanted(true, Some("0".into())));
        assert!(!Anim::wanted(true, Some("off".into())));
        assert!(Anim::wanted(false, Some("1".into())));
        assert!(Anim::wanted(true, None));
        assert!(Anim::wanted(true, Some("maybe".into())));
    }

    #[test]
    fn splash_runs_then_ends() {
        let mut a = Anim::new(true);
        a.show_splash();
        let now = Instant::now();
        assert!(a.splash(now).is_some());
        assert_eq!(a.splash(now + SPLASH), None);
        assert!(a.skip_splash());
        assert_eq!(a.splash(now), None);
        let mut off = Anim::off();
        off.show_splash();
        assert_eq!(off.splash(now), None);
    }
}
