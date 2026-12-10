// The price chart: candles or a line, volume, and the studies the terminal
// app draws (Darvas boxes, 50/200 averages, Bollinger bands). Drawn on a
// canvas at the screen's real pixel density, so lines stay sharp.
//
// Mouse: wheel zooms around the pointer, drag pans, double-click resets,
// and hovering a candle shows its numbers in a card beside it.
//
// For stocks, Benjamin Graham's value per share is drawn as a dashed
// blue line, so the price can be read against it at a glance, with a
// marker wherever a close crossed it.
//
// Right of the last candle is the future: projected Darvas boxes (where
// the price would trade if it follows this chart's earlier boxes) and the
// theories that reach ahead (the Ichimoku cloud, the trend channel, the
// expected-range cone). All of them are guides, not forecasts.

import * as fmt from "./format.js";

const C = {
  grid: "#14171d",
  axis: "#80858f",
  text: "#a6aab2",
  up: "#3acf85",
  down: "#ff6b6b",
  volUp: "rgba(58, 207, 133, 0.28)",
  volDown: "rgba(255, 107, 107, 0.28)",
  signal: "#7088ff",
  boxFill: "rgba(112, 136, 255, 0.07)",
  boxLine: "rgba(112, 136, 255, 0.55)",
  maFast: "#6f86ff",
  maSlow: "#e57a35",
  band: "rgba(140, 146, 160, 0.45)",
  bandFill: "rgba(110, 120, 150, 0.06)",
  cross: "rgba(238, 236, 231, 0.35)",
  label: "#161920",
  graham: "#7088ff",
  grahamFill: "rgba(112, 136, 255, 0.06)",
  fib: "#e2b660",
  channel: "#c4c6ce",
  cone: "#8692be",
  future: "rgba(128, 133, 143, 0.06)",
};

/** A theory mark's colour. */
const INK = { Support: C.up, Resistance: C.down, Fib: C.fib, CloudUp: C.up, CloudDown: C.down, Channel: C.channel, Cone: C.cone };
const PATH = { Up: C.up, Down: C.down, Flat: C.signal };
/** The theories that are drawn from `theories`, by study key. */
export const THEORIES = ["sr", "fib", "cloud", "trend", "cone"];

function alpha(hex, a) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}
const TIME_H = 22;
const MONO = '11px "JetBrains Mono", "Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace';

export class Chart {
  constructor(host) {
    this.host = host;
    this.canvas = document.createElement("canvas");
    host.appendChild(this.canvas);
    this.legend = document.createElement("div");
    this.legend.className = "chart-legend";
    host.appendChild(this.legend);
    this.tip = document.createElement("div");
    this.tip.className = "chart-tip";
    host.appendChild(this.tip);
    this.ctx = this.canvas.getContext("2d");
    this.data = null;
    this.view = null; // [from, to) candle indexes, may be fractional
    this.hover = null; // { x, y }
    this.opts = { style: "candles", studies: new Set(), range: "6m", graham: null };
    this.axisW = 66;
    this.ro = new ResizeObserver(() => this.draw());
    this.ro.observe(host);
    this.bind();
  }

  destroy() {
    this.ro.disconnect();
  }

  /** New data. Keeps the zoom if it is the same ticker and range. */
  set(data, opts) {
    const same = this.data && data && this.data.symbol === data.symbol && this.data.range === data.range;
    const keepView = same && this.view && this.data.candles.length === data.candles.length;
    const before = this.data ? this.future() : 0;
    this.data = data;
    this.opts = { ...this.opts, ...opts };
    if (!keepView || this.future() !== before) this.reset();
    this.draw();
  }

  /** Bars after the last candle that something is drawn into. */
  future() {
    const d = this.data;
    if (!d) return 0;
    const n = d.candles.length;
    const on = this.opts.studies;
    let f = this.opts.ghosts?.length || 0;
    if (on.has("box")) for (const b of d.outlook?.boxes || []) f = Math.max(f, b.end + 1 - n);
    for (const k of THEORIES) {
      if (!on.has(k)) continue;
      for (const m of d.theories?.[k] || []) {
        const xs = m.kind === "Area" ? m.xs : [m.x0, m.x1];
        for (const x of xs) f = Math.max(f, Math.ceil(x) + 1 - n);
      }
    }
    return Math.min(f, Math.max(10, n - (d.start || 0)));
  }

  reset() {
    if (!this.data) return;
    const n = this.data.candles.length;
    this.view = [Math.min(this.data.start || 0, Math.max(0, n - 10)), n + this.future()];
  }

  /** A live price moves the last candle, so the chart never looks stale. */
  live(price) {
    const c = this.data?.candles;
    if (!c?.length || !isFinite(price)) return;
    const last = c[c.length - 1];
    last.c = price;
    last.h = Math.max(last.h, price);
    last.l = Math.min(last.l, price);
    this.draw();
  }

  bind() {
    const cv = this.canvas;
    let drag = null;
    cv.addEventListener("mousemove", (e) => {
      const r = cv.getBoundingClientRect();
      this.hover = { x: e.clientX - r.left, y: e.clientY - r.top };
      if (drag && this.view) {
        const per = (this.view[1] - this.view[0]) / Math.max(1, this.plotW());
        const dx = (e.clientX - drag.x) * per;
        const n = this.data.candles.length;
        const w = drag.view[1] - drag.view[0];
        const end = n + this.future();
        let from = Math.max(-w * 0.5, Math.min(end - w * 0.5, drag.view[0] - dx));
        this.view = [from, from + w];
      }
      this.draw();
    });
    cv.addEventListener("mouseleave", () => {
      this.hover = null;
      drag = null;
      this.draw();
    });
    cv.addEventListener("mousedown", (e) => {
      if (e.button === 0) drag = { x: e.clientX, view: this.view?.slice() };
    });
    window.addEventListener("mouseup", () => (drag = null));
    cv.addEventListener("dblclick", () => {
      this.reset();
      this.draw();
    });
    cv.addEventListener(
      "wheel",
      (e) => {
        if (!this.view || !this.data) return;
        e.preventDefault();
        const r = cv.getBoundingClientRect();
        const f = Math.min(1, Math.max(0, (e.clientX - r.left) / this.plotW()));
        const [a, b] = this.view;
        const at = a + (b - a) * f;
        const k = Math.exp(Math.sign(e.deltaY) * Math.min(Math.abs(e.deltaY), 120) * 0.0022);
        const n = this.data.candles.length;
        const w = Math.max(12, Math.min((n + this.future()) * 1.2, (b - a) * k));
        this.view = [at - w * f, at - w * f + w];
        this.draw();
      },
      { passive: false },
    );
  }

  plotW() {
    return this.host.clientWidth - this.axisW;
  }

  /** The price axis is as wide as its longest label. */
  measureAxis(hi) {
    this.ctx.font = MONO;
    const w = this.ctx.measureText(fmt.price(hi * 1.1)).width;
    this.axisW = Math.max(58, Math.ceil(w) + 18);
    return this.axisW;
  }

  draw() {
    if (this.pending) return;
    this.pending = requestAnimationFrame(() => {
      this.pending = 0;
      this.paint();
    });
  }

  paint() {
    const dpr = window.devicePixelRatio || 1;
    const W = this.host.clientWidth;
    const H = this.host.clientHeight;
    if (!W || !H) return;
    if (this.canvas.width !== Math.round(W * dpr) || this.canvas.height !== Math.round(H * dpr)) {
      this.canvas.width = Math.round(W * dpr);
      this.canvas.height = Math.round(H * dpr);
    }
    const g = this.ctx;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const d = this.data;
    if (!d || !d.candles.length || !this.view) {
      this.legend.innerHTML = "";
      this.tip.style.display = "none";
      return;
    }
    const cs = d.candles;
    const n = cs.length;
    const AXIS_W = this.measureAxis(Math.max(...cs.slice(-50).map((c) => c.h)));
    const pw = W - AXIS_W;
    const top = 30;
    const volH = Math.max(36, Math.round((H - TIME_H) * 0.16));
    const priceBottom = H - TIME_H - volH - 8;
    const [vf, vt] = this.view;
    const step = pw / (vt - vf);
    const xOf = (i) => (i - vf + 0.5) * step;
    const i0 = Math.max(0, Math.floor(vf));
    const i1 = Math.min(n, Math.ceil(vt));
    if (i1 <= i0) return;

    // Price scale from what is visible, studies included.
    let lo = Infinity;
    let hi = -Infinity;
    let vmax = 0;
    for (let i = i0; i < i1; i++) {
      const c = cs[i];
      lo = Math.min(lo, this.opts.style === "line" ? c.c : c.l);
      hi = Math.max(hi, this.opts.style === "line" ? c.c : c.h);
      vmax = Math.max(vmax, c.v || 0);
      if (this.opts.studies.has("bb") && d.bands[i]) {
        lo = Math.min(lo, d.bands[i].lower);
        hi = Math.max(hi, d.bands[i].upper);
      }
    }
    if (this.opts.studies.has("box")) {
      for (const b of d.boxes) {
        if (b.end >= i0 && b.start < i1) {
          lo = Math.min(lo, b.bottom);
          hi = Math.max(hi, b.top);
        }
      }
    }
    const fut = this.future();
    const lastX = n - 1 + fut;
    const seen = (x) => x >= vf - 1 && x <= vt + 1 && x <= lastX;
    if (this.opts.studies.has("box")) {
      for (const b of d.outlook?.boxes || []) {
        if (b.end >= vf && b.start <= vt && b.start <= lastX) {
          lo = Math.min(lo, b.bottom);
          hi = Math.max(hi, b.top);
        }
      }
    }
    // The analyst's ghost candles widen the scale too.
    const ghosts = this.opts.ghosts || [];
    ghosts.forEach((k, j) => {
      if (n + j >= vf && n + j <= vt + 1) {
        lo = Math.min(lo, k.l);
        hi = Math.max(hi, k.h);
      }
    });
    const marks = THEORIES.filter((k) => this.opts.studies.has(k)).flatMap((k) => d.theories?.[k] || []);
    for (const m of marks) {
      if (m.kind === "Area") {
        m.xs.forEach((x, k) => {
          if (seen(x)) {
            lo = Math.min(lo, m.bottom[k]);
            hi = Math.max(hi, m.top[k]);
          }
        });
      } else if (m.kind === "Line" && (seen(m.x0) || seen(m.x1) || (m.x0 < vf && m.x1 > vt))) {
        lo = Math.min(lo, m.y0, m.y1);
        hi = Math.max(hi, m.y0, m.y1);
      }
    }
    // Graham's value joins the scale when it is near the price; when it is
    // far off, a marker at the edge points to it instead.
    const gv = this.opts.graham?.value;
    if (gv > 0) {
      const span = hi - lo;
      if (gv < hi + span * 0.35 && gv > lo - span * 0.35) {
        lo = Math.min(lo, gv);
        hi = Math.max(hi, gv);
      }
    }
    if (hi === lo) {
      hi += hi * 0.01 || 1;
      lo -= lo * 0.01 || 1;
    }
    const pad = (hi - lo) * 0.06;
    lo -= pad;
    hi += pad;
    const yOf = (p) => top + ((hi - p) / (hi - lo)) * (priceBottom - top);
    const pOf = (y) => hi - ((y - top) / (priceBottom - top)) * (hi - lo);

    // Grid and price labels.
    g.font = MONO;
    g.textBaseline = "middle";
    const ticks = niceTicks(lo, hi, Math.max(3, Math.floor((priceBottom - top) / 56)));
    g.strokeStyle = C.grid;
    g.lineWidth = 1;
    g.fillStyle = C.axis;
    for (const t of ticks) {
      const y = Math.round(yOf(t)) + 0.5;
      g.beginPath();
      g.moveTo(0, y);
      g.lineTo(pw, y);
      g.stroke();
      g.fillText(fmt.price(t), pw + 8, y);
    }

    // Time labels.
    const labels = timeTicks(cs, i0, i1, d.range, Math.max(2, Math.floor(pw / 110)));
    g.textBaseline = "alphabetic";
    for (const { i, text } of labels) {
      const x = Math.round(xOf(i)) + 0.5;
      g.strokeStyle = C.grid;
      g.beginPath();
      g.moveTo(x, top - 10);
      g.lineTo(x, H - TIME_H);
      g.stroke();
      g.fillStyle = C.axis;
      const w = g.measureText(text).width;
      g.fillText(text, Math.min(pw - w - 2, Math.max(2, x - w / 2)), H - 7);
    }

    g.save();
    g.beginPath();
    g.rect(0, 0, pw, H - TIME_H);
    g.clip();

    // The future: a faint wash right of today, and a label.
    const nowX = xOf(n - 1) + step / 2;
    if (fut > 0 && nowX < pw) {
      g.fillStyle = C.future;
      g.fillRect(nowX, 0, pw - nowX, priceBottom + 4);
      g.strokeStyle = "rgba(128, 133, 143, 0.45)";
      g.setLineDash([3, 4]);
      g.beginPath();
      g.moveTo(Math.round(nowX) + 0.5, top - 10);
      g.lineTo(Math.round(nowX) + 0.5, priceBottom + 4);
      g.stroke();
      g.setLineDash([]);
      g.font = '10.5px "Instrument Sans", system-ui, sans-serif';
      g.fillStyle = C.axis;
      g.textBaseline = "bottom";
      const label = pw - nowX > 150 ? "PROJECTED · a guide, not a forecast" : "PROJECTED";
      g.fillText(label, nowX + 6, priceBottom);
    }

    // Areas: the Ichimoku cloud and the expected-range cone.
    for (const m of marks) {
      if (m.kind !== "Area") continue;
      const idx = m.xs.map((x, k) => k).filter((k) => m.xs[k] <= lastX);
      if (idx.length < 2) continue;
      const col = INK[m.ink];
      g.fillStyle = alpha(col, m.ink === "Cone" ? 0.07 : 0.12);
      g.beginPath();
      idx.forEach((k, j) => (j ? g.lineTo : g.moveTo).call(g, xOf(m.xs[k]), yOf(m.top[k])));
      for (let j = idx.length - 1; j >= 0; j--) g.lineTo(xOf(m.xs[idx[j]]), yOf(m.bottom[idx[j]]));
      g.closePath();
      g.fill();
      g.strokeStyle = alpha(col, 0.4);
      g.lineWidth = 1;
      for (const key of ["top", "bottom"]) {
        g.beginPath();
        idx.forEach((k, j) => (j ? g.lineTo : g.moveTo).call(g, xOf(m.xs[k]), yOf(m[key][k])));
        g.stroke();
      }
    }

    // Bollinger bands.
    if (this.opts.studies.has("bb")) {
      const pts = [];
      for (let i = i0; i < i1; i++) if (d.bands[i]) pts.push([xOf(i), d.bands[i]]);
      if (pts.length > 1) {
        g.fillStyle = C.bandFill;
        g.beginPath();
        pts.forEach(([x, b], k) => (k ? g.lineTo(x, yOf(b.upper)) : g.moveTo(x, yOf(b.upper))));
        for (let k = pts.length - 1; k >= 0; k--) g.lineTo(pts[k][0], yOf(pts[k][1].lower));
        g.closePath();
        g.fill();
        g.strokeStyle = C.band;
        g.lineWidth = 1;
        for (const key of ["upper", "lower"]) {
          g.beginPath();
          pts.forEach(([x, b], k) => (k ? g.lineTo(x, yOf(b[key])) : g.moveTo(x, yOf(b[key]))));
          g.stroke();
        }
        g.setLineDash([3, 4]);
        g.beginPath();
        pts.forEach(([x, b], k) => (k ? g.lineTo(x, yOf(b.mid)) : g.moveTo(x, yOf(b.mid))));
        g.stroke();
        g.setLineDash([]);
      }
    }

    // Darvas boxes: hairline blue, never filled solid.
    if (this.opts.studies.has("box")) {
      for (const b of d.boxes) {
        if (b.end < i0 || b.start >= i1) continue;
        const x0 = xOf(b.start) - step / 2;
        const x1 = xOf(b.end) + step / 2;
        const y0 = yOf(b.top);
        const y1 = yOf(b.bottom);
        // True Darvas boxes (their top was a new high) are solid; plain
        // trading ranges are dotted.
        g.fillStyle = C.boxFill;
        g.fillRect(x0, y0, x1 - x0, y1 - y0);
        g.strokeStyle = C.boxLine;
        g.lineWidth = 1;
        if (b.new_high === false) g.setLineDash([2, 3]);
        g.strokeRect(Math.round(x0) + 0.5, Math.round(y0) + 0.5, Math.round(x1 - x0), Math.round(y1 - y0));
        g.setLineDash([]);
        if (b.broke && b.failed) {
          // A false breakout: a small grey cross where it slipped back in.
          const x = xOf(b.end);
          const y = b.broke === "Up" ? y0 - 7 : y1 + 7;
          g.strokeStyle = C.axis;
          g.lineWidth = 1.4;
          g.beginPath();
          g.moveTo(x - 3, y - 3);
          g.lineTo(x + 3, y + 3);
          g.moveTo(x + 3, y - 3);
          g.lineTo(x - 3, y + 3);
          g.stroke();
        } else if (b.broke) {
          const up = b.broke === "Up";
          const x = xOf(b.end);
          const y = up ? y0 - 7 : y1 + 7;
          g.fillStyle = up ? C.up : C.down;
          g.beginPath();
          g.moveTo(x - 4, up ? y + 3 : y - 3);
          g.lineTo(x + 4, up ? y + 3 : y - 3);
          g.lineTo(x, up ? y - 3 : y + 3);
          g.closePath();
          g.fill();
        }
      }
    }

    // Projected boxes: dashed outlines in the colour of their path, the
    // likelier side brighter, the second step fainter; each says how
    // often boxes in this chart went that way.
    this.projHit = [];
    if (this.opts.studies.has("box")) {
      for (const b of d.outlook?.boxes || []) {
        if (b.start > lastX) continue;
        const x0 = xOf(b.start) - step / 2;
        const x1 = xOf(Math.min(b.end, lastX)) + step / 2;
        const y0 = yOf(b.top);
        const y1 = yOf(b.bottom);
        const col = PATH[b.path];
        const strength = b.step > 1 ? 0.35 : b.odds != null ? 0.45 + 0.5 * b.odds : 0.75;
        g.fillStyle = alpha(col, 0.03 + 0.07 * strength);
        g.fillRect(x0, y0, x1 - x0, y1 - y0);
        g.strokeStyle = alpha(col, strength);
        g.lineWidth = 1.2;
        g.setLineDash([5, 4]);
        g.strokeRect(Math.round(x0) + 0.5, Math.round(y0) + 0.5, Math.round(x1 - x0), Math.round(y1 - y0));
        g.setLineDash([]);
        if (b.odds != null && x1 - x0 > 34 && y1 - y0 > 14) {
          const label = `${b.path === "Up" ? "↑" : b.path === "Down" ? "↓" : ""} ${Math.round(b.odds * 100)}%`;
          g.font = '600 11px "Instrument Sans", system-ui, sans-serif';
          g.fillStyle = alpha(col, Math.min(1, strength + 0.2));
          g.textBaseline = b.path === "Down" ? "bottom" : "top";
          g.fillText(label, x0 + 6, b.path === "Down" ? y1 - 4 : y0 + 4);
        }
        this.projHit.push({ b, x0, x1, y0, y1 });
      }
    }

    // The analyst's forecast: see-through candles with a dashed outline,
    // so they never pass for real prices.
    if (ghosts.length && this.opts.style !== "line") {
      const bw = Math.max(3, Math.min(step * 0.68, 22));
      let tipX = null;
      ghosts.forEach((k, j) => {
        const i = n + j;
        if (i > lastX) return;
        const col = k.c >= k.o ? C.up : C.down;
        const x = Math.round(xOf(i)) + 0.5;
        if (x < -bw || x > pw + bw) return;
        tipX ??= x;
        g.strokeStyle = alpha(col, 0.6);
        g.lineWidth = 1;
        g.beginPath();
        g.moveTo(x, yOf(k.h));
        g.lineTo(x, yOf(k.l));
        g.stroke();
        const y = Math.min(yOf(k.o), yOf(k.c));
        const h = Math.max(2, Math.abs(yOf(k.c) - yOf(k.o)));
        g.fillStyle = alpha(col, 0.2);
        g.fillRect(Math.round(x - bw / 2), y, Math.round(bw), h);
        g.strokeStyle = alpha(col, 0.9);
        g.setLineDash([3, 2]);
        g.strokeRect(Math.round(x - bw / 2) + 0.5, Math.round(y) + 0.5, Math.round(bw), Math.round(h));
        g.setLineDash([]);
      });
      if (tipX != null) {
        g.font = '600 11px "Instrument Sans", system-ui, sans-serif';
        g.fillStyle = alpha(C.signal, 0.9);
        g.textBaseline = "top";
        g.fillText("Kimi's guess", Math.max(6, tipX - 8), top + 22);
      }
    }

    // Theory lines: support and resistance, Fibonacci, the trend channel.
    g.font = '10.5px "Instrument Sans", system-ui, sans-serif';
    const labelled = []; // [x, y] of labels drawn, so close ones don't pile up
    for (const m of marks) {
      if (m.kind !== "Line") continue;
      let { x0, y0, x1, y1 } = m;
      if (x0 > lastX) continue;
      if (x1 > lastX && x1 !== x0) {
        y1 = y0 + ((y1 - y0) * (lastX - x0)) / (x1 - x0);
        x1 = lastX;
      }
      const col = INK[m.ink];
      if (x0 !== x1 || y0 !== y1) {
        g.strokeStyle = alpha(col, m.ink === "Fib" ? 0.7 : 0.85);
        g.lineWidth = m.ink === "Channel" && !m.dashed ? 1.3 : 1;
        g.setLineDash(m.dashed ? [5, 4] : []);
        g.beginPath();
        g.moveTo(xOf(x0), yOf(y0));
        g.lineTo(xOf(x1), yOf(y1));
        g.stroke();
        g.setLineDash([]);
      }
      if (m.label) {
        const t = m.ink === "Fib" ? `${m.label} ${fmt.price(y1)}` : m.label;
        const tw = g.measureText(t).width;
        const lx = Math.min(pw - tw - 4, xOf(x1) - tw - 2);
        const ly = yOf(y1) - 2;
        if (labelled.some(([x, y]) => Math.abs(y - ly) < 11 && Math.abs(x - lx) < 90)) continue;
        labelled.push([lx, ly]);
        g.fillStyle = alpha(col, 0.95);
        g.textBaseline = "bottom";
        g.fillText(t, lx, ly);
      }
    }

    // Volume.
    const vTop = H - TIME_H - volH;
    if (vmax > 0) {
      const bw = Math.max(1, step * 0.66);
      for (let i = i0; i < i1; i++) {
        const c = cs[i];
        const h = ((c.v || 0) / vmax) * (volH - 4);
        g.fillStyle = c.c >= c.o ? C.volUp : C.volDown;
        g.fillRect(xOf(i) - bw / 2, H - TIME_H - h, bw, h);
      }
    }

    // Price.
    if (this.opts.style === "line") {
      const grad = g.createLinearGradient(0, top, 0, priceBottom);
      grad.addColorStop(0, "rgba(112, 136, 255, 0.22)");
      grad.addColorStop(1, "rgba(112, 136, 255, 0)");
      g.beginPath();
      for (let i = i0; i < i1; i++) (i === i0 ? g.moveTo : g.lineTo).call(g, xOf(i), yOf(cs[i].c));
      g.lineTo(xOf(i1 - 1), priceBottom);
      g.lineTo(xOf(i0), priceBottom);
      g.closePath();
      g.fillStyle = grad;
      g.fill();
      g.beginPath();
      for (let i = i0; i < i1; i++) (i === i0 ? g.moveTo : g.lineTo).call(g, xOf(i), yOf(cs[i].c));
      g.strokeStyle = C.signal;
      g.lineWidth = 1.6;
      g.lineJoin = "round";
      g.stroke();
    } else {
      const bw = Math.max(1, Math.min(step * 0.68, 22));
      for (let i = i0; i < i1; i++) {
        const c = cs[i];
        const up = c.c >= c.o;
        const col = up ? C.up : C.down;
        const x = Math.round(xOf(i)) + 0.5;
        g.strokeStyle = col;
        g.lineWidth = 1;
        g.beginPath();
        g.moveTo(x, yOf(c.h));
        g.lineTo(x, yOf(c.l));
        g.stroke();
        const yo = yOf(c.o);
        const yc = yOf(c.c);
        const y = Math.min(yo, yc);
        const h = Math.max(1, Math.abs(yc - yo));
        g.fillStyle = col;
        if (bw >= 3) g.fillRect(Math.round(x - bw / 2), y, Math.round(bw), h);
      }
    }

    // Moving averages.
    if (this.opts.studies.has("ma")) {
      for (const [arr, col] of [[d.sma_fast, C.maFast], [d.sma_slow, C.maSlow]]) {
        g.beginPath();
        let started = false;
        for (let i = i0; i < i1; i++) {
          if (arr[i] == null) continue;
          const x = xOf(i);
          const y = yOf(arr[i]);
          started ? g.lineTo(x, y) : g.moveTo(x, y);
          started = true;
        }
        g.strokeStyle = col;
        g.lineWidth = 1.3;
        g.stroke();
      }
    }
    // Graham's value: a dashed blue line, with the zone under it (where
    // the price would be at or below the value) washed faintly blue.
    let grahamY = null;
    if (gv > 0) {
      const y = Math.round(yOf(gv)) + 0.5;
      grahamY = y;
      if (y >= top - 2 && y <= priceBottom + 2) {
        g.fillStyle = C.grahamFill;
        g.fillRect(0, y, pw, Math.max(0, priceBottom - y));
        g.strokeStyle = C.graham;
        g.lineWidth = 1.2;
        g.setLineDash([6, 4]);
        g.beginPath();
        g.moveTo(0, y);
        g.lineTo(pw, y);
        g.stroke();
        g.setLineDash([]);
        g.font = '11px "Instrument Sans", system-ui, sans-serif';
        g.fillStyle = C.graham;
        g.textBaseline = "bottom";
        g.fillText("Graham value", 8, y - 3);
        // Where a close crossed it: green going above, red going below.
        const crosses = grahamCrosses(cs, gv);
        this.crossAt = new Map(crosses.map((c) => [c.at, c.up]));
        for (const c of crosses) {
          if (c.at < i0 || c.at >= i1) continue;
          const x = xOf(c.at);
          g.fillStyle = "#0b0d12";
          g.beginPath();
          g.arc(x, y, 5, 0, Math.PI * 2);
          g.fill();
          g.strokeStyle = C.graham;
          g.lineWidth = 1.2;
          g.stroke();
          g.fillStyle = c.up ? C.up : C.down;
          g.beginPath();
          g.moveTo(x - 3, c.up ? y + 1.8 : y - 1.8);
          g.lineTo(x + 3, c.up ? y + 1.8 : y - 1.8);
          g.lineTo(x, c.up ? y - 2.4 : y + 2.4);
          g.closePath();
          g.fill();
        }
      }
    }
    g.restore();

    if (grahamY != null) {
      const label = fmt.price(gv);
      if (grahamY < top - 2) edgeTag(g, pw, top - 18, "▲ Graham " + label);
      else if (grahamY > priceBottom + 2) edgeTag(g, pw, priceBottom - 4, "▼ Graham " + label);
      else tag(g, pw, grahamY, label, C.graham, "#10142c");
    }

    // Last price.
    const last = cs[n - 1];
    const lastUp = last.c >= (cs[n - 2]?.c ?? last.o);
    const ly = Math.round(yOf(last.c)) + 0.5;
    if (ly > top - 20 && ly < priceBottom + 20) {
      g.strokeStyle = lastUp ? C.up : C.down;
      g.globalAlpha = 0.55;
      g.setLineDash([2, 3]);
      g.beginPath();
      g.moveTo(0, ly);
      g.lineTo(pw, ly);
      g.stroke();
      g.setLineDash([]);
      g.globalAlpha = 1;
      tag(g, pw, ly, fmt.price(last.c), lastUp ? C.up : C.down, "#060709");
    }

    // Crosshair and the legend for the bar under it.
    let hi_ = n - 1;
    const hv = this.hover;
    if (hv && hv.x < pw && hv.y < H - TIME_H) {
      hi_ = Math.max(i0, Math.min(i1 - 1, Math.round(vf + hv.x / step - 0.5)));
      const x = Math.round(xOf(hi_)) + 0.5;
      const y = Math.round(hv.y) + 0.5;
      g.strokeStyle = C.cross;
      g.setLineDash([3, 3]);
      g.beginPath();
      g.moveTo(x, 0);
      g.lineTo(x, H - TIME_H);
      g.moveTo(0, y);
      g.lineTo(pw, y);
      g.stroke();
      g.setLineDash([]);
      if (hv.y <= priceBottom) tag(g, pw, y, fmt.price(pOf(hv.y)), "#2a2f3b", "#eeece7");
      const tl = stamp(cs[hi_].t, d.range, true);
      g.font = MONO;
      const tw = g.measureText(tl).width + 12;
      const tx = Math.min(pw - tw, Math.max(0, x - tw / 2));
      g.fillStyle = "#2a2f3b";
      g.fillRect(tx, H - TIME_H + 2, tw, TIME_H - 4);
      g.fillStyle = "#eeece7";
      g.textBaseline = "middle";
      g.fillText(tl, tx + 6, H - TIME_H / 2);
    }
    this.renderLegend(cs[n - 1], n - 1);
    const proj = hv && hv.x > nowX && (this.projHit || []).find((p) => hv.x >= p.x0 && hv.x <= p.x1 && hv.y >= p.y0 && hv.y <= p.y1);
    if (proj) this.renderProjTip(proj, hv, pw, H);
    else if (hv && hv.x < pw && hv.y < H - TIME_H) this.renderTip(hi_, xOf(hi_), hv, pw, H);
    else this.tip.style.display = "none";
  }

  /** The hovered candle's numbers, in a card beside it. */
  renderTip(i, x, hv, pw, H) {
    const d = this.data;
    const c = d.candles[i];
    const prev = d.candles[i - 1]?.c;
    const base = prev ?? c.o;
    const ch = c.c - base;
    const chp = (ch / base) * 100;
    const range = c.h - c.l;
    const from = Math.max(0, i - 20);
    const vols = d.candles.slice(from, i).map((k) => k.v || 0).filter((v) => v > 0);
    const avgV = vols.length ? vols.reduce((a, b) => a + b, 0) / vols.length : 0;
    const row = (k, v, cls = "") => `<div class="tr"><span class="tk">${k}</span><span class="tv num ${cls}">${v}</span></div>`;
    let h = `<div class="th"><span>${stamp(c.t, d.range, true)}</span><span class="num ${fmt.tone(chp)}">${fmt.pct(chp)}</span></div>`;
    h += row("Open", fmt.price(c.o)) + row("High", fmt.price(c.h)) + row("Low", fmt.price(c.l)) + row("Close", fmt.price(c.c), fmt.tone(ch));
    h += `<div class="tsep"></div>`;
    h += row(prev != null ? "Change" : "Open to close", `${ch >= 0 ? "+" : ""}${fmt.price(ch)}`, fmt.tone(ch));
    h += row("Range", `${fmt.price(range)} <span class="dim">${((range / c.o) * 100).toFixed(2)}%</span>`);
    if (c.v) h += row("Volume", `${fmt.size(c.v)}${avgV ? ` <span class="${c.v > avgV * 1.5 ? "accent" : "dim"}">${(c.v / avgV).toFixed(1)}× avg</span>` : ""}`);
    if (this.opts.studies.has("ma")) {
      if (d.sma_fast[i] != null) h += row(`<i style="background:${C.maFast}"></i>MA 50`, fmt.price(d.sma_fast[i]));
      if (d.sma_slow[i] != null) h += row(`<i style="background:${C.maSlow}"></i>MA 200`, fmt.price(d.sma_slow[i]));
    }
    if (this.opts.studies.has("bb") && d.bands[i]) h += row("Bollinger", `${fmt.price(d.bands[i].lower)} – ${fmt.price(d.bands[i].upper)}`);
    const gv = this.opts.graham?.value;
    if (gv > 0) {
      const gap = (c.c / gv - 1) * 100;
      h += `<div class="tsep"></div>` + row(`<i style="background:${C.graham}"></i>Graham`, `${fmt.price(gv)} <span class="${gap > 0 ? "down" : "up"}">${gap >= 0 ? "+" : ""}${gap.toFixed(0)}%</span>`);
      const crossed = this.crossAt?.get(i);
      if (crossed != null) h += `<div class="tnote ${crossed ? "up" : "down"}">Closed ${crossed ? "above" : "below"} Graham's value</div>`;
    }
    const tip = this.tip;
    tip.innerHTML = h;
    tip.style.display = "block";
    const tw = tip.offsetWidth;
    const th = tip.offsetHeight;
    // Beside the candle, on whichever side has room, never under the cursor.
    let left = x + 16;
    if (left + tw > pw - 4) left = x - tw - 16;
    left = Math.max(4, left);
    let topY = Math.max(30, Math.min(H - TIME_H - th - 4, hv.y - th / 2));
    tip.style.transform = `translate(${Math.round(left)}px, ${Math.round(topY)}px)`;
  }

  /** A projected box: what it assumes, and how often that happened here. */
  renderProjTip({ b }, hv, pw, H) {
    const o = this.data.outlook;
    const row = (k, v, cls = "") => `<div class="tr"><span class="tk">${k}</span><span class="tv num ${cls}">${v}</span></div>`;
    const what = { Up: "If it breaks out upward", Down: "If it breaks down", Flat: b.step === 1 && b.start >= this.data.candles.length - 1 ? "If it stays in its box" : "A typical box from here" }[b.path];
    let h = `<div class="th"><span>${b.step > 1 ? "The step after" : what}</span>${b.odds != null ? `<span class="num ${b.path === "Up" ? "up" : "down"}">${Math.round(b.odds * 100)}%</span>` : ""}</div>`;
    h += row("Box", `${fmt.price(b.bottom)} – ${fmt.price(b.top)}`);
    h += row("Length", `about ${b.end - b.start} bars`);
    if (o) {
      h += `<div class="tsep"></div>`;
      if (o.finished) h += row("Boxes here", `${o.ups} of ${o.finished} broke up`);
      if (o.judged) h += row("Breakouts", `${o.reached} of ${o.judged} reached a box higher`);
      h += row("Typical box", `${(o.height * 100).toFixed(1)}% tall, ${o.bars} bars`);
    }
    h += `<div class="tnote">A guide from this chart's own boxes, not a forecast.</div>`;
    const tip = this.tip;
    tip.innerHTML = h;
    tip.style.display = "block";
    const tw = tip.offsetWidth;
    const th = tip.offsetHeight;
    let left = hv.x - tw - 16;
    if (left < 4) left = Math.min(pw - tw - 4, hv.x + 16);
    const topY = Math.max(30, Math.min(H - TIME_H - th - 4, hv.y - th / 2));
    tip.style.transform = `translate(${Math.round(left)}px, ${Math.round(topY)}px)`;
  }

  renderLegend(c, i) {
    const d = this.data;
    const prev = d.candles[i - 1]?.c ?? c.o;
    const ch = ((c.c - prev) / prev) * 100;
    const part = (k, v, cls = "") => `<span><span class="k">${k}</span> <span class="${cls}">${v}</span></span>`;
    let h = part("O", fmt.price(c.o)) + part("H", fmt.price(c.h)) + part("L", fmt.price(c.l)) + part("C", fmt.price(c.c), fmt.tone(ch));
    h += part("", fmt.pct(ch), fmt.tone(ch));
    if (c.v) h += part("Vol", fmt.size(c.v));
    if (this.opts.studies.has("ma")) {
      if (d.sma_fast[i] != null) h += `<span style="color:${C.maFast}">MA50 ${fmt.price(d.sma_fast[i])}</span>`;
      if (d.sma_slow[i] != null) h += `<span style="color:${C.maSlow}">MA200 ${fmt.price(d.sma_slow[i])}</span>`;
    }
    const gr = this.opts.graham;
    if (gr?.value > 0) {
      const gap = (c.c / gr.value - 1) * 100;
      h += `<span style="color:${C.graham}">Graham ${fmt.price(gr.value)} <span class="${gap > 0 ? "down" : "up"}">(${gap >= 0 ? "price +" : "price "}${gap.toFixed(0)}%)</span></span>`;
    }
    this.legend.innerHTML = h;
  }
}

/** Bars whose close is on the other side of `value` from the close before. */
export function grahamCrosses(cs, value) {
  const out = [];
  for (let i = 1; i < cs.length; i++) {
    const a = cs[i - 1].c >= value;
    const b = cs[i].c >= value;
    if (a !== b) out.push({ at: i, up: b });
  }
  return out;
}

function tag(g, x, y, text, bg, fg) {
  g.font = MONO;
  g.fillStyle = bg;
  g.fillRect(x + 1, y - 9, g.measureText(text).width + 14, 18);
  g.fillStyle = fg;
  g.textBaseline = "middle";
  g.fillText(text, x + 8, y + 0.5);
}

/** A label pinned to the top or bottom of the price axis. */
function edgeTag(g, pw, y, text) {
  g.font = MONO;
  const w = g.measureText(text).width + 14;
  const x = pw - w - 6;
  g.fillStyle = "rgba(112, 136, 255, 0.16)";
  g.strokeStyle = "rgba(112, 136, 255, 0.6)";
  g.lineWidth = 1;
  g.beginPath();
  g.roundRect(x + 0.5, y + 0.5, w, 18, 4);
  g.fill();
  g.stroke();
  g.fillStyle = C.graham;
  g.textBaseline = "middle";
  g.fillText(text, x + 7, y + 9.5);
}

function niceTicks(lo, hi, count) {
  const span = hi - lo;
  const raw = span / count;
  const mag = Math.pow(10, Math.floor(Math.log10(raw)));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) || raw;
  const out = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi; v += step) out.push(v);
  return out;
}

const intraday = (range) => range === "1d" || range === "5d";

function stamp(t, range, long = false) {
  const d = new Date(t * 1000);
  if (intraday(range)) {
    const hm = d.toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
    return long || range === "5d" ? d.toLocaleDateString("en-US", { month: "short", day: "numeric" }) + " " + hm : hm;
  }
  if (range === "5y" && !long) return d.toLocaleDateString("en-US", { month: "short", year: "numeric" });
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", ...(long ? { year: "numeric" } : {}) });
}

function timeTicks(cs, i0, i1, range, want) {
  const every = Math.max(1, Math.ceil((i1 - i0) / want));
  const out = [];
  for (let i = i0 + Math.floor(every / 2); i < i1; i += every) out.push({ i, text: stamp(cs[i].t, range) });
  return out;
}
