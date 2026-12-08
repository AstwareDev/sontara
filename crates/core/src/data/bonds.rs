//! The yield on top-rated (AAA) US corporate bonds, for the Graham value.
//!
//! From the St. Louis Fed (Moody's Seasoned Aaa Corporate Bond Yield).
//! The daily series (DAAA) is read first, so the rate is at most a few days
//! old; the monthly one (AAA) is the fallback. FRED's chart download needs
//! no key.

use super::keycheck::network;

const SERIES: [&str; 2] = ["DAAA", "AAA"];

/// The latest yield in percent, and the day it is for (YYYY-MM-DD).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct BondYield {
    pub percent: f64,
    pub date: String,
}

/// The last row with a number in it. FRED writes "." for missing months;
/// the header row has no number, so it is skipped too.
pub fn parse(csv: &str) -> Option<BondYield> {
    csv.lines().rev().find_map(|line| {
        let (date, value) = line.split_once(',')?;
        let percent: f64 = value.trim().parse().ok()?;
        (percent > 0.0 && percent < 30.0).then(|| BondYield { percent, date: date.trim().to_string() })
    })
}

async fn series(client: &reqwest::Client, id: &str) -> Result<BondYield, String> {
    let url = format!("https://fred.stlouisfed.org/graph/fredgraph.csv?id={id}");
    let resp = client.get(url).send().await.map_err(network)?;
    if !resp.status().is_success() {
        return Err(format!("FRED answered with error {}", resp.status().as_u16()));
    }
    let text = resp.text().await.map_err(network)?;
    parse(&text).ok_or_else(|| "FRED sent no bond yield".to_string())
}

/// The newest AAA yield: daily if FRED has it, else monthly.
pub async fn aaa(client: &reqwest::Client) -> Result<BondYield, String> {
    let mut last = String::new();
    for id in SERIES {
        match series(client, id).await {
            Ok(y) => return Ok(y),
            Err(e) => last = e,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_real_value() {
        let csv = "observation_date,AAA\n2026-09-01,5.21\n2026-10-01,5.32\n2026-11-01,.\n";
        assert_eq!(parse(csv), Some(BondYield { percent: 5.32, date: "2026-10-01".into() }));
        assert_eq!(parse("observation_date,AAA\n"), None);
        // The daily series skips holidays with a ".".
        let daily = "observation_date,DAAA\n2026-12-03,5.40\n2026-12-04,5.38\n2026-12-07,.\n";
        assert_eq!(parse(daily), Some(BondYield { percent: 5.38, date: "2026-12-04".into() }));
    }
}
