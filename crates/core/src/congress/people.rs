//! Who traded what: a member's profile, and the President's trades.
//!
//! The newest page of Capitol Trades is not enough to profile a member, so
//! this reads both sources and merges them: Capitol Trades (the newest
//! filings) and the Congress Trading Monitor's file (about three months of
//! House, Senate and executive-branch filings). A trade both list counts once.
//!
//! The President's trades are his OGE Form 278-T periodic transaction
//! reports, which the monitor files under the executive branch.

use std::collections::HashMap;

use serde::Serialize;
use serde_json::Value;

use super::{Kind, MONITOR, Trade, capitol, day, json, owner, ticker};

/// The name the President's trades are shown under.
pub const TRUMP: &str = "Donald J. Trump";

/// Everything read: Congress, the President, and what each source said.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Archive {
    /// Newest filing first.
    pub trades: Vec<Trade>,
    pub trump: Vec<Trade>,
    pub sources: Vec<String>,
    pub problems: Vec<String>,
}

/// His own filer id, or his exact name under a president's office: not
/// "Donald Trump Jr".
fn is_trump(row: &Value) -> bool {
    if row["filer_id"].as_str() == Some("oge_donald_trump") {
        return true;
    }
    let name: String = row["filer_name"].as_str().unwrap_or("").to_lowercase().replace('.', " ");
    let words: Vec<&str> = name.split_whitespace().collect();
    let his_name = matches!(words.as_slice(), ["donald", "trump"] | ["donald", "j", "trump"]);
    // "President of the United States", not "Vice President".
    his_name && row["office"].as_str().unwrap_or("").trim().to_lowercase().starts_with("president")
}

/// The President's rows from the monitor's `trades.json`.
pub fn parse_trump(v: &Value) -> Vec<Trade> {
    let mut out = Vec::new();
    for row in v.as_array().map(Vec::as_slice).unwrap_or_default() {
        let exec = row["branch"].as_str() == Some("executive") || row["source_id"].as_str() == Some("oge_executive");
        if !exec || !is_trump(row) {
            continue;
        }
        let Some(kind) = row["transaction_type"].as_str().and_then(Kind::parse) else { continue };
        let (Some(traded), Some(filed)) = (day(&row["transaction_date"]), day(&row["filing_date"])) else { continue };
        let (Some(id), Some(low)) = (row["id"].as_str(), row["amount_range_low"].as_i64()) else { continue };
        let sym = row["ticker"].as_str().and_then(ticker);
        let asset = row["asset_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| sym.clone().unwrap_or_default());
        out.push(Trade {
            id: format!("cm-{id}"),
            name: TRUMP.into(),
            party: "R".into(),
            chamber: "President".into(),
            state: "US".into(),
            asset,
            ticker: sym,
            kind,
            owner: row["owner"].as_str().map(owner).unwrap_or_else(|| "not stated".into()),
            low,
            high: row["amount_range_high"].as_i64(),
            gap: row["days_to_file"].as_i64().or_else(|| days_between(&traded, &filed)),
            traded,
            filed,
            url: row["doc_url"].as_str().map(String::from),
        });
    }
    out
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let p = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    Some((p(b)? - p(a)?).num_days())
}

/// The same trade as two sources list it: last name, stock, day, side, size.
fn same(t: &Trade) -> String {
    let last = t
        .name
        .to_lowercase()
        .split(|c: char| !c.is_alphabetic())
        .rfind(|w| !w.is_empty() && !matches!(*w, "jr" | "sr" | "ii" | "iii" | "iv"))
        .unwrap_or("")
        .to_string();
    let what = t.ticker.clone().unwrap_or_else(|| t.asset.to_lowercase().chars().take(12).collect());
    format!("{last}|{what}|{}|{}|{}", t.traded, t.kind.word(), t.low)
}

/// Lists merged so that a trade seen in several counts as many times as the
/// source that lists it most often. Newest filing first.
fn merge(lists: Vec<Vec<Trade>>) -> Vec<Trade> {
    let mut groups: HashMap<String, Vec<Trade>> = HashMap::new();
    for list in lists {
        let mut seen: HashMap<String, usize> = HashMap::new();
        for t in list {
            let k = same(&t);
            let n = seen.entry(k.clone()).or_default();
            *n += 1;
            let g = groups.entry(k).or_default();
            if g.len() < *n {
                g.push(t);
            }
        }
    }
    let mut all: Vec<Trade> = groups.into_values().flatten().collect();
    all.sort_by(|a, b| b.filed.cmp(&a.filed).then(b.traded.cmp(&a.traded)).then(a.id.cmp(&b.id)));
    all
}

/// Reads both sources. Fails only when neither answers.
pub async fn fetch_archive(client: &reqwest::Client) -> Result<Archive, String> {
    let (file, newest) = tokio::join!(json(client, MONITOR, vec![]), capitol(client));
    let mut sources = Vec::new();
    let mut problems = Vec::new();
    let mut lists = Vec::new();
    let mut trump = Vec::new();
    match newest {
        Ok(t) => {
            sources.push("Capitol Trades".to_string());
            lists.push(t);
        }
        Err(e) => problems.push(format!("Capitol Trades {e}")),
    }
    match file {
        Ok(v) => {
            let t = super::parse_monitor(&v);
            trump = parse_trump(&v);
            if t.is_empty() && trump.is_empty() {
                problems.push("Congress Trading Monitor had no trades".into());
            } else {
                sources.push("Congress Trading Monitor".to_string());
                lists.push(t);
            }
        }
        Err(e) => problems.push(format!("Congress Trading Monitor {e}")),
    }
    if sources.is_empty() {
        return Err(problems.join("; "));
    }
    trump.sort_by(|a, b| b.traded.cmp(&a.traded).then(b.filed.cmp(&a.filed)).then(a.id.cmp(&b.id)));
    trump.dedup_by(|a, b| a.id == b.id);
    Ok(Archive { trades: merge(lists), trump, sources, problems })
}

/// What a member probably holds, rebuilt from their disclosed trades:
/// dollars bought minus dollars sold per stock, each trade at the middle of
/// its disclosed range. It only knows the trades that were read, so it
/// sketches the moves; it is not their account.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Holding {
    /// The ticker, or the asset's name when there is none.
    pub key: String,
    pub ticker: Option<String>,
    pub asset: String,
    pub bought: f64,
    pub sold: f64,
    pub net: f64,
    pub buys: usize,
    pub sells: usize,
    pub first: String,
    pub last: String,
}

/// Holdings from `trades`, biggest turnover first. Swaps are left out.
pub fn holdings<'a>(trades: impl IntoIterator<Item = &'a Trade>) -> Vec<Holding> {
    let mut m: HashMap<String, Holding> = HashMap::new();
    for t in trades {
        let key = t.ticker.clone().unwrap_or_else(|| t.asset.clone());
        if key.is_empty() || t.kind == Kind::Exchange {
            continue;
        }
        let h = m.entry(key.clone()).or_insert_with(|| Holding {
            key,
            ticker: t.ticker.clone(),
            asset: t.asset.clone(),
            bought: 0.0,
            sold: 0.0,
            net: 0.0,
            buys: 0,
            sells: 0,
            first: String::new(),
            last: String::new(),
        });
        if t.kind == Kind::Buy {
            h.bought += t.mid();
            h.buys += 1;
        } else {
            h.sold += t.mid();
            h.sells += 1;
        }
        let d = if t.traded.is_empty() { &t.filed } else { &t.traded };
        if !d.is_empty() {
            if d.as_str() > h.last.as_str() {
                h.last = d.clone();
            }
            if h.first.is_empty() || d.as_str() < h.first.as_str() {
                h.first = d.clone();
            }
        }
    }
    let mut out: Vec<Holding> = m
        .into_values()
        .map(|mut h| {
            h.net = h.bought - h.sold;
            h
        })
        .collect();
    out.sort_by(|a, b| (b.bought + b.sold).total_cmp(&(a.bought + a.sold)).then(a.key.cmp(&b.key)));
    out
}

/// Who a name in a question points at.
#[derive(Debug, Clone, PartialEq)]
pub enum Member {
    /// One person, by the name as filed.
    One(String),
    /// Several people fit; the most active first.
    Many(Vec<String>),
    None,
}

/// Finds a member by what was typed: the full name as filed, or words of it
/// ("pelosi", "nancy p"). The President answers to "trump".
pub fn find_member(archive: &Archive, query: &str) -> Member {
    let q = query.trim().to_lowercase();
    let words: Vec<String> =
        q.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    if words.is_empty() {
        return Member::None;
    }
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for t in &archive.trades {
        *counts.entry(t.name.as_str()).or_default() += 1;
    }
    if !archive.trump.is_empty() {
        counts.insert(TRUMP, archive.trump.len());
    }
    if let Some((name, _)) = counts.iter().find(|(n, _)| n.to_lowercase() == q) {
        return Member::One((*name).to_string());
    }
    let mut hits: Vec<(&str, usize)> = counts
        .into_iter()
        .filter(|(n, _)| {
            let lower = n.to_lowercase();
            let parts: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).collect();
            words.iter().all(|w| parts.iter().any(|p| p.starts_with(w.as_str())))
        })
        .collect();
    hits.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    match hits.len() {
        0 => Member::None,
        1 => Member::One(hits[0].0.to_string()),
        _ => Member::Many(hits.into_iter().take(8).map(|(n, _)| n.to_string()).collect()),
    }
}

impl Archive {
    /// A member's trades, newest filing first.
    pub fn trades_of(&self, name: &str) -> Vec<&Trade> {
        if name == TRUMP {
            self.trump.iter().collect()
        } else {
            self.trades.iter().filter(|t| t.name == name).collect()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn t(name: &str, ticker: &str, kind: Kind, low: i64, high: Option<i64>, traded: &str) -> Trade {
        Trade {
            id: format!("{name}{ticker}{traded}{low}"),
            name: name.into(),
            party: "D".into(),
            chamber: "House".into(),
            state: "CA".into(),
            ticker: Some(ticker.into()),
            asset: format!("{ticker} Inc"),
            kind,
            owner: "self".into(),
            low,
            high,
            traded: traded.into(),
            filed: traded.into(),
            gap: Some(10),
            url: None,
        }
    }

    fn archive(trades: Vec<Trade>, trump: Vec<Trade>) -> Archive {
        Archive { trades, trump, sources: vec![], problems: vec![] }
    }

    #[test]
    fn only_his_own_rows_are_the_presidents() {
        let rows = json!([
            {"id":"1","branch":"executive","filer_id":"oge_donald_trump","filer_name":"Trump, Donald J.","ticker":"AAPL","asset_name":"Apple Inc",
             "transaction_type":"Purchase","transaction_date":"2026-01-02","filing_date":"2026-02-01","amount_range_low":1001,"amount_range_high":15000},
            {"id":"2","branch":"executive","filer_name":"Donald J. Trump","office":"President of the United States","ticker":"MSFT",
             "transaction_type":"Sale","transaction_date":"2026-01-03","filing_date":"2026-02-02","amount_range_low":15001,"amount_range_high":50000},
            {"id":"3","branch":"executive","filer_name":"Donald Trump Jr","office":"Executive","ticker":"TSLA",
             "transaction_type":"Purchase","transaction_date":"2026-01-03","filing_date":"2026-02-02","amount_range_low":1001,"amount_range_high":15000},
            {"id":"4","branch":"executive","filer_name":"Donald Trump","office":"Vice President","ticker":"NVDA",
             "transaction_type":"Purchase","transaction_date":"2026-01-03","filing_date":"2026-02-02","amount_range_low":1001,"amount_range_high":15000},
            {"id":"5","branch":"congress","filer_name":"Donald J. Trump","office":"President","ticker":"X",
             "transaction_type":"Purchase","transaction_date":"2026-01-03","filing_date":"2026-02-02","amount_range_low":1001,"amount_range_high":15000}
        ]);
        let got = parse_trump(&rows);
        let ids: Vec<&str> = got.iter().map(|t| t.id.as_str()).collect();
        assert_eq!(ids, ["cm-1", "cm-2"]);
        assert_eq!(got[0].name, TRUMP);
        assert_eq!(got[0].chamber, "President");
        assert_eq!(got[0].gap, Some(30));
        assert_eq!(got[1].kind, Kind::Sell);
    }

    #[test]
    fn rows_without_an_id_or_amount_are_skipped() {
        let rows = json!([{"branch":"executive","filer_id":"oge_donald_trump","transaction_type":"Purchase",
            "transaction_date":"2026-01-02","filing_date":"2026-02-01","amount_range_low":5}, null, 7]);
        assert!(parse_trump(&rows).is_empty());
    }

    #[test]
    fn a_trade_both_sources_list_counts_once() {
        let a = t("Ann Lee", "NVDA", Kind::Buy, 15_001, Some(50_000), "2026-11-02");
        let b = Trade { id: "other".into(), name: "Ann Lee Jr.".into(), ..a.clone() };
        let c = t("Ann Lee", "NVDA", Kind::Buy, 15_001, Some(50_000), "2026-11-03");
        assert_eq!(merge(vec![vec![a.clone()], vec![b]]).len(), 1);
        assert_eq!(merge(vec![vec![a.clone(), a.clone()], vec![a.clone()]]).len(), 2);
        assert_eq!(merge(vec![vec![a], vec![c]]).len(), 2);
    }

    #[test]
    fn holdings_are_bought_minus_sold_at_the_middle_of_each_range() {
        let list = vec![
            t("Ann Lee", "NVDA", Kind::Buy, 15_001, Some(50_000), "2026-10-01"),
            t("Ann Lee", "NVDA", Kind::Buy, 50_001, Some(100_000), "2026-11-01"),
            t("Ann Lee", "NVDA", Kind::Sell, 15_001, Some(50_000), "2026-11-20"),
            t("Ann Lee", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-09-01"),
            t("Ann Lee", "TSLA", Kind::Exchange, 1_001, Some(15_000), "2026-09-02"),
            t("Ann Lee", "OVER", Kind::Buy, 25_000_001, None, "2026-09-03"),
        ];
        let h = holdings(&list);
        assert_eq!(h[0].key, "OVER");
        assert_eq!(h[0].bought, 25_000_001.0);
        let nvda = h.iter().find(|x| x.key == "NVDA").unwrap();
        assert_eq!((nvda.buys, nvda.sells), (2, 1));
        assert_eq!(nvda.bought, 32_500.5 + 75_000.5);
        assert_eq!(nvda.net, nvda.bought - nvda.sold);
        assert_eq!((nvda.first.as_str(), nvda.last.as_str()), ("2026-10-01", "2026-11-20"));
        assert!(h.iter().all(|x| x.key != "TSLA"));
    }

    #[test]
    fn members_are_found_by_a_word_of_their_name() {
        let a = archive(
            vec![
                t("Nancy Pelosi", "NVDA", Kind::Buy, 1_001, Some(15_000), "2026-11-02"),
                t("Nancy Pelosi", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-11-03"),
                t("Paul Pelosi", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-11-03"),
                t("Ann Lee", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-11-03"),
            ],
            vec![t(TRUMP, "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-11-03")],
        );
        assert_eq!(find_member(&a, "ann lee"), Member::One("Ann Lee".into()));
        assert_eq!(find_member(&a, "lee"), Member::One("Ann Lee".into()));
        assert_eq!(find_member(&a, "nancy p"), Member::One("Nancy Pelosi".into()));
        assert_eq!(find_member(&a, "trump"), Member::One(TRUMP.into()));
        assert_eq!(find_member(&a, "pelosi"), Member::Many(vec!["Nancy Pelosi".into(), "Paul Pelosi".into()]));
        assert_eq!(find_member(&a, "nobody"), Member::None);
        assert_eq!(find_member(&a, "  "), Member::None);
        assert_eq!(a.trades_of("Nancy Pelosi").len(), 2);
        assert_eq!(a.trades_of(TRUMP).len(), 1);
    }
}
