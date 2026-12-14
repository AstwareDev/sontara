//! Hyperliquid whales: the biggest and most profitable accounts, what they
//! hold, and how their longs and shorts changed over the last days.
//!
//! Hyperliquid publishes every account's performance and positions, free and
//! without a key. Three things are read:
//!
//! - the daily leaderboard file (about 40 MB): account value and profit over
//!   a day, a week, a month and all time, for every account;
//! - `clearinghouseState`: one account's open positions;
//! - `userFillsByTime`: one account's trades. Each trade carries the position
//!   the account had before it, so walking the trades rebuilds the position
//!   hour by hour.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::data::proxy;

const INFO: &str = "https://api.hyperliquid.xyz/info";
const BOARD: &str = "https://stats-data.hyperliquid.xyz/Mainnet/leaderboard";
/// Rows kept per ranking when the file is trimmed.
const TOP: usize = 150;
/// The smallest trade worth listing as a whale move, in dollars.
pub const MIN_MOVE: f64 = 50_000.0;

/// A number the API writes as text ("1234.5") or as a number.
#[derive(Deserialize, Default, Clone)]
#[serde(untagged)]
enum Flex {
    S(String),
    F(f64),
    #[default]
    Null,
}

impl Flex {
    fn get(&self) -> f64 {
        match self {
            Flex::S(s) => s.parse().unwrap_or(0.0),
            Flex::F(f) => *f,
            Flex::Null => 0.0,
        }
    }
}

#[derive(Deserialize, Default)]
struct Perf {
    #[serde(default)]
    pnl: Flex,
    #[serde(default)]
    roi: Flex,
    #[serde(default)]
    vlm: Flex,
}

#[derive(Deserialize)]
struct RawRow {
    #[serde(rename = "ethAddress", default)]
    addr: String,
    #[serde(rename = "displayName", default)]
    name: Option<String>,
    #[serde(rename = "accountValue", default)]
    value: Flex,
    #[serde(rename = "windowPerformances", default)]
    perf: Vec<(String, Perf)>,
}

#[derive(Deserialize)]
struct RawBoard {
    #[serde(rename = "leaderboardRows", default)]
    rows: Vec<RawRow>,
}

/// One account on the leaderboard.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Whale {
    pub addr: String,
    pub name: Option<String>,
    pub value: f64,
    pub day: f64,
    pub week: f64,
    pub month: f64,
    pub all: f64,
    pub roi_month: f64,
    pub roi_all: f64,
    pub volume_month: f64,
}

/// A profit window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Day,
    Week,
    Month,
    All,
}

impl Window {
    pub fn parse(s: &str) -> Option<Window> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "day" | "24h" | "1d" => Window::Day,
            "week" | "7d" => Window::Week,
            "month" | "30d" => Window::Month,
            "all" | "alltime" | "all_time" | "all-time" => Window::All,
            _ => return None,
        })
    }

    pub fn label(self) -> &'static str {
        match self {
            Window::Day => "24 hours",
            Window::Week => "7 days",
            Window::Month => "30 days",
            Window::All => "all time",
        }
    }
}

impl Whale {
    pub fn pnl(&self, w: Window) -> f64 {
        match w {
            Window::Day => self.day,
            Window::Week => self.week,
            Window::Month => self.month,
            Window::All => self.all,
        }
    }
}

/// The leaderboard, trimmed to the top accounts by size and by profit over each window.
pub fn parse_board(body: &str) -> Result<Vec<Whale>, String> {
    let raw: RawBoard =
        serde_json::from_str(body).map_err(|_| "Hyperliquid sent a leaderboard Sontara cannot read".to_string())?;
    let mut rows: Vec<Whale> = raw
        .rows
        .into_iter()
        .filter(|r| r.addr.starts_with("0x"))
        .map(|r| {
            let p = |k: &str| r.perf.iter().find(|(n, _)| n == k).map(|(_, v)| v);
            let pnl = |k| p(k).map_or(0.0, |v| v.pnl.get());
            Whale {
                addr: r.addr.to_lowercase(),
                name: r.name.filter(|n| !n.trim().is_empty()),
                value: r.value.get(),
                day: pnl("day"),
                week: pnl("week"),
                month: pnl("month"),
                all: pnl("allTime"),
                roi_month: p("month").map_or(0.0, |v| v.roi.get()),
                roi_all: p("allTime").map_or(0.0, |v| v.roi.get()),
                volume_month: p("month").map_or(0.0, |v| v.vlm.get()),
            }
        })
        .collect();
    if rows.is_empty() {
        return Err("Hyperliquid sent an empty leaderboard".into());
    }
    let mut keep: HashSet<String> = HashSet::new();
    let mut top = |score: &dyn Fn(&Whale) -> f64| {
        let mut v: Vec<&Whale> = rows.iter().collect();
        v.sort_by(|a, b| score(b).total_cmp(&score(a)));
        keep.extend(v.into_iter().take(TOP).map(|w| w.addr.clone()));
    };
    top(&|w| w.value);
    for win in [Window::Day, Window::Week, Window::Month, Window::All] {
        top(&move |w| w.pnl(win));
    }
    rows.retain(|w| keep.contains(&w.addr));
    Ok(rows)
}

pub async fn fetch_board(client: &reqwest::Client) -> Result<Vec<Whale>, String> {
    parse_board(&proxy::fetch(client, BOARD, None).await?)
}

/// One open position.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Position {
    pub coin: String,
    /// Positive long, negative short, in coins.
    pub size: f64,
    pub value: f64,
    pub entry: f64,
    pub liquidation: Option<f64>,
    pub unrealized_pnl: f64,
    pub leverage: Option<f64>,
}

impl Position {
    pub fn long(&self) -> bool {
        self.size > 0.0
    }
}

/// What an account holds now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Book {
    pub equity: f64,
    pub positions: Vec<Position>,
}

pub fn parse_positions(body: &str) -> Result<Book, String> {
    let v: Value =
        serde_json::from_str(body).map_err(|_| "Hyperliquid sent positions Sontara cannot read".to_string())?;
    let n = |x: &Value| match x {
        Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    let mut positions: Vec<Position> = v["assetPositions"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|a| {
            let p = &a["position"];
            let coin = p["coin"].as_str()?.to_string();
            let size = n(&p["szi"]);
            (size != 0.0).then(|| Position {
                coin,
                size,
                value: n(&p["positionValue"]).abs(),
                entry: n(&p["entryPx"]),
                liquidation: p["liquidationPx"]
                    .as_str()
                    .and_then(|s| s.parse().ok())
                    .or_else(|| p["liquidationPx"].as_f64()),
                unrealized_pnl: n(&p["unrealizedPnl"]),
                leverage: p["leverage"]["value"].as_f64().filter(|l| *l > 0.0),
            })
        })
        .collect();
    positions.sort_by(|a, b| b.value.total_cmp(&a.value));
    Ok(Book { equity: n(&v["marginSummary"]["accountValue"]), positions })
}

async fn post(client: &reqwest::Client, body: Value) -> Result<String, String> {
    proxy::fetch(client, INFO, Some(&body.to_string())).await
}

pub async fn fetch_positions(client: &reqwest::Client, addr: &str) -> Result<Book, String> {
    parse_positions(&post(client, json!({"type": "clearinghouseState", "user": addr})).await?)
}

/// Mid prices by coin (perpetuals only).
pub async fn fetch_mids(client: &reqwest::Client) -> Result<HashMap<String, f64>, String> {
    let v: Value = serde_json::from_str(&post(client, json!({"type": "allMids"})).await?)
        .map_err(|_| "Hyperliquid sent prices Sontara cannot read".to_string())?;
    let mids: HashMap<String, f64> = v
        .as_object()
        .map(|m| {
            m.iter()
                .filter(|(k, _)| !k.starts_with('@') && !k.starts_with('#'))
                .filter_map(|(k, x)| Some((k.clone(), x.as_str()?.parse().ok()?)))
                .collect()
        })
        .unwrap_or_default();
    if mids.contains_key("BTC") { Ok(mids) } else { Err("no BTC price from Hyperliquid".into()) }
}

/// One trade (a fill).
#[derive(Debug, Clone, PartialEq)]
pub struct Fill {
    pub coin: String,
    pub time_ms: i64,
    pub px: f64,
    pub sz: f64,
    /// true for a buy.
    pub buy: bool,
    pub start_position: f64,
    pub closed_pnl: f64,
    pub order: i64,
    pub dir: String,
    pub liquidation: bool,
}

pub fn parse_fills(body: &str) -> Result<Vec<Fill>, String> {
    let v: Value = serde_json::from_str(body).map_err(|_| "Hyperliquid sent trades Sontara cannot read".to_string())?;
    let n = |x: &Value| match x {
        Value::String(s) => s.parse::<f64>().unwrap_or(0.0),
        Value::Number(n) => n.as_f64().unwrap_or(0.0),
        _ => 0.0,
    };
    Ok(v.as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|f| {
            let coin = f["coin"].as_str()?;
            // Spot pairs are "@107"; only perpetuals count here.
            if coin.starts_with('@') || coin.contains('/') {
                return None;
            }
            Some(Fill {
                coin: coin.to_string(),
                time_ms: f["time"].as_i64()?,
                px: n(&f["px"]),
                sz: n(&f["sz"]),
                buy: f["side"].as_str() == Some("B"),
                start_position: n(&f["startPosition"]),
                closed_pnl: n(&f["closedPnl"]),
                order: f["oid"].as_i64().unwrap_or(0),
                dir: f["dir"].as_str().unwrap_or("").to_string(),
                liquidation: !f["liquidation"].is_null(),
            })
        })
        .collect())
}

/// An account's trades since `start_ms`, up to `pages` pages of 2000.
pub async fn fetch_fills(
    client: &reqwest::Client,
    addr: &str,
    start_ms: i64,
    pages: usize,
) -> Result<Vec<Fill>, String> {
    let mut all = Vec::new();
    let mut from = start_ms;
    for page in 0..pages {
        let body = json!({"type": "userFillsByTime", "user": addr, "startTime": from, "aggregateByTime": true});
        let part = parse_fills(&post(client, body).await?)?;
        let full = part.len() >= 2000;
        let last = part.last().map(|f| f.time_ms);
        all.extend(part);
        match (full, last) {
            (true, Some(t)) if page + 1 < pages => {
                from = t + 1;
                // A full page weighs about a tenth of the minute's allowance.
                tokio::time::sleep(std::time::Duration::from_secs(3)).await;
            }
            _ => break,
        }
    }
    Ok(all)
}

/// One whale move: all the fills of one order, added up.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Move {
    pub addr: String,
    pub coin: String,
    pub dir: String,
    pub time_ms: i64,
    pub size: f64,
    pub notional: f64,
    pub price: f64,
    pub pnl: f64,
    pub liquidation: bool,
}

/// Long and short totals per coin, hour by hour.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Grid {
    pub start_ms: i64,
    pub hours: usize,
    /// Coin -> (long coins per hour, short coins per hour), `hours + 1` entries each.
    pub coins: HashMap<String, (Vec<f64>, Vec<f64>)>,
}

const HOUR: i64 = 3_600_000;

impl Grid {
    pub fn new(start_ms: i64, hours: usize) -> Self {
        Grid { start_ms, hours, coins: HashMap::new() }
    }

    /// Adds one whale: its trades, and the positions it holds now (the last
    /// hour is the position held now).
    pub fn add_whale(&mut self, fills: &[Fill], held: &HashMap<String, f64>) {
        let mut by_coin: HashMap<&str, Vec<&Fill>> = HashMap::new();
        for f in fills {
            by_coin.entry(f.coin.as_str()).or_default().push(f);
        }
        let coins: HashSet<&str> = held.keys().map(String::as_str).chain(by_coin.keys().copied()).collect();
        for coin in coins {
            let mut fs = by_coin.remove(coin).unwrap_or_default();
            fs.sort_by_key(|f| f.time_ms);
            let mut pos = fs.first().map_or_else(|| held.get(coin).copied().unwrap_or(0.0), |f| f.start_position);
            let mut j = 0;
            let (long, short) = self
                .coins
                .entry(coin.to_string())
                .or_insert_with(|| (vec![0.0; self.hours + 1], vec![0.0; self.hours + 1]));
            for h in 0..=self.hours {
                let t = self.start_ms + h as i64 * HOUR;
                while j < fs.len() && fs[j].time_ms <= t {
                    let f = fs[j];
                    j += 1;
                    pos = f.start_position + if f.buy { f.sz } else { -f.sz };
                }
                if h == self.hours {
                    pos = held.get(coin).copied().unwrap_or(0.0);
                }
                if pos > 0.0 {
                    long[h] += pos;
                } else {
                    short[h] -= pos;
                }
            }
        }
    }
}

/// Merges an account's fills into whale moves: one per order and direction,
/// at least `min` dollars.
pub fn moves(addr: &str, fills: &[Fill], min: f64) -> Vec<Move> {
    let mut orders: HashMap<(i64, &str), Move> = HashMap::new();
    for f in fills {
        let m = orders.entry((f.order, f.dir.as_str())).or_insert_with(|| Move {
            addr: addr.to_string(),
            coin: f.coin.clone(),
            dir: f.dir.clone(),
            time_ms: f.time_ms,
            size: 0.0,
            notional: 0.0,
            price: 0.0,
            pnl: 0.0,
            liquidation: false,
        });
        m.size += f.sz;
        m.notional += f.sz * f.px;
        m.pnl += f.closed_pnl;
        m.time_ms = m.time_ms.max(f.time_ms);
        m.liquidation |= f.liquidation;
    }
    let mut out: Vec<Move> = orders
        .into_values()
        .filter(|m| m.notional >= min)
        .map(|mut m| {
            m.price = if m.size > 0.0 { m.notional / m.size } else { 0.0 };
            m
        })
        .collect();
    out.sort_by(|a, b| b.time_ms.cmp(&a.time_ms).then(b.notional.total_cmp(&a.notional)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(addr: &str, value: &str, pnl_month: &str) -> Value {
        json!({"ethAddress": addr, "accountValue": value, "displayName": null, "windowPerformances": [
            ["day", {"pnl": "1.5", "roi": "0.01", "vlm": "10"}],
            ["week", {"pnl": "2.5", "roi": "0.02", "vlm": "20"}],
            ["month", {"pnl": pnl_month, "roi": "0.5", "vlm": "300"}],
            ["allTime", {"pnl": "9000", "roi": "1.5", "vlm": "4000"}]
        ]})
    }

    #[test]
    fn the_leaderboard_is_read_with_text_numbers_and_trimmed() {
        let mut rows: Vec<Value> =
            (0..400).map(|i| row(&format!("0x{i:040x}"), &format!("{}", 1000 + i), "5")).collect();
        rows.push(row("0xABCDEF0000000000000000000000000000000001", "1", "99999999"));
        rows.push(json!({"ethAddress": "not an address", "accountValue": "5"}));
        let body = json!({"leaderboardRows": rows}).to_string();
        let board = parse_board(&body).unwrap();
        // The 150 biggest accounts, plus the one with a huge month, plus the all-time/week/day leaders (ties are cut at 150).
        assert!(board.len() <= 150 * 5 && board.len() >= 150);
        let rich = board.iter().max_by(|a, b| a.value.total_cmp(&b.value)).unwrap();
        assert_eq!(rich.value, 1399.0);
        let big = board.iter().find(|w| w.addr.ends_with("0001") && w.addr.starts_with("0xabcdef")).unwrap();
        assert_eq!(big.month, 99_999_999.0);
        assert_eq!((big.day, big.week, big.all), (1.5, 2.5, 9000.0));
        assert_eq!(big.name, None);
        assert!(board.iter().all(|w| w.addr.starts_with("0x")));
        assert!(parse_board(r#"{"leaderboardRows": []}"#).is_err());
        assert!(parse_board("<html>").is_err());
    }

    #[test]
    fn positions_come_out_biggest_first_and_flat_ones_are_dropped() {
        let body = json!({"marginSummary": {"accountValue": "5000000.5"}, "assetPositions": [
            {"position": {"coin": "ETH", "szi": "-100.0", "positionValue": "300000", "entryPx": "3100", "liquidationPx": "4100.5", "unrealizedPnl": "-200", "leverage": {"type": "cross", "value": 5}}},
            {"position": {"coin": "BTC", "szi": "10", "positionValue": "900000", "entryPx": "88000", "liquidationPx": null, "unrealizedPnl": "5000", "leverage": {"type": "cross", "value": 20}}},
            {"position": {"coin": "SOL", "szi": "0.0", "positionValue": "0"}}
        ]})
        .to_string();
        let b = parse_positions(&body).unwrap();
        assert_eq!(b.equity, 5_000_000.5);
        assert_eq!(b.positions.len(), 2);
        assert_eq!(b.positions[0].coin, "BTC");
        assert!(b.positions[0].long());
        assert_eq!(b.positions[0].liquidation, None);
        assert_eq!(b.positions[1].size, -100.0);
        assert!(!b.positions[1].long());
        assert_eq!(b.positions[1].liquidation, Some(4100.5));
        assert_eq!(b.positions[1].leverage, Some(5.0));
    }

    fn fill(coin: &str, t_hours: i64, side: &str, sz: &str, px: &str, start: &str, oid: i64) -> Value {
        json!({"coin": coin, "time": t_hours * HOUR + 1000, "px": px, "sz": sz, "side": side, "startPosition": start,
               "closedPnl": "10", "oid": oid, "dir": "Open Long"})
    }

    #[test]
    fn spot_fills_are_ignored() {
        let body = json!([fill("@107", 1, "B", "1", "1", "0", 1), fill("BTC", 1, "B", "1", "1", "0", 2)]).to_string();
        let f = parse_fills(&body).unwrap();
        assert_eq!(f.len(), 1);
        assert_eq!(f[0].coin, "BTC");
    }

    #[test]
    fn positions_are_rebuilt_hour_by_hour_from_the_trades() {
        // Hour 0 is t=0. The whale is flat, buys 10 just after hour 2, sells 15 just after hour 4 (flips to short 5) and holds -5 now.
        let body =
            json!([fill("BTC", 2, "B", "10", "100", "0", 1), fill("BTC", 4, "A", "15", "100", "10", 2)]).to_string();
        let fills = parse_fills(&body).unwrap();
        let mut g = Grid::new(0, 6);
        g.add_whale(&fills, &HashMap::from([("BTC".to_string(), -5.0)]));
        let (long, short) = &g.coins["BTC"];
        assert_eq!(long, &[0.0, 0.0, 0.0, 10.0, 10.0, 0.0, 0.0]);
        assert_eq!(short, &[0.0, 0.0, 0.0, 0.0, 0.0, 5.0, 5.0]);
        // A second whale adds up.
        g.add_whale(&[], &HashMap::from([("BTC".to_string(), 3.0)]));
        let (long, _) = &g.coins["BTC"];
        assert_eq!(long[6], 3.0);
        // Before its first trade the second whale already held 3 (it never traded).
        assert_eq!(long[0], 3.0);
        assert_eq!(long[3], 13.0);
    }

    #[test]
    fn fills_of_one_order_become_one_move() {
        let body = json!([
            fill("ETH", 1, "B", "100", "3000", "0", 7),
            fill("ETH", 1, "B", "100", "3100", "100", 7),
            fill("ETH", 2, "B", "1", "3000", "200", 8)
        ])
        .to_string();
        let m = moves("0xa", &parse_fills(&body).unwrap(), MIN_MOVE);
        assert_eq!(m.len(), 1);
        assert_eq!(m[0].size, 200.0);
        assert_eq!(m[0].notional, 610_000.0);
        assert_eq!(m[0].price, 3050.0);
        assert_eq!(m[0].pnl, 20.0);
    }

    #[test]
    fn windows_parse_by_their_everyday_names() {
        assert_eq!(Window::parse("7d"), Some(Window::Week));
        assert_eq!(Window::parse("AllTime"), Some(Window::All));
        assert_eq!(Window::parse("year"), None);
    }
}
