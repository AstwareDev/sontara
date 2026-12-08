// The supply chain map, as in the terminal app (supply TICKER), drawn the
// way the Sontara app screens show it:
//
//   Map    suppliers on the left, the company in the middle, customers on
//          the right, joined by curves coloured by kind of business. A
//          line's weight says how much the link matters; solid lines are
//          stated by the companies or a filing, dashed and dotted ones are
//          press reports, inference or Finnhub's unchecked lists.
//   Tree   the whole chain, five steps up and down.
//
// Every link keeps its mark (● filed, ◐ announced, ◆ 10-K quote,
// ○ reported, ◌ inferred, ◇ Finnhub) and its source, shown on the right.
//
// Keys: ↑ ↓ pick, ← → suppliers or customers, Enter maps the picked
// company, Backspace goes back, Space switches map and tree.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { isCrypto, nameOf, needFundamentals, newTab, pub, pushWants, quote, state, sub, tab, toast, view } from "./store.js";
import { logo } from "./logo.js";
import { el, empty, frame, painter } from "./ui.js";

const esc = fmt.esc;
const svgNs = "http://www.w3.org/2000/svg";

// Kinds of business, folded into the brand's eight categorical series
// (fixed order, never cycled). Sky is a data hue only.
const FAMILY = [
  { name: "Chips and memory", color: "#6f86ff", sectors: ["chips", "foundry", "memory"] },
  { name: "Assembly and servers", color: "#e57a35", sectors: ["assembly", "servers"] },
  { name: "AI and cloud", color: "#a57cf2", sectors: ["lab", "cloud"] },
  { name: "Power and sites", color: "#1d9460", sectors: ["power", "site"] },
  { name: "Devices and sellers", color: "#ea6ca8", sectors: ["devices", "telecom", "auto"] },
  { name: "Materials and batteries", color: "#b98a0e", sectors: ["materials", "battery"] },
  { name: "Parts and displays", color: "#4f9fd8", sectors: ["components", "display"] },
  { name: "Chipmaking tools", color: "#e05a4e", sectors: ["equipment"] },
];
const OTHER = { name: "Other", color: "#80858f", sectors: ["other"] };
const familyOf = (sector) => FAMILY.find((f) => f.sectors.includes(sector)) || OTHER;

const SECTOR = {
  lab: "AI lab", cloud: "Cloud", site: "Data center sites", power: "Power", servers: "Servers", assembly: "Assembly",
  devices: "Devices", auto: "Cars", chips: "Chips", components: "Components", display: "Displays", battery: "Batteries",
  memory: "Memory", materials: "Materials", foundry: "Foundry", equipment: "Chipmaking tools", telecom: "Carriers",
  other: "Other",
};
const SUPPLIES = {
  lab: "AI models", cloud: "Cloud compute", site: "Data center sites", power: "Power", servers: "Servers and racks",
  assembly: "Assembly", devices: "Devices", auto: "Vehicles", chips: "Chips", components: "Components",
  display: "Displays", battery: "Batteries", memory: "Memory", materials: "Materials", foundry: "Chip manufacturing",
  equipment: "Chipmaking tools", telecom: "Sales channels", other: "Other",
};
const BUYERS = {
  lab: "AI labs", cloud: "Clouds", site: "Data center sites", power: "Power companies", servers: "Server makers",
  assembly: "Assemblers", devices: "Device makers", auto: "Carmakers", chips: "Chip companies",
  components: "Component makers", display: "Display makers", battery: "Battery makers", memory: "Memory makers",
  materials: "Materials", foundry: "Foundries", equipment: "Tool makers", telecom: "Carriers and sellers", other: "Others",
};
const COUNTRY = {
  US: "United States", TW: "Taiwan", JP: "Japan", KR: "South Korea", CN: "China", NL: "Netherlands", DE: "Germany",
  GB: "United Kingdom", IN: "India", AU: "Australia", TH: "Thailand", FR: "France", CH: "Switzerland", CA: "Canada",
  IL: "Israel", SG: "Singapore", MY: "Malaysia", VN: "Vietnam", MX: "Mexico", SE: "Sweden", FI: "Finland",
  BE: "Belgium", IE: "Ireland", CL: "Chile", AR: "Argentina", ID: "Indonesia", PH: "Philippines",
};

// Confidence marks: colour, and how the line is drawn.
const MARK = {
  filed: { color: "#3acf85", dash: "", alpha: 0.62 },
  announced: { color: "#eeece7", dash: "", alpha: 0.55 },
  extracted: { color: "#a57cf2", dash: "", alpha: 0.5 },
  reported: { color: "#a6aab2", dash: "5 4", alpha: 0.42 },
  inferred: { color: "#80858f", dash: "1.5 4", alpha: 0.38 },
  finnhub: { color: "#e57a35", dash: "1.5 4", alpha: 0.36 },
};
// The terminal's ● ◐ ◆ ○ ◌ ◇, drawn, since the app's fonts lack some.
const SHAPE = {
  filed: '<circle cx="6" cy="6" r="4.2" fill="currentColor"/>',
  announced: '<circle cx="6" cy="6" r="4" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M6 2a4 4 0 0 0 0 8z" fill="currentColor"/>',
  extracted: '<path d="M6 1.4 10.6 6 6 10.6 1.4 6z" fill="currentColor"/>',
  reported: '<circle cx="6" cy="6" r="4" fill="none" stroke="currentColor" stroke-width="1.3"/>',
  inferred: '<circle cx="6" cy="6" r="4" fill="none" stroke="currentColor" stroke-width="1.3" stroke-dasharray="1.6 1.9"/>',
  finnhub: '<path d="M6 1.8 10.2 6 6 10.2 1.8 6z" fill="none" stroke="currentColor" stroke-width="1.3"/>',
};
const markSvg = (conf) => `<svg class="sc-mark" viewBox="0 0 12 12" style="color:${MARK[conf].color}" aria-label="${conf}">${SHAPE[conf]}</svg>`;
/** How much a link matters: three steps, as the terminal's ▰▰▱. */
const meter = (strength) => `<span class="sc-meter" title="${strength}">${[0, 1, 2].map((k) => `<i class="${k < { critical: 3, major: 2, minor: 1 }[strength] ? "f" : ""}"></i>`).join("")}</span>`;
const WIDTH = { critical: 3.4, major: 2, minor: 1.1 };
const PRICED = 20; // live prices for at most this many companies on the map

// ------------------------------------------------------------------ data

const chains = new Map(); // root -> { ok, at } | { err, at }
const asking = new Set();

function need(root, name, repaint) {
  const c = chains.get(root);
  // Ask again after an hour, or a minute after a failure, or soon while a
  // source is still being read.
  const waiting = c?.ok?.sources.some((s) => s.state === "waiting");
  const wait = c?.err ? 60e3 : waiting ? 20e3 : 3600e3;
  if (asking.has(root) || (c && Date.now() - c.at < wait)) return;
  asking.add(root);
  call("supply", { symbol: root, name: name || null })
    .then((ok) => chains.set(root, { ok, at: Date.now() }))
    .catch((e) => chains.set(root, { err: String(e?.message ?? e), at: Date.now() }))
    .finally(() => {
      asking.delete(root);
      repaint();
    });
}

const groupOf = (e, up) => e.link.part || (up ? SUPPLIES : BUYERS)[e.other.sector] || "Other";
/** The short name on a card: the US ticker, else the home listing, else none. */
const tickerOf = (c) => c.quote || c.listing || "";
const filingsUrl = (q) => `https://www.sec.gov/cgi-bin/browse-edgar?action=getcompany&CIK=${encodeURIComponent(q)}&owner=include&count=40`;

/** A live price and change for a company, or "" for private ones and
 * ones no feed has priced yet. */
function priceHtml(c, big = false) {
  const q = c.quote && quote(c.quote);
  if (!q || !q.price) return "";
  const cls = q.change_pct >= 0 ? "up" : "down";
  const arrow = q.change_pct >= 0 ? "▲" : "▼";
  return big
    ? `<span class="sc-big num">${fmt.price(q.price)}</span><span class="num ${cls}">${arrow} ${fmt.pct(q.change_pct)}</span>`
    : `<span class="num ${cls}">${arrow}${Math.abs(q.change_pct).toFixed(1)}%</span>`;
}

// ------------------------------------------------------------------ panel

// Layout of the canvas, in world pixels.
const NW = 200, NH = 38, GAP = 6, GH = 24, GG = 10, LANE = 230, RW = 230, RH = 96;

/** A round logo for a company: its real logo when it has a US ticker, else
 * its initials (never a guess at a ticker). */
function badge(co, size) {
  if (co.quote) return logo(co.quote, size);
  const words = co.name.replace(/[^A-Za-z0-9 ]/g, "").split(/\s+/).filter(Boolean);
  const s = document.createElement("span");
  s.className = "logo";
  s.style.width = s.style.height = size + "px";
  s.style.fontSize = Math.round(size * 0.4) + "px";
  s.textContent = ((words[0]?.[0] || "") + (words[1]?.[0] || words[0]?.[1] || "")).toUpperCase() || "·";
  let h = 0;
  for (const ch of co.name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  s.style.setProperty("--hue", String(225 + (h % 60)));
  return s;
}

export function supply(opts) {
  const f = frame("supply", "Supply chain", opts);
  f.body.classList.add("sc-body");
  const modes = el(`<div class="tabs"><button class="tab" data-m="map">Map</button><button class="tab" data-m="tree">Tree</button></div>`);
  modes.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setMode(b.dataset.m)));
  f.controls.append(modes);

  f.body.innerHTML = `<div class="sc-stage"></div>`;
  const stage = f.body.querySelector(".sc-stage");

  let mode = localStorage.getItem("sontara.supply.mode") === "tree" ? "tree" : "map";
  // Where the map is centred, and how it got there (for Backspace).
  let back = [];
  let lastRoot = "";
  const sel = { side: "up", up: 0, down: 0, tree: 0 };
  /** Canvas state: the popup, and where the map sits (x, y, zoom k). */
  const ui = { open: false, x: 0, y: 0, k: 1, moved: false, size: [0, 0], lay: null };

  /** The company in the middle: the tab's ticker, unless the map was
   * followed to a company without one. */
  const rootOf = () => {
    const t = tab();
    if (!t) return "AAPL";
    return t.root && t.root.of === t.symbol ? t.root.id : t.symbol;
  };
  const setMode = (m) => {
    mode = m;
    ui.open = false;
    localStorage.setItem("sontara.supply.mode", m);
    paint(true);
  };

  /** Centres the map on another company, remembering where it was. */
  const follow = (company, remember = true) => {
    const t = tab();
    if (!t || !company) return;
    const from = rootOf();
    if (company.id === from) return;
    if (remember) back.push(from);
    lastRoot = company.quote || company.id;
    sel.up = sel.down = sel.tree = 0;
    sel.side = "up";
    ui.open = false;
    if (company.quote) {
      t.symbol = company.quote;
      delete t.root;
      state.symbol = company.quote;
      needFundamentals(company.quote);
    } else {
      t.root = { id: company.id, of: t.symbol };
    }
    pub("tabs");
    pushWants();
    paint(true);
  };
  const goBack = () => {
    const id = back.pop();
    if (!id) return toast("This is where the map started.", false);
    const c = chains.get(id)?.ok?.root || { id, quote: /^[A-Z0-9.\-]{1,8}$/.test(id) ? id : null };
    follow(c, false);
  };

  const list = (c) => (mode === "tree" ? treeRows(c) : sel.side === "up" ? c.suppliers : c.customers);
  /** The highlighted link, in either view: { edge, up }. */
  const picked = (c) => {
    if (mode === "tree") {
      const r = treeRows(c)[sel.tree];
      return r ? { edge: r.edge, up: r.up, repeat: r.repeat } : null;
    }
    const up = sel.side === "up";
    const l = up ? c.suppliers : c.customers;
    const i = sel[sel.side];
    return l[i] ? { edge: l[i], up } : null;
  };

  sub("supply-key", (k) => {
    if (!f.root.offsetParent) return;
    const c = chains.get(rootOf())?.ok;
    if (k === " ") return setMode(mode === "map" ? "tree" : "map");
    if (k === "Backspace") return goBack();
    if (k === "Escape") {
      ui.open = false;
      return paint(false);
    }
    if (!c) return;
    if (k === "ArrowLeft" || k === "ArrowRight") {
      if (mode === "tree") return;
      const want = k === "ArrowLeft" ? "up" : "down";
      if ((want === "up" ? c.suppliers : c.customers).length) sel.side = want;
      ui.open = true;
      paint(false);
      return reveal();
    }
    if (k === "Enter") {
      const p = picked(c);
      return p && follow(p.edge.other);
    }
    const step = { ArrowUp: -1, ArrowDown: 1, PageUp: -8, PageDown: 8 }[k];
    if (!step) return;
    const n = list(c).length;
    const key = mode === "tree" ? "tree" : sel.side;
    sel[key] = Math.max(0, Math.min(n - 1, sel[key] + step));
    ui.open = true;
    paint(false);
    reveal();
  });

  // ------------------------------------------------------------ painting

  let built = ""; // what the stage was last built for
  const message = (html) => {
    built = "";
    stage.className = "sc-stage";
    stage.innerHTML = empty(html);
  };
  const paint = (rebuild) => {
    modes.querySelectorAll(".tab").forEach((b) => b.classList.toggle("active", b.dataset.m === mode));
    const root = rootOf();
    if (root !== lastRoot) {
      // A new ticker typed into the tab starts a fresh trail.
      if (!rebuild && lastRoot) back = [];
      lastRoot = root;
      rebuild = true;
    }
    if (isCrypto(root)) {
      return message(`<b>${esc(root)}</b> is a coin, so it has no suppliers to map.<br><span class="dim">Try a company: NVDA, AAPL, TSM or Anthropic.</span>`);
    }
    need(root, nameOf(root), () => paint(true));
    const got = chains.get(root);
    if (!got) return message(`Reading the supply chain of <b>${esc(root)}</b>…<br><span class="dim">The curated map, the latest annual report from SEC EDGAR, and Finnhub.</span>`);
    if (got.err) return message(`Couldn't map ${esc(root)}.<br><span class="dim">${esc(got.err)}</span>`);
    const c = got.ok;
    sel.up = Math.min(sel.up, Math.max(0, c.suppliers.length - 1));
    sel.down = Math.min(sel.down, Math.max(0, c.customers.length - 1));
    sel.tree = Math.min(sel.tree, Math.max(0, treeRows(c).length - 1));
    if (!c.suppliers.length && c.customers.length) sel.side = "down";

    f.sub.textContent = c.curated ? `curated map as of ${c.as_of}` : "from filings and Finnhub";
    const key = `${mode}|${c.root.id}|${got.at}`;
    if (rebuild || key !== built) {
      built = key;
      ui.open = false;
      stage.innerHTML = `<div class="sc-pop" hidden></div>`;
      if (mode === "map") buildMap(stage, c, ui, api);
      else buildTree(stage, c, ui, api);
      overlays(stage, c, back, (i) => {
        // A breadcrumb: go back to that step, dropping the ones after it.
        const id = back[i];
        back = back.slice(0, i);
        follow(chains.get(id)?.ok?.root || { id, quote: id }, false);
      });
      wantPrices(c);
    }
    markPicked(stage, mode, sel, ui);
    popup(stage, c, ui.open ? picked(c) : null, follow, ui, mode);
  };
  const api = {
    pick(where, i) {
      if (where === "tree") sel.tree = i;
      else {
        sel.side = where;
        sel[where] = i;
      }
      const same = ui.open && ((where === "tree" ? sel.tree : sel[where]) === i);
      ui.open = !(same && ui.last === `${where}|${i}`);
      ui.last = ui.open ? `${where}|${i}` : "";
      paint(false);
    },
    close() {
      if (!ui.open) return;
      ui.open = false;
      ui.last = "";
      paint(false);
    },
    follow,
    place: () => placePopup(stage, ui, mode),
  };
  /** Brings the picked card into view (pans the map, scrolls the tree). */
  const reveal = () => {
    if (mode === "tree") stage.querySelector(".sc-tree-row.on")?.scrollIntoView({ block: "nearest" });
    else {
      const n = stage.querySelector(".sc-node.on");
      const world = stage.querySelector(".sc-world");
      if (n && world) {
        const x = n.offsetLeft, y = n.offsetTop + NH / 2;
        const sy = ui.y + y * ui.k, sx = ui.x + x * ui.k;
        const [w, h] = [stage.clientWidth, stage.clientHeight];
        if (sy < 90 || sy > h - 90) ui.y = h / 2 - y * ui.k;
        if (sx < 20 || sx + NW * ui.k > w - 20) ui.x = w / 2 - (x + NW / 2) * ui.k;
        world.style.transform = `translate(${ui.x}px, ${ui.y}px) scale(${ui.k})`;
      }
    }
    placePopup(stage, ui, mode);
  };

  sub("view", () => {
    if (view() === "supply") paint(false);
  });
  sub("tabs", () => f.root.offsetParent && paint(false));
  sub("quotes", painter(() => {
    if (!f.root.offsetParent) return;
    const c = chains.get(rootOf())?.ok;
    if (c) paintPrices(stage, c);
  }));
  new ResizeObserver(() => {
    if (!f.root.offsetParent) return;
    if (mode === "map" && !ui.moved) fit(stage, ui);
    placePopup(stage, ui, mode);
  }).observe(stage);
  paint(true);
  return f.root;
}

/** Asks for live prices for the companies on the map, centre first. */
function wantPrices(c) {
  const out = [];
  for (const co of [c.root, ...c.suppliers.map((e) => e.other), ...c.customers.map((e) => e.other)]) {
    if (co.quote && !out.includes(co.quote)) out.push(co.quote);
  }
  state.supplyQuotes = out.slice(0, PRICED);
  pushWants();
}

// -------------------------------------------------------------- overlays

/** The small things floating over the canvas: where we are, the key to the
 * colours and lines, and the sources. Nothing else. */
function overlays(stage, c, back, crumb) {
  const r = c.root;
  const n = back.length;
  const skip = Math.max(0, n - 3);
  const trail = back
    .slice(skip)
    .map((id, k) => `<button class="sc-crumb" data-i="${skip + k}">${esc(chains.get(id)?.ok?.root.name || id)}</button><span class="faint">›</span>`)
    .join("");
  const s = c.suppliers;
  const byCountry = new Map();
  for (const e of s) if (e.other.country) byCountry.set(e.other.country, (byCountry.get(e.other.country) || 0) + 1);
  const [topC, topN] = [...byCountry].sort((a, b) => b[1] - a[1])[0] || ["", 0];
  const heavy = s.length >= 4 && topN / s.length >= 0.4;
  const meta = [
    `${s.length} suppliers`,
    `${c.customers.length} customers`,
    heavy ? `<span class="warn">${Math.round((topN / s.length) * 100)}% in ${esc(COUNTRY[topC] || topC)}</span>` : "",
  ].filter(Boolean).join(" · ");
  const hud = el(`<div class="sc-hud">
    ${n ? `<div class="sc-trail">${skip ? `<span class="faint">… ›</span>` : ""}${trail}</div>` : ""}
    <div class="sc-hud-title"><b>${esc(r.name)}</b><span class="dim">${esc(tickerOf(r))}</span></div>
    <div class="sc-hud-meta num">${meta}</div>
  </div>`);
  hud.querySelectorAll(".sc-crumb").forEach((b) => (b.onclick = () => crumb(Number(b.dataset.i))));

  const seen = new Set([r, ...s.map((e) => e.other), ...c.customers.map((e) => e.other)].map((x) => familyOf(x.sector)));
  const fams = [...FAMILY, OTHER].filter((x) => seen.has(x));
  const marks = c.legend.map((m) => `<span title="${esc(m.explain)}">${markSvg(m.key)}${esc(m.label)}</span>`).join("");
  const legend = el(`<div class="sc-legend">
    <div class="sc-kinds">${fams.map((x) => `<span><i style="background:${x.color}"></i>${esc(x.name)}</span>`).join("")}</div>
    <div class="sc-marks">${marks}</div>
  </div>`);

  const dot = { ok: "var(--up)", error: "var(--down)", waiting: "var(--warn)", off: "var(--faint)" };
  const src = el(`<div class="sc-src">
    <button class="sc-src-btn">Sources ${c.sources.map((x) => `<i style="background:${dot[x.state]}"></i>`).join("")}</button>
    <div class="sc-src-menu" hidden>${c.sources
      .map((x) => `<div><i style="background:${dot[x.state]}"></i><b>${esc(x.name)}</b><span class="dim">${esc(x.text)}</span>${x.url ? ` <a href="#" data-url="${esc(x.url)}">open</a>` : ""}</div>`)
      .join("")}</div>
  </div>`);
  const menu = src.querySelector(".sc-src-menu");
  src.querySelector(".sc-src-btn").onclick = () => (menu.hidden = !menu.hidden);
  src.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
    ev.preventDefault();
    call("open_link", { url: a.dataset.url }).catch(toast);
  }));
  stage.append(hud, legend, src);
}

// ------------------------------------------------------------------- map

/** Groups edges by part (suppliers) or kind of buyer (customers), keeping
 * the order Rust sorted them in (strongest and surest first). */
function grouped(edges, up) {
  const out = [];
  edges.forEach((e, i) => {
    const g = groupOf(e, up);
    let last = out[out.length - 1];
    if (!last || last.name !== g) out.push((last = { name: g, rows: [] }));
    last.rows.push([e, i]);
  });
  return out;
}

/** Where everything sits, in world pixels: suppliers, the company, customers. */
function layout(c) {
  const col = (edges, up, x) => {
    let y = 0;
    const nodes = [];
    const heads = [];
    grouped(edges, up).forEach((g, gi) => {
      if (gi) y += GG;
      heads.push({ name: g.name, n: g.rows.length, x, y });
      y += GH;
      for (const [e, i] of g.rows) {
        nodes.push({ e, i, x, y });
        y += NH + GAP;
      }
    });
    return { nodes, heads, h: Math.max(0, y - GAP) };
  };
  const xr = NW + LANE;
  const xd = xr + RW + LANE;
  const up = col(c.suppliers, true, 0);
  const down = col(c.customers, false, xd);
  const H = Math.max(up.h, down.h, RH);
  for (const cl of [up, down]) {
    const d = (H - cl.h) / 2;
    cl.nodes.forEach((n) => (n.y += d));
    cl.heads.forEach((h) => (h.y += d));
  }
  return { up, down, rx: xr, ry: (H - RH) / 2, W: xd + NW, H };
}

function nodeEl(e, i, where, x, y) {
  const co = e.other;
  const fam = familyOf(co.sector);
  const t = tickerOf(co);
  const b = el(`<button class="sc-node" data-w="${where}" data-i="${i}" style="left:${x}px;top:${y}px;--c:${fam.color}" title="${esc(co.name)}: ${esc(e.link.what)}">
    <span class="sc-nt"><b>${esc(co.name)}</b><span class="sc-ns"><span class="num dim">${esc(t || SECTOR[co.sector] || "")}</span><span class="sc-px num" data-q="${esc(co.quote || "")}">${priceHtml(co)}</span></span></span>
    ${markSvg(e.link.confidence)}
  </button>`);
  b.prepend(badge(co, 26));
  return b;
}

function buildMap(stage, c, ui, api) {
  const r = c.root;
  const lay = layout(c);
  ui.lay = lay;
  stage.className = "sc-stage sc-map";
  const world = el(`<div class="sc-world" style="width:${lay.W}px;height:${lay.H}px"></div>`);
  const svg = document.createElementNS(svgNs, "svg");
  svg.setAttribute("class", "sc-links");
  svg.setAttribute("width", lay.W);
  svg.setAttribute("height", lay.H);
  world.append(svg);

  // Links meet the centre card spread down its edge, so a bundle reads as
  // many links, not one.
  const link = (n, up, count, k) => {
    const spread = Math.min(RH - 24, count * 3.5);
    const ty = lay.ry + RH / 2 + (count > 1 ? (k / (count - 1) - 0.5) * spread : 0);
    const [x1, x2] = up ? [n.x + NW, lay.rx] : [lay.rx + RW, n.x];
    const y1 = up ? n.y + NH / 2 : ty;
    const y2 = up ? ty : n.y + NH / 2;
    const dx = (x2 - x1) * 0.5;
    const p = document.createElementNS(svgNs, "path");
    const m = MARK[n.e.link.confidence];
    p.setAttribute("d", `M${x1} ${y1} C${x1 + dx} ${y1} ${x2 - dx} ${y2} ${x2} ${y2}`);
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", familyOf(n.e.other.sector).color);
    p.setAttribute("stroke-opacity", m.alpha);
    p.setAttribute("stroke-width", WIDTH[n.e.link.strength]);
    p.setAttribute("stroke-linecap", "round");
    if (m.dash) p.setAttribute("stroke-dasharray", m.dash);
    p.dataset.w = up ? "up" : "down";
    p.dataset.i = n.i;
    p.setAttribute("class", "sc-link");
    svg.append(p);
  };
  lay.up.nodes.forEach((n, k) => link(n, true, lay.up.nodes.length, k));
  lay.down.nodes.forEach((n, k) => link(n, false, lay.down.nodes.length, k));

  const lane = (cl, where, title, align) => {
    const x = cl.heads[0]?.x ?? (where === "up" ? 0 : lay.W - NW);
    world.append(el(`<div class="sc-lane" style="left:${x}px;width:${NW}px;text-align:${align}">${title}</div>`));
    for (const h of cl.heads) {
      world.append(el(`<div class="sc-group-name" style="left:${h.x}px;top:${h.y}px;width:${NW}px"><span>${esc(h.name)}</span><span class="num">${h.n}</span></div>`));
    }
    for (const n of cl.nodes) {
      const b = nodeEl(n.e, n.i, where, n.x, n.y);
      b.onclick = () => !ui.dragged && api.pick(where, n.i);
      b.ondblclick = () => api.follow(n.e.other);
      b.onmouseenter = () => hot(where, n.i, true);
      b.onmouseleave = () => hot(where, n.i, false);
      world.append(b);
    }
  };
  const hot = (where, i, on) => svg.querySelector(`.sc-link[data-w="${where}"][data-i="${i}"]`)?.classList.toggle("hot", on);
  if (lay.up.nodes.length) lane(lay.up, "up", "Suppliers <span>what flows in</span>", "left");
  else world.append(el(`<div class="sc-none" style="left:0;top:${lay.H / 2 - 10}px">No suppliers on record.</div>`));
  if (lay.down.nodes.length) lane(lay.down, "down", "Customers <span>where it goes</span>", "right");
  else world.append(el(`<div class="sc-none" style="left:${lay.W - NW}px;top:${lay.H / 2 - 10}px">No customers on record.</div>`));

  const fam = familyOf(r.sector);
  const rootEl = el(`<div class="sc-root" style="left:${lay.rx}px;top:${lay.ry}px;width:${RW}px;height:${RH}px;--c:${fam.color}">
    <div class="sc-root-top"><span class="sc-root-name">${esc(r.name)}</span></div>
    <div class="sc-root-sub"><span class="num">${esc(tickerOf(r) || r.id)}</span><span class="sc-px num" data-q="${esc(r.quote || "")}">${priceHtml(r)}</span></div>
    <div class="sc-root-role">${esc(r.role || SECTOR[r.sector] || "")}</div>
  </div>`);
  rootEl.prepend(badge(r, 36));
  world.append(rootEl);
  stage.prepend(world);

  const zoom = el(`<div class="sc-zoom"><button data-z="in" title="Zoom in">+</button><button data-z="out" title="Zoom out">−</button><button data-z="fit" title="Fit to window">Fit</button><span class="sc-hint">scroll to zoom · drag to pan</span></div>`);
  stage.append(zoom);

  ui.moved = false;
  ui.dragged = false;
  fit(stage, ui);

  zoom.onclick = (ev) => {
    const z = ev.target.dataset?.z;
    if (!z) return;
    if (z === "fit") {
      ui.moved = false;
      fit(stage, ui);
    } else {
      zoomAt(stage, ui, stage.clientWidth / 2, stage.clientHeight / 2, z === "in" ? 1.25 : 0.8);
    }
    api.place();
  };
  // Scroll zooms; drag pans. A click on empty
  // canvas closes the popup.
  stage.onwheel = (ev) => {
    if (ev.target.closest(".sc-pop, .sc-src-menu")) return;
    ev.preventDefault();
    const b = stage.getBoundingClientRect();
    // Scroll zooms toward the cursor; pinch (ctrl) is finer; shift-scroll pans sideways.
    const dy = ev.deltaMode === 1 ? ev.deltaY * 16 : ev.deltaY;
    if (ev.shiftKey && !ev.ctrlKey) {
      ui.x -= dy || ev.deltaX;
      ui.moved = true;
      apply(stage, ui);
    } else zoomAt(stage, ui, ev.clientX - b.left, ev.clientY - b.top, Math.exp(-dy * (ev.ctrlKey ? 0.01 : 0.0018)));
    api.place();
  };
  stage.onpointerdown = (ev) => {
    if (ev.button !== 0 || ev.target.closest(".sc-pop, .sc-hud, .sc-legend, .sc-zoom, .sc-src")) return;
    const sx = ev.clientX, sy = ev.clientY, ox = ui.x, oy = ui.y;
    ui.dragged = false;
    const move = (e) => {
      if (!ui.dragged && Math.hypot(e.clientX - sx, e.clientY - sy) < 4) return;
      ui.dragged = true;
      ui.moved = true;
      ui.x = ox + e.clientX - sx;
      ui.y = oy + e.clientY - sy;
      stage.classList.add("grab");
      apply(stage, ui);
      api.place();
    };
    const up = (e) => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      stage.classList.remove("grab");
      if (!ui.dragged && !e.target.closest?.(".sc-node, .sc-root")) api.close();
      setTimeout(() => (ui.dragged = false), 0);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  };
  stage._chain = c;
}

function apply(stage, ui) {
  const w = stage.querySelector(".sc-world");
  if (w) w.style.transform = `translate(${ui.x}px, ${ui.y}px) scale(${ui.k})`;
}
/** Sizes the whole diagram to the window; a tall one starts at its top. */
function fit(stage, ui) {
  const lay = ui.lay;
  const w = stage.clientWidth, h = stage.clientHeight;
  if (!lay || !w || !h) return;
  // Everything in view if that stays readable; else keep text legible and
  // centre on the company (the rest is a scroll away).
  const k = Math.max(0.72, Math.min(1, (w - 48) / lay.W, (h - 150) / lay.H));
  ui.k = k;
  ui.x = (w - lay.W * k) / 2;
  ui.y = lay.H * k + 150 < h ? (h - lay.H * k) / 2 : h / 2 - (lay.ry + RH / 2) * k;
  apply(stage, ui);
}
function zoomAt(stage, ui, px, py, factor) {
  const k = Math.max(0.3, Math.min(2, ui.k * factor));
  const r = k / ui.k;
  ui.x = px - (px - ui.x) * r;
  ui.y = py - (py - ui.y) * r;
  ui.k = k;
  ui.moved = true;
  apply(stage, ui);
}

function paintPrices(stage, c) {
  const byQuote = new Map();
  for (const co of [c.root, ...c.suppliers.map((e) => e.other), ...c.customers.map((e) => e.other)]) {
    if (co.quote) byQuote.set(co.quote, co);
  }
  stage.querySelectorAll(".sc-px[data-q]").forEach((s) => {
    const co = byQuote.get(s.dataset.q);
    if (!co) return;
    // The popup's price is the big one.
    s.innerHTML = priceHtml(co, s.classList.contains("sc-pricebox"));
  });
}

function markPicked(stage, mode, sel, ui) {
  stage.querySelectorAll(".sc-node.on, .sc-tree-row.on, .sc-link.on").forEach((n) => n.classList.remove("on"));
  const links = stage.querySelector(".sc-links");
  links?.classList.toggle("has-pick", ui.open);
  if (!ui.open) return;
  const q = mode === "tree" ? `.sc-tree-row[data-i="${sel.tree}"]` : `.sc-node[data-w="${sel.side}"][data-i="${sel[sel.side]}"]`;
  stage.querySelector(q)?.classList.add("on");
  if (mode === "map") links?.querySelector(`.sc-link[data-w="${sel.side}"][data-i="${sel[sel.side]}"]`)?.classList.add("on");
}

// ------------------------------------------------------------------ tree

function treeRows(c) {
  if (!c._rows) {
    c._rows = [...c.tree_up.map((r) => ({ ...r, up: true })), ...c.tree_down.map((r) => ({ ...r, up: false }))];
  }
  return c._rows;
}

function buildTree(stage, c, ui, api) {
  stage.className = "sc-stage sc-tree";
  const rows = treeRows(c);
  const row = (r, i) => {
    const co = r.edge.other;
    const fam = familyOf(co.sector);
    const t = tickerOf(co);
    return `<button class="sc-tree-row${r.repeat ? " repeat" : ""}" data-i="${i}" style="--c:${fam.color}" title="${esc(r.edge.link.source)}">
      <span class="sc-prefix">${esc(r.prefix)}</span><span class="sc-lg"></span>
      <span class="sc-tree-name">${esc(co.name)}</span>${t ? `<span class="num dim">${esc(t)}</span>` : ""}
      <span class="sc-tree-what">${esc(groupOf(r.edge, r.up))}${r.repeat ? " · shown above" : ""}</span>
      ${meter(r.edge.link.strength)}
      ${markSvg(r.edge.link.confidence)}
    </button>`;
  };
  const upN = c.tree_up.length;
  const scroll = el(`<div class="sc-tree-scroll"><div class="sc-tree-inner">
    <div class="sc-tree-head"><span class="accent">▲</span> Upstream · what ${esc(c.root.name)} depends on, five steps deep</div>
    ${upN ? rows.slice(0, upN).map(row).join("") : `<div class="sc-none">No suppliers on record.</div>`}
    <div class="sc-tree-head"><span class="accent">▼</span> Downstream · who depends on ${esc(c.root.name)}</div>
    ${rows.length > upN ? rows.slice(upN).map((r, k) => row(r, upN + k)).join("") : `<div class="sc-none">No customers on record.</div>`}
  </div></div>`);
  scroll.querySelectorAll(".sc-tree-row").forEach((b) => {
    const i = Number(b.dataset.i);
    b.querySelector(".sc-lg").replaceWith(badge(rows[i].edge.other, 18));
    b.onclick = () => api.pick("tree", i);
    b.ondblclick = () => api.follow(rows[i].edge.other);
  });
  scroll.addEventListener("scroll", api.place, { passive: true });
  scroll.addEventListener("click", (ev) => ev.target === scroll && api.close());
  stage.prepend(scroll);
  stage._chain = c;
}

// ----------------------------------------------------------------- popup

/** The card beside the picked company: who it is, what flows, how sure we
 * are, and what to do next. */
function popup(stage, c, p, follow, ui, mode) {
  const pop = stage.querySelector(".sc-pop");
  if (!pop) return;
  if (!p) {
    pop.hidden = true;
    return;
  }
  const { edge: e, up } = p;
  const co = e.other;
  const l = e.link;
  const t = tickerOf(co);
  const where = [t, co.listing && co.listing !== t ? co.listing : "", COUNTRY[co.country] || co.country || ""].filter(Boolean).join(" · ");
  const leg = c.legend.find((m) => m.key === l.confidence);
  const row = (k, v) => (v ? `<div class="sc-kv"><span>${k}</span><span>${v}</span></div>` : "");
  const quoteText = l.confidence === "extracted";
  pop.innerHTML = `
    <div class="sc-pop-head"><span class="sc-pop-logo"></span>
      <div class="sc-pop-id"><b>${esc(co.name)}</b><span class="dim num">${esc(where)}</span></div>
      <span class="sc-pop-side">${up ? "Supplier" : "Customer"}</span></div>
    <div class="sc-pricebox sc-px" data-q="${esc(co.quote || "")}">${priceHtml(co, true) || `<span class="dim">${co.quote ? "No price yet" : "Not listed in the US: no live price"}</span>`}</div>
    ${co.role ? `<div class="sc-pop-role">${esc(co.role)}</div>` : ""}
    ${quoteText ? `<blockquote class="sc-quote">${esc(l.what)}</blockquote>` : row(up ? "Supplies" : "Buys", esc(flowText(c, l)))}
    ${row("Matters", `${meter(l.strength)} ${l.strength}`)}
    ${row("Share", esc(l.share || ""))}
    ${row("Sure", `<span title="${esc(leg?.explain || "")}">${markSvg(l.confidence)} ${esc(leg?.label || l.confidence)}</span>`)}
    ${row("Source", esc(l.source) + (l.date ? ` <span class="dim">· ${esc(l.date)}</span>` : ""))}
    ${co.note ? `<p class="sc-note">${esc(co.note)}</p>` : ""}
    <div class="sc-actions"></div>`;
  pop.querySelector(".sc-pop-logo").replaceWith(badge(co, 34));
  const acts = pop.querySelector(".sc-actions");
  const btn = (label, primary, run) => {
    const b = el(`<button class="btn${primary ? " primary" : ""}">${esc(label)}</button>`);
    b.onclick = run;
    acts.append(b);
  };
  if (!p.repeat || co.id !== c.root.id) btn("Map it", true, () => follow(co));
  if (co.quote) btn("Chart", false, () => newTab("chart", co.quote));
  if (co.quote) btn("Filings", false, () => call("open_link", { url: filingsUrl(co.quote) }).catch(toast));
  pop.hidden = false;
  placePopup(stage, ui, mode, up);
}

/** Puts the popup beside the picked card: toward the middle of the map
 * (or the open side of the tree) when there is room, else the other side. */
function placePopup(stage, ui, mode, upHint) {
  const pop = stage.querySelector(".sc-pop");
  const on = stage.querySelector(".sc-node.on, .sc-tree-row.on");
  if (!pop || pop.hidden) return;
  if (!on) {
    pop.hidden = true;
    return;
  }
  const s = stage.getBoundingClientRect();
  const r = on.getBoundingClientRect();
  if (r.bottom < s.top + 8 || r.top > s.bottom - 8) {
    pop.style.visibility = "hidden";
    return;
  }
  pop.style.visibility = "";
  const pw = pop.offsetWidth, ph = pop.offsetHeight;
  const up = mode === "tree" ? true : on.dataset.w === "up";
  const right = r.right - s.left + 14;
  const left = r.left - s.left - 14 - pw;
  const fitsR = right + pw <= s.width - 8;
  const fitsL = left >= 8;
  let x = up ? (fitsR ? right : fitsL ? left : right) : fitsL ? left : fitsR ? right : left;
  x = Math.max(8, Math.min(s.width - pw - 8, x));
  const y = Math.max(8, Math.min(s.height - ph - 8, r.top - s.top - 8));
  pop.style.left = `${x}px`;
  pop.style.top = `${y}px`;
}

/** "Displays, from Samsung to Apple": which way the goods go. In the tree
 * a link may join two companies further out. */
function flowText(c, l) {
  const name = (id) => (id === c.root.id ? c.root.name : findName(c, id));
  return `${l.part || ""}${l.part ? ", " : ""}${name(l.from)} → ${name(l.to)}`;
}
function findName(c, id) {
  for (const r of treeRows(c)) if (r.edge.other.id === id) return r.edge.other.name;
  return id;
}
