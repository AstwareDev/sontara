//! Made-up figures with the real shapes, for tests, screenshots and the
//! desktop app's design preview. Never shown as real data.

use super::*;

/// code, growth %, inflation %, unemployment %, income US$, debt % GDP, current account % GDP
const BASE: &[(&str, f64, f64, f64, f64, f64, f64)] = &[
    ("US", 2.8, 2.9, 4.1, 85_000.0, 120.0, -3.9),
    ("CN", 5.0, 0.2, 5.1, 12_600.0, 85.0, 2.2),
    ("JP", 0.1, 2.7, 2.5, 32_500.0, 250.0, 4.8),
    ("DE", -0.2, 2.4, 3.4, 56_000.0, 63.0, 5.7),
    ("IN", 6.5, 4.6, 4.2, 2_700.0, 82.0, -0.9),
    ("GB", 1.1, 2.5, 4.3, 52_600.0, 101.0, -2.8),
    ("FR", 1.1, 2.3, 7.3, 46_000.0, 112.0, -0.4),
    ("IT", 0.5, 1.1, 6.5, 40_000.0, 135.0, 1.0),
    ("CA", 1.5, 2.4, 6.3, 53_400.0, 107.0, -0.6),
    ("BR", 3.4, 4.4, 6.5, 10_300.0, 87.0, -3.0),
    ("RU", 4.1, 8.4, 2.5, 14_000.0, 20.0, 2.4),
    ("KR", 2.0, 2.3, 2.8, 36_500.0, 54.0, 5.3),
    ("AU", 1.0, 3.2, 4.1, 64_700.0, 42.0, -2.0),
    ("MX", 1.4, 4.7, 2.7, 13_800.0, 54.0, -0.3),
    ("ES", 3.2, 2.9, 11.3, 34_000.0, 104.0, 3.0),
    ("ID", 5.0, 2.3, 4.8, 4_900.0, 39.0, -0.6),
    ("NL", 1.0, 3.2, 3.6, 63_000.0, 43.0, 9.9),
    ("SA", 1.3, 1.7, 3.4, 32_000.0, 26.0, -0.5),
    ("TR", 3.2, 58.5, 8.4, 15_400.0, 25.0, -0.8),
    ("CH", 1.3, 1.1, 4.3, 103_000.0, 35.0, 8.0),
    ("PL", 2.9, 3.7, 2.8, 24_000.0, 49.0, 1.3),
    ("SE", 1.0, 2.8, 8.4, 56_300.0, 33.0, 6.2),
    ("NO", 2.1, 3.1, 4.0, 87_900.0, 0.0, 15.7),
    ("AR", -1.3, 219.9, 6.1, 13_700.0, 85.0, 1.0),
    ("ZA", 0.6, 4.4, 33.5, 6_300.0, 74.0, -0.6),
    ("NG", 3.4, 33.2, 4.1, 807.0, 52.0, 0.2),
    ("EG", 2.4, 33.3, 6.4, 3_300.0, 90.0, -5.6),
    ("AE", 4.0, 1.7, 2.7, 53_700.0, 30.0, 10.4),
    ("IR", 3.0, 32.5, 9.2, 4_700.0, 36.0, 3.1),
    ("IL", 1.0, 3.1, 3.0, 54_000.0, 68.0, 3.7),
    ("UA", 2.9, 13.1, 14.5, 5_200.0, 98.0, -7.1),
    ("KZ", 4.8, 8.7, 4.7, 13_100.0, 22.0, -2.2),
    ("AZ", 4.1, 2.2, 5.6, 7_500.0, 18.0, 7.0),
    ("GE", 9.4, 1.1, 14.9, 9_000.0, 33.0, -4.5),
    ("AM", 5.9, 0.3, 13.5, 8_600.0, 49.0, -3.4),
    ("VE", 5.3, 190.0, 7.0, 3_800.0, 160.0, 3.0),
];

/// A small repeatable wobble from -1 to 1.
fn wobble(seed: u32, i: u32) -> f64 {
    let x = (seed.wrapping_mul(2654435761) ^ i.wrapping_mul(40503)).wrapping_mul(2246822519);
    ((x >> 8) % 2001) as f64 / 1000.0 - 1.0
}

fn seed_of(code: &str) -> u32 {
    code.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
}

fn yearly(code: &str, g: Gauge, base: f64) -> Series {
    let seed = seed_of(code) ^ (g as u32 * 977);
    let amp = match g {
        Gauge::Income => base * 0.04,
        Gauge::Inflation => (base.abs() * 0.35).max(0.8),
        Gauge::Debt => 2.0,
        _ => 1.2,
    };
    let points = (0..11u32)
        .map(|i| {
            let back = 10 - i;
            let drift = match g {
                Gauge::Income => -(back as f64) * base * 0.012,
                _ => 0.0,
            };
            let mut v = base + drift + wobble(seed, i) * amp;
            if g == Gauge::Growth && i == 6 {
                v -= 4.0; // 2020
            }
            if matches!(g, Gauge::Jobs | Gauge::Debt | Gauge::Income) {
                v = v.max(0.0);
            }
            Point { period: (2014 + i).to_string(), value: (v * 10.0).round() / 10.0 }
        })
        .collect();
    Series { label: g.name().into(), unit: g.unit().into(), source: "World Bank".into(), points }
}

fn monthly(label: &str, source: &str, start: (u32, u32), n: u32, base: f64, amp: f64, seed: u32) -> Series {
    let points = (0..n)
        .map(|i| {
            let m0 = start.0 * 12 + start.1 - 1 + i;
            let wave = (i as f64 / 5.0).sin() * amp;
            Point {
                period: format!("{}-{:02}", m0 / 12, m0 % 12 + 1),
                value: ((base + wave + wobble(seed, i) * amp * 0.3) * 10.0).round() / 10.0,
            }
        })
        .collect();
    Series { label: label.into(), unit: "%".into(), source: source.into(), points }
}

pub fn sample() -> Report {
    let nations = BASE
        .iter()
        .map(|(code, gr, inf, jobs, inc, debt, bal)| Nation {
            code: code.to_string(),
            name: nation_name(code).unwrap_or(code).to_string(),
            series: [
                (Gauge::Growth, *gr),
                (Gauge::Inflation, *inf),
                (Gauge::Jobs, *jobs),
                (Gauge::Income, *inc),
                (Gauge::Debt, *debt),
                (Gauge::Balance, *bal),
            ]
            .into_iter()
            .map(|(g, b)| (g, yearly(code, g, b)))
            .collect(),
        })
        .collect();
    let euro = vec![
        monthly("Euro-area prices, year on year", "Eurostat", (2023, 9), 26, 2.4, 1.2, 11),
        monthly("Euro-area energy prices, year on year", "Eurostat", (2023, 9), 26, -1.0, 6.0, 12),
        monthly("Euro-area unemployment", "Eurostat", (2023, 9), 26, 6.4, 0.3, 13),
        monthly("Euro-area growth, year on year", "Eurostat", (2023, 9), 26, 1.0, 0.7, 14),
    ];
    let places = EUROPE
        .iter()
        .map(|(_, code, name)| {
            let seed = seed_of(code);
            let base = 1.0 + (seed % 55) as f64 / 10.0;
            let mut series =
                monthly(&format!("{name} prices, year on year"), "Eurostat", (2024, 1), 22, base, 1.0, seed);
            series.label = format!("{name} prices, year on year");
            Place { code: code.to_string(), name: name.to_string(), series }
        })
        .collect();
    let armenia = vec![
        monthly("Consumer prices, year on year", "Armstat", (2024, 1), 22, 0.8, 0.9, 21),
        monthly("Economic activity, year on year", "Armstat", (2024, 1), 22, 7.5, 3.0, 22),
    ];
    Report { nations, euro, places, armenia, problems: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_has_every_gauge_and_ranks() {
        let r = sample();
        assert_eq!(r.nations.len(), NATIONS.len());
        for g in Gauge::ALL {
            let ranked = r.ranked(g);
            assert_eq!(ranked.len(), NATIONS.len(), "{g:?}");
            let top = r.figure(g, &ranked[0]).unwrap().0;
            let last = r.figure(g, ranked.last().unwrap()).unwrap().0;
            assert!(top >= last);
        }
        assert!(r.places.len() > 25 && !r.armenia.is_empty());
        assert_eq!(r.latest_year(Gauge::Growth).as_deref(), Some("2024"));
    }
}
