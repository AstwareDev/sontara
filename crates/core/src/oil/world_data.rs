//! Oil figures for countries the European and US sources don't cover:
//! Russia, China, Israel, Armenia, the Gulf, India and about a hundred more.
//!
//! - **JODI-Oil** (jodidata.org): the Joint Organisations Data Initiative,
//!   run by APEC, Eurostat, the IEA, OLADE, OPEC and the UN. About 100
//!   countries report their monthly closing stocks of crude oil and of oil
//!   products. Free CSV downloads, one file per year (primary: crude;
//!   secondary: products). Countries report late or not at all at times,
//!   so the latest month differs by country.
//! - **Our World in Data** (ourworldindata.org): proved oil reserves, oil
//!   still in the ground, for every country, from the US EIA (to 2021),
//!   CC BY 4.0.
//! - **EIA, Today in Energy (March 2026)**: strategic stocks of countries
//!   outside the IEA (China, Saudi Arabia, Iran, the UAE) at the end of
//!   2025, used only where World Oil Monitor has no figure.
//!
//! Some countries publish nothing at all. They get a plain note instead of
//! a made-up number ([`notes`]).

use serde::Serialize;

use super::Reserve;
use super::map;

/// One country's oil in storage, from JODI.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Stock {
    pub code: String,
    /// Crude oil at the end of `month`, thousand barrels.
    pub crude_kbbl: Option<f64>,
    /// All oil products (petrol, diesel, jet fuel and the rest), thousand barrels.
    pub products_kbbl: Option<f64>,
    /// The month the figures are for (YYYY-MM).
    pub month: String,
    /// Crude plus products by month, oldest first, thousand barrels.
    pub history: Vec<(String, f64)>,
}

impl Stock {
    /// Crude and products together, million barrels.
    pub fn total_mbbl(&self) -> f64 {
        (self.crude_kbbl.unwrap_or(0.0) + self.products_kbbl.unwrap_or(0.0)) / 1000.0
    }
}

/// Oil still in the ground that can be produced at today's prices.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Proved {
    pub code: String,
    /// Million barrels.
    pub mbbl: f64,
    pub year: i32,
}

/// A plain-words note for a country whose figures aren't published.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Note {
    pub code: String,
    pub text: String,
}

pub const JODI_CREDIT: &str = "JODI-Oil World Database (jodidata.org)";
pub const PROVED_CREDIT: &str = "US EIA via Our World in Data (CC BY 4.0)";

/// JODI's yearly files. The current year's is named differently from past
/// years'; early in a year it may not exist yet, so last year's is next.
pub fn jodi_urls(kind: &str, year: i32) -> Vec<String> {
    let base = format!("https://www.jodidata.org/_resources/files/downloads/oil-data/annual-csv/{kind}");
    vec![
        format!("{base}/{kind}year{year}.csv"),
        format!("{base}/{year}.csv"),
        format!("{base}/{kind}year{}.csv", year - 1),
        format!("{base}/{}.csv", year - 1),
    ]
}

pub const PROVED_URL: &str =
    "https://ourworldindata.org/grapher/oil-proved-reserves.csv?v=1&csvType=full&useColumnShortNames=true";

/// Cubic metres to barrels.
const M3_TO_BBL: f64 = 6.289_811;

/// Closing stocks in thousand barrels from a JODI CSV, by (country, month).
/// `products` picks which energy products count: crude only from the
/// primary file, the total of all products from the secondary one.
pub fn parse_jodi(csv: &str, products: &[&str]) -> Vec<(String, String, f64)> {
    let mut lines = csv.lines();
    let Some(header) = lines.next() else { return Vec::new() };
    let cols: Vec<String> = header.split(',').map(|c| c.trim().trim_matches('"').to_ascii_uppercase()).collect();
    let at = |name: &str| cols.iter().position(|c| c == name);
    let (Some(area), Some(time), Some(product), Some(flow), Some(unit), Some(value)) = (
        at("REF_AREA"),
        at("TIME_PERIOD"),
        at("ENERGY_PRODUCT"),
        at("FLOW_BREAKDOWN"),
        at("UNIT_MEASURE"),
        at("OBS_VALUE"),
    ) else {
        return Vec::new();
    };
    let width = cols.len();
    let mut out = Vec::new();
    for line in lines {
        // Quick skip: most rows are other flows.
        if !line.contains("CLOSTLV") || !line.contains("KBBL") {
            continue;
        }
        let f: Vec<&str> = line.split(',').map(|c| c.trim().trim_matches('"')).collect();
        if f.len() < width || f[flow] != "CLOSTLV" || f[unit] != "KBBL" || !products.contains(&f[product]) {
            continue;
        }
        // Confidential or missing values are "x", "-" or empty.
        let Ok(v) = f[value].parse::<f64>() else { continue };
        if !v.is_finite() || v < 0.0 {
            continue;
        }
        out.push((f[area].to_ascii_uppercase(), f[time].to_string(), v));
    }
    out
}

/// Joins the crude and product rows into one [`Stock`] per country, at the
/// latest month that has crude or products.
pub fn stocks(crude: &[(String, String, f64)], products: &[(String, String, f64)]) -> Vec<Stock> {
    use std::collections::BTreeMap;
    // country → month → (crude, products)
    type Months<'a> = BTreeMap<&'a str, (Option<f64>, Option<f64>)>;
    let mut by: BTreeMap<&str, Months> = BTreeMap::new();
    for (c, m, v) in crude {
        let e = by.entry(c).or_default().entry(m).or_default();
        e.0 = Some(e.0.unwrap_or(0.0) + v);
    }
    for (c, m, v) in products {
        let e = by.entry(c).or_default().entry(m).or_default();
        e.1 = Some(e.1.unwrap_or(0.0) + v);
    }
    by.into_iter()
        .filter(|(c, _)| c.len() == 2)
        .filter_map(|(c, months)| {
            let (month, (cr, pr)) = months.iter().next_back()?;
            let history =
                months.iter().map(|(m, (a, b))| (m.to_string(), a.unwrap_or(0.0) + b.unwrap_or(0.0))).collect();
            Some(Stock { code: c.to_string(), crude_kbbl: *cr, products_kbbl: *pr, month: month.to_string(), history })
        })
        .filter(|s| s.total_mbbl() > 0.0)
        .collect()
}

/// Our World in Data's proved reserves CSV: the latest year per country.
/// Regions and groups (codes like OWID_WRL, or none) are left out.
pub fn parse_proved(csv: &str) -> Vec<Proved> {
    let mut lines = csv.lines();
    let Some(header) = lines.next() else { return Vec::new() };
    let cols: Vec<String> = header.split(',').map(|c| c.trim().trim_matches('"').to_ascii_lowercase()).collect();
    let code_at = cols.iter().position(|c| c == "code");
    let year_at = cols.iter().position(|c| c == "year");
    let value_at = cols.iter().position(|c| c.contains("reserve")).or(Some(3));
    let (Some(ci), Some(yi), Some(vi)) = (code_at, year_at, value_at) else { return Vec::new() };
    let world = map::world();
    let mut best: std::collections::HashMap<String, Proved> = std::collections::HashMap::new();
    for line in lines {
        // Names can hold commas inside quotes ("Korea, South"); the code,
        // year and value are the last columns, so count from the end.
        let f: Vec<&str> = line.split(',').collect();
        let back = cols.len() - 1;
        let get =
            |i: usize| (f.len() + i).checked_sub(1 + back).and_then(|j| f.get(j)).map(|s| s.trim().trim_matches('"'));
        let (Some(iso3), Some(year), Some(value)) = (get(ci), get(yi), get(vi)) else { continue };
        let Some(code) = world.iso2(iso3) else { continue };
        let (Ok(year), Ok(m3)) = (year.parse::<i32>(), value.parse::<f64>()) else { continue };
        let mbbl = m3 * M3_TO_BBL / 1e6;
        if best.get(code).is_none_or(|p| p.year < year) {
            best.insert(code.to_string(), Proved { code: code.to_string(), mbbl, year });
        }
    }
    let mut out: Vec<Proved> = best.into_values().filter(|p| p.mbbl > 0.0).collect();
    out.sort_by(|a, b| b.mbbl.total_cmp(&a.mbbl));
    out
}

// ------------------------------------------------------------------ fetch

/// What the worldwide sources gave, and what failed.
#[derive(Debug, Clone, Default)]
pub struct Extras {
    pub stocks: Vec<Stock>,
    pub proved: Vec<Proved>,
    pub problems: Vec<String>,
}

/// JODI and the EIA update monthly or yearly, and JODI's files are large,
/// so a good answer is kept for half a day.
const KEEP_FOR: std::time::Duration = std::time::Duration::from_secs(12 * 3600);

fn kept() -> &'static std::sync::Mutex<Option<(std::time::Instant, Extras)>> {
    static KEPT: std::sync::OnceLock<std::sync::Mutex<Option<(std::time::Instant, Extras)>>> =
        std::sync::OnceLock::new();
    KEPT.get_or_init(Default::default)
}

/// JODI's yearly files run to tens of megabytes, so they get their own
/// client with a longer timeout than the quick API calls.
fn slow_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(120))
        .user_agent(concat!("sontara/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

async fn first_of(client: &reqwest::Client, urls: Vec<String>) -> Result<String, String> {
    let mut last = String::from("no file");
    for url in urls {
        match client.get(&url).send().await {
            Ok(r) if r.status().is_success() => return r.text().await.map_err(crate::data::keycheck::network),
            Ok(r) => last = format!("answered with error {}", r.status().as_u16()),
            Err(e) => last = crate::data::keycheck::network(e),
        }
    }
    Err(last)
}

/// Asks JODI (crude and products) and Our World in Data at once.
pub async fn fetch() -> Extras {
    if let Ok(k) = kept().lock()
        && let Some((at, e)) = k.as_ref()
        && at.elapsed() < KEEP_FOR
    {
        return e.clone();
    }
    use chrono::Datelike;
    let year = chrono::Utc::now().year();
    let client = slow_client();
    let (crude, products, proved) = tokio::join!(
        first_of(&client, jodi_urls("primary", year)),
        first_of(&client, jodi_urls("secondary", year)),
        first_of(&client, vec![PROVED_URL.to_string()]),
    );
    let mut out = Extras::default();
    let crude = match crude {
        Ok(t) => parse_jodi(&t, &["CRUDEOIL"]),
        Err(e) => {
            out.problems.push(format!("JODI (crude stocks): {e}"));
            Vec::new()
        }
    };
    let products = match products {
        Ok(t) => parse_jodi(&t, &["TOTPRODS"]),
        Err(e) => {
            out.problems.push(format!("JODI (product stocks): {e}"));
            Vec::new()
        }
    };
    out.stocks = stocks(&crude, &products);
    out.stocks.sort_by(|a, b| b.total_mbbl().total_cmp(&a.total_mbbl()));
    match proved {
        Ok(t) => out.proved = parse_proved(&t),
        Err(e) => out.problems.push(format!("Our World in Data (proved reserves): {e}")),
    }
    if out.problems.is_empty()
        && let Ok(mut k) = kept().lock()
    {
        *k = Some((std::time::Instant::now(), out.clone()));
    }
    out
}

/// Strategic stocks outside the IEA at the end of 2025, from the EIA
/// (Today in Energy, 2026-03). Only used where World Oil Monitor has none.
pub fn eia_reserves() -> Vec<Reserve> {
    let r = |country: &str, code: &str, mbbl: f64, holder: &str, note: Option<&str>| Reserve {
        country: country.into(),
        code: code.into(),
        mbbl,
        days_imports: None,
        holder: holder.into(),
        as_of: "2025-12".into(),
        source: "EIA, Today in Energy (2026-03)".into(),
        estimated: true,
        note: note.map(str::to_string),
    };
    vec![
        r(
            "China",
            "CN",
            1400.0,
            "About 360 government and 1,000 state-directed commercial stocks",
            Some("China publishes no figure; the EIA's estimate"),
        ),
        r("Saudi Arabia", "SA", 82.0, "On-land storage (leased tanks abroad not counted)", None),
        r("Iran", "IR", 71.0, "On-land storage; current level unknown", None),
        r("United Arab Emirates", "AE", 34.0, "On-land storage (Fujairah caverns not counted)", None),
        r("South Korea", "KR", 79.0, "Government (KNOC), 2025 average", None),
        r("India", "IN", 21.4, "Government (ISPRL), March 2025", None),
    ]
}

/// Countries whose stocks aren't published, in plain words. Shown on the
/// card with whatever JODI or the EIA do have.
pub fn notes() -> Vec<Note> {
    [
        ("RU", "Russia keeps no public strategic oil reserve. JODI shows its monthly stocks when Russia reports them, and the EIA its oil in the ground."),
        ("IL", "Israel does not publish its emergency fuel stocks."),
        ("AM", "Armenia produces no oil and imports all its fuel. It publishes no stock figures."),
        ("CN", "China publishes no reserve figure. The number shown is the EIA's estimate of government and state-directed stocks."),
        ("IR", "Iran's stocks are estimated from satellite and shipping data; current levels are unknown."),
    ]
    .into_iter()
    .map(|(code, text)| Note { code: code.into(), text: text.into() })
    .collect()
}

/// A flag for a country code (🇬🇧), from its two letters.
pub fn flag(code: &str) -> String {
    let code = code.to_ascii_uppercase();
    if code.len() != 2 || !code.chars().all(|c| c.is_ascii_uppercase()) {
        return String::new();
    }
    code.chars().filter_map(|c| char::from_u32(0x1F1E6 + (c as u32 - 'A' as u32))).collect()
}

// ----------------------------------------------------------------- sample

/// Rough stocks for screenshots and offline use, thousand barrels
/// (crude, products), shaped like JODI's figures. Not real data.
pub fn sample_stocks() -> Vec<Stock> {
    let rows: [(&str, Option<f64>, Option<f64>); 22] = [
        ("US", Some(820_000.0), Some(790_000.0)),
        ("JP", Some(290_000.0), Some(170_000.0)),
        ("KR", Some(150_000.0), Some(90_000.0)),
        ("SA", Some(155_000.0), Some(35_000.0)),
        ("DE", Some(120_000.0), Some(130_000.0)),
        ("CA", Some(115_000.0), Some(50_000.0)),
        ("FR", Some(60_000.0), Some(95_000.0)),
        ("IN", Some(60_000.0), Some(70_000.0)),
        ("IT", Some(55_000.0), Some(60_000.0)),
        ("BR", Some(40_000.0), Some(30_000.0)),
        ("RU", Some(10_250.0), Some(41_000.0)),
        ("GB", Some(30_000.0), Some(40_000.0)),
        ("ES", Some(35_000.0), Some(32_000.0)),
        ("MX", Some(30_000.0), Some(25_000.0)),
        ("TR", Some(25_000.0), Some(30_000.0)),
        ("AU", Some(12_000.0), Some(28_000.0)),
        ("EG", Some(10_000.0), Some(12_000.0)),
        ("NG", Some(8_000.0), Some(6_000.0)),
        ("KZ", Some(9_000.0), Some(5_000.0)),
        ("AZ", Some(3_000.0), Some(1_000.0)),
        ("GE", None, Some(900.0)),
        ("AM", None, Some(820.0)),
    ];
    rows.iter()
        .enumerate()
        .map(|(n, &(code, crude, products))| {
            let total = crude.unwrap_or(0.0) + products.unwrap_or(0.0);
            let history = (0..12)
                .map(|i| {
                    let wave = ((i + n) as f64 * 0.9).sin() * 0.04 + (i as f64 - 11.0) * 0.003;
                    (format!("{}-{:02}", if i < 3 { 2025 } else { 2026 }, (i + 9) % 12 + 1), total * (1.0 + wave))
                })
                .collect();
            Stock { code: code.into(), crude_kbbl: crude, products_kbbl: products, month: "2026-09".into(), history }
        })
        .collect()
}

/// Proved reserves for screenshots and offline use, million barrels,
/// near the EIA's 2021 figures.
pub fn sample_proved() -> Vec<Proved> {
    [
        ("VE", 303_000.0),
        ("SA", 258_600.0),
        ("IR", 208_600.0),
        ("CA", 170_300.0),
        ("IQ", 145_000.0),
        ("AE", 107_000.0),
        ("KW", 101_500.0),
        ("RU", 80_000.0),
        ("LY", 48_400.0),
        ("US", 44_200.0),
        ("NG", 36_900.0),
        ("KZ", 30_000.0),
        ("CN", 26_000.0),
        ("QA", 25_200.0),
        ("BR", 12_700.0),
        ("DZ", 12_200.0),
        ("NO", 8_100.0),
        ("AO", 7_800.0),
        ("AZ", 7_000.0),
        ("MX", 6_100.0),
        ("OM", 5_400.0),
        ("IN", 4_600.0),
        ("EG", 3_300.0),
        ("GB", 2_500.0),
        ("IL", 12.0),
    ]
    .into_iter()
    .map(|(code, mbbl)| Proved { code: code.into(), mbbl, year: 2021 })
    .collect()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) const JODI_PRIMARY: &str =
        "REF_AREA,TIME_PERIOD,ENERGY_PRODUCT,FLOW_BREAKDOWN,UNIT_MEASURE,OBS_VALUE,ASSESSMENT_CODE
RU,2026-07,CRUDEOIL,CLOSTLV,KBBL,9800,2
RU,2026-08,CRUDEOIL,CLOSTLV,KBBL,10250,2
RU,2026-08,CRUDEOIL,CLOSTLV,KTONS,1400,2
RU,2026-08,CRUDEOIL,INDPROD,KBD,9200,1
IL,2026-08,CRUDEOIL,CLOSTLV,KBBL,x,3
SA,2026-08,CRUDEOIL,CLOSTLV,KBBL,155000,1
SA,2026-08,TOTCRUDE,CLOSTLV,KBBL,160000,1
";

    pub(crate) const JODI_SECONDARY: &str =
        "REF_AREA,TIME_PERIOD,ENERGY_PRODUCT,FLOW_BREAKDOWN,UNIT_MEASURE,OBS_VALUE,ASSESSMENT_CODE
RU,2026-08,TOTPRODS,CLOSTLV,KBBL,41000,2
AM,2026-06,TOTPRODS,CLOSTLV,KBBL,820,3
AM,2026-06,GASOLINE,CLOSTLV,KBBL,300,3
";

    pub(crate) const PROVED: &str = "entity,code,year,oil_reserves_m3
Armenia,ARM,2021,0
\"Korea, South\",KOR,2021,0
Russia,RUS,2020,12000000000
Russia,RUS,2021,12720000000
Israel,ISR,2021,1907000
World,OWID_WRL,2021,262000000000
";

    #[test]
    fn reads_jodi_closing_stocks() {
        let crude = parse_jodi(JODI_PRIMARY, &["CRUDEOIL"]);
        assert_eq!(crude.len(), 3, "kbbl closing stocks only, no confidential rows");
        let products = parse_jodi(JODI_SECONDARY, &["TOTPRODS"]);
        let s = stocks(&crude, &products);
        let ru = s.iter().find(|s| s.code == "RU").unwrap();
        assert_eq!((ru.crude_kbbl, ru.products_kbbl, ru.month.as_str()), (Some(10250.0), Some(41000.0), "2026-08"));
        assert_eq!(ru.history.len(), 2);
        assert!((ru.total_mbbl() - 51.25).abs() < 1e-9);
        let am = s.iter().find(|s| s.code == "AM").unwrap();
        assert_eq!((am.crude_kbbl, am.products_kbbl), (None, Some(820.0)));
        assert!(s.iter().all(|s| s.code != "IL"), "x is confidential, not zero");
        assert!(parse_jodi("<html>", &["CRUDEOIL"]).is_empty());
    }

    #[test]
    fn reads_proved_reserves() {
        let p = parse_proved(PROVED);
        assert_eq!(p.len(), 2, "zero and regions left out");
        assert_eq!((p[0].code.as_str(), p[0].year), ("RU", 2021));
        assert!((p[0].mbbl - 80_006.4).abs() < 0.1, "{}", p[0].mbbl);
        assert_eq!(p[1].code, "IL");
        assert!((p[1].mbbl - 12.0).abs() < 0.1);
    }

    #[test]
    fn flags_from_codes() {
        assert_eq!(flag("am"), "🇦🇲");
        assert_eq!(flag("GB"), "🇬🇧");
        assert_eq!(flag("--"), "");
    }

    #[test]
    fn jodi_years() {
        let u = jodi_urls("primary", 2026);
        assert!(u[0].ends_with("/annual-csv/primary/primaryyear2026.csv"));
        assert!(u[3].ends_with("/annual-csv/primary/2025.csv"));
    }
}
