// Pictures for the Whales view, drawn as SVG strings sized to the panel:
// a treemap (who holds how much), packed bubbles (every account, sized by
// its balance and coloured by its profit), a concentration curve and an
// hourly bar chart. Flat solid fills only: no strokes, glows or gradients.
// No libraries; every function returns markup.

import { esc } from "./format.js";

const money = (v) => {
  const a = Math.abs(v);
  const [n, u] = a >= 999.5e6 ? [a / 1e9, "b"] : a >= 999.5e3 ? [a / 1e6, "m"] : a >= 1e3 ? [a / 1e3, "k"] : [a, ""];
  return `$${n >= 99.95 || !u ? n.toFixed(0) : n.toFixed(1)}${u}`;
};

/** Squarified treemap. items: [{ v, label, sub, color, key }]. */
export function treemap(items, w, h, { gap = 2 } = {}) {
  const list = items.filter((i) => i.v > 0).sort((a, b) => b.v - a.v);
  const total = list.reduce((a, i) => a + i.v, 0);
  if (!total) return "";
  const area = w * h;
  const nodes = list.map((i) => ({ ...i, a: (i.v / total) * area }));
  const out = [];
  let x = 0;
  let y = 0;
  let rw = w;
  let rh = h;
  let row = [];
  const worst = (r, side) => {
    const s = r.reduce((a, n) => a + n.a, 0);
    const mx = Math.max(...r.map((n) => n.a));
    const mn = Math.min(...r.map((n) => n.a));
    return Math.max((side * side * mx) / (s * s), (s * s) / (side * side * mn));
  };
  const lay = (r) => {
    const s = r.reduce((a, n) => a + n.a, 0);
    const horiz = rw >= rh; // lay the row along the short side
    if (horiz) {
      const cw = s / rh;
      let cy = y;
      for (const n of r) {
        const ch = n.a / cw;
        out.push({ ...n, x, y: cy, w: cw, h: ch });
        cy += ch;
      }
      x += cw;
      rw -= cw;
    } else {
      const ch = s / rw;
      let cx = x;
      for (const n of r) {
        const cw = n.a / ch;
        out.push({ ...n, x: cx, y, w: cw, h: ch });
        cx += cw;
      }
      y += ch;
      rh -= ch;
    }
  };
  for (const n of nodes) {
    const side = Math.min(rw, rh);
    if (!row.length || worst([...row, n], side) <= worst(row, side)) row.push(n);
    else {
      lay(row);
      row = [n];
    }
  }
  if (row.length) lay(row);
  const cells = out
    .map((c) => {
      const x0 = c.x + gap / 2;
      const y0 = c.y + gap / 2;
      const cw = Math.max(0, c.w - gap);
      const ch = Math.max(0, c.h - gap);
      const big = cw > 78 && ch > 34;
      const mid = cw > 44 && ch > 22;
      const label = big
        ? `<text x="${x0 + 8}" y="${y0 + 17}" class="tm-l">${esc(fit(c.label, Math.floor((cw - 14) / 6.6)))}</text><text x="${x0 + 8}" y="${y0 + 32}" class="tm-n">${(c.sub || "").length * 6.3 <= cw - 14 ? esc(c.sub || "") : ""}</text>`
        : mid
          ? `<text x="${x0 + 6}" y="${y0 + 15}" class="tm-s">${esc(fit(c.label, Math.floor((cw - 10) / 6)))}</text>`
          : "";
      return `<g class="tm-c" data-k="${esc(c.key || "")}"><rect x="${x0}" y="${y0}" width="${cw}" height="${ch}" rx="4" fill="${c.color}"/>${label}<title>${esc(c.label)}${c.sub ? " · " + esc(c.sub) : ""}</title></g>`;
    })
    .join("");
  return `<svg class="wh-svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img">${cells}</svg>`;
}

const fit = (s, n) => (String(s).length > n ? String(s).slice(0, Math.max(1, n - 1)) + "…" : String(s));

/**
 * Packed bubbles. items: [{ v, label, color, key, sub }]. At most 70 are tried
 * and the ones that do not fit are left out, so the svg says how many were
 * drawn (data-shown) out of how many there were (data-total).
 */
export function bubbles(items, w, h) {
  const all = items.filter((i) => i.v > 0).sort((a, b) => b.v - a.v);
  const list = all.slice(0, 70);
  if (!list.length) return "";
  const max = list[0].v;
  const R = Math.min(h / 2.6, 70);
  const placed = [];
  const cx = w / 2;
  const cy = h / 2;
  for (const it of list) {
    const r = Math.max(5, R * Math.sqrt(it.v / max));
    let ok = false;
    for (let t = 0; t < 4000 && !ok; t++) {
      const ang = t * 0.55;
      const rad = 1.6 * Math.sqrt(t) * 2.2;
      const x = cx + Math.cos(ang) * rad * 1.9; // wider than tall
      const y = cy + Math.sin(ang) * rad;
      if (x - r < 2 || x + r > w - 2 || y - r < 2 || y + r > h - 2) continue;
      if (placed.every((p) => Math.hypot(p.x - x, p.y - y) >= p.r + r + 1.5)) {
        placed.push({ ...it, x, y, r });
        ok = true;
      }
    }
  }
  const circ = placed
    .map(
      (p) =>
        `<g class="bb-c" data-k="${esc(p.key || "")}"><circle cx="${p.x.toFixed(1)}" cy="${p.y.toFixed(1)}" r="${p.r.toFixed(1)}" fill="${p.color}"/>${p.r > 20 ? `<text x="${p.x.toFixed(1)}" y="${(p.y + 3.5).toFixed(1)}" text-anchor="middle" class="bb-l">${esc(fit(p.label, Math.floor(p.r / 3)))}</text>` : ""}<title>${esc(p.label)}${p.sub ? " · " + esc(p.sub) : ""}</title></g>`,
    )
    .join("");
  return `<svg class="wh-svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img" data-shown="${placed.length}" data-total="${all.length}">${circ}</svg>`;
}

/** Share held by the richest 1, 10, 50, 100: a stepped bar for each. */
export function concentration(rows, supply) {
  const sorted = [...rows].sort((a, b) => b.btc - a.btc);
  const cut = (n) => sorted.slice(0, n).reduce((a, r) => a + r.btc, 0);
  const marks = [1, 10, 50, 100].filter((n) => n <= sorted.length);
  return marks
    .map((n) => {
      const share = (cut(n) / supply) * 100;
      return `<div class="conc"><span class="conc-k">top ${n}</span><span class="conc-bar"><i style="width:${Math.min(100, share * 6)}%"></i></span><span class="num">${share.toFixed(1)}%</span></div>`;
    })
    .join("");
}

/** Bars by hour for the last 24h. rows: [{ time, usd, chain }]. */
export function hourly(rows, w, h, colors) {
  const H = 3600e3;
  const now = Math.floor(Date.now() / H) * H + H;
  const bins = Array.from({ length: 24 }, () => ({ BTC: 0, ETH: 0 }));
  for (const t of rows) {
    const k = 23 - Math.floor((now - t.time) / H);
    if (k >= 0 && k < 24 && bins[k][t.chain] != null) bins[k][t.chain] += t.usd || 0;
  }
  const max = Math.max(1, ...bins.map((b) => b.BTC + b.ETH));
  const bw = (w - 36) / 24;
  const bars = bins
    .map((b, i) => {
      const x = 30 + i * bw;
      const hb = ((b.BTC / max) * (h - 20)) | 0;
      const he = ((b.ETH / max) * (h - 20)) | 0;
      const when = new Date(now - (24 - i) * H).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
      return `<g class="hr-c"><rect x="${x + 1}" y="${h - 14 - hb}" width="${bw - 3}" height="${hb}" fill="${colors.BTC}"/><rect x="${x + 1}" y="${h - 14 - hb - he}" width="${bw - 3}" height="${he}" fill="${colors.ETH}"/><title>${when} · BTC ${money(b.BTC)} · ETH ${money(b.ETH)}</title></g>`;
    })
    .join("");
  const ticks = [0, 6, 12, 18, 23]
    .map((i) => `<text x="${30 + i * bw + bw / 2}" y="${h - 1}" text-anchor="middle" class="tm-n">${new Date(now - (24 - i) * H).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" })}</text>`)
    .join("");
  return `<svg class="wh-svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}" role="img"><text x="0" y="10" class="tm-n">${money(max)}</text>${bars}${ticks}</svg>`;
}

/** A small area sparkline for a series of numbers. */
export function area(vals, w, h, color) {
  if (vals.length < 2) return "";
  const mx = Math.max(...vals);
  const mn = Math.min(...vals);
  const sp = mx - mn || 1;
  const pts = vals.map((v, i) => [(i / (vals.length - 1)) * w, h - 3 - ((v - mn) / sp) * (h - 8)]);
  const d = pts.map((p, i) => (i ? "L" : "M") + p[0].toFixed(1) + " " + p[1].toFixed(1)).join("");
  return `<svg class="wh-svg" viewBox="0 0 ${w} ${h}" width="${w}" height="${h}"><path d="${d}" fill="none" stroke="${color}" stroke-width="1.5"/></svg>`;
}
