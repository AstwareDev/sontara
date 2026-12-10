// The Congress view, as in the terminal app: stocks members of the US House
// and Senate trade, as they report them under the STOCK Act.
//
//   Latest trades   the newest filings, one row each
//   Stocks          ranked by how many filings, buys against sells
//   Members         ranked by estimated dollars traded
//
// ↑ ↓ pick a row; ← → change page; Enter opens a trade's chart, or lists
// only one stock's trades; Esc clears that list. Amounts are the dollar
// brackets members must use, so every sum is an estimate (the middle of
// each bracket).

import { call } from "./api.js";
import * as fmt from "./format.js";
import { openView, sub, toast } from "./store.js";
import { el, empty, frame } from "./ui.js";

const esc = fmt.esc;
const PAGES = ["trades", "tickers", "people"];
const NAME = { trades: "Latest trades", tickers: "Stocks", people: "Members" };
const CREDITS = "Capitol Trades · Congress Trading Monitor (MIT) · filings under the STOCK Act; amounts are disclosed ranges";
const LIMIT = 45;
const GOOD = "#3acf85";
const BAD = "#ff6b6b";
const LATE = "#f0b24b";
const PARTY = { D: "#7088ff", R: "#f0a04b", I: "#80858f" };

// ------------------------------------------------------------------ words

const money = (v) => {
  const a = Math.abs(v);
  const [n, u] = a >= 1e9 ? [a / 1e9, "b"] : a >= 1e6 ? [a / 1e6, "m"] : a >= 1e3 ? [a / 1e3, "k"] : [a, ""];
  const s = n >= 100 || !u || Math.abs(n - Math.round(n)) < 0.05 ? n.toFixed(0) : n.toFixed(1);
  return `$${s}${u}`;
};
const signed = (v) => `${v < 0 ? "−" : "+"}${money(v)}`;
const mid = (t) => (t.high == null ? t.low : (t.low + t.high) / 2);
const range = (t) => (t.high == null ? `over ${money(t.low)}` : `${money(t.low)}-${money(t.high).slice(1)}`);
const late = (t) => t.gap != null && t.gap > LIMIT;
const WORD = { buy: "BUY", sell: "SELL", exchange: "SWAP" };
const TONE = { buy: GOOD, sell: BAD, exchange: "#80858f" };
const PARTY_NAME = { D: "Democrat", R: "Republican", I: "Independent" };
const md = (d) => d.slice(5);

// ------------------------------------------------------------ rankings

function tickers(r) {
  const m = new Map();
  for (const t of r.trades) {
    if (!t.ticker) continue;
    const x = m.get(t.ticker) || { ticker: t.ticker, asset: t.asset, buys: 0, sells: 0, net: 0, volume: 0, who: new Set() };
    if (t.kind === "buy") { x.buys++; x.net += mid(t); }
    if (t.kind === "sell") { x.sells++; x.net -= mid(t); }
    x.volume += mid(t);
    x.who.add(t.name);
    m.set(t.ticker, x);
  }
  return [...m.values()].sort((a, b) => b.buys + b.sells - (a.buys + a.sells) || b.volume - a.volume || a.ticker.localeCompare(b.ticker));
}

function people(r) {
  const m = new Map();
  for (const t of r.trades) {
    const x = m.get(t.name) || { name: t.name, party: t.party, chamber: t.chamber, state: t.state, buys: 0, sells: 0, volume: 0, late: 0 };
    if (t.kind === "buy") x.buys++;
    if (t.kind === "sell") x.sells++;
    x.volume += mid(t);
    x.late += late(t) ? 1 : 0;
    m.set(t.name, x);
  }
  return [...m.values()].sort((a, b) => b.volume - a.volume || a.name.localeCompare(b.name));
}

// ------------------------------------------------------------------- data

let report = null; // { ok } or { err }
let askedAt = 0;

function need(repaint) {
  const wait = report?.ok ? 600e3 : 30e3;
  if (Date.now() - askedAt > wait) {
    askedAt = Date.now();
    call("congress")
      .then((r) => (report = { ok: r }))
      .catch((e) => (report = report?.ok ? report : { err: String(e?.message ?? e) }))
      .finally(repaint);
  }
}

// ------------------------------------------------------------------ panel

export function congress(opts) {
  const f = frame("congress", "Congress", opts);
  f.body.classList.add("cg-body");
  const strip = el(`<div class="tabs">${PAGES.map((p) => `<button class="tab" data-p="${p}">${NAME[p]}</button>`).join("")}</div>`);
  strip.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setPage(b.dataset.p)));
  f.controls.append(strip);
  f.body.innerHTML = `<div class="cg-head"></div><div class="cg-list"></div><aside class="cg-side"></aside><div class="cg-foot"></div>`;
  const head = f.body.querySelector(".cg-head");
  const list = f.body.querySelector(".cg-list");
  const side = f.body.querySelector(".cg-side");
  const foot = f.body.querySelector(".cg-foot");

  const saved = localStorage.getItem("sontara.congress.page");
  let page = PAGES.includes(saved) ? saved : "trades";
  let filter = localStorage.getItem("sontara.congress.filter") || null;
  const chosen = {};

  const save = () => {
    localStorage.setItem("sontara.congress.page", page);
    if (filter) localStorage.setItem("sontara.congress.filter", filter);
    else localStorage.removeItem("sontara.congress.filter");
  };
  function setPage(p, only) {
    page = PAGES.includes(p) ? p : "trades";
    filter = only === undefined ? (page === "trades" ? filter : null) : only;
    save();
    paint();
  }
  const keys = (r) => {
    if (page === "tickers") return tickers(r).map((x) => x.ticker);
    if (page === "people") return people(r).map((x) => x.name);
    return r.trades.filter((t) => !filter || t.ticker === filter).map((t) => t.id);
  };
  const move = (step) => {
    if (!report?.ok) return;
    const l = keys(report.ok);
    const i = Math.max(0, l.indexOf(chosen[page]));
    chosen[page] = l[Math.max(0, Math.min(l.length - 1, i + step))];
    paint();
    list.querySelector(".cg-row.on")?.scrollIntoView({ block: "nearest" });
  };
  const enter = () => {
    if (!report?.ok) return;
    const k = chosen[page];
    if (page === "tickers" && k) return setPage("trades", k);
    if (page === "trades") {
      const t = report.ok.trades.find((x) => x.id === k);
      if (t?.ticker) openView("chart", t.ticker);
      else toast("This filing has no ticker to open.");
    }
  };
  sub("congress-move", (step) => f.root.offsetParent && move(step));
  sub("congress-enter", () => f.root.offsetParent && enter());
  sub("congress-back", () => { if (f.root.offsetParent && filter) setPage("trades", null); });
  // A page word, a step (±1), or { page, filter } from the command bar.
  sub("congress-page", (to) => {
    if (!f.root.offsetParent) return;
    if (typeof to === "string") return setPage(to, null);
    if (to && typeof to === "object") return setPage(to.page, to.filter ?? null);
    setPage(PAGES[(PAGES.indexOf(page) + (to || 1) + PAGES.length) % PAGES.length]);
  });

  const pick = (k) => { chosen[page] = k; paint(); };

  function paint() {
    strip.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.p === page));
    need(paint);
    const show = (on) => (list.style.display = side.style.display = on ? "" : "none");
    if (!report) {
      show(false);
      head.innerHTML = empty("Asking Capitol Trades…");
      return;
    }
    if (report.err) {
      show(false);
      head.innerHTML = empty(`Couldn't load the trades.<br><span class="dim">${esc(report.err)}</span><br><span class="dim">Sontara asks again in 30 seconds.</span>`);
      return;
    }
    show(true);
    const r = report.ok;
    f.body.dataset.page = page;
    const ks = keys(r);
    if (!chosen[page] || !ks.includes(chosen[page])) chosen[page] = ks[0] || "";
    paintHead(r);
    if (page === "trades") paintTrades(r, ks);
    else if (page === "tickers") paintTickers(r);
    else paintPeople(r);
    paintSide(r);
    foot.innerHTML = r.source && r.source !== "Capitol Trades" && r.problems.length
      ? `<span class="oil-warn">${esc(r.problems[0])}; showing ${esc(r.source)}</span>`
      : `Data: ${esc(CREDITS)}.`;
  }

  function paintHead(r) {
    const sum = (k) => r.trades.filter((t) => t.kind === k).reduce((a, t) => a + mid(t), 0);
    const lates = r.trades.filter(late).length;
    const days = r.trades.map((t) => t.filed);
    head.innerHTML = `<span class="cg-n">${r.trades.length} filings</span>
      <span class="num" style="color:${GOOD}">bought ${money(sum("buy"))}</span>
      <span class="num" style="color:${BAD}">sold ${money(sum("sell"))}</span>
      <span class="num" style="color:${LATE}">${lates} filed late</span>
      <span class="dim">filed ${esc(days[days.length - 1] || "")} to ${esc(days[0] || "")}</span>
      ${filter ? `<button class="cg-clear" title="Esc">only ${esc(filter)} ✕</button>` : ""}`;
    head.querySelector(".cg-clear")?.addEventListener("click", () => setPage("trades", null));
  }

  const party = (p) => `<span class="cg-party" style="color:${PARTY[p] || PARTY.I}">${esc(p)}</span>`;
  const bind = () => list.querySelectorAll(".cg-row").forEach((row) => {
    row.onclick = () => pick(row.dataset.k);
    row.ondblclick = enter;
  });

  function paintTrades(r, ks) {
    const byId = new Map(r.trades.map((t) => [t.id, t]));
    list.innerHTML = ks.map((id) => {
      const t = byId.get(id);
      return `<div class="cg-row cg-trade${id === chosen[page] ? " on" : ""}" data-k="${esc(id)}">
        <span class="num dim">${esc(md(t.filed))}</span>
        <span class="cg-who">${esc(t.name)} ${party(t.party)}<span class="dim">·${t.chamber === "Senate" ? "S" : "H"}</span></span>
        <b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b>
        <b class="cg-sym">${esc(t.ticker || "–")}</b>
        <span class="cg-asset dim">${esc(t.asset)}</span>
        <span class="num">${esc(range(t))}</span>
        <span class="num" style="color:${late(t) ? LATE : "var(--dim)"}">${t.gap ?? "–"}d</span></div>`;
    }).join("") || empty("No trades match.");
    bind();
  }

  function paintTickers(r) {
    const all = tickers(r);
    list.innerHTML = all.map((x, i) => {
      const n = x.buys + x.sells || 1;
      return `<div class="cg-row cg-tick${x.ticker === chosen[page] ? " on" : ""}" data-k="${esc(x.ticker)}">
        <span class="num dim">${i + 1}</span><b class="cg-sym">${esc(x.ticker)}</b><span class="cg-asset dim">${esc(x.asset)}</span>
        <span class="cg-split"><i style="width:${(x.buys / n) * 100}%;background:${GOOD}"></i><i style="width:${(x.sells / n) * 100}%;background:${BAD}"></i></span>
        <span class="num">${x.buys}/${x.sells}</span>
        <span class="num" style="color:${x.net < 0 ? BAD : GOOD}">${signed(x.net)}</span>
        <span class="num dim">${x.who.size} people</span></div>`;
    }).join("") || empty("No stocks to rank yet.");
    bind();
  }

  function paintPeople(r) {
    const all = people(r);
    const max = Math.max(1, all[0]?.volume || 1);
    list.innerHTML = all.map((x, i) => `<div class="cg-row cg-ppl${x.name === chosen[page] ? " on" : ""}" data-k="${esc(x.name)}">
        <span class="num dim">${i + 1}</span><span class="cg-who">${esc(x.name)}</span>
        <span>${party(x.party)} <span class="dim">${esc(x.state)} · ${esc(x.chamber)}</span></span>
        <span class="cg-bar"><i style="width:${(x.volume / max) * 100}%"></i></span>
        <span class="num">${money(x.volume)}</span>
        <span class="num dim">${x.buys} buys ${x.sells} sells</span>
        <span class="num" style="color:${LATE}">${x.late ? `${x.late} late` : ""}</span></div>`).join("") || empty("No members yet.");
    bind();
  }

  const recent = (r, pred, n, withName) => r.trades.filter(pred).slice(0, n).map((t) => `<div class="cg-mini">
      <span class="num dim">${esc(md(t.filed))}</span><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b>
      <span>${esc(withName ? t.name : t.ticker || "–")}</span><span class="num dim">${esc(range(t))}</span></div>`).join("");

  function paintSide(r) {
    const k = chosen[page];
    if (page === "trades") {
      const t = r.trades.find((x) => x.id === k);
      if (!t) return (side.innerHTML = "");
      side.innerHTML = `<h3>${esc(t.name)}</h3>
        <div style="color:${PARTY[t.party] || PARTY.I}">${PARTY_NAME[t.party] || "Independent"} · ${esc(t.chamber)} · ${esc(t.state)}</div>
        <p class="cg-what"><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b> <b class="cg-sym">${esc(t.ticker || "no ticker")}</b><br>${esc(t.asset)}</p>
        <div>${esc(range(t))} <span class="dim">(a disclosed range; the true size is unknown)</span></div>
        <div class="dim">held by: ${esc(t.owner)}</div>
        <div class="dim">traded ${esc(t.traded)} · filed ${esc(t.filed)}</div>
        ${t.gap != null ? `<div style="color:${late(t) ? LATE : "var(--dim)"}">${late(t) ? `filed ${t.gap} days after: past the ${LIMIT}-day limit` : `filed ${t.gap} days after the trade`}</div>` : ""}
        ${t.url ? `<p><a href="#" class="cg-link">Open the official filing ↗</a></p>` : ""}
        <h4>${esc(t.name)}'s latest</h4>${recent(r, (x) => x.name === t.name, 5, false)}
        ${t.ticker ? `<h4>Others trading ${esc(t.ticker)}</h4>${recent(r, (x) => x.ticker === t.ticker && x.id !== t.id, 4, true)}` : ""}
        <p class="dim">Enter opens the chart</p>`;
      side.querySelector(".cg-link")?.addEventListener("click", (e) => { e.preventDefault(); call("open_link", { url: t.url }).catch(toast); });
    } else if (page === "tickers") {
      const x = tickers(r).find((y) => y.ticker === k);
      if (!x) return (side.innerHTML = "");
      side.innerHTML = `<h3>${esc(x.ticker)} <span class="dim">${esc(x.asset)}</span></h3>
        <div><b style="color:${GOOD}">${x.buys} buys</b> · <b style="color:${BAD}">${x.sells} sells</b> <span class="dim">by ${x.who.size} members</span></div>
        <div>about ${money(x.volume)} traded, net ${signed(x.net)}</div>
        <h4>Latest</h4>${recent(r, (t) => t.ticker === x.ticker, 9, true)}
        <p class="dim">Enter lists only these trades</p>`;
    } else {
      const x = people(r).find((y) => y.name === k);
      if (!x) return (side.innerHTML = "");
      side.innerHTML = `<h3>${esc(x.name)}</h3>
        <div style="color:${PARTY[x.party] || PARTY.I}">${esc(x.party)} · ${esc(x.chamber)} · ${esc(x.state)}</div>
        <div>${x.buys} buys, ${x.sells} sells, about ${money(x.volume)} traded</div>
        ${x.late ? `<div style="color:${LATE}">${x.late} filings came after the ${LIMIT}-day limit</div>` : ""}
        <h4>Latest</h4>${recent(r, (t) => t.name === x.name, 10, false)}`;
    }
  }

  paint();
  return f.root;
}
