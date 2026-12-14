//! Congress trades: the stocks members of the US House and Senate buy and
//! sell, as they report them under the STOCK Act.
//!
//! Members must file a periodic transaction report within 45 days of a
//! trade, and they give the size of a trade only as one of a few fixed
//! dollar brackets ($1,001-$15,000 and so on). So every amount here is a
//! range; sums and rankings use the middle of it and are estimates.
//!
//! Two free sources, neither needs a key. They are tried in this order and
//! the first that answers is used:
//!
//! - **Capitol Trades** (bff.capitoltrades.com): the newest filings from both
//!   chambers, a few hours after they appear.
//! - **Congress Trading Monitor** (github.com/kadoa-org/congress-trading-monitor,
//!   MIT): a daily copy of the official House Clerk and Senate eFD filings.
//!
//! The idea and the field list come from a friend's `congress-updater`. Its
//! other sources (House Clerk and Senate eFD pages, Stockcircle, Quiver's
//! paid API) are not read here.

mod people;
mod sample;

pub use people::{Archive, Holding, Member, TRUMP, fetch_archive, find_member, holdings};
pub use sample::sample;

use serde::Serialize;
use serde_json::Value;

use crate::data::keycheck::network;

pub const CREDITS: &str =
    "Capitol Trades · Congress Trading Monitor (MIT) · filings under the STOCK Act, amounts are disclosed ranges";

const CAPITOL: &str = "https://bff.capitoltrades.com/trades";
const MONITOR: &str =
    "https://raw.githubusercontent.com/kadoa-org/congress-trading-monitor/main/public/data/trades.json";
/// Filings kept, newest first: enough to rank, small enough to ship to the UI.
const KEEP: usize = 400;
/// A filing later than this many days after the trade breaks the 45-day rule.
pub const LIMIT_DAYS: i64 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Buy,
    Sell,
    Exchange,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Buy => "buy",
            Kind::Sell => "sell",
            Kind::Exchange => "swap",
        }
    }

    pub(super) fn parse(raw: &str) -> Option<Kind> {
        let t = raw.trim().to_lowercase();
        let base = t.split('(').next().unwrap_or("").trim();
        if base == "p" || base.starts_with("purchase") || base.starts_with("buy") {
            Some(Kind::Buy)
        } else if base == "s" || base.starts_with("sale") || base.starts_with("sell") {
            Some(Kind::Sell)
        } else if base == "e" || base.starts_with("exchange") {
            Some(Kind::Exchange)
        } else {
            None
        }
    }
}

/// One reported trade.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Trade {
    /// The source's own id, so a trade is never listed twice.
    pub id: String,
    pub name: String,
    /// "D", "R" or "I".
    pub party: String,
    /// "House" or "Senate".
    pub chamber: String,
    /// Two letters, when known.
    pub state: String,
    pub ticker: Option<String>,
    /// The company or fund as the filing names it.
    pub asset: String,
    pub kind: Kind,
    /// "self", "spouse", "joint" or "child".
    pub owner: String,
    /// The disclosed bracket, in dollars. `high` is None for "over $25 million".
    pub low: i64,
    pub high: Option<i64>,
    /// yyyy-mm-dd.
    pub traded: String,
    pub filed: String,
    /// Days from the trade to the filing.
    pub gap: Option<i64>,
    /// The official filing (House Clerk or Senate eFD).
    pub url: Option<String>,
}

impl Trade {
    /// The middle of the bracket, as the best guess at the size.
    pub fn mid(&self) -> f64 {
        match self.high {
            Some(h) => (self.low + h) as f64 / 2.0,
            None => self.low as f64,
        }
    }

    pub fn late(&self) -> bool {
        self.gap.is_some_and(|g| g > LIMIT_DAYS)
    }

    /// "$15k-50k", "$1m-5m", "over $25m".
    pub fn range(&self) -> String {
        match self.high {
            Some(h) => format!("{}-{}", money(self.low as f64), money(h as f64).trim_start_matches('$')),
            None => format!("over {}", money(self.low as f64)),
        }
    }
}

/// A dollar figure in a few characters: "$15k", "$2.5m".
pub fn money(v: f64) -> String {
    let a = v.abs();
    // Just under a unit rounds up to it: $999,900 is $1.0m, never $1000k.
    let (n, unit) = if a >= 999.5e6 {
        (a / 1e9, "b")
    } else if a >= 999.5e3 {
        (a / 1e6, "m")
    } else if a >= 999.5 {
        (a / 1e3, "k")
    } else {
        (a, "")
    };
    let whole = unit.is_empty() || n >= 99.95 || (n >= 1.0 && (n - n.round()).abs() < 0.05);
    let s = if whole { format!("{n:.0}") } else { format!("{n:.1}") };
    format!("${s}{unit}")
}

/// What the screen shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Page {
    /// The newest filings, one row each.
    #[default]
    Trades,
    /// Stocks ranked by how many members trade them.
    Tickers,
    /// Members ranked by how much they trade.
    People,
}

impl Page {
    pub const ALL: [Page; 3] = [Page::Trades, Page::Tickers, Page::People];

    pub fn word(self) -> &'static str {
        match self {
            Page::Trades => "trades",
            Page::Tickers => "tickers",
            Page::People => "people",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Page::Trades => "Latest trades",
            Page::Tickers => "Stocks",
            Page::People => "Members",
        }
    }

    pub fn step(self, by: isize) -> Page {
        let i = Page::ALL.iter().position(|p| *p == self).unwrap_or(0) as isize;
        Page::ALL[(i + by).rem_euclid(Page::ALL.len() as isize) as usize]
    }

    pub fn parse(s: &str) -> Option<Page> {
        match s.to_ascii_lowercase().as_str() {
            "trades" | "latest" | "new" | "filings" => Some(Page::Trades),
            "tickers" | "stocks" | "top" | "hot" => Some(Page::Tickers),
            "people" | "members" | "who" | "politicians" => Some(Page::People),
            _ => None,
        }
    }
}

/// A stock and what members did with it.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct TickerRow {
    pub ticker: String,
    pub asset: String,
    pub buys: usize,
    pub sells: usize,
    pub people: usize,
    /// Middle-of-bracket dollars bought minus sold.
    pub net: f64,
    pub volume: f64,
    /// Newest filing date.
    pub last: String,
}

/// A member and what they traded.
#[derive(Debug, Clone, PartialEq, Serialize, Default)]
pub struct PersonRow {
    pub name: String,
    pub party: String,
    pub chamber: String,
    pub state: String,
    pub buys: usize,
    pub sells: usize,
    pub volume: f64,
    pub late: usize,
    pub last: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    /// Newest filing first.
    pub trades: Vec<Trade>,
    /// Which source answered.
    pub source: String,
    /// Sources that failed, as sentences.
    pub problems: Vec<String>,
}

impl Report {
    /// The trades for one stock, or all of them for "".
    pub fn of<'a>(&'a self, ticker: &'a str) -> impl Iterator<Item = &'a Trade> {
        self.trades.iter().filter(move |t| ticker.is_empty() || t.ticker.as_deref() == Some(ticker))
    }

    /// Stocks by how many members traded them, then by dollars.
    pub fn tickers(&self) -> Vec<TickerRow> {
        let mut rows: Vec<(TickerRow, Vec<&str>)> = Vec::new();
        for t in &self.trades {
            let Some(sym) = &t.ticker else { continue };
            let i = match rows.iter().position(|(r, _)| &r.ticker == sym) {
                Some(i) => i,
                None => {
                    rows.push((
                        TickerRow { ticker: sym.clone(), asset: t.asset.clone(), ..Default::default() },
                        vec![],
                    ));
                    rows.len() - 1
                }
            };
            let (r, who) = &mut rows[i];
            match t.kind {
                Kind::Buy => {
                    r.buys += 1;
                    r.net += t.mid();
                }
                Kind::Sell => {
                    r.sells += 1;
                    r.net -= t.mid();
                }
                Kind::Exchange => {}
            }
            r.volume += t.mid();
            if !who.contains(&t.name.as_str()) {
                who.push(&t.name);
            }
            if t.filed > r.last {
                r.last = t.filed.clone();
            }
        }
        let mut out: Vec<TickerRow> = rows
            .into_iter()
            .map(|(mut r, who)| {
                r.people = who.len();
                r
            })
            .collect();
        out.sort_by(|a, b| {
            (b.buys + b.sells)
                .cmp(&(a.buys + a.sells))
                .then(b.volume.total_cmp(&a.volume))
                .then(a.ticker.cmp(&b.ticker))
        });
        out
    }

    /// Members by estimated dollars traded.
    pub fn people(&self) -> Vec<PersonRow> {
        let mut rows: Vec<PersonRow> = Vec::new();
        for t in &self.trades {
            let i = match rows.iter().position(|r| r.name == t.name) {
                Some(i) => i,
                None => {
                    rows.push(PersonRow {
                        name: t.name.clone(),
                        party: t.party.clone(),
                        chamber: t.chamber.clone(),
                        state: t.state.clone(),
                        ..Default::default()
                    });
                    rows.len() - 1
                }
            };
            let r = &mut rows[i];
            match t.kind {
                Kind::Buy => r.buys += 1,
                Kind::Sell => r.sells += 1,
                Kind::Exchange => {}
            }
            r.volume += t.mid();
            r.late += t.late() as usize;
            if t.filed > r.last {
                r.last = t.filed.clone();
            }
        }
        rows.sort_by(|a, b| b.volume.total_cmp(&a.volume).then(a.name.cmp(&b.name)));
        rows
    }

    /// Dollars bought and sold across everything, middle of each bracket.
    pub fn flow(&self) -> (f64, f64) {
        let sum = |k| self.trades.iter().filter(|t| t.kind == k).map(Trade::mid).sum();
        (sum(Kind::Buy), sum(Kind::Sell))
    }

    pub fn late(&self) -> usize {
        self.trades.iter().filter(|t| t.late()).count()
    }

    /// Newest and oldest filing dates.
    pub fn span(&self) -> Option<(&str, &str)> {
        Some((self.trades.last()?.filed.as_str(), self.trades.first()?.filed.as_str()))
    }
}

// ----------------------------------------------------------------- parsing

/// STOCK Act brackets. Capitol Trades gives the middle of the filed bracket;
/// the bracket itself is recovered from it.
fn bracket(mid: i64) -> (i64, Option<i64>) {
    match mid {
        v if v <= 15_000 => (1_001, Some(15_000)),
        v if v <= 50_000 => (15_001, Some(50_000)),
        v if v <= 100_000 => (50_001, Some(100_000)),
        v if v <= 250_000 => (100_001, Some(250_000)),
        v if v <= 500_000 => (250_001, Some(500_000)),
        v if v <= 1_000_000 => (500_001, Some(1_000_000)),
        v if v <= 5_000_000 => (1_000_001, Some(5_000_000)),
        v if v <= 25_000_000 => (5_000_001, Some(25_000_000)),
        _ => (25_000_001, None),
    }
}

fn day(v: &Value) -> Option<String> {
    v.as_str().and_then(|s| s.get(..10)).map(String::from)
}

fn ticker(raw: &str) -> Option<String> {
    let t = raw.trim().to_uppercase();
    let base = t.split(':').next().unwrap_or("").trim().to_string();
    (!base.is_empty() && base != "--" && base != "N/A" && base != "NONE").then_some(base)
}

fn party(raw: &str) -> String {
    match raw.trim().chars().next().map(|c| c.to_ascii_uppercase()) {
        Some('D') => "D",
        Some('R') => "R",
        _ => "I",
    }
    .into()
}

fn chamber(raw: &str) -> String {
    if raw.to_lowercase().starts_with('s') { "Senate".into() } else { "House".into() }
}

fn owner(raw: &str) -> String {
    let t = raw.to_lowercase();
    let w = if t.starts_with("sp") {
        "spouse"
    } else if t.starts_with('j') {
        "joint"
    } else if t.starts_with('c') || t.starts_with("dep") {
        "child"
    } else {
        "self"
    };
    w.into()
}

/// Capitol Trades' answer to `/trades`: `{ "data": [...] }`.
pub fn parse_capitol(v: &Value) -> Vec<Trade> {
    let mut out = Vec::new();
    for item in v["data"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let Some(kind) = item["txType"].as_str().and_then(Kind::parse) else { continue };
        let (Some(traded), Some(filed)) =
            (day(&item["txDate"]), day(&item["pubDate"]).or_else(|| day(&item["filingDate"])))
        else {
            continue;
        };
        let pol = &item["politician"];
        let name = format!("{} {}", pol["firstName"].as_str().unwrap_or(""), pol["lastName"].as_str().unwrap_or(""))
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        let (low, high) = bracket(item["value"].as_i64().unwrap_or(0));
        let sym = item["asset"]["assetTicker"]
            .as_str()
            .and_then(ticker)
            .or_else(|| item["issuer"]["issuerTicker"].as_str().and_then(ticker));
        let asset =
            item["issuer"]["issuerName"].as_str().or(item["asset"]["assetTicker"].as_str()).unwrap_or("").to_string();
        out.push(Trade {
            id: format!("ct-{}", item["_txId"]),
            name,
            party: party(pol["party"].as_str().unwrap_or("")),
            chamber: chamber(item["chamber"].as_str().or(pol["chamber"].as_str()).unwrap_or("")),
            state: pol["_stateId"].as_str().unwrap_or("").to_uppercase(),
            ticker: sym,
            asset,
            kind,
            owner: owner(item["owner"].as_str().unwrap_or("")),
            low,
            high,
            traded,
            filed,
            gap: item["reportingGap"].as_i64(),
            url: item["filingURL"].as_str().map(String::from),
        });
    }
    out
}

/// The monitor's `trades.json`: an array of rows, Congress and the executive
/// branch together; only Congress is kept.
pub fn parse_monitor(v: &Value) -> Vec<Trade> {
    let mut out = Vec::new();
    for row in v.as_array().map(Vec::as_slice).unwrap_or_default() {
        let branch = row["branch"].as_str().unwrap_or("congress");
        if row["source_id"].as_str() == Some("oge_executive") || branch.eq_ignore_ascii_case("executive") {
            continue;
        }
        let Some(kind) = row["transaction_type"].as_str().and_then(Kind::parse) else { continue };
        let (Some(traded), Some(filed)) = (day(&row["transaction_date"]), day(&row["filing_date"])) else { continue };
        let name = row["filer_name"].as_str().unwrap_or("").trim().to_string();
        let (Some(id), Some(low)) = (row["id"].as_str(), row["amount_range_low"].as_i64()) else { continue };
        if name.is_empty() {
            continue;
        }
        out.push(Trade {
            id: format!("cm-{id}"),
            name,
            party: party(row["party"].as_str().unwrap_or("")),
            chamber: chamber(row["chamber"].as_str().unwrap_or("")),
            state: row["state"].as_str().unwrap_or("").to_uppercase(),
            ticker: row["ticker"].as_str().and_then(ticker),
            asset: row["asset_name"].as_str().unwrap_or("").to_string(),
            kind,
            owner: owner(row["owner"].as_str().unwrap_or("")),
            low,
            high: row["amount_range_high"].as_i64(),
            gap: row["days_to_file"].as_i64(),
            traded,
            filed,
            url: row["doc_url"].as_str().map(String::from),
        });
    }
    out
}

/// Newest first, no repeats, at most [`KEEP`].
fn tidy(mut trades: Vec<Trade>) -> Vec<Trade> {
    trades.sort_by(|a, b| b.filed.cmp(&a.filed).then(b.traded.cmp(&a.traded)).then(a.id.cmp(&b.id)));
    trades.dedup_by(|a, b| a.id == b.id);
    trades.truncate(KEEP);
    trades
}

// ------------------------------------------------------------------- fetch

async fn json(client: &reqwest::Client, url: &str, query: Vec<(&str, String)>) -> Result<Value, String> {
    let resp = client
        .get(url)
        .query(&query)
        .header("Accept", "application/json")
        // The sites answer a browser; a bare library name is turned away.
        .header(
            "User-Agent",
            "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0 Safari/537.36",
        )
        .timeout(std::time::Duration::from_secs(30))
        .send()
        .await
        .map_err(network)?;
    if !resp.status().is_success() {
        return Err(format!("answered with error {}", resp.status().as_u16()));
    }
    resp.json().await.map_err(|_| "sent something that was not the expected data".to_string())
}

async fn capitol(client: &reqwest::Client) -> Result<Vec<Trade>, String> {
    let pages = futures_util::future::join_all(
        (1..=4).map(|p| json(client, CAPITOL, vec![("pageSize", "100".into()), ("page", p.to_string())])),
    )
    .await;
    let mut trades = Vec::new();
    let mut first_err = None;
    for r in pages {
        match r {
            Ok(v) => trades.extend(parse_capitol(&v)),
            Err(e) => first_err = first_err.or(Some(e)),
        }
    }
    match (trades.is_empty(), first_err) {
        (true, Some(e)) => Err(e),
        (true, None) => Err("had no trades".into()),
        _ => Ok(trades),
    }
}

async fn monitor(client: &reqwest::Client) -> Result<Vec<Trade>, String> {
    let trades = parse_monitor(&json(client, MONITOR, vec![]).await?);
    if trades.is_empty() { Err("had no trades".into()) } else { Ok(trades) }
}

/// Asks Capitol Trades; if it fails, the monitor's daily copy.
pub async fn fetch(client: &reqwest::Client) -> Result<Report, String> {
    let mut problems = Vec::new();
    match capitol(client).await {
        Ok(t) => return Ok(Report { trades: tidy(t), source: "Capitol Trades".into(), problems }),
        Err(e) => problems.push(format!("Capitol Trades {e}")),
    }
    match monitor(client).await {
        Ok(t) => Ok(Report { trades: tidy(t), source: "Congress Trading Monitor".into(), problems }),
        Err(e) => {
            problems.push(format!("Congress Trading Monitor {e}"));
            Err(problems.join("; "))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn capitol_row(id: u64, kind: &str, value: i64, ticker: &str, filed: &str) -> Value {
        json!({
            "_txId": id, "txType": kind, "txDate": "2026-11-02", "pubDate": format!("{filed}T00:00:00Z"),
            "value": value, "owner": "spouse", "chamber": "house", "reportingGap": 50,
            "filingURL": "https://disclosures-clerk.house.gov/x.pdf",
            "politician": { "firstName": "Ann", "lastName": "Lee", "party": "democrat", "_stateId": "ca" },
            "asset": { "assetTicker": ticker }, "issuer": { "issuerName": "Nvidia Corp" }
        })
    }

    #[test]
    fn capitol_rows_become_trades_with_the_bracket_rebuilt() {
        let v = json!({ "data": [capitol_row(1, "buy", 75_000, "NVDA:US", "2026-11-20"), capitol_row(2, "sell", 3_000_000, "--", "2026-11-21"), capitol_row(3, "receive", 1, "X", "2026-11-21")] });
        let t = parse_capitol(&v);
        assert_eq!(t.len(), 2, "a kind that is not buy, sell or swap is left out");
        assert_eq!((t[0].low, t[0].high), (50_001, Some(100_000)));
        assert_eq!(t[0].ticker.as_deref(), Some("NVDA"));
        assert_eq!((t[0].party.as_str(), t[0].state.as_str(), t[0].owner.as_str()), ("D", "CA", "spouse"));
        assert!(t[0].late(), "50 days is past the 45-day limit");
        assert_eq!(t[1].ticker, None);
        assert_eq!(t[1].range(), "$1m-5m");
    }

    #[test]
    fn monitor_rows_skip_the_executive_branch() {
        let row = |id: &str, branch: &str, ty: &str| {
            json!({ "id": id, "branch": branch, "transaction_type": ty, "transaction_date": "2026-10-01",
              "filing_date": "2026-10-20", "filer_name": "Bo Kim", "party": "Republican", "chamber": "Senate",
              "state": "tx", "ticker": "AAPL", "asset_name": "Apple", "amount_range_low": 15001,
              "amount_range_high": 50000, "days_to_file": 19, "owner": "Joint" })
        };
        let t = parse_monitor(&json!([
            row("a", "congress", "Sale (Partial)"),
            row("b", "executive", "Purchase"),
            row("c", "congress", "Gift")
        ]));
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].kind, t[0].chamber.as_str(), t[0].owner.as_str()), (Kind::Sell, "Senate", "joint"));
        assert!(!t[0].late());
    }

    #[test]
    fn rankings_count_members_and_dollars() {
        let r = sample();
        let tickers = r.tickers();
        assert!(tickers.windows(2).all(|w| w[0].buys + w[0].sells >= w[1].buys + w[1].sells));
        let people = r.people();
        assert!(people.windows(2).all(|w| w[0].volume >= w[1].volume));
        let (buys, sells) = r.flow();
        assert!(buys > 0.0 && sells > 0.0);
        assert_eq!(r.trades.windows(2).filter(|w| w[0].filed < w[1].filed).count(), 0, "newest first");
    }

    #[test]
    fn tidy_drops_repeats_and_sorts() {
        let mut a = sample().trades;
        a.extend(a.clone());
        let n = sample().trades.len();
        assert_eq!(tidy(a).len(), n.min(KEEP));
    }

    #[test]
    fn money_is_short() {
        assert_eq!(money(15_000.0), "$15k");
        assert_eq!(money(2_500_000.0), "$2.5m");
        assert_eq!(money(950.0), "$950");
    }

    #[test]
    fn money_never_prints_a_thousand_of_a_unit() {
        assert_eq!(money(999_900.0), "$1.0m");
        assert_eq!(money(999_499.0), "$999k");
        assert_eq!(money(999_600_000.0), "$1.0b");
        assert_eq!(money(99_970.0), "$100k");
        assert_eq!(money(1_000_000.0), "$1m");
        assert_eq!(money(999.7), "$1.0k");
    }
}
