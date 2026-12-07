//! A company's sales, profits and plans, from free sources.
//!
//! - **SEC EDGAR company facts** (free, no key): every number the company
//!   has put in its 10-Q and 10-K reports, in machine-readable form. From
//!   them come quarterly and yearly revenue, gross and operating profit,
//!   net income, earnings per share, research spending and cash flow.
//!   Reports give the fourth quarter only inside the full year, and cash
//!   flow only as "year to date", so single quarters are worked out by
//!   subtraction (the full year minus the first nine months).
//! - **The filing list** (free): recent 8-K reports, so the screen can say
//!   what happened lately (results, contracts, leadership changes) and
//!   roughly when the next results are due.
//! - **The latest 10-Q or 10-K itself**: its tagged figures (inline XBRL)
//!   split revenue by product, business segment and region.
//! - **The latest earnings press release** (8-K exhibit 99): sentences that
//!   give an outlook ("revenue is expected to be $X") and announcements of
//!   products, quoted word for word with their source.
//! - **Finnhub** (free key, optional): what analysts expect for the next
//!   report, and whether the company beat or missed in recent quarters.
//!
//! Everything shown carries its source and date; nothing is guessed.

use std::collections::{BTreeMap, HashMap};

use chrono::{Datelike, Duration as Days, NaiveDate, Utc};
use serde::Deserialize;
use serde_json::value::RawValue;

use super::edgar;

/// One stretch of time (a quarter or a fiscal year) and its numbers. Money
/// is in the reporting currency, in units (not millions).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Period {
    pub start: Option<NaiveDate>,
    pub end: NaiveDate,
    pub revenue: Option<f64>,
    pub gross: Option<f64>,
    pub operating: Option<f64>,
    pub net: Option<f64>,
    /// Diluted earnings per share.
    pub eps: Option<f64>,
    /// Research and development spending.
    pub rnd: Option<f64>,
    /// Cash from operations, and spending on property and equipment.
    pub cash_ops: Option<f64>,
    pub capex: Option<f64>,
    /// Paid out to shareholders: shares bought back, and dividends.
    pub buybacks: Option<f64>,
    pub dividends: Option<f64>,
    /// Diluted share count used for earnings per share.
    pub shares: Option<f64>,
    /// On the balance sheet at the quarter's end: cash and short-term
    /// investments, and borrowings (short and long term).
    pub cash: Option<f64>,
    pub debt: Option<f64>,
    /// True when a number had to be worked out (a fourth quarter from the
    /// full year), not read straight from a report.
    pub derived: bool,
}

impl Period {
    pub fn margin(&self, part: Option<f64>) -> Option<f64> {
        let r = self.revenue.filter(|r| *r > 0.0)?;
        Some(part? / r * 100.0)
    }

    pub fn free_cash(&self) -> Option<f64> {
        Some(self.cash_ops? - self.capex.unwrap_or(0.0))
    }
}

/// Something the company filed recently, in plain words.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Event {
    pub date: NaiveDate,
    pub form: String,
    pub what: String,
    pub url: String,
}

/// What analysts expect for the next report (Finnhub).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Estimate {
    pub date: NaiveDate,
    /// "bmo", "amc" or "dmh", as in fundamentals.
    pub hour: String,
    pub eps: Option<f64>,
    pub revenue: Option<f64>,
}

/// How many analysts say what, in one month (Finnhub).
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Ratings {
    pub month: NaiveDate,
    pub strong_buy: u32,
    pub buy: u32,
    pub hold: u32,
    pub sell: u32,
    pub strong_sell: u32,
}

impl Ratings {
    pub fn total(&self) -> u32 {
        self.strong_buy + self.buy + self.hold + self.sell + self.strong_sell
    }

    /// Share of analysts saying buy or strong buy, 0 to 1.
    pub fn buy_share(&self) -> f64 {
        (self.strong_buy + self.buy) as f64 / self.total().max(1) as f64
    }
}

/// An insider's open-market trade (Finnhub, from SEC Form 4).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct InsiderTrade {
    pub name: String,
    pub date: NaiveDate,
    /// Shares bought (positive) or sold (negative).
    pub shares: f64,
    pub price: Option<f64>,
}

impl InsiderTrade {
    pub fn value(&self) -> Option<f64> {
        Some(self.shares * self.price?)
    }
}

/// One past quarter's earnings per share against the estimate (Finnhub).
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Surprise {
    pub period: NaiveDate,
    pub actual: f64,
    pub estimate: f64,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Financials {
    pub name: String,
    /// "USD", or the currency a foreign company reports in.
    pub currency: String,
    /// Month the fiscal year ends (1 to 12).
    pub fy_end_month: u32,
    /// Oldest first, up to 16, so the latest 12 can show growth against a
    /// year before.
    pub quarters: Vec<Period>,
    /// Fiscal years, oldest first, up to 6.
    pub years: Vec<Period>,
    /// Shares outstanding and the date they were counted, for a live
    /// market value from the live price.
    pub shares: Option<(f64, NaiveDate)>,
    /// Newest first.
    pub events: Vec<Event>,
    /// When results are next due: Finnhub's date if there is a key, or a
    /// year after the matching report last year.
    pub next_report: Option<NextReport>,
    pub surprises: Vec<Surprise>,
    /// Analysts' buy, hold and sell counts by month, oldest first (Finnhub).
    pub ratings: Vec<Ratings>,
    /// Insiders' trades of the last six months, newest first (Finnhub).
    pub insiders: Vec<InsiderTrade>,
    /// Link to the company's filing list on sec.gov.
    pub filings_url: String,
    /// Why some part is missing (no Finnhub key, …), to show quietly.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub enum NextReport {
    /// Finnhub's earnings calendar.
    Scheduled(Estimate),
    /// A year after last year's matching results release.
    Expected(NaiveDate),
}

impl Financials {
    /// The four latest quarters added up, when they follow each other.
    pub fn ttm(&self, pick: impl Fn(&Period) -> Option<f64>) -> Option<f64> {
        let q = self.quarters.len();
        if q < 4 {
            return None;
        }
        let last4 = &self.quarters[q - 4..];
        let span = (last4[3].end - last4[0].end).num_days();
        if !(250..=300).contains(&span) {
            return None;
        }
        last4.iter().map(&pick).sum()
    }

    /// Growth of `pick` in quarter `i` against the same quarter a year before.
    pub fn yoy(&self, i: usize, pick: impl Fn(&Period) -> Option<f64>) -> Option<f64> {
        let now = self.quarters.get(i)?;
        let before = self.quarters[..i].iter().rev().find(|p| ((now.end - p.end).num_days() - 365).abs() <= 20)?;
        growth(pick(now)?, pick(before)?)
    }

    /// "Q3 FY26" for a quarter ending on `end`.
    pub fn quarter_label(&self, end: NaiveDate) -> String {
        fiscal_label(end, self.fy_end_month)
    }
}

/// Percent change from `before` to `now`; None when `before` is zero or
/// the sign flipped (a "growth" from a loss means nothing).
pub fn growth(now: f64, before: f64) -> Option<f64> {
    (before > 0.0 && now >= 0.0 || before < 0.0 && now < 0.0)
        .then(|| (now - before) / before.abs() * 100.0)
        .filter(|g| g.is_finite())
}

/// Revenue split one way (by product, segment or region) for one period.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Group {
    pub title: &'static str,
    pub slices: Vec<Slice>,
    /// Total revenue for the period, when the report gives it.
    pub total: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Slice {
    pub name: String,
    pub value: f64,
    /// The same slice a year before, for growth.
    pub prior: Option<f64>,
}

/// A sentence quoted from a filing.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Quote {
    pub text: String,
    /// "8-K earnings release, 2026-11-19".
    pub source: String,
    pub url: String,
}

/// What the latest documents say: revenue split, outlook, announcements.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Breakdown {
    /// The report the split comes from: form, filing date, link.
    pub form: String,
    pub filed: String,
    pub url: String,
    /// End of the period the split covers, and its length in months.
    pub end: Option<NaiveDate>,
    pub months: u32,
    pub groups: Vec<Group>,
    pub outlook: Vec<Quote>,
    pub highlights: Vec<Quote>,
    pub notes: Vec<String>,
}

// ---------------------------------------------------------------------------
// Company facts

/// Tags for each line, in order of preference. Companies change tags over
/// the years, so each period takes the first tag that has it.
const REVENUE: &[&str] = &[
    "Revenues",
    "RevenueFromContractWithCustomerExcludingAssessedTax",
    "RevenueFromContractWithCustomerIncludingAssessedTax",
    "SalesRevenueNet",
    "SalesRevenueGoodsNet",
    "RevenuesNetOfInterestExpense",
    "Revenue",
];
const COST: &[&str] = &["CostOfRevenue", "CostOfGoodsAndServicesSold", "CostOfGoodsSold", "CostOfSales"];
const GROSS: &[&str] = &["GrossProfit"];
const OPERATING: &[&str] = &["OperatingIncomeLoss", "ProfitLossFromOperatingActivities"];
const NET: &[&str] = &["NetIncomeLoss", "ProfitLossAttributableToOwnersOfParent", "ProfitLoss"];
const EPS: &[&str] = &["EarningsPerShareDiluted", "DilutedEarningsLossPerShare", "EarningsPerShareBasicAndDiluted"];
const RND: &[&str] = &["ResearchAndDevelopmentExpense", "ResearchAndDevelopmentExpenseExcludingAcquiredInProcessCost"];
const CASH_OPS: &[&str] = &["NetCashProvidedByUsedInOperatingActivities", "CashFlowsFromUsedInOperatingActivities"];
const BUYBACKS: &[&str] = &["PaymentsForRepurchaseOfCommonStock", "PaymentsForRepurchaseOfEquity"];
const DIVIDENDS: &[&str] = &["PaymentsOfDividendsCommonStock", "PaymentsOfDividends", "DividendsPaid"];
const DILUTED: &[&str] =
    &["WeightedAverageNumberOfDilutedSharesOutstanding", "WeightedAverageNumberOfShareOutstandingBasicAndDiluted"];
const CASH: &[&str] = &[
    "CashAndCashEquivalentsAtCarryingValue",
    "CashCashEquivalentsRestrictedCashAndRestrictedCashEquivalents",
    "CashAndCashEquivalents",
];
const INVESTMENTS: &[&str] =
    &["ShortTermInvestments", "MarketableSecuritiesCurrent", "AvailableForSaleSecuritiesDebtSecuritiesCurrent"];
const LONG_DEBT: &[&str] = &["LongTermDebt", "LongTermDebtAndCapitalLeaseObligations"];
const LONG_DEBT_PARTS: &[&str] = &["LongTermDebtNoncurrent", "LongTermDebtCurrent"];
const SHORT_DEBT: &[&str] = &["CommercialPaper", "ShortTermBorrowings"];
const CAPEX: &[&str] = &[
    "PaymentsToAcquirePropertyPlantAndEquipment",
    "PaymentsToAcquireProductiveAssets",
    "PurchaseOfPropertyPlantAndEquipmentClassifiedAsInvestingActivities",
];

#[derive(Deserialize)]
struct FactsRoot<'a> {
    #[serde(default, rename = "entityName")]
    name: String,
    #[serde(borrow, default)]
    facts: HashMap<String, HashMap<String, &'a RawValue>>,
}

#[derive(Deserialize)]
struct Concept {
    #[serde(default)]
    units: HashMap<String, Vec<RawFact>>,
}

#[derive(Deserialize, Clone)]
struct RawFact {
    start: Option<String>,
    end: String,
    val: f64,
    #[serde(default)]
    filed: String,
}

/// A value over a stretch of time, as reported.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Span {
    start: NaiveDate,
    end: NaiveDate,
    val: f64,
}

fn date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// The values of the first of `names` found in each period, one per
/// (start, end), the most recently filed winning (restatements).
fn spans(facts: &HashMap<String, HashMap<String, &RawValue>>, names: &[&str], unit: &str) -> Vec<Span> {
    let mut out: BTreeMap<(NaiveDate, NaiveDate), (String, f64)> = BTreeMap::new();
    for name in names {
        let mut mine: BTreeMap<(NaiveDate, NaiveDate), (String, f64)> = BTreeMap::new();
        for ns in ["us-gaap", "ifrs-full"] {
            let Some(raw) = facts.get(ns).and_then(|m| m.get(*name)) else { continue };
            let Ok(c) = serde_json::from_str::<Concept>(raw.get()) else { continue };
            let Some(list) = c.units.get(unit) else { continue };
            for f in list {
                let (Some(s), Some(e)) = (f.start.as_deref().and_then(date), date(&f.end)) else { continue };
                let slot = mine.entry((s, e)).or_insert_with(|| (f.filed.clone(), f.val));
                if f.filed > slot.0 {
                    *slot = (f.filed.clone(), f.val);
                }
            }
        }
        for (k, v) in mine {
            out.entry(k).or_insert(v);
        }
    }
    out.into_iter().map(|((start, end), (_, val))| Span { start, end, val }).collect()
}

/// Balance sheet values (no start date) of the first of `names` that has
/// each date, the most recently filed winning.
fn instants(
    facts: &HashMap<String, HashMap<String, &RawValue>>,
    names: &[&str],
    unit: &str,
) -> BTreeMap<NaiveDate, f64> {
    let mut out: BTreeMap<NaiveDate, f64> = BTreeMap::new();
    for name in names {
        let mut mine: BTreeMap<NaiveDate, (String, f64)> = BTreeMap::new();
        for ns in ["us-gaap", "ifrs-full"] {
            let Some(raw) = facts.get(ns).and_then(|m| m.get(*name)) else { continue };
            let Ok(c) = serde_json::from_str::<Concept>(raw.get()) else { continue };
            for f in c.units.get(unit).into_iter().flatten() {
                if f.start.is_some() {
                    continue;
                }
                let Some(e) = date(&f.end) else { continue };
                let slot = mine.entry(e).or_insert_with(|| (f.filed.clone(), f.val));
                if f.filed > slot.0 {
                    *slot = (f.filed.clone(), f.val);
                }
            }
        }
        for (k, (_, v)) in mine {
            out.entry(k).or_insert(v);
        }
    }
    out
}

fn days(s: &Span) -> i64 {
    (s.end - s.start).num_days()
}

fn is_quarter(d: i64) -> bool {
    (80..=100).contains(&d)
}

fn is_year(d: i64) -> bool {
    (350..=380).contains(&d)
}

/// Single quarters: those reported as such, plus those worked out from
/// year-to-date figures (six months minus three, a year minus nine
/// months). Keyed by end date; the flag says "worked out".
fn quarters_of(list: &[Span], additive: bool) -> BTreeMap<NaiveDate, (f64, bool)> {
    let mut q: BTreeMap<NaiveDate, (f64, bool)> = BTreeMap::new();
    for s in list.iter().filter(|s| is_quarter(days(s))) {
        q.insert(s.end, (s.val, false));
    }
    if !additive {
        return q;
    }
    for long in list.iter().filter(|s| days(s) > 100 && days(s) <= 380) {
        if q.contains_key(&long.end) {
            continue;
        }
        let shorter = list
            .iter()
            .find(|s| s.start == long.start && is_quarter((long.end - s.end).num_days()) && days(s) < days(long));
        if let Some(s) = shorter {
            q.insert(long.end, (long.val - s.val, true));
        }
    }
    // No year-to-date figures: a year minus its three reported quarters.
    for year in list.iter().filter(|s| is_year(days(s))) {
        if q.contains_key(&year.end) {
            continue;
        }
        let inside: Vec<f64> = q
            .range(year.start + Days::days(1)..year.end)
            .filter(|(_, (_, derived))| !derived)
            .map(|(_, (v, _))| *v)
            .collect();
        if inside.len() == 3 {
            q.insert(year.end, (year.val - inside.iter().sum::<f64>(), true));
        }
    }
    q
}

fn years_of(list: &[Span]) -> BTreeMap<NaiveDate, (NaiveDate, f64)> {
    list.iter().filter(|s| is_year(days(s))).map(|s| (s.end, (s.start, s.val))).collect()
}

/// The month a fiscal year ends, from its end date. Years of 52 or 53
/// weeks end on a weekday near the month's end, sometimes a few days into
/// the next month, so those count as the month before.
fn fiscal_month(end: NaiveDate) -> u32 {
    (end - Days::days(7)).month()
}

/// "Q3 FY26": which quarter of which fiscal year ends on `end`, for a
/// fiscal year ending in month `fy_end`. Fiscal years are named after the
/// calendar year they end in.
pub fn fiscal_label(end: NaiveDate, fy_end: u32) -> String {
    let m = fiscal_month(end);
    let year = (end - Days::days(7)).year();
    let after = (m as i32 - fy_end as i32 - 1).rem_euclid(12); // months into the fiscal year, 0 to 11
    let q = after / 3 + 1;
    let fy = if m > fy_end { year + 1 } else { year };
    if fy_end == 12 { format!("Q{q} {fy}") } else { format!("Q{q} FY{:02}", fy % 100) }
}

/// Reads the company facts JSON into quarters and years.
pub fn parse_facts(text: &str) -> Result<Financials, String> {
    let root: FactsRoot = serde_json::from_str(text).map_err(|_| "The SEC's company facts couldn't be read.")?;
    let facts = &root.facts;
    // The currency: whichever the revenue is reported in, USD first.
    let currency = ["USD", "EUR", "TWD", "JPY", "GBP", "CNY", "CAD", "DKK", "CHF", "KRW", "INR", "BRL", "SEK"]
        .into_iter()
        .find(|u| !spans(facts, REVENUE, u).is_empty())
        .unwrap_or("USD")
        .to_string();
    let money = |names: &[&str]| spans(facts, names, &currency);
    let per_share = format!("{currency}/shares");

    let revenue = money(REVENUE);
    if revenue.is_empty() {
        return Err(
            "This company doesn't report revenue in a form Sontara can read (funds and trusts often don't).".into()
        );
    }
    let lines: [(&[&str], bool); 12] = [
        (REVENUE, true),
        (COST, true),
        (GROSS, true),
        (OPERATING, true),
        (NET, true),
        (EPS, false),
        (RND, true),
        (CASH_OPS, true),
        (CAPEX, true),
        (BUYBACKS, true),
        (DIVIDENDS, true),
        (DILUTED, false),
    ];
    let mut by_q: Vec<BTreeMap<NaiveDate, (f64, bool)>> = Vec::new();
    let mut by_y: Vec<BTreeMap<NaiveDate, (NaiveDate, f64)>> = Vec::new();
    for (names, additive) in lines {
        let list = if names == EPS {
            spans(facts, names, &per_share)
        } else if names == DILUTED {
            spans(facts, names, "shares")
        } else {
            money(names)
        };
        by_q.push(quarters_of(&list, additive));
        by_y.push(years_of(&list));
    }

    let fill = |p: &mut Period, get: &dyn Fn(usize) -> Option<f64>| {
        p.revenue = get(0);
        let cost = get(1);
        p.gross = get(2).or_else(|| Some(p.revenue? - cost?));
        p.operating = get(3);
        p.net = get(4);
        p.eps = get(5);
        p.rnd = get(6);
        p.cash_ops = get(7);
        p.capex = get(8);
        p.buybacks = get(9);
        p.dividends = get(10);
        p.shares = get(11);
    };
    // The balance sheet, on each quarter's last day.
    let cash = instants(facts, CASH, &currency);
    let invest = instants(facts, INVESTMENTS, &currency);
    let long = instants(facts, LONG_DEBT, &currency);
    let noncurrent = instants(facts, &LONG_DEBT_PARTS[..1], &currency);
    let current = instants(facts, &LONG_DEBT_PARTS[1..], &currency);
    let short = instants(facts, SHORT_DEBT, &currency);
    let balance = |p: &mut Period| {
        let e = p.end;
        p.cash = cash.get(&e).map(|c| c + invest.get(&e).unwrap_or(&0.0));
        let long = long.get(&e).copied().or_else(|| {
            let n = noncurrent.get(&e).copied();
            let c = current.get(&e).copied();
            (n.is_some() || c.is_some()).then(|| n.unwrap_or(0.0) + c.unwrap_or(0.0))
        });
        let short = short.get(&e).copied();
        p.debt = (long.is_some() || short.is_some()).then(|| long.unwrap_or(0.0) + short.unwrap_or(0.0));
    };

    let mut quarters: Vec<Period> = by_q[0]
        .iter()
        .map(|(end, (_, derived))| {
            let mut p = Period { end: *end, derived: *derived, ..Period::default() };
            fill(&mut p, &|i| by_q[i].get(end).map(|v| v.0));
            balance(&mut p);
            p
        })
        .collect();
    // Cash flow comes as year to date, so its single quarters can only be
    // worked out when the quarter before is there too; that's handled in
    // quarters_of. Keep the latest 16.
    let skip = quarters.len().saturating_sub(16);
    quarters.drain(..skip);

    let mut years: Vec<Period> = by_y[0]
        .iter()
        .map(|(end, (start, _))| {
            let mut p = Period { start: Some(*start), end: *end, ..Period::default() };
            fill(&mut p, &|i| by_y[i].get(end).map(|v| v.1));
            p
        })
        .collect();
    let skip = years.len().saturating_sub(6);
    years.drain(..skip);

    let fy_end_month = years.last().map(|y| fiscal_month(y.end)).unwrap_or(12);

    // Shares outstanding, from the cover page of the latest report.
    let shares = facts
        .get("dei")
        .and_then(|m| m.get("EntityCommonStockSharesOutstanding"))
        .and_then(|raw| serde_json::from_str::<Concept>(raw.get()).ok())
        .and_then(|c| c.units.get("shares").cloned())
        .and_then(|list| {
            // Several share classes report on the same date: add them.
            let latest = list.iter().filter_map(|f| date(&f.end)).max()?;
            let mut seen = Vec::new();
            let total: f64 = list
                .iter()
                .filter(|f| date(&f.end) == Some(latest))
                .filter(|f| {
                    let new = !seen.contains(&(f.val as i64));
                    seen.push(f.val as i64);
                    new
                })
                .map(|f| f.val)
                .sum();
            (total > 0.0).then_some((total, latest))
        });

    Ok(Financials { name: root.name, currency, fy_end_month, quarters, years, shares, ..Financials::default() })
}

// ---------------------------------------------------------------------------
// The filing list: recent events and when results are next due

#[derive(Deserialize)]
struct Submissions {
    filings: Filings,
}
#[derive(Deserialize)]
struct Filings {
    recent: Recent,
}
#[derive(Deserialize, Default)]
pub(crate) struct Recent {
    form: Vec<String>,
    #[serde(rename = "accessionNumber")]
    accession: Vec<String>,
    #[serde(rename = "primaryDocument")]
    document: Vec<String>,
    #[serde(rename = "filingDate")]
    date: Vec<String>,
    #[serde(default)]
    items: Vec<String>,
}

/// One row of the filing list.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Filed {
    pub form: String,
    pub date: NaiveDate,
    pub accession: String,
    pub document: String,
    pub items: String,
}

impl Filed {
    pub fn folder(&self, cik: u64) -> String {
        format!("https://www.sec.gov/Archives/edgar/data/{cik}/{}", self.accession.replace('-', ""))
    }

    pub fn url(&self, cik: u64) -> String {
        format!("{}/{}", self.folder(cik), self.document)
    }
}

pub fn parse_filings(text: &str) -> Result<Vec<Filed>, String> {
    let s: Submissions = serde_json::from_str(text).map_err(|_| "The SEC's filing list couldn't be read.")?;
    let r = s.filings.recent;
    Ok((0..r.form.len())
        .filter_map(|i| {
            Some(Filed {
                form: r.form.get(i)?.clone(),
                date: date(r.date.get(i)?)?,
                accession: r.accession.get(i)?.clone(),
                document: r.document.get(i)?.clone(),
                items: r.items.get(i).cloned().unwrap_or_default(),
            })
        })
        .collect())
}

/// What an 8-K item number means, in plain words. Items that are only
/// paperwork (exhibits) are left out.
fn item_words(code: &str) -> Option<&'static str> {
    Some(match code.trim() {
        "1.01" => "Signed a major agreement",
        "1.02" => "Ended a major agreement",
        "1.05" => "Reported a cybersecurity incident",
        "2.01" => "Completed a purchase or sale of a business",
        "2.02" => "Reported results",
        "2.03" => "Took on new debt",
        "2.05" => "Announced restructuring costs",
        "2.06" => "Wrote down assets",
        "3.01" => "Stock listing notice",
        "3.03" => "Changed shareholder rights",
        "4.01" => "Changed auditors",
        "4.02" => "Said earlier reports can't be relied on",
        "5.01" => "Change in control",
        "5.02" => "Leadership or board change",
        "5.03" => "Changed its bylaws",
        "5.07" => "Shareholder vote results",
        "7.01" => "Shared an investor update",
        "8.01" => "Other company news",
        _ => return None,
    })
}

/// Recent filings worth knowing about, newest first, at most 12.
pub fn events(list: &[Filed], cik: u64) -> Vec<Event> {
    let mut out = Vec::new();
    for f in list {
        let what: String = match f.form.as_str() {
            "8-K" => {
                let words: Vec<&str> = f.items.split(',').filter_map(item_words).collect();
                if words.is_empty() {
                    continue;
                }
                words.join("; ")
            }
            "10-Q" => "Quarterly report".into(),
            "10-K" => "Annual report".into(),
            "20-F" | "40-F" => "Annual report (foreign company)".into(),
            "6-K" => "Report from a foreign company".into(),
            "DEF 14A" => "Proxy statement: the annual meeting is coming up".into(),
            "S-1" | "S-3" | "S-3ASR" => "Registered securities to sell".into(),
            "SC 13D" | "SC 13D/A" => "A big shareholder disclosed plans".into(),
            _ => continue,
        };
        out.push(Event { date: f.date, form: f.form.clone(), what, url: f.url(cik) });
        if out.len() == 12 {
            break;
        }
    }
    out
}

/// When results are likely next: a year after the results release that
/// came soonest after this date last year.
pub fn expected_report(list: &[Filed], today: NaiveDate) -> Option<NaiveDate> {
    list.iter()
        .filter(|f| f.form == "8-K" && f.items.split(',').any(|i| i.trim() == "2.02"))
        .map(|f| f.date + Days::days(364))
        .filter(|d| *d >= today)
        .min()
}

// ---------------------------------------------------------------------------
// Finnhub: estimates and surprises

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
    #[serde(rename = "epsEstimate")]
    eps: Option<f64>,
    #[serde(rename = "revenueEstimate")]
    revenue: Option<f64>,
}

pub fn parse_estimate(text: &str, today: NaiveDate) -> Option<Estimate> {
    let cal: Calendar = serde_json::from_str(text).ok()?;
    cal.items
        .into_iter()
        .filter_map(|i| Some(Estimate { date: date(&i.date)?, hour: i.hour, eps: i.eps, revenue: i.revenue }))
        .filter(|e| e.date >= today)
        .min_by_key(|e| e.date)
}

#[derive(Deserialize)]
struct RawSurprise {
    period: String,
    actual: Option<f64>,
    estimate: Option<f64>,
}

/// Oldest first.
pub fn parse_surprises(text: &str) -> Vec<Surprise> {
    let list: Vec<RawSurprise> = serde_json::from_str(text).unwrap_or_default();
    let mut out: Vec<Surprise> = list
        .into_iter()
        .filter_map(|s| Some(Surprise { period: date(&s.period)?, actual: s.actual?, estimate: s.estimate? }))
        .collect();
    out.sort_by_key(|s| s.period);
    out
}

#[derive(Deserialize)]
struct RawRatings {
    period: String,
    #[serde(default, rename = "strongBuy")]
    strong_buy: u32,
    #[serde(default)]
    buy: u32,
    #[serde(default)]
    hold: u32,
    #[serde(default)]
    sell: u32,
    #[serde(default, rename = "strongSell")]
    strong_sell: u32,
}

/// Monthly analyst counts, oldest first, at most 12 months.
pub fn parse_ratings(text: &str) -> Vec<Ratings> {
    let list: Vec<RawRatings> = serde_json::from_str(text).unwrap_or_default();
    let mut out: Vec<Ratings> = list
        .into_iter()
        .filter_map(|r| {
            Some(Ratings {
                month: date(&r.period)?,
                strong_buy: r.strong_buy,
                buy: r.buy,
                hold: r.hold,
                sell: r.sell,
                strong_sell: r.strong_sell,
            })
        })
        .filter(|r| r.total() > 0)
        .collect();
    out.sort_by_key(|r| r.month);
    out.dedup_by_key(|r| r.month);
    let skip = out.len().saturating_sub(12);
    out.drain(..skip);
    out
}

#[derive(Deserialize)]
struct InsiderRoot {
    #[serde(default)]
    data: Vec<RawInsider>,
}
#[derive(Deserialize)]
struct RawInsider {
    #[serde(default)]
    name: String,
    #[serde(default)]
    change: f64,
    #[serde(default, rename = "transactionDate")]
    date: String,
    #[serde(default, rename = "transactionCode")]
    code: String,
    #[serde(rename = "transactionPrice")]
    price: Option<f64>,
}

/// Open-market buys (code P) and sales (code S), newest first. Grants,
/// option exercises and gifts aren't decisions to buy or sell, so they
/// are left out.
pub fn parse_insiders(text: &str) -> Vec<InsiderTrade> {
    let root: InsiderRoot = serde_json::from_str(text).unwrap_or(InsiderRoot { data: Vec::new() });
    let mut out: Vec<InsiderTrade> = root
        .data
        .into_iter()
        .filter(|r| matches!(r.code.as_str(), "P" | "S") && r.change != 0.0)
        .filter_map(|r| {
            Some(InsiderTrade {
                name: r.name,
                date: date(&r.date)?,
                shares: r.change,
                price: r.price.filter(|p| *p > 0.0),
            })
        })
        .collect();
    out.sort_by_key(|x| std::cmp::Reverse(x.date));
    out
}

async fn finnhub(client: &reqwest::Client, key: &str, path: &str, query: &[(&str, &str)]) -> Option<String> {
    let resp = client
        .get(format!("https://finnhub.io/api/v1/{path}"))
        .query(query)
        .header("X-Finnhub-Token", key)
        .send()
        .await
        .ok()?;
    if resp.status().as_u16() != 200 {
        return None;
    }
    resp.text().await.ok()
}

// ---------------------------------------------------------------------------
// Fetching

/// The numbers, events and estimates. Quick: two SEC requests and two
/// Finnhub ones.
pub async fn fetch(
    client: &reqwest::Client,
    ticker: &str,
    contact: &str,
    finnhub_key: Option<String>,
) -> Result<Financials, String> {
    let cik = edgar::cik(client, ticker, contact).await?;
    let facts_url = format!("https://data.sec.gov/api/xbrl/companyfacts/CIK{cik:010}.json");
    let list_url = format!("https://data.sec.gov/submissions/CIK{cik:010}.json");
    let today = Utc::now().date_naive();
    let from = today.to_string();
    let until = (today + Days::days(120)).to_string();
    let symbol = ticker.to_ascii_uppercase();
    let cal_q = [("symbol", symbol.as_str()), ("from", from.as_str()), ("to", until.as_str())];
    let sur_q = [("symbol", symbol.as_str())];
    let half_year = (today - Days::days(183)).to_string();
    let ins_q = [("symbol", symbol.as_str()), ("from", half_year.as_str())];
    let finn = async {
        match &finnhub_key {
            Some(k) => tokio::join!(
                finnhub(client, k, "calendar/earnings", &cal_q),
                finnhub(client, k, "stock/earnings", &sur_q),
                finnhub(client, k, "stock/recommendation", &sur_q),
                finnhub(client, k, "stock/insider-transactions", &ins_q),
            ),
            None => (None, None, None, None),
        }
    };
    let (facts, list, (cal, sur, rec, ins)) =
        tokio::join!(edgar::get(client, &facts_url, contact), edgar::get(client, &list_url, contact), finn);
    let facts = facts?;
    let mut fin = tokio::task::spawn_blocking(move || parse_facts(&facts)).await.map_err(|e| e.to_string())??;
    fin.filings_url = format!(
        "https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK={cik}&type=&dateb=&owner=include&count=40"
    );
    if let Ok(list) = list.and_then(|l| parse_filings(&l)) {
        fin.events = events(&list, cik);
        fin.next_report = expected_report(&list, today).map(NextReport::Expected);
    }
    if let Some(e) = cal.and_then(|t| parse_estimate(&t, today)) {
        fin.next_report = Some(NextReport::Scheduled(e));
    }
    fin.surprises = sur.map(|t| parse_surprises(&t)).unwrap_or_default();
    fin.ratings = rec.map(|t| parse_ratings(&t)).unwrap_or_default();
    fin.insiders = ins.map(|t| parse_insiders(&t)).unwrap_or_default();
    if finnhub_key.is_none() {
        fin.notes
            .push("Add a free Finnhub key (keys command) for estimates, analyst ratings and insider trades.".into());
    }
    Ok(fin)
}

/// The revenue split, outlook and announcements, from the latest report
/// and earnings release. Slower: these are documents of a few MB.
pub async fn fetch_breakdown(client: &reqwest::Client, ticker: &str, contact: &str) -> Result<Breakdown, String> {
    let cik = edgar::cik(client, ticker, contact).await?;
    let list = edgar::get(client, &format!("https://data.sec.gov/submissions/CIK{cik:010}.json"), contact).await?;
    let list = parse_filings(&list)?;
    let mut b = Breakdown::default();

    let report = list.iter().find(|f| matches!(f.form.as_str(), "10-Q" | "10-K" | "20-F" | "40-F"));
    let release = list.iter().find(|f| f.form == "8-K" && f.items.split(',').any(|i| i.trim() == "2.02"));

    let split = async {
        let r = report?;
        let url = r.url(cik);
        let doc = edgar::get(client, &url, contact).await.ok()?;
        // Member names ("IPhoneMember") have proper labels ("iPhone") in the
        // filing's label file, next to the document.
        let stem = r.document.trim_end_matches(".htm").trim_end_matches(".html");
        let labels =
            edgar::get(client, &format!("{}/{stem}_lab.xml", r.folder(cik)), contact).await.unwrap_or_default();
        let parsed = tokio::task::spawn_blocking(move || {
            let labels = parse_labels(&labels);
            revenue_split(&doc, &labels)
        })
        .await
        .ok()?;
        Some((r.clone(), url, parsed))
    };
    let quotes = async {
        let r = release?;
        let index = edgar::get(client, &format!("{}/index.json", r.folder(cik)), contact).await.ok()?;
        let exhibit = press_release_file(&index, &r.document)?;
        let url = format!("{}/{exhibit}", r.folder(cik));
        let doc = edgar::get(client, &url, contact).await.ok()?;
        let source = format!("8-K earnings release, {}", r.date);
        let text = tokio::task::spawn_blocking(move || edgar::plain_text(&doc)).await.ok()?;
        Some((outlook(&text, &source, &url), highlights(&text, &source, &url)))
    };
    let (split, quotes) = tokio::join!(split, quotes);

    match split {
        Some((r, url, (end, months, groups))) => {
            b.form = r.form;
            b.filed = r.date.to_string();
            b.url = url;
            b.end = end;
            b.months = months;
            b.groups = groups;
            if b.groups.is_empty() {
                b.notes.push("The latest report doesn't split revenue by product or region.".into());
            }
        }
        None => b.notes.push("Couldn't read the latest 10-Q or 10-K.".into()),
    }
    match quotes {
        Some((o, h)) => {
            b.outlook = o;
            b.highlights = h;
        }
        None => b.notes.push("No earnings release found in recent filings.".into()),
    }
    Ok(b)
}

// ---------------------------------------------------------------------------
// Inline XBRL: revenue by product, segment and region

/// The value of attribute `name` in a tag's text.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut from = 0;
    while let Some(i) = tag[from..].find(name) {
        let at = from + i;
        let before_ok = at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace();
        let rest = &tag[at + name.len()..];
        if before_ok && let Some(rest) = rest.strip_prefix('=') {
            let q = rest.chars().next()?;
            if q == '"' || q == '\'' {
                let body = &rest[1..];
                return body.find(q).map(|e| &body[..e]);
            }
        }
        from = at + name.len();
    }
    None
}

/// Text between `open` and `close`, case-insensitive on the tag names'
/// prefixes: finds `<xbrli:context` and `<context` alike.
fn tags<'a>(doc: &'a str, local: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = doc[from..].find('<') {
        let at = from + i;
        let rest = &doc[at + 1..];
        let name_end = rest.find(|c: char| c.is_whitespace() || c == '>' || c == '/').unwrap_or(rest.len());
        let name = &rest[..name_end];
        let bare = name.rsplit(':').next().unwrap_or(name);
        if bare == local && !name.starts_with('/') {
            let close = format!("</{name}>");
            match rest.find(&close) {
                Some(e) => {
                    out.push(&rest[..e]);
                    from = at + 1 + e + close.len();
                    continue;
                }
                None => {
                    // Self-closing or unclosed: take up to '>'.
                    let e = rest.find('>').unwrap_or(rest.len());
                    out.push(&rest[..e]);
                    from = at + 1 + e;
                    continue;
                }
            }
        }
        from = at + 1;
    }
    out
}

/// The text inside the first `<…local>` element of `s`.
fn inner<'a>(s: &'a str, local: &str) -> Option<&'a str> {
    tags(s, local).into_iter().next().map(|t| t.split_once('>').map_or(t, |(_, b)| b))
}

#[derive(Debug, Clone)]
struct Context {
    start: Option<NaiveDate>,
    end: NaiveDate,
    /// (axis, member), both without their prefix.
    dims: Vec<(String, String)>,
}

fn local(qname: &str) -> &str {
    qname.rsplit(':').next().unwrap_or(qname)
}

fn parse_contexts(doc: &str) -> HashMap<String, Context> {
    let mut out = HashMap::new();
    for c in tags(doc, "context") {
        let head = c.split('>').next().unwrap_or("");
        let Some(id) = attr(head, "id") else { continue };
        let end = inner(c, "endDate").or_else(|| inner(c, "instant")).and_then(|d| date(d.trim()));
        let Some(end) = end else { continue };
        let start = inner(c, "startDate").and_then(|d| date(d.trim()));
        let dims = tags(c, "explicitMember")
            .into_iter()
            .filter_map(|m| {
                let (head, body) = m.split_once('>')?;
                Some((local(attr(head, "dimension")?).to_string(), body.trim().to_string()))
            })
            .collect();
        out.insert(id.to_string(), Context { start, end, dims });
    }
    out
}

/// A labelled member: the filing's own label, or the member's name made
/// readable ("WearablesHomeandAccessoriesMember" → "Wearables Homeand
/// Accessories" is avoided by the label file when there is one).
fn member_name(qname: &str, labels: &HashMap<String, String>) -> String {
    let id = qname.replace(':', "_");
    if let Some(l) = labels.get(&id) {
        return l.clone();
    }
    let bare = local(qname);
    if let Some(name) = country(qname) {
        return name.to_string();
    }
    humanize(bare)
}

fn country(qname: &str) -> Option<&'static str> {
    let (prefix, code) = qname.split_once(':')?;
    if prefix != "country" {
        return None;
    }
    Some(match code {
        "US" => "United States",
        "CN" => "China",
        "TW" => "Taiwan",
        "JP" => "Japan",
        "KR" => "South Korea",
        "SG" => "Singapore",
        "HK" => "Hong Kong",
        "IN" => "India",
        "DE" => "Germany",
        "GB" => "United Kingdom",
        "IE" => "Ireland",
        "NL" => "Netherlands",
        "FR" => "France",
        "CA" => "Canada",
        "MX" => "Mexico",
        "BR" => "Brazil",
        "IL" => "Israel",
        "CH" => "Switzerland",
        "AU" => "Australia",
        "MY" => "Malaysia",
        "VN" => "Vietnam",
        "TH" => "Thailand",
        "PH" => "Philippines",
        "IT" => "Italy",
        "ES" => "Spain",
        "SE" => "Sweden",
        _ => return None,
    })
}

/// "DataCenterMember" → "Data Center"; "IPhoneMember" → "iPhone";
/// "NonUsMember" → "Outside the US".
pub fn humanize(name: &str) -> String {
    let n = name.trim_end_matches("Member");
    let n = n.strip_suffix("Segment").filter(|s| !s.is_empty()).unwrap_or(n);
    match n {
        "NonUs" => return "Outside the US".into(),
        "US" | "UnitedStates" | "Us" => return "United States".into(),
        "Service" | "Services" => return "Services".into(),
        "Product" | "Products" => return "Products".into(),
        _ => {}
    }
    let chars: Vec<char> = n.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                out.push(' ');
            }
        }
        out.push(c);
    }
    // "I Phone" → "iPhone": Apple-style product names.
    let mut words: Vec<String> = out.split(' ').map(str::to_string).collect();
    let mut i = 0;
    while i < words.len() {
        if words[i] == "I" && words.get(i + 1).is_some_and(|w| w.chars().next().is_some_and(char::is_uppercase)) {
            let next = words.remove(i + 1);
            words[i] = format!("i{next}");
        }
        i += 1;
    }
    words
        .into_iter()
        .enumerate()
        .map(|(i, w)| if i > 0 && matches!(w.as_str(), "And" | "Of" | "The" | "For") { w.to_lowercase() } else { w })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Labels from a filing's label file, by element id ("aapl_IPhoneMember"
/// → "iPhone"). The standard label wins; " [Member]" is dropped.
pub fn parse_labels(xml: &str) -> HashMap<String, String> {
    let mut loc: HashMap<String, String> = HashMap::new(); // loc label → element id
    for t in tags(xml, "loc") {
        if let (Some(href), Some(label)) = (attr(t, "xlink:href"), attr(t, "xlink:label")) {
            let id = href.rsplit('#').next().unwrap_or(href);
            loc.insert(label.to_string(), id.to_string());
        }
    }
    let mut arc: HashMap<String, Vec<String>> = HashMap::new(); // label resource → loc labels
    for t in tags(xml, "labelArc") {
        if let (Some(from), Some(to)) = (attr(t, "xlink:from"), attr(t, "xlink:to")) {
            arc.entry(to.to_string()).or_default().push(from.to_string());
        }
    }
    let mut out: HashMap<String, (bool, String)> = HashMap::new();
    for t in tags(xml, "label") {
        let Some((head, body)) = t.split_once('>') else { continue };
        let (Some(name), role) = (attr(head, "xlink:label"), attr(head, "xlink:role").unwrap_or("")) else { continue };
        let standard = role.ends_with("/label");
        let text = edgar::plain_text(body).replace(" [Member]", "").replace(" [Domain]", "");
        for from in arc.get(name).into_iter().flatten() {
            if let Some(id) = loc.get(from) {
                let slot = out.entry(id.clone()).or_insert((standard, text.clone()));
                if standard && !slot.0 {
                    *slot = (true, text.clone());
                }
            }
        }
    }
    out.into_iter().map(|(k, (_, v))| (k, v)).collect()
}

/// A number in an `ix:nonFraction` tag, scaled and signed.
fn fact_value(tag: &str) -> Option<f64> {
    let (head, body) = tag.split_once('>')?;
    let text = edgar::plain_text(body);
    let format = attr(head, "format").unwrap_or("");
    let mut v = if format.contains("zero") || text.trim().is_empty() || text.trim() == "—" || text.trim() == "-" {
        0.0
    } else {
        text.trim().replace([',', ' '], "").parse::<f64>().ok()?
    };
    let scale: i32 = attr(head, "scale").and_then(|s| s.parse().ok()).unwrap_or(0);
    v *= 10f64.powi(scale);
    if attr(head, "sign") == Some("-") {
        v = -v;
    }
    Some(v)
}

/// The axes revenue is split along, and what to call each split.
const AXES: [(&str, &str); 3] = [
    ("ProductOrServiceAxis", "By product"),
    ("StatementBusinessSegmentsAxis", "By segment"),
    ("StatementGeographicalAxis", "By region"),
];

/// A period as (start, end); instants have no start.
type Window = (Option<NaiveDate>, NaiveDate);

/// Revenue by product, segment and region for the latest period in a
/// report: (period end, months, groups).
pub fn revenue_split(doc: &str, labels: &HashMap<String, String>) -> (Option<NaiveDate>, u32, Vec<Group>) {
    let contexts = parse_contexts(doc);
    // (axis, member) → (start, end) → value; and the undivided total.
    let mut cells: HashMap<(&'static str, String), BTreeMap<Window, f64>> = HashMap::new();
    let mut totals: BTreeMap<(Option<NaiveDate>, NaiveDate), f64> = BTreeMap::new();
    let mut rank: HashMap<(Option<NaiveDate>, NaiveDate, String), usize> = HashMap::new();
    for t in tags(doc, "nonFraction") {
        let head = t.split('>').next().unwrap_or("");
        let Some(name) = attr(head, "name") else { continue };
        let Some(pref) = REVENUE.iter().position(|r| *r == local(name)) else { continue };
        let Some(ctx) = attr(head, "contextRef").and_then(|c| contexts.get(c)) else { continue };
        let Some(v) = fact_value(t) else { continue };
        let period = (ctx.start, ctx.end);
        // Segment figures are often tagged "operating segments" as well;
        // that second member adds nothing. Any other second member
        // (eliminations, a product within a region) is a finer cut: skip.
        let dims: Vec<&(String, String)> = ctx
            .dims
            .iter()
            .filter(|(a, m)| !(a == "ConsolidationItemsAxis" && local(m) == "OperatingSegmentsMember"))
            .collect();
        let key_for = |member: &str| (period.0, period.1, member.to_string());
        match dims.as_slice() {
            [] => {
                let k = key_for("");
                if rank.get(&k).is_none_or(|r| pref < *r) {
                    rank.insert(k, pref);
                    totals.insert(period, v);
                }
            }
            [(axis, member)] => {
                let Some((axis, _)) = AXES.iter().find(|(a, _)| a == axis) else { continue };
                let k = key_for(&format!("{axis}/{member}"));
                if rank.get(&k).is_none_or(|r| pref < *r) {
                    rank.insert(k, pref);
                    cells.entry((axis, member.clone())).or_default().insert(period, v);
                }
            }
            _ => {}
        }
    }
    // The latest period with any split, and the shortest one ending then
    // (a quarter in a 10-Q, the year in a 10-K).
    let Some(end) = cells.values().flat_map(|m| m.keys().map(|k| k.1)).max() else { return (None, 0, Vec::new()) };
    let length = |p: &(Option<NaiveDate>, NaiveDate)| p.0.map_or(9999, |s| (p.1 - s).num_days());
    let period =
        cells.values().flat_map(|m| m.keys().copied()).filter(|p| p.1 == end && p.0.is_some()).min_by_key(length);
    let Some(period) = period else { return (None, 0, Vec::new()) };
    let span = length(&period);
    let months = ((span as f64) / 30.4).round() as u32;
    let a_year_before = |p: &(Option<NaiveDate>, NaiveDate)| {
        ((period.1 - p.1).num_days() - 365).abs() <= 10 && (length(p) - span).abs() <= 10
    };
    let total = totals.get(&period).copied();

    let mut groups = Vec::new();
    for (axis, title) in AXES {
        let mut slices: Vec<Slice> = cells
            .iter()
            .filter(|((a, _), _)| *a == axis)
            .filter_map(|((_, member), values)| {
                let value = *values.get(&period)?;
                let prior = values.iter().find(|(p, _)| a_year_before(p)).map(|(_, v)| *v);
                Some(Slice { name: member_name(member, labels), value, prior })
            })
            .filter(|s| s.value > 0.0)
            .collect();
        slices.sort_by(|a, b| b.value.total_cmp(&a.value));
        slices.dedup_by(|a, b| a.name == b.name);
        let slices = reconcile(slices, total);
        if slices.len() >= 2 {
            groups.push(Group { title, slices: top(slices, 8), total });
        }
    }
    (Some(end), months, groups)
}

/// Some reports list a subtotal next to its parts ("Products" next to
/// iPhone, Mac and iPad), which would count twice. While the parts add up
/// to more than the total, drop the one whose removal lands closest.
fn reconcile(mut slices: Vec<Slice>, total: Option<f64>) -> Vec<Slice> {
    let Some(total) = total.filter(|t| *t > 0.0) else { return slices };
    for _ in 0..4 {
        let sum: f64 = slices.iter().map(|s| s.value).sum();
        if sum <= total * 1.02 || slices.len() <= 2 {
            break;
        }
        let best = (0..slices.len()).filter(|&i| sum - slices[i].value >= total * 0.5).min_by(|&a, &b| {
            let off = |i: usize| (sum - slices[i].value - total).abs();
            off(a).total_cmp(&off(b))
        });
        match best {
            Some(i) => {
                slices.remove(i);
            }
            None => break,
        }
    }
    slices
}

/// The `n - 1` biggest slices, and the rest added up as "Other".
fn top(mut slices: Vec<Slice>, n: usize) -> Vec<Slice> {
    if slices.len() <= n {
        return slices;
    }
    let rest = slices.split_off(n - 1);
    let value = rest.iter().map(|s| s.value).sum();
    let prior = rest.iter().map(|s| s.prior).sum::<Option<f64>>();
    slices.push(Slice { name: "Other".into(), value, prior });
    slices
}

// ---------------------------------------------------------------------------
// The earnings press release

#[derive(Deserialize)]
struct Index {
    directory: Dir,
}
#[derive(Deserialize)]
struct Dir {
    #[serde(default)]
    item: Vec<IndexItem>,
}
#[derive(Deserialize)]
struct IndexItem {
    name: String,
    #[serde(default)]
    size: serde_json::Value,
}

/// The press release in an 8-K's folder: the exhibit 99 document, or else
/// the biggest web page that isn't the 8-K cover itself.
pub fn press_release_file(index_json: &str, cover: &str) -> Option<String> {
    let idx: Index = serde_json::from_str(index_json).ok()?;
    let pages: Vec<&IndexItem> = idx
        .directory
        .item
        .iter()
        .filter(|i| {
            let n = i.name.to_ascii_lowercase();
            (n.ends_with(".htm") || n.ends_with(".html")) && i.name != cover && !n.contains("index")
        })
        .collect();
    let exhibit = pages.iter().find(|i| {
        let n = i.name.to_ascii_lowercase().replace(['-', '_', '.'], "");
        n.contains("ex99") || n.contains("exhibit99") || n.contains("ex991")
    });
    let size = |i: &IndexItem| match &i.size {
        serde_json::Value::Number(n) => n.as_u64().unwrap_or(0),
        serde_json::Value::String(s) => s.parse().unwrap_or(0),
        _ => 0,
    };
    exhibit.or_else(|| pages.iter().max_by_key(|i| size(i))).map(|i| i.name.clone())
}

const BOILERPLATE: [&str; 11] = [
    "forward-looking",
    "safe harbor",
    "risks and uncertainties",
    "actual results",
    "conference call",
    "webcast",
    "reconciliation",
    "investor relations",
    "press release",
    "undertakes no",
    "www.",
];

fn boilerplate(lower: &str) -> bool {
    BOILERPLATE.iter().any(|b| lower.contains(b))
}

/// Sentences that give the company's own outlook with a figure:
/// "Revenue is expected to be $65.0 billion, plus or minus 2%."
pub fn outlook(text: &str, source: &str, url: &str) -> Vec<Quote> {
    const AHEAD: [&str; 8] =
        ["expected to be", "expects", "expect ", "outlook", "guidance", "anticipate", "forecast", "projected"];
    const WHAT: [&str; 9] = [
        "revenue",
        "sales",
        "margin",
        "earnings per share",
        "eps",
        "operating income",
        "operating expenses",
        "capital expenditure",
        "tax rate",
    ];
    let mut out = Vec::new();
    for s in edgar::sentences(text) {
        let lower = s.to_lowercase();
        let figure = s.contains('$') || s.contains('%');
        if s.len() < 30 || s.len() > 420 || !figure || boilerplate(&lower) {
            continue;
        }
        if AHEAD.iter().any(|w| lower.contains(w)) && WHAT.iter().any(|w| lower.contains(w)) {
            push_quote(&mut out, s, source, url);
            if out.len() == 5 {
                break;
            }
        }
    }
    out
}

/// Sentences announcing products, launches and deals.
pub fn highlights(text: &str, source: &str, url: &str) -> Vec<Quote> {
    const NEWS: [&str; 14] = [
        "launch",
        "unveil",
        "introduc",
        "announced",
        "began shipping",
        "started shipping",
        "debut",
        "rolled out",
        "roll out",
        "now available",
        "general availability",
        "partnership",
        "plans to",
        "will begin",
    ];
    const SKIP: [&str; 5] = ["dividend", "repurchase", "buyback", "quarterly cash", "record date"];
    let mut out = Vec::new();
    for s in edgar::sentences(text) {
        let lower = s.to_lowercase();
        if s.len() < 40 || s.len() > 320 || boilerplate(&lower) || SKIP.iter().any(|w| lower.contains(w)) {
            continue;
        }
        if NEWS.iter().any(|w| lower.contains(w)) {
            push_quote(&mut out, s, source, url);
            if out.len() == 8 {
                break;
            }
        }
    }
    out
}

fn push_quote(out: &mut Vec<Quote>, s: &str, source: &str, url: &str) {
    // Press releases put bullets in a row; start at the bullet.
    let text = s.trim_start_matches(['•', '●', '·', '-', '*', ' ']).trim().to_string();
    if !out.iter().any(|q: &Quote| q.text == text) {
        out.push(Quote { text, source: source.to_string(), url: url.to_string() });
    }
}

/// Headlines that are about products and plans rather than the share
/// price: launches, unveilings, roadmaps, deals.
pub fn is_plan_headline(title: &str) -> bool {
    const PLAN: [&str; 22] = [
        "launch",
        "unveil",
        "announc",
        "introduc",
        "debut",
        "release",
        "roll out",
        "rolls out",
        "rollout",
        "plans",
        "roadmap",
        "coming",
        "next-gen",
        "next generation",
        "new ",
        "pre-order",
        "preorder",
        "to ship",
        "begins shipping",
        "partner",
        "expands",
        "deal",
    ];
    const MARKET: [&str; 16] = [
        "stock",
        "shares",
        "price target",
        "analyst",
        "upgrade",
        "downgrade",
        "rating",
        "buy rating",
        "sell rating",
        "dividend",
        "s&p",
        "nasdaq",
        "dow",
        "investors",
        "buyback",
        "short interest",
    ];
    let lower = title.to_lowercase();
    PLAN.iter().any(|w| lower.contains(w)) && !MARKET.iter().any(|w| lower.contains(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        date(s).unwrap()
    }

    /// A small company facts file in the SEC's format: three reported
    /// quarters, a full year (so Q4 is worked out), and year-to-date cash.
    pub const FACTS: &str = r#"{"cik":1,"entityName":"Example Corp","facts":{
      "dei":{"EntityCommonStockSharesOutstanding":{"units":{"shares":[
        {"end":"2025-01-20","val":1000,"filed":"2025-02-01"},
        {"end":"2025-10-15","val":900,"filed":"2025-10-30"},
        {"end":"2025-10-15","val":100,"filed":"2025-10-30"}]}}},
      "us-gaap":{
        "Revenues":{"units":{"USD":[
          {"start":"2024-01-01","end":"2024-03-31","val":100,"filed":"2024-05-01","form":"10-Q"},
          {"start":"2024-04-01","end":"2024-06-30","val":110,"filed":"2024-08-01","form":"10-Q"},
          {"start":"2024-07-01","end":"2024-09-30","val":120,"filed":"2024-11-01","form":"10-Q"},
          {"start":"2024-01-01","end":"2024-12-31","val":470,"filed":"2025-02-01","form":"10-K"},
          {"start":"2025-01-01","end":"2025-03-31","val":130,"filed":"2025-05-01","form":"10-Q"},
          {"start":"2025-01-01","end":"2025-03-31","val":131,"filed":"2025-06-01","form":"10-Q/A"}]}},
        "CostOfRevenue":{"units":{"USD":[
          {"start":"2024-01-01","end":"2024-03-31","val":60,"filed":"2024-05-01"},
          {"start":"2025-01-01","end":"2025-03-31","val":65,"filed":"2025-05-01"}]}},
        "NetIncomeLoss":{"units":{"USD":[
          {"start":"2024-01-01","end":"2024-03-31","val":-5,"filed":"2024-05-01"},
          {"start":"2025-01-01","end":"2025-03-31","val":20,"filed":"2025-05-01"}]}},
        "EarningsPerShareDiluted":{"units":{"USD/shares":[
          {"start":"2025-01-01","end":"2025-03-31","val":0.2,"filed":"2025-05-01"}]}},
        "NetCashProvidedByUsedInOperatingActivities":{"units":{"USD":[
          {"start":"2024-01-01","end":"2024-03-31","val":10,"filed":"2024-05-01"},
          {"start":"2024-01-01","end":"2024-06-30","val":25,"filed":"2024-08-01"}]}}
      }}}"#;

    #[test]
    fn reads_quarters_and_works_out_the_fourth() {
        let f = parse_facts(FACTS).unwrap();
        assert_eq!(f.name, "Example Corp");
        assert_eq!(f.currency, "USD");
        assert_eq!(f.fy_end_month, 12);
        let ends: Vec<String> = f.quarters.iter().map(|q| q.end.to_string()).collect();
        assert_eq!(ends, ["2024-03-31", "2024-06-30", "2024-09-30", "2024-12-31", "2025-03-31"]);
        let q4 = &f.quarters[3];
        assert_eq!((q4.revenue, q4.derived), (Some(140.0), true), "full year 470 minus nine months 330");
        assert_eq!(f.quarters[4].revenue, Some(131.0), "the amended filing wins");
        assert_eq!(f.quarters[0].gross, Some(40.0), "gross profit from revenue minus cost");
        assert_eq!(f.quarters[4].eps, Some(0.2));
        assert_eq!(f.quarters[1].cash_ops, Some(15.0), "six months minus three");
        assert_eq!(f.years.len(), 1);
        assert_eq!(f.shares, Some((1000.0, d("2025-10-15"))), "two share classes added");
        assert_eq!(f.yoy(4, |p| p.revenue).map(|g| g.round()), Some(31.0));
        assert_eq!(f.yoy(4, |p| p.net), None, "no growth from a loss");
        assert_eq!(f.ttm(|p| p.revenue), Some(110.0 + 120.0 + 140.0 + 131.0));
    }

    #[test]
    fn names_fiscal_quarters() {
        // Apple: the year ends in late September.
        assert_eq!(fiscal_label(d("2025-12-27"), 9), "Q1 FY26");
        assert_eq!(fiscal_label(d("2025-09-27"), 9), "Q4 FY25");
        assert_eq!(fiscal_label(d("2025-06-28"), 9), "Q3 FY25");
        // NVIDIA: the year ends in late January; 53-week years end in February.
        assert_eq!(fiscal_label(d("2025-10-26"), 1), "Q3 FY26");
        assert_eq!(fiscal_label(d("2026-01-25"), 1), "Q4 FY26");
        assert_eq!(fiscal_month(d("2025-02-01")), 1);
        // Calendar years.
        assert_eq!(fiscal_label(d("2025-09-30"), 12), "Q3 2025");
        assert_eq!(fiscal_label(d("2025-12-31"), 12), "Q4 2025");
    }

    #[test]
    fn growth_needs_matching_signs() {
        assert_eq!(growth(120.0, 100.0), Some(20.0));
        assert_eq!(growth(-50.0, -100.0), Some(50.0), "a smaller loss is +50%");
        assert_eq!(growth(10.0, -5.0), None);
        assert_eq!(growth(10.0, 0.0), None);
    }

    pub const IXBRL: &str = r#"<html><body><ix:header><ix:resources>
      <xbrli:context id="c1"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c2"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="srt:ProductOrServiceAxis">aapl:IPhoneMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c3"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="srt:ProductOrServiceAxis">us-gaap:ServiceMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c4"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="srt:ProductOrServiceAxis">us-gaap:ProductMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c5"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="srt:ProductOrServiceAxis">aapl:IPhoneMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2024-06-30</xbrli:startDate><xbrli:endDate>2024-09-28</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c8"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="srt:ProductOrServiceAxis">aapl:MacMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c6"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="us-gaap:StatementBusinessSegmentsAxis">aapl:GreaterChinaSegmentMember</xbrldi:explicitMember>
        <xbrldi:explicitMember dimension="srt:ConsolidationItemsAxis">us-gaap:OperatingSegmentsMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      <xbrli:context id="c7"><xbrli:entity><xbrli:identifier scheme="x">1</xbrli:identifier><xbrli:segment>
        <xbrldi:explicitMember dimension="us-gaap:StatementBusinessSegmentsAxis">aapl:AmericasSegmentMember</xbrldi:explicitMember></xbrli:segment></xbrli:entity>
        <xbrli:period><xbrli:startDate>2025-06-29</xbrli:startDate><xbrli:endDate>2025-09-27</xbrli:endDate></xbrli:period></xbrli:context>
      </ix:resources></ix:header>
      <p>Total <ix:nonFraction unitRef="usd" contextRef="c1" decimals="-6" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6" format="ixt:num-dot-decimal">102,466</ix:nonFraction></p>
      <p>iPhone <ix:nonFraction contextRef="c2" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">49,025</ix:nonFraction>
         a year before <ix:nonFraction contextRef="c5" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">46,222</ix:nonFraction></p>
      <p>Services <ix:nonFraction contextRef="c3" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">28,750</ix:nonFraction></p>
      <p>Mac <ix:nonFraction contextRef="c8" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">24,691</ix:nonFraction></p>
      <p>Products <ix:nonFraction contextRef="c4" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">73,716</ix:nonFraction></p>
      <p>Mac <ix:nonFraction contextRef="c2" name="us-gaap:CostOfRevenue" scale="6">1</ix:nonFraction></p>
      <p>China <ix:nonFraction contextRef="c6" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">14,493</ix:nonFraction>
         Americas <ix:nonFraction contextRef="c7" name="us-gaap:RevenueFromContractWithCustomerExcludingAssessedTax" scale="6">44,188</ix:nonFraction></p>
      </body></html>"#;

    #[test]
    fn splits_revenue_from_inline_xbrl() {
        let mut labels = HashMap::new();
        labels.insert("aapl_GreaterChinaSegmentMember".to_string(), "Greater China".to_string());
        let (end, months, groups) = revenue_split(IXBRL, &labels);
        assert_eq!(end, Some(d("2025-09-27")));
        assert_eq!(months, 3);
        assert_eq!(groups.len(), 2, "{groups:#?}");
        let product = &groups[0];
        assert_eq!(product.title, "By product");
        assert_eq!(product.total, Some(102_466e6));
        let names: Vec<&str> = product.slices.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["iPhone", "Services", "Mac"], "the Products subtotal is dropped");
        assert_eq!(product.slices[0].prior, Some(46_222e6));
        let region = &groups[1];
        let names: Vec<&str> = region.slices.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["Americas", "Greater China"]);
    }

    #[test]
    fn makes_member_names_readable() {
        assert_eq!(humanize("DataCenterMember"), "Data Center");
        assert_eq!(humanize("IPhoneMember"), "iPhone");
        assert_eq!(humanize("AmericasSegmentMember"), "Americas");
        assert_eq!(humanize("RestOfAsiaPacificSegmentMember"), "Rest of Asia Pacific");
        assert_eq!(humanize("NonUsMember"), "Outside the US");
        assert_eq!(humanize("AWSMember"), "AWS");
        assert_eq!(member_name("country:TW", &HashMap::new()), "Taiwan");
    }

    #[test]
    fn reads_a_label_file() {
        let xml = r#"<link:labelLink>
          <link:loc xlink:type="locator" xlink:href="aapl-20250927.xsd#aapl_WearablesHomeandAccessoriesMember" xlink:label="loc_1"/>
          <link:label xlink:type="resource" xlink:label="lab_1" xlink:role="http://www.xbrl.org/2003/role/terseLabel">Wearables</link:label>
          <link:label xlink:type="resource" xlink:label="lab_1" xlink:role="http://www.xbrl.org/2003/role/label">Wearables, Home and Accessories [Member]</link:label>
          <link:labelArc xlink:type="arc" xlink:from="loc_1" xlink:to="lab_1"/>
        </link:labelLink>"#;
        let l = parse_labels(xml);
        assert_eq!(l["aapl_WearablesHomeandAccessoriesMember"], "Wearables, Home and Accessories");
    }

    #[test]
    fn quotes_outlook_and_launches() {
        let text = "NVIDIA announced results today. Outlook NVIDIA's outlook for the fourth quarter of fiscal 2026 is as follows: Revenue is expected to be $65.0 billion, plus or minus 2%. \
            GAAP and non-GAAP gross margins are expected to be 74.8% and 75.0%, respectively, plus or minus 50 basis points. \
            Announced the Rubin platform, which will begin shipping in the second half of next year. \
            This press release contains forward-looking statements that are expected to be accurate about revenue of $5. \
            NVIDIA will pay its next quarterly cash dividend of $0.01 per share and announced a dividend.";
        let o = outlook(text, "8-K, 2025-11-19", "u");
        assert_eq!(o.len(), 2, "{o:#?}");
        assert!(
            o[0].text.starts_with("NVIDIA's outlook") || o[0].text.contains("Revenue is expected to be $65.0 billion")
        );
        let h = highlights(text, "8-K, 2025-11-19", "u");
        assert_eq!(h.len(), 1, "{h:#?}");
        assert!(h[0].text.starts_with("Announced the Rubin platform"));
    }

    #[test]
    fn finds_the_press_release_exhibit() {
        let idx = r#"{"directory":{"item":[{"name":"nvda-20251119.htm","size":"30000"},{"name":"q3fy26pr.htm","size":"400000"},
            {"name":"0001045810-25-000228-index.html","size":""},{"name":"ex991.htm","size":"1000"}]}}"#;
        assert_eq!(press_release_file(idx, "nvda-20251119.htm").as_deref(), Some("ex991.htm"));
        let idx = r#"{"directory":{"item":[{"name":"nvda-20251119.htm","size":"30000"},{"name":"q3fy26pr.htm","size":400000}]}}"#;
        assert_eq!(press_release_file(idx, "nvda-20251119.htm").as_deref(), Some("q3fy26pr.htm"));
    }

    #[test]
    fn lists_events_and_expects_the_next_report() {
        let list = r#"{"filings":{"recent":{
            "form":["8-K","4","10-Q","8-K","8-K","DEF 14A"],
            "accessionNumber":["a-1","a-2","a-3","a-4","a-5","a-6"],
            "primaryDocument":["x.htm","f4.xml","q.htm","y.htm","z.htm","p.htm"],
            "filingDate":["2025-11-19","2025-11-10","2025-11-19","2025-06-01","2024-11-20","2025-05-01"],
            "items":["2.02,9.01","","","5.02,9.01","2.02,9.01",""]}}}"#;
        let f = parse_filings(list).unwrap();
        let e = events(&f, 1045810);
        let what: Vec<&str> = e.iter().map(|e| e.what.as_str()).collect();
        assert_eq!(
            what,
            [
                "Reported results",
                "Quarterly report",
                "Leadership or board change",
                "Reported results",
                "Proxy statement: the annual meeting is coming up"
            ]
        );
        assert_eq!(e[0].url, "https://www.sec.gov/Archives/edgar/data/1045810/a1/x.htm");
        assert_eq!(expected_report(&f, d("2025-11-01")), Some(d("2025-11-19")));
        assert_eq!(expected_report(&f, d("2025-12-01")), Some(d("2026-11-18")));
    }

    #[test]
    fn reads_finnhub_estimates() {
        let cal = r#"{"earningsCalendar":[{"date":"2026-02-25","hour":"amc","epsEstimate":1.52,"revenueEstimate":65200000000,"symbol":"NVDA"}]}"#;
        let e = parse_estimate(cal, d("2025-12-03")).unwrap();
        assert_eq!((e.eps, e.revenue), (Some(1.52), Some(65.2e9)));
        let s = parse_surprises(
            r#"[{"actual":1.3,"estimate":1.25,"period":"2025-10-31","symbol":"NVDA"},{"actual":1.05,"estimate":1.01,"period":"2025-07-31"}]"#,
        );
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].period, d("2025-07-31"));
    }

    #[test]
    fn reads_balance_sheet_buybacks_and_shares() {
        let facts = r#"{"entityName":"X","facts":{"us-gaap":{
          "Revenues":{"units":{"USD":[{"start":"2025-01-01","end":"2025-03-31","val":100,"filed":"2025-05-01"},
                                      {"start":"2025-04-01","end":"2025-06-30","val":110,"filed":"2025-08-01"}]}},
          "CashAndCashEquivalentsAtCarryingValue":{"units":{"USD":[{"end":"2025-03-31","val":50,"filed":"2025-05-01"}]}},
          "ShortTermInvestments":{"units":{"USD":[{"end":"2025-03-31","val":25,"filed":"2025-05-01"}]}},
          "LongTermDebtNoncurrent":{"units":{"USD":[{"end":"2025-03-31","val":40,"filed":"2025-05-01"}]}},
          "LongTermDebtCurrent":{"units":{"USD":[{"end":"2025-03-31","val":5,"filed":"2025-05-01"}]}},
          "PaymentsForRepurchaseOfCommonStock":{"units":{"USD":[
              {"start":"2025-01-01","end":"2025-03-31","val":10,"filed":"2025-05-01"},
              {"start":"2025-01-01","end":"2025-06-30","val":30,"filed":"2025-08-01"}]}},
          "WeightedAverageNumberOfDilutedSharesOutstanding":{"units":{"shares":[
              {"start":"2025-01-01","end":"2025-03-31","val":1000,"filed":"2025-05-01"},
              {"start":"2025-01-01","end":"2025-06-30","val":990,"filed":"2025-08-01"}]}}
        }}}"#;
        let f = parse_facts(facts).unwrap();
        let q = &f.quarters[0];
        assert_eq!((q.cash, q.debt, q.buybacks, q.shares), (Some(75.0), Some(45.0), Some(10.0), Some(1000.0)));
        assert_eq!(f.quarters[1].buybacks, Some(20.0), "six months minus three");
        assert_eq!(f.quarters[1].shares, None, "share counts aren't added or subtracted");
    }

    #[test]
    fn reads_ratings_and_insider_trades() {
        let r = parse_ratings(
            r#"[{"buy":24,"hold":7,"period":"2026-11-01","sell":1,"strongBuy":13,"strongSell":0,"symbol":"X"},
                {"buy":22,"hold":8,"period":"2026-10-01","sell":1,"strongBuy":12,"strongSell":0,"symbol":"X"}]"#,
        );
        assert_eq!(r.len(), 2);
        assert_eq!(r[1].month, d("2026-11-01"));
        assert_eq!(r[1].total(), 45);
        assert!((r[1].buy_share() - 37.0 / 45.0).abs() < 1e-9);
        let i = parse_insiders(
            r#"{"data":[{"name":"Doe Jane","share":1000,"change":-500,"transactionDate":"2026-11-02","transactionCode":"S","transactionPrice":100},
                        {"name":"Roe Ann","share":10,"change":200,"transactionDate":"2026-11-20","transactionCode":"P","transactionPrice":90},
                        {"name":"Grant","share":10,"change":900,"transactionDate":"2026-11-21","transactionCode":"A","transactionPrice":0}]}"#,
        );
        assert_eq!(i.len(), 2, "the award is left out");
        assert_eq!(i[0].name, "Roe Ann");
        assert_eq!(i[1].value(), Some(-50_000.0));
    }

    #[test]
    fn spots_product_headlines() {
        assert!(is_plan_headline("Apple unveils new MacBook Pro with M5 chip"));
        assert!(is_plan_headline("NVIDIA to launch Rubin GPUs next year"));
        assert!(!is_plan_headline("Apple stock rises after analyst upgrade"));
        assert!(!is_plan_headline("Why Nvidia shares fell today"));
    }
}
