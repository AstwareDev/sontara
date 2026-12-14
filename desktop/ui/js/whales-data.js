// Whale data: where it comes from, how it is kept, and when it renews.
//
//   Hyperliquid  leaderboard (biggest and most profitable traders), their
//                open positions, mid prices          free, no key
//   Blockchair   biggest BTC and ETH transfers of the last 24 hours, the
//                BTC rich list                       free, no key (30/min)
//   CoinGecko    companies and governments holding BTC and ETH
//                                                    free demo key, optional
//
// Everything is kept in localStorage so the panel opens instantly and still
// shows the last good numbers when a source is down. The whole set renews
// once a day (on start, and again after midnight if the app stays open);
// the fast-moving parts (transfers, positions, prices) renew every 30
// minutes while Sontara runs.
//
// Inside the app requests go through the Rust command `whales_fetch`
// (src-tauri/src/whales.rs), which has no CORS limits. If that command is
// missing, they go straight from the page, which needs the hosts below in
// the CSP's connect-src. In a plain browser with no network the panel
// falls back to made-up sample data, like the other demos.

import { call, inApp } from "./api.js";
import { pub } from "./store.js";

const KEY = "sontara.whales.v1";
export const CG_KEY = "sontara.whales.cgkey";
const DAY = 864e5;
export const LIVE_EVERY = 30 * 60e3;
const CHECK_EVERY = 5 * 60e3;
const TOP = 150; // leaderboard rows kept per ranking
const POS_WHALES = 30; // whales whose positions are read
export const MIN_BTC = 500;
export const MIN_ETH = 5000;
export const HIST_DAYS = 7;
const HIST_EVERY = 3 * 3600e3; // whale trade history renews every 3 hours
const MIN_MOVE = 50e3; // smallest whale trade kept in the history, USD

const HL_INFO = "https://api.hyperliquid.xyz/info";
const HL_BOARD = "https://stats-data.hyperliquid.xyz/Mainnet/leaderboard";
const BC = "https://api.blockchair.com";
const CG = "https://api.coingecko.com/api/v3";

export const SITES = {
  hypurrscan: (a) => `https://hypurrscan.io/address/${a}`,
  hyperliquid: "https://app.hyperliquid.xyz/leaderboard",
  arkham: (a) => `https://intel.arkm.com/explorer/address/${a}`,
  btcAddr: (a) => `https://blockchair.com/bitcoin/address/${a}`,
  ethAddr: (a) => `https://blockchair.com/ethereum/address/${a}`,
  btcTx: (h) => `https://mempool.space/tx/${h}`,
  ethTx: (h) => `https://blockchair.com/ethereum/transaction/${h}`,
  treasuries: "https://www.coingecko.com/en/treasuries/bitcoin",
  whaleAlert: "https://whale-alert.io/",
};

// A few addresses whose owners are widely known. Everything else is shown
// as an address, with a link to Arkham for its label.
export const KNOWN = {
  "34xp4vRoCGJym3xR7yCVPFHoCNxv4Twseo": "Binance cold wallet",
  "3M219KR5vEneNb47ewrPfWyb5jQ2DjxRP6": "Binance cold wallet",
  bc1qgdjqv0av3q56jvd82tkdjpy7gdp9ut8tlqmgrpmv24sq90ecnvqqjwvw97: "Bitfinex cold wallet",
  bc1ql49ydapnjafl5t2cp9zqpjwe6pdgmxy98859v2: "Robinhood",
  "1FeexV6bAHb8ybZjqQMjJrcCrHGW9sb6uF": "Mt. Gox theft (2011), dormant",
  "0xdfc24b077bc1425ad1dea75bcb6f8158e10df303": "HLP vault (Hyperliquid)",
};

// ------------------------------------------------------------------ cache

const blank = () => ({ v: 1, day: "", fullAt: 0, liveAt: 0, histAt: 0, board: [], positions: {}, prices: {}, transfers: [], rich: [], treasuries: [], history: null, events: [], errs: {}, sample: false });

function load() {
  try {
    const c = JSON.parse(localStorage.getItem(KEY) || "null");
    return c && c.v === 1 ? { ...blank(), ...c } : blank();
  } catch {
    return blank();
  }
}

export let data = load();
export let busy = false;

function save() {
  try {
    localStorage.setItem(KEY, JSON.stringify(data));
  } catch {
    // Full storage: keep going with what is in memory.
  }
  pub("whales");
}

// Another window (a popped-out panel) refreshed: take its numbers.
window.addEventListener("storage", (e) => {
  if (e.key === KEY) {
    data = load();
    pub("whales");
  }
});

const today = () => new Date().toLocaleDateString("en-CA"); // YYYY-MM-DD, local

// ------------------------------------------------------------------ fetch

let proxy = false; // the Rust side has whales_fetch until it says otherwise

export async function get(url, { body = null, trim = null } = {}) {
  if (proxy) {
    try {
      const text = await call("whales_fetch", { url, body: body ? JSON.stringify(body) : null, trim });
      const j = JSON.parse(text);
      return trim ? trimBoard(j, trim) : j;
    } catch (e) {
      const m = String(e?.message ?? e);
      if (!/not found|unknown command|not allowed|denied/i.test(m)) throw new Error(m);
      proxy = false; // an older build: ask from the page instead
    }
  }
  // A source that never answers must not leave the panel "busy" for good. The leaderboard is a big file.
  const signal = AbortSignal.timeout(/stats-data\./.test(url) ? 180000 : 45000);
  const r = await fetch(url, body ? { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body), signal } : { signal });
  if (!r.ok) throw new Error(`${new URL(url).host} answered ${r.status}`);
  const j = await r.json();
  return trim ? trimBoard(j, trim) : j;
}

const num = (x) => (x == null || x === "" ? 0 : Number(x) || 0);
const wait = (ms) => new Promise((r) => setTimeout(r, ms));

// ------------------------------------------------------------ Hyperliquid

/** Keeps the top rows by account size and by profit over each window. */
export function trimBoard(j, n) {
  const rows = j?.leaderboardRows || [];
  const perf = (r, w) => num((r.windowPerformances || []).find((x) => x[0] === w)?.[1]?.pnl);
  const keep = new Set();
  const top = (score) => [...rows].sort((a, b) => score(b) - score(a)).slice(0, n).forEach((r) => keep.add(r));
  top((r) => num(r.accountValue));
  for (const w of ["day", "week", "month", "allTime"]) top((r) => perf(r, w));
  return { leaderboardRows: rows.filter((r) => keep.has(r)) };
}

function boardRow(r) {
  const w = Object.fromEntries((r.windowPerformances || []).map(([k, v]) => [k, v || {}]));
  return {
    addr: String(r.ethAddress || "").toLowerCase(),
    name: r.displayName || null,
    value: num(r.accountValue),
    day: num(w.day?.pnl), week: num(w.week?.pnl), month: num(w.month?.pnl), all: num(w.allTime?.pnl),
    roiDay: num(w.day?.roi), roiWeek: num(w.week?.roi), roiMonth: num(w.month?.roi), roiAll: num(w.allTime?.roi),
    vlmMonth: num(w.month?.vlm),
  };
}

async function loadBoard() {
  const j = await get(HL_BOARD, { trim: TOP });
  const rows = (j.leaderboardRows || []).map(boardRow).filter((r) => r.addr);
  if (!rows.length) throw new Error("Hyperliquid sent an empty leaderboard");
  data.board = rows;
}

export async function loadPositions(addr) {
  const s = await get(HL_INFO, { body: { type: "clearinghouseState", user: addr } });
  const ps = (s.assetPositions || []).map(({ position: p }) => ({
    coin: p.coin,
    size: num(p.szi),
    value: Math.abs(num(p.positionValue)),
    entry: num(p.entryPx),
    liq: p.liquidationPx == null ? null : num(p.liquidationPx),
    upnl: num(p.unrealizedPnl),
    lev: Number(p.leverage?.value) || null,
    roe: num(p.returnOnEquity),
  })).filter((p) => p.size !== 0).sort((a, b) => b.value - a.value);
  data.positions[addr] = { at: Date.now(), equity: num(s.marginSummary?.accountValue), ps };
  return data.positions[addr];
}

/** Whales whose positions make the "Whale bets" page: the biggest accounts. */
export const betWhales = () => [...data.board].sort((a, b) => b.value - a.value).slice(0, POS_WHALES);

async function loadAllPositions() {
  const list = betWhales();
  let fails = 0;
  for (const w of list) {
    try {
      await loadPositions(w.addr);
    } catch {
      fails++;
    }
    await wait(120); // weight 2 each against 1200 a minute: far inside the limit
  }
  // Drop positions of wallets that left the list.
  const keepAddr = new Set(list.map((w) => w.addr));
  for (const a of Object.keys(data.positions)) if (!keepAddr.has(a) && Date.now() - data.positions[a].at > DAY) delete data.positions[a];
  if (fails === list.length && list.length) throw new Error("Hyperliquid did not send any positions");
}

async function loadPrices() {
  const m = await get(HL_INFO, { body: { type: "allMids" } });
  const p = {};
  for (const [k, v] of Object.entries(m)) if (!k.startsWith("@")) p[k] = num(v);
  if (!p.BTC) throw new Error("no BTC price from Hyperliquid");
  data.prices = p;
}

// ------------------------------------------------- long and short history
//
// Every trade a whale makes on Hyperliquid comes with the position it had
// before the trade (startPosition). Walking a whale's trades of the last
// 7 days rebuilds its position in each coin hour by hour; adding up the
// biggest whales gives their total long and short over time. The same
// trades, merged per order, make the list of whale moves.

async function fillsOf(addr, start) {
  const all = [];
  let from = start;
  for (let page = 0; page < 5; page++) {
    const part = await get(HL_INFO, { body: { type: "userFillsByTime", user: addr, startTime: from, aggregateByTime: true } });
    all.push(...part);
    if (part.length < 2000) break;
    from = part[part.length - 1].time + 1;
    await wait(6500); // a full page weighs ~120 of the 1200 a minute
  }
  return all.filter((f) => !String(f.coin).startsWith("@")); // perps only
}

async function loadHistory() {
  const now = Date.now();
  const H = 3600e3;
  const hours = HIST_DAYS * 24;
  const t0 = Math.floor(now / H) * H - hours * H;
  const grid = {};
  const events = [];
  let ok = 0;
  const whales = betWhales();
  for (const w of whales) {
    let fills;
    try {
      fills = await fillsOf(w.addr, t0);
      ok++;
    } catch {
      await wait(2000);
      continue;
    }
    // Moves: one per order and direction.
    const orders = new Map();
    for (const f of fills) {
      const k = `${f.oid}:${f.dir}`;
      const x = orders.get(k) || { addr: w.addr, coin: f.coin, dir: f.dir, time: f.time, sz: 0, ntl: 0, pnl: 0, liq: false };
      const sz = num(f.sz);
      x.sz += sz;
      x.ntl += sz * num(f.px);
      x.pnl += num(f.closedPnl);
      x.time = Math.max(x.time, f.time);
      x.liq = x.liq || !!f.liquidation;
      orders.set(k, x);
    }
    for (const x of orders.values()) if (x.ntl >= MIN_MOVE) events.push({ ...x, px: x.ntl / x.sz });
    // Position per coin, hour by hour.
    const held = new Map((data.positions[w.addr]?.ps || []).map((p) => [p.coin, p.size]));
    const byCoin = new Map();
    for (const f of fills) (byCoin.get(f.coin) || byCoin.set(f.coin, []).get(f.coin)).push(f);
    for (const coin of new Set([...held.keys(), ...byCoin.keys()])) {
      const fs = (byCoin.get(coin) || []).sort((a, b) => a.time - b.time);
      let pos = fs.length ? num(fs[0].startPosition) : held.get(coin) || 0;
      let j = 0;
      const g = (grid[coin] ||= { long: new Array(hours + 1).fill(0), short: new Array(hours + 1).fill(0) });
      for (let h = 0; h <= hours; h++) {
        const t = t0 + h * H;
        while (j < fs.length && fs[j].time <= t) {
          const f = fs[j++];
          pos = num(f.startPosition) + (f.side === "B" ? 1 : -1) * num(f.sz);
        }
        if (h === hours) pos = held.get(coin) || 0; // the last hour is the position held now
        if (pos > 0) g.long[h] += pos;
        else g.short[h] -= pos;
      }
    }
    await wait(3500);
  }
  if (!ok && whales.length) throw new Error("Hyperliquid did not send any trade history");
  // Keep the coins the whales hold most, in dollars at today's price.
  const px = data.prices;
  const usd = (coin) => (Math.max(...grid[coin].long) + Math.max(...grid[coin].short)) * (px[coin] || 0);
  const top = Object.keys(grid).filter((c) => px[c]).sort((a, b) => usd(b) - usd(a)).slice(0, 10);
  const r = (v) => Number(v.toPrecision(5));
  data.history = { at: now, t0, hours, coins: Object.fromEntries(top.map((c) => [c, { long: grid[c].long.map(r), short: grid[c].short.map(r) }])) };
  data.events = events.sort((a, b) => b.time - a.time).slice(0, 600);
  data.histAt = now;
}

// ------------------------------------------------------------- Blockchair

const bcTime = (ms) => new Date(ms).toISOString().slice(0, 19).replace("T", " ");
const bcDate = (s) => Date.parse(String(s).replace(" ", "T") + "Z");

async function loadTransfers() {
  const since = encodeURIComponent(bcTime(Date.now() - DAY));
  const btcMin = String(MIN_BTC * 1e8);
  const ethMin = (BigInt(MIN_ETH) * 10n ** 18n).toString();
  const out = [];
  const errs = [];
  try {
    const j = await get(`${BC}/bitcoin/transactions?q=time(${since}..),output_total(${btcMin}..)&s=time(desc)&limit=100`);
    for (const t of j.data || []) {
      if (!t?.hash) continue;
      out.push({ chain: "BTC", hash: t.hash, time: bcDate(t.time), amount: num(t.output_total) / 1e8, usd: num(t.output_total_usd), ins: t.input_count, outs: t.output_count, fee: num(t.fee_usd) });
    }
  } catch (e) {
    errs.push("BTC: " + (e?.message ?? e));
  }
  await wait(2500);
  try {
    const j = await get(`${BC}/ethereum/transactions?q=time(${since}..),value(${ethMin}..)&s=time(desc)&limit=100`);
    for (const t of j.data || []) {
      if (!t?.hash) continue;
      out.push({ chain: "ETH", hash: t.hash, time: bcDate(t.time), amount: num(t.value) / 1e18, usd: num(t.value_usd), from: t.sender, to: t.recipient, failed: !!t.failed });
    }
  } catch (e) {
    errs.push("ETH: " + (e?.message ?? e));
  }
  if (errs.length === 2) throw new Error(errs.join("; "));
  const px = data.prices;
  for (const t of out) if (!t.usd && px[t.chain]) t.usd = t.amount * px[t.chain];
  data.transfers = out.filter((t) => !t.failed).sort((a, b) => b.time - a.time);
  if (errs.length) throw new Error(errs[0]);
}

async function loadRich() {
  try {
    const j = await get(`${BC}/bitcoin/addresses?s=balance(desc)&limit=100`);
    const rows = (j.data || []).map((r) => ({ addr: r.address, btc: num(r.balance) / 1e8 }));
    if (!rows.length) throw new Error("Blockchair sent an empty rich list");
    data.rich = rows;
  } catch (e) {
    // Blockchair limits anonymous readers (HTTP 430 / 429). Fall back to the
    // labelled addresses, read from mempool.space, so the page still has
    // the famous wallets with their names.
    const { curatedRich } = await import("./btc-intel.js");
    const rows = await curatedRich();
    if (!rows.length) throw e;
    data.rich = rows;
    throw new Error(`${e?.message ?? e}. Showing only the labelled wallets, from mempool.space.`);
  }
}

// -------------------------------------------------------------- CoinGecko

async function loadTreasuries() {
  const key = (localStorage.getItem(CG_KEY) || "").trim();
  const q = key ? `?x_cg_demo_api_key=${encodeURIComponent(key)}` : "";
  const out = [];
  const errs = [];
  for (const [entity, coin, sym, kind] of [["companies", "bitcoin", "BTC", "company"], ["governments", "bitcoin", "BTC", "government"], ["companies", "ethereum", "ETH", "company"]]) {
    try {
      const j = await get(`${CG}/${entity}/public_treasury/${coin}${q}`);
      for (const c of j.companies || j.governments || []) {
        out.push({ name: c.name, symbol: c.symbol || null, country: c.country || "", coin: sym, kind, amount: num(c.total_holdings), usd: num(c.total_current_value_usd), cost: num(c.total_entry_value_usd), share: num(c.percentage_of_total_supply) });
      }
    } catch (e) {
      errs.push(`${entity}/${coin}: ${e?.message ?? e}`);
    }
    await wait(1500);
  }
  if (!out.length) throw new Error(errs[0] || "CoinGecko sent nothing" + (key ? "" : " (a free demo key may be needed)"));
  data.treasuries = out.sort((a, b) => b.usd - a.usd);
}

// ---------------------------------------------------------------- refresh

/** "full" renews everything; "live" transfers, prices and positions (and
 * the trade history when it is 3 hours old); "retry" is "live" plus whichever
 * daily source (leaderboard, rich list, treasuries) failed last time. */
export async function refresh(kind = "full") {
  if (busy) return;
  busy = true;
  pub("whales");
  const step = async (name, fn) => {
    try {
      await fn();
      delete data.errs[name];
    } catch (e) {
      data.errs[name] = String(e?.message ?? e);
    }
    save();
  };
  try {
    if (data.sample) Object.assign(data, blank());
    // "retry" runs only the daily steps that failed, so a bad day costs little.
    const redo = (name) => kind === "full" || (kind === "retry" && data.errs[name]);
    if (redo("board")) await step("board", loadBoard);
    await step("prices", loadPrices);
    await step("positions", loadAllPositions);
    await step("transfers", loadTransfers);
    if (redo("rich")) await step("rich", loadRich);
    if (redo("treasuries")) await step("treasuries", loadTreasuries);
    if (kind === "full" || kind === "history" || Date.now() - data.histAt > HIST_EVERY) await step("history", loadHistory);
    const now = Date.now();
    data.liveAt = now;
    if (kind === "full") {
      data.fullAt = now;
      data.day = today();
    }
    // A plain browser with no way out: show the sample so the look can be worked on.
    if (!inApp && !data.board.length && !data.transfers.length) {
      try {
        const { WHALES } = await import("./demo-whales.js");
        Object.assign(data, WHALES(), { sample: true, fullAt: now, liveAt: now, histAt: now, day: today() });
      } catch {
        // No sample file ships with the app; the panel just shows the source errors.
      }
    }
  } finally {
    busy = false;
    save();
  }
}

/** When the next daily renewal is due (ms since epoch). */
export function nextFull() {
  const m = new Date();
  m.setHours(24, 0, 0, 0);
  return data.fullAt ? Math.min(m.getTime(), data.fullAt + DAY) : Date.now();
}

let started = false;

/** Starts the daily (and half-hourly) renewal. Call once, from the main window. */
export function startWhales() {
  if (started) return;
  started = true;
  const tick = () => {
    if (busy || (typeof navigator !== "undefined" && navigator.onLine === false)) return;
    const stale = data.day !== today() || Date.now() - data.fullAt > DAY;
    if (stale) refresh("full");
    else if (Date.now() - data.liveAt > LIVE_EVERY) refresh(data.errs.board || data.errs.rich || data.errs.treasuries ? "retry" : "live");
  };
  setTimeout(tick, 5000);
  setInterval(tick, CHECK_EVERY);
  window.addEventListener("online", tick);
}

/** For a panel in a popped-out window: renew only if nobody has today. */
export function ensureFresh() {
  if (!busy && (data.day !== today() || !data.fullAt)) refresh("full");
}
