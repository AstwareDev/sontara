// The oil view, as in the terminal app: oil on a map, a row of oil tanks
// with flags, and a card for the picked country.
//
//   Europe         countries tinted by days of fuel in stock (Eurostat,
//                  DESNZ), a tank per country against the 90-day line
//   Reserves       strategic reserves as bubbles sized by barrels (World Oil
//                  Monitor, and the EIA's estimates for China, the Gulf…)
//   Stocks         all oil in storage, crude and fuels (JODI, monthly)
//   In the ground  proved reserves, shaded by size (EIA via OWID)
//
// ↑ ↓ (or a click on the map or a tank) pick a country; ← → switch maps.
// A click on any country on the map shows what is known about it.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { setView, state, sub, toast } from "./store.js";
import { el, empty, frame } from "./ui.js";

const LEVEL = {
  safe: "#3acf85",
  watch: "#e8b04a",
  warning: "#f08a4b",
  critical: "#ff6b6b",
  unknown: "#80858f",
};
const LEVEL_NAME = { safe: "safe", watch: "watch", warning: "warning", critical: "critical", unknown: "not reported" };
const SIGNAL = "#7088ff";
// Each world map has its own colour, as in the terminal.
const SCOPE_COLOR = { europe: SIGNAL, reserves: SIGNAL, stocks: "#e8b04a", ground: "#e57a35" };
const SCOPES = ["europe", "reserves", "stocks", "ground"];
const SCOPE_NAME = { europe: "Europe", reserves: "Reserves", stocks: "Stocks", ground: "In the ground" };
const SCOPE_SUB = {
  europe: "days of fuel in stock, Europe",
  reserves: "strategic reserves around the world",
  stocks: "oil in storage around the world",
  ground: "proved reserves, oil still in the ground",
};
const REFERENCE = 90;
const FULL_DAYS = 120;
const SPR_CAPACITY = 714;
const CREDITS = "EuroOilWatch (Eurostat, Argus) · UKOilWatch (DESNZ) · World Oil Monitor (EIA, IEA) · JODI-Oil · EIA via Our World in Data (CC BY 4.0) · Flags: flag-icons (MIT)";

const WORLD = { west: -170, east: 190, south: -56, north: 78 };
const VIEWS = {
  reserves: WORLD,
  stocks: WORLD,
  ground: WORLD,
  world: { west: -170, east: 190, south: -56, north: 78 },
  europe: { west: -24, east: 42, south: 34, north: 70.5 },
};

const svgNs = "http://www.w3.org/2000/svg";
const esc = fmt.esc;
const amount = (x) => (x >= 100 ? Math.round(x).toLocaleString("en-US") : x >= 10 ? x.toFixed(0) : x.toFixed(1));
const days = (d) => (d == null ? "–" : d.toFixed(0));
/** Million barrels, short: 303k, 1.4k, 714, 82, 0.8. */
const short = (m) => (m >= 1000 ? `${(m / 1000).toFixed(m >= 100000 ? 0 : 1).replace(/\.0$/, "")}k` : amount(m));
const normScope = (s) => (s === "world" ? "reserves" : SCOPES.includes(s) ? s : "europe");

/** A flag picture for a country code, from flag-icons (MIT). */
const flag = (code, cls = "flag") =>
  /^[A-Z]{2}$/.test(code || "") && world?.some((s) => s.code === code)
    ? `<img class="${cls}" src="assets/flags/${code.toLowerCase()}.svg" alt="" draggable="false">`
    : "";

/** a mixed toward b by t (0–1), as rgb(). */
export function mix(a, b, t) {
  const p = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const [x, y] = [p(a), p(b)];
  return `rgb(${x.map((v, i) => Math.round(v + (y[i] - v) * t)).join(",")})`;
}

// ------------------------------------------------------------------ data

let world = null; // [{ code, name, marker: [lon, lat], rings: [[[lon, lat]]] }]
let worldAsked = false;
let report = null; // { ok } or { err }
let askedAt = 0;

export function parseWorld(text) {
  const out = [];
  for (const line of text.split("\n")) {
    if (line.startsWith("C ")) {
      const [, code, lon, lat, ...name] = line.split(" ");
      out.push({ code, name: name.join(" "), marker: [Number(lon), Number(lat)], rings: [] });
    } else if (line.startsWith("P ") && out.length) {
      out[out.length - 1].rings.push(line.slice(2).split(" ").map((p) => p.split(",").map(Number)));
    }
  }
  return out;
}

function need(repaint) {
  if (!worldAsked) {
    worldAsked = true;
    call("world_map")
      .then((t) => {
        world = parseWorld(t);
        repaint();
      })
      .catch(toast);
  }
  // Ask again after an hour, or 30 seconds after a failure.
  const wait = report?.ok ? 3600e3 : 30e3;
  if (Date.now() - askedAt > wait) {
    askedAt = Date.now();
    call("oil")
      .then((r) => (report = { ok: r }))
      .catch((e) => (report = report?.ok ? report : { err: String(e?.message ?? e) }))
      .finally(repaint);
  }
}

const country = (r, code) => r.countries.find((c) => c.code === code);
const reserve = (r, code) => r.reserves.find((x) => x.code === code);
const stock = (r, code) => (r.stocks || []).find((x) => x.code === code);
const proved = (r, code) => (r.proved || []).find((x) => x.code === code);
const note = (r, code) => (r.notes || []).find((x) => x.code === code);
const stockTotal = (x) => ((x.crude_kbbl || 0) + (x.products_kbbl || 0)) / 1000;

/** A world map's figure for a country, million barrels. */
function figure(r, scope, code) {
  if (scope === "reserves") return reserve(r, code)?.mbbl ?? null;
  if (scope === "stocks") { const x = stock(r, code); return x ? stockTotal(x) : null; }
  if (scope === "ground") return proved(r, code)?.mbbl ?? null;
  return null;
}
const top = (r, scope) => Math.max(1, ...items(r, scope).map((c) => figure(r, scope, c) ?? 0));

/** The countries a map lists: Europe's most at risk first, the others
 * largest first, then countries that publish nothing but have a note. */
function items(r, scope) {
  if (scope === "europe") return r.countries.map((c) => c.code);
  const list = { reserves: r.reserves, stocks: r.stocks || [], ground: r.proved || [] }[scope].map((x) => x.code);
  for (const n of r.notes || []) if (!list.includes(n.code)) list.push(n.code);
  return list;
}
const knows = (r, code) => !!(country(r, code) || reserve(r, code) || stock(r, code) || proved(r, code) || note(r, code));
const nameOf = (r, code) => country(r, code)?.name || reserve(r, code)?.country || world?.find((s) => s.code === code)?.name || code;

// ------------------------------------------------------------ projection

export function fit(v, w, h) {
  const squeeze = Math.max(0.3, Math.cos((((v.south + v.north) / 2) * Math.PI) / 180));
  const aspect = ((v.east - v.west) * squeeze) / (v.north - v.south);
  const want = w / Math.max(1, h);
  const out = { ...v };
  if (want > aspect) {
    const half = ((v.north - v.south) * want) / squeeze / 2;
    const mid = (v.west + v.east) / 2;
    out.west = mid - half;
    out.east = mid + half;
  } else {
    const half = ((v.east - v.west) * squeeze) / want / 2;
    const mid = (v.south + v.north) / 2;
    out.south = mid - half;
    out.north = mid + half;
  }
  return out;
}

export function projector(v, w, h) {
  return (lon, lat) => {
    // Only the world map wraps round the date line (Alaska's Aleutians).
    if (v.east - v.west > 300 && lon < v.west - 10) lon += 360;
    return [((lon - v.west) / (v.east - v.west)) * w, ((v.north - lat) / (v.north - v.south)) * h];
  };
}

// ----------------------------------------------------------------- panel

export function oil(opts) {
  const f = frame("oil", "Oil stocks", opts);
  f.body.classList.add("oil-body");
  const scopes = el(`<div class="tabs">${SCOPES.map((s) => `<button class="tab" data-s="${s}">${SCOPE_NAME[s]}</button>`).join("")}</div>`);
  scopes.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setScope(b.dataset.s)));
  const back = el(`<button class="tab energy" title="Growth, prices, jobs and more">‹ Macro</button>`);
  back.onclick = () => setView("macro");
  f.controls.append(back, scopes);

  f.body.innerHTML = `
    <div class="oil-head"></div>
    <div class="oil-map"><svg class="oil-svg"></svg><div class="oil-tip"></div></div>
    <aside class="oil-side"></aside>
    <div class="oil-tanks"></div>
    <div class="oil-foot"></div>`;
  const head = f.body.querySelector(".oil-head");
  const mapBox = f.body.querySelector(".oil-map");
  const svg = f.body.querySelector(".oil-svg");
  const tip = f.body.querySelector(".oil-tip");
  const side = f.body.querySelector(".oil-side");
  const tanks = f.body.querySelector(".oil-tanks");
  const foot = f.body.querySelector(".oil-foot");

  let scope = normScope(localStorage.getItem("sontara.oil.scope"));
  // The picked country on each map, by code: any country on the map can
  // be picked, not only those in the row of tanks.
  const chosen = {};

  const setScope = (s) => {
    scope = normScope(s);
    localStorage.setItem("sontara.oil.scope", scope);
    paint(true);
  };
  const pick = (code) => {
    if (!report?.ok) return;
    chosen[scope] = code;
    paint(false);
  };
  sub("oil-move", (step) => {
    if (!f.root.offsetParent || !report?.ok) return;
    const list = items(report.ok, scope);
    const i = Math.max(0, list.indexOf(chosen[scope]));
    chosen[scope] = list[Math.max(0, Math.min(list.length - 1, i + step))];
    paint(false);
  });
  // A scope from the command bar ("reserves", "europe"…), or a step (±1)
  // from the arrow keys, or none to go to the next one.
  sub("oil-scope", (to) => {
    if (!f.root.offsetParent) return;
    if (typeof to === "string") return setScope(to);
    const i = SCOPES.indexOf(scope) + (to || 1);
    // Past either end is the macro pages.
    if (i < 0) { localStorage.setItem("sontara.macro.page", "armenia"); return setView("macro"); }
    if (i >= SCOPES.length) { localStorage.setItem("sontara.macro.page", "growth"); return setView("macro"); }
    setScope(SCOPES[i]);
  });

  let mapKey = "";
  const paint = (rebuild) => {
    scopes.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.s === scope));
    need(() => paint(true));
    if (!report || !world) {
      mapBox.style.display = side.style.display = tanks.style.display = "none";
      head.innerHTML = `<div class="empty"><div>Asking EuroOilWatch, UKOilWatch, World Oil Monitor, JODI and Our World in Data…</div></div>`;
      return;
    }
    if (report.err) {
      mapBox.style.display = side.style.display = tanks.style.display = "none";
      head.innerHTML = empty(`Couldn't load the oil figures.<br><span class="dim">${esc(report.err)}</span><br><span class="dim">Sontara asks again in 30 seconds.</span>`);
      return;
    }
    mapBox.style.display = side.style.display = tanks.style.display = "";
    const r = report.ok;
    const list = items(r, scope);
    if (!chosen[scope] || (!list.includes(chosen[scope]) && !world.some((s) => s.code === chosen[scope]))) chosen[scope] = list[0] || "";
    const picked = chosen[scope];
    f.sub.textContent = SCOPE_SUB[scope];
    f.body.dataset.scope = scope;
    paintHead(head, r, scope);
    const key = `${scope}|${mapBox.clientWidth}x${mapBox.clientHeight}`;
    if (rebuild || key !== mapKey) {
      mapKey = key;
      buildMap(svg, mapBox, r, scope, pick, tip);
    }
    markMap(svg, r, scope, picked, mapBox);
    paintSide(side, r, scope, picked);
    paintTanks(tanks, r, scope, list, picked, pick);
    foot.innerHTML = r.problems.length
      ? `<span class="oil-warn">${esc(r.problems.join(" · "))}</span>`
      : `Data: ${esc(CREDITS)}. Not for trading or safety decisions without checking the source.`;
  };

  new ResizeObserver(() => f.root.offsetParent && report?.ok && world && paint(false)).observe(mapBox);
  paint(true);
  return f.root;
}

function paintHead(head, r, scope) {
  if (scope !== "europe") {
    const col = SCOPE_COLOR[scope];
    const list = items(r, scope).filter((c) => figure(r, scope, c) != null);
    const total = list.reduce((a, c) => a + figure(r, scope, c), 0);
    const legend = {
      reserves: "bubble: size of the reserve",
      stocks: "bubble: crude and fuels in storage",
      ground: "shade: oil in the ground",
    }[scope];
    const kpi = {
      reserves: `million barrels held by ${list.length} governments`,
      stocks: `million barrels in storage in ${list.length} countries`,
      ground: `million barrels proved in ${list.length} countries`,
    }[scope];
    // A scale from none to the most, so the shades read as amounts.
    const ramp = `<span class="oil-ramp" style="--c:${col}"><span class="num">0</span><i></i><span class="num">${short(top(r, scope))}</span></span>`;
    head.innerHTML = `<span class="oil-legend"><i style="background:${col}"></i>${legend}</span>${ramp}
      <span class="oil-kpi"><b class="num">${amount(total)}</b> ${kpi}</span>`;
    return;
  }
  const a = r.eu_average;
  const legend = ["safe", "watch", "warning", "critical"]
    .map((l) => `<span class="oil-legend"><i style="background:${LEVEL[l]}"></i>${LEVEL_NAME[l]}</span>`)
    .join("");
  head.innerHTML = legend + (a
    ? `<span class="oil-kpi">EU average <b class="num">${days(a.petrol)}</b>d petrol · <b class="num">${days(a.diesel)}</b>d diesel · <b class="num">${days(a.jet)}</b>d jet${a.reporting ? ` <span class="dim">· ${a.reporting} of ${a.total} reporting · ${esc(a.period)}</span>` : ""}</span>`
    : "");
}

// ------------------------------------------------------------------- map

/** A country's fill: by level in Europe; elsewhere a shade that grows
 * with the figure, and a faint one for countries with only a note. */
function tint(r, scope, code) {
  if (scope === "europe") {
    const c = country(r, code);
    return c ? LEVEL[c.level] : null;
  }
  const v = figure(r, scope, code);
  if (v != null) return mix("#262a33", SCOPE_COLOR[scope], 0.3 + 0.7 * Math.sqrt(v / top(r, scope)));
  return note(r, code) ? "#3a3f4a" : null;
}

function buildMap(svg, box, r, scope, pick, tip) {
  const w = Math.max(200, box.clientWidth);
  const h = Math.max(120, box.clientHeight);
  const v = fit(VIEWS[scope], w, h);
  const P = projector(v, w, h);
  svg.setAttribute("viewBox", `0 0 ${w} ${h}`);
  let out = "";
  // Graticule.
  const step = scope === "world" ? 30 : 10;
  for (let lon = Math.ceil(v.west / step) * step; lon < v.east; lon += step) {
    const [x] = P(lon, 0);
    out += `<line class="oil-grid" x1="${x}" y1="0" x2="${x}" y2="${h}"/>`;
  }
  for (let lat = Math.ceil(v.south / step) * step; lat < v.north; lat += step) {
    const [, y] = P(0, lat);
    out += `<line class="oil-grid" x1="0" y1="${y}" x2="${w}" y2="${y}"/>`;
  }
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
    const col = tint(r, scope, s.code);
    const style = col ? ` style="--c:${col}"` : "";
    const cls = col ? (scope === "europe" ? " has" : " has shade") : "";
    out += `<path class="oil-land${cls}" data-code="${s.code}" d="${d}"${style}/>`;
  }
  // Markers: bubbles for reserves and stocks, level dots in Europe; oil in
  // the ground is the shading itself, with labels on the biggest.
  const max = top(r, scope);
  const marks = scope === "europe" ? r.countries : items(r, scope).filter((c) => figure(r, scope, c) != null).map((code) => ({ code, mbbl: figure(r, scope, code) }));
  const labels = [];
  for (const [n, m] of marks.entries()) {
    const s = world.find((x) => x.code === m.code);
    if (!s) continue;
    const [x, y] = P(...s.marker);
    if (scope === "ground") {
      if (n < 25) labels.push({ code: m.code, x, y: y + 4, text: `${m.code} ${short(m.mbbl)}` });
    } else if (scope !== "europe") {
      const rad = (0.012 + 0.07 * Math.sqrt(m.mbbl / max)) * h;
      out += `<g class="oil-mark bubble" data-code="${m.code}" style="--c:${SCOPE_COLOR[scope]};--d:${(n % 12) * 0.03}s"><circle cx="${x}" cy="${y}" r="${rad.toFixed(1)}"/><circle class="dot" cx="${x}" cy="${y}" r="2.4"/></g>`;
      if (n < 30) labels.push({ code: m.code, x, y: y - rad - 5, text: `${m.code} ${short(m.mbbl)}` });
    } else {
      out += `<g class="oil-mark" data-code="${m.code}" style="--c:${LEVEL[m.level]}"><circle class="halo" cx="${x}" cy="${y}" r="10"/><circle class="dot" cx="${x}" cy="${y}" r="4"/></g>`;
      labels.push({ code: m.code, x: x + 7, y: y + 4, text: `${m.code} ${days(m.average_days)}${m.average_days == null ? "" : "d"}`, left: true });
    }
  }
  // Labels that would overlap another are left out (hover still names them).
  const taken = [];
  for (const l of labels) {
    const wdt = l.text.length * 6.4;
    const box = l.left ? [l.x, l.y - 10, l.x + wdt, l.y + 2] : [l.x - wdt / 2, l.y - 10, l.x + wdt / 2, l.y + 2];
    const hit = taken.some((b) => !(box[2] < b[0] || box[0] > b[2] || box[3] < b[1] || box[1] > b[3]));
    l.hidden = hit;
    if (!hit) taken.push(box);
    out += `<text class="oil-label${hit ? " hidden" : ""}" data-code="${l.code}" x="${l.x}" y="${l.y}" text-anchor="${l.left ? "start" : "middle"}">${esc(l.text)}</text>`;
  }
  svg.innerHTML = out;

  svg.onmousemove = (e) => {
    const code = e.target.closest("[data-code]")?.dataset.code;
    if (!code) return (tip.style.display = "none");
    const c = country(r, code);
    const x = reserve(r, code);
    const st = stock(r, code);
    const pr = proved(r, code);
    let body = `<b class="oil-tip-name">${flag(code)}${esc(nameOf(r, code))}</b>`;
    if (c) body += `<div><span style="color:${LEVEL[c.level]}">●</span> ${c.average_days == null ? "not reported" : `${c.average_days.toFixed(1)} days of fuel`}</div>`;
    if (x) body += `<div><span style="color:${SCOPE_COLOR.reserves}">●</span> ${amount(x.mbbl)} M bbl strategic reserve${x.estimated ? " (est.)" : ""}</div>`;
    if (st) body += `<div><span style="color:${SCOPE_COLOR.stocks}">●</span> ${amount(stockTotal(st))} M bbl in storage</div>`;
    if (pr) body += `<div><span style="color:${SCOPE_COLOR.ground}">●</span> ${short(pr.mbbl)} M bbl in the ground</div>`;
    if (!c && !x && !st && !pr) body += `<div class="dim">${note(r, code) ? "Publishes no figures. Click for more." : "No figures from these sources"}</div>`;
    tip.innerHTML = body;
    const b = svg.getBoundingClientRect();
    tip.style.display = "block";
    tip.style.left = Math.min(e.clientX - b.left + 14, b.width - 220) + "px";
    tip.style.top = e.clientY - b.top + 14 + "px";
  };
  svg.onmouseleave = () => (tip.style.display = "none");
  svg.onclick = (e) => {
    const code = e.target.closest("[data-code]")?.dataset.code;
    if (code) pick(code);
  };
}

function markMap(svg, r, scope, picked, box) {
  svg.querySelectorAll("[data-code]").forEach((n) => n.classList.toggle("on", n.dataset.code === picked));
  // The picked country's label always shows, and its shape draws on top.
  const land = svg.querySelector(`.oil-land[data-code="${picked}"]`);
  if (land) land.parentNode.insertBefore(land, svg.querySelector(".oil-mark"));
  svg.querySelectorAll(".oil-mark.on, .oil-label.on").forEach((n) => n.parentNode.appendChild(n));
  // The picked country's flag, pinned in the map's corner.
  let badge = box.querySelector(".oil-badge");
  if (!badge) {
    badge = document.createElement("div");
    badge.className = "oil-badge";
    box.appendChild(badge);
  }
  const v = scope === "europe" ? country(r, picked)?.average_days : figure(r, scope, picked);
  const unit = scope === "europe" ? (v == null ? "" : " days") : v == null ? "" : " M bbl";
  badge.innerHTML = picked ? `${flag(picked, "flag big")}<div><b>${esc(nameOf(r, picked))}</b><span class="num">${v == null ? "–" : scope === "europe" ? v.toFixed(0) : short(v)}${unit}</span></div>` : "";
}

// ----------------------------------------------------------------- tanks

/** A tank: a glass cylinder with oil filled to `fill`, a gently moving
 * surface, a dashed line at `line`. */
function tankSvg(id, fill, line, col, on) {
  const W = 56;
  const H = 120;
  const x = 6;
  const w = W - 12;
  const ry = 6;
  const top = 8 + ry;
  const bot = H - 8 - ry;
  const body = bot - top;
  const level = bot - body * Math.max(0, Math.min(1, fill));
  const shell = (t, b) => `M${x},${t} L${x},${b} A${w / 2},${ry} 0 0 0 ${x + w},${b} L${x + w},${t} A${w / 2},${ry} 0 0 1 ${x},${t} Z`;
  // Two waves, one behind the other, slide across: oil, not paint. Each
  // is a few periods wide and moves by one period, so the loop is seamless.
  const P = w / 2;
  const wave = (amp, y) => {
    let d = `M${x - 2 * P},${y}`;
    for (let k = -2; k < 3; k++) {
      const x0 = x + k * P;
      d += ` Q${x0 + P / 4},${y - amp} ${x0 + P / 2},${y} T${x0 + P},${y}`;
    }
    return d + ` L${x + 3 * P},${bot + ry + 1} L${x - 2 * P},${bot + ry + 1} Z`;
  };
  const lineY = line == null ? null : bot - body * line;
  const oil = fill > 0
    ? `<g clip-path="url(#c${id})"><g class="t-oil">
        <path class="t-wave back" d="${wave(2.2, level - 1)}" fill="${mix(col, "#000000", 0.35)}"/>
        <path class="t-wave" d="${wave(1.8, level)}" fill="url(#g${id})"/>
        <path class="t-shine" d="M${x + w * 0.2},${level + 6} L${x + w * 0.2},${bot}" />
      </g></g>`
    : "";
  return `<svg viewBox="0 0 ${W} ${H}" class="tank${on ? " on" : ""}" style="--c:${col};--p:${P}px">
    <defs>
      <linearGradient id="g${id}" x1="0" x2="1"><stop offset="0" stop-color="${col}" stop-opacity=".6"/><stop offset=".38" stop-color="${col}"/><stop offset="1" stop-color="${col}" stop-opacity=".5"/></linearGradient>
      <linearGradient id="s${id}" x1="0" x2="1"><stop offset="0" stop-color="#fff" stop-opacity=".02"/><stop offset=".3" stop-color="#fff" stop-opacity=".09"/><stop offset="1" stop-color="#fff" stop-opacity=".01"/></linearGradient>
      <clipPath id="c${id}"><path d="${shell(top, bot)}"/></clipPath>
    </defs>
    <path class="t-shell" d="${shell(top, bot)}"/>
    ${oil}
    ${lineY != null ? `<line class="t-ref" x1="${x + 3}" x2="${x + w - 3}" y1="${lineY}" y2="${lineY}"/>` : ""}
    <path class="t-glass" d="${shell(top, bot)}" fill="url(#s${id})"/>
    <ellipse class="t-lid" cx="${x + w / 2}" cy="${top}" rx="${w / 2}" ry="${ry}"/>
  </svg>`;
}

function tankOf(r, scope, code) {
  if (scope !== "europe") {
    const v = figure(r, scope, code);
    const col = v == null ? LEVEL.unknown : SCOPE_COLOR[scope];
    return { fill: v == null ? 0 : v / top(r, scope), line: null, col, value: v == null ? "–" : short(v) };
  }
  const c = country(r, code);
  return {
    fill: c?.average_days != null ? c.average_days / FULL_DAYS : 0,
    line: REFERENCE / FULL_DAYS,
    col: LEVEL[c?.level || "unknown"],
    value: c?.average_days != null ? `${c.average_days.toFixed(0)}d` : "–",
  };
}

function paintTanks(host, r, scope, list, picked, pick) {
  const key = scope + "|" + list.join(",");
  if (host.dataset.key !== key) {
    host.dataset.key = key;
    host.innerHTML = list
      .map((code, i) => {
        const t = tankOf(r, scope, code);
        return `<button class="tank-cell" data-code="${code}" title="${esc(nameOf(r, code))}" style="--i:${Math.min(i, 30)}">
          ${tankSvg(`${scope}${i}`, t.fill, t.line, t.col, false)}
          <span class="t-code">${flag(code, "flag sm")}${esc(code)}</span><span class="t-val num" style="color:${t.col}">${esc(t.value)}</span></button>`;
      })
      .join("");
    host.querySelectorAll(".tank-cell").forEach((b) => (b.onclick = () => pick(b.dataset.code)));
  }
  host.querySelectorAll(".tank-cell").forEach((b) => {
    const on = b.dataset.code === picked;
    b.classList.toggle("on", on);
    if (on) b.scrollIntoView({ block: "nearest", inline: "nearest" });
  });
}

// ------------------------------------------------------------------ side

function gauge(share, line, col) {
  const pct = Math.max(0, Math.min(1, share)) * 100;
  return `<div class="oil-gauge"><i style="width:${pct}%;--c:${col}"></i>${line != null ? `<b style="left:${line * 100}%"></b>` : ""}</div>`;
}

let sparkId = 0;
/** A line with a soft fill under it. `scale` turns values into million
 * barrels (JODI's figures are thousands). */
function spark(points, col = SIGNAL, scale = 1, w = 300, h = 70) {
  if (points.length < 2) return "";
  const vals = points.map((p) => p[1] * scale);
  const id = `sp${++sparkId}`;
  const lo = Math.min(...vals);
  const hi = Math.max(...vals);
  const span = hi - lo || 1;
  const xy = vals.map((v, i) => [(i / (vals.length - 1)) * w, h - 4 - ((v - lo) / span) * (h - 8)]);
  const line = xy.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`).join("");
  return `<svg class="oil-spark" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none">
    <defs><linearGradient id="${id}" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="${col}" stop-opacity=".35"/><stop offset="1" stop-color="${col}" stop-opacity="0"/></linearGradient></defs>
    <path d="${line}L${w},${h}L0,${h}Z" fill="url(#${id})"/><path class="oil-spark-line" d="${line}" fill="none" stroke="${col}" stroke-width="1.6" vector-effect="non-scaling-stroke"/></svg>
    <div class="oil-axis num"><span>${esc(points[0][0].slice(0, 4))}</span><span>${amount(lo)}–${amount(hi)} M bbl</span><span>${esc(points[points.length - 1][0])}</span></div>`;
}

function rank(r, scope, code) {
  const i = items(r, scope).filter((c) => figure(r, scope, c) != null).indexOf(code);
  return i < 0 ? "" : ` · <b class="num">#${i + 1}</b> in the world`;
}

function europeCard(c) {
  let h = `<div class="oil-big"><b class="num" style="color:${LEVEL[c.level]}">${c.average_days == null ? "–" : c.average_days.toFixed(1)}</b> days of fuel on average</div>
    <div class="dim">${esc(c.period)} · ${esc(c.source.split(" Table")[0].split(" nrg_")[0])}</div><div class="oil-fuels">`;
  for (const fu of c.fuels) {
    h += `<div class="oil-fuel"><span>${esc(fu.label)}</span>${gauge(fu.days == null ? 0 : fu.days / FULL_DAYS, REFERENCE / FULL_DAYS, LEVEL[fu.level])}<span class="num" style="color:${LEVEL[fu.level]}">${fu.days == null ? "–" : fu.days.toFixed(0) + "d"}</span></div>`;
    if (fu.stock_kt != null && fu.use_kt != null) h += `<div class="oil-sub num">${amount(fu.stock_kt)} kt held · ${amount(fu.use_kt)} kt a month</div>`;
  }
  return h + `</div><div class="oil-note">┆ ${c.code === "GB" ? "90 days: the IEA reference line, not the UK's legal test" : "90 days: the EU's minimum stock"}</div>`;
}

function reserveCard(r, x) {
  return `<h4><i class="oil-dot" style="--c:${SCOPE_COLOR.reserves}"></i>Strategic reserve</h4>
    <div class="oil-big"><b class="num">${amount(x.mbbl)}</b> million barrels${x.days_imports != null ? ` · <b class="num">${x.days_imports.toFixed(0)}</b> days of imports` : ""}${rank(r, "reserves", x.code)}</div>
    ${gauge(x.mbbl / top(r, "reserves"), null, SCOPE_COLOR.reserves)}
    <div class="dim">${esc(x.holder)}</div>
    <div class="dim">${esc(x.as_of)} · ${esc(x.source)}${x.estimated ? " · estimate" : ""}</div>
    ${x.note ? `<div class="oil-sub">${esc(x.note)}</div>` : ""}`;
}

function stockCard(r, x) {
  const total = stockTotal(x);
  const col = SCOPE_COLOR.stocks;
  const part = (label, v) => `<div class="oil-fuel"><span>${label}</span>${gauge(v == null ? 0 : v / 1000 / Math.max(total, 1e-9), null, col)}<span class="num">${v == null ? "–" : amount(v / 1000)}</span></div>`;
  const h = x.history || [];
  const change = h.length > 1 && h[0][1] > 0 ? (h[h.length - 1][1] / h[0][1] - 1) * 100 : null;
  return `<h4><i class="oil-dot" style="--c:${col}"></i>Oil in storage <span class="dim">crude and fuels, million barrels</span></h4>
    <div class="oil-big"><b class="num">${amount(total)}</b> million barrels${rank(r, "stocks", x.code)}</div>
    <div class="oil-fuels">${part("Crude", x.crude_kbbl)}${part("Fuels", x.products_kbbl)}</div>
    ${h.length > 2 ? `${spark(h, col, 1 / 1000)}${change != null ? `<div class="oil-sub">${change >= 0 ? `<span class="up">▲${change.toFixed(1)}%</span>` : `<span class="down">▼${(-change).toFixed(1)}%</span>`} over ${h.length} months</div>` : ""}` : ""}
    <div class="dim">${esc(x.month)} · JODI-Oil World Database${x.crude_kbbl == null ? " · crude not reported" : ""}</div>`;
}

function groundCard(r, x) {
  const col = SCOPE_COLOR.ground;
  return `<h4><i class="oil-dot" style="--c:${col}"></i>In the ground <span class="dim">proved reserves</span></h4>
    <div class="oil-big"><b class="num">${amount(x.mbbl)}</b> million barrels${rank(r, "ground", x.code)}</div>
    ${gauge(x.mbbl / top(r, "ground"), null, col)}
    <div class="dim">${x.year} · US EIA via Our World in Data (CC BY 4.0)</div>`;
}

function paintSide(side, r, scope, picked) {
  const c = country(r, picked);
  let h = `<div class="oil-title">${flag(picked, "flag big")}<span>${esc(nameOf(r, picked))}</span>${c ? `<span class="oil-level" style="--c:${LEVEL[c.level]}">${LEVEL_NAME[c.level]}</span>` : ""}</div>`;
  // Everything known about the country, this map's figure first.
  const parts = {
    europe: () => (c ? europeCard(c) : ""),
    reserves: () => (reserve(r, picked) ? reserveCard(r, reserve(r, picked)) : ""),
    stocks: () => (stock(r, picked) ? stockCard(r, stock(r, picked)) : ""),
    ground: () => (proved(r, picked) ? groundCard(r, proved(r, picked)) : ""),
  };
  for (const p of [scope, ...SCOPES.filter((s) => s !== scope)]) h += parts[p]();
  const n = note(r, picked);
  if (n) h += `<div class="oil-callout">${esc(n.text)}</div>`;
  if (!knows(r, picked)) h += `<div class="dim" style="margin-top:8px">No figures for this country from these sources.</div>`;
  if (picked === "US" && r.us) {
    const us = r.us;
    const last = us.spr[us.spr.length - 1];
    h += `<h4>United States · Strategic Petroleum Reserve</h4>`;
    if (last) {
      h += `<div class="oil-big"><b class="num">${last[1].toFixed(1)}</b> million barrels · <b class="num">${((last[1] / SPR_CAPACITY) * 100).toFixed(0)}%</b> of ${SPR_CAPACITY} capacity</div>
        ${gauge(last[1] / SPR_CAPACITY, null, SIGNAL)}${spark(us.spr)}`;
    }
    if (us.commercial.length) {
      h += `<h4>Commercial stocks <span class="dim">EIA, weekly, million barrels</span></h4><table class="oil-table">`;
      for (const wk of us.commercial) {
        const ch = wk.prev == null ? null : wk.value - wk.prev;
        h += `<tr><td>${esc(wk.label)}</td><td class="num">${wk.value.toFixed(1)}</td><td class="num ${ch > 0 ? "up" : ch < 0 ? "down" : "dim"}">${ch == null ? "" : (ch > 0 ? "▲" : "▼") + Math.abs(ch).toFixed(1)}</td></tr>`;
      }
      h += `</table>`;
    }
  } else if (scope === "europe" && r.hub) {
    h += `<h4>ARA hub stocks <span class="dim">week to ${esc(r.hub.week_ending)}</span></h4>
      <div class="dim">Amsterdam–Rotterdam–Antwerp, Europe's main storage hub</div><table class="oil-table">`;
    for (const s of r.hub.stocks) {
      const ch = s.change_pct;
      const arrow = ch != null ? (ch > 0 ? "▲" : "▼") + Math.abs(ch).toFixed(1) + "%" : s.direction === "down" ? "▼" : s.direction === "up" ? "▲" : "";
      const tone = ch != null ? (ch > 0 ? "up" : "down") : s.direction === "down" ? "down" : s.direction === "up" ? "up" : "dim";
      h += `<tr><td>${esc(s.product)}${s.note ? `<div class="oil-sub">${esc(s.note)}</div>` : ""}</td><td class="num">${s.tonnes == null ? "–" : amount(s.tonnes / 1000) + " kt"}</td><td class="num ${tone}">${arrow}</td></tr>`;
    }
    h += `</table>`;
  }
  side.innerHTML = h;
}
