// Every panel: watchlist, chart, order book, trades, news, key stats,
// company, movers and portfolio. Each one draws from the store and redraws
// when its topic is published. Any panel can be popped out into a window
// of its own.

import { call, inApp } from "./api.js";
import { Chart } from "./chart.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { fillLogos, logo, logoHtml } from "./logo.js";
import { company } from "./company.js";
import { markCursor } from "./nav.js";
import { news } from "./news.js";
import { oil } from "./oil.js";
import { macro } from "./macro.js";
import { congress } from "./congress.js";
import { supply } from "./supply.js";
import {
  isCrypto, nameOf, needChart, needCompany, needFundamentals, needMovers, needNews, newTab, open, openView, pub,
  pushWants, quote, setRange, state, sub, toast,
} from "./store.js";
import { el, empty, frame, painter } from "./ui.js";
import * as value from "./value.js";

// ----------------------------------------------------------------- watchlist

export function watchlist(opts) {
  const f = frame("watchlist", "Watchlist", opts);
  const list = el(`<div></div>`);
  f.body.appendChild(list);
  const add = el(`<form class="wl-add"><input class="input" placeholder="Add a ticker (AAPL, BTC)" spellcheck="false"><button class="btn">Add</button></form>`);
  f.root.appendChild(add);
  add.onsubmit = async (e) => {
    e.preventDefault();
    const inp = add.querySelector("input");
    const s = inp.value.trim();
    if (!s) return;
    try {
      state.watchlist = await call("watch_add", { symbol: s });
      inp.value = "";
      pub("watchlist");
    } catch (err) {
      toast(err);
    }
  };

  const rows = new Map();
  let dragging = null;
  const build = () => {
    list.innerHTML = "";
    rows.clear();
    f.sub.textContent = state.watchlist.length + " tickers";
    state.watchlist.forEach((s, i) => {
      const r = el(`<div class="wl-row" draggable="true" data-nav>
        <span class="wl-logo"></span>
        <div style="min-width:0"><div class="wl-sym">${fmt.esc(s)}</div><div class="wl-name"></div></div>
        <span class="wl-price num"></span><span class="wl-chg num"></span></div>`);
      r.querySelector(".wl-logo").replaceWith(logo(s, 24));
      r.onclick = (e) => {
        state.cursor.watchlist = i;
        if (e.ctrlKey || e.metaKey) newTab("dashboard", s);
        else open(s);
      };
      r.oncontextmenu = async (e) => {
        e.preventDefault();
        state.watchlist = await call("watch_remove", { symbol: s });
        pub("watchlist");
      };
      r.title = "Click to open · Ctrl+click for a new tab · drag to reorder · right-click to remove";
      r.ondragstart = (e) => {
        dragging = s;
        e.dataTransfer.effectAllowed = "move";
      };
      r.ondragover = (e) => {
        e.preventDefault();
        r.classList.add("drag-over");
      };
      r.ondragleave = () => r.classList.remove("drag-over");
      r.ondrop = async (e) => {
        e.preventDefault();
        r.classList.remove("drag-over");
        if (dragging && dragging !== s) {
          state.watchlist = await call("watch_move", { symbol: dragging, to: i });
          pub("watchlist");
        }
        dragging = null;
      };
      list.appendChild(r);
      rows.set(fmt.feedSym(s), { r, s });
    });
    paint();
  };
  const paint = () => {
    for (const [k, { r, s }] of rows) {
      const q = state.quotes.get(k);
      r.classList.toggle("active", s === state.symbol);
      r.querySelector(".wl-name").textContent = nameOf(s) || (isCrypto(s) ? "Crypto" : "");
      const p = r.querySelector(".wl-price");
      const c = r.querySelector(".wl-chg");
      p.textContent = q ? fmt.price(q.price) : "—";
      p.classList.toggle("sample", q && !q.live);
      c.textContent = q ? fmt.pct(q.change_pct) : "";
      c.className = "wl-chg num " + (q && q.live ? fmt.tone(q.change_pct) : "sample");
    }
    markCursor(f.root, "watchlist");
  };
  const flash = ({ q, before }) => {
    const row = rows.get(q.symbol);
    if (!row || !before || !before.live || before.price === q.price) return;
    const p = row.r.querySelector(".wl-price");
    p.classList.remove("flash-up", "flash-down");
    void p.offsetWidth;
    p.classList.add(q.price > before.price ? "flash-up" : "flash-down");
    setTimeout(() => p.classList.remove("flash-up", "flash-down"), 120);
  };
  const p = painter(paint);
  sub("watchlist", build);
  sub("quotes", p);
  sub("quote", flash);
  sub("symbol", p);
  sub("stats", p);
  build();
  return f.root;
}

// --------------------------------------------------------------------- chart

const RANGES = ["1d", "5d", "1m", "6m", "1y", "5y"];
const STUDIES = [["box", "Darvas"], ["ma", "50/200"], ["bb", "Bollinger"]];
/** The trading theories, with a line on what each shows. */
export const THEORY_INFO = [
  ["sr", "Support and resistance", "Prices the chart turned at more than once"],
  ["fib", "Fibonacci retracement", "Where pullbacks of the big move often pause: 38.2%, 50%, 61.8%"],
  ["cloud", "Ichimoku cloud", "Above it is an uptrend, below a downtrend; drawn 26 bars ahead"],
  ["trend", "Trend channel", "The best-fit line of the last 100 closes, ±2σ, carried forward"],
  ["cone", "Expected range", "Where the price usually ends up, from its own swings: 68% and 95%"],
];

export function chart(opts) {
  const f = frame("chart", "", opts);
  f.head.querySelector(".panel-title").remove();
  const quoteHead = el(`<div class="quote-head"><span class="qlogo"></span><span class="sym"></span><span class="price"></span><span class="chg num"></span><span class="panel-sub name"></span></div>`);
  let logoFor = null;
  f.head.insertBefore(quoteHead, f.sub);
  const ranges = el(`<div class="tabs"></div>`);
  RANGES.forEach((r) => {
    const b = el(`<button class="tab">${r}</button>`);
    b.onclick = () => setRange(r);
    ranges.appendChild(b);
  });
  const studies = el(`<div class="studies"></div>`);
  STUDIES.forEach(([k, label]) => {
    const b = el(`<button class="chip" data-k="${k}">${label}</button>`);
    b.onclick = () => {
      state.studies.has(k) ? state.studies.delete(k) : state.studies.add(k);
      call("set_studies", { studies: [...state.studies] }).catch(toast);
      pub("chart");
    };
    studies.appendChild(b);
  });
  // Trading theories, in a menu: each one in a line, with what it means.
  const thBtn = el(`<button class="chip" title="Trading theories drawn on the chart">${icon("stats")} Theories</button>`);
  const thMenu = el(`<div class="theory-menu" hidden></div>`);
  thBtn.onclick = (e) => {
    e.stopPropagation();
    thMenu.hidden = !thMenu.hidden;
  };
  document.addEventListener("click", (e) => {
    if (!thMenu.contains(e.target)) thMenu.hidden = true;
  });
  THEORY_INFO.forEach(([k, name, about]) => {
    const r = el(`<button class="theory-row" data-k="${k}"><span class="tick"></span><span><b>${name}</b><em>${about}</em></span></button>`);
    r.onclick = () => {
      state.studies.has(k) ? state.studies.delete(k) : state.studies.add(k);
      call("set_studies", { studies: [...state.studies] }).catch(toast);
      pub("chart");
    };
    thMenu.appendChild(r);
  });
  const thWrap = el(`<div class="theory-wrap"></div>`);
  thWrap.append(thBtn, thMenu);
  studies.appendChild(thWrap);
  // Graham's value as a line on the chart: on unless turned off.
  const gChip = el(`<button class="chip" title="Benjamin Graham's value per share, as a dashed line">${icon("value")} Graham</button>`);
  gChip.onclick = () => {
    state.grahamLine = !state.grahamLine;
    localStorage.setItem("sontara.grahamLine", state.grahamLine ? "1" : "0");
    pub("chart");
  };
  studies.appendChild(gChip);
  // The AI analyst: reads the news and the theories, forecasts the next
  // candles (drawn as ghosts on the chart) and explains why.
  const aiBtn = el(`<button class="chip" title="AI analyst: reads the news and theories, forecasts the next candles">${icon("spark")} AI</button>`);
  const aiCard = el(`<div class="ai-card" hidden></div>`);
  const aiWrap = el(`<div class="theory-wrap"></div>`);
  aiWrap.append(aiBtn, aiCard);
  studies.appendChild(aiWrap);
  const aiRun = () => {
    const s = state.symbol;
    if (!s || state.analystBusy.has(s)) return;
    state.analystBusy.add(s);
    state.analyst.delete(s);
    pub("chart");
    const m = !isCrypto(s) && state.grahamLine ? (value.need(s), value.model(s)) : null;
    call("analyst", { symbol: s, graham: m?.value || null }).catch((e) => {
      state.analystBusy.delete(s);
      state.analyst.set(s, { err: String(e), at: Date.now() });
      pub("analyst");
    });
    pub("analyst");
  };
  aiBtn.onclick = (e) => {
    e.stopPropagation();
    const s = state.symbol;
    if (!s) return;
    if (!state.analyst.has(s) && !state.analystBusy.has(s)) {
      aiCard.hidden = true;
      aiRun();
      return;
    }
    aiCard.hidden = !aiCard.hidden;
    paintAi();
  };
  document.addEventListener("click", (e) => {
    if (!aiWrap.contains(e.target)) aiCard.hidden = true;
  });
  const paintAi = () => {
    const s = state.symbol;
    const r = s && state.analyst.get(s);
    const busy = s && state.analystBusy.has(s);
    aiBtn.classList.toggle("off", !(r?.ok || busy));
    aiBtn.classList.toggle("busy", Boolean(busy));
    aiBtn.innerHTML = `${icon("spark")} AI${busy ? " · reading…" : r?.ok ? ` · ${r.ok.bias}` : ""}`;
    if (aiCard.hidden) return;
    if (busy) {
      aiCard.innerHTML = `<div class="ai-body"><b>Reading ${fmt.esc(s)}…</b><p class="dim">News, chart theories and, with a Tavily key, the web. About a minute.</p></div>`;
      return;
    }
    if (!r) {
      aiCard.hidden = true;
      return;
    }
    if (r.err) {
      aiCard.innerHTML = `<div class="ai-body"><b>The analyst couldn't finish</b><p class="error-text">${fmt.esc(r.err)}</p><div class="ai-actions"><button class="chip" data-a="run">Try again</button></div></div>`;
    } else {
      const f = r.ok;
      const tone = f.bias === "up" ? "up" : f.bias === "down" ? "down" : "";
      const end = f.candles[f.candles.length - 1]?.c;
      const li = (a, cls = "") => a.map((t) => `<li class="${cls}">${fmt.esc(t)}</li>`).join("");
      aiCard.innerHTML = `<div class="ai-body">
        <div class="ai-head"><b>${fmt.esc(f.symbol)}</b><span class="ai-bias ${tone}">leans ${f.bias}</span><span class="dim">${f.confidence}% sure · next ${f.candles.length} bars end near ${fmt.price(end)}</span></div>
        <p>${fmt.esc(f.summary)}</p>
        <h4>Why</h4><ul>${li(f.reasons)}</ul>
        ${f.risks.length ? `<h4>What could go wrong</h4><ul>${li(f.risks, "risk")}</ul>` : ""}
        <p class="dim small">Read ${f.headlines_read} headlines, ${f.searches.length ? "searched: " + fmt.esc(f.searches.join(" · ")) : "no web search"}. Model ${fmt.esc(f.model)}. A model's guess, not advice: the ghost candles are one possible path.</p>
        <div class="ai-actions"><button class="chip" data-a="run">Run again</button><button class="chip off" data-a="hide">Hide forecast</button><button class="chip off" data-a="key">Web search key</button></div>
        <div class="ai-key" hidden><input type="password" placeholder="Tavily key (tvly-…)" spellcheck="false"><button class="chip" data-a="save">Save</button></div>
      </div>`;
    }
    aiCard.onclick = (e) => {
      e.stopPropagation();
      const a = e.target.closest("[data-a]")?.dataset.a;
      if (a === "run") aiRun();
      if (a === "hide") {
        state.analyst.delete(s);
        aiCard.hidden = true;
        pub("chart");
        pub("analyst");
      }
      if (a === "key") aiCard.querySelector(".ai-key").hidden = false;
      if (a === "save") {
        const v = aiCard.querySelector(".ai-key input").value;
        call("save_tavily_key", { key: v }).then(() => toast("Saved. The analyst can now search the web.")).catch(toast);
        aiCard.querySelector(".ai-key").hidden = true;
      }
    };
  };
  sub("analyst", painter(paintAi));
  const style = el(`<button class="icon-btn" title="Candles or line"></button>`);
  style.onclick = () => {
    state.chartStyle = state.chartStyle === "candles" ? "line" : "candles";
    call("set_chart_style", { style: state.chartStyle }).catch(toast);
    pub("chart");
  };
  const co = el(`<button class="chip off" title="Sales, profits, plans and the Graham value">${icon("company")} Company</button>`);
  co.onclick = () => openView("company");
  f.controls.append(studies, style, ranges, co);
  const wrap = el(`<div class="chart-wrap"></div>`);
  f.body.appendChild(wrap);
  const note = el(`<div class="chart-note"></div>`);
  f.body.appendChild(note);
  const c = new Chart(wrap);
  let shownKey = null;

  const paintHead = () => {
    const s = state.symbol;
    const q = quote(s);
    quoteHead.querySelector(".sym").textContent = s || "";
    if (s && logoFor !== s) {
      logoFor = s;
      quoteHead.querySelector(".qlogo").replaceChildren(logo(s, 26));
    }
    quoteHead.querySelector(".price").textContent = q ? fmt.price(q.price) : "";
    const ch = quoteHead.querySelector(".chg");
    ch.textContent = q ? fmt.pct(q.change_pct) : "";
    ch.className = "chg num " + (q ? fmt.tone(q.change_pct) : "");
    quoteHead.querySelector(".name").textContent = nameOf(s);
  };
  const paint = () => {
    paintHead();
    const s = state.symbol;
    ranges.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.textContent === state.range));
    studies.querySelectorAll(".chip[data-k]").forEach((b) => b.classList.toggle("off", !state.studies.has(b.dataset.k)));
    const thOn = THEORY_INFO.filter(([k]) => state.studies.has(k)).length;
    thBtn.classList.toggle("off", !thOn);
    thBtn.innerHTML = `${icon("stats")} Theories${thOn ? ` · ${thOn}` : ""}`;
    thMenu.querySelectorAll(".theory-row").forEach((r) => r.classList.toggle("on", state.studies.has(r.dataset.k)));
    style.innerHTML = icon(state.chartStyle === "candles" ? "candles" : "line");
    co.style.display = s && !isCrypto(s) ? "" : "none";
    gChip.style.display = s && !isCrypto(s) ? "" : "none";
    gChip.classList.toggle("off", !state.grahamLine);
    aiWrap.style.display = s ? "" : "none";
    paintAi();
    const key = s + "|" + state.range;
    const entry = state.charts.get(key);
    if (!s) {
      note.textContent = "";
      c.set(null);
      return;
    }
    if (!entry) {
      note.textContent = "Loading " + state.range + " chart…";
      if (shownKey !== key) c.set(null);
      return;
    }
    if (entry.err) {
      note.innerHTML = `<span class="error-text">${fmt.esc(entry.err)}</span>`;
      c.set(null);
      return;
    }
    let graham = null;
    if (state.grahamLine && !isCrypto(s)) {
      value.need(s);
      const m = value.model(s);
      if (m.value) graham = { value: m.value };
    }
    note.textContent = entry.data.source;
    shownKey = key;
    // The forecast is in daily bars, so it only sits on daily charts.
    const ghosts = ["1m", "6m", "1y"].includes(state.range) ? state.analyst.get(s)?.ok?.candles || [] : [];
    c.set(entry.data, { style: state.chartStyle, studies: new Set(state.studies), range: state.range, graham, ghosts });
  };
  const p = painter(paint);
  sub("chart", p);
  sub("symbol", p);
  sub("stats", p);
  sub("company", p);
  sub("quote", ({ q }) => {
    if (q.symbol === fmt.feedSym(state.symbol) && q.live) {
      paintHead();
      c.live(q.price);
    }
  });
  // Intraday charts refresh themselves while open.
  setInterval(() => state.symbol && needChart(state.symbol, state.range), 30e3);
  paint();
  return f.root;
}

// ---------------------------------------------------------------- order book

export function book(opts) {
  const f = frame("book", "Order book", opts);
  const modes = el(`<div class="tabs"><button class="tab" data-m="book">Book</button><button class="tab" data-m="compare">Compare</button></div>`);
  modes.querySelectorAll(".tab").forEach((b) => {
    b.onclick = () => {
      state.bookMode = b.dataset.m;
      pushWants();
      pub("book");
    };
  });
  const from = el(`<select class="select" title="Where the book comes from. Auto: Binance, then Coinbase if Binance is down." style="max-width:130px"></select>`);
  from.innerHTML =
    `<option value="auto">Auto</option><option value="all">All 10 exchanges</option>` +
    state.venues.map((v) => `<option value="${v.name.toLowerCase()}">${v.name}</option>`).join("");
  from.onchange = () => {
    state.bookFrom = from.value;
    state.book = null;
    state.prints = [];
    pushWants();
    pub("book");
    pub("prints", 0);
  };
  f.controls.append(from, modes);

  const paint = () => {
    const s = state.symbol;
    const crypto = isCrypto(s);
    modes.style.display = crypto ? "" : "none";
    from.style.display = crypto && state.bookMode === "book" ? "" : "none";
    from.value = state.bookFrom;
    modes.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.m === state.bookMode));
    const feed = state.feeds.get("book");
    if (crypto && state.bookMode === "compare") return compare(f);
    const b = state.book;
    f.sub.textContent = b ? b.source : feed?.state === "down" ? "offline" : "";
    if (!s) return (f.body.innerHTML = empty("Open a ticker to see its order book."));
    if (!b) {
      const msg = feed?.state === "down" && crypto ? fmt.esc(feed.text) : `Connecting to the ${crypto ? "exchange" : "stock feed"}…`;
      return (f.body.innerHTML = empty(msg));
    }
    const multi = b.bid_from?.length > 0;
    const bids = b.book.bids.slice(0, 40);
    const asks = b.book.asks.slice(0, 40);
    const max = Math.max(...bids.map((l) => l.size), ...asks.map((l) => l.size), 1e-12);
    const row = (l, side, i, total) => {
      const v = multi ? (side === "bid" ? b.bid_from : b.ask_from)[i] || [] : null;
      return `<div class="book-row ${side}"><i class="bar" style="width:${Math.min(100, (l.size / max) * 100).toFixed(1)}%"></i>
        <span class="${side === "bid" ? "up" : "down"}">${fmt.price(l.price)}</span><span>${fmt.size(l.size)}</span>
        <span>${multi ? `<span class="venues">${v.join(" ")}</span>` : fmt.size(total)}</span></div>`;
    };
    let t = 0;
    const askRows = asks.map((l, i) => row(l, "ask", i, (t += l.size))).reverse().join("");
    t = 0;
    const bidRows = bids.map((l, i) => row(l, "bid", i, (t += l.size))).join("");
    const bb = bids[0]?.price;
    const ba = asks[0]?.price;
    const mid = bb && ba ? (bb + ba) / 2 : bb || ba;
    const spread = bb && ba ? ba - bb : null;
    const bidSum = bids.reduce((a, l) => a + l.size * l.price, 0);
    const askSum = asks.reduce((a, l) => a + l.size * l.price, 0);
    const share = bidSum + askSum > 0 ? (bidSum / (bidSum + askSum)) * 100 : 50;
    f.body.innerHTML = `<div class="book${b.book.full_depth ? "" : " top"}">
      <div class="book-cols"><span>Price</span><span>Size</span><span>${multi ? "Exchanges" : "Total"}</span></div>
      <div class="book-side asks">${askRows}</div>
      <div class="book-mid"><span class="mid">${fmt.price(mid)}</span>
        <span class="dim">spread <span class="num">${spread != null ? fmt.price(spread) : "—"}</span>
        ${spread != null && mid ? `<span class="num">(${((spread / mid) * 1e4).toFixed(1)} bp)</span>` : ""}</span></div>
      <div class="imbalance" title="Money waiting to buy versus to sell, in the levels shown"><i class="b" style="width:${share.toFixed(1)}%"></i><i class="a"></i></div>
      <div class="book-side bids">${bidRows}</div>
      ${b.book.full_depth ? "" : `<div class="subhead">Free stock feeds give the best bid and ask only.</div>`}
    </div>`;
  };
  const p = painter(paint);
  sub("book", p);
  sub("symbol", p);
  sub("feeds", p);
  sub("compare", p);
  paint();
  return f.root;
}

/** Every exchange's price for one coin, side by side. */
function compare(f) {
  const rows = state.venues.map((v) => ({ v, t: state.venueTickers.get(v.name) }));
  const ok = rows.filter((r) => r.t?.ok);
  f.sub.textContent = ok.length ? `${ok.length} of ${rows.length} exchanges` : "";
  if (!ok.length) return (f.body.innerHTML = empty("Asking all ten exchanges…"));
  const lasts = ok.map((r) => r.t.ok.last);
  const avg = lasts.reduce((a, b) => a + b, 0) / lasts.length;
  const bestBid = Math.max(...ok.map((r) => r.t.ok.bid ?? -Infinity));
  const bestAsk = Math.min(...ok.map((r) => r.t.ok.ask ?? Infinity));
  f.body.innerHTML =
    `<div class="compare-row head"><span>Exchange</span><span>Last</span><span>vs avg</span><span>24h</span></div>` +
    rows
      .map(({ v, t }) => {
        if (!t) return `<div class="compare-row"><span>${v.name}</span><span class="faint">…</span><span></span><span></span></div>`;
        if (t.err) return `<div class="compare-row" title="${fmt.esc(t.err)}"><span>${v.name}</span><span class="faint">no answer</span><span></span><span></span></div>`;
        const k = t.ok;
        const bps = ((k.last - avg) / avg) * 1e4;
        const best = (k.bid === bestBid ? "best bid " : "") + (k.ask === bestAsk ? "best ask" : "");
        return `<div class="compare-row num" title="${best}"><span style="font-family:var(--sans)" class="${best ? "best" : ""}">${v.name}</span>
          <span>${fmt.price(k.last)}</span><span class="${fmt.tone(bps)}">${bps >= 0 ? "+" : ""}${bps.toFixed(1)} bp</span>
          <span class="${fmt.tone(k.change_pct)}">${fmt.pct(k.change_pct)}</span></div>`;
      })
      .join("") +
    `<div class="subhead">Violet: the exchange with the best bid or ask right now. Refreshed every few seconds.</div>`;
}

// -------------------------------------------------------------------- trades

export function trades(opts) {
  const f = frame("trades", "Trades", opts);
  const flow = el(`<div class="flow"><span class="up num b"></span><span class="meter"><i></i></span><span class="down num s"></span></div>`);
  f.root.insertBefore(flow, f.body);
  const paint = () => {
    const ps = state.prints;
    if (!ps.length) {
      flow.style.display = "none";
      f.body.innerHTML = empty(state.symbol ? "Waiting for trades…" : "");
      return;
    }
    flow.style.display = "";
    const recent = ps.slice(0, 100);
    const buy = recent.filter((p) => p.side === "buy").reduce((a, p) => a + p.size * p.price, 0);
    const sell = recent.filter((p) => p.side === "sell").reduce((a, p) => a + p.size * p.price, 0);
    const share = buy + sell > 0 ? (buy / (buy + sell)) * 100 : 50;
    flow.querySelector(".b").textContent = "Buy " + share.toFixed(0) + "%";
    flow.querySelector(".s").textContent = (100 - share).toFixed(0) + "% Sell";
    flow.querySelector("i").style.width = share + "%";
    flow.title = "Share of traded money in the last 100 trades started by buyers versus sellers";
    const sizes = recent.map((p) => p.size).sort((a, b) => a - b);
    const big = (sizes[Math.floor(sizes.length / 2)] || 0) * 4;
    f.body.innerHTML = ps
      .slice(0, 120)
      .map((p) => {
        const cls = p.side === "buy" ? "up" : p.side === "sell" ? "down" : "";
        const r = `<div class="trade-row${p.fresh ? " new" : ""}${big && p.size >= big ? " big" : ""}"><span class="dim">${fmt.clock(p.time_ms)}</span>
          <span class="${cls}">${fmt.price(p.price)}</span><span>${fmt.size(p.size)}</span><span>${p.venue || ""}</span></div>`;
        p.fresh = false;
        return r;
      })
      .join("");
  };
  const p = painter(paint);
  sub("prints", p);
  sub("symbol", p);
  paint();
  return f.root;
}

// ----------------------------------------------------------------- key stats

export function stats(opts) {
  const f = frame("stats", "Key stats", opts);
  f.body.classList.add("pad");
  const paint = () => {
    const s = state.symbol;
    if (!s) return (f.body.innerHTML = "");
    const q = quote(s);
    const fu = state.fundamentals.get(s);
    const day = state.charts.get(s + "|1d")?.data?.candles;
    const yr = state.charts.get(s + "|1y")?.data;
    const kv = [];
    kv.push(["Price", q ? `<span class="num">${fmt.price(q.price)}</span> <span class="num ${fmt.tone(q.change_pct)}">${fmt.pct(q.change_pct)}</span>` : "—"]);
    if (q) kv.push(["Source", `${q.live ? q.source : "waiting for a feed"}`]);
    if (day?.length) {
      const lo = Math.min(...day.map((c) => c.l));
      const hi = Math.max(...day.map((c) => c.h));
      kv.push(["Day range", `<span class="num">${fmt.price(lo)} – ${fmt.price(hi)}</span>`]);
    }
    const F = fu?.ok;
    if (F) {
      if (F.week52) kv.push(["52 weeks", `<span class="num">${fmt.price(F.week52[0])} – ${fmt.price(F.week52[1])}</span>`]);
      if (F.market_cap) kv.push(["Market value", `<span class="num">${fmt.money(F.market_cap)}</span>`]);
      if (F.pe) kv.push(["P/E", `<span class="num">${F.pe.toFixed(1)}</span>`]);
      if (F.dividend_yield) kv.push(["Dividend", `<span class="num">${F.dividend_yield.toFixed(2)}%</span>`]);
      if (F.beta) kv.push(["Beta", `<span class="num">${F.beta.toFixed(2)}</span>`]);
      if (F.earnings) kv.push(["Next earnings", `${fmt.date(F.earnings.date)} <span class="dim">${{ bmo: "before the open", amc: "after the close", dmh: "during the day" }[F.earnings.hour] || ""}</span>`]);
      if (F.industry) kv.push(["Industry", fmt.esc(F.industry)]);
    }
    if (yr?.rsi != null) kv.push(["RSI 14", `<span class="num">${yr.rsi.toFixed(0)}</span> <span class="dim">${yr.rsi >= 70 ? "overbought" : yr.rsi <= 30 ? "oversold" : "neutral"}</span>`]);
    const note = fu?.err && !isCrypto(s) ? `<div class="dim" style="margin-top:8px">${fmt.esc(fu.err)}</div>` : "";
    const sig = yr?.signals?.length
      ? yr.signals.map((x) => `<div class="signal ${x.tone.toLowerCase()}"><span class="n">${fmt.esc(x.name)}</span><span class="tx">${fmt.esc(x.text)}</span></div>`).join("")
      : `<div class="dim">${state.charts.get(s + "|1y")?.err ? fmt.esc(state.charts.get(s + "|1y").err) : "Reading the daily chart…"}</div>`;
    let val = "";
    if (!isCrypto(s)) {
      value.need(s);
      const m = value.model(s);
      const tone = m.gap == null ? "" : m.gap > 0 ? "down" : "up";
      val = `<div class="value-mini"><div class="section-title">${icon("value")} Graham value</div>
        <div class="vm-row"><span class="vm-big">${m.value ? fmt.price(m.value) : "—"}</span><span class="${tone}">${fmt.esc(value.verdict(m))}</span></div>
        <div class="vm-formula num">${m.eps != null ? `${m.eps.toFixed(2)} × (8.5 + 2×${m.g.toFixed(1)}) × 4.4 ÷ ${m.y.toFixed(2)}` : m.loading ? "Reading earnings…" : "No earnings figure yet."}</div>
        <button class="link-btn" data-go="company">Inputs and how it works</button></div>`;
    }
    f.body.innerHTML = `<div class="stats-grid">
      <div><div class="section-title">${fmt.esc(F?.name || s)}</div><div class="kv">${kv.map(([k, v]) => `<span class="k">${k}</span><span>${v}</span>`).join("")}</div>${note}</div>
      <div>${val}<div class="section-title">Signals · daily bars</div>${sig}</div></div>`;
    f.body.querySelector("[data-go]")?.addEventListener("click", () => openView("company"));
  };
  const p = painter(paint);
  sub("stats", p);
  sub("company", p);
  sub("symbol", () => {
    needFundamentals(state.symbol);
    needChart(state.symbol, "1y");
    needChart(state.symbol, "1d");
    p();
  });
  sub("quotes", p);
  if (state.symbol) needChart(state.symbol, "1d");
  paint();
  return f.root;
}

// -------------------------------------------------------------------- movers

export function movers(opts) {
  const f = frame("movers", "Movers", opts);
  f.sub.textContent = "US stocks today";
  const paint = () => {
    const m = state.movers;
    if (!m) return (f.body.innerHTML = empty("Loading…"));
    if (m.err) return (f.body.innerHTML = empty(fmt.esc(m.err)));
    const rows = (list) =>
      list
        .slice(0, 8)
        .map((x) => `<div class="mover-row" data-nav data-s="${fmt.esc(x.symbol)}"><span class="mv-sym">${logoHtml(x.symbol, 18)}${fmt.esc(x.symbol)}</span><span class="num">${fmt.price(x.price)}</span><span class="num ${fmt.tone(x.change_pct)}" style="text-align:right">${fmt.pct(x.change_pct)}</span></div>`)
        .join("");
    f.body.innerHTML = `<div class="subhead">Gainers</div>${rows(m.ok.gainers)}<div class="subhead">Losers</div>${rows(m.ok.losers)}`;
    f.body.querySelectorAll(".mover-row").forEach((r, i) => (r.onclick = (e) => {
      state.cursor.movers = i;
      e.ctrlKey || e.metaKey ? newTab("dashboard", r.dataset.s) : open(r.dataset.s);
    }));
    fillLogos(f.body);
    markCursor(f.root, "movers");
  };
  sub("movers", painter(paint));
  needMovers();
  setInterval(needMovers, 2 * 60e3);
  paint();
  return f.root;
}

// ----------------------------------------------------------------- portfolio

export function portfolio(opts) {
  const f = frame("portfolio", "Portfolio", opts);
  const form = el(`<form class="pf-form" title="Sontara keeps the record only. It never places trades.">
    <input class="input sym" placeholder="Ticker" spellcheck="false"><input class="input" placeholder="Shares" inputmode="decimal">
    <input class="input" placeholder="Price" inputmode="decimal" title="Leave empty to use the live price">
    <button class="btn" data-a="add" title="Record a purchase">Bought</button><button class="btn" data-a="sell" title="Record a sale">Sold</button></form>`);
  f.root.appendChild(form);
  let action = "add";
  form.querySelectorAll("button").forEach((b) => (b.onclick = () => (action = b.dataset.a)));
  form.onsubmit = async (e) => {
    e.preventDefault();
    const [sym, sh, pr] = [...form.querySelectorAll("input")].map((i) => i.value.trim());
    const shares = sh ? Number(sh) : null;
    const price = pr ? Number(pr) : null;
    try {
      state.portfolio = action === "add"
        ? await call("hold_add", { symbol: sym, shares, price })
        : await call("hold_sell", { symbol: sym, shares, price });
      form.querySelectorAll("input").forEach((i) => (i.value = ""));
      build();
    } catch (err) {
      toast(err);
    }
  };
  // Rows are built when holdings change; live prices only update numbers,
  // so logos don't flicker.
  const rows = new Map();
  const build = () => {
    rows.clear();
    const P = state.portfolio;
    if (!P.holdings.length) {
      f.sub.textContent = "";
      f.body.innerHTML = empty("No holdings yet. Record a purchase below to follow its value and profit.<br><span class='faint'>Records only: Sontara never places trades.</span>");
      return;
    }
    f.body.innerHTML = "";
    for (const h of P.holdings) {
      const r = el(`<div class="pf-row" data-nav title="Right-click to remove"><span class="pf-l"></span>
        <div class="pf-name"><div class="wl-sym">${fmt.esc(h.symbol)}</div><div class="wl-name num">${fmt.size(h.shares)} @ ${fmt.price(h.avg_cost)}</div></div>
        <div class="pf-num"><div class="num v"></div><div class="num p"></div></div></div>`);
      r.querySelector(".pf-l").replaceWith(logo(h.symbol, 24));
      r.onclick = (e) => (e.ctrlKey || e.metaKey ? newTab("dashboard", h.symbol) : open(h.symbol));
      r.oncontextmenu = async (e) => {
        e.preventDefault();
        state.portfolio = await call("hold_remove", { symbol: h.symbol });
        build();
      };
      f.body.appendChild(r);
      rows.set(h.symbol, { r, h });
    }
    markCursor(f.root, "portfolio");
    paint();
  };
  const paint = () => {
    let tv = 0;
    let tc = 0;
    let td = 0;
    for (const { r, h } of rows.values()) {
      const q = quote(h.symbol);
      const px = q?.price ?? h.avg_cost;
      const v = h.shares * px;
      const cost = h.shares * h.avg_cost;
      const prev = q ? px / (1 + q.change_pct / 100) : px;
      tv += v;
      tc += cost;
      td += h.shares * (px - prev);
      const pnl = v - cost;
      r.querySelector(".v").textContent = fmt.money(v);
      const p = r.querySelector(".p");
      p.textContent = cost ? fmt.pct((pnl / cost) * 100) : fmt.money(pnl);
      p.className = "num p " + fmt.tone(pnl);
    }
    if (rows.size) {
      f.sub.innerHTML = `<span class="num">${fmt.money(tv)}</span> · <span class="num ${fmt.tone(td)}" title="Today">${td >= 0 ? "+" : ""}${fmt.money(td)}</span>`;
      f.sub.title = `Total profit ${fmt.money(tv - tc)}, realized ${fmt.money(state.portfolio.realized)}`;
    }
  };
  sub("quotes", painter(paint));
  call("portfolio").then((p) => {
    state.portfolio = p;
    build();
  });
  return f.root;
}

export const PANELS = { watchlist, chart, book, trades, news, stats, company, movers, portfolio, oil, macro, congress, supply };

export { inApp };
