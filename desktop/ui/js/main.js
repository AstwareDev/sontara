// Start-up: builds the window (the full Trader layout, or one panel when
// opened as its own window), then wires the top bar, search and settings.

import { call, inApp } from "./api.js";
import * as fmt from "./format.js";
import { PANELS, tabbed, tickerTabs } from "./panels.js";
import { openPalette } from "./palette.js";
import { openSettings } from "./settings.js";
import { listen, open, pub, pushWants, state, sub, toast } from "./store.js";
import { splitter } from "./layout.js";

const ICON_GEAR = '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><circle cx="8" cy="8" r="2.2"/><path d="M8 1.8v1.6M8 12.6v1.6M14.2 8h-1.6M3.4 8H1.8M12.4 3.6l-1.1 1.1M4.7 11.3l-1.1 1.1M12.4 12.4l-1.1-1.1M4.7 4.7 3.6 3.6"/></svg>';
const ICON_SEARCH = '<svg viewBox="0 0 16 16" width="14" height="14" fill="none" stroke="currentColor" stroke-width="1.4"><circle cx="7" cy="7" r="4.5"/><path d="m10.5 10.5 3 3"/></svg>';

const params = new URLSearchParams(location.search);
const soloPanel = params.get("panel");

async function boot() {
  const b = await call("boot");
  state.version = b.version;
  state.watchlist = b.watchlist;
  state.venues = b.venues;
  state.coins = new Map(b.coins);
  state.chartStyle = b.chart_style === "line" ? "line" : "candles";
  state.studies = new Set(b.studies);
  state.secContact = b.sec_contact;
  state.hasKeys = b.has_keys;
  for (const q of b.quotes) if (!state.quotes.has(q.symbol) || q.live) state.quotes.set(fmt.feedSym(q.symbol), q);
  for (const f of b.feeds) state.feeds.set(f.feed, f);
  listen();

  const app = document.getElementById("app");
  if (soloPanel && PANELS[soloPanel]) buildSolo(app, soloPanel);
  else buildMain(app);

  const first = params.get("symbol") || localStorage.getItem("sontara.symbol") || state.watchlist[0] || "AAPL";
  if (!soloPanel) {
    const saved = JSON.parse(localStorage.getItem("sontara.tickers") || "null");
    state.tickers = Array.isArray(saved) && saved.length ? saved.slice(0, 8) : [first];
    state.range = localStorage.getItem("sontara.range") || "6m";
  }
  open(first);
  sub("symbol", (s) => !soloPanel && localStorage.setItem("sontara.symbol", s));
  sub("tickers", () => !soloPanel && localStorage.setItem("sontara.tickers", JSON.stringify(state.tickers)));
  sub("chart", () => !soloPanel && localStorage.setItem("sontara.range", state.range));
  pub("watchlist");
  b.problems.forEach((p) => toast(p));
  if (!b.has_keys && !soloPanel && !localStorage.getItem("sontara.keysOffered")) {
    localStorage.setItem("sontara.keysOffered", "1");
    setTimeout(() => openSettings(true), 600);
  }
}

function topbar() {
  const bar = document.createElement("div");
  bar.className = "topbar";
  bar.innerHTML = `
    <div class="brand"><img src="assets/star.svg" alt=""><span class="word">sontara</span></div>
    <div class="tickers"></div>
    <div class="search" title="Search tickers and commands">${ICON_SEARCH}<span>Search or type a ticker</span><span class="kbd">Ctrl K</span></div>
    <div class="feeds"></div>
    <button class="icon-btn" title="Settings and API keys">${ICON_GEAR}</button>`;
  tickerTabs(bar.querySelector(".tickers"));
  bar.querySelector(".search").onclick = () => openPalette();
  bar.querySelector(".icon-btn").onclick = () => openSettings();
  const feeds = bar.querySelector(".feeds");
  const paintFeeds = () => {
    const pill = (name, label) => {
      const f = state.feeds.get(name);
      const st = f?.state || "connecting";
      const what = f ? (f.state === "down" ? f.text : `${f.state === "live" ? "Live from" : "Connecting to"} ${f.source}`) : "Starting";
      return `<span class="feed-pill" title="${fmt.esc(what)}"><i class="dot ${st}"></i>${label}${f?.source && st === "live" ? ` <span class="dim">${f.source}</span>` : ""}</span>`;
    };
    feeds.innerHTML = pill("stocks", "Stocks") + pill("crypto", "Crypto");
  };
  sub("feeds", paintFeeds);
  paintFeeds();
  return bar;
}

/** The Trader layout: watchlist and movers | chart over stats, news, company
 * and portfolio | order book over trades. Every divider can be dragged. */
function buildMain(app) {
  app.appendChild(topbar());
  const ws = document.createElement("div");
  ws.className = "workspace";
  app.appendChild(ws);

  const left = col("left", 250);
  left.append(PANELS.watchlist());
  const leftLower = PANELS.movers();
  splitRows(left, leftLower, "left", 0.62);

  const center = col("center");
  center.classList.add("grow");
  const chartP = PANELS.chart();
  chartP.classList.add("fill");
  center.append(chartP);
  const lower = tabbed("center", [
    ["stats", "Key stats", PANELS.stats],
    ["news", "News", PANELS.news],
    ["company", "Company", PANELS.company],
    ["portfolio", "Portfolio", PANELS.portfolio],
  ]);
  splitRows(center, lower, "center", 0.64);

  const right = col("right", 340);
  right.append(PANELS.book());
  splitRows(right, PANELS.trades(), "right", 0.6);

  ws.append(left, splitter("v", left, "left", { min: 180, max: 480 }), center, splitter("v", right, "right", { min: 240, max: 560, invert: true }), right);
  ["book", "trades"].forEach((p) => state.showing.add(p));
}

function col(id, width) {
  const c = document.createElement("div");
  c.className = "col";
  if (width) {
    const saved = Number(localStorage.getItem("sontara.w." + id));
    c.style.width = (saved || width) + "px";
    c.style.flex = "none";
  }
  return c;
}

/** Puts `lower` under the column's first panel, with a draggable divider. */
function splitRows(column, lower, id, share) {
  const upper = column.firstElementChild;
  const saved = Number(localStorage.getItem("sontara.h." + id));
  const f = saved > 0.1 && saved < 0.9 ? saved : share;
  upper.style.flex = `${f} 1 0`;
  lower.style.flex = `${1 - f} 1 0`;
  column.append(splitter("h", upper, id, { lower }), lower);
}

/** One panel filling its own window. */
function buildSolo(app, id) {
  document.body.classList.add("solo");
  const ws = document.createElement("div");
  ws.className = "workspace";
  app.appendChild(ws);
  const p = PANELS[id]({ solo: true });
  ws.appendChild(p);
  if (id === "book" || id === "trades") ["book", "trades"].forEach((x) => state.showing.add(x));
  const title = () => {
    if (state.symbol) document.title = `${state.symbol} · ${p.querySelector(".panel-title")?.textContent || id} · Sontara`;
  };
  sub("symbol", title);
}

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  if (mod && e.key.toLowerCase() === "k") {
    e.preventDefault();
    openPalette();
  } else if (mod && e.key === ",") {
    e.preventDefault();
    openSettings();
  } else if (!mod && !e.altKey && e.key.length === 1 && /[a-z0-9]/i.test(e.key) && !isTyping(e)) {
    // Typing a ticker anywhere opens search with it.
    openPalette(e.key.toUpperCase());
    e.preventDefault();
  }
});

const isTyping = (e) => ["INPUT", "TEXTAREA", "SELECT"].includes(e.target.tagName) || document.querySelector(".overlay");

sub("toast", ({ msg, err }) => {
  const t = document.createElement("div");
  t.className = "toast" + (err ? " err" : "");
  t.textContent = msg;
  document.body.appendChild(t);
  setTimeout(() => t.remove(), 4500);
});

if (!inApp) console.info("Sontara UI in a plain browser: showing demo data.");
// Wants go out again when the window comes back, in case the app restarted.
window.addEventListener("focus", () => state.symbol && pushWants());
boot().catch((e) => {
  document.getElementById("app").innerHTML = `<div class="empty"><div><b>Sontara could not start</b><br>${fmt.esc(e?.message || e)}</div></div>`;
});
