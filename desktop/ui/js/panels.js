// Every panel: watchlist, chart, order book, trades, news, key stats,
// company, movers and portfolio. Each one draws from the store and redraws
// when its topic is published. Any panel can be popped out into a window
// of its own.

import { call, inApp } from "./api.js";
import { Chart } from "./chart.js";
import * as fmt from "./format.js";
import {
  closeTicker, isCrypto, nameOf, needChart, needCompany, needFundamentals, needMovers, needNews, open, pub,
  pushWants, quote, setRange, state, sub, toast,
} from "./store.js";

const ICON = {
  pop: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M9.5 2.5h4v4M13.5 2.5 8 8M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3"/></svg>',
  x: "×",
};

/** Redraws at most once a frame, however many updates arrive. */
function painter(fn) {
  let queued = false;
  return () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      fn();
    });
  };
}

function el(html) {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
}

/** The frame every panel shares: a header with a title and controls. */
function frame(id, title, { pop = true, solo = false } = {}) {
  const p = el(`<section class="panel" data-panel="${id}">
    <header class="panel-head"><span class="panel-title">${title}</span><span class="panel-sub"></span>
      <span class="spacer"></span><span class="controls" style="display:flex;gap:6px;align-items:center"></span></header>
    <div class="panel-body"></div></section>`);
  if (pop && !solo) {
    const b = el(`<button class="icon-btn" title="Open in its own window">${ICON.pop}</button>`);
    b.onclick = () => call("open_window", { panel: id, symbol: state.symbol }).catch(toast);
    p.querySelector(".panel-head").appendChild(b);
  }
  return {
    root: p,
    head: p.querySelector(".panel-head"),
    sub: p.querySelector(".panel-sub"),
    controls: p.querySelector(".controls"),
    body: p.querySelector(".panel-body"),
  };
}

const empty = (html) => `<div class="empty"><div>${html}</div></div>`;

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
      const r = el(`<div class="wl-row" draggable="true">
        <div style="min-width:0"><div class="wl-sym">${fmt.esc(s)}</div><div class="wl-name"></div></div>
        <span class="wl-price num"></span><span class="wl-chg num"></span></div>`);
      r.onclick = () => open(s);
      r.oncontextmenu = async (e) => {
        e.preventDefault();
        state.watchlist = await call("watch_remove", { symbol: s });
        pub("watchlist");
      };
      r.title = "Click to open · drag to reorder · right-click to remove";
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

export function chart(opts) {
  const f = frame("chart", "", opts);
  f.head.querySelector(".panel-title").remove();
  const quoteHead = el(`<div class="quote-head"><span class="sym"></span><span class="price num"></span><span class="chg num"></span><span class="panel-sub name"></span></div>`);
  f.head.insertBefore(quoteHead, f.sub);
  const ranges = el(`<div class="tabs"></div>`);
  RANGES.forEach((r) => {
    const b = el(`<button class="tab">${r}</button>`);
    b.onclick = () => setRange(r);
    ranges.appendChild(b);
  });
  const studies = el(`<div style="display:flex;gap:4px"></div>`);
  STUDIES.forEach(([k, label]) => {
    const b = el(`<button class="chip" data-k="${k}">${label}</button>`);
    b.onclick = () => {
      state.studies.has(k) ? state.studies.delete(k) : state.studies.add(k);
      call("set_studies", { studies: [...state.studies] }).catch(toast);
      pub("chart");
    };
    studies.appendChild(b);
  });
  const style = el(`<button class="chip off" title="Candles or line">Candles</button>`);
  style.onclick = () => {
    state.chartStyle = state.chartStyle === "candles" ? "line" : "candles";
    call("set_chart_style", { style: state.chartStyle }).catch(toast);
    pub("chart");
  };
  f.controls.append(studies, style, ranges);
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
    studies.querySelectorAll(".chip").forEach((b) => b.classList.toggle("off", !state.studies.has(b.dataset.k)));
    style.textContent = state.chartStyle === "candles" ? "Candles" : "Line";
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
    note.textContent = entry.data.source;
    shownKey = key;
    c.set(entry.data, { style: state.chartStyle, studies: new Set(state.studies), range: state.range });
  };
  const p = painter(paint);
  sub("chart", p);
  sub("symbol", p);
  sub("stats", p);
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

// ---------------------------------------------------------------------- news

export function news(opts) {
  const f = frame("news", "News", opts);
  const paint = () => {
    const s = state.symbol;
    const n = state.news.get(s);
    f.sub.textContent = n?.ok ? n.ok.source : "";
    if (!s) return (f.body.innerHTML = "");
    if (!n) return (f.body.innerHTML = empty("Loading headlines…"));
    if (n.err) return (f.body.innerHTML = empty(`<span class="error-text">${fmt.esc(n.err)}</span>`));
    if (!n.ok.items.length) return (f.body.innerHTML = empty("No recent headlines."));
    f.body.innerHTML = n.ok.items
      .map((h, i) => `<div class="news-item" data-i="${i}"><div class="t">${fmt.esc(h.title)}</div>
        <div class="m">${fmt.esc(h.publisher)} · ${fmt.ago(h.time)}</div></div>`)
      .join("");
    f.body.querySelectorAll(".news-item").forEach((d) => {
      d.onclick = () => call("open_link", { url: n.ok.items[+d.dataset.i].url }).catch(toast);
    });
  };
  const p = painter(paint);
  sub("news", p);
  sub("symbol", () => {
    needNews(state.symbol);
    p();
  });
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
    f.body.innerHTML = `<div class="stats-grid">
      <div><div class="section-title">${fmt.esc(F?.name || s)}</div><div class="kv">${kv.map(([k, v]) => `<span class="k">${k}</span><span>${v}</span>`).join("")}</div>${note}</div>
      <div><div class="section-title">Signals · daily bars</div>${sig}</div></div>`;
  };
  const p = painter(paint);
  sub("stats", p);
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

// ------------------------------------------------------------------- company

export function company(opts) {
  const f = frame("company", "Company", opts);
  f.body.classList.add("pad");
  const paint = () => {
    const s = state.symbol;
    if (!s) return (f.body.innerHTML = "");
    if (isCrypto(s)) return (f.body.innerHTML = empty("Company numbers are for stocks. " + fmt.esc(s) + " is a coin."));
    needCompany(s);
    const fin = state.financials.get(s);
    const br = state.breakdown.get(s)?.ok;
    if (!fin) return (f.body.innerHTML = empty("Reading the company's reports from SEC EDGAR…"));
    if (fin.err) return (f.body.innerHTML = empty(`<span class="error-text">${fmt.esc(fin.err)}</span>`));
    const F = fin.ok;
    f.sub.textContent = F.name;
    const qs = F.quarters;
    const last4 = qs.slice(-4);
    const prev4 = qs.slice(-8, -4);
    const sum = (arr, k) => (arr.length === 4 && arr.every((p) => p[k] != null) ? arr.reduce((a, p) => a + p[k], 0) : null);
    const rev = sum(last4, "revenue");
    const revPrev = sum(prev4, "revenue");
    const net = sum(last4, "net");
    const gross = sum(last4, "gross");
    const op = sum(last4, "operating");
    const ops = sum(last4, "cash_ops");
    const capex = last4.reduce((a, p) => a + (p.capex || 0), 0);
    const q = quote(s);
    const mcap = F.shares && q ? F.shares[0] * q.price : null;
    const card = (k, v, sub = "") => `<div class="co-card"><div class="k">${k}</div><div class="v">${v}</div><div class="s">${sub}</div></div>`;
    const growth = rev && revPrev ? ((rev / revPrev - 1) * 100) : null;
    const cards = [
      card("Sales, last 4 quarters", fmt.money(rev, F.currency), growth != null ? `<span class="${fmt.tone(growth)}">${fmt.pct(growth)} on a year before</span>` : ""),
      card("Profit, last 4 quarters", fmt.money(net, F.currency), rev && net != null ? `<span class="dim">${((net / rev) * 100).toFixed(1)}% of sales</span>` : ""),
      card("Gross margin", gross != null && rev ? ((gross / rev) * 100).toFixed(1) + "%" : "—", op != null && rev ? `<span class="dim">operating ${((op / rev) * 100).toFixed(1)}%</span>` : ""),
      card("Free cash flow", ops != null ? fmt.money(ops - capex, F.currency) : "—", `<span class="dim">last 4 quarters</span>`),
      card("Market value", mcap ? fmt.money(mcap) : "—", F.shares ? `<span class="dim">${fmt.size(F.shares[0])} shares</span>` : ""),
    ];
    const rt = F.ratings[F.ratings.length - 1];
    if (rt) {
      const tot = rt.strong_buy + rt.buy + rt.hold + rt.sell + rt.strong_sell;
      cards.push(card("Analysts", `${Math.round(((rt.strong_buy + rt.buy) / Math.max(1, tot)) * 100)}% buy`, `<span class="dim">${tot} analysts, ${rt.hold} hold, ${rt.sell + rt.strong_sell} sell</span>`));
    }
    let html = `<div class="co-cards">${cards.join("")}</div>`;
    html += `<div class="section-title">Sales and profit by quarter</div><div class="bars"><canvas></canvas></div>`;
    if (br?.groups?.length) {
      for (const g of br.groups.slice(0, 2)) {
        const max = Math.max(...g.slices.map((x) => x.value));
        html += `<div class="section-title" style="margin-top:6px">${fmt.esc(g.title)} <span class="dim">· ${fmt.esc(br.form)} ${fmt.esc(br.filed)}</span></div>`;
        html += g.slices
          .map((x) => {
            const gr = x.prior ? (x.value / x.prior - 1) * 100 : null;
            return `<div class="slice-row"><span>${fmt.esc(x.name)}<div class="slice-bar" style="width:${((x.value / max) * 100).toFixed(1)}%"></div></span>
              <span class="num" style="text-align:right">${fmt.money(x.value, F.currency)}</span><span class="num ${fmt.tone(gr)}" style="text-align:right">${gr != null ? fmt.pct(gr) : ""}</span></div>`;
          })
          .join("");
      }
    }
    const quotes = (title, list) =>
      list?.length
        ? `<div class="section-title" style="margin-top:14px">${title}</div><div class="quote-list">${list
            .slice(0, 4)
            .map((x) => `<div class="q">“${fmt.esc(x.text)}”<div class="src" data-url="${fmt.esc(x.url)}">${fmt.esc(x.source)} ↗</div></div>`)
            .join("")}</div>`
        : "";
    html += quotes("What they expect", br?.outlook);
    html += quotes("Announced", br?.highlights);
    if (F.events?.length) {
      html += `<div class="section-title" style="margin-top:14px">Recent filings</div><div class="quote-list">${F.events
        .slice(0, 6)
        .map((e) => `<div class="q"><span class="num dim">${fmt.date(e.date)}</span> · ${fmt.esc(e.form)} · ${fmt.esc(e.what)} <span class="src" data-url="${fmt.esc(e.url)}">open ↗</span></div>`)
        .join("")}</div>`;
    }
    if (F.notes?.length) html += `<div class="dim" style="margin-top:10px">${F.notes.map(fmt.esc).join(" ")}</div>`;
    f.body.innerHTML = html;
    f.body.querySelectorAll("[data-url]").forEach((d) => (d.onclick = () => call("open_link", { url: d.dataset.url }).catch(toast)));
    bars(f.body.querySelector(".bars canvas"), qs.slice(-12), F.currency);
  };
  const p = painter(paint);
  sub("company", p);
  sub("symbol", p);
  paint();
  return f.root;
}

/** Quarterly sales (violet) and profit (green or red) as paired bars. */
function bars(cv, qs, cur) {
  if (!cv || !qs.length) return;
  requestAnimationFrame(() => {
    const dpr = window.devicePixelRatio || 1;
    const W = cv.clientWidth;
    const H = cv.clientHeight;
    cv.width = W * dpr;
    cv.height = H * dpr;
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    const vals = qs.flatMap((q) => [q.revenue || 0, q.net || 0]);
    const max = Math.max(...vals, 1);
    const min = Math.min(0, ...vals);
    const left = 54;
    const bottom = H - 18;
    const yOf = (v) => 6 + ((max - v) / (max - min)) * (bottom - 6);
    g.font = '10.5px "JetBrains Mono", Consolas, monospace';
    g.fillStyle = "#74708a";
    g.strokeStyle = "#14131e";
    [max, max / 2, 0].forEach((v) => {
      const y = Math.round(yOf(v)) + 0.5;
      g.beginPath();
      g.moveTo(left, y);
      g.lineTo(W, y);
      g.stroke();
      g.fillText(fmt.money(v, cur), 0, y + 4);
    });
    const slot = (W - left) / qs.length;
    const bw = Math.min(16, slot * 0.32);
    qs.forEach((q, i) => {
      const x = left + i * slot + slot / 2;
      const r = q.revenue || 0;
      g.fillStyle = "rgba(154, 134, 255, 0.75)";
      g.fillRect(x - bw - 1, yOf(r), bw, yOf(0) - yOf(r));
      const n = q.net || 0;
      g.fillStyle = n >= 0 ? "rgba(38, 208, 124, 0.8)" : "rgba(255, 92, 102, 0.8)";
      g.fillRect(x + 1, Math.min(yOf(n), yOf(0)), bw, Math.abs(yOf(0) - yOf(n)));
      if (i % Math.ceil(qs.length / 6) === 0) {
        const d = new Date(q.end + "T00:00:00");
        g.fillStyle = "#74708a";
        g.fillText(d.toLocaleDateString("en-US", { month: "short", year: "2-digit" }), x - 18, H - 4);
      }
    });
  });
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
        .map((x) => `<div class="mover-row" data-s="${fmt.esc(x.symbol)}"><span>${fmt.esc(x.symbol)}</span><span class="num">${fmt.price(x.price)}</span><span class="num ${fmt.tone(x.change_pct)}" style="text-align:right">${fmt.pct(x.change_pct)}</span></div>`)
        .join("");
    f.body.innerHTML = `<div class="subhead">Gainers</div>${rows(m.ok.gainers)}<div class="subhead">Losers</div>${rows(m.ok.losers)}`;
    f.body.querySelectorAll(".mover-row").forEach((r) => (r.onclick = () => open(r.dataset.s)));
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
  const form = el(`<form class="pf-form"><input class="input sym" placeholder="Ticker" spellcheck="false">
    <input class="input" placeholder="Shares" inputmode="decimal"><input class="input" placeholder="Price" inputmode="decimal" title="Leave empty to use the live price">
    <button class="btn" data-a="add">Bought</button><button class="btn" data-a="sell">Sold</button>
    <span class="dim" style="align-self:center;font-size:11px;margin-left:auto">Records only. Sontara never places trades.</span></form>`);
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
      paint();
    } catch (err) {
      toast(err);
    }
  };
  const paint = () => {
    const P = state.portfolio;
    if (!P.holdings.length) {
      f.sub.textContent = "";
      return (f.body.innerHTML = empty("No holdings yet. Record a purchase below to follow its value and profit."));
    }
    let tv = 0;
    let tc = 0;
    let td = 0;
    const rows = P.holdings.map((h) => {
      const q = quote(h.symbol);
      const px = q?.price ?? h.avg_cost;
      const v = h.shares * px;
      const cost = h.shares * h.avg_cost;
      const prev = q ? px / (1 + q.change_pct / 100) : px;
      tv += v;
      tc += cost;
      td += h.shares * (px - prev);
      const pnl = v - cost;
      return `<div class="pf-row num" data-s="${fmt.esc(h.symbol)}"><span style="font-family:var(--sans);cursor:pointer">${fmt.esc(h.symbol)}</span><span>${fmt.size(h.shares)}</span>
        <span>${fmt.price(h.avg_cost)}</span><span>${fmt.money(v)}</span><span class="${fmt.tone(pnl)}">${fmt.money(pnl)} ${cost ? `(${fmt.pct((pnl / cost) * 100)})` : ""}</span>
        <button class="icon-btn" style="width:22px;height:22px" title="Remove" data-rm="${fmt.esc(h.symbol)}">×</button></div>`;
    });
    f.sub.innerHTML = `<span class="num">${fmt.money(tv)}</span> · today <span class="num ${fmt.tone(td)}">${fmt.money(td)}</span> · total <span class="num ${fmt.tone(tv - tc)}">${fmt.money(tv - tc)}</span>`;
    f.body.innerHTML = `<div class="pf-row head"><span>Ticker</span><span>Shares</span><span>Avg cost</span><span>Value</span><span>Profit</span><span></span></div>${rows.join("")}`;
    f.body.querySelectorAll("[data-s] > span:first-child").forEach((d) => (d.onclick = () => open(d.parentElement.dataset.s)));
    f.body.querySelectorAll("[data-rm]").forEach((b) => {
      b.onclick = async () => {
        state.portfolio = await call("hold_remove", { symbol: b.dataset.rm });
        paint();
      };
    });
  };
  sub("quotes", painter(paint));
  call("portfolio").then((p) => {
    state.portfolio = p;
    paint();
  });
  return f.root;
}

// -------------------------------------------------------------- tab groups

/** Several panels sharing one frame, switched by tabs in the header. */
export function tabbed(id, items, opts) {
  const root = el(`<div class="stack" style="min-height:0"></div>`);
  const tabs = el(`<div class="tabs" style="margin-left:-6px"></div>`);
  const made = new Map();
  const key = "sontara.tab." + id;
  let current = localStorage.getItem(key) || items[0][0];
  if (!items.some(([k]) => k === current)) current = items[0][0];
  const show = (k) => {
    current = k;
    localStorage.setItem(key, k);
    tabs.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.k === k));
    if (!made.has(k)) {
      const make = items.find(([kk]) => kk === k)[2];
      const node = make(opts);
      node.style.flex = "1";
      made.set(k, node);
      root.appendChild(node);
    }
    for (const [kk, node] of made) node.style.display = kk === k ? "" : "none";
    // The tabs take the place of the shown panel's title.
    const head = made.get(k).querySelector(".panel-head");
    head.querySelector(".panel-title")?.remove();
    head.prepend(tabs);
  };
  items.forEach(([k, label]) => {
    const b = el(`<button class="tab" data-k="${k}">${label}</button>`);
    b.onclick = () => show(k);
    tabs.appendChild(b);
  });
  show(current);
  return root;
}

export const PANELS = { watchlist, chart, book, trades, news, stats, company, movers, portfolio };

/** Ticker tabs along the top bar. */
export function tickerTabs(host) {
  const paint = () => {
    host.innerHTML = "";
    for (const s of state.tickers) {
      const q = quote(s);
      const t = el(`<div class="tick-tab${s === state.symbol ? " active" : ""}"><span class="sym">${fmt.esc(s)}</span>
        <span class="num ${q?.live ? fmt.tone(q.change_pct) : "sample"}" style="font-size:11px">${q ? fmt.pct(q.change_pct) : ""}</span><span class="x" title="Close">×</span></div>`);
      t.onclick = (e) => (e.target.classList.contains("x") ? closeTicker(s) : open(s));
      t.onauxclick = (e) => e.button === 1 && closeTicker(s);
      host.appendChild(t);
    }
  };
  const p = painter(paint);
  sub("tickers", p);
  sub("symbol", p);
  sub("quotes", p);
  paint();
}

export { inApp };
