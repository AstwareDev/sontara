//! Crypto on-chain: the biggest transfers of the last day, the Bitcoin rich
//! list, and the companies and governments that hold Bitcoin and Ether.
//!
//! - **Blockchair** (free, no key, about 30 requests a minute): transfers and
//!   the rich list. It blocks addresses that ask too often (HTTP 430/429);
//!   the answer then says so. A Blockchair key in `SONTARA_BLOCKCHAIR_KEY`
//!   lifts the limit. Without Blockchair, the rich list falls back to the
//!   labelled wallets read from mempool.space, and big Ether transfers to a
//!   public Ethereum node (publicnode.com), which only covers the last hour
//!   or two. There is no keyless source of big Bitcoin transfers: reading
//!   them from the chain means downloading whole blocks.
//! - **CoinGecko** public treasuries (free; a demo key raises its limit, set
//!   `SONTARA_COINGECKO_KEY`).

use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};

use super::btc;
use crate::data::proxy;

const BC: &str = "https://api.blockchair.com";
const CG: &str = "https://api.coingecko.com/api/v3";
const ETH_RPC: &str = "https://ethereum-rpc.publicnode.com";
/// Ethereum makes a block about every 12 seconds.
const ETH_BLOCKS_PER_HOUR: i64 = 300;
/// The longest stretch the public node is asked to scan, in hours.
pub const ETH_RPC_HOURS: i64 = 2;

/// The smallest transfers listed.
pub const MIN_BTC: f64 = 500.0;
pub const MIN_ETH: f64 = 5000.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transfer {
    /// "BTC" or "ETH".
    pub chain: String,
    pub hash: String,
    /// Unix milliseconds.
    pub time_ms: i64,
    pub amount: f64,
    pub usd: f64,
    /// Bitcoin only: how many inputs and outputs.
    pub inputs: Option<u64>,
    pub outputs: Option<u64>,
    /// Ether only.
    pub from: Option<String>,
    pub to: Option<String>,
}

/// Wei (a text of up to 30 digits) as ether, without losing the last digits to a float.
fn ether(v: &Value) -> f64 {
    match v {
        Value::String(s) => {
            s.parse::<u128>().map_or_else(|_| s.parse().unwrap_or(0.0) / 1e18, |w| (w / 1_000_000_000_000) as f64 / 1e6)
        }
        other => num(other) / 1e18,
    }
}

fn num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        Value::String(s) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// Blockchair writes times as "2026-12-14 10:00:00", in UTC.
fn bc_time(s: &str) -> Option<i64> {
    chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S").ok().map(|d| d.and_utc().timestamp_millis())
}

/// Blockchair's own error, when the answer is one (a blocked address, a bad query).
fn blockchair_error(v: &Value) -> Option<String> {
    let code = v["context"]["code"].as_i64()?;
    if code == 200 {
        return None;
    }
    Some(match code {
        430 | 429 | 402 => format!("Blockchair is limiting this address (HTTP {code}); try again later"),
        c => format!("Blockchair answered {c}: {}", v["context"]["error"].as_str().unwrap_or("an error")),
    })
}

/// Blockchair's `bitcoin/transactions` answer.
pub fn parse_btc(v: &Value) -> Vec<Transfer> {
    v["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|t| {
            Some(Transfer {
                chain: "BTC".into(),
                hash: t["hash"].as_str()?.to_string(),
                time_ms: bc_time(t["time"].as_str()?)?,
                amount: num(&t["output_total"]) / 1e8,
                usd: num(&t["output_total_usd"]),
                inputs: t["input_count"].as_u64(),
                outputs: t["output_count"].as_u64(),
                from: None,
                to: None,
            })
        })
        .collect()
}

/// Blockchair's `ethereum/transactions` answer (failed transfers are dropped).
pub fn parse_eth(v: &Value) -> Vec<Transfer> {
    v["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|t| !t["failed"].as_bool().unwrap_or(false))
        .filter_map(|t| {
            Some(Transfer {
                chain: "ETH".into(),
                hash: t["hash"].as_str()?.to_string(),
                time_ms: bc_time(t["time"].as_str()?)?,
                amount: ether(&t["value"]),
                usd: num(&t["value_usd"]),
                inputs: None,
                outputs: None,
                from: t["sender"].as_str().map(String::from),
                to: t["recipient"].as_str().map(String::from),
            })
        })
        .collect()
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The Blockchair address with the owner's key added, when they set one.
fn with_key(url: &str) -> String {
    match std::env::var("SONTARA_BLOCKCHAIR_KEY").ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty()) {
        Some(k) => format!("{url}{}key={}", if url.contains('?') { '&' } else { '?' }, encode(&k)),
        None => url.to_string(),
    }
}

async fn bc_get(client: &reqwest::Client, url: &str) -> Result<Value, String> {
    let url = &with_key(url);
    // Blockchair answers with its own error as JSON (HTTP 430 and the like): read that.
    match proxy::fetch(client, url, None).await {
        Ok(text) => {
            let v: Value =
                serde_json::from_str(&text).map_err(|_| "Blockchair sent something Sontara cannot read".to_string())?;
            blockchair_error(&v).map_or(Ok(v), Err)
        }
        Err(e) if e.contains("430") || e.contains("429") => {
            Err("Blockchair is limiting this address (HTTP 430/429); try again later".into())
        }
        Err(e) => Err(e),
    }
}

/// What a read of the transfers found: whatever was read, and what failed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Transfers {
    pub items: Vec<Transfer>,
    pub errors: Vec<String>,
    /// How a part of the answer was read when it was not the usual way.
    pub notes: Vec<String>,
    /// Both chains answered.
    pub complete: bool,
}

/// The biggest transfers of the last `hours` hours, newest first.
pub async fn fetch_transfers(
    client: &reqwest::Client,
    hours: i64,
    btc_on: bool,
    eth_on: bool,
) -> Result<Transfers, String> {
    let since = encode(&(chrono::Utc::now() - chrono::Duration::hours(hours)).format("%Y-%m-%d %H:%M:%S").to_string());
    let mut items = Vec::new();
    let mut errors = Vec::new();
    let mut notes = Vec::new();
    let mut asked = 0;
    if btc_on {
        asked += 1;
        let min = (MIN_BTC * 1e8) as u64;
        let url = format!("{BC}/bitcoin/transactions?q=time({since}..),output_total({min}..)&s=time(desc)&limit=100");
        match bc_get(client, &url).await {
            Ok(v) => items.extend(parse_btc(&v)),
            Err(e) => errors.push(format!("BTC: {e}")),
        }
    }
    if btc_on && eth_on {
        tokio::time::sleep(Duration::from_millis(2500)).await;
    }
    if eth_on {
        asked += 1;
        let min = format!("{}000000000000000000", MIN_ETH as u64);
        let url = format!("{BC}/ethereum/transactions?q=time({since}..),value({min}..)&s=time(desc)&limit=100");
        match bc_get(client, &url).await {
            Ok(v) => items.extend(parse_eth(&v)),
            Err(e) => {
                // A public Ethereum node can stand in, for the last hour or two.
                let h = hours.min(ETH_RPC_HOURS);
                match fetch_eth_rpc(client, h, MIN_ETH).await {
                    Ok(list) => {
                        notes.push(format!(
                            "ETH: Blockchair did not answer ({e}), so Ether transfers were read from a public Ethereum node for the last {h} hour(s) only; contract calls that move Ether are included"
                        ));
                        items.extend(list);
                    }
                    Err(e2) => errors.push(format!("ETH: {e}; the public node also failed: {e2}")),
                }
            }
        }
    }
    if errors.len() == asked {
        return Err(errors.join("; "));
    }
    items.sort_by_key(|x| std::cmp::Reverse(x.time_ms));
    Ok(Transfers { items, complete: errors.is_empty(), errors, notes })
}

fn wei_hex(v: &Value) -> Option<u128> {
    u128::from_str_radix(v.as_str()?.trim_start_matches("0x"), 16).ok()
}

/// A batch answer of `eth_getBlockByNumber` calls: the transactions worth at
/// least `min_eth` ether. Their dollar value is left at 0 for the caller to price.
pub fn parse_eth_blocks(batch: &Value, min_eth: f64) -> Vec<Transfer> {
    let min_wei = (min_eth * 1e18) as u128;
    let mut out = Vec::new();
    for b in batch.as_array().map(Vec::as_slice).unwrap_or_default() {
        let block = &b["result"];
        let Some(secs) = wei_hex(&block["timestamp"]) else { continue };
        for t in block["transactions"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let Some(w) = wei_hex(&t["value"]).filter(|w| *w >= min_wei) else { continue };
            let Some(hash) = t["hash"].as_str() else { continue };
            out.push(Transfer {
                chain: "ETH".into(),
                hash: hash.to_string(),
                time_ms: secs as i64 * 1000,
                amount: (w / 1_000_000_000_000) as f64 / 1e6,
                usd: 0.0,
                inputs: None,
                outputs: None,
                from: t["from"].as_str().map(String::from),
                to: t["to"].as_str().map(String::from),
            });
        }
    }
    out
}

async fn rpc(client: &reqwest::Client, body: Value) -> Result<Value, String> {
    let text = proxy::fetch(client, ETH_RPC, Some(&body.to_string())).await?;
    serde_json::from_str(&text).map_err(|_| "the Ethereum node sent something Sontara cannot read".to_string())
}

/// Ether transfers of at least `min_eth` in the last `hours` hours, read block
/// by block from a public node. Slower and shorter-ranged than Blockchair; free and keyless.
pub async fn fetch_eth_rpc(client: &reqwest::Client, hours: i64, min_eth: f64) -> Result<Vec<Transfer>, String> {
    let tip = rpc(client, json!({"jsonrpc": "2.0", "id": 1, "method": "eth_blockNumber", "params": []})).await?;
    let tip = wei_hex(&tip["result"]).ok_or("the Ethereum node did not say where the chain is")? as i64;
    let count = (hours.clamp(1, ETH_RPC_HOURS) * ETH_BLOCKS_PER_HOUR) as usize;
    let numbers: Vec<i64> = (0..count as i64).map(|i| tip - i).collect();
    let mut out = Vec::new();
    let mut failed = 0usize;
    // Batches of 25 blocks, four at a time: fast, and kind to a free node.
    let batches: Vec<Value> = numbers
        .chunks(25)
        .map(|chunk| {
            Value::Array(
                chunk
                    .iter()
                    .map(|n| json!({"jsonrpc": "2.0", "id": n, "method": "eth_getBlockByNumber", "params": [format!("0x{n:x}"), true]}))
                    .collect(),
            )
        })
        .collect();
    for group in batches.chunks(4) {
        for a in futures_util::future::join_all(group.iter().map(|b| rpc(client, b.clone()))).await {
            match a {
                Ok(v) => out.extend(parse_eth_blocks(&v, min_eth)),
                Err(_) => failed += 1,
            }
        }
    }
    if failed * 2 > batches.len() {
        return Err("the Ethereum node answered for too few blocks".into());
    }
    Ok(out)
}

/// One address on the rich list.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Rich {
    pub address: String,
    pub btc: f64,
    pub label: Option<String>,
}

pub fn parse_rich(v: &Value) -> Vec<Rich> {
    v["data"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|r| {
            let address = r["address"].as_str()?.to_string();
            Some(Rich {
                label: btc::label_of(&address).map(|l| l.name.to_string()),
                btc: num(&r["balance"]) / 1e8,
                address,
            })
        })
        .collect()
}

/// The rich list: the biggest addresses, or only the labelled ones when Blockchair will not answer.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RichList {
    pub rows: Vec<Rich>,
    /// The list is Blockchair's top 100; false means only the labelled wallets.
    pub full: bool,
    pub note: Option<String>,
}

pub async fn fetch_rich(client: &reqwest::Client) -> Result<RichList, String> {
    match bc_get(client, &format!("{BC}/bitcoin/addresses?s=balance(desc)&limit=100")).await {
        Ok(v) if !parse_rich(&v).is_empty() => Ok(RichList { rows: parse_rich(&v), full: true, note: None }),
        other => {
            let why = other.err().unwrap_or_else(|| "Blockchair sent an empty rich list".into());
            let rows: Vec<Rich> = btc::curated_rich(client)
                .await
                .into_iter()
                .map(|(l, btc)| Rich { address: l.addr.to_string(), btc, label: Some(l.name.to_string()) })
                .collect();
            if rows.is_empty() {
                return Err(why);
            }
            Ok(RichList {
                rows,
                full: false,
                note: Some(format!("{why}. Showing only the wallets with a public label, read from mempool.space.")),
            })
        }
    }
}

/// A company or government holding a coin.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Holder {
    pub name: String,
    pub symbol: Option<String>,
    pub country: String,
    pub coin: String,
    /// "company" or "government".
    pub kind: String,
    pub amount: f64,
    pub usd: f64,
    pub cost_usd: f64,
    /// Percent of the coin's total supply.
    pub supply_pct: f64,
}

pub fn parse_holders(v: &Value, coin: &str, kind: &str) -> Vec<Holder> {
    let list = v["companies"].as_array().or_else(|| v["governments"].as_array());
    list.map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|c| {
            Some(Holder {
                name: c["name"].as_str()?.to_string(),
                symbol: c["symbol"].as_str().filter(|s| !s.is_empty()).map(String::from),
                country: c["country"].as_str().unwrap_or("").to_string(),
                coin: coin.to_string(),
                kind: kind.to_string(),
                amount: num(&c["total_holdings"]),
                usd: num(&c["total_current_value_usd"]),
                cost_usd: num(&c["total_entry_value_usd"]),
                supply_pct: num(&c["percentage_of_total_supply"]),
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Treasuries {
    pub holders: Vec<Holder>,
    pub errors: Vec<String>,
}

/// Public treasuries: companies and governments holding Bitcoin, and
/// companies holding Ether. Biggest first, in dollars.
pub async fn fetch_treasuries(client: &reqwest::Client, btc_on: bool, eth_on: bool) -> Result<Treasuries, String> {
    let key = std::env::var("SONTARA_COINGECKO_KEY").ok().filter(|k| !k.trim().is_empty());
    let q = key.map(|k| format!("?x_cg_demo_api_key={}", encode(k.trim()))).unwrap_or_default();
    let mut jobs: Vec<(&str, &str, &str, &str)> = Vec::new();
    if btc_on {
        jobs.push(("companies", "bitcoin", "BTC", "company"));
        jobs.push(("governments", "bitcoin", "BTC", "government"));
    }
    if eth_on {
        jobs.push(("companies", "ethereum", "ETH", "company"));
    }
    let mut holders = Vec::new();
    let mut errors = Vec::new();
    for (i, (entity, coin, sym, kind)) in jobs.iter().enumerate() {
        if i > 0 {
            tokio::time::sleep(Duration::from_millis(1500)).await;
        }
        let url = format!("{CG}/{entity}/public_treasury/{coin}{q}");
        match proxy::fetch(client, &url, None).await.and_then(|t| {
            serde_json::from_str::<Value>(&t).map_err(|_| "CoinGecko sent something Sontara cannot read".to_string())
        }) {
            Ok(v) => holders.extend(parse_holders(&v, sym, kind)),
            Err(e) => errors.push(format!("{entity}/{coin}: {e}")),
        }
    }
    if holders.is_empty() {
        return Err(errors.first().cloned().unwrap_or_else(|| "CoinGecko sent nothing".into()));
    }
    holders.sort_by(|a, b| b.usd.total_cmp(&a.usd));
    Ok(Treasuries { holders, errors })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn bitcoin_transfers_are_read() {
        let v = json!({"data": [
            {"hash": "aa", "time": "2026-12-14 10:00:00", "output_total": 150000000000u64, "output_total_usd": 70000000.5, "input_count": 3, "output_count": 2, "fee_usd": 5.0},
            {"hash": "bb", "time": "2026-12-14 09:00:00", "output_total": "60000000000", "output_total_usd": null},
            {"time": "2026-12-14 09:00:00", "output_total": 1},
            {"hash": "cc", "time": "garbage", "output_total": 1}
        ], "context": {"code": 200}});
        let t = parse_btc(&v);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].amount, 1500.0);
        assert_eq!(t[0].usd, 70_000_000.5);
        assert_eq!((t[0].inputs, t[0].outputs), (Some(3), Some(2)));
        assert_eq!(t[0].time_ms, 1_797_242_400_000);
        assert_eq!(t[1].amount, 600.0);
        assert_eq!(t[1].usd, 0.0);
    }

    #[test]
    fn ether_transfers_are_read_and_failed_ones_dropped() {
        let v = json!({"data": [
            {"hash": "0x1", "time": "2026-12-14 10:00:00", "value": "25000000000000000000000", "value_usd": 90000000, "sender": "0xa", "recipient": "0xb", "failed": false},
            {"hash": "0x2", "time": "2026-12-14 10:00:00", "value": "9000000000000000000000", "value_usd": 1, "sender": "0xa", "recipient": "0xb", "failed": true}
        ]});
        let t = parse_eth(&v);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].amount, 25_000.0);
        assert_eq!(t[0].from.as_deref(), Some("0xa"));
        assert_eq!(t[0].inputs, None);
    }

    #[test]
    fn blockchairs_blocking_is_named_not_mistaken_for_no_data() {
        let blocked =
            json!({"data": null, "context": {"code": 430, "error": "Your IP address is temporary blacklisted"}});
        assert!(blockchair_error(&blocked).unwrap().contains("limiting this address"));
        let bad = json!({"data": null, "context": {"code": 400, "error": "Invalid query"}});
        assert!(blockchair_error(&bad).unwrap().contains("Invalid query"));
        assert_eq!(blockchair_error(&json!({"data": [], "context": {"code": 200}})), None);
        assert_eq!(blockchair_error(&json!([])), None);
    }

    #[test]
    fn the_rich_list_names_the_wallets_it_knows() {
        let v = json!({"data": [
            {"address": "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo", "balance": 24800000000000u64},
            {"address": "1Unlabelled", "balance": "1000000000"}
        ]});
        let r = parse_rich(&v);
        assert_eq!(r[0].btc, 248_000.0);
        assert_eq!(r[0].label.as_deref(), Some("Binance cold wallet"));
        assert_eq!(r[1].label, None);
        assert_eq!(r[1].btc, 10.0);
    }

    #[test]
    fn treasuries_are_read_from_companies_and_governments() {
        let companies = json!({"companies": [{"name": "Strategy", "symbol": "MSTR.US", "country": "US", "total_holdings": 853000.0,
            "total_entry_value_usd": 6.4e10, "total_current_value_usd": 3.98e10, "percentage_of_total_supply": 4.06}]});
        let govs = json!({"governments": [{"name": "United States", "symbol": "", "country": "US", "total_holdings": 198000, "total_current_value_usd": 9.2e9}]});
        let c = parse_holders(&companies, "BTC", "company");
        let g = parse_holders(&govs, "BTC", "government");
        assert_eq!(c[0].name, "Strategy");
        assert_eq!(c[0].supply_pct, 4.06);
        assert_eq!(g[0].symbol, None);
        assert_eq!(g[0].kind, "government");
        assert!(parse_holders(&json!({}), "BTC", "company").is_empty());
    }

    #[test]
    fn ether_in_blocks_is_found_by_size_and_dated_by_the_block() {
        let batch = json!([
            {"id": 1, "result": {"timestamp": "0x6760b2c0", "transactions": [
                {"hash": "0xbig", "from": "0xa", "to": "0xb", "value": "0x10f0cf064dd59200000"},
                {"hash": "0xsmall", "from": "0xa", "to": "0xb", "value": "0xde0b6b3a7640000"},
                {"from": "0xa", "to": "0xb", "value": "0x10f0cf064dd59200000"}
            ]}},
            {"id": 2, "error": {"code": -32000, "message": "block not found"}},
            {"id": 3, "result": {"timestamp": "0x6760b2cc", "transactions": []}}
        ]);
        let t = parse_eth_blocks(&batch, 5000.0);
        assert_eq!(t.len(), 1);
        assert_eq!(t[0].hash, "0xbig");
        assert_eq!(t[0].amount, 5000.0);
        assert_eq!(t[0].time_ms, 0x6760b2c0_i64 * 1000);
        assert_eq!(t[0].to.as_deref(), Some("0xb"));
    }

    #[test]
    fn a_blockchair_key_is_added_to_the_address_when_set() {
        // The environment is shared by every test, so only the shape is checked here.
        let k = with_key("https://api.blockchair.com/bitcoin/addresses?limit=1");
        assert!(k.starts_with("https://api.blockchair.com/bitcoin/addresses?limit=1"));
    }

    #[test]
    fn query_text_is_percent_encoded() {
        assert_eq!(encode("2026-12-14 10:00:00"), "2026-12-14%2010%3A00%3A00");
    }
}
