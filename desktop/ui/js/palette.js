// Ctrl+K: the command bar. One box to find tickers (by symbol or company
// name, with their logos), switch views, manage tabs and the watchlist,
// and run commands, grouped in categories. Matches the terminal app's
// palette, key for key:
//
//   NVDA AMD TSM     add them all to the watchlist, or open each in a tab
//   + NVDA AMD       add to the watchlist;  - NVDA  take off it
//   > …              commands and actions only;  @ …  tabs only
//   Ctrl+S           the highlighted ticker on or off the watchlist
//   →                everything you can do with the highlighted ticker
//   Shift+Tab        next category (or click one)

import { call } from "./api.js";
import { DOCK, go as goDock } from "./dock.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { logo } from "./logo.js";
import { isBtcAddress } from "./btc-intel.js";
import { openSettings } from "./settings.js";
import {
  RANGES, closeTab, isCrypto, nameOf, newTab, open, openView, pub, pushWants, quote, reopenTab, setRange, state,
  switchTab, toast,
} from "./store.js";

const CATS = [
  ["all", "All"], ["tickers", "Tickers"], ["views", "Views"], ["tabs", "Tabs"], ["chart", "Chart"],
  ["watchlist", "Watchlist"], ["crypto", "Crypto"], ["markets", "Currencies & metals"], ["energy", "Energy"], ["settings", "Settings"],
];
const RANGE_NAMES = { "1d": "1 day", "5d": "5 days", "1m": "1 month", "6m": "6 months", "1y": "1 year", "5y": "5 years" };
const POPULAR = ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "META", "TSLA", "BTC", "ETH", "SPY", "QQQ"];
const COINS = ["BTC", "ETH", "SOL", "XRP", "BNB", "DOGE", "ADA", "AVAX", "LINK", "DOT"];

// ------------------------------------------------------------------ helpers

const looksLikeTicker = (w) => /^[A-Za-z0-9.\-/^=]{1,10}$/.test(w) && /[A-Za-z]/.test(w);
const COMMAND_WORDS = new Set(["chart", "news", "watch", "company", "oil", "macro", "congress", "whales", "whale", "book", "exchanges", "tab", "window", "supply", "hold", "theme", "help", "close", "reopen"]);

/** "NVDA, amd tsm" → ["NVDA", "AMD", "TSM"], or null if any word isn't a ticker. */
function tickerList(text) {
  const words = text.split(/[\s,]+/).filter(Boolean);
  if (!words.length || !words.every(looksLikeTicker)) return null;
  return [...new Set(words.map((w) => w.toUpperCase()))];
}

const joinAnd = (xs) => (xs.length < 2 ? xs.join("") : `${xs.slice(0, -1).join(", ")} and ${xs.at(-1)}`);
const watched = (s) => state.watchlist.includes(s);
// Company names, as searches return them (an empty search gives the
// watchlist's), so rows read "AAPL  Apple".
const NAMES = new Map();

function recent() {
  try {
    return JSON.parse(localStorage.getItem("sontara.recent") || "[]");
  } catch {
    return [];
  }
}

/** Remembers a ticker that was opened from the palette (newest first). */
function remember(s) {
  const list = [s, ...recent().filter((x) => x !== s)].slice(0, 8);
  localStorage.setItem("sontara.recent", JSON.stringify(list));
}

async function watchAdd(list) {
  const fresh = list.filter((s) => !watched(s));
  if (!fresh.length) return toast(list.length === 1 ? `${list[0]} is already on the watchlist.` : "They're all on the watchlist already.", false);
  state.watchlist = await call("watch_add_many", { symbols: fresh }).catch((e) => (toast(e), state.watchlist));
  pub("watchlist");
  toast(`Added ${joinAnd(fresh)} to the watchlist.`, false);
}

async function watchRemove(list) {
  const gone = list.filter(watched);
  if (!gone.length) return toast(list.length === 1 ? `${list[0]} isn't on the watchlist.` : "None of them are on the watchlist.");
  state.watchlist = await call("watch_remove_many", { symbols: gone }).catch((e) => (toast(e), state.watchlist));
  pub("watchlist");
  toast(`Removed ${joinAnd(gone)} from the watchlist.`, false);
}

const toggleWatch = (s) => (watched(s) ? watchRemove([s]) : watchAdd([s]));

function openTicker(s) {
  remember(s);
  open(s);
}

function setBook(from) {
  state.bookMode = "book";
  state.bookFrom = from;
  state.book = null;
  state.prints = [];
  pushWants();
  pub("book");
  pub("prints", 0);
}

function toggleStudy(k) {
  state.studies.has(k) ? state.studies.delete(k) : state.studies.add(k);
  call("set_studies", { studies: [...state.studies] });
  pub("chart");
}

/** One oil tab is enough: go to it if there is one. */
function openOil(scope) {
  // A new oil view starts on the saved scope; an open one is told.
  if (scope) localStorage.setItem("sontara.oil.scope", scope);
  const i = state.tabs.findIndex((t) => t.view === "oil");
  if (i >= 0) switchTab(i);
  else newTab("oil", state.symbol);
  if (scope) setTimeout(() => pub("oil-scope", scope), 0);
}

/** One macro tab is enough, too. */
function openMacro(page) {
  if (page) localStorage.setItem("sontara.macro.page", page);
  const i = state.tabs.findIndex((t) => t.view === "macro");
  if (i >= 0) switchTab(i);
  else newTab("macro", state.symbol);
  if (page) setTimeout(() => pub("macro-page", page), 0);
}

/** One congress tab, on a page and perhaps one stock. */
function openCongress(page, filter) {
  if (page) localStorage.setItem("sontara.congress.page", page);
  if (filter != null) localStorage.setItem("sontara.congress.filter", filter);
  else localStorage.removeItem("sontara.congress.filter");
  const i = state.tabs.findIndex((t) => t.view === "congress");
  if (i >= 0) switchTab(i);
  else newTab("congress", state.symbol);
  setTimeout(() => pub("congress-page", filter ? { page: "trades", filter } : page || "trades"), 0);
}

const GAUGE_WORDS = [[/inflation|prices|cpi/i, "inflation"], [/jobs|unemploy|work/i, "jobs"], [/income|wealth/i, "income"], [/debt/i, "debt"], [/balance|trade|current/i, "balance"]];

const popWindow = (panel, symbol = state.symbol) => call("open_window", { panel, symbol }).catch(toast);

// --------------------------------------------------------------------- rows
// A row: { group, cat, icon | sym, label, cap, hint, key, change, starred,
//          words, run(), newTab(), fill }

function tickerRow(group, s, name) {
  const q = quote(s);
  return {
    group, cat: "tickers", sym: s, label: s, cap: name || NAMES.get(s) || nameOf(s) || (isCrypto(s) ? "Crypto" : ""),
    hint: q ? `${fmt.price(q.price, s)}` : "", change: q?.change_pct, starred: watched(s), words: s,
    run: () => openTicker(s), newTab: () => (remember(s), newTab("dashboard", s)),
  };
}

function views() {
  const now = state.tabs[state.active]?.view;
  const about = {
    F1: "every panel", F2: "the price chart, full size", F3: "sales, profit, cash, valuation", F4: "oil stocks and reserves, with tanks",
    F5: "suppliers and customers, on a map", F6: "headlines", F7: "the biggest crypto accounts, their bets and transfers",
  };
  return DOCK.map((d) => ({
    group: "Views", cat: "views", icon: d.icon, label: d.name, cap: about[d.key], key: d.key,
    hint: d.view && d.view === now ? "showing" : "", words: `view go ${d.view || ""}`, run: () => goDock(d.key),
  }));
}

function tabs() {
  const g = "Tabs";
  const v = state.tabs.length < 2 ? [] : state.tabs.map((t, i) => ({
    group: g, cat: "tabs", icon: t.view === "dashboard" ? "dashboard" : "chart", label: `${t.symbol} · ${t.view}`,
    hint: i === state.active ? "this tab" : "", key: i !== state.active && i < 8 ? String(i + 1) : "",
    words: "tab switch go", run: () => switchTab(i),
  }));
  v.push({ group: g, cat: "tabs", icon: "plus", label: "New tab", key: "Ctrl T", words: "open add", run: () => newTab("dashboard") });
  v.push({ group: g, cat: "tabs", icon: "close", label: "Close this tab", key: "Ctrl W", words: "remove", run: () => closeTab(state.active) });
  if (state.closed.length) v.push({ group: g, cat: "tabs", icon: "restore", label: "Reopen closed tab", key: "Ctrl Shift T", words: "undo", run: () => reopenTab() });
  v.push({ group: g, cat: "tabs", icon: "popout", label: "This tab in its own window", words: "pop out detach", run: () => popWindow(state.tabs[state.active]?.view || "dashboard") });
  return v;
}

function chart() {
  const g = "Chart";
  const s = state.symbol;
  const v = RANGES.map((r) => ({
    group: g, cat: "chart", icon: "clock", label: `Chart ${s} over ${RANGE_NAMES[r]}`, hint: state.range === r ? "showing" : "",
    words: `range period ${r}`, run: () => setRange(r),
  }));
  const line = state.chartStyle === "line";
  v.push({
    group: g, cat: "chart", icon: line ? "candles" : "line", label: line ? "Chart as candles" : "Chart as a line",
    run: () => { state.chartStyle = line ? "candles" : "line"; call("set_chart_style", { style: state.chartStyle }); pub("chart"); },
  });
  for (const [k, name] of [["box", "Darvas boxes and projected boxes"], ["ma", "50/200 day averages"], ["bb", "Bollinger bands"], ["sr", "support and resistance"], ["fib", "Fibonacci retracement"], ["cloud", "Ichimoku cloud"], ["trend", "trend channel"], ["cone", "expected range cone"]]) {
    const on = state.studies.has(k);
    v.push({ group: g, cat: "chart", icon: "stats", label: `${on ? "Hide" : "Show"} ${name}`, hint: on ? "on" : "", words: "study overlay indicator framework theory trading", run: () => toggleStudy(k) });
  }
  v.push({
    group: g, cat: "chart", icon: "value", label: `${state.grahamLine ? "Hide" : "Show"} the Graham value line`, words: "study intrinsic value",
    run: () => { state.grahamLine = !state.grahamLine; localStorage.setItem("sontara.grahamLine", state.grahamLine ? "1" : "0"); pub("chart"); },
  });
  return v;
}

function watchRows(raw) {
  const g = "Watchlist";
  if (/^[+-]\s*$/.test(raw)) {
    // Popular names not watched yet, one key away.
    return POPULAR.filter((s) => !watched(s)).map((s) => ({ ...tickerRow(g, s), cat: "watchlist", label: `Add ${s}`, run: () => watchAdd([s]) }));
  }
  if (/^[+-]/.test(raw)) return [];
  const s = state.symbol;
  return [
    watched(s)
      ? { group: g, cat: "watchlist", icon: "watchlist", off: true, label: `Remove ${s} from the watchlist`, key: "Ctrl S", run: () => watchRemove([s]) }
      : { group: g, cat: "watchlist", icon: "watchlist", label: `Add ${s} to the watchlist`, key: "Ctrl S", run: () => watchAdd([s]) },
    { group: g, cat: "watchlist", icon: "plus", label: "Add several tickers", cap: "type them with spaces: + NVDA AMD TSM", fill: "+ ", words: "many multiple" },
    { group: g, cat: "watchlist", icon: "watchlist", label: "Watchlist in a new tab", run: () => openView("watchlist") },
  ];
}

function crypto(text, cat) {
  const g = "Crypto";
  const v = cat === "crypto" && !text ? COINS.map((s) => ({ ...tickerRow(g, s), cat: "crypto" })) : [];
  const s = state.symbol;
  if (isCrypto(s)) {
    v.push({ group: g, cat: "crypto", icon: "book", label: `${s} order book from all ten exchanges`, words: "combined merged depth", run: () => setBook("all") });
    v.push({ group: g, cat: "crypto", icon: "compare", label: `${s} price on every exchange`, words: "compare venues spread", run: () => { state.bookMode = "compare"; pushWants(); pub("book"); } });
    v.push({ group: g, cat: "crypto", icon: "book", label: `${s} order book from the best exchange`, words: "auto binance", run: () => setBook("auto") });
    for (const x of state.venues) v.push({ group: g, cat: "crypto", icon: "book", label: `${s} order book from ${x.name}`, words: "exchange venue", run: () => setBook(x.name.toLowerCase()) });
  } else {
    v.push({ group: g, cat: "crypto", icon: "coin", label: "Open Bitcoin", words: "btc coin", run: () => openTicker("BTC") });
  }
  return v;
}

/** Currencies and metals: gold and silver first, then the pairs. */
function markets(text, cat) {
  const v = [];
  if (cat === "markets" && !text) {
    for (const m of state.markets.values()) v.push({ ...tickerRow(m.kind === "metal" ? "Metals" : "Currencies", m.symbol, m.name), cat: "markets" });
  } else {
    v.push({ group: "Currencies & metals", cat: "markets", icon: "coin", label: "Open gold", words: "xau gold metal bullion commodity", run: () => openTicker("GC=F") });
    v.push({ group: "Currencies & metals", cat: "markets", icon: "coin", label: "Open silver", words: "xag silver metal commodity", run: () => openTicker("SI=F") });
    v.push({ group: "Currencies & metals", cat: "markets", icon: "coin", label: "Open EUR/USD", words: "euro dollar eurusd forex currency fx exchange rate", run: () => openTicker("EURUSD=X") });
  }
  return v;
}

/** One whales tab, on a page. */
function openWhales(page) {
  if (page) localStorage.setItem("sontara.whales.page", page);
  const i = state.tabs.findIndex((t) => t.view === "whales");
  if (i >= 0) switchTab(i);
  else newTab("whales", state.symbol);
  setTimeout(() => pub("whales-page", page || "whales"), 0);
}

function whaleItems() {
  const g = "Views";
  const c = (label, cap, words, page) => ({ group: g, cat: "views", icon: "whales", label, cap, words: `whales whale crypto smart money hyperliquid ${words}`, run: () => openWhales(page) });
  return [
    c("Crypto whales", "the biggest Hyperliquid accounts", "top rich big", "whales"),
    c("Most profitable crypto traders", "ranked by profit: 24h, 7d, 30d, all time", "winners pnl best successful leaderboard", "winners"),
    c("Whale bets", "what the biggest whales are long and short", "positions long short positioning", "bets"),
    c("Big crypto transfers", "BTC and ETH whale moves in the last 24h", "whale alert transactions moves onchain", "moves"),
    c("Bitcoin rich list", "the 100 largest BTC addresses", "richest addresses btc", "rich"),
    c("Investigate a Bitcoin address", "who might own it: exchange, miner, holder", "identity owner wallet address attribution who is", "investigate"),
    c("Crypto treasuries", "companies and governments holding BTC and ETH", "treasury companies governments microstrategy", "treasuries"),
  ];
}

function congressItems() {
  const g = "Views";
  const c = (label, cap, words, page) => ({ group: g, cat: "views", icon: "congress", label, cap, words: `congress senate house stock act politicians ${words}`, run: () => openCongress(page) });
  return [
    c("Congress trades", "stocks members of Congress buy and sell", "capitol insider pelosi", "trades"),
    c("Stocks Congress trades most", "ranked by how many members trade them", "tickers hot", "tickers"),
    c("Members of Congress who trade most", "ranked by estimated dollars", "members", "people"),
    c("Trump trades", "what President Trump buys and sells, from his OGE 278-T reports", "trump president potus white house executive oge 278-t", "trump"),
    c("Member portfolio and trade history", "search any member of Congress, or Trump", "profile portfolio holdings history politician pelosi", "member"),
  ];
}

function energy() {
  const g = "Energy";
  const m = (label, cap, words, page) => ({ group: g, cat: "energy", icon: "macro", label, cap, words: `macro economy ${words}`, run: () => openMacro(page) });
  return [
    m("Growth around the world", "GDP by country, World Bank", "gdp", "growth"),
    m("Inflation around the world", "prices by country, World Bank", "cpi prices", "inflation"),
    m("Unemployment around the world", "jobs by country, World Bank", "jobs work", "jobs"),
    m("Income per person", "what an economy produces per head", "wealth gdp", "income"),
    m("Public debt and the current account", "government debt, World Bank", "debt balance trade", "debt"),
    m("Prices in Europe, month by month", "every European country, Eurostat", "eurostat hicp euro", "europe"),
    m("Armenia's economy", "Armstat and the World Bank", "armstat", "armenia"),
    { group: g, cat: "energy", icon: "oil", label: "Oil stocks in Europe", cap: "days of fuel, by country", words: "fuel map eu", run: () => openOil("europe") },
    { group: g, cat: "energy", icon: "oil", label: "Strategic oil reserves of the world", cap: "barrels held, with tanks", words: "spr map reserves world china", run: () => openOil("reserves") },
    { group: g, cat: "energy", icon: "oil", label: "Oil in storage, every country", cap: "crude and fuels, JODI monthly", words: "stocks storage jodi russia world", run: () => openOil("stocks") },
    { group: g, cat: "energy", icon: "oil", label: "Oil in the ground", cap: "proved reserves by country", words: "proved reserves ground fields venezuela", run: () => openOil("ground") },
    { group: g, cat: "energy", icon: "popout", label: "Oil map in its own window", words: "energy pop", run: () => popWindow("oil") },
  ];
}

function panels() {
  const g = "Panels";
  return [["chart", "Chart"], ["book", "Order book"], ["trades", "Trades"], ["news", "News"], ["stats", "Key stats"], ["company", "Company and Graham value"], ["watchlist", "Watchlist"], ["movers", "Movers"], ["portfolio", "Portfolio"], ["supply", "Supply chain map"]].flatMap(([p, name]) => [
    { group: g, cat: "views", icon: p === "trades" ? "trades" : p, label: `${name} tab`, words: `open panel ${p}`, run: () => openView(p) },
    { group: g, cat: "views", icon: "popout", label: `${name} in a new window`, words: `pop ${p}`, run: () => popWindow(p) },
  ]);
}

function settings() {
  const g = "Settings";
  return [
    { group: g, cat: "settings", icon: "settings", label: "Settings and API keys", key: "Ctrl ,", words: "alpaca finnhub keys", run: () => openSettings() },
    { group: g, cat: "settings", icon: "help", label: "Help: every key", key: "?", run: () => import("./keys.js").then((k) => k.showHelp()) },
  ];
}

/** Everything that can be done with one ticker (→ on its row). */
function tickerActions(s) {
  const g = "Actions";
  const coin = isCrypto(s);
  const row = (ic, label, run, extra = {}) => ({ group: g, cat: "tickers", icon: ic, label, run, ...extra });
  const v = [
    row("open", `Open ${s}`, () => openTicker(s), { key: "Enter" }),
    row("plus", "Open in a new tab", () => (remember(s), newTab("dashboard", s)), { key: "Ctrl Enter" }),
    row("popout", "Open in its own window", () => popWindow("dashboard", s)),
    watched(s)
      ? row("watchlist", "Remove from the watchlist", () => watchRemove([s]), { key: "Ctrl S", off: true })
      : row("watchlist", "Add to the watchlist", () => watchAdd([s]), { key: "Ctrl S" }),
    row("clock", "Chart: today", () => (open(s), setRange("1d"))),
    row("clock", "Chart: five years", () => (open(s), setRange("5y"))),
    row("news", "News", () => openView("news", s)),
  ];
  if (coin) {
    v.push(row("book", "Order book from all ten exchanges", () => (open(s), setBook("all"))));
    v.push(row("compare", "Price on every exchange", () => { open(s); state.bookMode = "compare"; pushWants(); pub("book"); }));
  } else {
    v.push(row("company", "Company and Graham value", () => openView("company", s)));
    v.push(row("book", "Order book and trades", () => openView("book", s)));
  }
  v.push(row("chart", "Chart in its own window", () => popWindow("chart", s)));
  return v;
}

// --------------------------------------------------------------- typed lines

/** What the typed text itself would do: several tickers, `+`/`-`, or a
 * command from the terminal app's language. */
function topMatch(text, hits) {
  const g = "Top match";
  const t = text.trim();
  const plus = /^\+/.test(t);
  const minus = /^-/.test(t);
  if (plus || minus) {
    const list = tickerList(t.slice(1));
    if (!list) return [];
    if (minus) return [{ group: g, cat: "watchlist", icon: "watchlist", off: true, label: `Remove ${joinAnd(list)} from the watchlist`, run: () => watchRemove(list) }];
    const fresh = list.filter((s) => !watched(s));
    return [{
      group: g, cat: "watchlist", icon: "watchlist", label: fresh.length ? `Add ${joinAnd(fresh)} to the watchlist` : `${joinAnd(list)} already on the watchlist`,
      run: () => watchAdd(list),
    }];
  }
  const words = t.split(/\s+/);
  const head = words[0].toLowerCase();
  const arg = (words[1] || "").toUpperCase();
  if (!COMMAND_WORDS.has(head)) {
    const list = tickerList(t);
    if (list && list.length >= 2) {
      const fresh = list.filter((s) => !watched(s));
      return [
        fresh.length
          ? { group: g, cat: "watchlist", icon: "watchlist", label: `Add ${joinAnd(fresh)} to the watchlist`, cap: fresh.length < list.length ? "the rest are on it already" : "", run: () => watchAdd(fresh) }
          : { group: g, cat: "watchlist", icon: "watchlist", off: true, label: `Remove ${joinAnd(list)} from the watchlist`, cap: "all are on it", run: () => watchRemove(list) },
        { group: g, cat: "tabs", icon: "plus", label: `Open ${joinAnd(list)}, each in a new tab`, run: () => list.forEach((s) => (remember(s), newTab("dashboard", s))) },
        ...list.map((s) => tickerRow(g, s)),
      ];
    }
    if (list && list.length === 1) {
      const w = list[0];
      // A company name that also looks like a ticker ("apple"): the
      // company first, the word as a ticker second.
      const known = hits.some((h) => h.symbol === w && h.name);
      const best = hits.find((h) => h.symbol !== w && h.name);
      if (!known && best) {
        return [
          { ...tickerRow(g, best.symbol, best.name), label: `Open ${best.symbol}` },
          { group: g, cat: "tickers", icon: "open", rawSym: w, label: `Open “${w}” as a ticker`, cap: "if it's a ticker Sontara doesn't know by name", run: () => openTicker(w) },
        ];
      }
      return [{ ...tickerRow(g, w), label: `Open ${w}` }];
    }
    return [];
  }
  const run = (label, fn, ic = "open") => [{ group: g, cat: "all", icon: ic, label, run: fn }];
  switch (head) {
    case "watch": {
      const rm = /^(rm|remove|-)$/i.test(words[1] || "");
      const list = tickerList(words.slice(/^(add|rm|remove|\+|-)$/i.test(words[1] || "") ? 2 : 1).join(" "));
      if (!list) return [];
      return rm ? run(`Remove ${joinAnd(list)} from the watchlist`, () => watchRemove(list), "watchlist") : run(`Add ${joinAnd(list)} to the watchlist`, () => watchAdd(list), "watchlist");
    }
    case "chart": {
      if (!arg) return [];
      const r = RANGES.includes((words[2] || "").toLowerCase()) ? words[2].toLowerCase() : null;
      return run(`Chart ${arg}${r ? " over " + RANGE_NAMES[r] : ""}`, () => { openTicker(arg); openView("chart", arg); if (r) setRange(r); }, "chart");
    }
    case "news": return run(`News${arg ? " for " + arg : ""}`, () => openView("news", arg || state.symbol), "news");
    case "company": return run(`Company: ${arg || state.symbol}`, () => openView("company", arg || state.symbol), "company");
    case "whales":
    case "whale": {
      const addr = words[1] || ""; if (isBtcAddress(addr)) return run(`Investigate ${addr.slice(0, 8)}…${addr.slice(-4)}`, () => { openWhales("investigate"); setTimeout(() => pub("whales-investigate", addr), 80); }, "whales");
      const page = /profit|win|best|pnl|lead/i.test(t) ? "winners" : /bet|pos|long|short/i.test(t) ? "bets" : /move|trans|alert|tx/i.test(t) ? "moves" : /rich|btc/i.test(t) ? "rich" : /treas|compan|gov/i.test(t) ? "treasuries" : "whales";
      return run(`Whales: ${page}`, () => openWhales(page), "whales");
    }
    case "congress":
    case "cong": {
      const page = /stock|ticker|hot|top/i.test(t) ? "tickers" : /people|member|who/i.test(t) ? "people" : "trades";
      const sym = looksLikeTicker(arg) && !/^(stocks?|tickers?|people|members?|trades?|hot|top|who)$/i.test(arg) ? arg.toUpperCase() : null;
      const who = (words.slice(1).join(" ") || "").trim();
      const nameLike = who.length > 2 && !/^(stocks?|tickers?|people|members?|trades?|hot|top|who|trump)$/i.test(who) && (words.length > 2 || (who.length > 4 && who !== who.toUpperCase()));
      if (nameLike) return run(`Congress profile: ${who}`, () => { openCongress("member"); setTimeout(() => pub("congress-find", who), 80); }, "congress");
      if (/^trump$/i.test(who)) return run("Trump: portfolio and trades", () => { openCongress("member"); setTimeout(() => pub("congress-find", "trump"), 80); }, "congress");
      return run(sym ? `Congress trades in ${sym}` : `Congress: ${page}`, () => openCongress(page, sym), "congress");
    }
    case "macro":
    case "eco": {
      const page = (GAUGE_WORDS.find(([re]) => re.test(t)) || [null, /europe|eurostat/i.test(t) ? "europe" : /armenia|armstat/i.test(t) ? "armenia" : "growth"])[1];
      return run(`Macro: ${page}`, () => openMacro(page), "macro");
    }
    case "oil": {
      const scope = /ground|proved|proven/i.test(t) ? "ground" : /stock|storage|jodi/i.test(t) ? "stocks" : /world|spr|reserve/i.test(t) ? "reserves" : "europe";
      const label = { europe: "Oil stocks in Europe", reserves: "Strategic oil reserves of the world", stocks: "Oil in storage, every country", ground: "Oil in the ground" }[scope];
      return run(label, () => openOil(scope), "oil");
    }
    case "book":
    case "exchanges": return run(`${head === "book" ? "Order book" : "Exchange prices"}${arg ? " for " + arg : ""}`, () => { if (arg) open(arg); openView("book", arg || state.symbol); if (head === "exchanges") { state.bookMode = "compare"; pushWants(); pub("book"); } }, "book");
    case "tab": return run(`New tab${arg ? ": " + arg : ""}`, () => newTab("dashboard", arg || state.symbol), "plus");
    case "window": return run(`${words[1] || "This tab"} in its own window`, () => popWindow((words[1] || "dashboard").toLowerCase(), (words[2] || state.symbol).toUpperCase()), "popout");
    case "close": return run("Close this tab", () => closeTab(state.active), "close");
    case "reopen": return run("Reopen closed tab", () => reopenTab(), "restore");
    case "help": return run("Help: every key", () => import("./keys.js").then((k) => k.showHelp()), "help");
    default: return [];
  }
}

// --------------------------------------------------------------- searching

/** How well `q` matches `text`: 0 for none (the terminal app's scoring). */
function score(q, text) {
  if (!q || !text) return 0;
  q = q.toLowerCase();
  const t = text.toLowerCase();
  if (t === q) return 1000;
  if (t.startsWith(q)) return 800 - t.length;
  const i = t.indexOf(q);
  if (i >= 0) return (i === 0 || !/[a-z0-9]/.test(t[i - 1]) ? 600 : 400) - i;
  let at = 0;
  let s = 200;
  for (const c of q.replace(/\s/g, "")) {
    const found = t.indexOf(c, at);
    if (found < 0) return 0;
    s += found === 0 || !/[a-z0-9]/.test(t[found - 1]) ? 10 : -Math.min(found - at, 8);
    at = found + 1;
  }
  return Math.max(1, s);
}

function ranked(rows, q) {
  if (!q) return rows;
  return rows
    .map((r) => [Math.max(score(q, r.label), score(q, r.words) - 5, score(q, r.cap) - 10), r])
    .filter(([s]) => s > 0)
    .sort((a, b) => b[0] - a[0])
    .map(([, r]) => r);
}

/** Every row for what's typed, in category `cat`, or one ticker's actions. */
function build(raw, cat, sub, hits) {
  if (sub) return ranked(tickerActions(sub), raw.trim());
  let text = raw.trim();
  let only = null;
  if (text.startsWith(">")) (only = "commands"), (text = text.slice(1).trim());
  else if (text.startsWith("@")) (cat = "tabs"), (text = text.slice(1).trim());
  else if (/^[+-]/.test(text)) cat = "watchlist";
  const pm = /^[+-]/.test(text);
  const out = only || !text ? [] : topMatch(text, hits);
  const groups = [];
  if (!only) {
    if (!text) groups.push(recent().filter((s) => s !== state.symbol).slice(0, 4).map((s) => tickerRow("Recent", s)));
    // Tickers: the watchlist (and holdings), or what the search found.
    const tick = text && !pm
      ? hits.map((h) => tickerRow("Tickers", h.symbol, h.name))
      : (cat === "all" ? state.watchlist.slice(0, 6) : state.watchlist).map((s) => tickerRow("Tickers", s));
    groups.push(tick);
    groups.push(views());
  }
  groups.push(tabs(), chart(), watchRows(raw.trim()), crypto(text, cat), markets(text, cat), whaleItems(), congressItems(), energy(), panels(), settings());
  for (const g of groups) {
    const rows = g.filter((r) => cat === "all" || r.cat === cat);
    // Ticker rows from search are already matched (by name too).
    out.push(...(rows[0]?.group === "Tickers" && text ? rows : ranked(rows, pm ? "" : text)));
  }
  // A ticker shouldn't show twice (top match and the search).
  const seen = new Set();
  return out.filter((r) => {
    const sym = r.sym || r.rawSym;
    if (!sym || (r.group === "Top match" && r.sym && !r.label.startsWith("Open "))) return true;
    const k = sym + (r.label.startsWith("Add ") ? "+" : "");
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

// -------------------------------------------------------------- the window

export function openPalette(initial = "", { hint = "" } = {}) {
  if (document.querySelector(".overlay")) return;
  const ov = document.createElement("div");
  ov.className = "overlay";
  ov.innerHTML = `<div class="palette cb" role="dialog" aria-label="Command bar">
    <div class="cb-in">${icon("search", "ic cb-glass")}<span class="cb-crumb"></span><input placeholder="Search tickers, companies, views and commands" spellcheck="false" aria-label="Search"><span class="kbd">Esc</span></div>
    ${hint ? `<div class="pal-hint">${fmt.esc(hint)}</div>` : ""}
    <div class="cb-cats" role="tablist"></div>
    <div class="list" role="listbox"></div>
    <div class="foot"></div></div>`;
  document.body.appendChild(ov);
  const input = ov.querySelector("input");
  const listEl = ov.querySelector(".list");
  const catsEl = ov.querySelector(".cb-cats");
  const crumb = ov.querySelector(".cb-crumb");
  const foot = ov.querySelector(".foot");
  let items = [];
  let sel = 0;
  let seq = 0;
  let cat = "all";
  let sub = null; // the ticker whose actions are listed
  let hits = [];
  const close = () => ov.remove();
  ov.addEventListener("mousedown", (e) => e.target === ov && close());

  const paintCats = () => {
    if (sub) {
      const q = quote(sub);
      catsEl.innerHTML = `<div class="cb-sub"><span class="cb-sub-logo"></span><div><b>${fmt.esc(sub)}</b> <span class="dim">${fmt.esc(nameOf(sub) || "")}</span></div>
        ${q ? `<span class="num">${fmt.price(q.price, sub)}</span><span class="num ${fmt.tone(q.change_pct)}">${fmt.pct(q.change_pct)}</span>` : ""}
        <button class="cb-star${watched(sub) ? " on" : ""}" title="On or off the watchlist (Ctrl+S)">${icon("watchlist")}<span>${watched(sub) ? "On the watchlist" : "Add to watchlist"}</span></button></div>`;
      catsEl.querySelector(".cb-sub-logo").replaceWith(logo(sub, 28));
      catsEl.querySelector(".cb-star").onclick = async () => { await toggleWatch(sub); render(); };
      return;
    }
    const tips = input.value ? "" : `<span class="cb-tips" title="Shortcuts: + NVDA AMD adds to the watchlist, > lists commands, @ lists tabs"><b>+</b>watch<b>&gt;</b>commands<b>@</b>tabs</span>`;
    catsEl.innerHTML = CATS.map(([k, name]) => `<button class="cb-cat${k === cat ? " on" : ""}" data-cat="${k}" role="tab" aria-selected="${k === cat}">${name}</button>`).join("") + tips;
    catsEl.querySelectorAll(".cb-cat").forEach((b) => (b.onclick = () => { cat = b.dataset.cat; sel = 0; render(); input.focus(); }));
  };

  const paintFoot = () => {
    const it = items[sel];
    const k = (key, what) => `<span><span class="kbd">${key}</span> ${what}</span>`;
    let keys = [k("↑↓", "move"), k("Enter", "run")];
    if (sub) keys.push(k("←", "back"));
    else if (it?.sym) keys = [k("↑↓", "move"), k("Enter", "open"), k("Ctrl Enter", "new tab"), k("→", "actions"), k("Ctrl S", "watchlist")];
    if (!sub) keys.push(k("Shift Tab", "category"));
    foot.innerHTML = keys.join("");
  };

  const rowHtml = (it, i) => {
    const glyph = it.sym ? `<span class="cb-logo" data-sym="${fmt.esc(it.sym)}"></span>` : `<span class="cb-ic">${icon(it.icon)}</span>`;
    const label = it.sym && !/\s/.test(it.label) ? `<b>${fmt.esc(it.label)}</b>` : fmt.esc(it.label);
    const right = [];
    if (it.hint) right.push(`<span class="cb-hint num ${it.change != null ? "" : "dim"}">${fmt.esc(it.hint)}</span>`);
    if (it.change != null) right.push(`<span class="cb-chg num ${fmt.tone(it.change)}">${fmt.pct(it.change)}</span>`);
    if (it.starred != null) right.push(`<button class="cb-star mini${it.starred ? " on" : ""}" data-star="${i}" title="${it.starred ? "Remove from" : "Add to"} the watchlist (Ctrl+S)">${icon("watchlist")}</button>`);
    if (it.key) right.push(`<span class="kbd">${fmt.esc(it.key)}</span>`);
    return `<div class="res${i === sel ? " sel" : ""}${it.off ? " off" : ""}" data-i="${i}" role="option" aria-selected="${i === sel}">${glyph}
      <div class="cb-text"><div class="t">${label}</div>${it.cap ? `<div class="cap">${fmt.esc(it.cap)}</div>` : ""}</div>
      <div class="cb-right">${right.join("")}</div></div>`;
  };

  const render = () => {
    items = build(input.value, cat, sub, hits);
    sel = Math.min(sel, Math.max(0, items.length - 1));
    crumb.innerHTML = sub ? `<span class="cb-chip">${fmt.esc(sub)}</span><span class="dim">›</span>` : "";
    input.placeholder = sub ? "What do you want to do with it?" : cat === "all" ? "Search tickers, companies, views and commands" : `Search ${CATS.find((c) => c[0] === cat)[1].toLowerCase()}`;
    paintCats();
    let html = "";
    let group = "";
    items.forEach((it, i) => {
      if (it.group !== group) html += `<div class="sec">${fmt.esc((group = it.group))}</div>`;
      html += rowHtml(it, i);
    });
    listEl.innerHTML = html || `<div class="empty">${input.value.trim() ? "Nothing matches. Try a ticker, a company name or a command." : ""}</div>`;
    listEl.querySelectorAll(".cb-logo").forEach((s) => s.replaceWith(logo(s.dataset.sym, 30)));
    listEl.querySelectorAll(".res").forEach((d) => {
      d.onmousemove = () => { if (sel !== +d.dataset.i) { sel = +d.dataset.i; paintSel(); } };
      d.onclick = (e) => {
        if (e.target.closest("[data-star]")) return;
        run(items[+d.dataset.i], e.ctrlKey || e.metaKey);
      };
    });
    listEl.querySelectorAll("[data-star]").forEach((b) => (b.onclick = async () => { await toggleWatch(items[+b.dataset.star].sym); render(); }));
    paintSel();
  };
  const paintSel = () => {
    listEl.querySelectorAll(".res").forEach((d) => {
      const on = +d.dataset.i === sel;
      d.classList.toggle("sel", on);
      d.setAttribute("aria-selected", on);
    });
    listEl.querySelector(".res.sel")?.scrollIntoView({ block: "nearest" });
    paintFoot();
  };

  const run = (it, inNewTab = false) => {
    if (!it) {
      const t = input.value.trim();
      if (t && looksLikeTicker(t)) (close(), openTicker(t.toUpperCase()));
      return;
    }
    if (it.fill && !it.run) {
      input.value = it.fill;
      sub = null;
      return update();
    }
    close();
    if (inNewTab && it.newTab) it.newTab();
    else it.run();
  };

  const update = async () => {
    const q = input.value.trim().replace(/^[>@]/, "");
    const my = ++seq;
    const words = !sub && !/^[+-]/.test(q) ? q : "";
    const found = await call("search", { query: words }).catch(() => []);
    if (my !== seq) return;
    for (const h of found) if (h.name) NAMES.set(h.symbol, h.name);
    hits = words ? found.filter((h) => !/\s/.test(h.symbol)) : [];
    sel = 0;
    render();
  };
  input.addEventListener("input", update);
  const move = (step) => {
    sel = Math.max(0, Math.min(items.length - 1, sel + step));
    paintSel();
  };
  const back = () => {
    sub = null;
    input.value = "";
    update();
  };
  // The terminal palette's keys: ↑↓ or Ctrl+P/N, PgUp/PgDn, Ctrl+U clears,
  // Tab fills in, Shift+Tab changes category, → a ticker's actions.
  input.addEventListener("keydown", (e) => {
    const ctrl = e.ctrlKey || e.metaKey;
    const k = e.key;
    const it = items[sel];
    let used = true;
    if (k === "Escape") sub ? back() : close();
    else if (k === "ArrowDown" || (ctrl && k === "n")) move(1);
    else if (k === "ArrowUp" || (ctrl && k === "p")) move(-1);
    else if (k === "PageDown") move(8);
    else if (k === "PageUp") move(-8);
    else if (ctrl && k === "u") {
      input.value = "";
      update();
    } else if (ctrl && k.toLowerCase() === "s") {
      const s = it?.sym || sub;
      if (s) toggleWatch(s).then(render);
      else toast("Ctrl+S works on a ticker: highlight one first.", false);
    } else if (k === "Tab" && e.shiftKey) {
      if (!sub) {
        const i = CATS.findIndex((c) => c[0] === cat);
        cat = CATS[(i + 1) % CATS.length][0];
        sel = 0;
        render();
      }
    } else if (k === "Tab") {
      if (it?.fill) input.value = it.fill;
      else if (it?.sym) input.value = it.sym + " ";
      else used = false;
      if (used) (sub = null), update();
    } else if (k === "ArrowRight" && !sub && it?.sym && input.selectionStart === input.value.length) {
      sub = it.sym;
      input.value = "";
      update();
    } else if ((k === "ArrowLeft" && sub && !input.value) || (k === "Backspace" && !input.value && (sub || cat !== "all"))) {
      if (sub) back();
      else (cat = "all"), render();
    } else if (k === "Enter") run(it, ctrl);
    else used = false;
    if (used) e.preventDefault();
    e.stopPropagation();
  });
  input.value = initial;
  input.focus();
  update();
}
