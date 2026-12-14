// News: headlines for the open ticker, or for the whole watchlist at once.
//
// On the dashboard it is a compact list grouped by day. As its own tab (or
// window) it adds a reading pane: the story's tickers with their live
// prices and how far each has moved since the story came out, a search
// box and a filter by source. ↑ ↓ pick a story, Enter opens it, ← →
// switch between this ticker and the watchlist.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { fillLogos, logoHtml } from "./logo.js";
import { markCursor } from "./nav.js";
import { isCrypto, nameOf, needChart, needNews, open, openView, quote, state, sub, toast } from "./store.js";
import { el, empty, frame, painter } from "./ui.js";

const READ_KEY = "sontara.newsRead";
const read = new Set(JSON.parse(localStorage.getItem(READ_KEY) || "[]"));
function markRead(url) {
  if (!url || read.has(url)) return;
  read.add(url);
  localStorage.setItem(READ_KEY, JSON.stringify([...read].slice(-600)));
}

/** Every story in scope, newest first, each with the ticker it came for. */
function stories() {
  const syms = state.newsScope === "watchlist" ? [...new Set([state.symbol, ...state.watchlist].filter(Boolean))] : [state.symbol];
  const seen = new Set();
  const out = [];
  let loading = 0;
  let errors = [];
  let source = "";
  for (const s of syms) {
    needNews(s);
    const n = state.news.get(s);
    if (!n) {
      loading++;
      continue;
    }
    if (n.err) {
      errors.push(n.err);
      continue;
    }
    source = source || n.ok.source;
    for (const h of n.ok.items) {
      const k = h.url || h.title;
      if (seen.has(k)) continue;
      seen.add(k);
      out.push({ ...h, sym: s });
    }
  }
  out.sort((a, b) => b.time - a.time);
  return { list: out, loading, errors, source, total: syms.length };
}

function dayName(t) {
  const d = new Date(t * 1000);
  const today = new Date();
  const y = new Date(today);
  y.setDate(today.getDate() - 1);
  if (d.toDateString() === today.toDateString()) return "Today";
  if (d.toDateString() === y.toDateString()) return "Yesterday";
  return d.toLocaleDateString("en-US", { weekday: "long", month: "short", day: "numeric" });
}

/** The tickers a story is about: the one it came for first. */
function tickersOf(h) {
  const rel = (h.related || []).map((r) => r.trim().toUpperCase()).filter((r) => /^[A-Z0-9.\-^=]{1,12}$/.test(r));
  return [...new Set([h.sym, ...rel])].slice(0, 6);
}

export function news(opts = {}) {
  const solo = !!opts.solo;
  const f = frame("news", "News", opts);
  f.root.classList.add(solo ? "news-solo" : "news-compact");
  const scope = el(`<div class="tabs"><button class="tab" data-s="ticker" title="← →">This ticker</button><button class="tab" data-s="watchlist" title="← →">Watchlist</button></div>`);
  scope.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setScope(b.dataset.s)));
  const search = el(`<label class="nw-search">${icon("search")}<input placeholder="Filter headlines" spellcheck="false"></label>`);
  const input = search.querySelector("input");
  input.oninput = () => {
    state.cursor.news = 0;
    paint();
  };
  input.onkeydown = (e) => {
    if (e.key === "Escape") {
      input.value = "";
      input.blur();
      paint();
    }
  };
  f.controls.append(...(solo ? [search, scope] : [scope]));
  let pub = null; // a source to show alone

  const setScope = (s) => {
    state.newsScope = s;
    state.cursor.news = 0;
    paint();
  };
  // Only the news panel on screen answers ← →.
  sub("news-scope", () => f.root.offsetParent && setScope(state.newsScope === "ticker" ? "watchlist" : "ticker"));

  const list = el(`<div class="nw-list"></div>`);
  const sources = el(`<div class="nw-sources"></div>`);
  const reader = el(`<div class="nw-reader"></div>`);
  if (solo) {
    const left = el(`<div class="nw-left"></div>`);
    left.append(sources, list);
    f.body.classList.add("nw-split");
    f.body.append(left, reader);
  } else f.body.appendChild(list);

  let shown = [];
  const paint = () => {
    scope.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.s === state.newsScope));
    const s = state.symbol;
    if (!s) return (list.innerHTML = "");
    const { list: all, loading, errors, source, total } = stories();
    f.sub.textContent = state.newsScope === "watchlist" ? `${total} tickers${source ? " · " + source : ""}` : source;
    const q = input.value.trim().toLowerCase();
    let items = all.filter((h) => !q || h.title.toLowerCase().includes(q) || h.publisher.toLowerCase().includes(q) || h.sym.toLowerCase() === q);
    // Sources, busiest first.
    if (solo) {
      const count = new Map();
      items.forEach((h) => count.set(h.publisher, (count.get(h.publisher) || 0) + 1));
      const top = [...count.entries()].sort((a, b) => b[1] - a[1]).slice(0, 8);
      if (pub && !count.has(pub)) pub = null;
      sources.innerHTML = top.length > 1
        ? `<button class="chip${pub ? " off" : ""}" data-p="">All <span class="num">${items.length}</span></button>` +
          top.map(([p, n]) => `<button class="chip${pub === p ? "" : " off"}" data-p="${fmt.esc(p)}">${fmt.esc(p)} <span class="num">${n}</span></button>`).join("")
        : "";
      sources.querySelectorAll("[data-p]").forEach((b) => (b.onclick = () => {
        pub = b.dataset.p || null;
        state.cursor.news = 0;
        paint();
      }));
      if (pub) items = items.filter((h) => h.publisher === pub);
    }
    shown = items.slice(0, solo ? 150 : 60);

    if (!shown.length) {
      list.innerHTML = loading && !all.length
        ? empty("Loading headlines…")
        : errors.length && !all.length
          ? empty(`<span class="error-text">${fmt.esc(errors[0])}</span>`)
          : empty(q || pub ? "No headlines match." : "No recent headlines.");
      if (solo) reader.innerHTML = "";
      return;
    }
    const now = Date.now() / 1000;
    let lastDay = "";
    let html = "";
    shown.forEach((h, i) => {
      const dn = dayName(h.time);
      if (dn !== lastDay) {
        lastDay = dn;
        html += `<div class="nw-day">${dn}</div>`;
      }
      const tags = tickersOf(h)
        .filter((t) => state.newsScope === "watchlist" || t !== s)
        .slice(0, solo ? 4 : 3)
        .map((t) => {
          const qq = quote(t);
          return `<span class="nw-tag" data-sym="${fmt.esc(t)}">${fmt.esc(t)}${qq ? ` <span class="num ${fmt.tone(qq.change_pct)}">${fmt.pct(qq.change_pct)}</span>` : ""}</span>`;
        })
        .join("");
      const fresh = now - h.time < 3600;
      html += `<div class="nw-item${read.has(h.url) ? " read" : ""}" data-nav data-i="${i}">
        <div class="nw-meta"><span class="nw-pub">${fmt.esc(h.publisher)}</span><span class="nw-time">${fmt.ago(h.time)}</span>${fresh ? `<span class="nw-new">new</span>` : ""}</div>
        <div class="nw-title">${fmt.esc(h.title)}</div>${tags ? `<div class="nw-tags">${tags}</div>` : ""}</div>`;
    });
    if (state.newsScope === "watchlist" && loading) html += `<div class="nw-day dim">Still loading ${loading} more…</div>`;
    const keep = list.scrollTop;
    list.innerHTML = html;
    list.scrollTop = keep;
    list.querySelectorAll(".nw-item").forEach((d) => {
      d.onclick = (e) => {
        const i = +d.dataset.i;
        const tag = e.target.closest(".nw-tag");
        if (tag) return solo ? openView("dashboard", tag.dataset.sym) : open(tag.dataset.sym);
        const again = state.cursor.news === i;
        state.cursor.news = i;
        // As its own tab, a click shows the story; a second click (or
        // Enter) opens it. On the dashboard a click opens it at once.
        if (!solo || again) openStory(shown[i]);
        else paint();
      };
      d.ondblclick = () => openStory(shown[+d.dataset.i]);
    });
    markCursor(f.root, "news");
    if (solo) paintReader();
  };

  const openStory = (h) => {
    if (!h?.url) return;
    markRead(h.url);
    call("open_link", { url: h.url }).catch(toast);
    paint();
  };

  const paintReader = () => {
    const h = shown[Math.min(state.cursor.news || 0, shown.length - 1)];
    if (!h) return (reader.innerHTML = "");
    const when = new Date(h.time * 1000);
    const tick = tickersOf(h);
    tick.forEach((t) => needChart(t, ageDays(h) <= 4 ? "5d" : "6m"));
    reader.innerHTML = `<div class="nr-meta"><span class="nw-pub">${fmt.esc(h.publisher)}</span>
        <span>${when.toLocaleDateString("en-US", { weekday: "long", month: "long", day: "numeric", year: "numeric" })}, ${when.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}</span>
        <span class="dim">${fmt.ago(h.time)}</span></div>
      <h2 class="nr-title">${fmt.esc(h.title)}</h2>
      <div class="nr-actions"><button class="btn primary" data-a="read">${icon("open")} Read the story</button>
        <button class="btn" data-a="copy">${icon("link")} Copy link</button></div>
      <div class="section-title" style="margin-top:22px">In this story</div>
      <div class="nr-ticks">${tick.map((t) => tickerCard(t, h)).join("")}</div>
      <div class="nr-note">Sontara shows headlines; the full story opens in your browser. “Since this story” compares the price when it came out with the price now.</div>`;
    reader.querySelector('[data-a="read"]').onclick = () => openStory(h);
    reader.querySelector('[data-a="copy"]').onclick = () => navigator.clipboard?.writeText(h.url).then(() => toast("Link copied.", false), () => toast("Couldn't copy the link."));
    reader.querySelectorAll(".nr-tick").forEach((c) => {
      c.onclick = () => openView("dashboard", c.dataset.sym);
      c.querySelector("[data-co]")?.addEventListener("click", (e) => {
        e.stopPropagation();
        openView("company", c.dataset.sym);
      });
    });
    fillLogos(reader);
  };

  const p = painter(paint);
  sub("news", p);
  sub("watchlist", p);
  sub("chart", () => solo && p());
  sub("symbol", p);
  sub("cursor", (id) => id === "news" && solo && paintReader());
  let lastQ = 0;
  sub("quotes", () => {
    if (Date.now() - lastQ > 3000 && f.root.offsetParent) {
      lastQ = Date.now();
      p();
    }
  });
  // Headlines go stale: ask again every few minutes while shown.
  setInterval(() => f.root.offsetParent && p(), 5 * 60e3);
  paint();
  return f.root;
}

const ageDays = (h) => (Date.now() / 1000 - h.time) / 86400;

/** A ticker in the reading pane: live price, today, and since the story. */
function tickerCard(t, h) {
  const q = quote(t);
  const range = ageDays(h) <= 4 ? "5d" : "6m";
  const cs = state.charts.get(t + "|" + range)?.data?.candles;
  let since = null;
  if (cs?.length && q) {
    const at = cs.find((c) => c.t >= h.time);
    if (at) since = (q.price / at.o - 1) * 100;
  }
  return `<div class="nr-tick" data-sym="${fmt.esc(t)}" title="Open ${fmt.esc(t)}">
    ${logoHtml(t, 30)}
    <div class="nt-id"><b>${fmt.esc(t)}</b><span>${fmt.esc(nameOf(t) || (isCrypto(t) ? "Crypto" : ""))}</span></div>
    <div class="nt-n"><span class="dim">Price</span><b class="num">${q ? fmt.price(q.price, t) : "—"}</b></div>
    <div class="nt-n"><span class="dim">Today</span><b class="num ${q ? fmt.tone(q.change_pct) : ""}">${q ? fmt.pct(q.change_pct) : "—"}</b></div>
    <div class="nt-n"><span class="dim">Since this story</span><b class="num ${fmt.tone(since)}">${since != null ? fmt.pct(since) : "—"}</b></div>
    ${isCrypto(t) ? "" : `<button class="chip off" data-co>${icon("company")} Company</button>`}
  </div>`;
}
