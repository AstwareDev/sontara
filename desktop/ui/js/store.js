// The app's state, and a tiny publish/subscribe so panels redraw only when
// what they show changed. Everything that arrives from Rust lands here.

import { call, on } from "./api.js";
import { feedSym, fxSymbol, isFx as fxMarket } from "./format.js";

export const state = {
  version: "",
  watchlist: [],
  quotes: new Map(), // feed symbol -> { price, change_pct, source, live }
  feeds: new Map(), // "crypto" | "stocks" | "book" | exchange -> { state, source, text }
  venues: [],
  coins: new Map(), // BTC -> Bitcoin
  markets: new Map(), // GC=F -> { symbol, name, kind: "metal" | "currency" }
  symbol: null, // the ticker on screen
  // Browser-style tabs, as in the terminal app: each shows the whole
  // dashboard or one panel full size, for one ticker.
  tabs: [], // [{ view: "dashboard" | panel id, symbol }]
  active: 0,
  closed: [], // closed tabs, newest last, for Ctrl+Shift+T
  // The panel the keys go to (Tab cycles it), and the row each list's
  // cursor is on, as in the terminal app.
  focus: "watchlist",
  cursor: { watchlist: 0, portfolio: 0, news: 0, company: 0, movers: 0 },
  companyPage: "overview",
  newsScope: "ticker", // "ticker" | "watchlist"
  grahamLine: localStorage.getItem("sontara.grahamLine") !== "0",
  bond: null, // { percent, date } AAA corporate bond yield, for the Graham value
  status: "", // the status bar's message
  range: "6m",
  chartStyle: "candles",
  studies: new Set(["box", "ma"]),
  charts: new Map(), // "AAPL|6m" -> { at, data } | { at, err }
  news: new Map(),
  fundamentals: new Map(),
  financials: new Map(),
  breakdown: new Map(),
  movers: null,
  book: null, // latest book event for state.symbol
  prints: [], // newest first
  bookFrom: "auto", // "auto" | "all" | exchange name
  bookMode: "book", // "book" | "compare"
  venueTickers: new Map(), // exchange -> { ok } | { err }
  keyChecks: new Map(),
  portfolio: { holdings: [], realized: 0 },
  secContact: "",
  hasKeys: true,
  supplyQuotes: [], // companies on the supply map, for live prices
};

export const tab = () => state.tabs[state.active];
export const view = () => tab()?.view || "dashboard";

const subs = new Map();
export function sub(topic, fn) {
  if (!subs.has(topic)) subs.set(topic, new Set());
  subs.get(topic).add(fn);
  return () => subs.get(topic).delete(fn);
}
export function pub(topic, data) {
  (subs.get(topic) || []).forEach((fn) => fn(data));
}

export const isCrypto = (s) => state.coins.has(feedSym(s)) || /-USD$/.test(s || "");
export const quote = (s) => state.quotes.get(feedSym(s));
export const isFx = (s) => fxMarket(s);
/** Coins, currencies and metals have no company, reports or Graham value. */
export const noCompany = (s) => isCrypto(s) || isFx(s);
export const nameOf = (s) => state.coins.get(feedSym(s)) || state.markets.get(String(s).toUpperCase())?.name || state.fundamentals.get(s)?.ok?.name || "";

// --------------------------------------------------------------- requests

const FRESH = { "1d": 60e3, "5d": 5 * 60e3, "1m": 15 * 60e3, "6m": 60 * 60e3, "1y": 60 * 60e3, "5y": 6 * 3600e3 };
const asked = new Map();

/** Asks once, then again only when the answer is older than `ms`. */
function due(key, ms) {
  const t = asked.get(key);
  if (t && Date.now() - t < ms) return false;
  asked.set(key, Date.now());
  return true;
}

export function needChart(symbol, range) {
  if (symbol && due("chart|" + symbol + "|" + range, FRESH[range])) call("chart", { symbol, range }).catch(toast);
}
export function needNews(symbol) {
  if (symbol && due("news|" + symbol, 5 * 60e3)) call("news", { symbol }).catch(toast);
}
export function needFundamentals(symbol) {
  if (symbol && !noCompany(symbol) && due("fund|" + symbol, 3600e3)) call("fundamentals", { symbol }).catch(toast);
}
export function needCompany(symbol) {
  if (symbol && !noCompany(symbol) && due("co|" + symbol, 6 * 3600e3)) call("company", { symbol }).catch(toast);
}
export function needMovers() {
  if (due("movers", 2 * 60e3)) call("movers").catch(toast);
}

/** Opens a ticker in the current tab. */
export function open(symbol) {
  symbol = (symbol || "").trim().toUpperCase();
  symbol = fxSymbol(symbol) || symbol;
  if (!symbol) return;
  if (!state.tabs.length) state.tabs = [{ view: "dashboard", symbol }];
  state.tabs[state.active].symbol = symbol;
  show(symbol);
  pub("tabs");
}

/** Puts a ticker on screen (the active tab's). */
function show(symbol) {
  if (state.symbol !== symbol) {
    state.symbol = symbol;
    state.book = null;
    state.prints = [];
    state.venueTickers = new Map();
    if (!isCrypto(symbol) && state.bookMode === "compare") state.bookMode = "book";
  }
  needChart(symbol, state.range);
  needChart(symbol, "1y");
  needNews(symbol);
  needFundamentals(symbol);
  pushWants();
  pub("symbol", symbol);
}

/** Switches to tab `i`. */
export function switchTab(i) {
  if (!state.tabs[i]) return;
  state.active = i;
  if (state.tabs[i].view !== "dashboard") state.focus = state.tabs[i].view;
  else if (!DASH_ORDER.includes(state.focus)) state.focus = "chart";
  show(state.tabs[i].symbol);
  pushWants();
  pub("tabs");
  pub("view");
}

/** Opens a new tab after the current one and switches to it. */
export function newTab(view = "dashboard", symbol = state.symbol) {
  if (state.tabs.length >= 12) return toast("Twelve tabs is the most. Close one first.");
  state.tabs.splice(state.active + 1, 0, { view, symbol: symbol || "AAPL" });
  switchTab(state.active + 1);
}

/** Switches to a tab showing `view` for the current ticker, opening one if needed. */
export function openView(view, symbol = state.symbol) {
  const i = state.tabs.findIndex((t) => t.view === view && t.symbol === symbol);
  if (i >= 0) switchTab(i);
  else newTab(view, symbol);
}

/** The dock: shows `view` in this tab (or goes to a tab that already
 * shows it), like the terminal app's F keys. */
export function setView(view, symbol = state.symbol) {
  const i = state.tabs.findIndex((t) => t.view === view && (view === "oil" || view === "macro" || view === "congress" || view === "whales" || t.symbol === symbol));
  if (i >= 0) return switchTab(i);
  state.tabs[state.active] = { view, symbol: symbol || "AAPL" };
  const a = state.active;
  state.active = -1;
  switchTab(a);
}

export function closeTab(i) {
  if (state.tabs.length <= 1) return;
  state.closed.push(state.tabs[i]);
  if (state.closed.length > 20) state.closed.shift();
  state.tabs.splice(i, 1);
  const next = i < state.active || state.active >= state.tabs.length ? Math.max(0, state.active - 1) : state.active;
  state.active = -1;
  switchTab(Math.min(next, state.tabs.length - 1));
}

/** Ctrl+Shift+T: brings back the last closed tab, next to this one. */
export function reopenTab() {
  const t = state.closed.pop();
  if (!t) return toast("No closed tabs to bring back.", false);
  newTab(t.view, t.symbol);
}

export function closeOtherTabs(i) {
  state.closed.push(...state.tabs.filter((_, k) => k !== i));
  state.closed = state.closed.slice(-20);
  state.tabs = [state.tabs[i]];
  state.active = -1;
  switchTab(0);
}

export function closeTabsRight(i) {
  const gone = state.tabs.splice(i + 1);
  state.closed = [...state.closed, ...gone].slice(-20);
  if (state.active > i) {
    state.active = -1;
    switchTab(i);
  } else pub("tabs");
}

/** Next or previous tab, wrapping round. */
export function cycleTab(step) {
  const n = state.tabs.length;
  switchTab((((state.active + step) % n) + n) % n);
}

/** Moves the current tab left or right by one. */
export function shiftTab(step) {
  const to = state.active + step;
  if (to >= 0 && to < state.tabs.length) moveTab(state.active, to);
}

export function moveTab(from, to) {
  const current = tab();
  const [t] = state.tabs.splice(from, 1);
  state.tabs.splice(to, 0, t);
  state.active = state.tabs.indexOf(current);
  pub("tabs");
}

/** The dashboard's panels in Tab order, as in the terminal app. */
export const DASH_ORDER = ["watchlist", "portfolio", "chart", "book", "trades", "stats", "news", "movers"];

export function setFocus(p) {
  if (state.focus === p) return;
  state.focus = p;
  pub("focus");
}

export const RANGES = ["1d", "5d", "1m", "6m", "1y", "5y"];

export function setRange(r) {
  state.range = r;
  needChart(state.symbol, r);
  pub("chart");
}

/** Tells Rust what this window shows. */
export function pushWants() {
  const s = state.symbol;
  const bookOn = ["dashboard", "book", "trades"].includes(view());
  const compare = bookOn && state.bookMode === "compare" && isCrypto(s);
  const wants = {
    quotes: [...new Set(state.tabs.map((t) => t.symbol).concat(s ? [s] : [], view() === "supply" ? state.supplyQuotes : []))],
    book: bookOn && !compare && s ? s : null,
    bookFrom: state.bookFrom,
    compare: compare ? s : null,
  };
  call("set_wants", { wants }).catch(toast);
}

// ----------------------------------------------------------------- events

export function toast(msg, err = true) {
  pub("toast", { msg: String(msg?.message ?? msg), err });
}

function result(map, symbol, r) {
  map.set(symbol, r.Ok !== undefined ? { ok: r.Ok, at: Date.now() } : { err: r.Err, at: Date.now() });
}

export function listen() {
  on("quotes", (batch) => {
    for (const q of batch) {
      const before = state.quotes.get(q.symbol);
      state.quotes.set(q.symbol, q);
      pub("quote", { q, before });
    }
    pub("quotes");
  });
  on("feed", (f) => {
    state.feeds.set(f.feed, f);
    pub("feeds");
  });
  on("book", (b) => {
    if (feedSym(b.symbol) !== feedSym(state.symbol)) return;
    state.book = b;
    pub("book");
  });
  on("prints", (p) => {
    if (feedSym(p.symbol) !== feedSym(state.symbol)) return;
    const fresh = p.prints.slice().reverse();
    fresh.forEach((x) => (x.fresh = true));
    state.prints = [...fresh, ...state.prints].slice(0, 200);
    pub("prints", fresh.length);
  });
  on("chart", (c) => {
    if (c.ok) state.charts.set(c.ok.symbol + "|" + c.ok.range, { data: c.ok, at: Date.now() });
    else state.charts.set(c.symbol + "|" + c.range, { err: c.err, at: Date.now() });
    pub("chart");
    pub("stats");
  });
  on("venue-ticker", (t) => {
    if (feedSym(t.symbol) !== feedSym(state.symbol)) return;
    state.venueTickers.set(t.venue, t);
    pub("compare");
  });
  on("update", (u) => {
    const [kind, v] = Object.entries(u)[0] || [];
    switch (kind) {
      case "News": result(state.news, v.symbol, v.result); pub("news"); break;
      case "Fundamentals": result(state.fundamentals, v.symbol, v.result); pub("stats"); break;
      case "Financials": result(state.financials, v.symbol, v.result); pub("company"); break;
      case "Breakdown": result(state.breakdown, v.symbol, v.result); pub("company"); break;
      case "Movers": state.movers = v.Ok !== undefined ? { ok: v.Ok } : { err: v.Err }; pub("movers"); break;
      case "KeyCheck": state.keyChecks.set(v.key, v.result); pub("keycheck", v); break;
      default: break;
    }
  });
}
