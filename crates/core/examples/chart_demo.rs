//! Writes the desktop UI's demo daily chart (desktop/ui/js/demo-chart.js),
//! with boxes, projected boxes, every theory and the readings worked out
//! by the real code, so the browser preview shows what the app shows:
//!
//!     cargo run -p sontara-core --example chart_demo > desktop/ui/js/demo-chart.js
//!
//! The prices are made up (a seeded random walk with a few quiet spells),
//! ending at 231.40 like the demo's AAPL quote.

use sontara_core::data::history::Candle;
use sontara_core::studies::{self, Study};
use sontara_core::theories;

fn main() {
    // A small seeded generator, so the file is the same every run.
    let mut seed: u64 = 0x5eed_2026;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 11) as f64) / ((1u64 << 53) as f64)
    };
    let mut gauss = move || {
        let (a, b) = (rnd().max(1e-12), rnd());
        (-2.0 * a.ln()).sqrt() * (std::f64::consts::TAU * b).cos()
    };
    let n = 452;
    let end = 1_796_688_000i64; // 2026-12-08
    let mut p: f64 = 160.0;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        // Trending runs broken by quiet ranges, as real charts are.
        let phase = (i / 45) % 3;
        let (drift, vol) = match phase {
            0 => (0.0022, 0.013),
            1 => (0.0, 0.008),
            _ => (0.0009, 0.016),
        };
        let o = p;
        let c = o * (1.0 + drift + gauss() * vol);
        let h = o.max(c) * (1.0 + gauss().abs() * vol * 0.5);
        let l = o.min(c) * (1.0 - gauss().abs() * vol * 0.5);
        let v = (1e6 * (0.6 + gauss().abs() + ((c - o).abs() / o) * 60.0)).round();
        out.push(Candle { t: end - (n - 1 - i) as i64 * 86_400, o, h, l, c, v });
        p = c;
    }
    let k = 231.4 / out[n - 1].c;
    for c in &mut out {
        c.o *= k;
        c.h *= k;
        c.l *= k;
        c.c *= k;
    }

    let start = n - 252;
    let ahead = ((n - start) / 6).clamp(5, 40);
    let when = |i: usize| {
        chrono::DateTime::from_timestamp(out[i].t, 0).map(|d| d.format("%b %-d").to_string()).unwrap_or_default()
    };
    let mut signals = studies::signals(&out, when);
    signals.extend(theories::signals(&out));
    let boxes = studies::darvas(&out);
    let marks: serde_json::Map<String, serde_json::Value> = Study::ALL
        .into_iter()
        .filter_map(|s| Some((s.key().to_string(), serde_json::to_value(s.theory()?.marks(&out, start, ahead)).ok()?)))
        .collect();
    let chart = serde_json::json!({
        "source": "demo",
        "candles": out,
        "start": start,
        "sma_fast": studies::sma(&out, studies::FAST),
        "sma_slow": studies::sma(&out, studies::SLOW),
        "bands": studies::bollinger(&out),
        "outlook": studies::outlook(&out, &boxes),
        "boxes": boxes,
        "theories": marks,
        "ahead": ahead,
        "rsi": studies::rsi(&out),
        "signals": signals,
    });
    println!("// Made by `cargo run -p sontara-core --example chart_demo`; don't edit by hand.");
    println!("export const CHART = {chart};");
}
