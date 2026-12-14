// The macro view, as in the terminal app: how economies are doing, country
// by country.
//
//   Growth · Prices · Jobs · Income · Debt · Balance   yearly figures for
//                    about 190 economies (the World Bank for the backend's 36,
//                    the World Bank for the rest, macro-extra.js): the
//                    world map shaded by the figure, a ranked list, and a card
//                    for the picked country
//   Europe           consumer prices month by month in every European country
//                    (Eurostat), beside the euro area's own series
//   Armenia          Armstat's monthly prices and activity, and Armenia next
//                    to its neighbours
//   Energy           oil, which has its own maps: the last stop on the strip
//
// ↑ ↓ pick a country (or click the map or a row); ← → walk the pages, on
// into the oil maps.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { setView, sub, toast } from "./store.js";
import { el, empty, frame } from "./ui.js";
import { fit, mix, parseWorld, projector } from "./oil.js";
import { extraNations, mergeNations } from "./macro-extra.js";

const esc = fmt.esc;
const GAUGES = ["growth", "inflation", "jobs", "income", "debt", "balance"];
const PAGES = [...GAUGES, "compare", "europe", "armenia"];
const NAME = { growth: "Growth", inflation: "Prices", jobs: "Jobs", income: "Income", debt: "Debt", balance: "Balance", compare: "Compare", europe: "Europe", armenia: "Armenia" };
const LONG = { growth: "Growth", inflation: "Inflation", jobs: "Unemployment", income: "Income per person", debt: "Public debt", balance: "Current account" };
const UNIT = { growth: "%", inflation: "%", jobs: "%", income: "US$", debt: "% of GDP", balance: "% of GDP" };
const ABOUT = {
  growth: "How much more an economy produced than the year before, after prices (real GDP).",
  inflation: "How much consumer prices rose over the year. Central banks mostly aim for about 2%.",
  jobs: "Share of people who want work and can't find it.",
  income: "What the economy produces per person, in current US dollars.",
  debt: "What the central government owes, as a share of a year's output.",
  balance: "What a country earns from the world minus what it pays out. Below zero, it borrows from abroad.",
  compare: "Put two figures side by side: every country is a dot. Or see all six figures for every country in one grid.",
  europe: "How much more consumer prices cost than a year ago, in every European country (Eurostat HICP).",
  armenia: "Monthly prices and activity from Armstat, and the World Bank's yearly figures beside Armenia's neighbours.",
};
const NEIGHBOURS = ["AM", "GE", "AZ", "TR", "IR", "RU"];
const CREDITS = "World Bank (CC BY 4.0) · Eurostat · ArmStatBank (National Statistical Committee of Armenia) · Flags: flag-icons (MIT)";
// Flat block colours, as the Congress portfolio blocks: muted green, graphite, muted red.
const GOOD = "#2f8a5f";
const BAD = "#a64a4a";
const MID = "#3d4452";
const SIGNAL = "#5a6dff";
const VIEWS = {
  world: { west: -170, east: 190, south: -56, north: 78 },
  europe: { west: -24, east: 42, south: 34, north: 70.5 },
};
const svgNs = "http://www.w3.org/2000/svg";

// ------------------------------------------------------------------ words

const num = (v, unit) => {
  if (v == null) return "–";
  if (unit === "US$") return Math.round(v).toLocaleString("en-US").replace(/,/g, " ");
  return (v < -0.049 ? "−" : "") + Math.abs(v).toFixed(1);
};
const show = (v, unit) => (v == null ? "–" : unit === "US$" ? `$${num(v, unit)}` : `${num(v, unit)}%`);
const signed = (d) => (d > 0.049 ? `+${d.toFixed(1)}` : d < -0.049 ? `−${Math.abs(d).toFixed(1)}` : "0.0");
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
function when(p) {
  const m = /^(\d{4})-(\d{2})$/.exec(p);
  if (m) return `${MONTHS[Number(m[2]) - 1]} ${m[1]}`;
  const q = /^(\d{4})-Q(\d)$/.exec(p);
  return q ? `Q${q[2]} ${q[1]}` : p;
}
const last = (s) => s?.points[s.points.length - 1];
const before = (s) => s?.points[s.points.length - 2];

/** One sentence on what the latest figure says. */
function reading(g, name, s) {
  const p = last(s);
  if (!p) return "";
  const q = before(s);
  const v = show(p.value, UNIT[g] === "US$" ? "US$" : "%");
  const w = when(p.period);
  let text = {
    growth: `${name}'s economy grew ${v} in ${w}`,
    inflation: p.value < 0 ? `Prices in ${name} fell ${show(-p.value, "%")} in ${w}` : `Prices in ${name} rose ${v} in ${w}`,
    jobs: `${v} of ${name}'s workforce had no job in ${w}`,
    income: `${name} produced ${v} per person in ${w}`,
    debt: `${name}'s government owed ${v} of a year's output in ${w}`,
    balance: `${name}'s current account stood at ${v} of output in ${w}`,
  }[g];
  if (q) {
    const d = p.value - q.value;
    if (Math.abs(d) < 0.05) text += `, the same as ${when(q.period)}`;
    else if (g === "income") text += `, ${d > 0 ? "up" : "down"} $${num(Math.abs(d), "US$")} on the year before`;
    else text += `, ${Math.abs(d).toFixed(1)} points ${d > 0 ? "higher" : "lower"} than ${when(q.period)}`;
  }
  return text + "." + (g === "inflation" ? " Central banks mostly aim for about 2%." : "");
}

// ------------------------------------------------------------------ colour

function rankOf(all, v) {
  const lo = Math.min(...all);
  const hi = Math.max(...all);
  return hi > lo ? Math.max(0, Math.min(1, (v - lo) / (hi - lo))) : 0.5;
}
const mix3 = (a, b, c, x) => (x < 0.5 ? mix(a, b, x * 2) : mix(b, c, (x - 0.5) * 2));
/** Good news green, bad news red, in between grey. Prices are best near 2%. */
function tone(g, v, all) {
  const x = rankOf(all, v);
  switch (g) {
    case "growth": case "balance": return mix3(BAD, MID, GOOD, x);
    case "jobs": case "debt": return mix3(BAD, MID, GOOD, 1 - x);
    case "inflation": case "europe": return mix3(GOOD, MID, BAD, Math.max(0, Math.min(1, Math.abs(v - 2) / 8)));
    default: return mix("#3d4452", "#2b3ff0", 0.15 + 0.85 * x);
  }
}

// ------------------------------------------------------------------- data

let world = null;
let worldAsked = false;
let report = null; // { ok } or { err }
let askedAt = 0;
let base = null; // what the backend sent
let more = null; // every other country (macro-extra.js)
const build = () => {
  if (base) report = { ok: mergeNations(base, more) };
  else if (more?.nations?.length) report = { ok: mergeNations({ nations: [], euro: [], places: [], armenia: [], problems: [] }, more) };
};

function need(repaint) {
  if (!worldAsked) {
    worldAsked = true;
    call("world_map").then((t) => { world = parseWorld(t); repaint(); }).catch(toast);
  }
  const wait = report?.ok ? 3600e3 : 30e3;
  if (Date.now() - askedAt > wait) {
    askedAt = Date.now();
    extraNations()
      .then((m) => { more = m; build(); })
      .catch(() => {})
      .finally(repaint);
    call("economy")
      .then((r) => { base = r; build(); })
      .catch((e) => {
        build();
        if (!report?.ok) report = { err: String(e?.message ?? e) };
      })
      .finally(repaint);
  }
}

const nation = (r, code) => r.nations.find((n) => n.code === code);
const getSeries = (n, g) => n?.series.find(([k, s]) => k === g && s.points.length)?.[1];
const place = (r, code) => r.places.find((p) => p.code === code);
const latest = (r, g, code) => last(getSeries(nation(r, code), g))?.value ?? null;

function ranked(r, page) {
  if (page === "compare") page = "income";
  if (page === "europe") return r.places.filter((p) => last(p.series)).sort((a, b) => last(b.series).value - last(a.series).value || a.code.localeCompare(b.code)).map((p) => p.code);
  if (page === "armenia") return NEIGHBOURS.filter((c) => nation(r, c));
  return r.nations.filter((n) => getSeries(n, page)).sort((a, b) => latest(r, page, b.code) - latest(r, page, a.code) || a.code.localeCompare(b.code)).map((n) => n.code);
}
const figureOf = (r, page, code) => ((page = page === "compare" ? "income" : page), page === "europe" ? last(place(r, code)?.series)?.value ?? null : latest(r, page, code));
const spreadOf = (r, page) => ranked(r, page).map((c) => figureOf(r, page, c)).filter((v) => v != null);
const seriesOf = (r, page, code) => (page === "europe" ? place(r, code)?.series : getSeries(nation(r, code), page));
const nameOf = (r, code) => nation(r, code)?.name || place(r, code)?.name || world?.find((s) => s.code === code)?.name || code;
const median = (xs) => {
  const v = [...xs].sort((a, b) => a - b);
  return v.length ? (v.length % 2 ? v[(v.length - 1) / 2] : (v[v.length / 2 - 1] + v[v.length / 2]) / 2) : null;
};

const flag = (code, cls = "flag") =>
  /^[A-Z]{2}$/.test(code || "") && world?.some((s) => s.code === code)
    ? `<img class="${cls}" src="assets/flags/${code.toLowerCase()}.svg" alt="" draggable="false">`
    : "";

// ------------------------------------------------------------------ charts

/** A thin line with a flat 8% fill, its last value labelled at the end, and the first and last periods under it. */
function chart(s, { col = SIGNAL, w = 320, h = 90, axis = true, zero = true } = {}) {
  const pts = s?.points || [];
  if (pts.length < 2) return "";
  const vals = pts.map((p) => p.value);
  const lo = Math.min(...vals);
  const hi = Math.max(...vals);
  const span = hi - lo || 1;
  const y = (v) => h - 4 - ((v - lo) / span) * (h - 8);
  const xy = vals.map((v, i) => [(i / (vals.length - 1)) * w, y(v)]);
  const line = xy.map(([x, yy], i) => `${i ? "L" : "M"}${x.toFixed(1)},${yy.toFixed(1)}`).join("");
  const zeroLine = zero && lo < 0 && hi > 0 ? `<line x1="0" x2="${w}" y1="${y(0)}" y2="${y(0)}" stroke="#2a2e37" stroke-width="1" vector-effect="non-scaling-stroke"/>` : "";
  const end = vals[vals.length - 1];
  const ey = (xy[xy.length - 1][1] / h) * 100;
  return `<div class="mac-cw"><svg class="mac-chart" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none">
    ${zeroLine}<path d="${line}L${w},${h}L0,${h}Z" fill="${col}" fill-opacity=".08"/><path d="${line}" fill="none" stroke="${col}" stroke-width="1.25" vector-effect="non-scaling-stroke"/></svg>
    <i class="mac-dot" style="top:${ey}%;background:${col}"></i><b class="mac-end num" style="top:${ey}%">${esc(show(end, s.unit === "US$" ? "US$" : "%"))}</b></div>
    ${axis ? `<div class="mac-axis num"><span>${esc(when(pts[0].period))}</span><span>${num(lo, s.unit)} to ${num(hi, s.unit)}</span><span>${esc(when(pts[pts.length - 1].period))}</span></div>` : ""}`;
}

/** A tiny line for a row. */
function mini(s, col = "#5d6471", w = 70, h = 18) {
  const pts = s?.points || [];
  if (pts.length < 2) return "";
  const vals = pts.map((p) => p.value);
  const lo = Math.min(...vals);
  const span = Math.max(...vals) - lo || 1;
  const d = vals.map((v, i) => `${i ? "L" : "M"}${((i / (vals.length - 1)) * w).toFixed(1)},${(h - 2 - ((v - lo) / span) * (h - 4)).toFixed(1)}`).join("");
  return `<svg class="mac-mini" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><path d="${d}" fill="none" stroke="${col}" stroke-width="1" vector-effect="non-scaling-stroke"/></svg>`;
}

// ------------------------------------------------------------------ panel

export function macro(opts) {
  const f = frame("macro", "Macro", opts);
  f.body.classList.add("mac-body");
  const strip = el(`<div class="tabs">${PAGES.map((p) => `<button class="tab" data-p="${p}">${NAME[p]}</button>`).join("")}<button class="tab energy" data-p="energy">Energy ›</button></div>`);
  strip.querySelectorAll(".tab").forEach((b) => (b.onclick = () => go(b.dataset.p)));
  f.controls.append(strip);
  f.body.innerHTML = `
    <div class="mac-head"></div>
    <div class="mac-map"><svg class="mac-svg"></svg><div class="oil-tip"></div></div>
    <div class="mac-list"></div>
    <aside class="mac-side"></aside>
    <div class="mac-foot"></div>`;
  const head = f.body.querySelector(".mac-head");
  const mapBox = f.body.querySelector(".mac-map");
  const svg = f.body.querySelector(".mac-svg");
  const tip = f.body.querySelector(".oil-tip");
  const list = f.body.querySelector(".mac-list");
  const side = f.body.querySelector(".mac-side");
  const foot = f.body.querySelector(".mac-foot");

  const saved = localStorage.getItem("sontara.macro.page");
  let page = PAGES.includes(saved) ? saved : "growth";
  const chosen = {};

  const setPage = (p) => {
    if (p === "energy") { localStorage.setItem("sontara.oil.scope", "europe"); return setView("oil"); }
    page = PAGES.includes(p) ? p : "growth";
    localStorage.setItem("sontara.macro.page", page);
    paint(true);
  };
  function go(p) { setPage(p); }
  const pick = (code) => {
    if (!report?.ok) return;
    chosen[page] = code;
    paint(false);
  };
  sub("macro-move", (step) => {
    if (!f.root.offsetParent || !report?.ok) return;
    const l = ranked(report.ok, page);
    const i = Math.max(0, l.indexOf(chosen[page]));
    chosen[page] = l[Math.max(0, Math.min(l.length - 1, i + step))];
    paint(false);
  });
  // A page from the command bar ("inflation", "armenia"…), or a step (±1)
  // from the arrow keys. Past the last page is the oil maps.
  sub("macro-page", (to) => {
    if (!f.root.offsetParent) return;
    if (typeof to === "string") return setPage(to);
    const i = PAGES.indexOf(page) + (to || 1);
    if (i >= PAGES.length) { localStorage.setItem("sontara.oil.scope", "europe"); return setView("oil"); }
    if (i < 0) { localStorage.setItem("sontara.oil.scope", "ground"); return setView("oil"); }
    setPage(PAGES[i]);
  });

  let mapKey = "";
  const paint = (rebuild) => {
    strip.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.p === page));
    need(() => paint(true));
    const body = (on) => (mapBox.style.display = list.style.display = side.style.display = on ? "" : "none");
    if (!report || !world) {
      body(false);
      head.innerHTML = `<div class="empty"><div>Asking the World Bank, Eurostat and Armstat…</div></div>`;
      return;
    }
    if (report.err) {
      body(false);
      head.innerHTML = empty(`Couldn't load the macro figures.<br><span class="dim">${esc(report.err)}</span><br><span class="dim">Sontara asks again in 30 seconds.</span>`);
      return;
    }
    body(true);
    const r = report.ok;
    f.body.dataset.page = page;
    const items = ranked(r, page);
    if (!chosen[page] || !items.includes(chosen[page])) chosen[page] = items[0] || "";
    const picked = chosen[page];
    picks.set(page, picked);
    paintHead(head, r, page);
    if (page === "compare") {
      mapBox.style.display = "none";
      paintCompare(list, r, picked, pick, () => paint(false));
    } else if (page === "armenia") {
      mapBox.style.display = "none";
      paintArmenia(list, r, picked, pick);
    } else {
      const key = `${page === "europe" ? "e" : "w"}|${mapBox.clientWidth}x${mapBox.clientHeight}`;
      if (rebuild || key !== mapKey) { mapKey = key; }
      buildMap(svg, mapBox, r, page, pick, tip);
      paintList(list, r, page, items, picked, pick);
    }
    paintSide(side, r, page, picked, setPage);
    const x = r.extra;
    const warn = [...r.problems, ...(x?.problems || [])];
    foot.innerHTML = `Data: ${esc(CREDITS)}.${x ? ` <span class="dim">${r.nations.length} countries: ${r.nations.length - x.added} from the backend, ${x.added} more from the World Bank, renewed daily.</span>` : ""}`
      + (warn.length ? ` <span class="oil-warn" title="${esc(warn.join("\n"))}">${esc(warn[0])}${warn.length > 1 ? ` (+${warn.length - 1} more)` : ""}</span>` : "");
  };
  sub("macro-extra", () => f.root.offsetParent && paint(true));
  new ResizeObserver(() => f.root.offsetParent && report?.ok && world && paint(true)).observe(mapBox);
  paint(true);
  return f.root;
}

function paintHead(head, r, page) {
  let kpi = "";
  if (GAUGES.includes(page)) {
    const all = spreadOf(r, page);
    const years = r.nations.map((n) => last(getSeries(n, page))?.period).filter(Boolean).sort();
    kpi = `<span class="oil-kpi">median <b class="num">${show(median(all), UNIT[page] === "US$" ? "US$" : "%")}</b> · ${all.length} countries · ${esc(years.at(-1) || "")}</span>`;
  } else if (page === "europe") {
    const e = last(r.euro[0]);
    kpi = e ? `<span class="oil-kpi">euro area <b class="num">${num(e.value, "%")}%</b> · ${esc(when(e.period))}</span>` : "";
  }
  const ramp = GAUGES.includes(page) && page !== "income"
    ? `<span class="oil-legend"><i style="background:${BAD}"></i>${page === "jobs" || page === "debt" ? "higher" : page === "inflation" ? "far from 2%" : "lower"}</span><span class="oil-legend"><i style="background:${GOOD}"></i>${page === "jobs" || page === "debt" ? "lower" : page === "inflation" ? "near 2%" : "higher"}</span>`
    : "";
  head.innerHTML = `<span class="mac-about">${esc(ABOUT[page])}</span>${ramp}${kpi}`;
}

// ------------------------------------------------------------------- map

function buildMap(svg, box, r, page, pick, tip) {
  const w = Math.max(200, box.clientWidth);
  const h = Math.max(120, box.clientHeight);
  const v = fit(page === "europe" ? VIEWS.europe : VIEWS.world, w, h);
  const P = projector(v, w, h);
  svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
  const all = spreadOf(r, page);
  let out = "";
  for (const s of world) {
    let d = "";
    let seen = false;
    for (const ring of s.rings) {
      ring.forEach(([lon, lat], i) => {
        const [x, y] = P(lon, lat);
        if (x > -50 && x < w + 50 && y > -50 && y < h + 50) seen = true;
        d += `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`;
      });
      d += "Z";
    }
    if (!seen) continue;
    const fig = figureOf(r, page, s.code);
    const col = fig == null ? null : tone(page, fig, all);
    out += `<path class="oil-land${col ? " has shade" : ""}" data-code="${s.code}" d="${d}"${col ? ` style="--c:${col}"` : ""}/>`;
  }
  svg.innerHTML = out;
  svg.onmousemove = (e) => {
    const code = e.target.closest("[data-code]")?.dataset.code;
    const fig = code ? figureOf(r, page, code) : null;
    if (!code) return (tip.style.display = "none");
    const unit = page === "europe" ? "%" : UNIT[page] === "US$" ? "US$" : "%";
    tip.innerHTML = `<b class="oil-tip-name">${flag(code)}${esc(nameOf(r, code))}</b><div>${fig == null ? '<span class="dim">No figure from these sources</span>' : `<span style="color:${tone(page, fig, all)}">●</span> ${show(fig, unit)} · ${esc(LONG[page] || "prices, year on year")}`}</div>`;
    const b = svg.getBoundingClientRect();
    tip.style.display = "block";
    tip.style.left = Math.min(e.clientX - b.left + 14, b.width - 220) + "px";
    tip.style.top = e.clientY - b.top + 14 + "px";
  };
  svg.onmouseleave = () => (tip.style.display = "none");
  svg.onclick = (e) => {
    const code = e.target.closest("[data-code]")?.dataset.code;
    if (code && figureOf(r, page, code) != null) pick(code);
  };
  svg.querySelectorAll("[data-code]").forEach((n) => n.classList.toggle("on", n.dataset.code === chosenOf(page)));
}
// The picked country on the page, for the map's highlight.
const picks = new Map();
const chosenOf = (page) => picks.get(page);

// ------------------------------------------------------------------ list

function paintList(host, r, page, items, picked, pick) {
  picks.set(page, picked);
  const all = spreadOf(r, page);
  const max = Math.max(...all.map(Math.abs), 1e-9);
  const unit = page === "europe" ? "%" : UNIT[page] === "US$" ? "US$" : "%";
  host.innerHTML = items.map((code, i) => {
    const s = seriesOf(r, page, code);
    const p = last(s);
    if (!p) return "";
    const col = tone(page, p.value, all);
    const d = before(s) ? p.value - before(s).value : null;
    return `<div class="mac-row${code === picked ? " on" : ""}" data-code="${code}">
      <span class="num dim">${i + 1}</span><span class="mac-name">${flag(code)}${esc(nameOf(r, code))}</span>
      <span class="mac-bar"><i style="width:${(Math.abs(p.value) / max) * 100}%;background:${col}"></i></span>
      <b class="num">${show(p.value, unit)}</b>${mini(s)}<span class="num dim mac-d">${d == null ? "" : unit === "US$" ? "" : signed(d)}</span></div>`;
  }).join("");
  host.querySelectorAll(".mac-row").forEach((row) => (row.onclick = () => pick(row.dataset.code)));
  host.querySelector(".mac-row.on")?.scrollIntoView({ block: "nearest" });
}

// ------------------------------------------------------------------ side

function paintSide(side, r, page, picked, setPage) {
  let html = "";
  if (page === "europe") {
    html += `<h4>Euro area</h4>` + r.euro.map((s) => {
      const p = last(s);
      return `<div class="mac-eu"><span class="dim">${esc(s.label.replace("Euro-area ", "").replace(", year on year", ""))}</span><b class="num">${show(p?.value, "%")}</b>${mini(s, SIGNAL, 60)}</div>`;
    }).join("");
    const pl = place(r, picked);
    if (pl) {
      html += `<div class="oil-title">${flag(picked, "flag big")}${esc(pl.name)}</div><div class="oil-sub">prices, year on year</div>${chart(pl.series)}<div class="oil-callout">${esc(reading("inflation", pl.name, pl.series))}</div>`;
    }
  } else {
    const n = nation(r, picked);
    if (!n) return (side.innerHTML = `<div class="dim">No country picked.</div>`);
    html += `<div class="oil-title">${flag(picked, "flag big")}${esc(n.name)}</div>`;
    html += GAUGES.map((g) => {
      const s = getSeries(n, g);
      const p = last(s);
      if (!p) return "";
      return `<button class="mac-g${g === page ? " on" : ""}" data-g="${g}"><span>${LONG[g]}</span><b class="num">${show(p.value, UNIT[g] === "US$" ? "US$" : "%")}</b>${mini(s, g === page ? SIGNAL : undefined, 60)}</button>`;
    }).join("");
    const s = getSeries(n, page);
    if (s) {
      html += `<h4>${LONG[page]} <span class="dim">${UNIT[page]}</span></h4>${chart(s)}<div class="oil-callout">${esc(reading(page, n.name, s))}</div>`;
    }
  }
  side.innerHTML = html;
  side.querySelectorAll(".mac-g").forEach((b) => (b.onclick = () => setPage(b.dataset.g)));
}


// --------------------------------------------------------------- compare

const cmp = {
  mode: localStorage.getItem("sontara.macro.cmp") || "scatter",
  x: localStorage.getItem("sontara.macro.cmp.x") || "income",
  y: localStorage.getItem("sontara.macro.cmp.y") || "growth",
  sort: localStorage.getItem("sontara.macro.cmp.sort") || "income",
};
const saveCmp = () => {
  localStorage.setItem("sontara.macro.cmp", cmp.mode);
  localStorage.setItem("sontara.macro.cmp.x", cmp.x);
  localStorage.setItem("sontara.macro.cmp.y", cmp.y);
  localStorage.setItem("sontara.macro.cmp.sort", cmp.sort);
};

function paintCompare(host, r, picked, pick, again) {
  const sel = (id, v) => `<select class="mac-sel" data-id="${id}">${GAUGES.map((g) => `<option value="${g}"${g === v ? " selected" : ""}>${LONG[g]}</option>`).join("")}</select>`;
  const bar = `<div class="mac-cbar"><span class="wh-seg"><button data-m="scatter" class="${cmp.mode === "scatter" ? "on" : ""}">Scatter</button><button data-m="heat" class="${cmp.mode === "heat" ? "on" : ""}">Heatmap</button></span>
    ${cmp.mode === "scatter" ? `<span class="dim">vertical</span>${sel("y", cmp.y)}<span class="dim">horizontal</span>${sel("x", cmp.x)}<span class="dim mac-cnote"></span>` : `<span class="dim">Click a heading to sort</span><span class="mac-hleg dim"><span>worse</span>${[0, 0.25, 0.5, 0.75, 1].map((x) => `<i style="background:${mix3(BAD, MID, GOOD, x)}"></i>`).join("")}<span>better</span></span>`}</div>`;
  host.innerHTML = bar + `<div class="mac-cbody"></div>`;
  const body = host.querySelector(".mac-cbody");
  host.querySelectorAll(".wh-seg button").forEach((b) => (b.onclick = () => { cmp.mode = b.dataset.m; saveCmp(); again(); }));
  host.querySelectorAll(".mac-sel").forEach((s) => (s.onchange = () => { cmp[s.dataset.id] = s.value; saveCmp(); again(); }));
  if (cmp.mode === "heat") return paintHeat(body, r, picked, pick, again);

  const rows = r.nations.map((n) => ({ code: n.code, name: n.name, x: latest(r, cmp.x, n.code), y: latest(r, cmp.y, n.code) })).filter((d) => d.x != null && d.y != null);
  const W = Math.max(480, host.clientWidth - 28);
  const H = Math.max(300, (host.clientHeight || 560) - 64);
  const M = { l: 50, r: 18, t: 14, b: 38 };
  const logX = cmp.x === "income";
  const logY = cmp.y === "income";
  const tf = (v, lg) => (lg ? Math.log10(Math.max(v, 1)) : v);
  const xs = rows.map((d) => tf(d.x, logX));
  const ys = rows.map((d) => tf(d.y, logY));
  const ext = (a) => {
    const lo = Math.min(...a);
    const hi = Math.max(...a);
    const pad = (hi - lo) * 0.06 || 1;
    return [lo - pad, hi + pad];
  };
  if (!rows.length) { body.innerHTML = `<div class="dim" style="padding:30px">No country has both figures.</div>`; return; }
  const [x0, x1] = ext(xs);
  const [y0, y1] = ext(ys);
  const X = (v) => M.l + ((tf(v, logX) - x0) / (x1 - x0)) * (W - M.l - M.r);
  const Y = (v) => H - M.b - ((tf(v, logY) - y0) / (y1 - y0)) * (H - M.t - M.b);
  const mx = median(rows.map((d) => d.x));
  const my = median(rows.map((d) => d.y));
  const ticks = (lo, hi, lg, unit) => {
    if (lg) { const out = []; for (let e = Math.ceil(lo); e <= Math.floor(hi); e++) out.push(Math.pow(10, e)); return out; }
    const span = hi - lo;
    const step = [1, 2, 5, 10, 20, 50].find((s) => span / s <= 6) || 100;
    const out = [];
    for (let v = Math.ceil(lo / step) * step; v <= hi; v += step) out.push(v);
    return out;
  };
  const fmtT = (v, g) => (g === "income" ? (v >= 1000 ? `$${v / 1000}k` : `$${v}`) : `${v}%`);
  const gx = ticks(x0, x1, logX).map((v) => { const px = M.l + ((tf(v, logX) - x0) / (x1 - x0)) * (W - M.l - M.r); return `<line x1="${px}" x2="${px}" y1="${M.t}" y2="${H - M.b}" class="sc-g"/><text x="${px}" y="${H - M.b + 16}" text-anchor="middle" class="sc-t">${fmtT(v, cmp.x)}</text>`; }).join("");
  const gy = ticks(y0, y1, logY).map((v) => { const py = H - M.b - ((tf(v, logY) - y0) / (y1 - y0)) * (H - M.t - M.b); return `<line y1="${py}" y2="${py}" x1="${M.l}" x2="${W - M.r}" class="sc-g"/><text x="${M.l - 8}" y="${py + 3.5}" text-anchor="end" class="sc-t">${fmtT(v, cmp.y)}</text>`; }).join("");
  // Flat dots in one grey; the picked country in the accent.
  const dots = rows.map((d) => {
    const on = d.code === picked;
    return `<g class="sc-d${on ? " on" : ""}" data-code="${d.code}"><circle cx="${X(d.x).toFixed(1)}" cy="${Y(d.y).toFixed(1)}" r="${on ? 5 : 3.5}" fill="${on ? SIGNAL : "#8a8f99"}" fill-opacity="${on ? 1 : 0.6}"/><title>${esc(d.name)}: ${show(d.x, UNIT[cmp.x] === "US$" ? "US$" : "%")} · ${show(d.y, UNIT[cmp.y] === "US$" ? "US$" : "%")}</title></g>`;
  }).join("");
  // Name the ones that stand out, and the picked one.
  const byDist = [...rows].sort((a, b) => Math.hypot((X(b.x) - X(mx)) / W, (Y(b.y) - Y(my)) / H) - Math.hypot((X(a.x) - X(mx)) / W, (Y(a.y) - Y(my)) / H));
  const named = new Set([...byDist.slice(0, 6).map((d) => d.code), picked]);
  // A quiet least-squares line through every dot, with its r and slope.
  const n = rows.length;
  const mxs = xs.reduce((a, b) => a + b, 0) / n;
  const mys = ys.reduce((a, b) => a + b, 0) / n;
  const sxx = xs.reduce((a, v) => a + (v - mxs) ** 2, 0);
  const syy = ys.reduce((a, v) => a + (v - mys) ** 2, 0);
  const sxy = xs.reduce((a, v, i) => a + (v - mxs) * (ys[i] - mys), 0);
  let fitLine = "";
  let fitText = "";
  if (n > 2 && sxx > 0 && syy > 0) {
    const b = sxy / sxx;
    const a = mys - b * mxs;
    const r = sxy / Math.sqrt(sxx * syy);
    const px = (v) => M.l + ((v - x0) / (x1 - x0)) * (W - M.l - M.r);
    const py = (v) => H - M.b - ((v - y0) / (y1 - y0)) * (H - M.t - M.b);
    const ya = Math.max(y0, Math.min(y1, a + b * x0));
    const yb = Math.max(y0, Math.min(y1, a + b * x1));
    const xa = b ? (ya - a) / b : x0;
    const xb = b ? (yb - a) / b : x1;
    fitLine = `<line x1="${px(xa).toFixed(1)}" y1="${py(ya).toFixed(1)}" x2="${px(xb).toFixed(1)}" y2="${py(yb).toFixed(1)}" class="sc-fit"/>`;
    const sl = `${b < -0.0049 ? "−" : ""}${Math.abs(b).toFixed(Math.abs(b) >= 100 ? 0 : 2)}`;
    fitText = `<text x="${W - M.r}" y="${M.t + 10}" text-anchor="end" class="sc-t">r ${r < 0 ? "−" : ""}${Math.abs(r).toFixed(2)} · slope ${sl}${logX ? " per ×10" : ""}</text>`;
  }
  const taken = [];
  const labels = rows.filter((d) => named.has(d.code)).map((d) => {
    const lx = X(d.x) + 9;
    const ly = Y(d.y) + 3.5;
    if (d.code !== picked && taken.some(([a, b]) => Math.abs(a - lx) < 70 && Math.abs(b - ly) < 12)) return "";
    taken.push([lx, ly]);
    const flip = lx > W - M.r - 90;
    return `<text x="${flip ? lx - 18 : lx}" y="${ly}" text-anchor="${flip ? "end" : "start"}" class="sc-n${d.code === picked ? " on" : ""}">${esc(d.name)}</text>`;
  }).join("");
  body.innerHTML = `<svg class="mac-scatter" viewBox="0 0 ${W} ${H}" width="${W}" height="${H}">
    ${gx}${gy}${fitLine}
    <text x="${(M.l + W - M.r) / 2}" y="${H - 4}" text-anchor="middle" class="sc-ax">${esc(LONG[cmp.x])}${logX ? " · log" : ""}</text>
    <text transform="translate(12 ${(M.t + H - M.b) / 2}) rotate(-90)" text-anchor="middle" class="sc-ax">${esc(LONG[cmp.y])}${logY ? " · log" : ""}</text>
    ${dots}${labels}${fitText}</svg>`;
  const note = host.querySelector(".mac-cnote");
  if (note) note.textContent = `${rows.length} countries`;
  body.querySelectorAll(".sc-d").forEach((g) => (g.onclick = () => pick(g.dataset.code)));
}

function paintHeat(body, r, picked, pick, again) {
  const cols = GAUGES;
  const nat = r.nations.filter((n) => cols.filter((g) => getSeries(n, g)).length >= 4);
  const spreads = Object.fromEntries(cols.map((g) => [g, spreadOf(r, g)]));
  const val = (n, g) => last(getSeries(n, g))?.value ?? null;
  const sorted = nat.slice().sort((a, b) => {
    const A = val(a, cmp.sort);
    const B = val(b, cmp.sort);
    return (B ?? -Infinity) - (A ?? -Infinity) || a.name.localeCompare(b.name);
  }).slice(0, 70);
  const head = `<div class="mac-hrow head"><span>Country</span>${cols.map((g) => `<button class="mac-hh${g === cmp.sort ? " on" : ""}" data-g="${g}">${LONG[g]}${g === cmp.sort ? " ↓" : ""}</button>`).join("")}</div>`;
  body.innerHTML = `<div class="mac-heat">${head}${sorted.map((n) => `<div class="mac-hrow${n.code === picked ? " on" : ""}" data-code="${n.code}"><span class="mac-name">${flag(n.code)}${esc(n.name)}</span>${cols.map((g) => {
    const v = val(n, g);
    if (v == null) return `<span class="mac-hc empty">–</span>`;
    // One diverging scale for every column, by rank so one outlier doesn't wash out the rest.
    const rk = spreads[g].filter((w) => w < v).length / Math.max(1, spreads[g].length - 1);
    const bad = g === "jobs" || g === "debt";
    const c = g === "inflation" ? mix3(GOOD, MID, BAD, Math.max(0, Math.min(1, Math.abs(v - 2) / 8))) : mix3(BAD, MID, GOOD, bad ? 1 - rk : rk);
    return `<span class="mac-hc num" style="background:${c}" data-tip="${esc(`${n.name} · ${LONG[g]} · ${show(v, UNIT[g] === "US$" ? "US$" : "%")}`)}">${show(v, UNIT[g] === "US$" ? "US$" : "%")}</span>`;
  }).join("")}</div>`).join("")}</div><div class="mac-htip"></div>`;
  const tip = body.querySelector(".mac-htip");
  body.querySelectorAll(".mac-hc[data-tip]").forEach((c) => {
    c.onmousemove = (e) => {
      const b = body.getBoundingClientRect();
      tip.textContent = c.dataset.tip;
      tip.style.display = "block";
      tip.style.left = Math.min(e.clientX - b.left + 12, b.width - 300) + "px";
      tip.style.top = e.clientY - b.top + 14 + "px";
    };
    c.onmouseleave = () => (tip.style.display = "none");
  });
  body.querySelectorAll(".mac-hh").forEach((b) => (b.onclick = () => { cmp.sort = b.dataset.g; saveCmp(); again(); }));
  body.querySelectorAll(".mac-hrow[data-code]").forEach((row) => (row.onclick = () => pick(row.dataset.code)));
}

/** "#rrggbb" or "rgb(...)" with an alpha. */
function hexA(c, a) {
  if (c.startsWith("#")) {
    const n = parseInt(c.slice(1), 16);
    return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
  }
  return c.replace(/^rgb\(/, "rgba(").replace(/\)$/, `, ${a})`);
}

// --------------------------------------------------------------- Armenia

function paintArmenia(host, r, picked, pick) {
  const charts = r.armenia.map((s) => {
    const p = last(s);
    return `<div class="mac-card"><h4>${esc(s.label)}</h4><div class="oil-big"><b class="num">${show(p?.value, "%")}</b> ${esc(p ? when(p.period) : "")} <span class="dim">· ${esc(s.source)}</span></div>${chart(s, { h: 130 })}</div>`;
  }).join("") || `<div class="mac-card dim">Armstat has not answered; the World Bank's yearly figures are below.</div>`;
  const cols = GAUGES.map((g) => `<span>${NAME[g]}</span>`).join("");
  const rows = NEIGHBOURS.map((code) => {
    const n = nation(r, code);
    if (!n) return "";
    const cells = GAUGES.map((g) => {
      const v = latest(r, g, code);
      return v == null ? `<span class="num dim">–</span>` : `<span class="num">${show(v, UNIT[g] === "US$" ? "US$" : "%")}</span>`;
    }).join("");
    return `<div class="mac-trow${code === picked ? " on" : ""}" data-code="${code}"><span class="mac-name">${flag(code)}${esc(n.name)}</span>${cells}</div>`;
  }).join("");
  host.innerHTML = `<div class="mac-cards">${charts}</div><div class="mac-table"><div class="mac-trow head"><span>Armenia and neighbours</span>${cols}</div>${rows}</div>`;
  host.querySelectorAll(".mac-trow[data-code]").forEach((row) => (row.onclick = () => pick(row.dataset.code)));
}
