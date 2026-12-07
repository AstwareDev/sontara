// Start-up and the window around the panels, laid out like the terminal
// app: Sontara's own title bar with browser-style tabs, a quote strip, the
// dashboard (or one panel full size), and a status bar with the keys.

import { call, inApp } from "./api.js";
import * as fmt from "./format.js";
import { icon, PANEL_ICON } from "./icons.js";
import { splitter } from "./layout.js";
import { logo } from "./logo.js";
import { openPalette } from "./palette.js";
import { PANELS } from "./panels.js";
import { openSettings } from "./settings.js";
import {
  closeOtherTabs, closeTab, listen, moveTab, newTab, open, pub, pushWants, state, sub, switchTab, toast, view,
} from "./store.js";

const params = new URLSearchParams(location.search);
// A window opened from a tab or panel: "dashboard" gets tabs of its own,
// anything else shows that one panel.
const soloPanel = params.get("panel") && params.get("panel") !== "dashboard" ? params.get("panel") : null;
const persist = !params.get("panel");

const VIEW_NAMES = {
  dashboard: "Dashboard", chart: "Chart", book: "Order book", trades: "Trades", news: "News", stats: "Key stats",
  company: "Company", movers: "Movers", watchlist: "Watchlist", portfolio: "Portfolio",
};
const appWindow = inApp ? window.__TAURI__.window.getCurrentWindow() : null;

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

  const first = (params.get("symbol") || localStorage.getItem("sontara.symbol") || state.watchlist[0] || "AAPL").toUpperCase();
  if (soloPanel) {
    state.tabs = [{ view: soloPanel, symbol: first }];
  } else {
    const saved = persist ? JSON.parse(localStorage.getItem("sontara.tabs") || "null") : null;
    const ok = Array.isArray(saved?.tabs) && saved.tabs.length && saved.tabs.every((t) => VIEW_NAMES[t.view] && t.symbol);
    state.tabs = ok ? saved.tabs.slice(0, 12) : [{ view: "dashboard", symbol: first }];
    state.active = ok ? Math.min(saved.active || 0, state.tabs.length - 1) : 0;
    state.range = localStorage.getItem("sontara.range") || "6m";
  }

  const app = document.getElementById("app");
  app.append(titlebar(), ...(soloPanel ? [] : [quoteStrip()]), viewHost(), statusbar());

  if (persist) {
    const save = () => localStorage.setItem("sontara.tabs", JSON.stringify({ tabs: state.tabs, active: state.active }));
    sub("tabs", save);
    sub("symbol", (s) => localStorage.setItem("sontara.symbol", s));
    sub("chart", () => localStorage.setItem("sontara.range", state.range));
  }
  switchTab(state.active);
  pub("watchlist");
  b.problems.forEach((p) => toast(p));
  if (!b.has_keys && persist && !localStorage.getItem("sontara.keysOffered")) {
    localStorage.setItem("sontara.keysOffered", "1");
    setTimeout(() => openSettings(true), 600);
  }
}

// ------------------------------------------------------------- title bar

function titlebar() {
  const bar = document.createElement("div");
  bar.className = "titlebar";
  bar.setAttribute("data-tauri-drag-region", "");
  bar.innerHTML = `
    <div class="brand" data-tauri-drag-region><img src="assets/star.svg" alt="" data-tauri-drag-region><span class="word" data-tauri-drag-region>sontara</span></div>
    <div class="tabstrip"></div>
    <div class="drag-fill" data-tauri-drag-region></div>
    <div class="search" title="Search tickers, tabs and commands">${icon("search")}<span>Search</span><span class="kbd">Ctrl K</span></div>
    <button class="icon-btn settings" title="Settings and API keys (Ctrl ,)">${icon("settings")}</button>
    <div class="winctl">
      <button class="wc" data-w="min" title="Minimize">${icon("min")}</button>
      <button class="wc" data-w="max" title="Maximize">${icon("max")}</button>
      <button class="wc close" data-w="close" title="Close">${icon("close")}</button>
    </div>`;
  bar.querySelector(".search").onclick = () => openPalette();
  bar.querySelector(".settings").onclick = () => openSettings();
  const maxBtn = bar.querySelector('[data-w="max"]');
  bar.querySelectorAll(".wc").forEach((b) => {
    b.onclick = async () => {
      if (!appWindow) return;
      if (b.dataset.w === "min") appWindow.minimize();
      else if (b.dataset.w === "max") appWindow.toggleMaximize();
      else appWindow.close();
    };
  });
  const syncMax = async () => {
    if (!appWindow) return;
    const maxed = await appWindow.isMaximized().catch(() => false);
    maxBtn.innerHTML = icon(maxed ? "restore" : "max");
    maxBtn.title = maxed ? "Restore" : "Maximize";
    document.body.classList.toggle("maximized", maxed);
  };
  window.addEventListener("resize", syncMax);
  syncMax();
  tabStrip(bar.querySelector(".tabstrip"));
  return bar;
}

/** Browser-style tabs: click, middle-click to close, drag to reorder,
 * right-click for the same menu as the terminal app. */
function tabStrip(host) {
  let drag = null;
  const paint = () => {
    host.innerHTML = "";
    state.tabs.forEach((t, i) => {
      const q = state.quotes.get(fmt.feedSym(t.symbol));
      const dash = t.view === "dashboard";
      const el = document.createElement("div");
      el.className = "vtab" + (i === state.active ? " active" : "");
      el.draggable = !soloPanel;
      el.innerHTML = `<span class="vt-logo"></span>
        <span class="vt-label">${dash ? "" : `<span class="vt-view">${VIEW_NAMES[t.view]}</span> · `}<b>${fmt.esc(t.symbol)}</b></span>
        ${dash && q ? `<span class="num vt-chg ${q.live ? fmt.tone(q.change_pct) : "sample"}">${fmt.pct(q.change_pct)}</span>` : ""}
        ${state.tabs.length > 1 ? `<span class="vt-x" title="Close (Ctrl W)">${icon("close")}</span>` : ""}`;
      el.querySelector(".vt-logo").replaceWith(dash ? logo(t.symbol, 16) : iconSpan(PANEL_ICON[t.view]));
      el.title = `${VIEW_NAMES[t.view]} · ${t.symbol}${i < 9 ? `  (Ctrl ${i + 1})` : ""}`;
      el.onmousedown = (e) => {
        if (e.button === 1) e.preventDefault();
      };
      el.onclick = (e) => (e.target.closest(".vt-x") ? closeTab(i) : switchTab(i));
      el.onauxclick = (e) => e.button === 1 && closeTab(i);
      el.oncontextmenu = (e) => {
        e.preventDefault();
        tabMenu(e.clientX, e.clientY, i);
      };
      el.ondragstart = () => (drag = i);
      el.ondragover = (e) => e.preventDefault();
      el.ondrop = (e) => {
        e.preventDefault();
        if (drag != null && drag !== i) moveTab(drag, i);
        drag = null;
      };
      host.appendChild(el);
    });
    if (!soloPanel) {
      const plus = document.createElement("button");
      plus.className = "icon-btn vt-plus";
      plus.title = "New tab (Ctrl T) · right-click for a panel tab";
      plus.innerHTML = icon("plus");
      plus.onclick = () => newTab("dashboard");
      plus.oncontextmenu = (e) => {
        e.preventDefault();
        newTabMenu(e.clientX, e.clientY);
      };
      host.appendChild(plus);
    }
  };
  const p = () => requestAnimationFrame(paint);
  sub("tabs", p);
  sub("quotes", throttle(p, 1000));
  paint();
}

function iconSpan(name) {
  const s = document.createElement("span");
  s.className = "vt-icon";
  s.innerHTML = icon(name);
  return s;
}

function menu(x, y, items) {
  document.querySelector(".menu")?.remove();
  const m = document.createElement("div");
  m.className = "menu";
  m.innerHTML = items
    .map((it, i) => (it === "-" ? `<div class="menu-sep"></div>` : `<div class="menu-item" data-i="${i}">${icon(it.icon)}<span>${it.label}</span>${it.key ? `<span class="kbd">${it.key}</span>` : ""}</div>`))
    .join("");
  document.body.appendChild(m);
  const r = m.getBoundingClientRect();
  m.style.left = Math.min(x, innerWidth - r.width - 8) + "px";
  m.style.top = Math.min(y, innerHeight - r.height - 8) + "px";
  m.querySelectorAll(".menu-item").forEach((d) => {
    d.onclick = () => {
      m.remove();
      items[+d.dataset.i].run();
    };
  });
  setTimeout(() => window.addEventListener("mousedown", function off(e) {
    if (!m.contains(e.target)) {
      m.remove();
      window.removeEventListener("mousedown", off);
    }
  }), 0);
}

function tabMenu(x, y, i) {
  const t = state.tabs[i];
  menu(x, y, [
    { icon: "duplicate", label: "Duplicate", run: () => { switchTab(i); newTab(t.view, t.symbol); } },
    { icon: "popout", label: "Move to its own window", run: () => popOut(i) },
    "-",
    { icon: "close", label: "Close", key: "Ctrl W", run: () => closeTab(i) },
    { icon: "close", label: "Close other tabs", run: () => closeOtherTabs(i) },
  ]);
}

function newTabMenu(x, y) {
  menu(x, y, Object.keys(VIEW_NAMES).map((v) => ({ icon: PANEL_ICON[v], label: `${VIEW_NAMES[v]} · ${state.symbol}`, run: () => newTab(v) })));
}

async function popOut(i) {
  const t = state.tabs[i];
  try {
    await call("open_window", { panel: t.view, symbol: t.symbol });
    if (state.tabs.length > 1) closeTab(i);
  } catch (e) {
    toast(e);
  }
}

// ----------------------------------------------------------- quote strip

/** The watchlist in one still line, like the terminal's top row. */
function quoteStrip() {
  const strip = document.createElement("div");
  strip.className = "strip";
  const items = new Map();
  const build = () => {
    strip.innerHTML = "";
    items.clear();
    for (const s of state.watchlist) {
      const it = document.createElement("button");
      it.className = "strip-item";
      it.innerHTML = `<b>${fmt.esc(s)}</b><span class="num p"></span><span class="num c"></span>`;
      it.onclick = () => open(s);
      strip.appendChild(it);
      items.set(fmt.feedSym(s), it);
    }
    paint();
  };
  const paint = () => {
    for (const [k, it] of items) {
      const q = state.quotes.get(k);
      it.querySelector(".p").textContent = q ? fmt.price(q.price) : "—";
      const c = it.querySelector(".c");
      c.textContent = q ? (q.change_pct >= 0 ? "▲" : "▼") + Math.abs(q.change_pct).toFixed(2) + "%" : "";
      c.className = "num c " + (q?.live ? fmt.tone(q.change_pct) : "sample");
    }
  };
  sub("watchlist", build);
  sub("quotes", throttle(paint, 250));
  build();
  return strip;
}

// ----------------------------------------------------------------- views

/** Holds one container per kind of view; switching tabs shows the right
 * one with the tab's ticker. Each is built the first time it is needed. */
function viewHost() {
  const host = document.createElement("div");
  host.className = "views";
  const made = new Map();
  const showView = () => {
    const v = view();
    if (!made.has(v)) {
      const node = v === "dashboard" ? dashboard() : single(v);
      made.set(v, node);
      host.appendChild(node);
    }
    for (const [k, node] of made) node.style.display = k === v ? "" : "none";
    const t = state.tabs[state.active];
    document.title = t ? `${t.symbol} · ${VIEW_NAMES[t.view]} · Sontara` : "Sontara";
    // Canvases size themselves when they become visible.
    window.dispatchEvent(new Event("resize"));
  };
  sub("view", showView);
  sub("tabs", showView);
  return host;
}

/** The terminal's Trader dashboard: watchlist and portfolio | chart over
 * order book and trades | key stats, news and movers. */
function dashboard() {
  const ws = document.createElement("div");
  ws.className = "workspace";

  const left = col("left", 260);
  left.append(PANELS.watchlist());
  splitRows(left, PANELS.portfolio(), "left", 0.55);

  const center = col("center");
  center.classList.add("grow");
  const chartP = PANELS.chart();
  center.append(chartP);
  const lower = document.createElement("div");
  lower.className = "row";
  const bookP = PANELS.book();
  bookP.style.flex = "1 1 0";
  const tradesP = PANELS.trades();
  tradesP.style.flex = "none";
  tradesP.style.width = (Number(localStorage.getItem("sontara.w.trades")) || 300) + "px";
  lower.append(bookP, splitter("v", tradesP, "trades", { min: 220, max: 520, invert: true }), tradesP);
  splitRows(center, lower, "center", 0.62);

  const right = col("right", 340);
  right.append(PANELS.stats());
  splitRows(right, PANELS.news(), "right", 0.45);
  splitRows(right, PANELS.movers(), "right2", 0.6, right.children[2]);

  ws.append(left, splitter("v", left, "left", { min: 200, max: 480 }), center, splitter("v", right, "right", { min: 260, max: 600, invert: true }), right);
  return ws;
}

function single(v) {
  const ws = document.createElement("div");
  ws.className = "workspace solo";
  const p = PANELS[v]({ solo: true });
  p.style.flex = "1";
  ws.appendChild(p);
  return ws;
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

/** Puts `lower` under `upper` (by default the column's first panel), with a
 * draggable divider between them. */
function splitRows(column, lower, id, share, upper = column.firstElementChild) {
  const saved = Number(localStorage.getItem("sontara.h." + id));
  const f = saved > 0.1 && saved < 0.9 ? saved : share;
  upper.style.flex = `${f} 1 0`;
  lower.style.flex = `${1 - f} 1 0`;
  column.append(splitter("h", upper, id, { lower }), lower);
}

// ------------------------------------------------------------ status bar

function statusbar() {
  const bar = document.createElement("div");
  bar.className = "statusbar";
  bar.innerHTML = `<span class="msg"></span><span class="keys">
      <span><span class="kbd">Ctrl K</span> Search</span><span><span class="kbd">Ctrl T</span> New tab</span>
      <span><span class="kbd">Ctrl W</span> Close</span><span><span class="kbd">Ctrl 1-9</span> Switch</span></span>
    <span class="spacer"></span><span class="feeds"></span><span class="num clock"></span>`;
  const msg = bar.querySelector(".msg");
  const feeds = bar.querySelector(".feeds");
  const paintFeeds = () => {
    const one = (name, label) => {
      const f = state.feeds.get(name);
      const st = f?.state || "connecting";
      const word = st === "live" ? "live" : st === "down" ? "offline" : "connecting";
      const tip = f?.state === "down" ? f.text : f?.source ? `${label} from ${f.source}` : "Starting";
      return `<span class="feed" title="${fmt.esc(tip)}"><i class="dot ${st}"></i>${label} ${word}${f?.source && st === "live" ? ` <span class="dim">· ${f.source}</span>` : ""}</span>`;
    };
    feeds.innerHTML = one("stocks", "stocks") + one("crypto", "crypto");
  };
  sub("feeds", paintFeeds);
  paintFeeds();
  let timer = 0;
  sub("toast", ({ msg: m, err }) => {
    msg.textContent = m;
    msg.className = "msg show" + (err ? " err" : "");
    clearTimeout(timer);
    timer = setTimeout(() => (msg.className = "msg"), 6000);
  });
  const clock = bar.querySelector(".clock");
  const tick = () => (clock.textContent = new Date().toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" }));
  tick();
  setInterval(tick, 10e3);
  return bar;
}

function throttle(fn, ms) {
  let last = 0;
  let t = 0;
  return () => {
    const now = Date.now();
    if (now - last >= ms) {
      last = now;
      fn();
    } else if (!t) {
      t = setTimeout(() => {
        t = 0;
        last = Date.now();
        fn();
      }, ms - (now - last));
    }
  };
}

// ------------------------------------------------------------------ keys

window.addEventListener("keydown", (e) => {
  const mod = e.ctrlKey || e.metaKey;
  const k = e.key.toLowerCase();
  if (mod && k === "k") {
    e.preventDefault();
    openPalette();
  } else if (mod && e.key === ",") {
    e.preventDefault();
    openSettings();
  } else if (mod && k === "t" && !soloPanel) {
    e.preventDefault();
    newTab("dashboard");
  } else if (mod && k === "w") {
    e.preventDefault();
    if (state.tabs.length > 1) closeTab(state.active);
  } else if (mod && e.key === "Tab") {
    e.preventDefault();
    const n = state.tabs.length;
    switchTab((state.active + (e.shiftKey ? n - 1 : 1)) % n);
  } else if (mod && /^[1-9]$/.test(e.key)) {
    e.preventDefault();
    switchTab(Math.min(Number(e.key), state.tabs.length) - 1);
  } else if (!mod && !e.altKey && e.key.length === 1 && /[a-z0-9]/i.test(e.key) && !isTyping(e)) {
    // Typing a ticker anywhere opens search with it.
    openPalette(e.key.toUpperCase());
    e.preventDefault();
  }
});

const isTyping = (e) => ["INPUT", "TEXTAREA", "SELECT"].includes(e.target.tagName) || document.querySelector(".overlay");

sub("toast", ({ msg, err }) => {
  if (!err) return;
  const t = document.createElement("div");
  t.className = "toast err";
  t.textContent = msg;
  document.body.appendChild(t);
  setTimeout(() => t.remove(), 4500);
});

if (!inApp) document.body.classList.add("browser");
window.addEventListener("focus", () => state.symbol && pushWants());
boot().catch((e) => {
  document.getElementById("app").innerHTML = `<div class="empty"><div><b>Sontara could not start</b><br>${fmt.esc(e?.message || e)}</div></div>`;
});
