//! Oil stocks: how many days of fuel each country holds, the strategic
//! reserves governments keep, and the big storage hubs.
//!
//! Three free sources, no keys:
//!
//! - **EuroOilWatch** (eurooilwatch.com/api): EU-27 fuel stocks and days of
//!   cover by fuel (from Eurostat), and the weekly ARA hub stocks
//!   (Amsterdam–Rotterdam–Antwerp, from Argus / Insights Global).
//! - **UKOilWatch** (ukoilwatch.com/api): UK fuel stocks and days of supply
//!   (from DESNZ Energy Trends).
//! - **World Oil Monitor** (worldoilmonitor.com/downloads): strategic
//!   petroleum reserves by country, the US SPR's weekly history since 1982,
//!   and US commercial inventories (from the EIA).
//!
//! For the rest of the world (Russia, China, the Gulf, Israel, Armenia…)
//! see [`world_data`]: JODI-Oil's monthly stocks, the EIA's proved
//! reserves via Our World in Data, and the EIA's estimates of strategic
//! stocks outside the IEA.
//!
//! Every source is asked at once. One that fails is listed in
//! [`Report::problems`] and the rest still show. All of them ask to be
//! credited, so the screens name them ([`CREDITS`]).

pub mod map;
pub mod world_data;

pub use world_data::{Note, Proved, Stock, flag};

use serde::Serialize;

use crate::data::keycheck::network;

const EU_STOCKS: &str = "https://eurooilwatch.com/api/v1/stocks";
const EU_ARA: &str = "https://eurooilwatch.com/api/v1/ara-stocks";
const UK_STOCKS: &str = "https://ukoilwatch.com/api/v1/stocks";
const WOM: &str = "https://worldoilmonitor.com/download.php";

/// Who to thank on screen, as each source asks.
pub const CREDITS: &str = "EuroOilWatch (Eurostat, Argus) · UKOilWatch (DESNZ) · World Oil Monitor (EIA, IEA) · JODI-Oil · EIA via Our World in Data";

/// What the map shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize)]
pub enum Scope {
    /// Days of fuel each European country holds.
    #[default]
    Europe,
    /// Strategic (emergency) reserves governments keep.
    Reserves,
    /// All oil in storage, crude and products, from JODI.
    Stocks,
    /// Proved reserves: oil still in the ground.
    Ground,
}

impl Scope {
    pub const ALL: [Scope; 4] = [Scope::Europe, Scope::Reserves, Scope::Stocks, Scope::Ground];

    pub fn name(self) -> &'static str {
        match self {
            Scope::Europe => "Europe",
            Scope::Reserves => "Reserves",
            Scope::Stocks => "Stocks",
            Scope::Ground => "In the ground",
        }
    }

    /// The word for commands and saved tabs.
    pub fn word(self) -> &'static str {
        match self {
            Scope::Europe => "europe",
            Scope::Reserves => "reserves",
            Scope::Stocks => "stocks",
            Scope::Ground => "ground",
        }
    }

    pub fn parse(s: &str) -> Option<Scope> {
        Some(match s.to_ascii_lowercase().as_str() {
            "europe" | "eu" | "uk" | "fuel" => Scope::Europe,
            "world" | "global" | "all" | "spr" | "reserves" | "reserve" | "strategic" => Scope::Reserves,
            "stocks" | "stock" | "storage" | "jodi" | "tanks" => Scope::Stocks,
            "ground" | "proved" | "proven" | "underground" | "field" | "fields" => Scope::Ground,
            _ => return None,
        })
    }

    /// Whether the map shows the whole world.
    pub fn world(self) -> bool {
        self != Scope::Europe
    }

    /// The next scope along, wrapping round.
    pub fn step(self, by: isize) -> Scope {
        let i = Scope::ALL.iter().position(|s| *s == self).unwrap_or(0) as isize;
        Scope::ALL[(i + by).rem_euclid(Scope::ALL.len() as isize) as usize]
    }

    /// What one sentence says this scope shows.
    pub fn about(self) -> &'static str {
        match self {
            Scope::Europe => "Days of fuel each European country holds.",
            Scope::Reserves => "Strategic oil reserves governments keep for emergencies.",
            Scope::Stocks => "All oil in storage, crude and fuels, as countries report it to JODI each month.",
            Scope::Ground => "Proved reserves: oil still in the ground that can be produced.",
        }
    }
}

/// The IEA asks members to hold 90 days of net imports; the EU asks for
/// 90 days of imports or 61 of use. Tanks are drawn against this line.
pub const REFERENCE_DAYS: f64 = 90.0;

/// How the sources rate a stock level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Safe,
    Watch,
    Warning,
    Critical,
    /// Not reported, or held back by the source.
    #[default]
    Unknown,
}

impl Level {
    pub fn parse(s: &str) -> Level {
        match s.trim().to_ascii_lowercase().as_str() {
            "safe" | "ok" | "good" => Level::Safe,
            "watch" => Level::Watch,
            "warning" | "low" => Level::Warning,
            "critical" => Level::Critical,
            _ => Level::Unknown,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Level::Safe => "safe",
            Level::Watch => "watch",
            Level::Warning => "warning",
            Level::Critical => "critical",
            Level::Unknown => "not reported",
        }
    }
}

/// One fuel in one country: what is in the tanks and how long it lasts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Fuel {
    /// petrol, diesel, jet_fuel or heating_oil.
    pub kind: String,
    pub label: String,
    /// Thousand tonnes in stock, and used per month.
    pub stock_kt: Option<f64>,
    pub use_kt: Option<f64>,
    pub days: Option<f64>,
    /// The legal minimum, where there is one (EU: 90).
    pub min_days: Option<f64>,
    pub level: Level,
}

/// A country's fuel stocks (EU members from Eurostat, the UK from DESNZ).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Country {
    /// ISO 3166 two letters (GB for the UK, GR for Greece).
    pub code: String,
    pub name: String,
    /// The month the figures are for (YYYY-MM).
    pub period: String,
    pub source: String,
    pub fuels: Vec<Fuel>,
    pub average_days: Option<f64>,
    pub level: Level,
}

/// The EU's average days of cover (a plain mean of the countries reporting).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct EuAverage {
    pub petrol: Option<f64>,
    pub diesel: Option<f64>,
    pub jet: Option<f64>,
    pub level: Level,
    pub period: String,
    pub reporting: Option<u32>,
    pub total: Option<u32>,
}

/// A government's strategic oil reserve.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Reserve {
    pub country: String,
    pub code: String,
    /// Million barrels.
    pub mbbl: f64,
    /// How many days of imports it covers, where known.
    pub days_imports: Option<f64>,
    /// Who holds it (government, agency, industry obligation).
    pub holder: String,
    pub as_of: String,
    pub source: String,
    pub estimated: bool,
    pub note: Option<String>,
}

/// A weekly number and the week before, for "up 3.3 this week".
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Weekly {
    pub label: String,
    /// Million barrels.
    pub value: f64,
    pub prev: Option<f64>,
    pub date: String,
}

/// The US: the Strategic Petroleum Reserve and commercial stocks (EIA).
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Us {
    /// SPR crude, million barrels, weekly (oldest first).
    pub spr: Vec<(String, f64)>,
    /// Commercial crude (not counting the SPR), gasoline and distillate.
    pub commercial: Vec<Weekly>,
    /// Commercial crude, weekly (oldest first).
    pub crude_history: Vec<(String, f64)>,
}

/// The US SPR can hold about 714 million barrels (DOE).
pub const SPR_CAPACITY_MBBL: f64 = 714.0;

/// One product's stock at the ARA hub.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HubStock {
    pub product: String,
    pub tonnes: Option<f64>,
    /// Change on the week, in percent.
    pub change_pct: Option<f64>,
    /// up, down or flat, as the source reads it.
    pub direction: Option<String>,
    pub note: Option<String>,
}

/// Amsterdam–Rotterdam–Antwerp: Europe's main oil product storage hub.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Hub {
    pub name: String,
    pub week_ending: String,
    pub source: String,
    pub stocks: Vec<HubStock>,
}

/// Everything the oil screens show.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct Report {
    /// EU members and the UK, lowest average cover first.
    pub countries: Vec<Country>,
    pub eu_average: Option<EuAverage>,
    /// Strategic reserves, largest first.
    pub reserves: Vec<Reserve>,
    pub us: Option<Us>,
    pub hub: Option<Hub>,
    /// Oil in storage by country (JODI), largest first.
    pub stocks: Vec<Stock>,
    /// Oil in the ground by country, largest first.
    pub proved: Vec<Proved>,
    /// Plain words for countries that publish little or nothing.
    pub notes: Vec<Note>,
    /// Sources that failed this time, in plain words.
    pub problems: Vec<String>,
}

impl Report {
    pub fn country(&self, code: &str) -> Option<&Country> {
        self.countries.iter().find(|c| c.code.eq_ignore_ascii_case(code))
    }

    pub fn reserve(&self, code: &str) -> Option<&Reserve> {
        self.reserves.iter().find(|r| r.code.eq_ignore_ascii_case(code))
    }

    pub fn stock(&self, code: &str) -> Option<&Stock> {
        self.stocks.iter().find(|s| s.code.eq_ignore_ascii_case(code))
    }

    pub fn proved(&self, code: &str) -> Option<&Proved> {
        self.proved.iter().find(|p| p.code.eq_ignore_ascii_case(code))
    }

    pub fn note(&self, code: &str) -> Option<&Note> {
        self.notes.iter().find(|n| n.code.eq_ignore_ascii_case(code))
    }

    /// The countries a scope lists, in order: Europe's most at risk
    /// first, the others largest first.
    /// On the world maps, countries that publish nothing for that scope
    /// but have a note (Israel, Armenia…) come last, so they can be picked.
    pub fn items(&self, scope: Scope) -> Vec<String> {
        let mut out: Vec<String> = match scope {
            Scope::Europe => return self.countries.iter().map(|c| c.code.clone()).collect(),
            Scope::Reserves => self.reserves.iter().map(|x| x.code.clone()).collect(),
            Scope::Stocks => self.stocks.iter().map(|x| x.code.clone()).collect(),
            Scope::Ground => self.proved.iter().map(|x| x.code.clone()).collect(),
        };
        for n in &self.notes {
            if !out.iter().any(|c| c.eq_ignore_ascii_case(&n.code)) {
                out.push(n.code.clone());
            }
        }
        out
    }

    /// A world scope's figure for a country, million barrels.
    pub fn figure(&self, scope: Scope, code: &str) -> Option<f64> {
        match scope {
            Scope::Europe => None,
            Scope::Reserves => self.reserve(code).map(|x| x.mbbl),
            Scope::Stocks => self.stock(code).map(|x| x.total_mbbl()),
            Scope::Ground => self.proved(code).map(|x| x.mbbl),
        }
    }

    /// The largest figure in a world scope, million barrels (at least 1).
    pub fn top(&self, scope: Scope) -> f64 {
        let max = match scope {
            Scope::Europe => 0.0,
            Scope::Reserves => self.reserves.iter().map(|x| x.mbbl).fold(0.0, f64::max),
            Scope::Stocks => self.stocks.iter().map(|x| x.total_mbbl()).fold(0.0, f64::max),
            Scope::Ground => self.proved.iter().map(|x| x.mbbl).fold(0.0, f64::max),
        };
        max.max(1.0)
    }

    /// Whether anything at all is known about a country.
    pub fn knows(&self, code: &str) -> bool {
        self.country(code).is_some()
            || self.reserve(code).is_some()
            || self.stock(code).is_some()
            || self.proved(code).is_some()
            || self.note(code).is_some()
    }

    /// Every country with something to show, for the map and the list:
    /// fuel stocks first (most at risk first), then reserve-only countries.
    pub fn codes(&self) -> Vec<String> {
        let mut out: Vec<String> = self.countries.iter().map(|c| c.code.clone()).collect();
        for r in &self.reserves {
            if !out.iter().any(|c| c.eq_ignore_ascii_case(&r.code)) {
                out.push(r.code.clone());
            }
        }
        out
    }

    pub fn is_empty(&self) -> bool {
        self.countries.is_empty()
            && self.reserves.is_empty()
            && self.us.is_none()
            && self.hub.is_none()
            && self.stocks.is_empty()
            && self.proved.is_empty()
    }

    /// Adds the EIA's strategic estimates for countries World Oil Monitor
    /// has no figure for, and the plain-words notes.
    fn add_world_extras(&mut self) {
        for x in world_data::eia_reserves() {
            if self.reserve(&x.code).is_none() {
                self.reserves.push(x);
            }
        }
        self.notes = world_data::notes();
    }
}

// ------------------------------------------------------------------ fetch

/// Asks every source at once. Fails only when every one of them failed.
pub async fn fetch(client: &reqwest::Client) -> Result<Report, String> {
    let get = |url: &'static str, query: &'static [(&'static str, &'static str)]| async move {
        let resp = client.get(url).query(query).send().await.map_err(network)?;
        if !resp.status().is_success() {
            return Err(format!("answered with error {}", resp.status().as_u16()));
        }
        resp.text().await.map_err(network)
    };
    let (eu, uk, ara, reserves, spr, inventory, extras) = tokio::join!(
        get(EU_STOCKS, &[]),
        get(UK_STOCKS, &[]),
        get(EU_ARA, &[]),
        get(WOM, &[("dataset", "reserves"), ("format", "json")]),
        get(WOM, &[("dataset", "spr"), ("format", "json")]),
        get(WOM, &[("dataset", "inventory"), ("format", "json")]),
        world_data::fetch(),
    );
    let mut report = Report::default();
    let mut problem = |who: &str, e: String| report_problem(&mut report.problems, who, e);

    match eu.and_then(|t| parse_eu(&t)) {
        Ok((countries, avg)) => {
            report.countries.extend(countries);
            report.eu_average = avg;
        }
        Err(e) => problem("EuroOilWatch (EU stocks)", e),
    }
    match uk.and_then(|t| parse_uk(&t)) {
        Ok(c) => report.countries.push(c),
        Err(e) => problem("UKOilWatch (UK stocks)", e),
    }
    match ara.and_then(|t| parse_hub(&t)) {
        Ok(h) => report.hub = h,
        Err(e) => problem("EuroOilWatch (ARA hub)", e),
    }
    match reserves.and_then(|t| parse_reserves(&t)) {
        Ok(r) => report.reserves = r,
        Err(e) => problem("World Oil Monitor (reserves)", e),
    }
    let mut us = Us::default();
    match spr.and_then(|t| parse_points(&t)) {
        Ok(p) => us.spr = tail(p, 520),
        Err(e) => problem("World Oil Monitor (US SPR)", e),
    }
    match inventory.and_then(|t| parse_inventory(&t)) {
        Ok((weekly, crude)) => {
            us.commercial = weekly;
            us.crude_history = tail(crude, 260);
        }
        Err(e) => problem("World Oil Monitor (US inventories)", e),
    }
    if !us.spr.is_empty() || !us.commercial.is_empty() {
        report.us = Some(us);
    }
    report.stocks = extras.stocks;
    report.proved = extras.proved;
    report.problems.extend(extras.problems);
    report.add_world_extras();
    sort(&mut report);
    if report.is_empty() {
        return Err(format!("No oil source answered. {}", report.problems.join(" ")));
    }
    Ok(report)
}

fn report_problem(list: &mut Vec<String>, who: &str, e: String) {
    list.push(format!("{who}: {e}"));
}

fn tail<T>(mut v: Vec<T>, n: usize) -> Vec<T> {
    if v.len() > n {
        v.drain(..v.len() - n);
    }
    v
}

/// Most at risk first; countries the source couldn't rate go last.
fn sort(r: &mut Report) {
    r.countries.sort_by(|a, b| {
        let key = |c: &Country| c.average_days.unwrap_or(f64::INFINITY);
        key(a).total_cmp(&key(b)).then_with(|| a.name.cmp(&b.name))
    });
    r.reserves.sort_by(|a, b| b.mbbl.total_cmp(&a.mbbl));
    r.stocks.sort_by(|a, b| b.total_mbbl().total_cmp(&a.total_mbbl()));
    r.proved.sort_by(|a, b| b.mbbl.total_cmp(&a.mbbl));
}

// ------------------------------------------------------------------ parse

/// Numbers can arrive as numbers or as text ("42.5"); null and "" mean none.
fn num(v: &serde_json::Value) -> Option<f64> {
    match v {
        serde_json::Value::Number(n) => n.as_f64(),
        serde_json::Value::String(s) => s.trim().replace(',', "").parse().ok(),
        _ => None,
    }
    .filter(|x: &f64| x.is_finite())
}

fn text(v: &serde_json::Value) -> Option<String> {
    v.as_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string)
}

fn json(s: &str) -> Result<serde_json::Value, String> {
    serde_json::from_str(s).map_err(|_| "sent something that isn't the expected data".to_string())
}

fn fuel_label(kind: &str) -> String {
    match kind {
        "petrol" => "Petrol",
        "diesel" => "Diesel",
        "jet_fuel" | "jet" => "Jet fuel",
        "heating_oil" => "Heating oil",
        other => return other.replace('_', " "),
    }
    .to_string()
}

fn fuel(f: &serde_json::Value) -> Option<Fuel> {
    let kind = text(&f["fuelType"])?;
    Some(Fuel {
        label: fuel_label(&kind),
        stock_kt: num(&f["stockKilotonnes"]).or_else(|| num(&f["stockKt"])),
        use_kt: num(&f["consumptionKilotonnes"]).or_else(|| num(&f["consumptionKt"])),
        days: num(&f["daysOfSupply"]),
        min_days: num(&f["mandatoryMinimumDays"]),
        level: Level::parse(f["status"].as_str().unwrap_or("")),
        kind,
    })
}

/// EuroOilWatch `/api/v1/stocks`.
pub fn parse_eu(body: &str) -> Result<(Vec<Country>, Option<EuAverage>), String> {
    let v = json(body)?;
    let list = v["countries"].as_array().ok_or("sent no countries")?;
    let period = text(&v["dataPeriod"]).unwrap_or_default();
    let source = text(&v["dataSource"]).unwrap_or_else(|| "Eurostat".into());
    let countries = list
        .iter()
        .filter_map(|c| {
            let code = text(&c["countryCode"])?.to_ascii_uppercase();
            Some(Country {
                // Eurostat writes Greece as EL; maps and flags use GR.
                code: if code == "EL" { "GR".into() } else { code },
                name: text(&c["countryName"]).unwrap_or_default(),
                period: text(&c["datePeriod"]).unwrap_or_else(|| period.clone()),
                source: source.clone(),
                fuels: c["fuels"].as_array().map(|f| f.iter().filter_map(fuel).collect()).unwrap_or_default(),
                average_days: num(&c["averageDays"]),
                level: Level::parse(c["overallStatus"].as_str().unwrap_or("")),
            })
        })
        .collect::<Vec<_>>();
    if countries.is_empty() {
        return Err("sent no countries".into());
    }
    let a = &v["euAverage"];
    let avg = a.is_object().then(|| EuAverage {
        petrol: num(&a["petrolDays"]),
        diesel: num(&a["dieselDays"]),
        jet: num(&a["jetFuelDays"]),
        level: Level::parse(a["overallStatus"].as_str().unwrap_or("")),
        period,
        reporting: v["countriesReporting"].as_u64().map(|n| n as u32),
        total: v["countriesTotal"].as_u64().map(|n| n as u32),
    });
    Ok((countries, avg))
}

/// UKOilWatch `/api/v1/stocks`.
pub fn parse_uk(body: &str) -> Result<Country, String> {
    let v = json(body)?;
    let fuels: Vec<Fuel> = v["fuels"].as_array().ok_or("sent no fuels")?.iter().filter_map(fuel).collect();
    if fuels.is_empty() {
        return Err("sent no fuels".into());
    }
    let labels: Vec<_> = v["fuels"].as_array().into_iter().flatten().collect();
    // Keep the source's own longer names where it gives them.
    let fuels = fuels
        .into_iter()
        .map(|mut f| {
            if let Some(l) = labels.iter().find(|x| x["fuelType"] == f.kind.as_str()).and_then(|x| text(&x["label"])) {
                f.label = l.split(" (").next().unwrap_or(&l).to_string();
            }
            f
        })
        .collect();
    Ok(Country {
        code: "GB".into(),
        name: "United Kingdom".into(),
        period: text(&v["dataPeriod"]).unwrap_or_default(),
        source: text(&v["dataSource"]).unwrap_or_else(|| "DESNZ".into()),
        fuels,
        average_days: num(&v["averageDays"]),
        level: Level::parse(v["overallStatus"].as_str().unwrap_or("")),
    })
}

/// EuroOilWatch `/api/v1/ara-stocks`: the latest week.
pub fn parse_hub(body: &str) -> Result<Option<Hub>, String> {
    let v = json(body)?;
    let weeks = v["weeks"].as_array().ok_or("sent no weeks")?;
    let Some(w) = weeks.iter().max_by_key(|w| w["weekEnding"].as_str().unwrap_or("").to_string()) else {
        return Ok(None);
    };
    let stocks = w["figures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| {
            Some(HubStock {
                product: fuel_label(&text(&f["product"])?),
                tonnes: num(&f["tonnes"]),
                change_pct: num(&f["wowPercent"]),
                direction: text(&f["direction"]),
                note: text(&f["note"]),
            })
        })
        .collect();
    Ok(Some(Hub {
        name: "ARA (Amsterdam–Rotterdam–Antwerp)".into(),
        week_ending: text(&w["weekEnding"]).unwrap_or_default(),
        source: text(&v["source"]).unwrap_or_else(|| "Argus Media".into()),
        stocks,
    }))
}

/// World Oil Monitor's `reserves` dataset.
pub fn parse_reserves(body: &str) -> Result<Vec<Reserve>, String> {
    let v = json(body)?;
    let rows = v["reserves"].as_array().or_else(|| v.as_array()).ok_or("sent no reserves")?;
    let out: Vec<Reserve> = rows
        .iter()
        .filter_map(|r| {
            let code = text(&r["code"])?.to_ascii_uppercase();
            Some(Reserve {
                country: text(&r["country"]).unwrap_or_else(|| code.clone()),
                code: if code == "UK" { "GB".into() } else { code },
                mbbl: num(&r["reserve_mbbl"])?,
                days_imports: num(&r["days_imports"]),
                holder: text(&r["type"]).unwrap_or_default(),
                as_of: text(&r["as_of"]).unwrap_or_default(),
                source: text(&r["source"]).unwrap_or_default(),
                estimated: r["estimated"].as_bool().unwrap_or(false),
                note: text(&r["note"]),
            })
        })
        .collect();
    if out.is_empty() { Err("sent no reserves".into()) } else { Ok(out) }
}

fn points(list: &serde_json::Value) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = list
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|p| {
            let date = text(&p["date"]).or_else(|| text(&p["week_ending"]))?;
            let value = num(&p["value"]).or_else(|| num(&p["spr_crude_stocks_mbbl"]))?;
            Some((date, value))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// World Oil Monitor's `spr` dataset: `{points: [{date, value}]}`.
pub fn parse_points(body: &str) -> Result<Vec<(String, f64)>, String> {
    let v = json(body)?;
    let p = points(if v["points"].is_array() { &v["points"] } else { &v });
    if p.is_empty() { Err("sent no weeks".into()) } else { Ok(p) }
}

/// World Oil Monitor's `inventory` dataset: the latest week of each series,
/// and commercial crude's history.
pub fn parse_inventory(body: &str) -> Result<(Vec<Weekly>, Series), String> {
    let v = json(body)?;
    let series = &v["series"];
    let names = [("crude_ex_spr", "Crude (commercial)"), ("gasoline", "Gasoline"), ("distillate", "Distillate")];
    let mut weekly = Vec::new();
    let mut crude = Vec::new();
    for (key, label) in names {
        let p = points(&series[key]);
        if let Some((date, value)) = p.last().cloned() {
            let prev = p.len().checked_sub(2).map(|i| p[i].1);
            weekly.push(Weekly { label: label.to_string(), value, prev, date });
        }
        if key == "crude_ex_spr" {
            crude = p;
        }
    }
    if weekly.is_empty() { Err("sent no inventories".into()) } else { Ok((weekly, crude)) }
}

/// Made-up but realistic figures, for tests and screenshots without a
/// network. Never shown as real data: the report says it is a sample.
pub fn sample() -> Report {
    // Weeks counted back from the last Friday in the sample.
    let week = |back: i64| {
        let last = chrono::NaiveDate::from_ymd_opt(2026, 11, 27).unwrap_or_default();
        (last - chrono::Duration::weeks(back)).to_string()
    };
    let rows: [(&str, &str, Option<f64>, &str); 22] = [
        ("GB", "United Kingdom", Some(24.5), "warning"),
        ("HR", "Croatia", Some(33.5), "critical"),
        ("LU", "Luxembourg", Some(43.8), "critical"),
        ("LV", "Latvia", Some(46.9), "critical"),
        ("BG", "Bulgaria", Some(58.0), "critical"),
        ("IE", "Ireland", Some(65.0), "warning"),
        ("IT", "Italy", Some(71.0), "warning"),
        ("RO", "Romania", Some(74.0), "warning"),
        ("BE", "Belgium", Some(78.0), "watch"),
        ("PL", "Poland", Some(81.0), "watch"),
        ("PT", "Portugal", Some(84.0), "watch"),
        ("NL", "Netherlands", Some(88.0), "watch"),
        ("FR", "France", Some(92.0), "safe"),
        ("ES", "Spain", Some(95.0), "safe"),
        ("HU", "Hungary", Some(97.0), "safe"),
        ("DE", "Germany", Some(98.0), "safe"),
        ("AT", "Austria", Some(101.0), "safe"),
        ("CZ", "Czechia", Some(104.0), "safe"),
        ("SE", "Sweden", Some(112.0), "safe"),
        ("EE", "Estonia", Some(120.0), "safe"),
        ("FI", "Finland", Some(140.0), "safe"),
        ("GR", "Greece", None, "unassessed"),
    ];
    let countries = rows
        .iter()
        .map(|&(code, name, avg, level)| {
            let fuels = [("petrol", 0.92, 640.0), ("diesel", 1.12, 1500.0), ("jet_fuel", 0.78, 260.0)]
                .iter()
                .map(|&(kind, k, use_kt)| {
                    let days = avg.map(|a| (a * k * 10.0).round() / 10.0);
                    let level = match days {
                        None => Level::Unknown,
                        Some(d) if d >= 90.0 => Level::Safe,
                        Some(d) if d >= 75.0 => Level::Watch,
                        Some(d) if d >= 60.0 => Level::Warning,
                        Some(_) => Level::Critical,
                    };
                    Fuel {
                        kind: kind.into(),
                        label: fuel_label(kind),
                        stock_kt: days.map(|d| (d / 30.0 * use_kt).round()),
                        use_kt: Some(use_kt),
                        days,
                        min_days: (code != "GB").then_some(90.0),
                        level,
                    }
                })
                .collect();
            Country {
                code: code.into(),
                name: name.into(),
                period: "2026-09".into(),
                source: if code == "GB" { "DESNZ" } else { "Eurostat" }.into(),
                fuels,
                average_days: avg,
                level: Level::parse(level),
            }
        })
        .collect();
    let reserve = |country: &str, code: &str, mbbl: f64, days: Option<f64>, holder: &str, as_of: &str| Reserve {
        country: country.into(),
        code: code.into(),
        mbbl,
        days_imports: days,
        holder: holder.into(),
        as_of: as_of.into(),
        source: "sample".into(),
        estimated: matches!(code, "CN" | "GB"),
        note: None,
    };
    let reserves = vec![
        reserve("China", "CN", 1460.0, None, "Government and state-directed stocks", "2026-Q3"),
        reserve("Japan", "JP", 370.0, Some(174.0), "Government, industry and producer stocks", "2026-09-30"),
        reserve("United States", "US", 270.5, None, "Government (SPR)", "2026-11-27"),
        reserve("Germany", "DE", 140.0, Some(97.0), "Agency (EBV)", "2026-08"),
        reserve("France", "FR", 120.0, Some(97.0), "Agency (SAGESS) and industry", "2026-08"),
        reserve("Spain", "ES", 106.0, Some(105.0), "Agency (CORES) and industry", "2026-08"),
        reserve("South Korea", "KR", 82.0, None, "Government (KNOC)", "2026-Q3"),
        reserve("United Kingdom", "GB", 75.0, None, "Industry obligation", "2026-03-31"),
        reserve("Italy", "IT", 63.0, Some(77.0), "Agency (OCSIT) and industry", "2026-08"),
        reserve("Netherlands", "NL", 30.0, Some(96.0), "Agency (COVA) and industry", "2026-08"),
        reserve("India", "IN", 21.0, None, "Government (ISPRL)", "2026-Q3"),
    ];
    // The SPR's path: about 640 in 2016, drawn down in 2022, refilling since.
    let spr = (0..520)
        .map(|w| {
            let t = w as f64 / 52.0;
            let v = if t < 5.5 {
                690.0 - 14.0 * t
            } else if t < 7.0 {
                613.0 - (t - 5.5) * 230.0
            } else {
                268.0 + (t - 7.0) * 2.0 + ((w as f64) / 6.0).sin() * 1.5
            };
            (week(519 - w), (v * 10.0).round() / 10.0)
        })
        .collect();
    let crude_history = (0..260).map(|w| (week(259 - w), 430.0 + ((w as f64) / 9.0).sin() * 18.0)).collect();
    let weekly = |label: &str, value: f64, prev: f64| Weekly {
        label: label.into(),
        value,
        prev: Some(prev),
        date: "2026-11-27".into(),
    };
    let mut r = Report {
        countries,
        eu_average: Some(EuAverage {
            petrol: Some(72.7),
            diesel: Some(91.3),
            jet: Some(63.6),
            level: Level::Critical,
            period: "2026-09".into(),
            reporting: Some(22),
            total: Some(27),
        }),
        reserves,
        us: Some(Us {
            spr,
            commercial: vec![
                weekly("Crude (commercial)", 422.2, 418.9),
                weekly("Gasoline", 218.8, 217.7),
                weekly("Distillate", 106.8, 105.6),
            ],
            crude_history,
        }),
        hub: Some(Hub {
            name: "ARA (Amsterdam–Rotterdam–Antwerp)".into(),
            week_ending: "2026-04-15".into(),
            source: "sample".into(),
            stocks: vec![
                HubStock {
                    product: "Gasoline".into(),
                    tonnes: Some(1_040_000.0),
                    change_pct: Some(2.5),
                    direction: Some("up".into()),
                    note: None,
                },
                HubStock {
                    product: "Gasoil".into(),
                    tonnes: Some(1_900_000.0),
                    change_pct: Some(-4.1),
                    direction: Some("down".into()),
                    note: None,
                },
                HubStock {
                    product: "Jet fuel".into(),
                    tonnes: Some(600_000.0),
                    change_pct: Some(-7.6),
                    direction: Some("down".into()),
                    note: Some("six-year low".into()),
                },
                HubStock {
                    product: "Naphtha".into(),
                    tonnes: Some(430_000.0),
                    change_pct: Some(-13.9),
                    direction: Some("down".into()),
                    note: None,
                },
                HubStock {
                    product: "Fuel oil".into(),
                    tonnes: Some(1_200_000.0),
                    change_pct: Some(0.8),
                    direction: Some("up".into()),
                    note: None,
                },
            ],
        }),
        stocks: world_data::sample_stocks(),
        proved: world_data::sample_proved(),
        notes: Vec::new(),
        problems: vec!["Sample figures: Sontara could not reach the oil sources.".into()],
    };
    r.add_world_extras();
    sort(&mut r);
    r
}

/// Dated values, oldest first.
pub type Series = Vec<(String, f64)>;

/// Short numbers for screens: 1,460 · 75 · 0.6.
pub fn amount(x: f64) -> String {
    if x >= 100.0 {
        let s = format!("{:.0}", x);
        let mut out = String::new();
        for (i, ch) in s.chars().enumerate() {
            if i > 0 && (s.len() - i) % 3 == 0 {
                out.push(',');
            }
            out.push(ch);
        }
        out
    } else if x >= 10.0 {
        format!("{x:.0}")
    } else {
        format!("{x:.1}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) const EU: &str = r#"{"lastUpdated":"2026-12-08T05:00:00Z","dataPeriod":"2026-09","countriesReporting":22,
      "countriesTotal":27,"dataSource":"Eurostat nrg_stk_oilm","countries":[
      {"countryCode":"LU","countryName":"Luxembourg","datePeriod":"2026-09","fuels":[
        {"fuelType":"petrol","stockKilotonnes":20.1,"consumptionKilotonnes":16,"daysOfSupply":37.7,"mandatoryMinimumDays":90,"status":"critical","provenance":{}}],
        "averageDays":43.8,"overallStatus":"critical"},
      {"countryCode":"EL","countryName":"Greece","datePeriod":"2026-09","fuels":[],"averageDays":null,"overallStatus":"unassessed"},
      {"countryCode":"HR","countryName":"Croatia","datePeriod":"2026-09","fuels":[
        {"fuelType":"petrol","stockKilotonnes":85.8,"consumptionKilotonnes":60.6,"daysOfSupply":42.5,"mandatoryMinimumDays":90,"status":"critical","provenance":{}},
        {"fuelType":"jet_fuel","stockKilotonnes":null,"consumptionKilotonnes":null,"daysOfSupply":null,"mandatoryMinimumDays":90,"status":"unassessed","provenance":{}}],
        "averageDays":33.5,"overallStatus":"critical"}],
      "euAverage":{"petrolDays":72.7,"dieselDays":91.3,"jetFuelDays":63.6,"overallStatus":"critical","provenance":{}}}"#;

    pub(crate) const UK: &str = r#"{"lastUpdated":"2026-12-08T05:47:21.592Z","dataPeriod":"2026-09","dataSource":"DESNZ Energy Trends Table 3.11 & 3.13","country":"UK",
      "fuels":[{"fuelType":"petrol","label":"Petrol (Motor Spirit)","stockKt":875.29,"consumptionKt":1016.11,"daysOfSupply":25.8,"status":"watch"},
      {"fuelType":"jet_fuel","label":"Jet Fuel (Aviation Kerosene)","stockKt":841.74,"consumptionKt":1065.15,"daysOfSupply":23.7,"status":"warning"}],
      "averageDays":24.5,"overallStatus":"warning","totalStocksKt":null,"benchmark":{"days":90}}"#;

    pub(crate) const ARA: &str = r#"{"lastUpdated":"2026-04-26T10:56:16.840Z","source":"Argus Media (syndicating Insights Global)","weeks":[
      {"weekEnding":"2026-04-15","figures":[{"product":"jet","tonnes":600000,"wowPercent":-7.6,"direction":"down","note":"six-year low"},
      {"product":"gasoil","tonnes":null,"wowPercent":null,"direction":"down","note":null}]}]}"#;

    pub(crate) const RESERVES: &str = r#"{"updated":"2026-12-07","sources":{},"reserves":[
      {"country":"Japan","code":"JP","reserve_mbbl":370,"days_imports":174,"type":"Government","as_of":"2026-09-30","source":"IEA","auto":false},
      {"country":"China","code":"CN","reserve_mbbl":1460,"days_imports":null,"type":"Government","as_of":"2026-Q3","source":"EIA (estimate)","auto":false,"estimated":true,"note":"estimate"},
      {"country":"United Kingdom","code":"UK","reserve_mbbl":"75","days_imports":null,"type":"Industry","as_of":"2026-03-31","source":"DESNZ"}]}"#;

    pub(crate) const SPR: &str = r#"{"updated":"x","source":"EIA","series":"WCSSTUS1","unit":"mbbl","ok":true,
      "points":[{"date":"2026-11-27","value":270.458},{"date":"2026-11-20","value":273.465}]}"#;

    pub(crate) const INVENTORY: &str = r#"{"updated":"x","source":"EIA","ok":true,"units":{},"labels":{},"series":{
      "crude_ex_spr":[{"date":"2026-11-20","value":418.9},{"date":"2026-11-27","value":422.2}],
      "gasoline":[{"date":"2026-11-20","value":217.7},{"date":"2026-11-27","value":218.8}],
      "distillate":[{"date":"2026-11-27","value":106.8}],"ng_storage":[{"date":"2026-11-27","value":3834}]}}"#;

    #[test]
    fn reads_eu_stocks() {
        let (c, avg) = parse_eu(EU).unwrap();
        assert_eq!(c.len(), 3);
        assert_eq!(c[1].code, "GR", "Eurostat's EL is Greece");
        assert_eq!(c[2].fuels[0].days, Some(42.5));
        assert_eq!(c[2].fuels[1].days, None);
        assert_eq!(c[2].fuels[1].level, Level::Unknown);
        assert_eq!(c[2].fuels[1].label, "Jet fuel");
        let avg = avg.unwrap();
        assert_eq!((avg.diesel, avg.reporting, avg.level), (Some(91.3), Some(22), Level::Critical));
    }

    #[test]
    fn reads_uk_stocks() {
        let c = parse_uk(UK).unwrap();
        assert_eq!((c.code.as_str(), c.average_days, c.level), ("GB", Some(24.5), Level::Warning));
        assert_eq!(c.fuels[0].label, "Petrol");
        assert_eq!(c.fuels[1].stock_kt, Some(841.74));
        assert_eq!(c.fuels[1].min_days, None);
    }

    #[test]
    fn reads_the_hub_reserves_and_us_series() {
        let h = parse_hub(ARA).unwrap().unwrap();
        assert_eq!((h.week_ending.as_str(), h.stocks.len()), ("2026-04-15", 2));
        assert_eq!(h.stocks[0].product, "Jet fuel");
        assert_eq!(h.stocks[1].tonnes, None);

        let r = parse_reserves(RESERVES).unwrap();
        assert_eq!(r.len(), 3);
        assert_eq!(r[2].code, "GB");
        assert_eq!(r[2].mbbl, 75.0, "numbers sent as text still count");
        assert!(r[1].estimated && r[1].days_imports.is_none());

        let spr = parse_points(SPR).unwrap();
        assert_eq!(spr[0].0, "2026-11-20", "sorted oldest first");
        assert_eq!(spr[1].1, 270.458);

        let (weekly, crude) = parse_inventory(INVENTORY).unwrap();
        assert_eq!(weekly.len(), 3);
        assert_eq!((weekly[0].value, weekly[0].prev), (422.2, Some(418.9)));
        assert_eq!(weekly[2].prev, None);
        assert_eq!(crude.len(), 2);
    }

    #[test]
    fn bad_bodies_are_plain_errors() {
        assert!(parse_eu("<html>").is_err());
        assert!(parse_uk("{}").is_err());
        assert!(parse_reserves(r#"{"reserves":[]}"#).is_err());
    }

    #[test]
    fn sorts_most_at_risk_first() {
        let (countries, _) = parse_eu(EU).unwrap();
        let mut r = Report { countries, reserves: parse_reserves(RESERVES).unwrap(), ..Default::default() };
        r.countries.push(parse_uk(UK).unwrap());
        sort(&mut r);
        let order: Vec<_> = r.countries.iter().map(|c| c.code.as_str()).collect();
        assert_eq!(order, ["GB", "HR", "LU", "GR"]);
        assert_eq!(r.reserves[0].code, "CN");
        assert_eq!(r.codes(), ["GB", "HR", "LU", "GR", "CN", "JP"]);
    }

    #[test]
    fn scopes_list_their_countries() {
        let r = sample();
        assert_eq!(r.items(Scope::Europe)[0], "GB");
        assert_eq!(r.items(Scope::Ground)[0], "VE");
        assert_eq!(r.items(Scope::Stocks)[0], "US");
        assert!(r.reserve("CN").is_some_and(|x| x.estimated), "EIA estimate fills China");
        assert!(r.note("AM").is_some() && r.knows("IL") && r.knows("RU"));
        assert_eq!(Scope::Europe.step(-1), Scope::Ground);
        assert_eq!(Scope::parse("world"), Some(Scope::Reserves));
        assert!((r.top(Scope::Ground) - 303_000.0).abs() < 1.0);
    }

    #[test]
    fn short_amounts() {
        assert_eq!(amount(1460.0), "1,460");
        assert_eq!(amount(75.4), "75");
        assert_eq!(amount(0.6), "0.6");
    }
}
