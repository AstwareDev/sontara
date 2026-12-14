// The company view, laid out like the terminal app's: three pages turned
// with ← and → (or the tabs in the header).
//
//   Overview               sales and profit, margins, key numbers, how
//                          sales split, and what's next
//   Cash & shareholders    cash flow, cash and debt, buybacks and
//                          dividends, share count, a plain-words summary
//   Valuation & Wall St.   Graham's value, price to sales and to earnings
//                          against their own history, earnings against
//                          forecasts, analyst ratings, insider trades
//
// Every chart is drawn by minichart.js; hover a period for its numbers.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { fillLogos, logoHtml } from "./logo.js";
import { miniChart } from "./minichart.js";
import { markCursor } from "./nav.js";
import { isCrypto, isFx, needChart, needCompany, quote, state, sub, toast } from "./store.js";
import { el, empty, frame, painter } from "./ui.js";
import * as value from "./value.js";

const PAGES = [
  ["overview", "Overview"],
  ["cash", "Cash & shareholders"],
  ["market", "Valuation & Wall Street"],
];
const QUARTERS = 12;

const COL = {
  // The brand's categorical series, in their fixed order.
  s1: "#5a6dff",
  s2: "#c8893a",
  s3: "#8b97ff",
  up: "#34996a",
  down: "#a64a4a",
  grey: "#80858f",
};

// --------------------------------------------------------------- numbers

const day = (iso) => new Date(iso + "T00:00:00Z");
const days = (a, b) => (day(a) - day(b)) / 86400e3;

/** "Q3 FY26" (or "Q3 2026" for calendar years), as the terminal app names quarters. */
function quarterLabel(end, fyEnd) {
  const d = new Date(day(end) - 7 * 86400e3);
  const m = d.getUTCMonth() + 1;
  const year = d.getUTCFullYear();
  const after = (((m - fyEnd - 1) % 12) + 12) % 12;
  const q = Math.floor(after / 3) + 1;
  const fy = m > fyEnd ? year + 1 : year;
  return fyEnd === 12 ? `Q${q} ${fy}` : `Q${q} FY${String(fy % 100).padStart(2, "0")}`;
}
const shortLabel = (l) => {
  const [q, y = ""] = l.split(" ");
  const yy = y.replace("FY", "");
  return `${q} '${yy.length === 4 ? yy.slice(2) : yy}`;
};

/** Percent change; none when the sign flipped (growth from a loss means nothing). */
function growth(now, before) {
  if (now == null || before == null) return null;
  if (!((before > 0 && now >= 0) || (before < 0 && now < 0))) return null;
  const g = ((now - before) / Math.abs(before)) * 100;
  return isFinite(g) ? g : null;
}

function yoy(qs, i, pick) {
  const now = qs[i];
  if (!now) return null;
  for (let k = i - 1; k >= 0; k--) {
    if (Math.abs(days(now.end, qs[k].end) - 365) <= 20) return growth(pick(now), pick(qs[k]));
  }
  return null;
}

/** The last four quarters added up, when they really are a year. */
function ttm(qs, pick, back = 0) {
  const end = qs.length - back;
  if (end < 4) return null;
  const four = qs.slice(end - 4, end);
  const span = days(four[3].end, four[0].end);
  if (span < 250 || span > 300) return null;
  const vals = four.map(pick);
  return vals.some((v) => v == null) ? null : vals.reduce((a, b) => a + b, 0);
}

const margin = (p, part) => (p.revenue > 0 && part != null ? (part / p.revenue) * 100 : null);
const freeCash = (p) => (p.cash_ops == null ? null : p.cash_ops - (p.capex || 0));
const sign = (cur) => ({ USD: "$", EUR: "€", GBP: "£", JPY: "¥", CNY: "¥", INR: "₹", KRW: "₩" })[cur] || cur + " ";
const times = (x) => x.toFixed(1) + "×";
const median = (xs) => {
  const h = xs.filter((v) => v != null).sort((a, b) => a - b);
  return h.length ? h[Math.floor(h.length / 2)] : null;
};
const tidyPerson = (n) => (/[a-z]/.test(n) ? n : n.toLowerCase().replace(/\b\w/g, (c) => c.toUpperCase()));

// ------------------------------------------------------------------ view

export function company(opts) {
  const f = frame("company", "Company", opts);
  f.body.classList.add("co-body");
  const pages = el(`<div class="tabs co-pages"></div>`);
  PAGES.forEach(([k, name]) => {
    const b = el(`<button class="tab" data-p="${k}">${name}</button>`);
    b.onclick = () => turn(k);
    pages.appendChild(b);
  });
  const sec = el(`<button class="chip off" title="The company's filings on sec.gov (Ctrl O)">${icon("open")} SEC filings</button>`);
  sec.onclick = () => {
    const url = state.financials.get(state.symbol)?.ok?.filings_url;
    if (url) call("open_link", { url }).catch(toast);
  };
  f.controls.append(pages, sec);

  const turn = (k) => {
    state.companyPage = k;
    state.cursor.company = 0;
    paint();
  };
  sub("company-page", (step) => {
    if (!f.root.offsetParent) return;
    const i = PAGES.findIndex(([k]) => k === state.companyPage);
    turn(PAGES[(i + step + PAGES.length) % PAGES.length][0]);
  });

  let shown = "";
  const paint = () => {
    const s = state.symbol;
    pages.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.p === state.companyPage));
    if (!s) return (f.body.innerHTML = "");
    if (isCrypto(s)) {
      pages.style.display = sec.style.display = "none";
      f.sub.textContent = "";
      return (f.body.innerHTML = empty(`Company numbers are for stocks. <b>${fmt.esc(s)}</b> is a coin.`));
    }
    if (isFx(s)) {
      pages.style.display = sec.style.display = "none";
      f.sub.textContent = "";
      return (f.body.innerHTML = empty(`Company numbers are for stocks. <b>${fmt.esc(s)}</b> is ${fmt.isMetal(s) ? "a metal" : "a currency"}.`));
    }
    pages.style.display = sec.style.display = "";
    needCompany(s);
    value.need(s);
    const fin = state.financials.get(s);
    if (!fin) return (f.body.innerHTML = empty("Reading the company's reports from SEC EDGAR…"));
    if (fin.err) return (f.body.innerHTML = empty(`<span class="error-text">${fmt.esc(fin.err)}</span>`));
    const F = fin.ok;
    if (!F.quarters.length) return (f.body.innerHTML = empty("No quarterly reports found for this company."));
    f.sub.textContent = F.name;
    if (state.companyPage === "market") needChart(s, "5y");

    // Keep the scroll position when only numbers change.
    const key = s + "|" + state.companyPage;
    const scroll = shown === key ? f.body.scrollTop : 0;
    shown = key;
    const ctx = { s, F, br: state.breakdown.get(s)?.ok, q: quote(s) };
    const page = state.companyPage === "cash" ? cashPage(ctx) : state.companyPage === "market" ? marketPage(ctx) : overview(ctx);
    f.body.replaceChildren(head(ctx), page);
    f.body.scrollTop = scroll;
    f.body.querySelectorAll("[data-url]").forEach((d) => {
      d.onclick = (e) => {
        e.stopPropagation();
        state.cursor.company = [...f.body.querySelectorAll("[data-nav]")].indexOf(d.closest("[data-nav]") || d);
        call("open_link", { url: d.dataset.url }).catch(toast);
      };
    });
    f.body.querySelectorAll("[data-go]").forEach((d) => (d.onclick = () => turn(d.dataset.go)));
    value.bind(f.body, s, paint);
    fillLogos(f.body);
    markCursor(f.root, "company");
  };
  const p = painter(paint);
  sub("company", p);
  sub("symbol", p);
  sub("stats", p);
  sub("chart", () => state.companyPage === "market" && p());
  // Live prices move the market value and the ratios, so redraw now and then.
  let lastQ = 0;
  sub("quotes", () => {
    if (Date.now() - lastQ > 5000 && f.root.offsetParent) {
      lastQ = Date.now();
      p();
    }
  });
  paint();
  return f.root;
}

/** Name, logo, live price, market value and when results are next. */
function head({ s, F, q }) {
  const mcap = F.shares && q && F.currency === "USD" ? F.shares[0] * q.price : null;
  const fy = new Date(2000, F.fy_end_month - 1, 1).toLocaleDateString("en-US", { month: "long" });
  let next = "";
  const nr = F.next_report;
  if (nr?.Scheduled) {
    const d = Math.round(days(nr.Scheduled.date, new Date().toISOString().slice(0, 10)));
    next = `<div class="co-fact"><span>Next results</span><b>${fmt.date(nr.Scheduled.date)}</b><em>${d >= 0 ? `in ${d} days` : ""}</em></div>`;
  } else if (nr?.Expected) {
    next = `<div class="co-fact"><span>Next results</span><b>around ${fmt.date(nr.Expected)}</b><em>a year after last year's</em></div>`;
  }
  const m = value.model(s);
  return el(`<div class="co-top">
    <div class="co-id">${logoHtml(s, 44)}<div><div class="co-name">${fmt.esc(F.name)}</div>
      <div class="co-meta">${fmt.esc(s)} · reports in ${fmt.esc(F.currency)} · fiscal year ends in ${fy}</div></div></div>
    <div class="co-facts">
      <div class="co-fact"><span>Price</span><b class="num">${q ? fmt.price(q.price, s) : "—"}</b><em class="${q ? fmt.tone(q.change_pct) : ""}">${q ? fmt.pct(q.change_pct) + " today" : ""}</em></div>
      <div class="co-fact"><span>Market value</span><b class="num">${mcap ? fmt.money(mcap) : "—"}</b><em>${F.shares ? fmt.size(F.shares[0]) + " shares" : ""}</em></div>
      <div class="co-fact go" data-go="market" title="How it is worked out"><span>${icon("value")} Graham value</span><b class="num accent">${m.value ? fmt.price(m.value) : "—"}</b><em class="${m.gap == null ? "" : m.gap > 0 ? "down" : "up"}">${m.gap == null ? "" : m.gap > 0 ? `price ${m.gap.toFixed(0)}% above` : `price ${(-m.gap).toFixed(0)}% below`}</em></div>
      ${next}
    </div></div>`);
}

/** A titled box in the page's grid. */
function box(title, note, body, cls = "") {
  const b = el(`<div class="co-box ${cls}"><div class="co-box-head"><span class="co-box-title">${title}</span><span class="co-box-note">${note || ""}</span></div></div>`);
  if (typeof body === "string") b.insertAdjacentHTML("beforeend", body);
  else if (body) b.appendChild(body);
  return b;
}

function recent(F) {
  const from = Math.max(0, F.quarters.length - QUARTERS);
  return F.quarters.map((p, i) => [i, p]).slice(from);
}

function grid(...boxes) {
  const g = el(`<div class="co-grid"></div>`);
  g.append(...boxes.filter(Boolean));
  return g;
}

// -------------------------------------------------------------- overview

function overview({ s, F, br, q }) {
  const qs = F.quarters;
  const rq = recent(F);
  const labels = rq.map(([, p]) => shortLabel(quarterLabel(p.end, F.fy_end_month)));
  const money = (v) => fmt.money(v, F.currency);
  const sales = miniChart({
    kind: "bars",
    labels,
    fmt: money,
    series: [
      { name: "Sales", color: COL.s1, values: rq.map(([, p]) => p.revenue) },
      { name: "Profit", color: COL.up, values: rq.map(([, p]) => p.net) },
    ],
    above: { name: "Sales on a year before", values: rq.map(([i]) => yoy(qs, i, (p) => p.revenue)) },
  });
  const margins = miniChart({
    kind: "lines",
    labels,
    fmt: (v) => v.toFixed(0) + "%",
    series: [
      { name: "Gross", color: COL.s1, values: rq.map(([, p]) => margin(p, p.gross)) },
      { name: "Operating", color: COL.s3, values: rq.map(([, p]) => margin(p, p.operating)) },
      { name: "Net", color: COL.up, values: rq.map(([, p]) => margin(p, p.net)) },
    ],
  });

  // Key numbers.
  const last = qs[qs.length - 1];
  const lab = quarterLabel(last.end, F.fy_end_month);
  const chg = (g, what = "in a year") => (g == null ? "" : `<span class="${fmt.tone(g)}">${fmt.pct(g)}</span> <span class="dim">${what}</span>`);
  const rows = [];
  rows.push([`Sales, ${lab}`, money(last.revenue), chg(yoy(qs, qs.length - 1, (p) => p.revenue))]);
  const rev = ttm(qs, (p) => p.revenue);
  rows.push(["Sales, 12 months", money(rev), chg(growth(rev, ttm(qs, (p) => p.revenue, 4)))]);
  const net = ttm(qs, (p) => p.net);
  rows.push(["Profit, 12 months", money(net), rev && net != null ? `<span class="dim">${((net / rev) * 100).toFixed(1)}% of sales</span>` : ""]);
  rows.push(["Earnings per share", last.eps != null ? sign(F.currency) + last.eps.toFixed(2) : "—", chg(yoy(qs, qs.length - 1, (p) => p.eps))]);
  const rnd = ttm(qs, (p) => p.rnd);
  if (rnd != null) rows.push(["R&D, 12 months", money(rnd), rev ? `<span class="dim">${((rnd / rev) * 100).toFixed(1)}% of sales</span>` : ""]);
  rows.push(["Free cash, 12 months", money(ttm(qs, freeCash)), ""]);
  if (F.currency === "USD" && F.shares && q) {
    const cap = q.price * F.shares[0];
    rows.push(["Market value", fmt.money(cap), `<span class="dim">${fmt.size(F.shares[0])} shares × ${q.live ? "live" : "last"} price</span>`]);
    rows.push(["Price to sales", rev > 0 ? times(cap / rev) : "—", `<span class="dim">to earnings</span> ${net > 0 ? times(cap / net) : "— (no profit)"}`]);
  } else if (F.currency !== "USD") {
    rows.push(["Market value", "—", `<span class="dim">reports in ${fmt.esc(F.currency)}; ratios left out</span>`]);
  }
  const numbers = `<div class="co-kv">${rows.map(([k, v, x]) => `<span class="k">${k}</span><span class="v num">${v}</span><span class="x">${x}</span>`).join("")}</div>`;

  // How sales split.
  let split = "";
  if (br?.groups?.length) {
    const g = br.groups[0];
    const max = Math.max(...g.slices.map((x) => x.value));
    const total = g.total || g.slices.reduce((a, x) => a + x.value, 0);
    split = g.slices
      .slice(0, 8)
      .map((x) => {
        const gr = growth(x.value, x.prior);
        return `<div class="co-slice"><div class="sl-top"><span>${fmt.esc(x.name)}</span><span class="num">${money(x.value)} <span class="dim">${((x.value / total) * 100).toFixed(0)}%</span></span><span class="num ${fmt.tone(gr)}">${gr != null ? fmt.pct(gr) : ""}</span></div>
          <div class="sl-bar"><i style="width:${((x.value / max) * 100).toFixed(1)}%"></i></div></div>`;
      })
      .join("");
    if (br.groups[1]) split += `<div class="co-sub">${fmt.esc(br.groups[1].title)}: ${br.groups[1].slices.slice(0, 5).map((x) => `${fmt.esc(x.name)} <span class="num">${money(x.value)}</span>`).join(" · ")}</div>`;
  } else {
    split = `<div class="dim">${state.breakdown.get(s)?.err ? fmt.esc(state.breakdown.get(s).err) : "Reading the latest annual report…"}</div>`;
  }
  const splitNote = br?.groups?.length ? `${fmt.esc(br.groups[0].title.toLowerCase())} · ${fmt.esc(br.form)} filed ${fmt.date(br.filed)}` : "";

  return grid(
    box("Sales and profit by quarter", "hover a quarter for its numbers", sales, "wide tall"),
    box("Key numbers", `${lab} and the last 12 months`, numbers),
    box("Margins", "of every 100 in sales, kept as profit", margins, "wide"),
    box("How sales split", splitNote, split),
    box("What's next", "", feed(F, br), "full"),
  );
}

/** Next results, the company's outlook, what it announced, recent filings. */
function feed(F, br) {
  let h = "";
  if (F.next_report?.Scheduled) {
    const e = F.next_report.Scheduled;
    const when = { bmo: " before the open", amc: " after the close", dmh: " during the day" }[e.hour] || "";
    h += `<div class="co-next"><span class="dim">Next results</span> <b>${fmt.date(e.date)}</b>${when}`;
    if (e.revenue != null) h += ` · analysts expect sales of <b class="num">${fmt.money(e.revenue, F.currency)}</b>`;
    if (e.eps != null) h += ` and EPS of <b class="num">${sign(F.currency)}${e.eps.toFixed(2)}</b>`;
    h += `</div>`;
  }
  if (F.surprises?.length) {
    h += `<div class="co-next"><span class="dim">Earnings against forecasts</span> ${F.surprises
      .slice(-4)
      .map((x) => {
        const d = growth(x.actual, x.estimate) ?? x.actual - x.estimate;
        return `<span class="${x.actual >= x.estimate ? "up" : "down"} num">${x.actual >= x.estimate ? "▲" : "▼"}${d >= 0 ? "+" : ""}${d.toFixed(0)}%</span>`;
      })
      .join(" ")}</div>`;
  }
  const items = (list, quoteIt) =>
    list
      .slice(0, 5)
      .map((x) => `<div class="co-item" data-nav data-url="${fmt.esc(x.url)}"><div class="t">${quoteIt ? "“" + fmt.esc(x.text) + "”" : fmt.esc(x.text)}</div><div class="m">${fmt.esc(x.source)} ${icon("open")}</div></div>`)
      .join("");
  const col = (title, body) => `<div class="co-feed-col"><div class="co-feed-title">${title}</div>${body}</div>`;
  let cols = "";
  cols += col("Outlook · the company's own words", br?.outlook?.length ? items(br.outlook, true) : `<div class="dim">${br ? "The latest earnings release gives no figures for the months ahead (many companies only do so on the call)." : "Reading the latest release…"}</div>`);
  cols += col("Products and plans", br?.highlights?.length ? items(br.highlights, false) : `<div class="dim">${br ? "No launches or plans in the latest release." : ""}</div>`);
  cols += col(
    "Recent filings",
    F.events?.length
      ? F.events
          .slice(0, 8)
          .map((e) => `<div class="co-item filing" data-nav data-url="${fmt.esc(e.url)}"><span class="num dim">${fmt.date(e.date)}</span><span class="t">${fmt.esc(e.what)}</span><span class="m">${fmt.esc(e.form)} ${icon("open")}</span></div>`)
          .join("")
      : `<div class="dim">No recent filings.</div>`,
  );
  h += `<div class="co-feed">${cols}</div>`;
  const notes = [...(F.notes || []), ...(br?.notes || [])];
  if (notes.length) h += `<div class="co-notes">${notes.map(fmt.esc).join(" ")}</div>`;
  return h;
}

// ------------------------------------------------------------------ cash

function cashPage({ F }) {
  const qs = F.quarters;
  const rq = recent(F);
  const labels = rq.map(([, p]) => shortLabel(quarterLabel(p.end, F.fy_end_month)));
  const money = (v) => fmt.money(v, F.currency);
  const flow = miniChart({
    kind: "bars",
    labels,
    fmt: money,
    series: [
      { name: "From operations", color: COL.s1, values: rq.map(([, p]) => p.cash_ops) },
      { name: "Free cash", color: COL.up, values: rq.map(([, p]) => freeCash(p)) },
    ],
  });
  const balance = miniChart({
    kind: "lines",
    labels,
    fmt: money,
    series: [
      { name: "Cash", color: COL.up, values: rq.map(([, p]) => p.cash) },
      { name: "Debt", color: COL.down, values: rq.map(([, p]) => p.debt) },
    ],
  });
  const paid = miniChart({
    kind: "bars",
    labels,
    fmt: money,
    series: [
      { name: "Buybacks", color: COL.s1, values: rq.map(([, p]) => p.buybacks) },
      { name: "Dividends", color: COL.s2, values: rq.map(([, p]) => p.dividends) },
    ],
  });
  const shares = miniChart({
    kind: "lines",
    labels,
    fmt: (v) => fmt.size(v),
    series: [{ name: "Diluted shares", color: COL.s3, values: rq.map(([, p]) => p.shares) }],
    above: { name: "On a year before", values: rq.map(([i]) => yoy(qs, i, (p) => p.shares)), downGood: true },
  });

  // In plain words.
  const last = qs[qs.length - 1];
  const say = [];
  const sales = ttm(qs, (p) => p.revenue);
  const free = ttm(qs, freeCash);
  if (free != null) {
    const m = sales > 0 ? (free / sales) * 100 : null;
    say.push(["Free cash", money(free), fmt.tone(free), free > 0 && m != null ? `Kept ${Math.round(m)} of every 100 in sales as cash after paying for buildings and equipment.` : "Spent more cash than the business brought in."]);
  }
  if (last.cash != null && last.debt != null) {
    const n = last.cash - last.debt;
    say.push([n >= 0 ? "Net cash" : "Net debt", money(Math.abs(n)), fmt.tone(n), n >= 0 ? `Holds ${money(last.cash)} in cash and investments, more than its ${money(last.debt)} of debt.` : `Owes ${money(last.debt)} in debt against ${money(last.cash)} of cash and investments.`]);
  } else if (last.cash != null) {
    say.push(["Cash", money(last.cash), "", "Cash and short-term investments; no debt reported."]);
  }
  const bb = ttm(qs, (p) => p.buybacks || 0);
  const dv = ttm(qs, (p) => p.dividends || 0);
  const out = (bb || 0) + (dv || 0);
  if (out > 0) {
    let t = bb && dv ? `${money(bb)} buying back shares and ${money(dv)} in dividends.` : bb ? `${money(bb)} buying back its own shares.` : `${money(dv)} in dividends.`;
    if (free > 0) t += ` That is ${((out / free) * 100).toFixed(0)}% of its free cash.`;
    say.push(["Paid out", money(out), "accent", t]);
  } else say.push(["Paid out", "nothing", "dim", "No buybacks or dividends in the last year."]);
  const sg = yoy(qs, qs.length - 1, (p) => p.shares);
  if (sg != null) {
    say.push(["Share count", fmt.pct(sg), sg > 0.5 ? "down" : sg < -0.5 ? "up" : "", sg > 0.5 ? "More shares than a year ago, so each share owns a little less of the company (often stock pay for staff)." : sg < -0.5 ? "Fewer shares than a year ago, so each share owns a little more of the company." : "About the same number of shares as a year ago."]);
  }
  const words = say.map(([k, v, c, t]) => `<div class="co-say"><div class="sk">${k}</div><div class="sv num ${c}">${v}</div><div class="st">${t}</div></div>`).join("");

  return grid(
    box("Cash flow by quarter", "cash the business brought in, and what was left after investment", flow, "wide tall"),
    box("In plain words", "the last 12 months", words),
    box("Cash and debt", "at each quarter's end", balance, "wide"),
    box("Share count", "fewer shares is better for each holder", shares),
    box("Paid to shareholders", "buybacks and dividends by quarter", paid, "full"),
  );
}

// ---------------------------------------------------------------- market

/** Price to sales and to earnings at each quarter's end, then now. */
function valuation(s, F, q) {
  const v = { labels: [], ps: [], pe: [] };
  if (F.currency !== "USD") return v;
  const hist = state.charts.get(s + "|5y")?.data?.candles;
  if (!hist?.length) return v;
  const closeOn = (iso) => {
    const t = day(iso).getTime() / 1000 + 86399;
    let lo = 0;
    let hi = hist.length;
    while (lo < hi) {
      const mid = (lo + hi) >> 1;
      if (hist[mid].t <= t) lo = mid + 1;
      else hi = mid;
    }
    const c = hist[lo - 1];
    return c && t - c.t < 14 * 86400 ? c.c : null;
  };
  const qs = F.quarters;
  const ttmAt = (i, pick) => {
    if (i < 3) return null;
    const vals = qs.slice(i - 3, i + 1).map(pick);
    return vals.some((x) => x == null) ? null : vals.reduce((a, b) => a + b, 0);
  };
  const ratio = (cap, den) => (cap != null && den > 0 ? cap / den : null);
  for (const [i, p] of recent(F)) {
    const c = closeOn(p.end);
    const cap = c != null && p.shares ? c * p.shares : null;
    v.labels.push(shortLabel(quarterLabel(p.end, F.fy_end_month)));
    v.ps.push(ratio(cap, ttmAt(i, (x) => x.revenue)));
    v.pe.push(ratio(cap, ttmAt(i, (x) => x.net)));
  }
  const shares = F.shares?.[0] ?? qs[qs.length - 1]?.shares;
  if (q && shares) {
    const cap = q.price * shares;
    v.labels.push("now");
    v.ps.push(ratio(cap, ttm(qs, (x) => x.revenue)));
    v.pe.push(ratio(cap, ttm(qs, (x) => x.net)));
  }
  return v;
}

function marketPage({ s, F, q }) {
  const v = valuation(s, F, q);
  const hasHist = v.ps.filter((x) => x != null).length >= 2;
  const past = (xs) => median(xs.slice(0, -1));
  const psMed = past(v.ps);
  const peMed = past(v.pe);
  const loading = state.charts.get(s + "|5y");
  const why = loading?.err ? `Couldn't load price history: ${fmt.esc(loading.err)}` : F.currency !== "USD" ? "Reports in another currency, so the ratios are left out." : "Loading five years of prices…";
  const ps = hasHist
    ? miniChart({ kind: "lines", labels: v.labels, fmt: times, series: [{ name: "Price to sales", color: COL.s1, values: v.ps }], ref: psMed != null ? { value: psMed, label: `usual ${psMed.toFixed(1)}×` } : null })
    : `<div class="dim">${why}</div>`;
  const pe = hasHist
    ? miniChart({ kind: "lines", labels: v.labels, fmt: times, series: [{ name: "Price to earnings", color: COL.s3, values: v.pe }], ref: peMed != null ? { value: peMed, label: `usual ${peMed.toFixed(1)}×` } : null })
    : `<div class="dim">${why}</div>`;

  const eps = F.surprises?.length
    ? miniChart({
        kind: "bars",
        labels: F.surprises.map((x) => shortLabel(quarterLabel(x.period, F.fy_end_month))),
        fmt: (x) => sign(F.currency) + x.toFixed(2),
        series: [
          { name: "Forecast", color: COL.grey, values: F.surprises.map((x) => x.estimate) },
          { name: "Actual", color: COL.up, values: F.surprises.map((x) => x.actual) },
        ],
        above: { name: "Beat the forecast by", values: F.surprises.map((x) => growth(x.actual, x.estimate)) },
      })
    : `<div class="dim">Add a free Finnhub key (Settings) to see earnings against forecasts.</div>`;

  let ratings;
  const rt = F.ratings || [];
  if (rt.length) {
    const latest = rt[rt.length - 1];
    const tot = latest.strong_buy + latest.buy + latest.hold + latest.sell + latest.strong_sell;
    const chart = miniChart({
      kind: "stack",
      labels: rt.map((r) => {
        const d = new Date(r.month + "T00:00:00");
        return d.toLocaleDateString("en-US", { month: "short" }) + " '" + String(d.getFullYear()).slice(2);
      }),
      fmt: (x) => String(Math.round(x)),
      series: [
        { name: "Strong buy", color: "#3acf85", values: rt.map((r) => r.strong_buy) },
        { name: "Buy", color: "#1d9460", values: rt.map((r) => r.buy) },
        { name: "Hold", color: "#4d535e", values: rt.map((r) => r.hold) },
        { name: "Sell", color: "#c8382f", values: rt.map((r) => r.sell) },
        { name: "Strong sell", color: "#ff6b6b", values: rt.map((r) => r.strong_sell) },
      ],
    });
    ratings = box("What analysts say", `${tot} analysts, ${Math.round(((latest.strong_buy + latest.buy) / Math.max(1, tot)) * 100)}% say buy`, chart);
  } else {
    ratings = box("What analysts say", "", `<div class="dim">${F.surprises?.length ? "No analyst ratings for this company." : "Add a free Finnhub key (Settings) to see analyst ratings."}</div>`);
  }

  // Cheap or dear, against its own past.
  const judge = (name, xs) => {
    const now = xs[xs.length - 1];
    const m = past(xs);
    if (now == null || m == null || xs.slice(0, -1).filter((x) => x != null).length < 3) return "";
    const diff = (now / m - 1) * 100;
    const word = diff > 15 ? "above" : diff < -15 ? "below" : "near";
    return `<div class="co-say"><div class="sk">${name}</div><div class="sv num">${times(now)}</div><div class="st ${word === "near" ? "" : word === "above" ? "down" : "up"}">${word} its usual ${times(m)}</div></div>`;
  };
  let dear = judge("Price to sales", v.ps) + judge("Price to earnings", v.pe);
  if (!dear) dear = `<div class="dim">Needs a live price and a few years of reports.</div>`;
  dear += `<div class="co-notes">Usual is the median over the last three years. Peers, price targets and fund ownership need paid data, so they're left out.</div>`;

  // Insider trades.
  let ins;
  if (F.insiders?.length) {
    let bought = 0;
    let sold = 0;
    for (const x of F.insiders) {
      if (x.price == null) continue;
      const val = x.shares * x.price;
      if (val > 0) bought += val;
      else sold -= val;
    }
    ins = `<div class="co-ins-sum"><span class="dim">bought</span> <b class="num up">${fmt.money(bought, F.currency)}</b> <span class="dim" style="margin-left:14px">sold</span> <b class="num down">${fmt.money(sold, F.currency)}</b></div>
      <div class="co-notes" style="margin:4px 0 8px">Sales are often pre-planned or for taxes; buys with their own money say more.</div>
      ${F.insiders.slice(0, 14).map((x) => `<div class="co-ins"><span class="num dim">${fmt.date(x.date)}</span><span>${fmt.esc(tidyPerson(x.name))}</span><span class="${x.shares > 0 ? "up" : "down"}">${x.shares > 0 ? "bought" : "sold"}</span><span class="num ${x.shares > 0 ? "up" : "down"}">${x.price != null ? fmt.money(Math.abs(x.shares * x.price), F.currency) : fmt.size(Math.abs(x.shares)) + " sh"}</span></div>`).join("")}`;
  } else {
    ins = `<div class="dim">${F.surprises?.length || F.ratings?.length ? "No open-market buys or sales by insiders in six months." : "Add a free Finnhub key (Settings) to see insider trades."}</div>`;
  }

  const g = grid(
    box("Price to sales, against its own history", "quarter ends, then now", ps, "wide"),
    box("Cheap or dear?", "against its own past", dear),
    box("Price to earnings", "quarter ends, then now", pe, "wide"),
    ratings,
    box("Earnings per share against forecasts", "", eps, "wide"),
    box("Insider trades", "last 6 months", ins),
  );
  const wrap = el(`<div></div>`);
  wrap.insertAdjacentHTML("beforeend", value.card(s));
  wrap.appendChild(g);
  return wrap;
}

