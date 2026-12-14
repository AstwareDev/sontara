//! Bitcoin address intelligence: who might own an address?
//!
//! Everything on the chain is public but unnamed. Analysts put names on
//! addresses with a few well-known tricks, and this does the same ones, with
//! the evidence listed:
//!
//! 1. **Known labels**: a short list of addresses whose owners are widely
//!    documented, plus WalletExplorer's name for the wallet when it has one.
//! 2. **Common-input rule**: coins from several addresses spent together in
//!    one transaction were signed by one party, so they are one wallet (not
//!    applied to CoinJoin-looking transactions, which are built to break it).
//! 3. **Who it deals with**: an address that pays or is paid by a labelled
//!    exchange is probably its customer.
//! 4. **How it behaves**: a coinbase payout means mining; hundreds of outputs
//!    at once means a service paying people; a big balance that almost never
//!    spends is cold storage or a long-term holder.
//!
//! The answer is a guess with a confidence, never proof. The chain is read
//! from mempool.space (free, no key).

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::data::proxy;

const MS: &str = "https://mempool.space/api";
const WE: &str = "https://www.walletexplorer.com/api/1/address-lookup";
const BTC: f64 = 1e8;
/// Transactions per page mempool.space answers with.
const PAGE: usize = 25;

/// An address whose owner is publicly documented.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Label {
    pub addr: &'static str,
    pub name: &'static str,
    /// exchange, custody, historic, mining, service, government, fund.
    pub kind: &'static str,
    pub note: &'static str,
}

pub const LABELS: &[Label] = &[
    Label {
        addr: "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa",
        name: "Genesis block address (Satoshi)",
        kind: "historic",
        note: "Receives the first block's 50 BTC, which can never be spent. People still send small tributes.",
    },
    Label { addr: "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo", name: "Binance cold wallet", kind: "exchange", note: "" },
    Label { addr: "3M219KR5vEneNb47ewrPfWyb5jQ2DjxRP6", name: "Binance cold wallet", kind: "exchange", note: "" },
    Label {
        addr: "bc1qgdjqv0av3q56jvd82tkdjpy7gdp9ut8tlqmgrpmv24sq90ecnvqqjwvw97",
        name: "Bitfinex cold wallet",
        kind: "exchange",
        note: "",
    },
    Label { addr: "bc1ql49ydapnjafl5t2cp9zqpjwe6pdgmxy98859v2", name: "Robinhood", kind: "exchange", note: "" },
    Label {
        addr: "1FeexV6bAHb8ybZjqQMjJrcCrHGW9sb6uF",
        name: "Mt. Gox theft (2011), dormant",
        kind: "historic",
        note: "",
    },
];

pub fn label_of(addr: &str) -> Option<&'static Label> {
    LABELS.iter().find(|l| l.addr == addr)
}

pub fn kind_name(kind: &str) -> &'static str {
    match kind {
        "exchange" => "Exchange",
        "custody" => "Custodian or cold storage",
        "historic" => "Historic",
        "mining" => "Miner or mining pool",
        "service" => "Payment service",
        "government" => "Government",
        "fund" => "Fund or company",
        "holder" => "Long-term holder",
        "user" => "Individual or small business",
        _ => "Unknown",
    }
}

/// The kind of script an address is, with what that hints about its age.
pub fn addr_type(a: &str) -> (&'static str, &'static str) {
    let l = a.to_ascii_lowercase();
    if l.starts_with("bc1p") {
        ("Taproot (P2TR)", "Created after the Nov 2021 upgrade.")
    } else if l.starts_with("bc1q") {
        ("Native SegWit (P2WPKH/P2WSH)", "Created after SegWit (2017); common for modern wallets and exchanges.")
    } else if a.starts_with('3') {
        ("Script hash (P2SH)", "Often multisig or wrapped SegWit: typical for custody and exchanges.")
    } else if a.starts_with('1') {
        ("Legacy (P2PKH)", "The original format; old holders and early miners use it.")
    } else {
        ("Unknown format", "")
    }
}

/// Whether `s` looks like a mainnet Bitcoin address (the shape, not the checksum).
pub fn is_btc_address(s: &str) -> bool {
    let s = s.trim();
    let b32 = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit();
    if let Some(rest) = s.strip_prefix("bc1") {
        return (20..=90).contains(&rest.len()) && rest.chars().all(b32);
    }
    let b58 = |c: char| c.is_ascii_alphanumeric() && !"0OIl".contains(c);
    (s.starts_with('1') || s.starts_with('3')) && (26..=41).contains(&s.len()) && s.chars().all(b58)
}

// ----------------------------------------------------------- mempool.space

#[derive(Deserialize, Default)]
struct Stats {
    #[serde(default)]
    funded_txo_sum: f64,
    #[serde(default)]
    spent_txo_sum: f64,
    #[serde(default)]
    spent_txo_count: u64,
    #[serde(default)]
    tx_count: u64,
}

#[derive(Deserialize, Default)]
struct Info {
    #[serde(default)]
    chain_stats: Stats,
    #[serde(default)]
    mempool_stats: Stats,
}

#[derive(Deserialize, Default, Clone)]
pub struct Out {
    #[serde(default)]
    pub scriptpubkey_address: Option<String>,
    #[serde(default)]
    pub value: f64,
}

#[derive(Deserialize, Default, Clone)]
pub struct In {
    #[serde(default)]
    pub is_coinbase: bool,
    #[serde(default)]
    pub prevout: Option<Out>,
}

#[derive(Deserialize, Default, Clone)]
struct Status {
    #[serde(default)]
    block_time: Option<i64>,
}

#[derive(Deserialize, Default, Clone)]
pub struct Tx {
    #[serde(default)]
    pub txid: String,
    #[serde(default)]
    pub vin: Vec<In>,
    #[serde(default)]
    pub vout: Vec<Out>,
    #[serde(default)]
    status: Status,
}

impl Tx {
    #[cfg(test)]
    fn at(mut self, secs: i64) -> Self {
        self.status.block_time = Some(secs);
        self
    }
}

/// What one address's page of transactions and totals add up to.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Counterparty {
    pub addr: String,
    pub label: Option<String>,
    /// Bitcoin this address received from the counterparty (its share of the inputs).
    pub received_btc: f64,
    /// Bitcoin sent to the counterparty.
    pub sent_btc: f64,
    pub transactions: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Verdict {
    pub kind: String,
    pub label: String,
    pub source: Option<String>,
    pub confidence: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Evidence {
    pub weight: u8,
    pub text: String,
}

/// Everything learnt about one address.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Dossier {
    pub address: String,
    pub address_type: String,
    pub balance_btc: f64,
    pub received_btc: f64,
    pub sent_btc: f64,
    pub tx_count: u64,
    /// The whole history was read. When false, only the newest `scanned` transactions were.
    pub complete: bool,
    pub scanned: usize,
    /// The chain shows no spent outputs at all (true whatever was scanned).
    pub never_spent: bool,
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
    pub last_send: Option<i64>,
    pub verdict: Verdict,
    pub evidence: Vec<Evidence>,
    pub counterparties: Vec<Counterparty>,
    /// Addresses spent together with it (probably the same wallet), most often first.
    pub same_wallet: Vec<(String, usize)>,
    pub mined_blocks: usize,
    /// Net bitcoin per month, oldest first (only the scanned transactions).
    pub monthly_flow: Vec<(String, f64)>,
    pub notes: Vec<String>,
}

fn fmt_btc(v: f64) -> String {
    if v >= 1000.0 {
        let n = v.round() as i64;
        let s = n.to_string();
        let mut out = String::new();
        for (i, c) in s.chars().enumerate() {
            if i > 0 && (s.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        format!("{out} BTC")
    } else {
        format!("{:.*} BTC", if v >= 10.0 { 1 } else { 4 }, v)
    }
}

fn year_of(ms: i64) -> i32 {
    chrono::DateTime::from_timestamp_millis(ms).map_or(0, |d| chrono::Datelike::year(&d))
}

/// The dossier, from what was read. Pure, so it can be tested without a network.
fn build(
    addr: &str,
    info: &Info,
    txs: &[Tx],
    complete: bool,
    wallet_name: Option<(String, Option<String>)>,
    now_ms: i64,
) -> Dossier {
    let cs = &info.chain_stats;
    let balance = (cs.funded_txo_sum - cs.spent_txo_sum + info.mempool_stats.funded_txo_sum
        - info.mempool_stats.spent_txo_sum)
        / BTC;
    let never_spent = cs.spent_txo_count == 0 && info.mempool_stats.spent_txo_count == 0;
    let mut cp: HashMap<String, (f64, f64, usize)> = HashMap::new();
    let mut cluster: HashMap<String, usize> = HashMap::new();
    let (mut coinbase, mut max_out, mut sends, mut recvs, mut cj) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut flow: HashMap<String, f64> = HashMap::new();
    let mut times: Vec<i64> = Vec::new();
    let mut send_times: Vec<i64> = Vec::new();
    for t in txs {
        let mine: Vec<&In> = t
            .vin
            .iter()
            .filter(|v| v.prevout.as_ref().and_then(|p| p.scriptpubkey_address.as_deref()) == Some(addr))
            .collect();
        let got: f64 = t.vout.iter().filter(|o| o.scriptpubkey_address.as_deref() == Some(addr)).map(|o| o.value).sum();
        let gave: f64 = mine.iter().map(|v| v.prevout.as_ref().map_or(0.0, |p| p.value)).sum();
        let when = t.status.block_time.map(|s| s * 1000);
        if let Some(w) = when {
            times.push(w);
            let month =
                chrono::DateTime::from_timestamp_millis(w).map(|d| d.format("%Y-%m").to_string()).unwrap_or_default();
            *flow.entry(month).or_default() += (got - gave) / BTC;
        }
        if t.vin.iter().any(|v| v.is_coinbase) && got > 0.0 {
            coinbase += 1;
        }
        if !mine.is_empty() {
            sends += 1;
            if let Some(w) = when {
                send_times.push(w);
            }
            max_out = max_out.max(t.vout.len());
            for o in &t.vout {
                if let Some(a) = o.scriptpubkey_address.as_deref().filter(|a| *a != addr) {
                    let e = cp.entry(a.to_string()).or_default();
                    e.1 += o.value;
                    e.2 += 1;
                }
            }
            // Common-input rule, unless it looks like a CoinJoin: many equal outputs.
            let mut equal: HashMap<u64, usize> = HashMap::new();
            for o in &t.vout {
                *equal.entry(o.value.to_bits()).or_default() += 1;
            }
            let top = equal.values().copied().max().unwrap_or(0);
            if t.vin.len() >= 5 && top >= 5 {
                cj += 1;
            } else {
                let mut seen: Vec<&str> = Vec::new();
                for v in &t.vin {
                    if let Some(a) = v.prevout.as_ref().and_then(|p| p.scriptpubkey_address.as_deref())
                        && a != addr
                        && !seen.contains(&a)
                    {
                        seen.push(a);
                        *cluster.entry(a.to_string()).or_default() += 1;
                    }
                }
            }
        }
        if got > 0.0 {
            recvs += 1;
            // What each sender paid to this address: its share of the inputs.
            let total_in: f64 = t.vin.iter().map(|v| v.prevout.as_ref().map_or(0.0, |p| p.value)).sum::<f64>().max(1.0);
            for v in &t.vin {
                let Some(p) = &v.prevout else { continue };
                if let Some(a) = p.scriptpubkey_address.as_deref().filter(|a| *a != addr) {
                    let e = cp.entry(a.to_string()).or_default();
                    e.0 += got * p.value / total_in;
                    e.2 += 1;
                }
            }
        }
    }

    let own = label_of(addr);
    let mut counter: Vec<Counterparty> = cp
        .into_iter()
        .map(|(a, (r, s, n))| Counterparty {
            label: label_of(&a).map(|l| l.name.to_string()),
            addr: a,
            received_btc: r / BTC,
            sent_btc: s / BTC,
            transactions: n,
        })
        .collect();
    counter.sort_by(|a, b| {
        (b.received_btc + b.sent_btc).total_cmp(&(a.received_btc + a.sent_btc)).then(a.addr.cmp(&b.addr))
    });
    counter.truncate(12);
    let mut same: Vec<(String, usize)> = cluster.into_iter().collect();
    same.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let cluster_named = same.iter().find_map(|(a, n)| label_of(a).map(|l| (l, *n)));
    let touches_exchange = counter.iter().filter_map(|c| label_of(&c.addr)).find(|l| l.kind == "exchange");

    let (type_name, type_note) = addr_type(addr);
    let first = times.iter().min().copied();
    let last_at = times.iter().max().copied();
    let last_send = send_times.iter().max().copied();
    let years = |ms: i64| (now_ms - ms) as f64 / (365.25 * 86_400_000.0);
    let mut score: HashMap<&str, f64> = HashMap::new();
    let mut add = |k: &'static str, v: f64| *score.entry(k).or_default() += v;
    let mut ev: Vec<Evidence> = Vec::new();
    let mut note = |w: u8, t: String| ev.push(Evidence { weight: w, text: t });
    let mut name: Option<String> = None;
    let mut source: Option<String> = None;

    if let Some(l) = own {
        name = Some(l.name.to_string());
        source = Some("Public label".into());
        add(l.kind, 100.0);
        note(
            3,
            format!(
                "Listed as {} in Sontara's label list.{}",
                l.name,
                if l.note.is_empty() { String::new() } else { format!(" {}", l.note) }
            ),
        );
    }
    if let Some((w, id)) = &wallet_name {
        name = name.or_else(|| Some(w.clone()));
        source = source.or_else(|| Some("WalletExplorer".into()));
        let lower = w.to_lowercase();
        let exch = [".com", "bit", "coin", "kraken", "binance", "okx", "huobi", "bybit", "exchange"]
            .iter()
            .any(|k| lower.contains(k));
        add("exchange", if exch { 60.0 } else { 25.0 });
        add("service", 15.0);
        note(
            3,
            format!(
                "WalletExplorer groups this address into the wallet \"{w}\"{}.",
                id.as_ref().map(|i| format!(" ({i})")).unwrap_or_default()
            ),
        );
    }
    if let Some((l, n)) = cluster_named {
        name = name.or_else(|| Some(format!("{} (same wallet)", l.name)));
        source = source.or_else(|| Some("Co-spending".into()));
        add(l.kind, 70.0);
        note(
            3,
            format!(
                "Spent together with {}'s address in {n} transaction{}: one signer controls both.",
                l.name,
                if n > 1 { "s" } else { "" }
            ),
        );
    } else if !same.is_empty() {
        note(
            2,
            format!(
                "{} other address{} spent together with it, so they are probably one wallet (common-input rule).",
                same.len(),
                if same.len() > 1 { "es were" } else { " was" }
            ),
        );
    }
    if cj > 0 {
        note(
            1,
            format!(
                "{cj} transaction{} like a CoinJoin (many equal outputs) and {} not used to link addresses.",
                if cj > 1 { "s look" } else { " looks" },
                if cj > 1 { "were" } else { "was" }
            ),
        );
    }
    if let Some(l) = touches_exchange {
        add("user", 25.0);
        note(2, format!("Deals directly with {}: likely a customer, or a deposit address of that exchange.", l.name));
    }
    if coinbase > 0 {
        add("mining", 80.0);
        note(
            3,
            format!("{coinbase} of its transactions are mining rewards (coinbase): a miner or pool payout address."),
        );
    }
    if max_out >= 40 {
        add("service", 55.0);
        add("exchange", 25.0);
        note(
            3,
            format!(
                "Pays up to {max_out} addresses in a single transaction: batching, which exchanges and payment services do."
            ),
        );
    }
    if cs.tx_count > 3000 {
        add("exchange", 45.0);
        note(2, format!("{} transactions on one address: far beyond personal use.", cs.tx_count));
    }
    // "Never spent" is claimed only from the chain's own count of spent outputs, never from a partial scan.
    let held_long = last_send.is_none_or(|ls| years(ls) > 2.0);
    if balance >= 100.0 && held_long && sends <= 3 {
        add("holder", 60.0);
        let how = match last_send {
            Some(ls) => format!("has not spent since {}", year_of(ls)),
            None if never_spent => "has never spent (the chain shows no spent outputs)".to_string(),
            None if complete => "has never sent coins in its history".to_string(),
            None => format!("did not spend in the {} latest transactions", txs.len()),
        };
        note(2, format!("Holds {} and {how}: a long-term holder or cold storage.", fmt_btc(balance)));
    }
    if type_name.starts_with("Script hash") && balance >= 1000.0 {
        add("custody", 40.0);
        note(
            1,
            "A script-hash address with a large balance: usually multisig, as custodians and exchanges use.".into(),
        );
    }
    if balance < 5.0 && cs.tx_count > 0 && cs.tx_count < 60 && coinbase == 0 {
        add("user", 40.0);
        note(1, "Small balance and a short history: looks like an ordinary wallet.".into());
    }
    if let Some(f) = first.filter(|f| years(*f) > 8.0) {
        note(
            1,
            format!(
                "Active since {}{}: an early adopter's address.",
                year_of(f),
                if complete { "" } else { " or earlier" }
            ),
        );
    }
    if recvs > 0 && sends > 0 && (sends as f64) / ((recvs + sends) as f64).max(1.0) < 0.15 && balance > 10.0 {
        note(1, "Mostly receives and rarely spends: accumulating.".into());
    }
    note(0, format!("{type_name}. {type_note}"));
    ev.sort_by_key(|e| std::cmp::Reverse(e.weight));

    let mut ranked: Vec<(&str, f64)> = score.into_iter().filter(|(_, v)| *v > 0.0).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
    let (kind, top) = ranked.first().copied().unwrap_or(("unknown", 0.0));
    let second = ranked.get(1).map_or(0.0, |r| r.1);
    let confidence =
        if top > 0.0 { (30.0 + (top * 0.55).min(60.0) - second * 0.15).round().clamp(0.0, 95.0) as u32 } else { 0 };
    let verdict = Verdict {
        kind: if top > 0.0 { kind.to_string() } else { "unknown".into() },
        label: name.unwrap_or_else(|| if top > 0.0 { kind_name(kind).to_string() } else { "No identity found".into() }),
        source: source.or_else(|| (top > 0.0).then(|| "Behaviour".to_string())),
        confidence,
    };
    let mut flow: Vec<(String, f64)> = flow.into_iter().collect();
    flow.sort_by(|a, b| a.0.cmp(&b.0));
    let mut notes = Vec::new();
    if !complete {
        notes.push(format!(
            "Only the newest {} of {} transactions were read, so first-seen dates, monthly flow and counterparties cover that part only.",
            txs.len(),
            cs.tx_count
        ));
    }
    Dossier {
        address: addr.to_string(),
        address_type: type_name.to_string(),
        balance_btc: balance,
        received_btc: cs.funded_txo_sum / BTC,
        sent_btc: cs.spent_txo_sum / BTC,
        tx_count: cs.tx_count,
        complete,
        scanned: txs.len(),
        never_spent,
        first_seen: first,
        last_seen: last_at,
        last_send,
        verdict,
        evidence: ev,
        counterparties: counter,
        same_wallet: same.into_iter().take(12).collect(),
        mined_blocks: coinbase,
        monthly_flow: flow,
        notes,
    }
}

async fn get(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    serde_json::from_str(&proxy::fetch(client, url, None).await?)
        .map_err(|_| "the chain source sent something Sontara cannot read".to_string())
}

/// The newest transactions of an address, `max` pages of 25. A page that fails
/// after the first returns what was read, marked incomplete.
async fn pages(client: &reqwest::Client, addr: &str, max: usize) -> Result<(Vec<Tx>, bool), String> {
    let mut out: Vec<Tx> = Vec::new();
    let mut last = String::new();
    for _ in 0..max {
        let url = if last.is_empty() {
            format!("{MS}/address/{addr}/txs")
        } else {
            format!("{MS}/address/{addr}/txs/chain/{last}")
        };
        let part: Result<Vec<Tx>, String> = match get(client, &url).await {
            Ok(v) => serde_json::from_value(v)
                .map_err(|_| "the chain source sent transactions Sontara cannot read".to_string()),
            Err(e) => Err(e),
        };
        let part = match part {
            Ok(p) => p,
            Err(e) if out.is_empty() => return Err(e),
            Err(_) => return Ok((out, false)),
        };
        let n = part.len();
        last = part.last().map(|t| t.txid.clone()).unwrap_or_default();
        out.extend(part);
        if n < PAGE {
            return Ok((out, true));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Ok((out, false))
}

/// Investigates one address. Fails only when the chain source cannot be read
/// at all; a failed later page gives a partial answer with `complete: false`.
pub async fn investigate(client: &reqwest::Client, addr: &str) -> Result<Dossier, String> {
    let addr = addr.trim();
    if !is_btc_address(addr) {
        return Err("that does not look like a Bitcoin address".into());
    }
    let info: Info = serde_json::from_value(get(client, &format!("{MS}/address/{addr}")).await?)
        .map_err(|_| "the chain source sent an address Sontara cannot read".to_string())?;
    let want_pages = if info.chain_stats.tx_count > 200 { 4 } else { 3 };
    let (txs, complete) = match pages(client, addr, want_pages).await {
        Ok(x) => x,
        Err(e) if info.chain_stats.tx_count > 0 => return Err(e),
        Err(_) => (Vec::new(), true),
    };
    // A bonus: WalletExplorer's name for the wallet. The dossier stands without it.
    let wallet = match get(client, &format!("{WE}?address={addr}&caller=sontara")).await {
        Ok(v) if v["found"].as_bool() == Some(true) => {
            v["label"].as_str().map(|l| (l.to_string(), v["wallet_id"].as_str().map(String::from)))
        }
        _ => None,
    };
    let now = chrono::Utc::now().timestamp_millis();
    Ok(build(addr, &info, &txs, complete, wallet, now))
}

/// The labelled addresses with their balances: a rich list that needs no key.
pub async fn curated_rich(client: &reqwest::Client) -> Vec<(&'static Label, f64)> {
    let mut out = Vec::new();
    for l in LABELS {
        if let Ok(v) = get(client, &format!("{MS}/address/{}", l.addr)).await
            && let Ok(i) = serde_json::from_value::<Info>(v)
        {
            let btc = (i.chain_stats.funded_txo_sum - i.chain_stats.spent_txo_sum) / BTC;
            if btc > 0.0 {
                out.push((l, btc));
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: i64 = 1_800_000_000_000; // 2027-01-15

    fn o(addr: &str, sats: f64) -> Out {
        Out { scriptpubkey_address: Some(addr.into()), value: sats }
    }
    fn vin(addr: &str, sats: f64) -> In {
        In { is_coinbase: false, prevout: Some(o(addr, sats)) }
    }
    fn tx(id: &str, vin: Vec<In>, vout: Vec<Out>, secs: i64) -> Tx {
        Tx { txid: id.into(), vin, vout, status: Status { block_time: Some(secs) } }
    }
    fn info(funded: f64, spent: f64, spent_count: u64, txs: u64) -> Info {
        Info {
            chain_stats: Stats {
                funded_txo_sum: funded,
                spent_txo_sum: spent,
                spent_txo_count: spent_count,
                tx_count: txs,
            },
            mempool_stats: Stats::default(),
        }
    }

    #[test]
    fn address_shapes_are_checked() {
        assert!(is_btc_address("1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfNa"));
        assert!(is_btc_address("bc1qgdjqv0av3q56jvd82tkdjpy7gdp9ut8tlqmgrpmv24sq90ecnvqqjwvw97"));
        assert!(is_btc_address("3M219KR5vEneNb47ewrPfWyb5jQ2DjxRP6"));
        for bad in [
            "",
            "hello",
            "0x00000000219ab540356cBB839Cbe05303d7705Fa",
            "1A1zP1eP5QGefi2DMPTfTL5SLmv7DivfN0",
            "bc1QUPPER",
            "'; DROP TABLE",
        ] {
            assert!(!is_btc_address(bad), "{bad}");
        }
        assert!(addr_type("bc1p123").0.starts_with("Taproot"));
        assert!(addr_type("1abc").0.starts_with("Legacy"));
    }

    #[test]
    fn a_labelled_address_is_named_with_the_evidence() {
        let a = "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo";
        let d = build(a, &info(5e12, 1e12, 10, 100), &[], true, None, NOW);
        assert_eq!(d.verdict.label, "Binance cold wallet");
        assert_eq!(d.verdict.kind, "exchange");
        assert_eq!(d.verdict.source.as_deref(), Some("Public label"));
        assert!(d.verdict.confidence >= 60);
        assert_eq!(d.balance_btc, 40_000.0);
        assert!(d.evidence[0].text.contains("label list"));
    }

    #[test]
    fn never_spent_comes_from_the_chain_count_not_from_a_partial_scan() {
        let me = "bc1qexampleexampleexampleexampleexampleexample";
        let recv =
            |i: u32| tx(&format!("t{i}"), vec![vin("1Sender", 2e8)], vec![o(me, 1.9e8)], 1_600_000_000 + i as i64);
        let txs: Vec<Tx> = (0..25).map(recv).collect();
        // 25 of 500 transactions read, and the chain says it spent something: no claim of "never spent".
        let spent = build(me, &info(500.0 * 1e8, 100.0 * 1e8, 4, 500), &txs, false, None, NOW);
        let said: String = spent.evidence.iter().map(|e| e.text.clone()).collect();
        assert!(!said.contains("never spent"), "{said}");
        assert!(!spent.never_spent);
        assert!(!spent.complete);
        assert!(spent.notes[0].contains("newest 25 of 500"));
        // The chain shows no spent outputs at all: that is a fact even from a partial scan.
        let kept = build(me, &info(500.0 * 1e8, 0.0, 0, 500), &txs, false, None, NOW);
        let said: String = kept.evidence.iter().map(|e| e.text.clone()).collect();
        assert!(kept.never_spent);
        assert!(said.contains("has never spent"), "{said}");
        assert_eq!(kept.verdict.kind, "holder");
    }

    #[test]
    fn a_holder_that_spent_long_ago_says_since_when() {
        let me = "1HolderHolderHolderHolderHolderHo";
        let sent = tx("s", vec![vin(me, 10e8)], vec![o("1Other", 9.9e8)], 1_400_000_000); // 2014
        let recv = tx("r", vec![vin("1Else", 300e8)], vec![o(me, 300e8)], 1_500_000_000);
        let d = build(me, &info(310e8, 10e8, 1, 2), &[recv, sent], true, None, NOW);
        let said: String = d.evidence.iter().map(|e| e.text.clone()).collect();
        assert!(said.contains("has not spent since 2014"), "{said}");
        assert_eq!(d.last_send, Some(1_400_000_000_000));
        assert_eq!(d.verdict.kind, "holder");
    }

    #[test]
    fn counterparty_amounts_are_what_was_actually_paid_to_the_address() {
        let me = "1MeMeMeMeMeMeMeMeMeMeMeMeMeMeMeMe";
        // Alice put in 8 BTC and Bob 2; 10 BTC went out, 1 BTC of it to me. Alice paid 0.8, Bob 0.2.
        let t = tx("t", vec![vin("1Alice", 8e8), vin("1Bob", 2e8)], vec![o(me, 1e8), o("1Shop", 8.9e8)], 1_600_000_000);
        let d = build(me, &info(1e8, 0.0, 0, 1), &[t], true, None, NOW);
        let alice = d.counterparties.iter().find(|c| c.addr == "1Alice").unwrap();
        let bob = d.counterparties.iter().find(|c| c.addr == "1Bob").unwrap();
        assert!((alice.received_btc - 0.8).abs() < 1e-9, "{}", alice.received_btc);
        assert!((bob.received_btc - 0.2).abs() < 1e-9);
        assert!(d.counterparties.iter().all(|c| c.addr != "1Shop"), "a receiver of other people's coins is not mine");
    }

    #[test]
    fn what_it_sent_is_what_each_recipient_got() {
        let me = "1MeMeMeMeMeMeMeMeMeMeMeMeMeMeMeMe";
        let t = tx("t", vec![vin(me, 10e8)], vec![o("1Shop", 6e8), o("1Friend", 3e8), o(me, 0.9e8)], 1_600_000_000);
        let d = build(me, &info(10e8, 10e8, 1, 2), &[t], true, None, NOW);
        let shop = d.counterparties.iter().find(|c| c.addr == "1Shop").unwrap();
        assert!((shop.sent_btc - 6.0).abs() < 1e-9);
        assert!(d.counterparties.iter().all(|c| c.addr != me));
        assert!((d.monthly_flow[0].1 + 9.1).abs() < 1e-9, "net of change: {:?}", d.monthly_flow);
    }

    #[test]
    fn co_spent_addresses_are_one_wallet_but_coinjoins_are_not_used() {
        let me = "1MeMeMeMeMeMeMeMeMeMeMeMeMeMeMeMe";
        let t1 = tx("a", vec![vin(me, 1e8), vin("1Twin", 1e8)], vec![o("1X", 1.9e8)], 1_600_000_000);
        let join_in: Vec<In> =
            std::iter::once(vin(me, 1e8)).chain((0..5).map(|i| vin(&format!("1Join{i}"), 1e8))).collect();
        let join_out: Vec<Out> = (0..6).map(|i| o(&format!("1Out{i}"), 0.99e8)).collect();
        let t2 = tx("b", join_in, join_out, 1_600_000_100);
        let d = build(me, &info(2e8, 2e8, 2, 2), &[t1, t2], true, None, NOW);
        assert_eq!(d.same_wallet, vec![("1Twin".to_string(), 1)]);
        let said: String = d.evidence.iter().map(|e| e.text.clone()).collect();
        assert!(said.contains("CoinJoin"), "{said}");
        assert!(said.contains("probably one wallet"));
    }

    #[test]
    fn a_wallet_label_from_walletexplorer_is_used() {
        let me = "1MeMeMeMeMeMeMeMeMeMeMeMeMeMeMeMe";
        let d = build(me, &info(1e8, 1e8, 1, 2), &[], true, Some(("Kraken.com".into(), Some("0123".into()))), NOW);
        assert_eq!(d.verdict.label, "Kraken.com");
        assert_eq!(d.verdict.kind, "exchange");
        assert_eq!(d.verdict.source.as_deref(), Some("WalletExplorer"));
    }

    #[test]
    fn a_blank_address_is_unknown_not_guessed() {
        let d = build("1MeMeMeMeMeMeMeMeMeMeMeMeMeMeMeMe", &info(0.0, 0.0, 0, 0), &[], true, None, NOW);
        assert_eq!(d.verdict.kind, "unknown");
        assert_eq!(d.verdict.confidence, 0);
        assert_eq!(d.verdict.label, "No identity found");
    }

    #[test]
    fn mempool_json_is_read() {
        let v = json!([{"txid": "abc", "vin": [{"is_coinbase": false, "prevout": {"scriptpubkey_address": "1A", "value": 5}}],
            "vout": [{"scriptpubkey_address": "1B", "value": 4}, {"value": 1}], "status": {"block_time": 1600000000}}]);
        let t: Vec<Tx> = serde_json::from_value(v).unwrap();
        assert_eq!(t[0].vout.len(), 2);
        assert_eq!(t[0].vout[1].scriptpubkey_address, None);
        assert_eq!(t[0].clone().at(7).status.block_time, Some(7));
    }

    #[test]
    fn btc_amounts_read_well() {
        assert_eq!(fmt_btc(12_345.6), "12,346 BTC");
        assert_eq!(fmt_btc(15.04), "15.0 BTC");
        assert_eq!(fmt_btc(0.5), "0.5000 BTC");
    }
}
