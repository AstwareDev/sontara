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

export function supply(opts) {
  const f = frame("supply", "Supply chain", opts);
  f.body.classList.add("sc-body");
  const modes = el(`<div class="tabs"><button class="tab" data-m="map">Map</button><button class="tab" data-m="tree">Tree</button></div>`);
  modes.querySelectorAll(".tab").forEach((b) => (b.onclick = () => setMode(b.dataset.m)));
  f.controls.append(modes);

  f.body.innerHTML = `
    <div class="sc-head"></div>
    <section class="sc-card sc-stage"></section>
    <aside class="sc-side"></aside>
    <div class="sc-foot"></div>`;
  const head = f.body.querySelector(".sc-head");
  const stage = f.body.querySelector(".sc-stage");
  const side = f.body.querySelector(".sc-side");
  const foot = f.body.querySelector(".sc-foot");

  let mode = localStorage.getItem("sontara.supply.mode") === "tree" ? "tree" : "map";
  // Where the map is centred, and how it got there (for Backspace).
  let back = [];
  let lastRoot = "";
  const sel = { side: "up", up: 0, down: 0, tree: 0 };

  /** The company in the middle: the tab's ticker, unless the map was
   * followed to a company without one. */
  const rootOf = () => {
    const t = tab();
    if (!t) return "AAPL";
    return t.root && t.root.of === t.symbol ? t.root.id : t.symbol;
  };
  const setMode = (m) => {
    mode = m;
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
    if (!c) return;
    if (k === "ArrowLeft" || k === "ArrowRight") {
      if (mode === "tree") return;
      const want = k === "ArrowLeft" ? "up" : "down";
      if ((want === "up" ? c.suppliers : c.customers).length) sel.side = want;
      return paint(false);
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
    paint(false);
    stage.querySelector(".on")?.scrollIntoView({ block: "nearest" });
  });

  // ------------------------------------------------------------ painting

  let built = ""; // what the stage was last built for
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
      stage.style.display = side.style.display = "none";
      head.innerHTML = empty(`<b>${esc(root)}</b> is a coin, so it has no suppliers to map.<br><span class="dim">Try a company: NVDA, AAPL, TSM or Anthropic.</span>`);
      foot.innerHTML = "";
      return;
    }
    need(root, nameOf(root), () => paint(true));
    const got = chains.get(root);
    if (!got) {
      stage.style.display = side.style.display = "none";
      head.innerHTML = empty(`Reading the supply chain of <b>${esc(root)}</b>…<br><span class="dim">The curated map, the latest annual report from SEC EDGAR, and Finnhub.</span>`);
      foot.innerHTML = "";
      return;
    }
    if (got.err) {
      stage.style.display = side.style.display = "none";
      head.innerHTML = empty(`Couldn't map ${esc(root)}.<br><span class="dim">${esc(got.err)}</span>`);
      foot.innerHTML = "";
      return;
    }
    const c = got.ok;
    stage.style.display = side.style.display = "";
    sel.up = Math.min(sel.up, Math.max(0, c.suppliers.length - 1));
    sel.down = Math.min(sel.down, Math.max(0, c.customers.length - 1));
    sel.tree = Math.min(sel.tree, Math.max(0, treeRows(c).length - 1));
    if (!c.suppliers.length && c.customers.length) sel.side = "down";

    paintHead(head, c, back, (i) => {
      // A breadcrumb: go back to that step, dropping the ones after it.
      const id = back[i];
      back = back.slice(0, i);
      const r = chains.get(id)?.ok?.root || { id, quote: id };
      follow(r, false);
    });
    f.sub.textContent = c.curated ? `curated map as of ${c.as_of}` : "from filings and Finnhub";
    const key = `${mode}|${c.root.id}|${got.at}`;
    if (rebuild || key !== built) {
      built = key;
      if (mode === "map") buildMap(stage, c, pickAt, follow, redraw);
      else buildTree(stage, c, pickAt, follow);
      wantPrices(c);
    }
    markPicked(stage, mode, sel);
    if (mode === "map") redraw();
    paintSide(side, c, picked(c), follow, mode);
    paintFoot(foot, c);
  };
  const pickAt = (where, i) => {
    if (where === "tree") sel.tree = i;
    else {
      sel.side = where;
      sel[where] = i;
    }
    paint(false);
  };
  const redraw = painter(() => drawLinks(stage, sel));

  sub("view", () => {
    if (view() === "supply") paint(false);
  });
  sub("tabs", () => f.root.offsetParent && paint(false));
  sub("quotes", painter(() => {
    if (!f.root.offsetParent) return;
    const c = chains.get(rootOf())?.ok;
    if (!c) return;
    paintPrices(stage, c);
    paintSide(side, c, picked(c), follow, mode);
  }));
  new ResizeObserver(() => f.root.offsetParent && mode === "map" && redraw()).observe(stage);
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

// ------------------------------------------------------------------ head

function paintHead(head, c, back, crumb) {
  const r = c.root;
  const n = back.length;
  const skip = Math.max(0, n - 4);
  const trail = back
    .slice(skip)
    .map((id, k) => `<button class="sc-crumb" data-i="${skip + k}">${esc(chains.get(id)?.ok?.root.name || id)}</button><span class="faint">›</span>`)
    .join("");
  const eyebrow = [tickerOf(r) || r.id, "supply chain"].join(" · ");
  head.innerHTML = `
    <div class="sc-title">
      ${n ? `<div class="sc-trail">${skip ? `<span class="faint">… ›</span>` : ""}${trail}<span class="sc-here">${esc(r.name)}</span></div>` : `<div class="sc-eyebrow">${esc(eyebrow)}</div>`}
      <h1>Who ${esc(r.name)} depends on</h1>
    </div>
    <span class="sc-lede">${esc(r.role || (c.curated ? "" : "Not in the curated map yet: links come from its annual report and Finnhub."))}</span>
    <span class="sc-counts num">${c.suppliers.length} suppliers · ${c.customers.length} customers</span>`;
  head.querySelectorAll(".sc-crumb").forEach((b) => (b.onclick = () => crumb(Number(b.dataset.i))));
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

function nodeHtml(e, i, where) {
  const co = e.other;
  const fam = familyOf(co.sector);
  const t = tickerOf(co);
  const conf = e.link.confidence;
  const extra = e.link.share ? ` · ${esc(e.link.share)}` : "";
  return `<button class="sc-node" data-w="${where}" data-i="${i}" style="--c:${fam.color}" title="${esc(co.name)}: ${esc(e.link.what)}">
    <span class="sc-dot"></span>
    <span class="sc-node-text">
      <span class="sc-node-top"><b class="num">${esc(t || co.name)}</b><span class="sc-node-what">${esc(t ? co.name : SECTOR[co.sector] || "")}${extra}</span></span>
      <span class="sc-node-sub"><span class="sc-str">${meter(e.link.strength)}${e.link.strength}</span><span class="sc-px" data-q="${esc(co.quote || "")}">${priceHtml(co)}</span></span>
    </span>
    ${markSvg(conf)}
  </button>`;
}

function columnHtml(edges, up) {
  if (!edges.length) {
    return `<div class="sc-none">${up ? "No suppliers on record." : "No customers on record."}</div>`;
  }
  return grouped(edges, up)
    .map((g) => `<div class="sc-group"><div class="sc-group-name">${esc(g.name)}<span>${g.rows.length}</span></div>${g.rows
      .map(([e, i]) => nodeHtml(e, i, up ? "up" : "down"))
      .join("")}</div>`)
    .join("");
}

function buildMap(stage, c, pickAt, follow, redraw) {
  const r = c.root;
  const fam = familyOf(r.sector);
  stage.className = "sc-card sc-stage sc-map";
  stage.innerHTML = `
    <svg class="sc-links" aria-hidden="true"></svg>
    <div class="sc-col sc-up"><div class="sc-col-head">Suppliers <span class="dim">· what flows in</span></div><div class="sc-scroll">${columnHtml(c.suppliers, true)}</div></div>
    <div class="sc-mid">
      <div class="sc-root" style="--c:${fam.color}">
        <div class="sc-root-top"><span class="sc-dot"></span><span class="num">${esc(tickerOf(r) || r.id)}</span>${r.country ? `<span class="dim">${esc(r.country)}</span>` : ""}</div>
        <div class="sc-root-name">${esc(r.name)}</div>
        <div class="sc-root-role">${esc(r.role || SECTOR[r.sector] || "")}</div>
        <div class="sc-root-px sc-px" data-q="${esc(r.quote || "")}">${priceHtml(r)}</div>
      </div>
    </div>
    <div class="sc-col sc-down"><div class="sc-col-head">Customers <span class="dim">· where it goes</span></div><div class="sc-scroll">${columnHtml(c.customers, false)}</div></div>`;
  stage.querySelectorAll(".sc-node").forEach((b) => {
    const where = b.dataset.w;
    const i = Number(b.dataset.i);
    b.onclick = () => pickAt(where, i);
    b.ondblclick = () => follow((where === "up" ? c.suppliers : c.customers)[i].other);
    b.onmouseenter = () => {
      stage.dataset.hover = `${where}|${i}`;
      redraw();
    };
    b.onmouseleave = () => {
      delete stage.dataset.hover;
      redraw();
    };
  });
  stage.querySelectorAll(".sc-scroll").forEach((s) => s.addEventListener("scroll", redraw, { passive: true }));
  stage._chain = c;
}

/** The curves from each visible card to the company in the middle. Drawn
 * again on scroll, so lines follow the cards. */
function drawLinks(stage, sel) {
  const svg = stage.querySelector(".sc-links");
  const c = stage._chain;
  if (!svg || !c || !stage.offsetParent) return;
  const box = stage.getBoundingClientRect();
  svg.setAttribute("width", box.width);
  svg.setAttribute("height", box.height);
  svg.setAttribute("viewBox", `0 0 ${box.width} ${box.height}`);
  const rootBox = stage.querySelector(".sc-root").getBoundingClientRect();
  const midY = rootBox.top + rootBox.height / 2 - box.top;
  const hover = stage.dataset.hover;
  const lines = [];
  for (const where of ["up", "down"]) {
    const scroll = stage.querySelector(where === "up" ? ".sc-up .sc-scroll" : ".sc-down .sc-scroll");
    const view = scroll.getBoundingClientRect();
    const edges = where === "up" ? c.suppliers : c.customers;
    const n = edges.length;
    scroll.querySelectorAll(".sc-node").forEach((node) => {
      const nb = node.getBoundingClientRect();
      const y = nb.top + nb.height / 2;
      if (y < view.top + 4 || y > view.bottom - 4) return;
      const i = Number(node.dataset.i);
      const e = edges[i];
      const on = sel.side === where && sel[where] === i;
      const hot = hover === `${where}|${i}`;
      const yy = y - box.top;
      // Lines meet the centre card spread a little, so a bundle reads as
      // many links, not one.
      const spread = Math.min(rootBox.height * 0.6, n * 3);
      const ty = midY + (n > 1 ? (i / (n - 1) - 0.5) * spread : 0);
      const [x1, x2] = where === "up" ? [nb.right - box.left, rootBox.left - box.left] : [rootBox.right - box.left, nb.left - box.left];
      const [ya, yb] = where === "up" ? [yy, ty] : [ty, yy];
      const dx = (x2 - x1) * 0.5;
      lines.push({ d: `M${x1} ${ya} C${x1 + dx} ${ya} ${x2 - dx} ${yb} ${x2} ${yb}`, e, on, hot });
    });
  }
  // Picked and hovered lines go on top.
  lines.sort((a, b) => (a.on || a.hot) - (b.on || b.hot));
  svg.innerHTML = "";
  for (const l of lines) {
    const p = document.createElementNS(svgNs, "path");
    const m = MARK[l.e.link.confidence];
    p.setAttribute("d", l.d);
    p.setAttribute("fill", "none");
    p.setAttribute("stroke", l.on ? "#7088ff" : familyOf(l.e.other.sector).color);
    p.setAttribute("stroke-opacity", l.on ? 1 : l.hot ? 0.9 : m.alpha);
    p.setAttribute("stroke-width", WIDTH[l.e.link.strength] + (l.on ? 0.8 : 0));
    p.setAttribute("stroke-linecap", "round");
    if (m.dash) p.setAttribute("stroke-dasharray", m.dash);
    if (l.on) p.classList.add("sc-flow");
    svg.appendChild(p);
  }
}

function paintPrices(stage, c) {
  const byQuote = new Map();
  for (const co of [c.root, ...c.suppliers.map((e) => e.other), ...c.customers.map((e) => e.other)]) {
    if (co.quote) byQuote.set(co.quote, co);
  }
  stage.querySelectorAll(".sc-px[data-q]").forEach((s) => {
    const co = byQuote.get(s.dataset.q);
    if (co) s.innerHTML = priceHtml(co);
  });
}

function markPicked(stage, mode, sel) {
  stage.querySelectorAll(".sc-node.on, .sc-tree-row.on").forEach((n) => n.classList.remove("on"));
  const q = mode === "tree" ? `.sc-tree-row[data-i="${sel.tree}"]` : `.sc-node[data-w="${sel.side}"][data-i="${sel[sel.side]}"]`;
  stage.querySelector(q)?.classList.add("on");
}

// ------------------------------------------------------------------ tree

function treeRows(c) {
  if (!c._rows) {
    c._rows = [...c.tree_up.map((r) => ({ ...r, up: true })), ...c.tree_down.map((r) => ({ ...r, up: false }))];
  }
  return c._rows;
}

function buildTree(stage, c, pickAt, follow) {
  stage.className = "sc-card sc-stage sc-tree";
  const rows = treeRows(c);
  const row = (r, i) => {
    const co = r.edge.other;
    const conf = r.edge.link.confidence;
    const fam = familyOf(co.sector);
    const t = tickerOf(co);
    return `<button class="sc-tree-row${r.repeat ? " repeat" : ""}" data-i="${i}" style="--c:${fam.color}" title="${esc(r.edge.link.source)}">
      <span class="sc-prefix">${esc(r.prefix)}</span><span class="sc-dot"></span>
      <span class="sc-tree-name">${esc(co.name)}</span>${t ? `<span class="num dim">${esc(t)}</span>` : ""}
      <span class="sc-tree-what">${esc(groupOf(r.edge, r.up))}${r.repeat ? " · shown above" : ""}</span>
      ${meter(r.edge.link.strength)}
      ${markSvg(conf)}
    </button>`;
  };
  const upN = c.tree_up.length;
  stage.innerHTML = `<div class="sc-tree-scroll">
    <div class="sc-tree-head"><span class="accent">▲</span> Upstream · what ${esc(c.root.name)} depends on, five steps deep</div>
    ${upN ? rows.slice(0, upN).map(row).join("") : `<div class="sc-none">No suppliers on record.</div>`}
    <div class="sc-tree-head"><span class="accent">▼</span> Downstream · who depends on ${esc(c.root.name)}</div>
    ${rows.length > upN ? rows.slice(upN).map((r, k) => row(r, upN + k)).join("") : `<div class="sc-none">No customers on record.</div>`}
  </div>`;
  stage.querySelectorAll(".sc-tree-row").forEach((b) => {
    const i = Number(b.dataset.i);
    b.onclick = () => pickAt("tree", i);
    b.ondblclick = () => follow(rows[i].edge.other);
  });
  stage._chain = c;
}

// ------------------------------------------------------------------ side

function paintSide(side, c, p, follow, mode) {
  side.innerHTML = "";
  if (p) side.append(linkCard(c, p, follow));
  side.append(concentration(c));
  if (mode === "map") side.append(kinds(c));
}

function linkCard(c, p, follow) {
  const { edge: e, up } = p;
  const co = e.other;
  const l = e.link;
  const t = tickerOf(co);
  const where = [t, co.listing && co.listing !== t ? co.listing : "", COUNTRY[co.country] || co.country || ""].filter(Boolean).join(" · ");
  // In the tree a link can sit further out; name both ends.
  const flows = flowText(c, l);
  const quoteText = l.confidence === "extracted";
  const row = (k, v, cls = "") => (v ? `<div class="sc-kv"><span>${k}</span><span class="${cls}">${v}</span></div>` : "");
  const card = el(`<section class="sc-card sc-pick">
    <div class="sc-card-head"><h2>${esc(co.name)}</h2><span class="dim">${up ? "Supplier" : "Customer"}</span></div>
    <div class="sc-where num">${esc(where)}</div>
    <div class="sc-pricebox sc-px" data-q="${esc(co.quote || "")}">${priceHtml(co, true) || `<span class="dim">${co.quote ? "No price yet" : "Not listed in the US: no live price"}</span>`}</div>
    ${row("Role", esc(co.role))}
    ${row(up ? "Supplies" : "Buys", esc(flows))}
    ${quoteText ? "" : row("What", esc(l.what))}
    ${row("Matters", `${meter(l.strength)} ${l.strength}`)}
    ${row("Share", esc(l.share || ""))}
    ${row("Sure", `${markSvg(l.confidence)} ${esc(c.legend.find((m) => m.key === l.confidence)?.label || l.confidence)}`)}
    ${row("Source", esc(l.source) + (l.date ? ` <span class="dim">· ${esc(l.date)}</span>` : ""))}
    ${quoteText ? `<blockquote class="sc-quote">${esc(l.what)}</blockquote>` : ""}
    <p class="sc-note">${esc(c.legend.find((m) => m.key === l.confidence)?.explain || "")}${co.note ? `. ${esc(co.note)}` : "."}</p>
    <div class="sc-actions"></div>
  </section>`);
  const acts = card.querySelector(".sc-actions");
  const btn = (label, primary, run) => {
    const b = el(`<button class="btn${primary ? " primary" : ""}">${esc(label)}</button>`);
    b.onclick = run;
    acts.append(b);
  };
  if (!p.repeat || co.id !== c.root.id) btn(`Map ${co.name}`, true, () => follow(co));
  if (co.quote) btn("Chart", false, () => newTab("chart", co.quote));
  if (co.quote) btn("SEC filings", false, () => call("open_link", { url: filingsUrl(co.quote) }).catch(toast));
  return card;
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

function concentration(c) {
  const s = c.suppliers;
  const crit = s.filter((e) => e.link.strength === "critical").length;
  const sure = s.filter((e) => ["filed", "announced", "extracted"].includes(e.link.confidence)).length;
  const byCountry = new Map();
  for (const e of s) if (e.other.country) byCountry.set(e.other.country, (byCountry.get(e.other.country) || 0) + 1);
  const [topC, topN] = [...byCountry].sort((a, b) => b[1] - a[1])[0] || ["", 0];
  const countries = byCountry.size;
  const warn = (bad) => (bad ? "warn" : "");
  const rows = [
    ["Critical suppliers", s.length ? `${crit} of ${s.length}` : "–", warn(crit >= 3)],
    ["Most suppliers in one country", topN ? `${topC} · ${topN} of ${s.length}` : "–", warn(s.length >= 4 && topN / s.length >= 0.4)],
    ["Supplier countries", countries || "–", ""],
    ["Confirmed links", s.length ? `${sure} of ${s.length}` : "–", ""],
    ["Customers on record", c.customers.length, ""],
  ];
  return el(`<section class="sc-card"><div class="sc-card-head"><h2>Concentration</h2><span class="dim">suppliers</span></div>
    ${rows.map(([k, v, cls]) => `<div class="sc-kv big"><span>${k}</span><span class="num ${cls}">${esc(String(v))}</span></div>`).join("")}
  </section>`);
}

/** The colour key: only the kinds of business on this map. */
function kinds(c) {
  const seen = new Set([c.root, ...c.suppliers.map((e) => e.other), ...c.customers.map((e) => e.other)].map((x) => familyOf(x.sector)));
  const list = [...FAMILY, OTHER].filter((f) => seen.has(f));
  return el(`<section class="sc-card"><div class="sc-card-head"><h2>Kinds of business</h2></div>
    <div class="sc-kinds">${list.map((f) => `<span><i style="background:${f.color}"></i>${esc(f.name)}</span>`).join("")}</div>
    <div class="sc-weights"><span><i style="height:3.4px"></i>critical</span><span><i style="height:2px"></i>major</span><span><i style="height:1.1px"></i>minor</span></div>
  </section>`);
}

// ------------------------------------------------------------------ foot

function paintFoot(foot, c) {
  const marks = c.legend
    .map((m) => `<span title="${esc(m.explain)}">${markSvg(m.key)}${esc(m.label)}</span>`)
    .join("");
  const dot = { ok: "var(--up)", error: "var(--down)", waiting: "var(--warn)", off: "var(--faint)" };
  const sources = c.sources
    .map((s) => `<span class="sc-source" title="${esc(s.text)}"><i style="background:${dot[s.state]}"></i>${esc(s.name)}: <span class="dim">${esc(s.text)}</span>${s.url ? ` <a href="#" data-url="${esc(s.url)}">open</a>` : ""}</span>`)
    .join("");
  foot.innerHTML = `<div class="sc-marks">${marks}</div><div class="sc-sources">${sources}</div>`;
  foot.querySelectorAll("a[data-url]").forEach((a) => (a.onclick = (ev) => {
    ev.preventDefault();
    call("open_link", { url: a.dataset.url }).catch(toast);
  }));
}
