// The oil view, as in the terminal app: fuel stocks and strategic reserves
// on a map, a row of oil tanks, and a card for the picked country.
//
//   Europe   countries tinted by days of fuel in stock (Eurostat, DESNZ),
//            a tank per country filled to its days against the 90-day line
//   World    strategic reserves as bubbles sized by barrels, a tank per
//            reserve, and the US SPR's history and fill
//
// ↑ ↓ (or a click on the map or a tank) pick a country; ← → switch maps.
// Sources: EuroOilWatch, UKOilWatch and World Oil Monitor (credited below).

import { call } from "./api.js";
import * as fmt from "./format.js";
import { state, sub, toast } from "./store.js";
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
const REFERENCE = 90;
const FULL_DAYS = 120;
const SPR_CAPACITY = 714;
const CREDITS = "EuroOilWatch (Eurostat, Argus) · UKOilWatch (DESNZ) · World Oil Monitor (EIA, IEA)";

const VIEWS = {
  world: { west: -170, east: 190, south: -56, north: 78 },
  europe: { west: -24, east: 42, south: 34, north: 70.5 },
};

const svgNs = "http://www.w3.org/2000/svg";
const esc = fmt.esc;
const amount = (x) => (x >= 100 ? Math.round(x).toLocaleString("en-US") : x >= 10 ? x.toFixed(0) : x.toFixed(1));
const days = (d) => (d == null ? "–" : d.toFixed(0));

// ------------------------------------------------------------------ data

let world = null; // [{ code, name, marker: [lon, lat], rings: [[[lon, lat]]] }]
let worldAsked = false;
let report = null; // { ok } or { err }
let askedAt = 0;

function parseWorld(text) {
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
const items = (r, scope) => (scope === "world" ? r.reserves.map((x) => x.code) : r.countries.map((c) => c.code));

// ------------------------------------------------------------ projection

function fit(v, w, h) {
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

function projector(v, w, h) {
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
  const scopes = el(`<div class="tabs"><button class="tab" data-s="europe">Europe</button><button class="tab" data-s="world">World</button></div>`);
  scopes.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setScope(b.dataset.s)));
  f.controls.append(scopes);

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

  let scope = localStorage.getItem("sontara.oil.scope") === "world" ? "world" : "europe";
  const sel = { europe: 0, world: 0 };

  const setScope = (s) => {
    scope = s;
    localStorage.setItem("sontara.oil.scope", s);
    paint(true);
  };
  const pick = (code) => {
    const list = report?.ok ? items(report.ok, scope) : [];
    const i = list.indexOf(code);
    if (i >= 0) {
      sel[scope] = i;
      paint(false);
    }
  };
  sub("oil-move", (step) => {
    if (!f.root.offsetParent || !report?.ok) return;
    const n = items(report.ok, scope).length;
    sel[scope] = Math.max(0, Math.min(n - 1, sel[scope] + step));
    paint(false);
  });
  // A scope from the command bar ("world", "europe"), or none to switch.
  sub("oil-scope", (to) => f.root.offsetParent && setScope(to || (scope === "world" ? "europe" : "world")));

  let mapKey = "";
  const paint = (rebuild) => {
    scopes.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.s === scope));
    need(() => paint(true));
    if (!report || !world) {
      mapBox.style.display = side.style.display = tanks.style.display = "none";
      head.innerHTML = `<div class="empty"><div>Asking EuroOilWatch, UKOilWatch and World Oil Monitor…</div></div>`;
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
    sel[scope] = Math.min(sel[scope], Math.max(0, list.length - 1));
    const picked = list[sel[scope]] || "";
    f.sub.textContent = scope === "world" ? "strategic reserves around the world" : "days of fuel in stock, Europe";
    paintHead(head, r, scope);
    const key = `${scope}|${mapBox.clientWidth}x${mapBox.clientHeight}`;
    if (rebuild || key !== mapKey) {
      mapKey = key;
      buildMap(svg, mapBox, r, scope, pick, tip);
    }
    markMap(svg, r, scope, picked);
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
  if (scope === "world") {
    const total = r.reserves.reduce((a, x) => a + x.mbbl, 0);
    head.innerHTML = `<span class="oil-legend"><i style="background:${SIGNAL}"></i>bubble: size of the reserve</span>
      <span class="oil-kpi"><b class="num">${amount(total)}</b> million barrels held by ${r.reserves.length} governments</span>`;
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

function tint(r, scope, code) {
  if (scope === "world") {
    if (reserve(r, code)) return SIGNAL;
  }
  const c = country(r, code);
  return c ? LEVEL[c.level] : null;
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
    out += `<path class="oil-land${col ? " has" : ""}" data-code="${s.code}" d="${d}"${style}/>`;
  }
  // Markers: reserve bubbles on the world map, level dots in Europe.
  const max = Math.max(1, ...r.reserves.map((x) => x.mbbl));
  const marks = scope === "world" ? r.reserves : r.countries;
  const labels = [];
  for (const m of marks) {
    const s = world.find((x) => x.code === m.code);
    if (!s) continue;
    const [x, y] = P(...s.marker);
    if (scope === "world") {
      const rad = (0.012 + 0.07 * Math.sqrt(m.mbbl / max)) * h;
      out += `<g class="oil-mark bubble" data-code="${m.code}"><circle cx="${x}" cy="${y}" r="${rad.toFixed(1)}"/><circle class="dot" cx="${x}" cy="${y}" r="2.4"/></g>`;
      labels.push({ code: m.code, x, y: y - rad - 5, text: `${m.code} ${amount(m.mbbl)}` });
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

  const name = (code) => world.find((s) => s.code === code)?.name || code;
  svg.onmousemove = (e) => {
    const code = e.target.closest("[data-code]")?.dataset.code;
    if (!code) return (tip.style.display = "none");
    const c = country(r, code);
    const x = reserve(r, code);
    let body = `<b>${esc(c?.name || x?.country || name(code))}</b>`;
    if (c) body += `<div><span style="color:${LEVEL[c.level]}">●</span> ${c.average_days == null ? "not reported" : `${c.average_days.toFixed(1)} days of fuel`}</div>`;
    if (x) body += `<div><span style="color:${SIGNAL}">●</span> ${amount(x.mbbl)} million barrels in reserve</div>`;
    if (!c && !x) body += `<div class="dim">No figures from these sources</div>`;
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

function markMap(svg, r, scope, picked) {
  svg.querySelectorAll("[data-code]").forEach((n) => n.classList.toggle("on", n.dataset.code === picked));
  // The picked country's label always shows, and its shape draws on top.
  const land = svg.querySelector(`.oil-land[data-code="${picked}"]`);
  if (land) land.parentNode.insertBefore(land, svg.querySelector(".oil-mark"));
  svg.querySelectorAll(".oil-mark.on, .oil-label.on").forEach((n) => n.parentNode.appendChild(n));
}

// ----------------------------------------------------------------- tanks

/** A tank: a glass cylinder with oil filled to `fill`, a dashed line at
 * `line`, the label under it. */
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
  const lineY = line == null ? null : bot - body * line;
  return `<svg viewBox="0 0 ${W} ${H}" class="tank${on ? " on" : ""}" style="--c:${col}">
    <defs>
      <linearGradient id="g${id}" x1="0" x2="1"><stop offset="0" stop-color="${col}" stop-opacity=".55"/><stop offset=".38" stop-color="${col}"/><stop offset="1" stop-color="${col}" stop-opacity=".45"/></linearGradient>
      <linearGradient id="s${id}" x1="0" x2="1"><stop offset="0" stop-color="#fff" stop-opacity=".02"/><stop offset=".3" stop-color="#fff" stop-opacity=".09"/><stop offset="1" stop-color="#fff" stop-opacity=".01"/></linearGradient>
    </defs>
    <path class="t-shell" d="${shell(top, bot)}"/>
    ${fill > 0 ? `<path class="t-oil" d="${shell(level, bot)}" fill="url(#g${id})"/><ellipse class="t-surface" cx="${x + w / 2}" cy="${level}" rx="${w / 2}" ry="${ry}"/>` : ""}
    ${lineY != null ? `<line class="t-ref" x1="${x + 3}" x2="${x + w - 3}" y1="${lineY}" y2="${lineY}"/>` : ""}
    <path class="t-glass" d="${shell(top, bot)}" fill="url(#s${id})"/>
    <ellipse class="t-lid" cx="${x + w / 2}" cy="${top}" rx="${w / 2}" ry="${ry}"/>
  </svg>`;
}

function tankOf(r, scope, code) {
  const x = reserve(r, code);
  if (scope === "world" && x) {
    const max = Math.max(1, ...r.reserves.map((y) => y.mbbl));
    return { fill: x.mbbl / max, line: null, col: SIGNAL, label: code, value: x.mbbl >= 1000 ? `${(x.mbbl / 1000).toFixed(2)}bn` : `${amount(x.mbbl)}M` };
  }
  const c = country(r, code);
  return {
    fill: c?.average_days != null ? c.average_days / FULL_DAYS : 0,
    line: REFERENCE / FULL_DAYS,
    col: LEVEL[c?.level || "unknown"],
    label: code,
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
        return `<button class="tank-cell" data-code="${code}" title="${esc(country(r, code)?.name || reserve(r, code)?.country || code)}">
          ${tankSvg(`${scope}${i}`, t.fill, t.line, t.col, false)}
          <span class="t-code">${esc(t.label)}</span><span class="t-val num" style="color:${t.col}">${esc(t.value)}</span></button>`;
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

function spark(points, w = 300, h = 70) {
  if (points.length < 2) return "";
  const vals = points.map((p) => p[1]);
  const lo = Math.min(...vals);
  const hi = Math.max(...vals);
  const span = hi - lo || 1;
  const xy = vals.map((v, i) => [(i / (vals.length - 1)) * w, h - 4 - ((v - lo) / span) * (h - 8)]);
  const line = xy.map(([x, y], i) => `${i ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`).join("");
  return `<svg class="oil-spark" viewBox="0 0 ${w} ${h}" preserveAspectRatio="none">
    <defs><linearGradient id="sprfill" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="${SIGNAL}" stop-opacity=".35"/><stop offset="1" stop-color="${SIGNAL}" stop-opacity="0"/></linearGradient></defs>
    <path d="${line}L${w},${h}L0,${h}Z" fill="url(#sprfill)"/><path d="${line}" fill="none" stroke="${SIGNAL}" stroke-width="1.6" vector-effect="non-scaling-stroke"/></svg>
    <div class="oil-axis num"><span>${esc(points[0][0].slice(0, 4))}</span><span>${amount(lo)}–${amount(hi)} M bbl</span><span>${esc(points[points.length - 1][0])}</span></div>`;
}

function paintSide(side, r, scope, picked) {
  const c = country(r, picked);
  const x = reserve(r, picked);
  const name = c?.name || x?.country || world.find((s) => s.code === picked)?.name || picked;
  let h = `<div class="oil-title"><span>${esc(name)}</span>${c ? `<span class="oil-level" style="--c:${LEVEL[c.level]}">${LEVEL_NAME[c.level]}</span>` : ""}</div>`;
  if (c) {
    h += `<div class="oil-big"><b class="num" style="color:${LEVEL[c.level]}">${c.average_days == null ? "–" : c.average_days.toFixed(1)}</b> days of fuel on average</div>
      <div class="dim">${esc(c.period)} · ${esc(c.source.split(" Table")[0].split(" nrg_")[0])}</div><div class="oil-fuels">`;
    for (const fu of c.fuels) {
      h += `<div class="oil-fuel"><span>${esc(fu.label)}</span>${gauge(fu.days == null ? 0 : fu.days / FULL_DAYS, REFERENCE / FULL_DAYS, LEVEL[fu.level])}<span class="num" style="color:${LEVEL[fu.level]}">${fu.days == null ? "–" : fu.days.toFixed(0) + "d"}</span></div>`;
      if (fu.stock_kt != null && fu.use_kt != null) h += `<div class="oil-sub num">${amount(fu.stock_kt)} kt held · ${amount(fu.use_kt)} kt a month</div>`;
    }
    h += `</div><div class="oil-note">┆ ${c.code === "GB" ? "90 days: the IEA reference line, not the UK's legal test" : "90 days: the EU's minimum stock"}</div>`;
  }
  if (x) {
    const max = Math.max(1, ...r.reserves.map((y) => y.mbbl));
    h += `<h4>Strategic reserve</h4>
      <div class="oil-big"><b class="num">${amount(x.mbbl)}</b> million barrels${x.days_imports != null ? ` · <b class="num">${x.days_imports.toFixed(0)}</b> days of imports` : ""}</div>
      ${gauge(x.mbbl / max, null, SIGNAL)}
      <div class="dim">${esc(x.holder)}</div>
      <div class="dim">${esc(x.as_of)} · ${esc(x.source)}${x.estimated ? " · estimate" : ""}</div>
      ${x.note ? `<div class="oil-sub">${esc(x.note)}</div>` : ""}`;
  }
  if ((scope === "world" || picked === "US") && r.us) {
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
  } else if (r.hub) {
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
