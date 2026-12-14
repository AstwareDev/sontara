// The Congress view, as in the terminal app: stocks members of the US House
// and Senate trade, as they report them under the STOCK Act, and what
// President Trump trades, as his OGE Form 278-T reports show.
//
//   Latest trades   the newest Congress filings, one row each
//   Stocks          ranked by how many filings, buys against sells
//   Members         ranked by estimated dollars traded
//   Trump           the President's own trades, newest trade first
//
// ↑ ↓ pick a row; ← → change page; Enter opens a trade's chart, or lists
// only one stock's trades; Esc clears that list. Amounts are the dollar
// brackets filers must use, so every sum is an estimate (the middle of
// each bracket). Trades are kept on this computer for 180 days.

import { call } from "./api.js";
import { KEEP_DAYS, extraNow, extraTrades, merge } from "./congress-extra.js";
import * as fmt from "./format.js";
import { openView, sub, toast } from "./store.js";
import { avatar, loadPeople } from "./people.js";
import { el, empty, frame } from "./ui.js";
import { treemap } from "./whales-viz.js";

const esc = fmt.esc;
const PAGES = ["trades", "tickers", "people", "trump", "member"];
const NAME = { trades: "Latest trades", tickers: "Stocks", people: "Members", trump: "Trump", member: "Profile" };
const TRUMP = "Donald J. Trump";
const CREDITS = "filings under the STOCK Act and OGE Form 278-T; amounts are disclosed ranges";
const LIMIT = 45;
const GOOD = "#3acf85";
const BAD = "#ff6b6b";
const LATE = "#f0b24b";
const PARTY = { D: "#5a6dff", R: "#f0a04b", I: "#80858f" };
const SHOW = 400; // rows drawn at once on the long trade lists (more as you scroll)

// ------------------------------------------------------------------ words

const money = (v) => {
  const a = Math.abs(v);
  // Just under a unit rounds up to it: $999,900 is $1.0m, never $1000k.
  const [n, u] = a >= 999.5e6 ? [a / 1e9, "b"] : a >= 999.5e3 ? [a / 1e6, "m"] : a >= 999.5 ? [a / 1e3, "k"] : [a, ""];
  const s = n >= 99.95 || !u || (n >= 1 && Math.abs(n - Math.round(n)) < 0.05) ? n.toFixed(0) : n.toFixed(1);
  return `$${s}${u}`;
};
const signed = (v) => `${v < 0 ? "−" : "+"}${money(v)}`;
const mid = (t) => (t.high == null ? t.low : (t.low + t.high) / 2);
const range = (t) => (t.high == null ? `over ${money(t.low)}` : `${money(t.low)}-${money(t.high).slice(1)}`);
const late = (t) => t.gap != null && t.gap > LIMIT;
const WORD = { buy: "BUY", sell: "SELL", exchange: "SWAP" };
const TONE = { buy: GOOD, sell: BAD, exchange: "#80858f" };
const PARTY_NAME = { D: "Democrat", R: "Republican", I: "Independent" };
const md = (d) => (d || "").slice(5);
const sumOf = (list, k) => list.filter((t) => t.kind === k).reduce((a, t) => a + mid(t), 0);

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

/** Everyone whose trades can be opened: Congress members, and the President. */
function everyone(r) {
  const out = people(r);
  if ((r.trump || []).length) {
    const v = (r.trump || []).reduce((a, t) => a + mid(t), 0);
    out.unshift({ name: TRUMP, party: "R", chamber: "President", state: "US", buys: r.trump.filter((t) => t.kind === "buy").length, sells: r.trump.filter((t) => t.kind === "sell").length, volume: v, late: r.trump.filter(late).length });
  }
  return out;
}

const tradesOf = (r, name) => (name === TRUMP ? r.trump || [] : r.trades.filter((t) => t.name === name));

/**
 * What a member probably holds, rebuilt from their disclosed trades:
 * dollars bought minus dollars sold per stock (each trade at the middle of
 * its disclosed range). It only knows the trades Sontara has kept, so it is
 * a sketch of the moves, not a statement of their accounts.
 */
function holdings(trades) {
  const m = new Map();
  for (const t of trades) {
    const key = t.ticker || t.asset;
    if (!key || t.kind === "exchange") continue;
    const x = m.get(key) || { key, ticker: t.ticker, asset: t.asset, bought: 0, sold: 0, buys: 0, sells: 0, last: "", first: "9999" };
    if (t.kind === "buy") { x.bought += mid(t); x.buys++; }
    else { x.sold += mid(t); x.sells++; }
    const d = t.traded || t.filed || "";
    if (d > x.last) x.last = d;
    if (d && d < x.first) x.first = d;
    m.set(key, x);
  }
  return [...m.values()].map((x) => ({ ...x, net: x.bought - x.sold })).sort((a, b) => b.bought + b.sold - (a.bought + a.sold));
}

// Trump's trades in one stock: { buys, sells, net, volume }.
function trumpIn(r, ticker) {
  const x = { buys: 0, sells: 0, net: 0, volume: 0 };
  for (const t of r.trump || []) {
    if (t.ticker !== ticker) continue;
    if (t.kind === "buy") { x.buys++; x.net += mid(t); }
    if (t.kind === "sell") { x.sells++; x.net -= mid(t); }
    x.volume += mid(t);
  }
  return x;
}

// The stocks Trump trades most, by estimated dollars.
function trumpTop(r, n) {
  const m = new Map();
  for (const t of r.trump || []) {
    if (!t.ticker) continue;
    const x = m.get(t.ticker) || { ticker: t.ticker, asset: t.asset, buys: 0, sells: 0, volume: 0 };
    x[t.kind === "buy" ? "buys" : "sells"]++;
    x.volume += mid(t);
    m.set(t.ticker, x);
  }
  return [...m.values()].sort((a, b) => b.volume - a.volume || b.buys + b.sells - (a.buys + a.sells)).slice(0, n);
}

// ------------------------------------------------------------------- data

let report = null; // { ok } or { err }
let askedAt = 0;
let base = null; // what the backend sent
let more = null; // the extra sources and the archive (congress-extra.js), renewed daily

const build = () => {
  if (base) report = { ok: merge(base, more) };
  else if (more?.trades?.length || more?.trump?.length) report = { ok: merge({ trades: [], source: "Congress Trading Monitor", problems: [] }, more) };
};

// The archive is read before today's renewal finishes: show it at once.
sub("congress-extra", () => {
  const now = extraNow();
  if (now && now !== more) { more = now; build(); }
});

function need(repaint) {
  const wait = report?.ok ? 600e3 : 30e3;
  if (Date.now() - askedAt > wait) {
    askedAt = Date.now();
    extraTrades()
      .then((m) => { more = m; build(); })
      .catch(() => {})
      .finally(repaint);
    call("congress")
      .then((r) => { base = r; build(); })
      .catch((e) => {
        build();
        if (!report?.ok) report = { err: String(e?.message ?? e) };
      })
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
  let tFilter = localStorage.getItem("sontara.congress.trump.filter") || null; // one stock on the Trump page
  let stocksOnly = localStorage.getItem("sontara.congress.trump.stocks") === "1"; // hide bonds and funds with no ticker
  let shown = SHOW;
  let member = localStorage.getItem("sontara.congress.member") || "";
  let mFilter = ""; // one stock inside the profile
  const chosen = {};

  const save = () => {
    localStorage.setItem("sontara.congress.page", page);
    if (filter) localStorage.setItem("sontara.congress.filter", filter);
    else localStorage.removeItem("sontara.congress.filter");
    if (tFilter) localStorage.setItem("sontara.congress.trump.filter", tFilter);
    else localStorage.removeItem("sontara.congress.trump.filter");
    localStorage.setItem("sontara.congress.trump.stocks", stocksOnly ? "1" : "0");
  };
  function setPage(p, only) {
    page = PAGES.includes(p) ? p : "trades";
    if (page === "trump") tFilter = only === undefined ? tFilter : only;
    else filter = only === undefined ? (page === "trades" ? filter : null) : only;
    shown = SHOW;
    save();
    paint();
  }
  const trumpList = (r) => (r.trump || []).filter((t) => (!tFilter || t.ticker === tFilter) && (!stocksOnly || t.ticker));
  const keys = (r) => {
    if (page === "member") return [];
    if (page === "tickers") return tickers(r).map((x) => x.ticker);
    if (page === "people") return people(r).map((x) => x.name);
    if (page === "trump") return trumpList(r).map((t) => t.id);
    return r.trades.filter((t) => !filter || t.ticker === filter).map((t) => t.id);
  };
  const move = (step) => {
    if (!report?.ok) return;
    const l = keys(report.ok);
    const i = Math.max(0, l.indexOf(chosen[page]));
    const j = Math.max(0, Math.min(l.length - 1, i + step));
    chosen[page] = l[j];
    if (j >= shown - 20) shown = j + SHOW;
    paint();
    list.querySelector(".cg-row.on")?.scrollIntoView({ block: "nearest" });
  };
  const find = (k) => (page === "trump" ? report.ok.trump : report.ok.trades).find((x) => x.id === k);
  const enter = () => {
    if (!report?.ok) return;
    const k = chosen[page];
    if (page === "tickers" && k) return setPage("trades", k);
    if (page === "people" && k) return openMember(k);
    if (page === "trades" || page === "trump") {
      const t = find(k);
      if (t?.ticker) openView("chart", t.ticker);
      else toast("This filing has no ticker to open.");
    }
  };
  function openMember(name) {
    member = name;
    mFilter = "";
    localStorage.setItem("sontara.congress.member", name);
    setPage("member");
  }
  sub("congress-member", (name) => openMember(name));
  // A name typed in the command bar: the best match, or the search box with it.
  sub("congress-find", (q) => {
    if (!report?.ok) return;
    const t = String(q).toLowerCase();
    const hit = everyone(report.ok).find((x) => x.name.toLowerCase().includes(t));
    if (hit) openMember(hit.name);
  });
  sub("congress-move", (step) => f.root.offsetParent && move(step));
  sub("congress-extra", () => f.root.offsetParent && paint());
  sub("congress-enter", () => f.root.offsetParent && enter());
  sub("congress-back", () => {
    if (!f.root.offsetParent) return;
    if (page === "trump" && tFilter) setPage("trump", null);
    else if (filter) setPage("trades", null);
  });
  // A page word, a step (±1), or { page, filter } from the command bar.
  sub("congress-page", (to) => {
    if (!f.root.offsetParent) return;
    if (typeof to === "string") return setPage(to, null);
    if (to && typeof to === "object") return setPage(to.page, to.filter ?? null);
    setPage(PAGES[(PAGES.indexOf(page) + (to || 1) + PAGES.length) % PAGES.length]);
  });

  const pick = (k) => { chosen[page] = k; paint(); };
  // Draw more of a long list as it nears the bottom.
  list.addEventListener("scroll", () => {
    if ((page !== "trump" && page !== "trades") || list.scrollTop + list.clientHeight < list.scrollHeight - 300) return;
    const n = report?.ok ? keys(report.ok).length : 0;
    if (shown < n) { shown += SHOW; paint(); }
  });

  function paint() {
    strip.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.p === page));
    need(paint);
    const show = (on) => (list.style.display = side.style.display = on ? "" : "none");
    if (!report) {
      show(false);
      head.innerHTML = empty(page === "trump" ? "Reading Trump's 278-T filings…" : "Asking Capitol Trades…");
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
    if (page === "member") {
      side.style.display = "none";
      return paintMember(r);
    }
    const ks = keys(r);
    if (!chosen[page] || !ks.includes(chosen[page])) chosen[page] = ks[0] || "";
    if (page === "trump") { paintTrumpHead(r); paintTrump(r, ks); }
    else {
      paintHead(r);
      if (page === "trades") paintTrades(r, ks);
      else if (page === "tickers") paintTickers(r);
      else paintPeople(r);
    }
    paintSide(r);
    const x = r.extra;
    const srcs = [`Capitol Trades ${x ? x.backend : r.trades.length}`, ...Object.entries(x?.sources || {}).map(([k, n]) => `${k} ${n}`)].join(" · ");
    const warn = [...(r.source && r.source !== "Capitol Trades" ? r.problems || [] : []), ...(x?.problems || [])];
    const a = x?.archive;
    const kept = a?.count ? ` · ${a.count} kept on this computer, filed ${esc(a.from)} to ${esc(a.to)}` : "";
    foot.innerHTML = `Data: ${esc(srcs)} → ${r.trades.length} Congress and ${(r.trump || []).length} Trump trades after removing doubles, last ${KEEP_DAYS} days, renewed daily${kept} · ${esc(CREDITS)}.`
      + (warn.length ? ` <span class="oil-warn" title="${esc(warn.join("\n"))}">${warn.length} source${warn.length > 1 ? "s" : ""} could not be read</span>` : "");
  }

  function paintHead(r) {
    const lates = r.trades.filter(late).length;
    const days = r.trades.map((t) => t.filed);
    head.innerHTML = `<span class="cg-n">${r.trades.length} filings</span>
      <span class="num" style="color:${GOOD}">bought ${money(sumOf(r.trades, "buy"))}</span>
      <span class="num" style="color:${BAD}">sold ${money(sumOf(r.trades, "sell"))}</span>
      <span class="num" style="color:${LATE}">${lates} filed late</span>
      <span class="dim">filed ${esc(days[days.length - 1] || "")} to ${esc(days[0] || "")}</span>
      ${filter ? `<button class="cg-clear" title="Esc">only ${esc(filter)} ✕</button>` : ""}`;
    head.querySelector(".cg-clear")?.addEventListener("click", () => setPage("trades", null));
  }

  function paintTrumpHead(r) {
    const l = trumpList(r);
    const all = r.trump || [];
    const reports = new Set(all.map((t) => t.url).filter(Boolean)).size;
    const days = l.map((t) => t.traded).filter(Boolean).sort();
    head.innerHTML = `${AVATAR(TRUMP, "R", "President", "US", true)}<span class="cg-n">${l.length} trades by President Trump</span>
      <span class="num" style="color:${GOOD}">bought ${money(sumOf(l, "buy"))}</span>
      <span class="num" style="color:${BAD}">sold ${money(sumOf(l, "sell"))}</span>
      <span class="dim">traded ${esc(days[0] || "")} to ${esc(days[days.length - 1] || "")} · ${reports} 278-T report${reports === 1 ? "" : "s"}</span>
      <button class="cg-clear cg-prof-t" title="Holdings rebuilt from the trades, and every filing">portfolio view →</button>
      <button class="cg-clear cg-toggle${stocksOnly ? " on" : ""}" title="Hide bonds and funds with no ticker">${stocksOnly ? "✓ " : ""}stocks only</button>
      ${tFilter ? `<button class="cg-clear cg-only" title="Esc">only ${esc(tFilter)} ✕</button>` : ""}`;
    head.querySelector(".cg-prof-t").addEventListener("click", () => openMember(TRUMP));
    head.querySelector(".cg-toggle").addEventListener("click", () => { stocksOnly = !stocksOnly; shown = SHOW; save(); paint(); });
    head.querySelector(".cg-only")?.addEventListener("click", () => setPage("trump", null));
    if (!all.length) head.insertAdjacentHTML("beforeend", empty("No Trump trades yet. They come from the Congress Trading Monitor once a day."));
  }

  const party = (p) => `<span class="cg-party" style="color:${PARTY[p] || PARTY.I}">${esc(p)}</span>`;
  const bind = () => list.querySelectorAll(".cg-row").forEach((row) => {
    row.onclick = () => pick(row.dataset.k);
    row.ondblclick = enter;
  });

  function paintTrades(r, ks) {
    const byId = new Map(r.trades.map((t) => [t.id, t]));
    // Thousands of rows would make every key press repaint them all: draw a window, and more near the bottom.
    const upto = Math.max(shown, ks.indexOf(chosen[page]) + 50);
    list.innerHTML = ks.slice(0, upto).map((id) => {
      const t = byId.get(id);
      return `<div class="cg-row cg-trade${id === chosen[page] ? " on" : ""}" data-k="${esc(id)}">
        <span class="num dim">${esc(md(t.filed))}</span>
        <span class="cg-who">${AVATAR(t.name, t.party, t.chamber, t.state, true)}${esc(t.name)} ${party(t.party)}<span class="dim">·${t.chamber === "Senate" ? "S" : "H"}</span></span>
        <b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b>
        <b class="cg-sym">${esc(t.ticker || "–")}</b>
        <span class="cg-asset dim">${esc(t.asset)}</span>
        <span class="num">${esc(range(t))}</span>
        <span class="num" style="color:${late(t) ? LATE : "var(--dim)"}">${esc(t.gap ?? "–")}d</span></div>`;
    }).join("") + (ks.length > upto ? `<div class="cg-more dim">${ks.length - upto} older trades below: keep scrolling</div>` : "")
      || empty("No trades match.");
    bind();
  }

  function paintTrump(r, ks) {
    const byId = new Map(r.trump.map((t) => [t.id, t]));
    const upto = Math.max(shown, ks.indexOf(chosen[page]) + 50);
    list.innerHTML = ks.slice(0, upto).map((id) => {
      const t = byId.get(id);
      return `<div class="cg-row cg-tr${id === chosen[page] ? " on" : ""}" data-k="${esc(id)}">
        <span class="num dim" title="traded">${esc(md(t.traded))}</span>
        <b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b>
        <b class="cg-sym">${esc(t.ticker || "–")}</b>
        <span class="cg-asset dim">${esc(t.asset)}</span>
        <span class="num">${esc(range(t))}</span>
        <span class="num dim" title="filed">${esc(md(t.filed))}</span>
        <span class="num" style="color:${late(t) ? LATE : "var(--dim)"}">${esc(t.gap ?? "–")}d</span></div>`;
    }).join("") + (ks.length > upto ? `<div class="cg-more dim">${ks.length - upto} older trades below: keep scrolling</div>` : "")
      || empty(tFilter ? `Trump has no ${esc(tFilter)} trades in the last ${KEEP_DAYS} days.` : "No trades match.");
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
        <span class="num dim">${i + 1}</span><span class="cg-who">${AVATAR(x.name, x.party, x.chamber, x.state, true)}${esc(x.name)}</span>
        <span>${party(x.party)} <span class="dim">${esc(x.state)} · ${esc(x.chamber)}</span></span>
        <span class="cg-bar"><i style="width:${(x.volume / max) * 100}%"></i></span>
        <span class="num">${money(x.volume)}</span>
        <span class="num dim">${x.buys} buys ${x.sells} sells</span>
        <span class="num" style="color:${LATE}">${x.late ? `${x.late} late` : ""}</span></div>`).join("") || empty("No members yet.");
    bind();
  }

  const recentIn = (src, pred, n, withName, date = "filed") => src.filter(pred).slice(0, n).map((t) => `<div class="cg-mini">
      <span class="num dim">${esc(md(t[date]))}</span><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b>
      <span>${esc(withName ? t.name : t.ticker || t.asset || "–")}</span><span class="num dim">${esc(range(t))}</span></div>`).join("");
  const recent = (r, pred, n, withName) => recentIn(r.trades, pred, n, withName);

  // A line on what Trump did in a stock, for the Congress pages.
  const trumpLine = (r, ticker) => {
    const x = trumpIn(r, ticker);
    if (!x.buys && !x.sells) return "";
    return `<h4>President Trump in ${esc(ticker)}</h4>
      <div><b style="color:${GOOD}">${x.buys} buys</b> · <b style="color:${BAD}">${x.sells} sells</b> <span class="dim">about ${money(x.volume)}, net ${signed(x.net)}</span></div>
      <p><a href="#" class="cg-link cg-to-trump" data-t="${esc(ticker)}">See Trump's ${esc(ticker)} trades →</a></p>`;
  };
  const bindTrump = () => side.querySelector(".cg-to-trump")?.addEventListener("click", (e) => { e.preventDefault(); setPage("trump", e.target.dataset.t); });
  const bindLink = (t) => side.querySelector(".cg-link:not(.cg-to-trump)")?.addEventListener("click", (e) => { e.preventDefault(); call("open_link", { url: t.url }).catch(toast); });

  function paintSide(r) {
    const k = chosen[page];
    if (page === "trump") {
      const t = (r.trump || []).find((x) => x.id === k);
      const top = trumpTop(r, 8);
      const tops = top.length ? `<h4>Trump's biggest stocks, last ${KEEP_DAYS} days</h4>${top.map((x) => `<div class="cg-mini cg-top" data-t="${esc(x.ticker)}">
          <b class="cg-sym">${esc(x.ticker)}</b><span class="num dim">${x.buys}/${x.sells}</span><span>${esc(x.asset)}</span><span class="num">${money(x.volume)}</span></div>`).join("")}` : "";
      if (!t) {
        side.innerHTML = `<h3 class="cg-h3">${AVATAR(TRUMP, "R", "President", "US")}Donald J. Trump</h3><div style="color:${PARTY.R}">President · OGE Form 278-T</div>${tops}`;
      } else {
        const others = t.ticker ? r.trades.filter((x) => x.ticker === t.ticker) : [];
        side.innerHTML = `<h3 class="cg-h3">${AVATAR(TRUMP, "R", "President", "US")}Donald J. Trump</h3>
          <div style="color:${PARTY.R}">President · OGE Form ${esc(t.form || "278-T")}</div>
          <p class="cg-what"><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b> <b class="cg-sym">${esc(t.ticker || "no ticker")}</b><br>${esc(t.asset)}</p>
          <div>${esc(range(t))} <span class="dim">(a disclosed range; the true size is unknown)</span></div>
          ${t.type ? `<div class="dim">${esc(t.type)}</div>` : ""}
          <div class="dim">held by: ${esc(t.owner)}</div>
          <div class="dim">traded ${esc(t.traded)} · filed ${esc(t.filed)}</div>
          ${t.gap != null ? `<div style="color:${late(t) ? LATE : "var(--dim)"}">${late(t) ? `reported ${esc(t.gap)} days after: past the ${LIMIT}-day limit` : `reported ${esc(t.gap)} days after the trade`}</div>` : ""}
          ${t.url ? `<p><a href="#" class="cg-link">Open the OGE filing ↗</a></p>` : ""}
          ${t.ticker ? `<h4>Trump's ${esc(t.ticker)} trades</h4>${recentIn(r.trump, (x) => x.ticker === t.ticker && x.id !== t.id, 5, false, "traded") || '<div class="dim">no others</div>'}` : ""}
          ${others.length ? `<h4>Members of Congress trading ${esc(t.ticker)}</h4>${recent(r, (x) => x.ticker === t.ticker, 5, true)}` : ""}
          ${tops}
          <p class="dim">Enter opens the chart</p>`;
        bindLink(t);
      }
      side.querySelectorAll(".cg-top").forEach((row) => (row.onclick = () => setPage("trump", row.dataset.t)));
    } else if (page === "trades") {
      const t = r.trades.find((x) => x.id === k);
      if (!t) return (side.innerHTML = "");
      side.innerHTML = `<h3 class="cg-h3">${AVATAR(t.name, t.party, t.chamber, t.state)}${esc(t.name)}</h3>
        <div style="color:${PARTY[t.party] || PARTY.I}">${PARTY_NAME[t.party] || "Independent"} · ${esc(t.chamber)} · ${esc(t.state)}</div>
        <p><a href="#" class="cg-link cg-prof" data-n="${esc(t.name)}">Open ${esc(t.name)}'s portfolio and history →</a></p>
        <p class="cg-what"><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b> <b class="cg-sym">${esc(t.ticker || "no ticker")}</b><br>${esc(t.asset)}</p>
        <div>${esc(range(t))} <span class="dim">(a disclosed range; the true size is unknown)</span></div>
        <div class="dim">held by: ${esc(t.owner)}</div>
        <div class="dim">traded ${esc(t.traded)} · filed ${esc(t.filed)}</div>
        ${t.gap != null ? `<div style="color:${late(t) ? LATE : "var(--dim)"}">${late(t) ? `filed ${esc(t.gap)} days after: past the ${LIMIT}-day limit` : `filed ${esc(t.gap)} days after the trade`}</div>` : ""}
        ${t.url ? `<p><a href="#" class="cg-link">Open the official filing ↗</a></p>` : ""}
        <h4>${esc(t.name)}'s latest</h4>${recent(r, (x) => x.name === t.name, 5, false)}
        ${t.ticker ? `<h4>Others trading ${esc(t.ticker)}</h4>${recent(r, (x) => x.ticker === t.ticker && x.id !== t.id, 4, true)}` : ""}
        ${t.ticker ? trumpLine(r, t.ticker) : ""}
        <p class="dim">Enter opens the chart</p>`;
      bindLink(t);
      bindTrump();
      side.querySelector(".cg-prof")?.addEventListener("click", (e) => { e.preventDefault(); openMember(e.target.dataset.n); });
    } else if (page === "tickers") {
      const x = tickers(r).find((y) => y.ticker === k);
      if (!x) return (side.innerHTML = "");
      side.innerHTML = `<h3>${esc(x.ticker)} <span class="dim">${esc(x.asset)}</span></h3>
        <div><b style="color:${GOOD}">${x.buys} buys</b> · <b style="color:${BAD}">${x.sells} sells</b> <span class="dim">by ${x.who.size} members</span></div>
        <div>about ${money(x.volume)} traded, net ${signed(x.net)}</div>
        <h4>Latest</h4>${recent(r, (t) => t.ticker === x.ticker, 9, true)}
        ${trumpLine(r, x.ticker)}
        <p class="dim">Enter lists only these trades</p>`;
      bindTrump();
    } else {
      const x = people(r).find((y) => y.name === k);
      if (!x) return (side.innerHTML = "");
      side.innerHTML = `<h3 class="cg-h3">${AVATAR(x.name, x.party, x.chamber, x.state)}${esc(x.name)}</h3>
        <div style="color:${PARTY[x.party] || PARTY.I}">${esc(x.party)} · ${esc(x.chamber)} · ${esc(x.state)}</div>
        <div>${x.buys} buys, ${x.sells} sells, about ${money(x.volume)} traded</div>
        ${x.late ? `<div style="color:${LATE}">${x.late} filings came after the ${LIMIT}-day limit</div>` : ""}
        <p><button class="btn primary cg-open" data-n="${esc(x.name)}">Open portfolio and history</button></p>
        <h4>Latest</h4>${recent(r, (t) => t.name === x.name, 10, false)}`;
      side.querySelector(".cg-open").onclick = (e) => openMember(e.target.dataset.n);
    }
  }


  // ------------------------------------------------------------ profile

  const AVATAR = (n, p, ch, st, small) => avatar(n, PARTY[p] || PARTY.I, ch, st, small);

  function paintMember(r) {
    const all = everyone(r);
    if (!member || !all.some((x) => x.name === member)) member = all[0]?.name || "";
    const who = all.find((x) => x.name === member);
    head.innerHTML = `<div class="mp-search"><input class="mp-in" placeholder="Search a member of Congress, or Trump…" spellcheck="false" autocomplete="off"><div class="mp-sug" hidden></div></div>
      <div class="mp-try dim">${all.slice(0, 7).map((x) => `<button class="wh-chip" data-n="${esc(x.name)}">${esc(x.name)}</button>`).join("")}</div>`;
    const inp = head.querySelector(".mp-in");
    const sug = head.querySelector(".mp-sug");
    const suggest = () => {
      const q = inp.value.trim().toLowerCase();
      const hits = q ? all.filter((x) => x.name.toLowerCase().includes(q)).slice(0, 8) : [];
      sug.hidden = !hits.length;
      sug.innerHTML = hits.map((x) => `<div class="mp-opt" data-n="${esc(x.name)}">${AVATAR(x.name, x.party, x.chamber, x.state)}<b>${esc(x.name)}</b><span class="dim">${esc(x.party)} · ${esc(x.chamber)} · ${esc(x.state)}</span></div>`).join("");
      sug.querySelectorAll(".mp-opt").forEach((o) => (o.onmousedown = (e) => { e.preventDefault(); openMember(o.dataset.n); }));
    };
    inp.addEventListener("input", suggest);
    inp.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter") { const first = sug.querySelector(".mp-opt"); if (first) openMember(first.dataset.n); }
    });
    inp.addEventListener("blur", () => setTimeout(() => (sug.hidden = true), 100));
    head.querySelectorAll(".wh-chip").forEach((b) => (b.onclick = () => openMember(b.dataset.n)));
    if (!who) { list.innerHTML = empty("No members yet."); return; }

    const trades = tradesOf(r, who.name);
    const hold = holdings(trades);
    const shownTrades = trades.filter((t) => !mFilter || (t.ticker || t.asset) === mFilter).sort((a, b) => (b.traded || b.filed || "").localeCompare(a.traded || a.filed || ""));
    const bought = sumOf(trades, "buy");
    const sold = sumOf(trades, "sell");
    const gaps = trades.map((t) => t.gap).filter((g) => g != null);
    const avgGap = gaps.length ? Math.round(gaps.reduce((a, b) => a + b, 0) / gaps.length) : null;
    const days = trades.map((t) => t.traded).filter(Boolean).sort();
    const byMonth = new Map();
    for (const t of trades) {
      const m = (t.traded || t.filed || "").slice(0, 7);
      if (!m) continue;
      const x = byMonth.get(m) || { buy: 0, sell: 0 };
      if (t.kind === "buy") x.buy += mid(t); else if (t.kind === "sell") x.sell += mid(t);
      byMonth.set(m, x);
    }
    const months = [...byMonth.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1)).slice(-8);
    const mmax = Math.max(1, ...months.map(([, x]) => Math.max(x.buy, x.sell)));
    const cells = hold.filter((h) => h.bought + h.sold > 0).slice(0, 40).map((h) => ({
      v: h.bought + h.sold, key: h.key, label: h.ticker || h.asset, sub: `${h.net >= 0 ? "net bought" : "net sold"} ${money(Math.abs(h.net))}`,
      color: h.net > 0 ? "#2f8a5f" : h.net < 0 ? "#a64a4a" : "#3d4452",
    }));
    const width = Math.max(420, (list.clientWidth || 900) - 40);
    const open = hold.filter((h) => h.net > 0);
    list.innerHTML = `<div class="mp">
      <section class="mp-hero" style="--c:${PARTY[who.party] || PARTY.I}">
        ${AVATAR(who.name, who.party, who.chamber, who.state)}
        <div><h2>${esc(who.name)}</h2><div class="dim">${esc(PARTY_NAME[who.party] || "Independent")} · ${esc(who.chamber)}${who.state && who.state !== "US" ? " · " + esc(who.state) : ""}</div></div>
        <div class="mp-kpis">
          <div><span>Trades</span><b class="num">${trades.length}</b></div>
          <div><span>Bought</span><b class="num" style="color:${GOOD}">${money(bought)}</b></div>
          <div><span>Sold</span><b class="num" style="color:${BAD}">${money(sold)}</b></div>
          <div><span>Avg report delay</span><b class="num" style="color:${avgGap > LIMIT ? LATE : "inherit"}">${avgGap ?? "–"}${avgGap != null ? "d" : ""}</b></div>
          <div><span>Filed late</span><b class="num" style="color:${LATE}">${trades.filter(late).length}</b></div>
        </div>
      </section>
      <section class="mp-card mp-wide">
        <h4>Estimated portfolio <span class="dim">· built from ${trades.length} disclosed trades${days.length ? `, ${esc(days[0])} to ${esc(days[days.length - 1])}` : ""}</span></h4>
        ${cells.length ? treemap(cells, width, 200).replace("<svg", '<svg data-mp="1"') : '<div class="dim">No stock trades to build from.</div>'}
        <div class="dim mp-note">Size is the dollars traded in each stock; green means more bought than sold. Each trade counts at the middle of its disclosed range, and only trades Sontara has kept (180 days) are included. Real holdings are in the yearly disclosure, which lists them only in ranges.</div>
      </section>
      <section class="mp-card">
        <h4>Positions they have been adding</h4>
        ${open.length ? open.slice(0, 10).map((h) => `<div class="mp-hold" data-k="${esc(h.key)}"><b class="cg-sym">${esc(h.ticker || "–")}</b><span class="cg-asset dim">${esc(h.asset)}</span><span class="num" style="color:${GOOD}">+${money(h.net)}</span><span class="num dim">${h.buys}b ${h.sells}s</span></div>`).join("") : '<div class="dim">No net buying.</div>'}
        <h4 style="margin-top:32px">Positions they have been cutting</h4>
        ${hold.filter((h) => h.net < 0).slice(0, 8).map((h) => `<div class="mp-hold" data-k="${esc(h.key)}"><b class="cg-sym">${esc(h.ticker || "–")}</b><span class="cg-asset dim">${esc(h.asset)}</span><span class="num" style="color:${BAD}">−${money(-h.net)}</span><span class="num dim">${h.buys}b ${h.sells}s</span></div>`).join("") || '<div class="dim">No net selling.</div>'}
      </section>
      <section class="mp-card">
        <h4>Activity by month</h4>
        <div class="mp-months">${months.map(([m, x]) => `<div class="mp-m" title="${esc(m)}: bought ${money(x.buy)}, sold ${money(x.sell)}"><span class="mp-bars"><i style="height:${Math.max(2, (x.buy / mmax) * 100)}%;background:${GOOD}"></i><i style="height:${Math.max(2, (x.sell / mmax) * 100)}%;background:${BAD}"></i></span><em>${esc(m.slice(5))}</em></div>`).join("") || '<span class="dim">No dated trades.</span>'}</div>
        <div class="dim mp-note">green: bought · red: sold, dollars per month by trade date</div>
      </section>
      <section class="mp-card mp-wide">
        <h4>Every trade${mFilter ? ` in ${esc(mFilter)} <button class="cg-clear mp-clr">show all ✕</button>` : ""} <span class="dim">· ${shownTrades.length}</span></h4>
        <div class="mp-tbl">${shownTrades.map((t) => `<div class="mp-row" data-k="${esc(t.ticker || "")}">
          <span class="num dim">${esc(t.traded || t.filed || "")}</span><b style="color:${TONE[t.kind]}">${WORD[t.kind]}</b><b class="cg-sym">${esc(t.ticker || "–")}</b><span class="cg-asset dim">${esc(t.asset)}</span>
          <span class="num">${esc(range(t))}</span><span class="num" style="color:${late(t) ? LATE : "var(--dim)"}">${esc(t.gap ?? "–")}d</span></div>`).join("") || '<div class="dim">No trades.</div>'}</div>
      </section></div>`;
    const clr = list.querySelector(".mp-clr");
    if (clr) clr.onclick = () => { mFilter = ""; paintMember(r); };
    const pickStock = (k) => { mFilter = mFilter === k ? "" : k; paintMember(r); };
    list.querySelectorAll(".mp-hold[data-k], svg[data-mp] [data-k]").forEach((x) => { if (x.dataset.k) { x.style.cursor = "pointer"; x.onclick = () => pickStock(x.dataset.k); } });
    list.querySelectorAll(".mp-row[data-k]").forEach((row) => (row.ondblclick = () => row.dataset.k && openView("chart", row.dataset.k)));
  }

  loadPeople();
  paint();
  return f.root;
}
