//! Macroeconomics: how fast economies grow, how fast prices rise, how many
//! people have no work, and what a person earns, country by country.
//!
//! Three free sources, none needs a key:
//!
//! - **World Bank** (api.worldbank.org): yearly figures for a few dozen
//!   economies: growth, inflation, unemployment, income per person, public
//!   debt and the current account.
//! - **Eurostat** (ec.europa.eu/eurostat): monthly and quarterly euro-area
//!   figures (prices, energy prices, unemployment, growth), and prices
//!   month by month in every European country.
//! - **Armstat** (statbank.armstat.am, ArmStatBank): Armenia's own monthly
//!   prices and economic activity, ahead of the World Bank's yearly figure.
//!
//! Oil is part of macro too: the oil screens ([`crate::oil`]) are the
//! energy page of this view.
//!
//! Every source is asked at once. One that fails is listed in
//! [`Report::problems`] and the rest still show. Armstat's tables are found
//! by reading each table's own description first, so a renamed value there
//! is caught and reported rather than guessed.

mod armstat;
pub mod compare;
mod sample;
pub mod stat;

pub use sample::sample;

use serde::Serialize;

use crate::data::keycheck::network;

/// Who to thank on screen, as each source asks.
pub const CREDITS: &str =
    "World Bank (CC BY 4.0) · Eurostat · ArmStatBank (National Statistical Committee of Armenia) · oil: see Energy";

const WORLD_BANK: &str = "https://api.worldbank.org/v2/country";
const EUROSTAT: &str = "https://ec.europa.eu/eurostat/api/dissemination/statistics/1.0/data";

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Point {
    /// "2024", "2025-03" or "2025-Q2": sorts in time order as text.
    pub period: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Series {
    pub label: String,
    pub unit: String,
    pub source: String,
    /// Oldest first.
    pub points: Vec<Point>,
}

impl Series {
    pub fn latest(&self) -> Option<&Point> {
        self.points.last()
    }

    /// The figure before the latest one.
    pub fn before(&self) -> Option<&Point> {
        self.points.len().checked_sub(2).and_then(|i| self.points.get(i))
    }

    /// How far the latest figure moved from the one before it.
    pub fn change(&self) -> Option<f64> {
        Some(self.latest()?.value - self.before()?.value)
    }

    pub fn values(&self) -> Vec<f64> {
        self.points.iter().map(|p| p.value).collect()
    }
}

/// One thing measured for a country.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Gauge {
    Growth,
    Inflation,
    Jobs,
    Income,
    Debt,
    Balance,
}

impl Gauge {
    pub const ALL: [Gauge; 6] =
        [Gauge::Growth, Gauge::Inflation, Gauge::Jobs, Gauge::Income, Gauge::Debt, Gauge::Balance];

    pub fn name(self) -> &'static str {
        match self {
            Gauge::Growth => "Growth",
            Gauge::Inflation => "Inflation",
            Gauge::Jobs => "Unemployment",
            Gauge::Income => "Income per person",
            Gauge::Debt => "Public debt",
            Gauge::Balance => "Current account",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Gauge::Growth => "growth",
            Gauge::Inflation => "inflation",
            Gauge::Jobs => "jobs",
            Gauge::Income => "income",
            Gauge::Debt => "debt",
            Gauge::Balance => "balance",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Gauge::Growth | Gauge::Inflation | Gauge::Jobs => "%",
            Gauge::Income => "US$",
            Gauge::Debt | Gauge::Balance => "% of GDP",
        }
    }

    /// The World Bank's code for it.
    pub fn indicator(self) -> &'static str {
        match self {
            Gauge::Growth => "NY.GDP.MKTP.KD.ZG",
            Gauge::Inflation => "FP.CPI.TOTL.ZG",
            Gauge::Jobs => "SL.UEM.TOTL.ZS",
            Gauge::Income => "NY.GDP.PCAP.CD",
            Gauge::Debt => "GC.DOD.TOTL.GD.ZS",
            Gauge::Balance => "BN.CAB.XOKA.GD.ZS",
        }
    }

    /// One sentence on what it is, in plain words.
    pub fn about(self) -> &'static str {
        match self {
            Gauge::Growth => "How much more an economy produced than the year before, after prices (real GDP).",
            Gauge::Inflation => "How much consumer prices rose over the year. Central banks mostly aim for about 2%.",
            Gauge::Jobs => "Share of people who want work and can't find it.",
            Gauge::Income => "What the economy produces per person, in current US dollars.",
            Gauge::Debt => "What the central government owes, as a share of a year's output.",
            Gauge::Balance => {
                "What a country earns from the world minus what it pays out. Below zero, it borrows from abroad."
            }
        }
    }

    /// Whether a higher figure is the better news.
    pub fn higher_is_better(self) -> Option<bool> {
        match self {
            Gauge::Growth | Gauge::Income | Gauge::Balance => Some(true),
            Gauge::Jobs | Gauge::Debt => Some(false),
            // Neither: too low is as bad as too high.
            Gauge::Inflation => None,
        }
    }

    pub fn parse(s: &str) -> Option<Gauge> {
        Some(match s.to_ascii_lowercase().as_str() {
            "growth" | "gdp" => Gauge::Growth,
            "inflation" | "prices" | "cpi" => Gauge::Inflation,
            "jobs" | "unemployment" | "work" => Gauge::Jobs,
            "income" | "wealth" | "pcap" => Gauge::Income,
            "debt" => Gauge::Debt,
            "balance" | "trade" | "current" => Gauge::Balance,
            _ => return None,
        })
    }
}

/// What the macro screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default)]
pub enum Scope {
    /// One gauge for every country on the world map.
    #[default]
    World,
    /// Prices month by month in every European country (Eurostat).
    Europe,
    /// Armenia, from Armstat and the World Bank.
    Armenia,
}

impl Scope {
    pub const ALL: [Scope; 3] = [Scope::World, Scope::Europe, Scope::Armenia];

    pub fn name(self) -> &'static str {
        match self {
            Scope::World => "World",
            Scope::Europe => "Europe",
            Scope::Armenia => "Armenia",
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Scope::World => "world",
            Scope::Europe => "europe",
            Scope::Armenia => "armenia",
        }
    }
}

/// A word typed after `macro`: a gauge, or one of the other pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Gauge(Gauge),
    Europe,
    Armenia,
    /// Oil, which has its own screens.
    Energy,
}

impl Page {
    /// The word for commands and saved tabs.
    pub fn word(self) -> &'static str {
        match self {
            Page::Gauge(g) => g.word(),
            Page::Europe => "europe",
            Page::Armenia => "armenia",
            Page::Energy => "energy",
        }
    }

    pub fn parse(s: &str) -> Option<Page> {
        match s.to_ascii_lowercase().as_str() {
            "europe" | "eu" | "euro" | "eurostat" => Some(Page::Europe),
            "armenia" | "am" | "armstat" => Some(Page::Armenia),
            "energy" | "oil" => Some(Page::Energy),
            other => Gauge::parse(other).map(Page::Gauge),
        }
    }
}

/// An economy the World Bank reports on.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Nation {
    /// ISO 3166 two letters: the key the world map and the flags use.
    pub code: String,
    pub name: String,
    pub series: Vec<(Gauge, Series)>,
}

impl Nation {
    pub fn get(&self, g: Gauge) -> Option<&Series> {
        self.series.iter().find(|(x, s)| *x == g && !s.points.is_empty()).map(|(_, s)| s)
    }
}

/// A European country's prices month by month.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Place {
    pub code: String,
    pub name: String,
    pub series: Series,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    pub nations: Vec<Nation>,
    /// Euro area: prices, energy prices, unemployment, growth.
    pub euro: Vec<Series>,
    /// Consumer prices in each European country.
    pub places: Vec<Place>,
    /// Armstat: monthly prices and activity.
    pub armenia: Vec<Series>,
    pub problems: Vec<String>,
}

/// Where a figure is on a scale, for colours: 0 is the low end, 1 the high.
pub fn rank_of(values: &[f64], v: f64) -> f64 {
    let (lo, hi) = values.iter().fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(*x), h.max(*x)));
    if hi > lo { ((v - lo) / (hi - lo)).clamp(0.0, 1.0) } else { 0.5 }
}

impl Report {
    pub fn nation(&self, code: &str) -> Option<&Nation> {
        self.nations.iter().find(|n| n.code == code)
    }

    pub fn place(&self, code: &str) -> Option<&Place> {
        self.places.iter().find(|n| n.code == code)
    }

    pub fn is_empty(&self) -> bool {
        self.nations.is_empty() && self.euro.is_empty() && self.places.is_empty() && self.armenia.is_empty()
    }

    /// The latest figure and its period.
    pub fn figure(&self, g: Gauge, code: &str) -> Option<(f64, &str)> {
        let p = self.nation(code)?.get(g)?.latest()?;
        Some((p.value, p.period.as_str()))
    }

    /// Countries that have a figure for the gauge, the highest first.
    pub fn ranked(&self, g: Gauge) -> Vec<String> {
        let mut v: Vec<(f64, &str)> =
            self.nations.iter().filter_map(|n| Some((n.get(g)?.latest()?.value, n.code.as_str()))).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        v.into_iter().map(|(_, c)| c.to_string()).collect()
    }

    /// Every latest figure for the gauge, for scaling colours.
    pub fn spread(&self, g: Gauge) -> Vec<f64> {
        self.nations.iter().filter_map(|n| Some(n.get(g)?.latest()?.value)).collect()
    }

    /// European countries, highest prices first.
    pub fn ranked_places(&self) -> Vec<String> {
        let mut v: Vec<(f64, &str)> =
            self.places.iter().filter_map(|p| Some((p.series.latest()?.value, p.code.as_str()))).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(b.1)));
        v.into_iter().map(|(_, c)| c.to_string()).collect()
    }

    pub fn place_spread(&self) -> Vec<f64> {
        self.places.iter().filter_map(|p| Some(p.series.latest()?.value)).collect()
    }

    /// The countries a screen lists, in order.
    pub fn items(&self, scope: Scope, g: Gauge) -> Vec<String> {
        match scope {
            Scope::World => self.ranked(g),
            Scope::Europe => self.ranked_places(),
            Scope::Armenia => Vec::new(),
        }
    }

    /// The most recent year the World Bank has for any country on the gauge.
    pub fn latest_year(&self, g: Gauge) -> Option<String> {
        self.nations.iter().filter_map(|n| n.get(g)?.latest().map(|p| p.period.clone())).max()
    }

    /// The median of the latest figures: a middle for the world.
    pub fn median(&self, g: Gauge) -> Option<f64> {
        let mut v = self.spread(g);
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        Some(if v.len() % 2 == 1 { v[v.len() / 2] } else { (v[v.len() / 2 - 1] + v[v.len() / 2]) / 2.0 })
    }
}

/// The economies asked for: ISO two letters, ISO three letters, name.
/// The big ones, Armenia and its neighbours, and the oil states.
pub const NATIONS: &[(&str, &str, &str)] = &[
    ("US", "USA", "United States"),
    ("CN", "CHN", "China"),
    ("JP", "JPN", "Japan"),
    ("DE", "DEU", "Germany"),
    ("IN", "IND", "India"),
    ("GB", "GBR", "United Kingdom"),
    ("FR", "FRA", "France"),
    ("IT", "ITA", "Italy"),
    ("CA", "CAN", "Canada"),
    ("BR", "BRA", "Brazil"),
    ("RU", "RUS", "Russia"),
    ("KR", "KOR", "South Korea"),
    ("AU", "AUS", "Australia"),
    ("MX", "MEX", "Mexico"),
    ("ES", "ESP", "Spain"),
    ("ID", "IDN", "Indonesia"),
    ("NL", "NLD", "Netherlands"),
    ("SA", "SAU", "Saudi Arabia"),
    ("TR", "TUR", "Türkiye"),
    ("CH", "CHE", "Switzerland"),
    ("PL", "POL", "Poland"),
    ("SE", "SWE", "Sweden"),
    ("NO", "NOR", "Norway"),
    ("AR", "ARG", "Argentina"),
    ("ZA", "ZAF", "South Africa"),
    ("NG", "NGA", "Nigeria"),
    ("EG", "EGY", "Egypt"),
    ("AE", "ARE", "United Arab Emirates"),
    ("IR", "IRN", "Iran"),
    ("IL", "ISR", "Israel"),
    ("UA", "UKR", "Ukraine"),
    ("KZ", "KAZ", "Kazakhstan"),
    ("AZ", "AZE", "Azerbaijan"),
    ("GE", "GEO", "Georgia"),
    ("AM", "ARM", "Armenia"),
    ("VE", "VEN", "Venezuela"),
];

pub fn nation_name(code: &str) -> Option<&'static str> {
    NATIONS.iter().find(|n| n.0 == code).map(|n| n.2)
}

/// European countries Eurostat reports prices for: Eurostat's code, ours, name.
pub const EUROPE: &[(&str, &str, &str)] = &[
    ("AT", "AT", "Austria"),
    ("BE", "BE", "Belgium"),
    ("BG", "BG", "Bulgaria"),
    ("HR", "HR", "Croatia"),
    ("CY", "CY", "Cyprus"),
    ("CZ", "CZ", "Czechia"),
    ("DK", "DK", "Denmark"),
    ("EE", "EE", "Estonia"),
    ("FI", "FI", "Finland"),
    ("FR", "FR", "France"),
    ("DE", "DE", "Germany"),
    ("EL", "GR", "Greece"),
    ("HU", "HU", "Hungary"),
    ("IE", "IE", "Ireland"),
    ("IT", "IT", "Italy"),
    ("LV", "LV", "Latvia"),
    ("LT", "LT", "Lithuania"),
    ("LU", "LU", "Luxembourg"),
    ("MT", "MT", "Malta"),
    ("NL", "NL", "Netherlands"),
    ("PL", "PL", "Poland"),
    ("PT", "PT", "Portugal"),
    ("RO", "RO", "Romania"),
    ("SK", "SK", "Slovakia"),
    ("SI", "SI", "Slovenia"),
    ("ES", "ES", "Spain"),
    ("SE", "SE", "Sweden"),
    ("IS", "IS", "Iceland"),
    ("NO", "NO", "Norway"),
    ("CH", "CH", "Switzerland"),
    ("TR", "TR", "Türkiye"),
];

// ------------------------------------------------------------------ fetch

/// Asks every source at once. Fails only when every one of them failed.
pub async fn fetch(client: &reqwest::Client) -> Result<Report, String> {
    let (wb, euro, places, armenia) = tokio::join!(
        futures_util::future::join_all(Gauge::ALL.map(|g| world_bank(client, g))),
        euro_area(client),
        european_prices(client),
        armstat::fetch(client),
    );
    let mut report = Report {
        nations: NATIONS
            .iter()
            .map(|(c, _, n)| Nation { code: c.to_string(), name: n.to_string(), series: Vec::new() })
            .collect(),
        ..Report::default()
    };
    for (g, result) in Gauge::ALL.into_iter().zip(wb) {
        match result {
            Ok(by_country) => {
                for (code, points) in by_country {
                    if let Some(n) = report.nations.iter_mut().find(|n| n.code == code) {
                        n.series.push((
                            g,
                            Series {
                                label: g.name().into(),
                                unit: g.unit().into(),
                                source: "World Bank".into(),
                                points,
                            },
                        ));
                    }
                }
            }
            Err(e) => report.problems.push(format!("World Bank ({}): {e}", g.name().to_lowercase())),
        }
    }
    report.nations.retain(|n| !n.series.is_empty());
    match euro {
        Ok((series, problems)) => {
            report.euro = series;
            report.problems.extend(problems);
        }
        Err(e) => report.problems.push(format!("Eurostat (euro area): {e}")),
    }
    match places {
        Ok(p) => report.places = p,
        Err(e) => report.problems.push(format!("Eurostat (prices by country): {e}")),
    }
    match armenia {
        Ok((series, problems)) => {
            report.armenia = series;
            report.problems.extend(problems);
        }
        Err(e) => report.problems.push(format!("Armstat: {e}")),
    }
    if report.is_empty() {
        return Err(format!("No macro source answered. {}", report.problems.join(" ")));
    }
    Ok(report)
}

async fn get_text(client: &reqwest::Client, url: &str, query: &[(&str, String)]) -> Result<String, String> {
    let resp = client.get(url).query(query).send().await.map_err(network)?;
    if !resp.status().is_success() {
        return Err(format!("answered with error {}", resp.status().as_u16()));
    }
    resp.text().await.map_err(network)
}

/// One World Bank indicator for every country asked for: (ISO2, points).
async fn world_bank(client: &reqwest::Client, g: Gauge) -> Result<Vec<(String, Vec<Point>)>, String> {
    use chrono::Datelike;
    let year = chrono::Utc::now().year();
    let codes = NATIONS.iter().map(|n| n.0).collect::<Vec<_>>().join(";");
    let url = format!("{WORLD_BANK}/{codes}/indicator/{}", g.indicator());
    let query =
        [("format", "json".to_string()), ("per_page", "5000".to_string()), ("date", format!("{}:{year}", year - 14))];
    parse_world_bank(&get_text(client, &url, &query).await?)
}

/// World Bank answers `[paging, [rows]]`, or `[{"message":[…]}]` on a bad call.
pub fn parse_world_bank(body: &str) -> Result<Vec<(String, Vec<Point>)>, String> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|_| "sent something that isn't the expected data".to_string())?;
    let rows = v.get(1).and_then(|r| r.as_array()).ok_or_else(|| {
        v[0]["message"][0]["value"].as_str().map(|m| format!("said: {m}")).unwrap_or_else(|| "sent no figures".into())
    })?;
    let mut by: Vec<(String, Vec<Point>)> = Vec::new();
    for row in rows {
        let (Some(code), Some(date), Some(value)) =
            (row["country"]["id"].as_str(), row["date"].as_str(), row["value"].as_f64())
        else {
            continue;
        };
        if !value.is_finite() {
            continue;
        }
        let point = Point { period: date.to_string(), value };
        match by.iter_mut().find(|(c, _)| c == code) {
            Some((_, pts)) => pts.push(point),
            None => by.push((code.to_string(), vec![point])),
        }
    }
    for (_, pts) in &mut by {
        pts.sort_by(|a, b| a.period.cmp(&b.period));
    }
    Ok(by)
}

/// One Eurostat table: the cube, filtered by the codes given.
async fn eurostat(
    client: &reqwest::Client,
    dataset: &str,
    filters: &[(&str, &str)],
    since: &str,
) -> Result<stat::Cube, String> {
    let mut query: Vec<(&str, String)> = vec![("format", "JSON".into()), ("lang", "EN".into())];
    query.extend(filters.iter().map(|(k, v)| (*k, v.to_string())));
    query.push(("sinceTimePeriod", since.into()));
    stat::parse(&get_text(client, &format!("{EUROSTAT}/{dataset}"), &query).await?)
}

/// A cube of one place over time as a series. The time dimension is "time".
fn series_of(cube: &stat::Cube, label: &str, unit: &str) -> Series {
    let mut points: Vec<Point> = cube
        .cells()
        .into_iter()
        .filter_map(|c| {
            let t = cube.dim("time")?;
            Some(Point { period: c.codes[t].to_string(), value: c.value })
        })
        .collect();
    points.sort_by(|a, b| a.period.cmp(&b.period));
    points.dedup_by(|a, b| a.period == b.period);
    Series { label: label.into(), unit: unit.into(), source: "Eurostat".into(), points }
}

async fn euro_area(client: &reqwest::Client) -> Result<(Vec<Series>, Vec<String>), String> {
    let (prices, energy, jobs, growth) = tokio::join!(
        eurostat(client, "prc_hicp_manr", &[("coicop", "CP00"), ("geo", "EA")], "2022-01"),
        eurostat(client, "prc_hicp_manr", &[("coicop", "NRG"), ("geo", "EA")], "2022-01"),
        eurostat(
            client,
            "une_rt_m",
            &[("geo", "EA"), ("s_adj", "SA"), ("age", "TOTAL"), ("unit", "PC_ACT"), ("sex", "T")],
            "2022-01",
        ),
        eurostat(
            client,
            "namq_10_gdp",
            &[("geo", "EA"), ("unit", "CLV_PCH_SM"), ("s_adj", "SCA"), ("na_item", "B1GQ")],
            "2019-Q1",
        ),
    );
    let mut series = Vec::new();
    let mut problems = Vec::new();
    for (label, unit, got) in [
        ("Euro-area prices, year on year", "%", prices),
        ("Euro-area energy prices, year on year", "%", energy),
        ("Euro-area unemployment", "%", jobs),
        ("Euro-area growth, year on year", "%", growth),
    ] {
        match got {
            Ok(cube) => {
                let s = series_of(&cube, label, unit);
                if s.points.is_empty() {
                    problems.push(format!("Eurostat ({label}): no figures"));
                } else {
                    series.push(s);
                }
            }
            Err(e) => problems.push(format!("Eurostat ({label}): {e}")),
        }
    }
    if series.is_empty() {
        return Err(problems.join(" "));
    }
    Ok((series, problems))
}

async fn european_prices(client: &reqwest::Client) -> Result<Vec<Place>, String> {
    let geos: Vec<String> = EUROPE.iter().map(|e| e.0.to_string()).collect();
    let mut query: Vec<(&str, String)> = vec![
        ("format", "JSON".into()),
        ("lang", "EN".into()),
        ("coicop", "CP00".into()),
        ("sinceTimePeriod", "2023-01".into()),
    ];
    query.extend(geos.into_iter().map(|g| ("geo", g)));
    let cube = stat::parse(&get_text(client, &format!("{EUROSTAT}/prc_hicp_manr"), &query).await?)?;
    Ok(places_of(&cube))
}

/// Splits a (geo, time) cube into one series per European country.
pub fn places_of(cube: &stat::Cube) -> Vec<Place> {
    let (Some(g), Some(t)) = (cube.dim("geo"), cube.dim("time")) else { return Vec::new() };
    let mut out: Vec<Place> = Vec::new();
    for c in cube.cells() {
        let Some((_, ours, name)) = EUROPE.iter().find(|e| e.0 == c.codes[g]) else { continue };
        let point = Point { period: c.codes[t].to_string(), value: c.value };
        match out.iter_mut().find(|p| p.code == *ours) {
            Some(p) => p.series.points.push(point),
            None => out.push(Place {
                code: ours.to_string(),
                name: name.to_string(),
                series: Series {
                    label: format!("{name} prices, year on year"),
                    unit: "%".into(),
                    source: "Eurostat".into(),
                    points: vec![point],
                },
            }),
        }
    }
    for p in &mut out {
        p.series.points.sort_by(|a, b| a.period.cmp(&b.period));
    }
    out
}

// ------------------------------------------------------------------ words

/// A figure for a screen: "3.2", "−0.4", "47 200".
pub fn number(v: f64, unit: &str) -> String {
    if unit == "US$" {
        let n = v.round() as i64;
        let s = n.abs().to_string();
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(' ');
            }
            out.push(ch);
        }
        return if n < 0 { format!("−{out}") } else { out };
    }
    let s = format!("{:.1}", v.abs());
    if v < -0.049 { format!("−{s}") } else { s }
}

/// "2024", "2025-03" or "2025-Q2" as words: "2024", "Mar 2025", "Q2 2025".
pub fn period_name(p: &str) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    if let Some((y, rest)) = p.split_once('-') {
        if let Some(q) = rest.strip_prefix('Q') {
            return format!("Q{q} {y}");
        }
        if let Ok(m) = rest.parse::<usize>()
            && (1..=12).contains(&m)
        {
            return format!("{} {y}", M[m - 1]);
        }
    }
    p.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn world_bank_rows_become_series_by_country() {
        let body = r#"[{"page":1,"pages":1,"per_page":5000,"total":3},
          [{"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"GDP growth"},"country":{"id":"AM","value":"Armenia"},"countryiso3code":"ARM","date":"2023","value":8.3},
           {"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"GDP growth"},"country":{"id":"AM","value":"Armenia"},"countryiso3code":"ARM","date":"2022","value":12.6},
           {"indicator":{"id":"NY.GDP.MKTP.KD.ZG","value":"GDP growth"},"country":{"id":"AM","value":"Armenia"},"countryiso3code":"ARM","date":"2024","value":null}]]"#;
        let got = parse_world_bank(body).unwrap();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, "AM");
        let years: Vec<_> = got[0].1.iter().map(|p| p.period.as_str()).collect();
        assert_eq!(years, ["2022", "2023"], "oldest first, empty years left out");
    }

    #[test]
    fn world_bank_errors_say_why() {
        let body =
            r#"[{"message":[{"id":"120","key":"Invalid value","value":"The provided parameter value is not valid"}]}]"#;
        let e = parse_world_bank(body).unwrap_err();
        assert!(e.contains("not valid"), "{e}");
    }

    #[test]
    fn eurostat_prices_split_by_country() {
        let body = r#"{"id":["geo","time"],"size":[2,2],
          "dimension":{"geo":{"category":{"index":{"EL":0,"DE":1}}},"time":{"category":{"index":{"2025-01":0,"2025-02":1}}}},
          "value":{"0":2.9,"1":3.1,"2":2.3,"3":2.1}}"#;
        let places = places_of(&stat::parse(body).unwrap());
        let gr = places.iter().find(|p| p.code == "GR").expect("Eurostat's EL is our GR");
        assert_eq!(gr.name, "Greece");
        assert_eq!(gr.series.latest().unwrap().value, 3.1);
    }

    #[test]
    fn words_for_figures() {
        assert_eq!(number(-0.4, "%"), "−0.4");
        assert_eq!(number(3.24, "%"), "3.2");
        assert_eq!(number(47213.0, "US$"), "47 213");
        assert_eq!(period_name("2025-03"), "Mar 2025");
        assert_eq!(period_name("2025-Q2"), "Q2 2025");
        assert_eq!(period_name("2024"), "2024");
        assert_eq!(Page::parse("oil"), Some(Page::Energy));
        assert_eq!(Page::parse("unemployment"), Some(Page::Gauge(Gauge::Jobs)));
    }
}
