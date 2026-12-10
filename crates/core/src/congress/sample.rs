//! Made-up filings with the real shapes, for tests, screenshots and the
//! desktop app's design preview. Never shown as real data.

use super::*;

/// name, party, chamber, state
const MEMBERS: &[(&str, &str, &str, &str)] = &[
    ("Marjorie Vale", "R", "House", "GA"),
    ("Daniel Okafor", "D", "House", "CA"),
    ("Priya Raman", "D", "Senate", "NY"),
    ("Tom Hargrove", "R", "Senate", "TX"),
    ("Linda Castellan", "D", "House", "FL"),
    ("Ethan Marsh", "R", "House", "OH"),
    ("Sofia Berg", "I", "Senate", "VT"),
    ("Raymond Cole", "R", "House", "TN"),
];

/// ticker, company
const STOCKS: &[(&str, &str)] = &[
    ("NVDA", "NVIDIA Corp"),
    ("MSFT", "Microsoft Corp"),
    ("AAPL", "Apple Inc"),
    ("LMT", "Lockheed Martin"),
    ("XOM", "Exxon Mobil"),
    ("PFE", "Pfizer Inc"),
    ("TSLA", "Tesla Inc"),
    ("JPM", "JPMorgan Chase"),
    ("AMZN", "Amazon.com"),
    ("PLTR", "Palantir Technologies"),
];

const BRACKETS: &[(i64, Option<i64>)] = &[
    (1_001, Some(15_000)),
    (15_001, Some(50_000)),
    (50_001, Some(100_000)),
    (100_001, Some(250_000)),
    (250_001, Some(500_000)),
    (1_000_001, Some(5_000_000)),
];

/// Filings across about three weeks, newest first.
pub fn sample() -> Report {
    let mut trades = Vec::new();
    let base = chrono::NaiveDate::from_ymd_opt(2026, 12, 9).expect("a real date");
    // A small deterministic mix, no random numbers needed.
    let mut seed: u64 = 7;
    let mut next = |n: usize| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((seed >> 33) as usize) % n
    };
    for i in 0..64usize {
        let (name, p, ch, st) = MEMBERS[next(MEMBERS.len())];
        let (sym, asset) = STOCKS[next(STOCKS.len())];
        let (low, high) = BRACKETS[next(BRACKETS.len())];
        let kind = match next(10) {
            0..=5 => Kind::Buy,
            6..=8 => Kind::Sell,
            _ => Kind::Exchange,
        };
        let gap = 3 + next(70) as i64;
        let filed = base - chrono::Days::new((i / 3) as u64);
        let traded = filed - chrono::Days::new(gap as u64);
        trades.push(Trade {
            id: format!("sample-{i}"),
            name: name.into(),
            party: p.into(),
            chamber: ch.into(),
            state: st.into(),
            ticker: Some(sym.into()),
            asset: asset.into(),
            kind,
            owner: ["self", "spouse", "joint", "child"][i % 4].into(),
            low,
            high,
            traded: traded.to_string(),
            filed: filed.to_string(),
            gap: Some(gap),
            url: None,
        });
    }
    Report { trades: tidy(trades), source: "sample".into(), problems: Vec::new() }
}
