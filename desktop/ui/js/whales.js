// The Whales view: the biggest and most successful crypto holders and
// traders, and what they are doing now.
//
//   Top whales       largest Hyperliquid accounts, with their profit
//   Most profitable  ranked by profit over 24h, 7d, 30d or all time
//   Whale bets       what the 30 biggest accounts hold: long against short
//   Long/short history  how their longs and shorts changed over 7 days,
//                    and every big trade they made
//   Big transfers    BTC moves of 500+ and ETH of 5,000+ in the last 24h
//   BTC rich list    the 100 largest bitcoin addresses
//   Treasuries       companies and governments holding BTC and ETH
//
// ↑ ↓ pick a row; ← → change page; Enter opens the wallet, the chart or
// the transaction. Data renews by itself every day (whales-data.js).

import { call } from "./api.js";
import * as fmt from "./format.js";
import { openView, sub, toast } from "./store.js";
import { el, empty, frame } from "./ui.js";
import { CG_KEY, KNOWN, MIN_BTC, MIN_ETH, SITES, betWhales, data, ensureFresh, loadPositions, nextFull, refresh } from "./whales-data.js";
import * as W from "./whales-data.js";

const esc = fmt.esc;
const PAGES = ["whales", "winners", "bets", "history", "moves", "rich", "treasuries"];
const NAME = { whales: "Top whales", winners: "Most profitable", bets: "Whale bets", history: "Long/short history", moves: "Big transfers", rich: "BTC rich list", treasuries: "Treasuries" };
const WINDOWS = ["day", "week", "month", "all"];
const WNAME = { day: "24h", week: "7d", month: "30d", all: "All time" };
const ROI = { day: "roiDay", week: "roiWeek", month: "roiMonth", all: "roiAll" };
const GOOD = "#3acf85";
const BAD = "#ff6b6b";
const WARN = "#f0b24b";
const CHAIN = { BTC: "#f0a04b", ETH: "#5a6dff" };
const SUPPLY = { BTC: 21e6 };

// ------------------------------------------------------------------ words

const money = (v) => {
  if (!Number.isFinite(v)) return "–";
  const a = Math.abs(v);
  const [n, u] = a >= 1e9 ? [a / 1e9, "b"] : a >= 1e6 ? [a / 1e6, "m"] : a >= 1e3 ? [a / 1e3, "k"] : [a, ""];
  const s = n >= 100 || !u ? n.toFixed(0) : n.toFixed(1);
  return `$${s}${u}`;
};
const signed = (v) => (Number.isFinite(v) ? `${v < 0 ? "−" : "+"}${money(v)}` : "–");
const tone = (v) => (v < 0 ? BAD : v > 0 ? GOOD : "var(--dim)");
const pctOf = (v) => !Number.isFinite(v) ? "–" : `${v < 0 ? "−" : "+"}${Math.abs(v * 100) >= 100 ? Math.abs(v * 100).toFixed(0) : Math.abs(v * 100).toFixed(1)}%`;
const coins = (v, c) => !Number.isFinite(v) ? "–" : `${v >= 1e6 ? (v / 1e6).toFixed(2) + "m" : v >= 1e4 ? (v / 1e3).toFixed(1) + "k" : Math.round(v).toLocaleString("en-US")} ${c}`;
const short = (a) => (a && a.length > 14 ? `${a.slice(0, 6)}…${a.slice(-4)}` : a || "–");
const who = (w) => KNOWN[w.addr] || w.name || short(w.addr);
const ago = (ms) => {
  const m = Math.max(0, Math.round((Date.now() - ms) / 60e3));
  return m < 60 ? `${m}m` : m < 1440 ? `${Math.floor(m / 60)}h` : `${Math.floor(m / 1440)}d`;
};
const hhmm = (ms) => new Date(ms).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
const when = (ms) => {
  if (!ms) return "never";
  const d = new Date(ms);
  return d.toDateString() === new Date().toDateString() ? `today ${hhmm(ms)}` : `${d.toLocaleDateString("en-GB", { day: "numeric", month: "short" })} ${hhmm(ms)}`;
};
const link = (url, label) => `<a href="#" class="cg-link wh-go" data-url="${esc(url)}">${label} ↗</a>`;

// ------------------------------------------------------------- rankings

function bets() {
  const m = new Map();
  for (const w of betWhales()) {
    for (const p of data.positions[w.addr]?.ps || []) {
      const x = m.get(p.coin) || { coin: p.coin, long: 0, short: 0, nl: 0, ns: 0, upnl: 0, who: [] };
      if (p.size > 0) { x.long += p.value; x.nl++; } else { x.short += p.value; x.ns++; }
      x.upnl += p.upnl;
      x.who.push({ w, p });
      m.set(p.coin, x);
    }
  }
  return [...m.values()].sort((a, b) => b.long + b.short - (a.long + a.short));
}

const byValue = () => [...data.board].sort((a, b) => b.value - a.value).slice(0, 150);
const byProfit = (win) => [...data.board].sort((a, b) => b[win] - a[win]).slice(0, 150);
const trKey = (t) => `${t.coin}:${t.name}`;
const evKey = (e) => `${e.addr}:${e.time}:${e.coin}:${e.dir}`;
const whaleOf = (addr) => data.board.find((w) => w.addr === addr) || { addr, name: null };
// Buying (open long, close short, flip to long) is green; selling is red.
const DIR_TONE = (d) => (/^Open Long|^Close Short|Short > Long|^Buy/.test(d) ? GOOD : /^Open Short|^Close Long|Long > Short|^Sell/.test(d) ? BAD : "var(--dim)");
const DIR_WORD = (d) => ({ "Open Long": "OPEN LONG", "Close Long": "CLOSE LONG", "Open Short": "OPEN SHORT", "Close Short": "CLOSE SHORT", "Long > Short": "FLIP SHORT", "Short > Long": "FLIP LONG" })[d] || String(d || "").toUpperCase();

/** Long, short and net in dollars, hour by hour, for one coin or all. */
function series(coin) {
  const h = data.history;
  if (!h) return null;
  const list = coin === "ALL" ? Object.keys(h.coins) : [coin];
  const n = h.hours + 1;
  const L = new Array(n).fill(0);
  const S = new Array(n).fill(0);
  for (const c of list) {
    const px = data.prices[c] || 0;
    const g = h.coins[c];
    if (!g) continue;
    for (let i = 0; i < n; i++) { L[i] += g.long[i] * px; S[i] += g.short[i] * px; }
  }
  return { L, S, t0: h.t0, n };
}

function chart(sr) {
  const W = 1000, H = 110;
  const all = [...sr.L, ...sr.S];
  const top = Math.max(1, ...all);
  const bot = Math.min(...all);
  const pad = (top - bot) * 0.12 || top * 0.1;
  const max = top + pad;
  const min = Math.max(0, bot - pad);
  const x = (i) => ((i / (sr.n - 1)) * W).toFixed(1);
  const y = (v) => (H - ((v - min) / (max - min)) * H).toFixed(1);
  const line = (a) => a.map((v, i) => `${x(i)},${y(v)}`).join(" ");
  const area = (a) => `0,${H} ${line(a)} ${W},${H}`;
  const days = [];
  for (let i = 0; i < sr.n; i += 24) days.push(`<span style="left:${(i / (sr.n - 1)) * 100}%">${new Date(sr.t0 + i * 3600e3).toLocaleDateString("en-GB", { weekday: "short", day: "numeric" })}</span>`);
  return `<div class="wh-chart">
    <svg viewBox="0 0 ${W} ${H}" preserveAspectRatio="none" aria-label="Whale longs and shorts over 7 days">
      ${[0.25, 0.5, 0.75].map((f) => `<line x1="0" x2="${W}" y1="${H * f}" y2="${H * f}" class="wh-grid"/>`).join("")}
      <polygon points="${area(sr.L)}" fill="${GOOD}" opacity=".10"/><polygon points="${area(sr.S)}" fill="${BAD}" opacity=".10"/>
      <polyline points="${line(sr.L)}" fill="none" stroke="${GOOD}" stroke-width="1.6" vector-effect="non-scaling-stroke"/>
      <polyline points="${line(sr.S)}" fill="none" stroke="${BAD}" stroke-width="1.6" vector-effect="non-scaling-stroke"/>
    </svg>
    <span class="wh-ymax num">${money(max)}</span><span class="wh-ymin num">${money(min)}</span><div class="wh-days">${days.join("")}</div></div>`;
}

// ------------------------------------------------------------------ panel

export function whales(opts) {
  const f = frame("whales", "Whales", opts);
  f.body.classList.add("cg-body", "wh-body");
  const strip = el(`<div class="tabs">${PAGES.map((p) => `<button class="tab" data-p="${p}">${NAME[p]}</button>`).join("")}</div>`);
  strip.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setPage(b.dataset.p)));
  f.controls.append(strip);
  f.body.innerHTML = `<div class="cg-head"></div><div class="cg-list"></div><aside class="cg-side"></aside><div class="cg-foot wh-foot"></div>`;
  const head = f.body.querySelector(".cg-head");
  const list = f.body.querySelector(".cg-list");
  const side = f.body.querySelector(".cg-side");
  const foot = f.body.querySelector(".cg-foot");

  const saved = localStorage.getItem("sontara.whales.page");
  let page = PAGES.includes(saved) ? saved : "whales";
  let hcoin = localStorage.getItem("sontara.whales.hcoin") || "ALL";
  let win = WINDOWS.includes(localStorage.getItem("sontara.whales.window")) ? localStorage.getItem("sontara.whales.window") : "month";
  const chosen = {};
  const loading = new Set();

  function setPage(p) {
    page = PAGES.includes(p) ? p : "whales";
    localStorage.setItem("sontara.whales.page", page);
    paint();
  }
  const keys = () => {
    if (page === "whales") return byValue().map((w) => w.addr);
    if (page === "winners") return byProfit(win).map((w) => w.addr);
    if (page === "bets") return bets().map((x) => x.coin);
    if (page === "history") return data.events.filter((e) => hcoin === "ALL" || e.coin === hcoin).map(evKey);
    if (page === "moves") return data.transfers.map((t) => t.hash);
    if (page === "rich") return data.rich.map((r) => r.addr);
    return data.treasuries.map(trKey);
  };
  const move = (step) => {
    const l = keys();
    if (!l.length) return;
    const i = Math.max(0, l.indexOf(chosen[page]));
    chosen[page] = l[Math.max(0, Math.min(l.length - 1, i + step))];
    paint();
    list.querySelector(".cg-row.on")?.scrollIntoView({ block: "nearest" });
  };
  const openUrl = (url) => call("open_link", { url }).catch(toast);
  const enter = () => {
    const k = chosen[page];
    if (!k) return;
    if (page === "whales" || page === "winners") return openUrl(SITES.hypurrscan(k));
    if (page === "history") return openUrl(SITES.hypurrscan(k.split(":")[0]));
    if (page === "bets") return openView("chart", k);
    if (page === "moves") {
      const t = data.transfers.find((x) => x.hash === k);
      return t && openUrl(t.chain === "BTC" ? SITES.btcTx(t.hash) : SITES.ethTx(t.hash));
    }
    if (page === "rich") return openUrl(SITES.btcAddr(k));
  };
  sub("whales-move", (step) => f.root.offsetParent && move(step));
  sub("whales-enter", () => f.root.offsetParent && enter());
  sub("whales-page", (to) => {
    if (!f.root.offsetParent) return;
    if (typeof to === "string") return setPage(to);
    setPage(PAGES[(PAGES.indexOf(page) + (to || 1) + PAGES.length) % PAGES.length]);
  });
  sub("whales", () => requestAnimationFrame(paint));

  const pick = (k) => { chosen[page] = k; paint(); };
  const bind = () => list.querySelectorAll(".cg-row").forEach((row) => {
    row.onclick = () => pick(row.dataset.k);
    row.ondblclick = enter;
  });
  const bindLinks = (root) => root.querySelectorAll(".wh-go").forEach((a) => (a.onclick = (e) => { e.preventDefault(); openUrl(a.dataset.url); }));

  function paint() {
    strip.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.p === page));
    f.body.dataset.page = page;
    paintFoot();
    const have = { whales: data.board.length, winners: data.board.length, bets: Object.keys(data.positions).length, history: data.events.length || data.history, moves: data.transfers.length || data.liveAt, rich: data.rich.length, treasuries: data.treasuries.length }[page];
    const err = { whales: data.errs.board, winners: data.errs.board, bets: data.errs.positions || data.errs.board, history: data.errs.history || data.errs.board, moves: data.errs.transfers, rich: data.errs.rich, treasuries: data.errs.treasuries }[page];
    const show = (on) => (list.style.display = side.style.display = on ? "" : "none");
    if (!have) {
      show(false);
      head.innerHTML = W.busy || !data.fullAt
        ? empty(`Asking ${page === "moves" || page === "rich" ? "Blockchair" : page === "treasuries" ? "CoinGecko" : "Hyperliquid"} for the whales…`)
        : empty(`Couldn't load this page.<br><span class="dim">${esc(err || "No data yet")}</span><br><span class="dim">Sontara tries again within 30 minutes, or press Refresh below.</span>`);
      if (page === "treasuries" && !W.busy && data.fullAt) {
        head.insertAdjacentHTML("beforeend", keyForm());
        bindKey(head);
      }
      return;
    }
    show(true);
    const ks = keys();
    if (!chosen[page] || !ks.includes(chosen[page])) chosen[page] = ks[0] || "";
    if (page === "whales") paintWhales();
    else if (page === "winners") paintWinners();
    else if (page === "bets") paintBets();
    else if (page === "history") paintHistory();
    else if (page === "moves") paintMoves();
    else if (page === "rich") paintRich();
    else paintTreasuries();
    bind();
    paintSide();
  }

  function paintFoot() {
    const errs = Object.entries(data.errs);
    const status = W.busy ? `<span class="wh-spin"></span>renewing…` : data.sample
      ? `<span style="color:${WARN}">Sample data: the browser preview could not reach the sources</span>`
      : `updated ${esc(when(data.fullAt))} · live parts ${esc(when(data.liveAt))} · next daily renewal ${esc(when(nextFull()))}`;
    foot.innerHTML = `<span class="wh-src">Data: Hyperliquid · Blockchair · CoinGecko</span><span class="dim">${status}</span>
      ${errs.length && !W.busy ? `<span class="oil-warn" title="${esc(errs.map(([k, v]) => `${k}: ${v}`).join("\n"))}">${errs.length} source${errs.length > 1 ? "s" : ""} failed, showing last good data</span>` : ""}
      <span class="spacer"></span><button class="cg-clear wh-refresh" ${W.busy ? "disabled" : ""} title="Renew everything now">Refresh now</button>`;
    foot.querySelector(".wh-refresh").onclick = () => refresh("full");
    f.sub.textContent = data.fullAt && !data.sample ? `· ${when(data.fullAt)}` : "";
  }

  // ----------------------------------------------------------------- pages

  function paintWhales() {
    const all = byValue();
    const total = all.reduce((a, w) => a + w.value, 0);
    const m = all.reduce((a, w) => a + w.month, 0);
    const up = all.filter((w) => w.month > 0).length;
    head.innerHTML = `<span class="cg-n">${all.length} biggest Hyperliquid accounts</span>
      <span class="num">${money(total)} in accounts</span>
      <span class="num" style="color:${tone(m)}">30d ${signed(m)}</span>
      <span class="num dim">${up} of ${all.length} up this month</span>
      <span class="dim">by account value</span>`;
    const max = Math.max(1, all[0]?.value || 1);
    list.innerHTML = `<div class="wh-hdr wh-top"><span>#</span><span>Whale</span><span>Account</span><span></span><span>30d</span><span>All time</span><span>ROI</span></div>` + all.map((w, i) => `
      <div class="cg-row wh-top${w.addr === chosen[page] ? " on" : ""}" data-k="${esc(w.addr)}">
        <span class="num dim">${i + 1}</span>
        <span class="cg-who">${esc(who(w))}${w.name || KNOWN[w.addr] ? ` <span class="dim">${esc(short(w.addr))}</span>` : ""}</span>
        <span class="num">${money(w.value)}</span>
        <span class="cg-bar"><i style="width:${(w.value / max) * 100}%"></i></span>
        <span class="num" style="color:${tone(w.month)}">${signed(w.month)}</span>
        <span class="num" style="color:${tone(w.all)}">${signed(w.all)}</span>
        <span class="num" style="color:${tone(w.roiAll)}">${pctOf(w.roiAll)}</span></div>`).join("");
  }

  function paintWinners() {
    const all = byProfit(win);
    const sum = all.slice(0, 25).reduce((a, w) => a + w[win], 0);
    head.innerHTML = `<span class="cg-n">Most profitable traders</span>
      <span class="wh-seg">${WINDOWS.map((w) => `<button class="${w === win ? "on" : ""}" data-w="${w}">${WNAME[w]}</button>`).join("")}</span>
      <span class="num" style="color:${tone(sum)}">top 25 made ${signed(sum)}</span>
      <span class="dim">Hyperliquid leaderboard, ${WNAME[win] === "All time" ? "all time" : "last " + WNAME[win]}</span>`;
    head.querySelectorAll(".wh-seg button").forEach((b) => (b.onclick = () => {
      win = b.dataset.w;
      localStorage.setItem("sontara.whales.window", win);
      chosen.winners = null;
      paint();
    }));
    const max = Math.max(1, all[0]?.[win] || 1);
    list.innerHTML = `<div class="wh-hdr wh-win"><span>#</span><span>Trader</span><span>Profit ${WNAME[win]}</span><span></span><span>ROI</span><span>Account</span><span>30d volume</span></div>` + all.map((w, i) => `
      <div class="cg-row wh-win${w.addr === chosen[page] ? " on" : ""}" data-k="${esc(w.addr)}">
        <span class="num dim">${i + 1}</span>
        <span class="cg-who">${esc(who(w))}${w.name || KNOWN[w.addr] ? ` <span class="dim">${esc(short(w.addr))}</span>` : ""}</span>
        <span class="num" style="color:${tone(w[win])}">${signed(w[win])}</span>
        <span class="cg-bar"><i style="width:${Math.max(0, w[win] / max) * 100}%;background:${GOOD}"></i></span>
        <span class="num" style="color:${tone(w[ROI[win]])}">${pctOf(w[ROI[win]])}</span>
        <span class="num">${money(w.value)}</span>
        <span class="num dim">${money(w.vlmMonth)}</span></div>`).join("");
  }

  function paintBets() {
    const all = bets();
    const L = all.reduce((a, x) => a + x.long, 0);
    const S = all.reduce((a, x) => a + x.short, 0);
    const n = Object.keys(data.positions).filter((a) => betWhales().some((w) => w.addr === a)).length;
    head.innerHTML = `<span class="cg-n">What the ${n} biggest whales hold</span>
      <span class="num" style="color:${GOOD}">long ${money(L)}</span>
      <span class="num" style="color:${BAD}">short ${money(S)}</span>
      <span class="num" style="color:${tone(L - S)}">net ${signed(L - S)}</span>
      <span class="dim">open perp positions on Hyperliquid · read ${esc(when(data.liveAt))}</span>`;
    list.innerHTML = `<div class="wh-hdr wh-bet"><span>Coin</span><span>Long vs short</span><span>Long</span><span>Short</span><span>Net</span><span>Whales</span><span>Their P&amp;L</span></div>` + (all.map((x) => {
      const g = x.long + x.short || 1;
      return `<div class="cg-row wh-bet${x.coin === chosen[page] ? " on" : ""}" data-k="${esc(x.coin)}">
        <b class="cg-sym">${esc(x.coin)}</b>
        <span class="cg-split"><i style="width:${(x.long / g) * 100}%;background:${GOOD}"></i><i style="width:${(x.short / g) * 100}%;background:${BAD}"></i></span>
        <span class="num" style="color:${GOOD}">${money(x.long)}</span>
        <span class="num" style="color:${BAD}">${money(x.short)}</span>
        <span class="num" style="color:${tone(x.long - x.short)}">${signed(x.long - x.short)}</span>
        <span class="num dim">${x.nl} long · ${x.ns} short</span>
        <span class="num" style="color:${tone(x.upnl)}">${signed(x.upnl)}</span></div>`;
    }).join("") || empty("No open positions among the biggest whales."));
  }

  function paintHistory() {
    const h = data.history;
    const coinsList = h ? Object.keys(h.coins) : [];
    if (hcoin !== "ALL" && !coinsList.includes(hcoin)) hcoin = "ALL";
    const sr = series(hcoin);
    const last = sr ? sr.n - 1 : 0;
    const net = (i) => sr.L[i] - sr.S[i];
    const chg = sr ? net(last) - net(0) : 0;
    head.innerHTML = `<span class="cg-n">What the ${betWhales().length} biggest whales did, last ${W.HIST_DAYS} days</span>
      <span class="wh-seg">${["ALL", ...coinsList].map((c) => `<button class="${c === hcoin ? "on" : ""}" data-c="${esc(c)}">${c === "ALL" ? "All coins" : esc(c)}</button>`).join("")}</span>
      ${sr ? `<span class="num"><span style="color:${GOOD}">long ${money(sr.L[last])}</span> · <span style="color:${BAD}">short ${money(sr.S[last])}</span> now</span>
      <span class="num dim">${W.HIST_DAYS}d ago: ${money(sr.L[0])} · ${money(sr.S[0])}</span>
      <span class="num" style="color:${tone(chg)}">net ${chg >= 0 ? "more long" : "more short"} by ${money(Math.abs(chg))}</span>
      ${chart(sr)}` : ""}
      <span class="dim wh-note">Rebuilt from their Hyperliquid trades, in today's prices · renews every 3 hours · last ${esc(when(data.histAt))}</span>`;
    head.querySelectorAll(".wh-seg button").forEach((b) => (b.onclick = () => {
      hcoin = b.dataset.c;
      localStorage.setItem("sontara.whales.hcoin", hcoin);
      chosen.history = null;
      paint();
    }));
    const evs = data.events.filter((e) => hcoin === "ALL" || e.coin === hcoin);
    list.innerHTML = `<div class="wh-hdr wh-hist"><span>Ago</span><span>Whale</span><span>Trade</span><span>Coin</span><span>Size</span><span>Price</span><span>Closed P&amp;L</span></div>` + (evs.map((e) => `
      <div class="cg-row wh-hist${evKey(e) === chosen[page] ? " on" : ""}" data-k="${esc(evKey(e))}">
        <span class="num dim">${ago(e.time)}</span>
        <span class="cg-who">${esc(who(whaleOf(e.addr)))}</span>
        <b style="color:${DIR_TONE(e.dir)}">${esc(DIR_WORD(e.dir))}${e.liq ? ` <span style="color:${WARN}">LIQ</span>` : ""}</b>
        <b class="cg-sym">${esc(e.coin)}</b>
        <span class="num">${money(e.ntl)}</span>
        <span class="num dim">${fmt.price(e.px)}</span>
        <span class="num" style="color:${e.pnl ? tone(e.pnl) : "var(--dim)"}">${e.pnl ? signed(e.pnl) : "–"}</span></div>`).join("") || empty("No big whale trades in this window."));
  }

  function paintMoves() {
    const all = data.transfers;
    const usd = all.reduce((a, t) => a + t.usd, 0);
    const nb = all.filter((t) => t.chain === "BTC");
    const ne = all.filter((t) => t.chain === "ETH");
    head.innerHTML = `<span class="cg-n">${all.length} whale transfers in 24h</span>
      <span class="num">${money(usd)} moved</span>
      <span class="num" style="color:${CHAIN.BTC}">${nb.length} BTC · ${coins(nb.reduce((a, t) => a + t.amount, 0), "BTC")}</span>
      <span class="num" style="color:${CHAIN.ETH}">${ne.length} ETH · ${coins(ne.reduce((a, t) => a + t.amount, 0), "ETH")}</span>
      <span class="dim">at least ${MIN_BTC} BTC or ${MIN_ETH.toLocaleString("en-US")} ETH</span>`;
    list.innerHTML = `<div class="wh-hdr wh-move"><span>Ago</span><span>Chain</span><span>Amount</span><span>Value</span><span>From → to</span><span>Tx</span></div>` + (all.map((t) => `
      <div class="cg-row wh-move${t.hash === chosen[page] ? " on" : ""}" data-k="${esc(t.hash)}">
        <span class="num dim">${ago(t.time)}</span>
        <b style="color:${CHAIN[t.chain]}">${t.chain}</b>
        <span class="num">${coins(t.amount, t.chain)}</span>
        <span class="num">${money(t.usd)}</span>
        <span class="cg-asset dim">${t.chain === "ETH" ? `${esc(KNOWN[t.from] || short(t.from))} → ${esc(KNOWN[t.to] || short(t.to))}` : `${Number(t.ins) || 0} inputs → ${Number(t.outs) || 0} outputs`}</span>
        <span class="num dim">${esc(t.hash.slice(0, 8))}</span></div>`).join("") || empty("No transfers that big in the last 24 hours."));
  }

  function paintRich() {
    const all = data.rich;
    const tot = all.reduce((a, r) => a + r.btc, 0);
    const px = data.prices.BTC || 0;
    head.innerHTML = `<span class="cg-n">The 100 largest bitcoin addresses</span>
      <span class="num">${coins(tot, "BTC")}${px ? ` · ${money(tot * px)}` : ""}</span>
      <span class="num dim">${((tot / SUPPLY.BTC) * 100).toFixed(1)}% of all bitcoin</span>
      <span class="dim">many are exchange wallets holding for customers</span>`;
    const max = Math.max(1, all[0]?.btc || 1);
    list.innerHTML = `<div class="wh-hdr wh-rich"><span>#</span><span>Address</span><span>Balance</span><span></span><span>Value</span><span>Supply</span></div>` + all.map((r, i) => `
      <div class="cg-row wh-rich${r.addr === chosen[page] ? " on" : ""}" data-k="${esc(r.addr)}">
        <span class="num dim">${i + 1}</span>
        <span class="cg-who">${KNOWN[r.addr] ? `${esc(KNOWN[r.addr])} <span class="dim">${esc(short(r.addr))}</span>` : `<span class="mono">${esc(short(r.addr))}</span>`}</span>
        <span class="num">${coins(r.btc, "BTC")}</span>
        <span class="cg-bar"><i style="width:${(r.btc / max) * 100}%;background:${CHAIN.BTC}"></i></span>
        <span class="num">${px ? money(r.btc * px) : "–"}</span>
        <span class="num dim">${((r.btc / SUPPLY.BTC) * 100).toFixed(2)}%</span></div>`).join("");
  }

  function paintTreasuries() {
    const all = data.treasuries;
    const sum = (c) => all.filter((t) => t.coin === c).reduce((a, t) => a + t.amount, 0);
    const gov = all.filter((t) => t.kind === "government").length;
    head.innerHTML = `<span class="cg-n">${all.length - gov} companies · ${gov} governments</span>
      <span class="num" style="color:${CHAIN.BTC}">${coins(sum("BTC"), "BTC")}</span>
      <span class="num" style="color:${CHAIN.ETH}">${coins(sum("ETH"), "ETH")}</span>
      <span class="num">${money(all.reduce((a, t) => a + t.usd, 0))} held</span>
      <span class="dim">public treasuries, CoinGecko</span>`;
    list.innerHTML = `<div class="wh-hdr wh-tr"><span>#</span><span>Holder</span><span>Kind</span><span>Holds</span><span>Value</span><span>Supply</span><span>vs cost</span></div>` + all.map((t, i) => {
      const gain = t.cost ? t.usd - t.cost : null;
      return `<div class="cg-row wh-tr${trKey(t) === chosen[page] ? " on" : ""}" data-k="${esc(trKey(t))}">
        <span class="num dim">${i + 1}</span>
        <span class="cg-who">${esc(t.name)}${t.symbol ? ` <span class="dim">${esc(t.symbol)}</span>` : ""}</span>
        <span class="dim">${t.kind === "government" ? "Gov" : "Co"} · ${esc(t.country || "–")}</span>
        <span class="num" style="color:${CHAIN[t.coin]}">${coins(t.amount, t.coin)}</span>
        <span class="num">${money(t.usd)}</span>
        <span class="num dim">${t.share ? t.share.toFixed(2) + "%" : "–"}</span>
        <span class="num" style="color:${gain == null ? "var(--dim)" : tone(gain)}">${gain == null ? "–" : signed(gain)}</span></div>`;
    }).join("");
  }

  // ------------------------------------------------------------------ side

  function whaleSide(addr) {
    const w = data.board.find((x) => x.addr === addr);
    if (!w) return "";
    const pos = data.positions[addr];
    if ((!pos || Date.now() - pos.at > 10 * 60e3) && !loading.has(addr) && !data.sample) {
      loading.add(addr);
      loadPositions(addr).catch(() => {}).finally(() => { loading.delete(addr); paint(); });
    }
    const row = (k) => `<div class="wh-kv"><span class="dim">${WNAME[k]}</span><span class="num" style="color:${tone(w[k])}">${signed(w[k])}</span><span class="num dim">${pctOf(w[ROI[k]])}</span></div>`;
    const ps = pos?.ps || [];
    return `<h3>${esc(who(w))}</h3>
      <div class="dim mono wh-addr" title="${esc(addr)}">${esc(addr)}</div>
      <div class="wh-big num">${money(w.value)} <span class="dim">account value</span></div>
      <h4>Profit</h4>${WINDOWS.map(row).join("")}
      <h4>Open positions${pos ? ` <span class="dim">· ${ago(pos.at)} ago</span>` : ""}</h4>
      ${ps.length ? ps.map((p) => `<div class="wh-pos">
          <b class="cg-sym">${esc(p.coin)}</b><b style="color:${p.size > 0 ? GOOD : BAD}">${p.size > 0 ? "LONG" : "SHORT"}</b>
          <span class="num">${money(p.value)}</span><span class="num dim">${p.lev ? p.lev + "x" : ""}</span>
          <span class="num" style="color:${tone(p.upnl)}">${signed(p.upnl)}</span></div>
          <div class="wh-pos-sub dim num">entry ${fmt.price(p.entry)}${p.liq ? ` · liq ${fmt.price(p.liq)}` : ""}</div>`).join("")
        : `<div class="dim">${loading.has(addr) || !pos ? "Reading positions…" : "No open positions."}</div>`}
      ${movesOf(addr, 8)}
      <p>${link(SITES.hypurrscan(addr), "Hypurrscan")} &nbsp; ${link(SITES.arkham(addr), "Arkham")}</p>
      <p class="dim">Enter opens the wallet on Hypurrscan</p>`;
  }

  function movesOf(addr, n, skip) {
    const ev = data.events.filter((e) => e.addr === addr && evKey(e) !== skip).slice(0, n);
    if (!ev.length) return "";
    return `<h4>Recent trades</h4>${ev.map((e) => `<div class="cg-mini wh-evmini">
      <span class="num dim">${ago(e.time)}</span><b style="color:${DIR_TONE(e.dir)}">${esc(DIR_WORD(e.dir))}</b><span>${esc(e.coin)}</span><span class="num">${money(e.ntl)}</span></div>`).join("")}`;
  }

  function paintSide() {
    const k = chosen[page];
    let h = "";
    if (page === "whales" || page === "winners") h = whaleSide(k);
    else if (page === "history") {
      const e = data.events.find((y) => evKey(y) === k);
      if (e) {
        const w = whaleOf(e.addr);
        h = `<h3>${esc(who(w))}</h3>
        <div class="dim mono wh-addr">${esc(e.addr)}</div>
        <p class="cg-what"><b style="color:${DIR_TONE(e.dir)}">${esc(DIR_WORD(e.dir))}</b> <b class="cg-sym">${esc(e.coin)}</b>${e.liq ? ` <b style="color:${WARN}">liquidated</b>` : ""}</p>
        <div class="wh-big num">${money(e.ntl)}</div>
        <div class="num">${e.sz.toLocaleString("en-US", { maximumFractionDigits: e.sz < 10 ? 3 : 0 })} ${esc(e.coin)} at ${fmt.price(e.px)}</div>
        ${e.pnl ? `<div style="color:${tone(e.pnl)}">${signed(e.pnl)} realised on this close</div>` : ""}
        <div class="dim">${new Date(e.time).toLocaleString("en-GB")} · ${ago(e.time)} ago</div>
        ${w.value ? `<div class="dim">account ${money(w.value)}</div>` : ""}
        ${movesOf(e.addr, 8, k)}
        <p>${link(SITES.hypurrscan(e.addr), "Hypurrscan")} &nbsp; ${link(SITES.arkham(e.addr), "Arkham")}</p>
        <p class="dim">Enter opens the wallet on Hypurrscan</p>`;
      }
    } else if (page === "bets") {
      const x = bets().find((y) => y.coin === k);
      if (x) h = `<h3>${esc(x.coin)} <span class="dim">whale positioning</span></h3>
        <div><b style="color:${GOOD}">${money(x.long)} long</b> · <b style="color:${BAD}">${money(x.short)} short</b></div>
        <div>net <b style="color:${tone(x.long - x.short)}">${signed(x.long - x.short)}</b> · their unrealised P&amp;L <span style="color:${tone(x.upnl)}">${signed(x.upnl)}</span></div>
        <h4>Who</h4>${x.who.sort((a, b) => b.p.value - a.p.value).map(({ w, p }) => `<div class="cg-mini wh-mini">
          <b style="color:${p.size > 0 ? GOOD : BAD}">${p.size > 0 ? "LONG" : "SHORT"}</b><span>${esc(who(w))}</span><span class="num">${money(p.value)}</span><span class="num" style="color:${tone(p.upnl)}">${signed(p.upnl)}</span></div>`).join("")}
        <p class="dim">Enter opens the ${esc(x.coin)} chart</p>`;
    } else if (page === "moves") {
      const t = data.transfers.find((y) => y.hash === k);
      if (t) h = `<h3><span style="color:${CHAIN[t.chain]}">${coins(t.amount, t.chain)}</span></h3>
        <div class="wh-big num">${money(t.usd)}</div>
        <div class="dim">${new Date(t.time).toLocaleString("en-GB")} · ${ago(t.time)} ago</div>
        ${t.chain === "ETH" ? `<h4>From</h4><div class="mono wh-addr">${esc(t.from)}</div>${KNOWN[t.from] ? `<div>${esc(KNOWN[t.from])}</div>` : ""}<div>${link(SITES.arkham(t.from), "Who is this? Arkham")}</div>
          <h4>To</h4><div class="mono wh-addr">${esc(t.to)}</div>${KNOWN[t.to] ? `<div>${esc(KNOWN[t.to])}</div>` : ""}<div>${link(SITES.arkham(t.to), "Who is this? Arkham")}</div>`
        : `<div>${Number(t.ins) || 0} inputs → ${Number(t.outs) || 0} outputs · fee ${money(t.fee || 0)}</div><p class="dim">For bitcoin the amount is everything the transaction sends, change included.</p>`}
        <h4>Transaction</h4><div class="mono wh-addr">${esc(t.hash)}</div>
        <p>${link(t.chain === "BTC" ? SITES.btcTx(t.hash) : SITES.ethTx(t.hash), "Open the transaction")}</p>
        <p class="dim">Enter opens the transaction</p>`;
    } else if (page === "rich") {
      const i = data.rich.findIndex((y) => y.addr === k);
      const r = data.rich[i];
      if (r) h = `<h3>#${i + 1} ${KNOWN[r.addr] ? esc(KNOWN[r.addr]) : "bitcoin address"}</h3>
        <div class="mono wh-addr">${esc(r.addr)}</div>
        <div class="wh-big num" style="color:${CHAIN.BTC}">${coins(r.btc, "BTC")}</div>
        ${data.prices.BTC ? `<div class="num">${money(r.btc * data.prices.BTC)}</div>` : ""}
        <div class="dim">${((r.btc / SUPPLY.BTC) * 100).toFixed(3)}% of all bitcoin that will ever exist</div>
        <p>${link(SITES.btcAddr(r.addr), "Blockchair")} &nbsp; ${link(SITES.arkham(r.addr), "Arkham")}</p>
        <p class="dim">Enter opens the address</p>`;
    } else {
      const t = data.treasuries.find((y) => trKey(y) === k);
      if (t) h = `<h3>${esc(t.name)} ${t.symbol ? `<span class="dim">${esc(t.symbol)}</span>` : ""}</h3>
        <div class="dim">${t.kind === "government" ? "Government" : "Public company"} · ${esc(t.country || "")}</div>
        <div class="wh-big num" style="color:${CHAIN[t.coin]}">${coins(t.amount, t.coin)}</div>
        <div class="num">${money(t.usd)} now${t.cost ? ` · bought for ${money(t.cost)}` : ""}</div>
        ${t.cost ? `<div style="color:${tone(t.usd - t.cost)}">${signed(t.usd - t.cost)} (${pctOf((t.usd - t.cost) / t.cost)}) on paper</div>` : ""}
        ${t.share ? `<div class="dim">${t.share.toFixed(3)}% of the coin's supply</div>` : ""}
        <p>${link(SITES.treasuries, "CoinGecko treasuries")}</p>${keyForm()}`;
    }
    side.innerHTML = h;
    bindLinks(side);
    bindKey(side);
  }

  const keyForm = () => `<div class="wh-key"><h4>CoinGecko key <span class="dim">(optional)</span></h4>
    <div class="dim">If treasuries stop loading, paste a free Demo key from coingecko.com/en/api.</div>
    <div class="wh-key-row"><input class="wh-key-in" type="password" placeholder="CG-…" value="${esc(localStorage.getItem(CG_KEY) || "")}"><button class="cg-clear wh-key-save">Save</button></div></div>`;
  function bindKey(root) {
    const b = root.querySelector(".wh-key-save");
    if (!b) return;
    b.onclick = () => {
      localStorage.setItem(CG_KEY, root.querySelector(".wh-key-in").value.trim());
      toast("CoinGecko key saved; renewing the treasuries.", false);
      refresh("full");
    };
  }

  // Popped out into its own window: make sure the numbers are today's.
  if (opts?.solo) ensureFresh();
  setInterval(() => f.root.offsetParent && paintFoot(), 60e3);
  paint();
  return f.root;
}
