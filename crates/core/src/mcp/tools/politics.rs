//! Politicians' trades: a member's profile, and the President's.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

use super::{Answer, Env, FRESH, int_of, tool};
use crate::congress::{self, Archive, Member, Trade};

static ARCHIVE: Mutex<Option<(Instant, Arc<Archive>)>> = Mutex::new(None);

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool(
            "get_member_profile",
            "Member of Congress profile",
            "One member of Congress (or the President) in depth: party, chamber, state, how much they bought and sold in dollars (estimated from disclosed ranges), \
what they probably hold (dollars bought minus sold per stock), how often they filed late (past the 45-day STOCK Act limit) and their recent trades. \
Covers roughly the last three months of filings, merged from Capitol Trades and the Congress Trading Monitor.",
            json!({
                "member": {"type": "string", "minLength": 1, "maxLength": 60, "description": "A name or part of one: \"Pelosi\", \"Nancy Pelosi\", \"trump\"."},
                "ticker": {"type": "string", "description": "Only this stock's trades, e.g. NVDA."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20, "description": "How many recent trades to list."}
            }),
            &["member"],
        ),
        tool(
            "get_trump_trades",
            "President Trump's trades",
            "The stock trades President Trump's accounts report on OGE Form 278-T periodic transaction reports, newest trade first: what, buy or sell, dollar range, when it was traded and filed, \
plus totals and the stocks he trades most. Amounts are disclosed ranges (a sum uses the middle of each). These are reports of trades in his accounts, not statements about who decided them.",
            json!({
                "ticker": {"type": "string", "description": "Only this stock, e.g. AAPL."},
                "kind": {"type": "string", "enum": ["buy", "sell", "exchange"]},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 25}
            }),
            &[],
        ),
    ]
}

fn trade_json(t: &Trade) -> Value {
    json!({
        "traded": t.traded, "filed": t.filed, "kind": t.kind.word(), "ticker": t.ticker, "asset": t.asset,
        "low": t.low, "high": t.high, "range": t.range(), "owner": t.owner, "days_to_file": t.gap,
        "late": t.late(), "url": t.url, "member": t.name
    })
}

fn trade_line(t: &Trade) -> String {
    let what = match &t.ticker {
        Some(k) if t.asset.is_empty() || t.asset == *k => k.clone(),
        Some(k) => format!("{k} {}", t.asset),
        None => t.asset.clone(),
    };
    let gap = match t.gap {
        Some(g) if t.late() => format!(", filed {g} days after (LATE)"),
        Some(g) => format!(", filed {g} days after"),
        None => String::new(),
    };
    format!("- {} {} {} {} ({}){}\n", t.traded, t.kind.word().to_uppercase(), what, t.range(), t.owner, gap)
}

/// The official filings behind the trades listed, once each.
fn filings_text(trades: &[&Trade], shown: usize) -> String {
    let mut urls: Vec<&str> = Vec::new();
    for u in trades.iter().take(shown).filter_map(|t| t.url.as_deref()) {
        if !urls.contains(&u) {
            urls.push(u);
        }
    }
    if urls.is_empty() {
        return String::new();
    }
    let more = urls.len().saturating_sub(5);
    let mut s = String::from("\nOfficial filings:\n");
    for u in urls.iter().take(5) {
        s.push_str(&format!("- {u}\n"));
    }
    if more > 0 {
        s.push_str(&format!("… and {more} more (each trade's `url` is in the structured data)\n"));
    }
    s
}

/// The oldest and newest trade day in a list.
fn span(trades: &[&Trade]) -> Option<(String, String)> {
    let days = trades.iter().map(|t| t.traded.as_str()).filter(|d| !d.is_empty());
    Some((days.clone().min()?.to_string(), days.max()?.to_string()))
}

fn sum_of(trades: &[&Trade], kind: congress::Kind) -> f64 {
    trades.iter().filter(|t| t.kind == kind).map(|t| t.mid()).sum()
}

fn kind_counts(trades: &[&Trade]) -> (usize, usize, usize) {
    let n = |k| trades.iter().filter(|t| t.kind == k).count();
    (n(congress::Kind::Buy), n(congress::Kind::Sell), n(congress::Kind::Exchange))
}

fn holdings_text(trades: &[&Trade], top: usize) -> (String, Vec<Value>) {
    let h = congress::holdings(trades.iter().copied());
    let mut t = String::new();
    for x in h.iter().take(top) {
        let what = match &x.ticker {
            Some(k) if x.asset.is_empty() || x.asset == *k => k.clone(),
            Some(k) => format!("{k} {}", x.asset),
            None => x.asset.clone(),
        };
        t.push_str(&format!(
            "- {what}: {} net (bought {} in {} trades, sold {} in {}), last {}\n",
            signed(x.net),
            congress::money(x.bought),
            x.buys,
            congress::money(x.sold),
            x.sells,
            x.last
        ));
    }
    let data = h
        .iter()
        .take(top)
        .map(|x| {
            json!({"key": x.key, "ticker": x.ticker, "asset": x.asset, "bought": x.bought, "sold": x.sold, "net": x.net,
                "buys": x.buys, "sells": x.sells, "first": x.first, "last": x.last})
        })
        .collect();
    (t, data)
}

fn signed(v: f64) -> String {
    format!("{}{}", if v < 0.0 { "-" } else { "+" }, congress::money(v))
}

impl Env {
    async fn archive(&self) -> Result<Arc<Archive>, String> {
        if let Some(a) = ARCHIVE.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < FRESH) {
            return Ok(a.1);
        }
        let a = Arc::new(congress::fetch_archive(&self.client).await?);
        if let Ok(mut g) = ARCHIVE.lock() {
            *g = Some((Instant::now(), a.clone()));
        }
        Ok(a)
    }

    pub(super) async fn member_profile(&self, a: &Value) -> Result<Answer, String> {
        let query = a["member"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("`member` is required, e.g. \"Pelosi\"")?;
        let ticker = a["ticker"].as_str().map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty());
        let limit = int_of(a, "limit", 20, 1, 100)? as usize;
        let archive = self.archive().await?;
        profile(&archive, query, ticker.as_deref(), limit)
    }

    pub(super) async fn trump_trades(&self, a: &Value) -> Result<Answer, String> {
        let ticker = a["ticker"].as_str().map(|s| s.trim().to_ascii_uppercase()).filter(|s| !s.is_empty());
        let kind = a["kind"].as_str().map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
        if let Some(k) = &kind
            && !["buy", "sell", "exchange"].contains(&k.as_str())
        {
            return Err(format!("`kind` must be buy, sell or exchange, not `{k}`"));
        }
        let limit = int_of(a, "limit", 25, 1, 100)? as usize;
        let archive = self.archive().await?;
        trump(&archive, ticker.as_deref(), kind.as_deref(), limit)
    }
}

/// A member's profile from the archive.
fn profile(archive: &Archive, query: &str, ticker: Option<&str>, limit: usize) -> Result<Answer, String> {
    let ticker = ticker.map(str::to_ascii_uppercase);
    let ticker = ticker.as_deref();
    let name = match congress::find_member(archive, query) {
        Member::One(n) => n,
        Member::Many(list) => {
            return Ok(Answer::new(
                format!("Several members match \"{query}\": {}. Ask again with the full name.", list.join("; ")),
                json!({"query": query, "candidates": list}),
            ));
        }
        Member::None => {
            return Err(format!(
                "no member named \"{query}\" among the {} trades read ({}). Names are as filed, e.g. \"Nancy Pelosi\"",
                archive.trades.len() + archive.trump.len(),
                archive.sources.join(", ")
            ));
        }
    };
    let all = archive.trades_of(&name);
    let trades: Vec<&Trade> = all
        .iter()
        .copied()
        .filter(|t| ticker.is_none_or(|k| t.ticker.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(k))))
        .collect();
    let first = all.first().copied();
    let (buys, sells, swaps) = kind_counts(&trades);
    let late = trades.iter().filter(|t| t.late()).count();
    let mut gaps: Vec<i64> = trades.iter().filter_map(|t| t.gap).collect();
    gaps.sort_unstable();
    let median_gap = gaps.get(gaps.len() / 2).copied();
    let bought = sum_of(&trades, congress::Kind::Buy);
    let sold = sum_of(&trades, congress::Kind::Sell);

    let who = first.map(|t| format!("{} · {} · {}", t.party, t.chamber, t.state)).unwrap_or_default();
    let mut t = format!("{name} ({who})");
    if let Some(k) = ticker {
        t.push_str(&format!(", only {k}"));
    }
    t.push_str(&format!("\n{} trades: {buys} buys, {sells} sells, {swaps} swaps", trades.len()));
    if let Some((a, b)) = span(&trades) {
        t.push_str(&format!(", traded {a} to {b}"));
    }
    t.push_str(&format!(
        ".\nEstimated bought {} and sold {} (middle of each disclosed range). Late filings (over 45 days): {late}{}.\n",
        congress::money(bought),
        congress::money(sold),
        median_gap.map(|g| format!("; median {g} days from trade to filing")).unwrap_or_default()
    ));
    let (held, held_json) = holdings_text(&trades, 15);
    if !held.is_empty() {
        t.push_str(
            "\nWhat they probably hold (net of disclosed buys and sells; a sketch of the moves, not their account):\n",
        );
        t.push_str(&held);
    }
    t.push_str("\nRecent trades:\n");
    for x in trades.iter().take(limit) {
        t.push_str(&trade_line(x));
    }
    if trades.len() > limit {
        t.push_str(&format!("… and {} more (raise `limit`)\n", trades.len() - limit));
    }
    t.push_str(&filings_text(&trades, limit));
    t.push_str(&format!(
        "\nSource: {}. Only filings from roughly the last three months are read; amounts are disclosed ranges.\n",
        archive.sources.join(" + ")
    ));
    let data = json!({
        "member": name,
        "party": first.map(|t| t.party.clone()),
        "chamber": first.map(|t| t.chamber.clone()),
        "state": first.map(|t| t.state.clone()),
        "totals": {"trades": trades.len(), "buys": buys, "sells": sells, "exchanges": swaps,
            "estimated_bought": bought, "estimated_sold": sold, "late_filings": late, "median_days_to_file": median_gap},
        "holdings": held_json,
        "trades": trades.iter().take(limit).map(|t| trade_json(t)).collect::<Vec<_>>(),
        "sources": archive.sources,
    });
    Ok(Answer::new(t, data))
}

/// The President's trades from the archive.
fn trump(archive: &Archive, ticker: Option<&str>, kind: Option<&str>, limit: usize) -> Result<Answer, String> {
    if archive.trump.is_empty() {
        return Err(format!(
            "the sources read ({}) hold no OGE 278-T rows for the President right now{}",
            archive.sources.join(", "),
            if archive.problems.is_empty() { String::new() } else { format!(" ({})", archive.problems.join("; ")) }
        ));
    }
    let all: Vec<&Trade> = archive.trump.iter().collect();
    let trades: Vec<&Trade> = all
        .iter()
        .copied()
        .filter(|t| ticker.is_none_or(|k| t.ticker.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(k))))
        .filter(|t| kind.is_none_or(|k| t.kind.word().eq_ignore_ascii_case(k)))
        .collect();
    let (buys, sells, swaps) = kind_counts(&trades);
    let bought = sum_of(&trades, congress::Kind::Buy);
    let sold = sum_of(&trades, congress::Kind::Sell);
    let mut t =
        format!("President Trump: {} reported trades match ({buys} buys, {sells} sells, {swaps} swaps)", trades.len());
    if let Some((a, b)) = span(&trades) {
        t.push_str(&format!(", traded {a} to {b}"));
    }
    t.push_str(&format!(
        ". Estimated bought {} and sold {} (middle of each disclosed range).\n",
        congress::money(bought),
        congress::money(sold)
    ));
    let (held, held_json) = holdings_text(&trades, 10);
    if !held.is_empty() {
        t.push_str("\nStocks traded most (by estimated dollars):\n");
        t.push_str(&held);
    }
    t.push_str("\nTrades, newest first:\n");
    for x in trades.iter().take(limit) {
        t.push_str(&trade_line(x));
    }
    if trades.len() > limit {
        t.push_str(&format!("… and {} more (raise `limit`)\n", trades.len() - limit));
    }
    t.push_str(&filings_text(&trades, limit));
    t.push_str(&format!(
        "\nSource: OGE Form 278-T periodic transaction reports, via {}. Amounts are disclosed ranges. {}\n",
        archive.sources.join(" + "),
        "These are trades reported for his accounts."
    ));
    let data = json!({
        "totals": {"trades": trades.len(), "buys": buys, "sells": sells, "exchanges": swaps,
            "estimated_bought": bought, "estimated_sold": sold},
        "top_stocks": held_json,
        "trades": trades.iter().take(limit).map(|t| trade_json(t)).collect::<Vec<_>>(),
        "sources": archive.sources,
    });
    Ok(Answer::new(t, data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use congress::Kind;

    fn t(name: &str, ticker: &str, kind: Kind, low: i64, high: Option<i64>, traded: &str, gap: i64) -> Trade {
        Trade {
            id: format!("{name}{ticker}{traded}{low}"),
            name: name.into(),
            party: "D".into(),
            chamber: "House".into(),
            state: "CA".into(),
            ticker: Some(ticker.into()),
            asset: format!("{ticker} Inc"),
            kind,
            owner: "spouse".into(),
            low,
            high,
            traded: traded.into(),
            filed: traded.into(),
            gap: Some(gap),
            url: Some("https://example.com/f.pdf".into()),
        }
    }

    fn archive() -> Archive {
        Archive {
            trades: vec![
                t("Nancy Pelosi", "NVDA", Kind::Buy, 250_001, Some(500_000), "2026-11-20", 10),
                t("Nancy Pelosi", "NVDA", Kind::Sell, 50_001, Some(100_000), "2026-11-02", 60),
                t("Nancy Pelosi", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-10-02", 5),
                t("Ann Lee", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-10-02", 5),
            ],
            trump: vec![
                Trade {
                    name: congress::TRUMP.into(),
                    chamber: "President".into(),
                    party: "R".into(),
                    ..t("x", "MSFT", Kind::Buy, 15_001, Some(50_000), "2026-09-01", 30)
                },
                Trade {
                    name: congress::TRUMP.into(),
                    chamber: "President".into(),
                    party: "R".into(),
                    ..t("x", "AAPL", Kind::Sell, 1_001, Some(15_000), "2026-09-02", 31)
                },
            ],
            sources: vec!["Capitol Trades".into(), "Congress Trading Monitor".into()],
            problems: vec![],
        }
    }

    #[test]
    fn a_profile_totals_holdings_and_late_filings() {
        let a = profile(&archive(), "pelosi", None, 10).unwrap();
        assert!(a.text.starts_with("Nancy Pelosi (D · House · CA)"), "{}", a.text);
        assert!(a.text.contains("3 trades: 2 buys, 1 sells"), "{}", a.text);
        assert!(a.text.contains("Late filings (over 45 days): 1"), "{}", a.text);
        assert!(a.text.contains("NVDA"));
        let d = a.data.unwrap();
        assert_eq!(d["totals"]["late_filings"], 1);
        assert_eq!(d["totals"]["trades"], 3);
        assert_eq!(d["holdings"][0]["ticker"], "NVDA");
        // Bought 375,000.5 on NVDA minus 75,000.5 sold.
        assert_eq!(d["holdings"][0]["net"], 300_000.0);
        assert_eq!(d["trades"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn a_profile_can_be_narrowed_and_limited() {
        let a = profile(&archive(), "Nancy Pelosi", Some("nvda"), 1).unwrap();
        assert!(a.text.contains("only NVDA"));
        assert!(a.text.contains("2 trades"));
        assert!(a.text.contains("and 1 more"));
        assert_eq!(a.data.unwrap()["trades"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn unknown_and_ambiguous_names_say_so() {
        assert!(profile(&archive(), "nobody", None, 5).is_err());
        let mut many = archive();
        many.trades.push(t("Paul Pelosi", "AAPL", Kind::Buy, 1_001, Some(15_000), "2026-10-02", 5));
        let a = profile(&many, "pelosi", None, 5).unwrap();
        assert!(a.text.contains("Several members match"));
        assert_eq!(a.data.unwrap()["candidates"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_president_has_a_profile_and_a_trade_list() {
        let p = profile(&archive(), "trump", None, 5).unwrap();
        assert!(p.text.starts_with("Donald J. Trump (R · President"), "{}", p.text);
        let a = trump(&archive(), None, None, 10).unwrap();
        assert!(a.text.contains("2 reported trades match (1 buys, 1 sells"), "{}", a.text);
        assert!(a.text.contains("278-T"));
        let only = trump(&archive(), Some("msft"), Some("buy"), 10).unwrap();
        assert!(only.text.contains("1 reported trades match"));
        assert_eq!(only.data.unwrap()["trades"][0]["ticker"], "MSFT");
        let none = Archive { trump: vec![], ..archive() };
        assert!(trump(&none, None, None, 5).is_err());
    }

    #[tokio::test]
    async fn bad_arguments_fail_before_any_network_call() {
        let env = Env::offline();
        assert!(env.member_profile(&json!({})).await.is_err());
        assert!(env.member_profile(&json!({"member": "  "})).await.is_err());
        assert!(env.trump_trades(&json!({"kind": "gift"})).await.is_err());
        assert!(env.trump_trades(&json!({"limit": "many"})).await.is_err());
    }
}
