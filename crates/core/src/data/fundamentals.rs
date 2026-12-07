//! Company numbers for Key stats, from Finnhub (needs a free key):
//! market cap, P/E, dividend yield, beta, the 52-week range, the company
//! name and industry, and the next earnings date.
//!
//! Without a key, the UI still works out the 52-week range from the daily
//! price history.

use chrono::{Duration as Days, NaiveDate, Utc};
use serde::Deserialize;

use super::keycheck::network;

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Fundamentals {
    pub name: Option<String>,
    pub industry: Option<String>,
    /// US dollars.
    pub market_cap: Option<f64>,
    pub pe: Option<f64>,
    /// Percent, e.g. 0.45 for 0.45%.
    pub dividend_yield: Option<f64>,
    pub beta: Option<f64>,
    pub week52: Option<(f64, f64)>,
    pub earnings: Option<Earnings>,
    /// Earnings per share over the last 12 months, and their yearly growth
    /// over five years in percent, for the Graham value.
    pub eps_ttm: Option<f64>,
    pub eps_growth_5y: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Earnings {
    pub date: NaiveDate,
    /// "bmo" before the open, "amc" after the close, "dmh" during hours.
    pub hour: String,
}

impl Earnings {
    pub fn when(&self) -> &'static str {
        match self.hour.as_str() {
            "bmo" => "before the open",
            "amc" => "after the close",
            "dmh" => "during the day",
            _ => "",
        }
    }
}

#[derive(Deserialize)]
struct MetricRoot {
    #[serde(default)]
    metric: Metrics,
}
#[derive(Deserialize, Default)]
struct Metrics {
    #[serde(rename = "52WeekHigh")]
    high: Option<f64>,
    #[serde(rename = "52WeekLow")]
    low: Option<f64>,
    #[serde(rename = "peTTM")]
    pe_ttm: Option<f64>,
    #[serde(rename = "peBasicExclExtraTTM")]
    pe_basic: Option<f64>,
    #[serde(rename = "dividendYieldIndicatedAnnual")]
    div_yield: Option<f64>,
    beta: Option<f64>,
    /// Millions of dollars.
    #[serde(rename = "marketCapitalization")]
    market_cap: Option<f64>,
    #[serde(rename = "epsTTM")]
    eps_ttm: Option<f64>,
    #[serde(rename = "epsExclExtraItemsTTM")]
    eps_excl: Option<f64>,
    #[serde(rename = "epsGrowth5Y")]
    eps_growth_5y: Option<f64>,
}

pub fn parse_metrics(text: &str, f: &mut Fundamentals) {
    let Ok(root) = serde_json::from_str::<MetricRoot>(text) else { return };
    let m = root.metric;
    f.week52 = m.low.zip(m.high);
    // A P/E only means something when earnings are positive.
    f.pe = m.pe_ttm.or(m.pe_basic).filter(|p| *p > 0.0);
    f.dividend_yield = m.div_yield.filter(|d| *d > 0.0);
    f.beta = m.beta;
    f.market_cap = f.market_cap.or(m.market_cap.map(|c| c * 1e6));
    f.eps_ttm = m.eps_ttm.or(m.eps_excl).filter(|e| e.is_finite());
    f.eps_growth_5y = m.eps_growth_5y.filter(|g| g.is_finite());
}

#[derive(Deserialize)]
struct Profile {
    name: Option<String>,
    #[serde(rename = "finnhubIndustry")]
    industry: Option<String>,
    #[serde(rename = "marketCapitalization")]
    market_cap: Option<f64>,
}

pub fn parse_profile(text: &str, f: &mut Fundamentals) {
    let Ok(p) = serde_json::from_str::<Profile>(text) else { return };
    f.name = p.name.filter(|n| !n.is_empty());
    f.industry = p.industry.filter(|n| !n.is_empty());
    if let Some(c) = p.market_cap.filter(|c| *c > 0.0) {
        f.market_cap = Some(c * 1e6);
    }
}

#[derive(Deserialize)]
struct Calendar {
    #[serde(default, rename = "earningsCalendar")]
    items: Vec<CalItem>,
}
#[derive(Deserialize)]
struct CalItem {
    date: String,
    #[serde(default)]
    hour: String,
}

/// The soonest earnings date on or after `today`.
pub fn parse_earnings(text: &str, today: NaiveDate) -> Option<Earnings> {
    let cal: Calendar = serde_json::from_str(text).ok()?;
    cal.items
        .into_iter()
        .filter_map(|i| Some(Earnings { date: NaiveDate::parse_from_str(&i.date, "%Y-%m-%d").ok()?, hour: i.hour }))
        .filter(|e| e.date >= today)
        .min_by_key(|e| e.date)
}

async fn get(client: &reqwest::Client, key: &str, path: &str, query: &[(&str, &str)]) -> Result<String, String> {
    let resp = client
        .get(format!("https://finnhub.io/api/v1/{path}"))
        .query(query)
        .header("X-Finnhub-Token", key)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => resp.text().await.map_err(network),
        401 | 403 => Err("Finnhub rejected the key".into()),
        429 => Err("Finnhub's free limit was reached; trying again soon".into()),
        c => Err(format!("Finnhub error {c}")),
    }
}

pub async fn fetch(client: &reqwest::Client, symbol: &str, key: Option<String>) -> Result<Fundamentals, String> {
    let Some(key) = key else {
        return Err("Add a free Finnhub key (keys command) for P/E, market cap and earnings.".into());
    };
    let today = Utc::now().date_naive();
    let until = (today + Days::days(120)).to_string();
    let from = today.to_string();
    let metric_q = [("symbol", symbol), ("metric", "all")];
    let profile_q = [("symbol", symbol)];
    let calendar_q = [("symbol", symbol), ("from", from.as_str()), ("to", until.as_str())];
    let (metrics, profile, calendar) = tokio::join!(
        get(client, &key, "stock/metric", &metric_q),
        get(client, &key, "stock/profile2", &profile_q),
        get(client, &key, "calendar/earnings", &calendar_q),
    );
    let mut f = Fundamentals::default();
    // Each part is optional; only fail when all three did.
    let mut errors = Vec::new();
    match profile {
        Ok(t) => parse_profile(&t, &mut f),
        Err(e) => errors.push(e),
    }
    match metrics {
        Ok(t) => parse_metrics(&t, &mut f),
        Err(e) => errors.push(e),
    }
    match calendar {
        Ok(t) => f.earnings = parse_earnings(&t, today),
        Err(e) => errors.push(e),
    }
    if errors.len() == 3 { Err(errors.remove(0)) } else { Ok(f) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_metrics_and_profile() {
        let mut f = Fundamentals::default();
        parse_profile(
            r#"{"name":"Apple Inc","finnhubIndustry":"Technology","marketCapitalization":3500000.5,"ticker":"AAPL"}"#,
            &mut f,
        );
        parse_metrics(
            r#"{"metric":{"52WeekHigh":260.1,"52WeekLow":169.2,"peTTM":35.4,"dividendYieldIndicatedAnnual":0.42,"beta":1.2,"marketCapitalization":1},"symbol":"AAPL"}"#,
            &mut f,
        );
        assert_eq!(f.name.as_deref(), Some("Apple Inc"));
        assert_eq!(f.week52, Some((169.2, 260.1)));
        assert_eq!(f.pe, Some(35.4));
        assert_eq!(f.market_cap, Some(3_500_000.5e6), "profile's market cap wins");
        let mut loss = Fundamentals::default();
        parse_metrics(r#"{"metric":{"peTTM":-12.0}}"#, &mut loss);
        assert_eq!(loss.pe, None, "negative P/E means losses, not a ratio");
    }

    #[test]
    fn finds_the_next_earnings_date() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 2).unwrap();
        let body = r#"{"earningsCalendar":[{"date":"2027-04-30","hour":"amc","symbol":"AAPL"},{"date":"2027-01-28","hour":"amc","symbol":"AAPL"},{"date":"2026-10-30","hour":"amc","symbol":"AAPL"}]}"#;
        let e = parse_earnings(body, today).unwrap();
        assert_eq!(e.date.to_string(), "2027-01-28");
        assert_eq!(e.when(), "after the close");
        assert_eq!(parse_earnings(r#"{"earningsCalendar":[]}"#, today), None);
    }
}
