//! Crypto: whales, big transfers, the Bitcoin rich list, treasuries and the
//! Bitcoin address investigator.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Answer, Env, int_of, tool};
use crate::congress::money as usd;
use crate::whales::btc::{self, Dossier};
use crate::whales::hyperliquid::{self as hl, Whale, Window};
use crate::whales::onchain;

/// The leaderboard is a daily file: kept three hours. Positions: a quarter of an hour.
const BOARD_FRESH: Duration = Duration::from_secs(3 * 3600);
const POSITIONS_FRESH: Duration = Duration::from_secs(15 * 60);
/// A whale history may take this long before it settles for the accounts read so far.
const HISTORY_BUDGET: Duration = Duration::from_secs(60);

static BOARD: Mutex<Option<(Instant, Arc<Vec<Whale>>)>> = Mutex::new(None);
type Books = HashMap<String, (Instant, Arc<hl::Book>)>;
static POSITIONS: Mutex<Option<Books>> = Mutex::new(None);

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool(
            "get_whales",
            "Crypto whales (Hyperliquid)",
            "The biggest crypto traders on Hyperliquid. `view`: top (the biggest accounts, with profit over a day, week, month and all time), \
profitable (ranked by profit over `window`), bets (what the biggest accounts are long and short right now, per coin and per account) \
or history (how their total long and short changed hour by hour over `days`, and their biggest recent trades). Dollar figures are live; the leaderboard is a daily file.",
            json!({
                "view": {"type": "string", "enum": ["top", "profitable", "bets", "history"], "default": "top"},
                "window": {"type": "string", "enum": ["day", "week", "month", "all"], "default": "month", "description": "Profit window for `profitable`."},
                "coin": {"type": "string", "description": "Only this coin for `bets` and `history`, e.g. BTC."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 50, "default": 15},
                "whales": {"type": "integer", "minimum": 1, "maximum": 20, "default": 12, "description": "How many of the biggest accounts to read for `bets` and `history` (history is slow: keep it at 8 or fewer)."},
                "days": {"type": "integer", "minimum": 1, "maximum": 7, "default": 2, "description": "How far back `history` goes."}
            }),
            &[],
        ),
        tool(
            "get_big_transfers",
            "Big crypto transfers",
            "The biggest Bitcoin (500 BTC or more) and Ether (5,000 ETH or more) transfers of the last day, newest first, with dollar value and transaction hash. \
Comes from Blockchair, which limits how often one address may ask (a key in SONTARA_BLOCKCHAIR_KEY lifts that). When it blocks the caller, Ether transfers are read from a public Ethereum node for the last hour or two; Bitcoin ones need Blockchair, so the answer then says so.",
            json!({
                "chain": {"type": "string", "enum": ["both", "BTC", "ETH"], "default": "both"},
                "hours": {"type": "integer", "minimum": 1, "maximum": 24, "default": 24},
                "min_usd": {"type": "number", "minimum": 0, "description": "Only transfers worth at least this many dollars."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 20}
            }),
            &[],
        ),
        tool(
            "get_btc_richlist",
            "Bitcoin rich list",
            "The largest Bitcoin addresses by balance, with a name where the owner is publicly documented (exchange cold wallets and the like). \
When Blockchair will not answer, it lists only the labelled wallets and says so.",
            json!({"limit": {"type": "integer", "minimum": 1, "maximum": 100, "default": 25}}),
            &[],
        ),
        tool(
            "get_crypto_treasuries",
            "Crypto treasuries",
            "Companies and governments that hold Bitcoin and Ether, biggest first: holdings, current value, what they paid, and their share of the coin's supply (CoinGecko).",
            json!({
                "coin": {"type": "string", "enum": ["both", "BTC", "ETH"], "default": "both"},
                "kind": {"type": "string", "enum": ["all", "company", "government"], "default": "all"},
                "limit": {"type": "integer", "minimum": 1, "maximum": 50, "default": 15}
            }),
            &[],
        ),
        tool(
            "investigate_btc_address",
            "Investigate a Bitcoin address",
            "Who might own a Bitcoin address? Reads its balance and newest transactions from mempool.space and weighs the evidence: public labels, WalletExplorer's wallet name, \
addresses spent together with it (one wallet), who it pays and is paid by, and how it behaves (mining, batching, cold storage). Gives a verdict with a confidence, \
the evidence, its biggest counterparties and monthly flow. A guess, never proof. `complete` says whether the whole history was read.",
            json!({"address": {"type": "string", "minLength": 14, "maxLength": 100, "description": "A Bitcoin address: bc1…, 1… or 3…."}}),
            &["address"],
        ),
    ]
}

fn day(ms: i64) -> String {
    chrono::DateTime::from_timestamp_millis(ms).map(|d| d.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}

fn signed(v: f64) -> String {
    format!("{}{}", if v < 0.0 { "-" } else { "+" }, usd(v))
}

fn short(addr: &str) -> String {
    if addr.len() > 14 { format!("{}…{}", &addr[..8], &addr[addr.len() - 6..]) } else { addr.to_string() }
}

fn who(w: &Whale) -> String {
    match &w.name {
        Some(n) => format!("{n} ({})", short(&w.addr)),
        None => short(&w.addr),
    }
}

fn whale_json(w: &Whale) -> Value {
    json!({"address": w.addr, "name": w.name, "account_value": w.value, "pnl_day": w.day, "pnl_week": w.week,
        "pnl_month": w.month, "pnl_all_time": w.all, "roi_month": w.roi_month, "roi_all_time": w.roi_all, "volume_month": w.volume_month})
}

impl Env {
    async fn board(&self) -> Result<Arc<Vec<Whale>>, String> {
        if let Some((_, b)) = BOARD.lock().ok().and_then(|g| g.clone()).filter(|(at, _)| at.elapsed() < BOARD_FRESH) {
            return Ok(b);
        }
        let b = Arc::new(hl::fetch_board(&self.client).await?);
        if let Ok(mut g) = BOARD.lock() {
            *g = Some((Instant::now(), b.clone()));
        }
        Ok(b)
    }

    async fn book(&self, addr: &str) -> Result<Arc<hl::Book>, String> {
        let hit = POSITIONS
            .lock()
            .ok()
            .and_then(|g| g.as_ref()?.get(addr).cloned())
            .filter(|(at, _)| at.elapsed() < POSITIONS_FRESH);
        if let Some((_, b)) = hit {
            return Ok(b);
        }
        let b = Arc::new(hl::fetch_positions(&self.client, addr).await?);
        if let Ok(mut g) = POSITIONS.lock() {
            g.get_or_insert_with(HashMap::new).insert(addr.to_string(), (Instant::now(), b.clone()));
        }
        Ok(b)
    }

    pub(super) async fn whales(&self, a: &Value) -> Result<Answer, String> {
        let view = a["view"].as_str().unwrap_or("top");
        if !["top", "profitable", "bets", "history"].contains(&view) {
            return Err(format!("`view` must be top, profitable, bets or history, not `{view}`"));
        }
        let window = match a["window"].as_str() {
            None => Window::Month,
            Some(w) => {
                Window::parse(w).ok_or_else(|| format!("`window` must be day, week, month or all, not `{w}`"))?
            }
        };
        let limit = int_of(a, "limit", 15, 1, 50)? as usize;
        let n = int_of(a, "whales", 12, 1, 20)? as usize;
        let days = int_of(a, "days", 2, 1, 7)?;
        let coin = a["coin"].as_str().map(|c| c.trim().to_ascii_uppercase()).filter(|c| !c.is_empty());
        let board = self.board().await?;
        match view {
            "top" => Ok(top_answer(&board, limit)),
            "profitable" => Ok(profitable_answer(&board, window, limit)),
            "bets" => self.bets(&board, n, coin.as_deref(), limit).await,
            _ => self.whale_history(&board, n.min(12), days, coin.as_deref(), limit).await,
        }
    }

    /// The biggest accounts that hold open positions now. Account value includes
    /// spot balances, so some of the biggest hold only cash: those are skipped
    /// (up to six times `n` accounts are tried). The second number counts
    /// accounts that could not be read.
    async fn active_books<'a>(&self, board: &'a [Whale], n: usize) -> (Vec<(&'a Whale, Arc<hl::Book>)>, usize) {
        let mut biggest: Vec<&Whale> = board.iter().collect();
        biggest.sort_by(|a, b| b.value.total_cmp(&a.value));
        let mut books = Vec::new();
        let mut failed = 0;
        for w in biggest.into_iter().take((n * 6).min(60)) {
            match self.book(&w.addr).await {
                Ok(b) if !b.positions.is_empty() => books.push((w, b)),
                Ok(_) => {}
                Err(_) => failed += 1,
            }
            if books.len() >= n {
                break;
            }
            tokio::time::sleep(Duration::from_millis(120)).await;
        }
        (books, failed)
    }

    async fn bets(&self, board: &[Whale], n: usize, coin: Option<&str>, limit: usize) -> Result<Answer, String> {
        let (books, failed) = self.active_books(board, n).await;
        if books.is_empty() {
            return Err(
                "none of the biggest accounts holds an open position right now, or Hyperliquid did not send any".into(),
            );
        }
        Ok(bets_answer(&books, failed, coin, limit))
    }

    async fn whale_history(
        &self,
        board: &[Whale],
        n: usize,
        days: i64,
        coin: Option<&str>,
        limit: usize,
    ) -> Result<Answer, String> {
        let (biggest, _) = self.active_books(board, n).await;
        let mids = hl::fetch_mids(&self.client).await?;
        let hour = 3_600_000i64;
        let now = chrono::Utc::now().timestamp_millis();
        let hours = (days * 24) as usize;
        let start = now / hour * hour - hours as i64 * hour;
        let mut grid = hl::Grid::new(start, hours);
        let mut moves: Vec<hl::Move> = Vec::new();
        let (mut read, mut cut_short) = (0usize, false);
        let began = Instant::now();
        for (w, book) in &biggest {
            if began.elapsed() > HISTORY_BUDGET {
                cut_short = true;
                break;
            }
            let Ok(fills) = hl::fetch_fills(&self.client, &w.addr, start, 2).await else {
                tokio::time::sleep(Duration::from_secs(2)).await;
                continue;
            };
            read += 1;
            moves.extend(hl::moves(&w.addr, &fills, hl::MIN_MOVE));
            let held: HashMap<String, f64> = book.positions.iter().map(|p| (p.coin.clone(), p.size)).collect();
            grid.add_whale(&fills, &held);
            tokio::time::sleep(Duration::from_millis(1200)).await;
        }
        if read == 0 {
            return Err("Hyperliquid did not send any trade history".into());
        }
        Ok(history_answer(&grid, &mids, moves, read, biggest.len(), cut_short, days, coin, limit))
    }

    pub(super) async fn big_transfers(&self, a: &Value) -> Result<Answer, String> {
        let chain = a["chain"].as_str().unwrap_or("both").to_ascii_uppercase();
        if !["BOTH", "BTC", "ETH"].contains(&chain.as_str()) {
            return Err(format!("`chain` must be both, BTC or ETH, not `{chain}`"));
        }
        let hours = int_of(a, "hours", 24, 1, 24)?;
        let limit = int_of(a, "limit", 20, 1, 100)? as usize;
        let min_usd = match &a["min_usd"] {
            Value::Null => 0.0,
            v => v.as_f64().filter(|m| *m >= 0.0).ok_or("`min_usd` must be a number of dollars")?,
        };
        let mut t = onchain::fetch_transfers(&self.client, hours, chain != "ETH", chain != "BTC").await?;
        // Blockchair sometimes leaves the dollar value empty: price it at Hyperliquid's mid.
        if t.items.iter().any(|x| x.usd == 0.0)
            && let Ok(mids) = hl::fetch_mids(&self.client).await
        {
            for x in t.items.iter_mut().filter(|x| x.usd == 0.0) {
                x.usd = x.amount * mids.get(&x.chain).copied().unwrap_or(0.0);
            }
        }
        Ok(transfers_answer(t, hours, min_usd, limit))
    }

    pub(super) async fn richlist(&self, a: &Value) -> Result<Answer, String> {
        let limit = int_of(a, "limit", 25, 1, 100)? as usize;
        let list = onchain::fetch_rich(&self.client).await?;
        Ok(rich_answer(&list, limit))
    }

    pub(super) async fn treasuries(&self, a: &Value) -> Result<Answer, String> {
        let coin = a["coin"].as_str().unwrap_or("both").to_ascii_uppercase();
        if !["BOTH", "BTC", "ETH"].contains(&coin.as_str()) {
            return Err(format!("`coin` must be both, BTC or ETH, not `{coin}`"));
        }
        let kind = a["kind"].as_str().unwrap_or("all").to_ascii_lowercase();
        if !["all", "company", "government"].contains(&kind.as_str()) {
            return Err(format!("`kind` must be all, company or government, not `{kind}`"));
        }
        let limit = int_of(a, "limit", 15, 1, 50)? as usize;
        let t = onchain::fetch_treasuries(&self.client, coin != "ETH", coin != "BTC").await?;
        Ok(treasuries_answer(t, &coin, &kind, limit))
    }

    pub(super) async fn investigate(&self, a: &Value) -> Result<Answer, String> {
        let addr = a["address"].as_str().map(str::trim).filter(|s| !s.is_empty()).ok_or("`address` is required")?;
        if !btc::is_btc_address(addr) {
            return Err("that does not look like a Bitcoin address (bc1…, 1… or 3…)".into());
        }
        let d = btc::investigate(&self.client, addr).await?;
        Ok(dossier_answer(&d))
    }
}

// --------------------------------------------------------------- answers

fn top_answer(board: &[Whale], limit: usize) -> Answer {
    let mut v: Vec<&Whale> = board.iter().collect();
    v.sort_by(|a, b| b.value.total_cmp(&a.value));
    v.truncate(limit);
    let mut t = format!(
        "The {} biggest Hyperliquid accounts by account value (profit: day / week / month / all time):\n",
        v.len()
    );
    for (i, w) in v.iter().enumerate() {
        t.push_str(&format!(
            "{}. {}: {} · {} / {} / {} / {}\n",
            i + 1,
            who(w),
            usd(w.value),
            signed(w.day),
            signed(w.week),
            signed(w.month),
            signed(w.all)
        ));
    }
    t.push_str("\nSource: Hyperliquid's daily leaderboard. Account value includes spot balances, so some of the biggest accounts hold cash and trade little: use view=profitable or view=bets for active traders.\n");
    Answer::new(t, json!({"view": "top", "whales": v.iter().map(|w| whale_json(w)).collect::<Vec<_>>()}))
}

fn profitable_answer(board: &[Whale], window: Window, limit: usize) -> Answer {
    let mut v: Vec<&Whale> = board.iter().collect();
    v.sort_by(|a, b| b.pnl(window).total_cmp(&a.pnl(window)));
    v.truncate(limit);
    let mut t = format!("The {} most profitable Hyperliquid accounts over {}:\n", v.len(), window.label());
    for (i, w) in v.iter().enumerate() {
        t.push_str(&format!(
            "{}. {}: {} profit, account value {}\n",
            i + 1,
            who(w),
            signed(w.pnl(window)),
            usd(w.value)
        ));
    }
    t.push_str("\nSource: Hyperliquid's daily leaderboard.\n");
    Answer::new(
        t,
        json!({"view": "profitable", "window": window.label(), "whales": v.iter().map(|w| whale_json(w)).collect::<Vec<_>>()}),
    )
}

fn bets_answer(books: &[(&Whale, Arc<hl::Book>)], failed: usize, coin: Option<&str>, limit: usize) -> Answer {
    #[derive(Default)]
    struct Tot {
        long: f64,
        short: f64,
        longs: usize,
        shorts: usize,
    }
    let mut by_coin: HashMap<&str, Tot> = HashMap::new();
    for (_, b) in books {
        for p in b.positions.iter().filter(|p| coin.is_none_or(|c| p.coin.eq_ignore_ascii_case(c))) {
            let t = by_coin.entry(p.coin.as_str()).or_default();
            if p.long() {
                t.long += p.value;
                t.longs += 1;
            } else {
                t.short += p.value;
                t.shorts += 1;
            }
        }
    }
    let mut coins: Vec<(&str, &Tot)> = by_coin.iter().map(|(c, t)| (*c, t)).collect();
    coins.sort_by(|a, b| (b.1.long + b.1.short).total_cmp(&(a.1.long + a.1.short)));
    let mut t = format!("What the {} biggest Hyperliquid accounts hold now", books.len());
    if let Some(c) = coin {
        t.push_str(&format!(" in {}", c.to_ascii_uppercase()));
    }
    t.push_str(":\n\nBy coin (long / short, dollars; accounts long / short):\n");
    for (c, x) in coins.iter().take(limit) {
        t.push_str(&format!(
            "- {c}: {} long / {} short, net {} ({} long / {} short)\n",
            usd(x.long),
            usd(x.short),
            signed(x.long - x.short),
            x.longs,
            x.shorts
        ));
    }
    t.push_str("\nBy account (biggest positions):\n");
    for (w, b) in books.iter().take(limit) {
        let list: Vec<String> = b
            .positions
            .iter()
            .filter(|p| coin.is_none_or(|c| p.coin.eq_ignore_ascii_case(c)))
            .take(3)
            .map(|p| {
                format!(
                    "{} {} {}{}",
                    if p.long() { "LONG" } else { "SHORT" },
                    p.coin,
                    usd(p.value),
                    p.leverage.map(|l| format!(" at {l:.0}x")).unwrap_or_default()
                )
            })
            .collect();
        if !list.is_empty() {
            t.push_str(&format!("- {} (equity {}): {}\n", who(w), usd(b.equity), list.join(", ")));
        }
    }
    if failed > 0 {
        t.push_str(&format!("\n{failed} account(s) could not be read.\n"));
    }
    let data = json!({
        "view": "bets",
        "coins": coins.iter().take(limit).map(|(c, x)| json!({"coin": c, "long_usd": x.long, "short_usd": x.short, "net_usd": x.long - x.short, "accounts_long": x.longs, "accounts_short": x.shorts})).collect::<Vec<_>>(),
        "accounts": books.iter().take(limit).map(|(w, b)| json!({"address": w.addr, "name": w.name, "equity": b.equity,
            "positions": b.positions.iter().filter(|p| coin.is_none_or(|c| p.coin.eq_ignore_ascii_case(c))).take(5).collect::<Vec<_>>()})).collect::<Vec<_>>(),
        "accounts_read": books.len(), "accounts_failed": failed,
    });
    Answer::new(t, data)
}

#[allow(clippy::too_many_arguments)]
fn history_answer(
    grid: &hl::Grid,
    mids: &HashMap<String, f64>,
    mut moves: Vec<hl::Move>,
    read: usize,
    asked: usize,
    cut_short: bool,
    days: i64,
    coin: Option<&str>,
    limit: usize,
) -> Answer {
    // Coins ranked by the most the whales held, in dollars at today's price.
    let usd_of = |c: &str, v: f64| v * mids.get(c).copied().unwrap_or(0.0);
    let mut coins: Vec<(&String, f64)> = grid
        .coins
        .iter()
        .filter(|(c, _)| coin.is_none_or(|k| c.eq_ignore_ascii_case(k)) && mids.contains_key(c.as_str()))
        .map(|(c, (l, s))| {
            let peak = l.iter().chain(s.iter()).fold(0.0f64, |m, v| m.max(*v));
            (c, usd_of(c, peak))
        })
        .collect();
    coins.sort_by(|a, b| b.1.total_cmp(&a.1));
    coins.truncate(limit.min(10));
    let mut t = format!(
        "Long and short held by {read} of the {asked} biggest Hyperliquid accounts over the last {days} day(s), in dollars at today's price"
    );
    if cut_short {
        t.push_str(" (stopped early to stay within the time limit)");
    }
    t.push_str(":\n");
    let mut series = Vec::new();
    for (c, _) in &coins {
        let (l, s) = &grid.coins[*c];
        let n = l.len();
        let pick: Vec<usize> = (0..6).map(|i| i * (n - 1) / 5).collect();
        let at = |v: &Vec<f64>, i: usize| usd_of(c, v[i]);
        let (l0, s0, l1, s1) = (at(l, 0), at(s, 0), at(l, n - 1), at(s, n - 1));
        t.push_str(&format!(
            "- {c}: long {} -> {} ({}), short {} -> {} ({}); net {} -> {}\n",
            usd(l0),
            usd(l1),
            signed(l1 - l0),
            usd(s0),
            usd(s1),
            signed(s1 - s0),
            signed(l0 - s0),
            signed(l1 - s1)
        ));
        series.push(json!({
            "coin": c,
            "points": pick.iter().map(|&i| json!({"time": day(grid.start_ms + i as i64 * 3_600_000), "long_usd": at(l, i), "short_usd": at(s, i)})).collect::<Vec<_>>(),
            "long_start_usd": l0, "long_now_usd": l1, "short_start_usd": s0, "short_now_usd": s1,
        }));
    }
    if coins.is_empty() {
        t.push_str("(no matching positions)\n");
    }
    moves.retain(|m| coin.is_none_or(|k| m.coin.eq_ignore_ascii_case(k)));
    moves.sort_by(|a, b| b.notional.total_cmp(&a.notional));
    moves.truncate(limit.min(15));
    t.push_str("\nBiggest trades in that time:\n");
    for m in &moves {
        t.push_str(&format!(
            "- {} {} {} {} of {} at {:.2}{}{}\n",
            day(m.time_ms),
            short(&m.addr),
            m.dir,
            usd(m.notional),
            m.coin,
            m.price,
            if m.pnl != 0.0 { format!(", realised {}", signed(m.pnl)) } else { String::new() },
            if m.liquidation { " (LIQUIDATION)" } else { "" }
        ));
    }
    let data = json!({
        "view": "history", "days": days, "accounts_read": read, "accounts_asked": asked, "complete": read == asked && !cut_short,
        "coins": series,
        "moves": moves.iter().map(|m| json!({"time": day(m.time_ms), "address": m.addr, "coin": m.coin, "direction": m.dir,
            "notional_usd": m.notional, "price": m.price, "realised_pnl": m.pnl, "liquidation": m.liquidation})).collect::<Vec<_>>(),
    });
    Answer::new(t, data)
}

fn transfers_answer(t: onchain::Transfers, hours: i64, min_usd: f64, limit: usize) -> Answer {
    let items: Vec<&onchain::Transfer> = t.items.iter().filter(|x| x.usd >= min_usd).collect();
    let mut s = format!("{} big transfer(s) in the last {hours} hour(s)", items.len());
    if min_usd > 0.0 {
        s.push_str(&format!(" worth {} or more", usd(min_usd)));
    }
    if !t.notes.is_empty() {
        s.push_str(" (the note below says how far back each chain was read)");
    }
    s.push_str(", newest first:\n");
    for x in items.iter().take(limit) {
        let worth = if x.usd > 0.0 { format!(" ({})", usd(x.usd)) } else { String::new() };
        let detail = match (&x.from, &x.to, x.inputs, x.outputs) {
            (Some(f), Some(to), _, _) => format!(", {} -> {}", short(f), short(to)),
            (_, _, Some(i), Some(o)) => format!(", {i} inputs -> {o} outputs"),
            _ => String::new(),
        };
        s.push_str(&format!("- {} {:.1} {}{worth}{detail}, tx {}\n", day(x.time_ms), x.amount, x.chain, x.hash));
    }
    if items.len() > limit {
        s.push_str(&format!("… and {} more (raise `limit`)\n", items.len() - limit));
    }
    for n in &t.notes {
        s.push_str(&format!("\nNote: {n}.\n"));
    }
    if !t.complete {
        s.push_str(&format!("\nIncomplete: {}.\n", t.errors.join("; ")));
    }
    s.push_str("\nSource: Blockchair (or a public Ethereum node when the note above says so). A big transfer is not always a sale: much of it is exchanges and custodians moving their own coins.\n");
    let data = json!({
        "hours": hours, "complete": t.complete, "errors": t.errors, "notes": t.notes,
        "transfers": items.iter().take(limit).map(|x| json!({"chain": x.chain, "hash": x.hash, "time": day(x.time_ms), "amount": x.amount,
            "usd": x.usd, "from": x.from, "to": x.to, "inputs": x.inputs, "outputs": x.outputs})).collect::<Vec<_>>(),
    });
    Answer::new(s, data)
}

fn rich_answer(list: &onchain::RichList, limit: usize) -> Answer {
    let mut t = format!("{} Bitcoin address(es) by balance:\n", list.rows.len().min(limit));
    for (i, r) in list.rows.iter().take(limit).enumerate() {
        t.push_str(&format!(
            "{}. {} — {:.0} BTC{}\n",
            i + 1,
            r.address,
            r.btc,
            r.label.as_ref().map(|l| format!(" ({l})")).unwrap_or_default()
        ));
    }
    if let Some(n) = &list.note {
        t.push_str(&format!("\nNote: {n}\n"));
    }
    t.push_str("\nMost big addresses belong to exchanges and custodians, not individuals.\n");
    Answer::new(
        t,
        json!({"complete": list.full, "note": list.note, "addresses": list.rows.iter().take(limit).collect::<Vec<_>>()}),
    )
}

fn treasuries_answer(t: onchain::Treasuries, coin: &str, kind: &str, limit: usize) -> Answer {
    let rows: Vec<&onchain::Holder> = t
        .holders
        .iter()
        .filter(|h| coin == "BOTH" || h.coin == coin)
        .filter(|h| kind == "all" || h.kind == kind)
        .collect();
    let mut s = format!("{} holder(s) of crypto on their books, biggest first:\n", rows.len().min(limit));
    for (i, h) in rows.iter().take(limit).enumerate() {
        let gain = if h.cost_usd > 0.0 {
            format!(", paid {} ({})", usd(h.cost_usd), signed(h.usd - h.cost_usd))
        } else {
            String::new()
        };
        s.push_str(&format!(
            "{}. {}{} [{}]: {:.0} {} = {}{gain}{}\n",
            i + 1,
            h.name,
            h.symbol.as_ref().map(|y| format!(" ({y})")).unwrap_or_default(),
            if h.kind == "company" { "company" } else { "government" },
            h.amount,
            h.coin,
            usd(h.usd),
            if h.supply_pct > 0.0 { format!(", {:.2}% of supply", h.supply_pct) } else { String::new() }
        ));
    }
    if !t.errors.is_empty() {
        s.push_str(&format!("\nIncomplete: {}.\n", t.errors.join("; ")));
    }
    s.push_str("\nSource: CoinGecko public treasuries.\n");
    Answer::new(
        s,
        json!({"holders": rows.iter().take(limit).collect::<Vec<_>>(), "complete": t.errors.is_empty(), "errors": t.errors}),
    )
}

fn dossier_answer(d: &Dossier) -> Answer {
    let mut t = format!(
        "{}\nVerdict: {} ({}, {}% confident){}\n",
        d.address,
        d.verdict.label,
        btc::kind_name(&d.verdict.kind),
        d.verdict.confidence,
        d.verdict.source.as_ref().map(|s| format!(", from {s}")).unwrap_or_default()
    );
    t.push_str(&format!(
        "{}. Balance {:.4} BTC; received {:.2} BTC and sent {:.2} BTC in {} transactions.{}\n",
        d.address_type,
        d.balance_btc,
        d.received_btc,
        d.sent_btc,
        d.tx_count,
        if d.never_spent { " The chain shows no spent outputs: it has never spent." } else { "" }
    ));
    t.push_str(&format!(
        "History read: {} ({} of {} transactions).\n",
        if d.complete { "complete" } else { "PARTIAL, only the newest" },
        d.scanned,
        d.tx_count
    ));
    if let (Some(f), Some(l)) = (d.first_seen, d.last_seen) {
        t.push_str(&format!(
            "Seen {} to {}{}.\n",
            day(f),
            day(l),
            if d.complete { "" } else { " (within the part read)" }
        ));
    }
    t.push_str("\nEvidence:\n");
    for e in &d.evidence {
        t.push_str(&format!("- {}\n", e.text));
    }
    if !d.counterparties.is_empty() {
        t.push_str("\nBiggest counterparties (received from / sent to):\n");
        for c in d.counterparties.iter().take(8) {
            t.push_str(&format!(
                "- {}{}: {:.4} / {:.4} BTC in {} tx\n",
                short(&c.addr),
                c.label.as_ref().map(|l| format!(" ({l})")).unwrap_or_default(),
                c.received_btc,
                c.sent_btc,
                c.transactions
            ));
        }
    }
    if !d.monthly_flow.is_empty() {
        let last: Vec<String> =
            d.monthly_flow.iter().rev().take(6).rev().map(|(m, v)| format!("{m} {v:+.2}")).collect();
        t.push_str(&format!("\nNet flow by month (BTC, part read): {}\n", last.join(", ")));
    }
    for n in &d.notes {
        t.push_str(&format!("\nNote: {n}\n"));
    }
    t.push_str("\nThis is an inference from public chain data, not proof of who owns the address.\n");
    Answer::new(t, serde_json::to_value(d).unwrap_or(Value::Null))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whale(addr: &str, value: f64, month: f64) -> Whale {
        Whale {
            addr: addr.into(),
            name: None,
            value,
            day: 1.0,
            week: 2.0,
            month,
            all: 9.0,
            roi_month: 0.1,
            roi_all: 0.5,
            volume_month: 100.0,
        }
    }

    fn board() -> Vec<Whale> {
        vec![
            whale("0xaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", 50_000_000.0, 1_000.0),
            Whale {
                name: Some("Big Fish".into()),
                ..whale("0xbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", 9_000_000.0, 5_000_000.0)
            },
            whale("0xcccccccccccccccccccccccccccccccccccccccc", 1_000_000.0, -20_000.0),
        ]
    }

    #[test]
    fn the_top_list_is_ranked_by_account_value() {
        let a = top_answer(&board(), 2);
        assert!(a.text.contains("1. 0xaaaaaa…aaaaaa: $50m"), "{}", a.text);
        let d = a.data.unwrap();
        assert_eq!(d["whales"].as_array().unwrap().len(), 2);
        assert_eq!(d["whales"][1]["name"], "Big Fish");
    }

    #[test]
    fn the_profit_ranking_uses_the_window() {
        let a = profitable_answer(&board(), Window::Month, 3);
        assert!(a.text.starts_with("The 3 most profitable Hyperliquid accounts over 30 days"));
        assert!(a.text.contains("1. Big Fish"), "{}", a.text);
        assert!(a.text.contains("-$20k profit"), "{}", a.text);
    }

    fn book(coin: &str, size: f64, value: f64) -> Arc<hl::Book> {
        Arc::new(hl::Book {
            equity: 1_000_000.0,
            positions: vec![hl::Position {
                coin: coin.into(),
                size,
                value,
                entry: 1.0,
                liquidation: None,
                unrealized_pnl: 0.0,
                leverage: Some(10.0),
            }],
        })
    }

    #[test]
    fn bets_add_up_longs_and_shorts_per_coin() {
        let b = board();
        let books = vec![
            (&b[0], book("BTC", 5.0, 400_000.0)),
            (&b[1], book("BTC", -2.0, 150_000.0)),
            (&b[2], book("ETH", -9.0, 90_000.0)),
        ];
        let a = bets_answer(&books, 1, None, 10);
        assert!(a.text.contains("- BTC: $400k long / $150k short, net +$250k (1 long / 1 short)"), "{}", a.text);
        assert!(a.text.contains("1 account(s) could not be read"));
        let only = bets_answer(&books, 0, Some("eth"), 10);
        assert!(!only.text.contains("- BTC:"));
        let d = only.data.unwrap();
        assert_eq!(d["coins"].as_array().unwrap().len(), 1);
        assert_eq!(d["coins"][0]["short_usd"], 90_000.0);
    }

    #[test]
    fn history_reports_change_from_start_to_now() {
        let mut g = hl::Grid::new(0, 4);
        g.add_whale(&[], &HashMap::from([("BTC".to_string(), 2.0)]));
        let mut grown = hl::Grid::new(0, 4);
        grown.coins.insert("BTC".into(), (vec![1.0, 1.0, 2.0, 2.0, 3.0], vec![0.0; 5]));
        let mids = HashMap::from([("BTC".to_string(), 100_000.0)]);
        let a = history_answer(&grown, &mids, vec![], 3, 4, true, 2, None, 10);
        assert!(a.text.contains("3 of the 4 biggest"), "{}", a.text);
        assert!(a.text.contains("stopped early"));
        assert!(a.text.contains("- BTC: long $100k -> $300k (+$200k)"), "{}", a.text);
        assert_eq!(a.data.as_ref().unwrap()["complete"], false);
        assert_eq!(g.coins["BTC"].0.len(), 5);
    }

    #[test]
    fn transfers_can_be_filtered_and_say_when_incomplete() {
        let t = onchain::Transfers {
            items: vec![
                onchain::Transfer {
                    chain: "BTC".into(),
                    hash: "aa".into(),
                    time_ms: 1_797_242_400_000,
                    amount: 1500.0,
                    usd: 70_000_000.0,
                    inputs: Some(3),
                    outputs: Some(2),
                    from: None,
                    to: None,
                },
                onchain::Transfer {
                    chain: "ETH".into(),
                    hash: "0x1".into(),
                    time_ms: 1_797_240_000_000,
                    amount: 6000.0,
                    usd: 20_000_000.0,
                    inputs: None,
                    outputs: None,
                    from: Some("0xaaaaaaaaaaaaaaaaaaaaaaaaaaaa".into()),
                    to: Some("0xbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into()),
                },
            ],
            errors: vec!["ETH: Blockchair is limiting this address (HTTP 430); try again later".into()],
            notes: vec![],
            complete: false,
        };
        let a = transfers_answer(t.clone(), 24, 50_000_000.0, 10);
        assert!(a.text.contains("1 big transfer(s)"), "{}", a.text);
        assert!(a.text.contains("1500.0 BTC ($70m), 3 inputs -> 2 outputs, tx aa"), "{}", a.text);
        assert!(a.text.contains("Incomplete: ETH: Blockchair is limiting"));
        assert_eq!(a.data.as_ref().unwrap()["complete"], false);
        let all = transfers_answer(t, 24, 0.0, 10);
        assert!(all.text.contains("0xaaaaaa…aaaaaa -> 0xbbbbbb…bbbbbb"), "{}", all.text);
    }

    #[test]
    fn a_labelled_only_rich_list_says_so() {
        let list = onchain::RichList {
            rows: vec![onchain::Rich { address: "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo".into(), btc: 248_597.4, label: Some("Binance cold wallet".into()) }],
            full: false,
            note: Some("Blockchair is limiting this address (HTTP 430); try again later. Showing only the wallets with a public label.".into()),
        };
        let a = rich_answer(&list, 5);
        assert!(
            a.text.contains("1. 34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo — 248597 BTC (Binance cold wallet)"),
            "{}",
            a.text
        );
        assert!(a.text.contains("Note: Blockchair is limiting"));
        assert_eq!(a.data.unwrap()["complete"], false);
    }

    #[test]
    fn treasuries_filter_by_coin_and_kind() {
        let h = |name: &str, coin: &str, kind: &str, usd: f64| onchain::Holder {
            name: name.into(),
            symbol: None,
            country: "US".into(),
            coin: coin.into(),
            kind: kind.into(),
            amount: 10.0,
            usd,
            cost_usd: 0.0,
            supply_pct: 0.0,
        };
        let t = onchain::Treasuries {
            holders: vec![
                h("Strategy", "BTC", "company", 3e10),
                h("US", "BTC", "government", 9e9),
                h("BitMine", "ETH", "company", 5e9),
            ],
            errors: vec![],
        };
        let a = treasuries_answer(t.clone(), "BTC", "government", 10);
        assert!(a.text.contains("1. US [government]"), "{}", a.text);
        assert!(!a.text.contains("Strategy"));
        let eth = treasuries_answer(t, "ETH", "all", 10);
        assert!(eth.text.contains("BitMine"));
    }

    #[tokio::test]
    async fn bad_arguments_fail_before_any_network_call() {
        let env = Env::offline();
        assert!(env.whales(&json!({"view": "sideways"})).await.is_err());
        assert!(env.whales(&json!({"view": "profitable", "window": "year"})).await.is_err());
        assert!(env.big_transfers(&json!({"chain": "DOGE"})).await.is_err());
        assert!(env.big_transfers(&json!({"min_usd": -5})).await.is_err());
        assert!(env.treasuries(&json!({"coin": "XRP"})).await.is_err());
        assert!(env.treasuries(&json!({"kind": "dao"})).await.is_err());
        assert!(env.investigate(&json!({})).await.is_err());
        assert!(env.investigate(&json!({"address": "0x00000000219ab540356cBB839Cbe05303d7705Fa"})).await.is_err());
    }
}
