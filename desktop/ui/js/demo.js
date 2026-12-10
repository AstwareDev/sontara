// A stand-in backend for working on the UI in a normal browser. It makes
// up prices that wander, an order book, trades and charts. The real app
// never uses it: inside Tauri every call goes to Rust.

const listeners = new Map();
const emit = (ev, payload) => (listeners.get(ev) || []).forEach((fn) => fn(payload));

let seed = 7;
const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647);
const gauss = () => (rnd() + rnd() + rnd() + rnd() - 2) / 1.15;

const BASE = { AAPL: 231.4, MSFT: 438.2, NVDA: 142.6, TSLA: 352.1, AMZN: 214.8, SPY: 604.3, BTC: 96420, ETH: 3612, SOL: 238.4 };
const NAMES = {
  BTC: "Bitcoin", ETH: "Ethereum", SOL: "Solana", AAPL: "Apple", MSFT: "Microsoft", NVDA: "Nvidia", TSLA: "Tesla",
  AMZN: "Amazon", SPY: "S&P 500 fund (SPDR)", AMD: "Advanced Micro Devices (AMD)", TSM: "Taiwan Semiconductor (TSMC)",
  GOOGL: "Alphabet (Google) class A", META: "Meta Platforms (Facebook)", PLTR: "Palantir",
};
const CRYPTO = ["BTC", "ETH", "SOL", "XRP", "DOGE"];
const VENUES = [
  ["Binance", "BIN"], ["Coinbase", "CB"], ["Kraken", "KRK"], ["OKX", "OKX"], ["Bybit", "BYB"],
  ["KuCoin", "KUC"], ["Gate.io", "GATE"], ["Bitget", "BGT"], ["Crypto.com", "CDC"], ["MEXC", "MEXC"],
];
const prices = {};
const open = {};
let watchlist = ["AAPL", "MSFT", "NVDA", "TSLA", "AMZN", "SPY", "BTC", "ETH"];
let wants = {};
let portfolio = { holdings: [{ symbol: "AAPL", shares: 20, avg_cost: 188.5 }, { symbol: "BTC", shares: 0.25, avg_cost: 61000 }], realized: 0 };

function price(s) {
  if (!(s in prices)) {
    const h = [...s].reduce((a, c) => a * 31 + c.charCodeAt(0), 7) % 50000;
    prices[s] = BASE[s] ?? 20 + h / 100;
    open[s] = prices[s] * (1 - (((h % 800) / 100 - 4) / 100));
  }
  return prices[s];
}
const isCrypto = (s) => CRYPTO.includes(s) || s.endsWith("-USD");

function step() {
  const syms = new Set([...watchlist, ...(wants.quotes || [])]);
  const out = [];
  for (const s of syms) {
    const p = price(s);
    const np = p * (1 + gauss() * (isCrypto(s) ? 0.0009 : 0.0005));
    prices[s] = np;
    out.push({ symbol: s, price: np, change_pct: (np / open[s] - 1) * 100, source: isCrypto(s) ? "Binance" : "Alpaca", live: true });
  }
  emit("quotes", out);
}

function bookTick() {
  const s = wants.book;
  if (!s) return;
  const mid = price(s);
  const tick = mid > 1000 ? 0.5 : mid > 50 ? 0.01 : 0.001;
  const all = wants.bookFrom === "all";
  const mk = (dir) =>
    Array.from({ length: 20 }, (_, i) => ({
      price: mid + dir * (i + 1) * tick * (1 + Math.floor(rnd() * 2)) + dir * i * tick,
      size: (isCrypto(s) ? 0.05 : 20) * (0.3 + rnd() * 3 + (rnd() < 0.08 ? 8 : 0)),
    }));
  const from = () => VENUES.filter(() => rnd() < 0.35).slice(0, 4).map((v) => v[1]);
  const book = { bids: mk(-1), asks: mk(1), full_depth: isCrypto(s) };
  if (!isCrypto(s)) { book.bids = book.bids.slice(0, 1); book.asks = book.asks.slice(0, 1); }
  emit("book", {
    symbol: s, source: all ? "All exchanges" : isCrypto(s) ? "Binance" : "Alpaca", book,
    bid_from: all ? book.bids.map(from) : [], ask_from: all ? book.asks.map(from) : [],
  });
  const n = Math.floor(rnd() * 4);
  if (n) {
    const prints = Array.from({ length: n }, () => {
      const buy = rnd() < 0.52;
      return {
        price: mid + (buy ? tick : -tick), size: (isCrypto(s) ? 0.02 : 10) * (0.2 + rnd() * (rnd() < 0.1 ? 40 : 4)),
        time_ms: Date.now(), side: buy ? "buy" : "sell", venue: all ? VENUES[Math.floor(rnd() * 10)][1] : null,
      };
    });
    emit("prints", { symbol: s, source: "Binance", prints });
  }
}

function candles(symbol, range) {
  const spec = { "1d": [78, 300], "5d": [390, 300], "1m": [22, 86400], "6m": [326, 86400], "1y": [452, 86400], "5y": [460, 604800] }[range];
  const [n, dt] = spec;
  const now = Math.floor(Date.now() / 1000);
  let p = price(symbol) * (range === "5y" ? 0.35 : range === "1y" ? 0.7 : range === "6m" ? 0.82 : 0.97);
  const vol = range === "1d" || range === "5d" ? 0.0018 : 0.016;
  const drift = Math.pow(price(symbol) / p, 1 / n) - 1;
  const out = [];
  for (let i = 0; i < n; i++) {
    const o = p;
    const c = o * (1 + drift + gauss() * vol);
    const h = Math.max(o, c) * (1 + Math.abs(gauss()) * vol * 0.6);
    const l = Math.min(o, c) * (1 - Math.abs(gauss()) * vol * 0.6);
    out.push({ t: now - (n - i) * dt, o, h, l, c, v: Math.round(1e6 * (0.5 + rnd() * 1.5 + (Math.abs(c - o) / o) * 40)) });
    p = c;
  }
  const k = price(symbol) / out[out.length - 1].c;
  return out.map((x) => ({ ...x, o: x.o * k, h: x.h * k, l: x.l * k, c: x.c * k }));
}

function sma(c, n) {
  let sum = 0;
  return c.map((x, i) => {
    sum += x.c;
    if (i >= n) sum -= c[i - n].c;
    return i >= n - 1 ? sum / n : null;
  });
}

/** Prices in a chart from the real code (demo-chart.js), scaled to `k`. */
function scaled(src, k) {
  const p = (v) => (v == null ? v : v * k);
  const marks = Object.fromEntries(Object.entries(src.theories).map(([key, ms]) => [key, ms.map((m) =>
    m.kind === "Area" ? { ...m, top: m.top.map(p), bottom: m.bottom.map(p) } : { ...m, y0: p(m.y0), y1: p(m.y1) })]));
  return {
    ...src,
    candles: src.candles.map((c) => ({ ...c, o: p(c.o), h: p(c.h), l: p(c.l), c: p(c.c) })),
    sma_fast: src.sma_fast.map(p),
    sma_slow: src.sma_slow.map(p),
    bands: src.bands.map((b) => b && { lower: p(b.lower), mid: p(b.mid), upper: p(b.upper) }),
    boxes: src.boxes.map((b) => ({ ...b, top: p(b.top), bottom: p(b.bottom) })),
    outlook: src.outlook && { ...src.outlook, boxes: src.outlook.boxes.map((b) => ({ ...b, top: p(b.top), bottom: p(b.bottom) })) },
    theories: marks,
  };
}

function chart(symbol, range) {
  // Daily stock charts come from the real studies code.
  if ((range === "1y" || range === "6m") && !isCrypto(symbol) && DEMO_CHART) {
    const d = scaled(DEMO_CHART, price(symbol) / 231.4);
    const start = range === "6m" ? d.candles.length - 126 : d.start;
    return { ...d, start, symbol, range, source: "Demo (made-up prices)", signals: symbol === "AAPL" && range === "1y" ? d.signals : [] };
  }
  const c = candles(symbol, range);
  const mid = sma(c, 20);
  const bands = mid.map((m, i) => {
    if (m == null) return null;
    const w = c.slice(i - 19, i + 1);
    const sd = Math.sqrt(w.reduce((a, x) => a + (x.c - m) ** 2, 0) / 20);
    return { lower: m - 2 * sd, mid: m, upper: m + 2 * sd };
  });
  const boxes = [];
  for (let i = 30; i < c.length - 20; i += 37) {
    const seg = c.slice(i, i + 18);
    boxes.push({ start: i, end: i + 18, top: Math.max(...seg.map((x) => x.h)), bottom: Math.min(...seg.map((x) => x.l)), broke: rnd() < 0.6 ? "Up" : "Down" });
  }
  const daily = ["6m", "1y", "5y"].includes(range);
  return {
    symbol, range, source: isCrypto(symbol) ? "Binance" : "Yahoo", candles: c, start: daily ? Math.min(200, c.length - 60) : 0,
    sma_fast: sma(c, 50), sma_slow: sma(c, 200), bands, boxes, rsi: 58.4,
    signals: range === "1y" ? [
      { name: "Darvas", text: "Broke above its box (top 228.10) on Nov 14, on 1.8× normal volume: a confirmed breakout.", tone: "Good" },
      { name: "50/200", text: "The 50-day average crossed above the 200-day on Sep 3 (a golden cross) and is still above.", tone: "Good" },
      { name: "RSI 14", text: "58: neither overbought nor oversold.", tone: "Neutral" },
      { name: "Bollinger", text: "Price is in the upper half of the bands; the bands are narrowing.", tone: "Neutral" },
    ] : [],
  };
}

const later = (ms, fn) => setTimeout(fn, ms);
const later2 = (ms, v) => new Promise((r) => setTimeout(() => r(v), ms));
const aiDemo = { url: "https://nvidia-nim.astware.dev/v1", model: "moonshotai/kimi-k3.1-pro", effort: "low", bars: 10, tavily: null, tavily_env: false };

/** A scripted conversation, streamed the way the real agent does it. */
function demoChat(a) {
  const q = a.text.toLowerCase();
  const sym = a.symbol || "AAPL";
  const id = a.id;
  const ev = (event) => emit("update", { Chat: { id, event } });
  let t = 250;
  const at = (fn, gap = 300) => { t += gap; later(t, fn); };
  const say = (text) => text.split(/(?<=\s)/).forEach((w) => at(() => ev({ kind: "text", delta: w }), 28));
  const step = (name, label, note, ms = 700) => {
    const call = "c" + Math.random().toString(36).slice(2, 7);
    at(() => ev({ kind: "tool_start", call, name, label }), 120);
    at(() => ev({ kind: "tool_done", call, ok: true, note }), ms);
    return call;
  };
  const widget = (w) => at(() => ev({ kind: "widget", call: "w", widget: w }), 200);
  const think = (text) => text.split(/(?<=\s)/).forEach((w) => at(() => ev({ kind: "thinking", delta: w }), 18));
  const cs = chart(sym, "6m").candles.slice(-110).map((k) => ({ t: k.t, o: k.o, h: k.h, l: k.l, c: k.c, v: k.v || 0 }));
  const lastC = cs[cs.length - 1];
  if (/forecast|analy|predict|next/.test(q)) {
    think("The user wants an analysis of " + sym + ". I should read the chart theories first, then check the news, and only then commit to a forecast. ");
    step("analyze_chart", "Reading the chart of " + sym, sym + ": 252 daily bars, last close " + lastC.c.toFixed(2));
    step("get_news", "Reading the news on " + sym, "15 headlines");
    step("web_search", "Searching the web: " + sym + " earnings guidance", "searched", 1100);
    widget({ type: "chart", symbol: sym, range: "6m", title: sym + " · 6m with key levels", candles: cs, levels: [
      { price: lastC.c * 1.045, label: "Resistance" }, { price: lastC.c * 0.955, label: "Support" } ] });
    widget({ type: "metrics", title: "What the theories say", items: [
      { label: "Darvas box", value: "Breakout", tone: "up", note: "closed above the top on 1.8× volume" },
      { label: "50/200 average", value: "Golden cross", tone: "up", note: "since Sep 3" },
      { label: "RSI (14)", value: "58", note: "neither stretched nor washed out" },
      { label: "Graham value", value: "$171.40", tone: "down", note: "price is 35% above it" } ] });
    let prev = lastC.c, tt = lastC.t;
    const g = Array.from({ length: a.bars || 10 }, (_, i) => { tt += 86400 * (i % 5 === 4 ? 3 : 1); const o = prev; const c = o * (1 + 0.004 + (i % 3 === 2 ? -0.009 : 0.003) + gauss() * 0.002); prev = c; return { t: tt, o, h: Math.max(o, c) * 1.004, l: Math.min(o, c) * 0.996, c, v: 0 }; });
    widget({ type: "forecast", last_close: lastC.c, recent: cs.slice(-40), forecast: {
      symbol: sym, bias: "up", confidence: 64, candles: g, searches: [], headlines_read: 15, model: aiDemo.model, made_at: 0,
      summary: "The trend is up and the breakout is holding, but the price is well above its Graham value and RSI is close to stretched, so expect a climb with a pullback in the middle rather than a straight line.",
      reasons: ["Broke above its Darvas box on higher volume", "Earnings beat and a bigger buyback in the headlines", "Price sits above the Ichimoku cloud"],
      risks: ["Inflation data next week could hit big tech", "35% above Graham value leaves little margin of safety"] } });
    say("**Short version:** " + sym + " leans **up**, but I'd treat the climb as a path, not a promise. The ghost candles are now on your chart. A few things worth watching:\n\n- A close back inside the old box would cancel the breakout.\n- The support line above is where buyers stepped in last month.\n\n*A model's guess, not advice.*");
  } else if (/fuel|oil|reserve/.test(q)) {
    step("get_oil", "Reading oil and fuel stocks", "oil and fuel stocks", 1200);
    widget({ type: "bars", title: "Days of fuel cover, lowest first", unit: "days", items: [["Cyprus", 61], ["Lithuania", 74], ["Greece", 83], ["Slovenia", 88], ["Portugal", 94], ["Italy", 101], ["Germany", 118], ["France", 126]].map(([label, value]) => ({ label, value, note: "" })) });
    say("Cover is thinnest in the **eastern Mediterranean and the Baltics**. Cyprus and Lithuania sit well under the EU's 90-day minimum, Greece just below it.\n\nThe biggest strategic reserves are the US, China and Japan; ask me to compare them.");
  } else if (/watchlist|rank|portfolio/.test(q)) {
    step("get_portfolio", "Reading your portfolio", "8 watched, 2 held");
    widget({ type: "table", title: "Your watchlist, today", columns: ["Ticker", "Price", "Change", "Note"], rows: [["NVDA", "142.60", "+2.4%", "Leading"], ["AAPL", "231.40", "+0.8%", ""], ["MSFT", "438.20", "+0.3%", ""], ["BTC", "96,420", "−0.4%", "Quiet"], ["TSLA", "352.10", "−1.9%", "Weakest"]] });
    say("**NVDA** leads the list today; **TSLA** is the one to look at, down almost 2% against a flat market.");
  } else {
    step("get_news", "Reading the news on " + sym, "15 headlines");
    widget({ type: "news", symbol: sym, items: [["Reuters", "Shares rise as quarterly sales beat estimates"], ["Bloomberg", "Company expands its buyback by $10 billion"], ["CNBC", "Regulators open a review of the app store rules"]].map(([publisher, title], i) => ({ time: Math.floor(Date.now() / 1000) - (i + 1) * 5400, title, publisher, url: "https://example.com" })) });
    say("The tone is **mostly positive**: sales beat and a bigger buyback. The regulatory review is the one item that could matter for the price, but it's early.");
  }
  at(() => ev({ kind: "done" }), 200);
}
let DEMO_CHART = null;
import("./demo-chart.js").then((m) => (DEMO_CHART = m.CHART)).catch(() => {});

export const demo = {
  on(ev, fn) {
    if (!listeners.has(ev)) listeners.set(ev, []);
    listeners.get(ev).push(fn);
    return Promise.resolve(() => {});
  },
  async call(cmd, a) {
    switch (cmd) {
      case "boot":
        setInterval(step, 600);
        setInterval(bookTick, 250);
        later(300, () => {
          emit("feed", { feed: "crypto", state: "live", source: "Binance" });
          emit("feed", { feed: "stocks", state: "live", source: "Alpaca" });
        });
        return {
          version: "0.1.0 demo", watchlist, studies: ["box", "ma"], chart_style: "candles", sec_contact: "",
          quotes: watchlist.map((s) => ({ symbol: s, price: price(s), change_pct: (price(s) / open[s] - 1) * 100, source: "sample", live: false })),
          feeds: [], venues: VENUES.map(([name, short]) => ({ name, short })),
          coins: [["BTC", "Bitcoin"], ["ETH", "Ethereum"], ["SOL", "Solana"], ["XRP", "XRP"], ["DOGE", "Dogecoin"]],
          problems: [], has_keys: true,
        };
      case "set_wants":
        wants = a.wants;
        if (wants.book) later(100, () => emit("feed", { feed: "book", state: "live", source: "Binance" }));
        if (wants.compare) {
          later(300, () => VENUES.forEach(([name], i) => {
            const p = price(wants.compare) * (1 + (rnd() - 0.5) * 0.0012);
            emit("venue-ticker", i === 8 ? { symbol: wants.compare, venue: name, err: "timed out" } :
              { symbol: wants.compare, venue: name, ok: { last: p, bid: p - 0.5, ask: p + 0.5, change_pct: 1.2 + rnd(), volume: 1000 + rnd() * 20000 } });
          }));
        }
        return null;
      case "chat_send": {
        demoChat(a);
        return null;
      }
      case "chat_stop": case "chat_reset": return null;
      case "ai_settings": return { ...aiDemo, default_url: "https://nvidia-nim.astware.dev/v1", default_model: "moonshotai/kimi-k3.1-pro", default_effort: "low" };
      case "save_ai_settings": Object.assign(aiDemo, { url: a.url, model: a.model, effort: a.effort, bars: a.bars }); if (a.tavily) aiDemo.tavily = "••••••••" + a.tavily.slice(-4); return null;
      case "ai_models": return later2(500, ["moonshotai/kimi-k3.1-pro", "moonshotai/kimi-k2-thinking"]);
      case "ai_test": return later2(700, a.model);
      case "save_tavily_key": return null;
      case "chart":
        later(250, () => emit("chart", { ok: chart(a.symbol, a.range) }));
        return null;
      case "news": {
        const pubs = ["Reuters", "Bloomberg", "CNBC", "Barron's", "MarketWatch", "The Wall Street Journal"];
        const heads = [
          "Shares rise as quarterly sales beat estimates", "What analysts expect from next week's report",
          "Company expands its buyback by $10 billion", "Supplier signs a multi-year chip deal with the company",
          "Why the stock lagged the market today", "New product line ships in the spring, people familiar say",
          "Regulators open a review of the app store rules", "Fund managers add to positions in big tech",
          "Chief executive says demand in China is steadying", "Options traders brace for a big move after earnings",
          "The company hires a new finance chief from a rival", "Five charts that explain this year's rally",
        ];
        const peers = { AAPL: ["MSFT", "GOOGL"], MSFT: ["AAPL", "NVDA"], NVDA: ["AMD", "TSM"], BTC: ["ETH", "COIN"], ETH: ["BTC", "SOL"] };
        const off = [...a.symbol].reduce((x, c) => x + c.charCodeAt(0), 0) % 7;
        later(300, () => emit("update", { News: { symbol: a.symbol, result: { Ok: { source: "Finnhub", items: heads.map((title, i) => ({
          time: Math.floor(Date.now() / 1000) - (i + off * 0.3) * 4 * 3600 - off * 600, title: i % 3 === 0 ? `${a.symbol}: ${title}` : title,
          publisher: pubs[(i + off) % pubs.length], url: `https://example.com/${a.symbol}/${i}`,
          related: [a.symbol, ...(i % 2 ? (peers[a.symbol] || []).slice(0, 1 + (i % 3)) : [])] })) } } } }));
        return null;
      }
      case "fundamentals":
        later(300, () => emit("update", { Fundamentals: { symbol: a.symbol, result: { Ok: { name: a.symbol + " Inc.", industry: "Technology", market_cap: 3.42e12, pe: 34.2, dividend_yield: 0.44, beta: 1.21, week52: [164.1, 237.5], earnings: { date: "2027-01-29", hour: "amc" }, eps_ttm: +(price(a.symbol) / 31).toFixed(2), eps_growth_5y: 11.8 } } } }));
        return null;
      case "movers":
        later(300, () => emit("update", { Movers: { Ok: {
          gainers: [["SMCI", 41.2, 12.4], ["PLTR", 72.1, 8.1], ["MSTR", 391, 6.6], ["COIN", 298, 5.2], ["AMD", 141, 3.9]].map(([symbol, price, change_pct]) => ({ symbol, price, change_pct })),
          losers: [["INTC", 19.8, -6.2], ["WBA", 9.1, -4.8], ["NKE", 74.4, -3.3], ["BA", 152, -2.7], ["PFE", 25.9, -2.1]].map(([symbol, price, change_pct]) => ({ symbol, price, change_pct })),
        } } }));
        return null;
      case "company": {
        const q = Array.from({ length: 16 }, (_, i) => {
          const r = 8.5e10 * (1 + i * 0.018) * (1 + 0.12 * Math.sin(i * 1.6));
          const d = new Date(2023, i * 3 + 2, 30);
          const gm = 0.43 + i * 0.002 + 0.01 * Math.sin(i);
          return { end: d.toISOString().slice(0, 10), revenue: r, gross: r * gm, operating: r * (gm - 0.14), net: r * (gm - 0.2), eps: 1.3 + i * 0.05 + 0.2 * Math.sin(i * 1.6), rnd: r * 0.08, cash_ops: r * (0.28 + 0.05 * Math.cos(i)), capex: r * 0.03, buybacks: r * (0.17 + 0.04 * Math.sin(i)), dividends: r * 0.04, shares: 1.52e10 - i * 6e7, cash: 6e10 + i * 1.2e9, debt: 1.1e11 - i * 2.5e9, derived: false };
        });
        later(400, () => emit("update", { Financials: { symbol: a.symbol, result: { Ok: {
          name: a.symbol + " Inc.", currency: "USD", fy_end_month: 9, quarters: q, years: [], shares: [1.51e10, "2026-10-18"],
          events: [{ date: "2026-11-01", form: "8-K", what: "Quarterly results", url: "https://www.sec.gov" }, { date: "2026-10-31", form: "10-K", what: "Annual report", url: "https://www.sec.gov" }],
          next_report: { Scheduled: { date: "2027-01-29", hour: "amc", eps: 2.36, revenue: 1.24e11 } },
          surprises: q.slice(-8).map((p, i) => ({ period: p.end, estimate: p.eps * (0.97 + 0.02 * Math.cos(i)), actual: p.eps })),
          ratings: Array.from({ length: 6 }, (_, i) => ({ month: new Date(2026, 6 + i, 1).toISOString().slice(0, 10), strong_buy: 12 + (i % 3), buy: 20 + i, hold: 13 - (i % 2), sell: 2, strong_sell: i % 2 })),
          insiders: [["COOK TIMOTHY D", "2026-11-03", -120000, 228.5], ["WILLIAMS JEFFREY E", "2026-10-21", -45000, 231.2], ["LEVINSON ARTHUR D", "2026-09-30", 8000, 219.9], ["ADAMS KATHERINE L", "2026-08-14", -32000, 224.1]].map(([name, date, shares, price]) => ({ name, date, shares, price })),
          filings_url: "https://www.sec.gov", notes: [],
        } } } }));
        later(900, () => emit("update", { Breakdown: { symbol: a.symbol, result: { Ok: {
          form: "10-K", filed: "2026-10-31", url: "https://www.sec.gov", end: "2026-09-27", months: 12,
          groups: [{ title: "By product", total: 3.9e11, slices: [["Phones", 2.0e11, 1.95e11], ["Services", 1.0e11, 0.86e11], ["Computers", 0.32e11, 0.3e11], ["Wearables", 0.37e11, 0.4e11], ["Tablets", 0.27e11, 0.28e11]].map(([name, value, prior]) => ({ name, value, prior })) }],
          outlook: [{ text: "We expect revenue to grow low to mid single digits next quarter, with gross margin between 46 and 47 percent.", source: "8-K earnings release, 2026-10-30", url: "https://www.sec.gov" }],
          highlights: [{ text: "The board approved a further $110 billion for share repurchases.", source: "8-K, 2026-05-02", url: "https://www.sec.gov" }],
          notes: [],
        } } } }));
        return null;
      }
      case "watch_add": if (!watchlist.includes(a.symbol.toUpperCase())) watchlist = [...watchlist, a.symbol.toUpperCase()]; return watchlist;
      case "watch_remove": watchlist = watchlist.filter((s) => s !== a.symbol); return watchlist;
      case "watch_add_many": watchlist = [...watchlist, ...a.symbols.map((s) => s.toUpperCase()).filter((s) => !watchlist.includes(s))]; return watchlist;
      case "watch_remove_many": watchlist = watchlist.filter((s) => !a.symbols.includes(s)); return watchlist;
      case "watch_move": { const l = watchlist.filter((s) => s !== a.symbol); l.splice(a.to, 0, a.symbol); watchlist = l; return watchlist; }
      case "keys":
        return [
          { key: "AlpacaId", label: "Alpaca Key ID", hint: "app.alpaca.markets, Paper Trading, API Keys panel", masked: "PK3F…Q2XA", origin: "keyring", error: null },
          { key: "AlpacaSecret", label: "Alpaca Secret Key", hint: "app.alpaca.markets, Paper Trading, API Keys panel", masked: "••••…9aZk", origin: "keyring", error: null },
          { key: "Finnhub", label: "Finnhub API key", hint: "finnhub.io/dashboard, shown after you sign in", masked: null, origin: null, error: null },
        ];
      case "portfolio": return portfolio;
      case "hold_add": portfolio.holdings.push({ symbol: a.symbol.toUpperCase(), shares: a.shares, avg_cost: a.price ?? price(a.symbol.toUpperCase()) }); return portfolio;
      case "hold_remove": portfolio.holdings = portfolio.holdings.filter((h) => h.symbol !== a.symbol); return portfolio;
      case "search": {
        const q = a.query.trim().toUpperCase();
        const hits = watchlist.filter((s) => s.includes(q) || (q.length > 1 && (NAMES[s] || "").toUpperCase().includes(q))).map((s) => ({ symbol: s, name: NAMES[s] || "", kind: "watchlist" }));
        for (const [s, n] of Object.entries(NAMES)) {
          if (q && !hits.some((h) => h.symbol === s) && (s.startsWith(q) || n.toUpperCase().split(/\W+/).some((w) => w.startsWith(q)))) hits.push({ symbol: s, name: n, kind: "stock" });
        }
        if (q && !hits.some((h) => h.symbol === q)) hits.push({ symbol: q, name: "", kind: isCrypto(q) ? "crypto" : "ticker" });
        return hits;
      }
      case "open_window": window.open(`index.html?panel=${a.panel}${a.symbol ? "&symbol=" + a.symbol : ""}`, "_blank", "width=720,height=520"); return null;
      case "open_link": window.open(a.url, "_blank"); return null;
      case "bond_yield": return { percent: 5.31, date: "2026-11-01" };
      case "oil": return import("./demo-oil.js").then((m) => m.OIL);
      case "economy": return import("./demo-macro.js").then((m) => m.MACRO);
      case "congress": return import("./demo-congress.js").then((m) => m.CONGRESS);
      // Served from the repository root, the demo reads the real map file.
      case "world_map": return fetch("../../crates/core/src/oil/world.txt").then((r) => (r.ok ? r.text() : ""));
      case "supply": return import("./demo-supply.js").then(({ SUPPLY }) => {
        const q = a.symbol.trim().toUpperCase();
        const hit = SUPPLY[q] || Object.values(SUPPLY).find((c) => c.root.quote === q || c.root.name.toUpperCase() === q);
        if (!hit) throw new Error(`The browser preview has demo maps for ${Object.keys(SUPPLY).join(", ")} only.`);
        return JSON.parse(JSON.stringify(hit));
      });
      // Logos for a look at the UI: put PNGs in demo-logos/ (AAPL.png …).
      case "logo": return fetch(`demo-logos/${a.symbol}.png`).then((r) => (r.ok ? r.blob() : null)).then((b) => b && new Promise((res) => { const f = new FileReader(); f.onload = () => res(f.result); f.readAsDataURL(b); })).catch(() => null);
      default: return null;
    }
  },
};
