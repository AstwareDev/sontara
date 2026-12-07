// The price chart: candles or a line, volume, and the studies the terminal
// app draws (Darvas boxes, 50/200 averages, Bollinger bands). Drawn on a
// canvas at the screen's real pixel density, so lines stay sharp.
//
// Mouse: wheel zooms around the pointer, drag pans, double-click resets.

import * as fmt from "./format.js";

const C = {
  grid: "#14131e",
  axis: "#74708a",
  text: "#aca8c2",
  up: "#26d07c",
  down: "#ff5c66",
  volUp: "rgba(38, 208, 124, 0.28)",
  volDown: "rgba(255, 92, 102, 0.28)",
  violet: "#9a86ff",
  boxFill: "rgba(154, 134, 255, 0.07)",
  boxLine: "rgba(154, 134, 255, 0.55)",
  maFast: "#5ca6ff",
  maSlow: "#f0b050",
  band: "rgba(150, 146, 190, 0.45)",
  bandFill: "rgba(120, 112, 170, 0.06)",
  cross: "rgba(224, 222, 238, 0.35)",
  label: "#161521",
};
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
    this.ctx = this.canvas.getContext("2d");
    this.data = null;
    this.view = null; // [from, to) candle indexes, may be fractional
    this.hover = null; // { x, y }
    this.opts = { style: "candles", studies: new Set(), range: "6m" };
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
    this.data = data;
    this.opts = { ...this.opts, ...opts };
    if (!keepView) this.reset();
    this.draw();
  }

  reset() {
    if (!this.data) return;
    const n = this.data.candles.length;
    this.view = [Math.min(this.data.start || 0, Math.max(0, n - 10)), n];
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
        let from = Math.max(-w * 0.5, Math.min(n - w * 0.5, drag.view[0] - dx));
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
        const w = Math.max(12, Math.min(n * 1.2, (b - a) * k));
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

    // Darvas boxes: hairline violet, never filled solid.
    if (this.opts.studies.has("box")) {
      for (const b of d.boxes) {
        if (b.end < i0 || b.start >= i1) continue;
        const x0 = xOf(b.start) - step / 2;
        const x1 = xOf(b.end) + step / 2;
        const y0 = yOf(b.top);
        const y1 = yOf(b.bottom);
        g.fillStyle = C.boxFill;
        g.fillRect(x0, y0, x1 - x0, y1 - y0);
        g.strokeStyle = C.boxLine;
        g.lineWidth = 1;
        g.strokeRect(Math.round(x0) + 0.5, Math.round(y0) + 0.5, Math.round(x1 - x0), Math.round(y1 - y0));
        if (b.broke) {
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
      grad.addColorStop(0, "rgba(154, 134, 255, 0.22)");
      grad.addColorStop(1, "rgba(154, 134, 255, 0)");
      g.beginPath();
      for (let i = i0; i < i1; i++) (i === i0 ? g.moveTo : g.lineTo).call(g, xOf(i), yOf(cs[i].c));
      g.lineTo(xOf(i1 - 1), priceBottom);
      g.lineTo(xOf(i0), priceBottom);
      g.closePath();
      g.fillStyle = grad;
      g.fill();
      g.beginPath();
      for (let i = i0; i < i1; i++) (i === i0 ? g.moveTo : g.lineTo).call(g, xOf(i), yOf(cs[i].c));
      g.strokeStyle = C.violet;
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
    g.restore();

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
      tag(g, pw, ly, fmt.price(last.c), lastUp ? C.up : C.down, "#06060a");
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
      if (hv.y <= priceBottom) tag(g, pw, y, fmt.price(pOf(hv.y)), "#2a283c", "#e0deee");
      const tl = stamp(cs[hi_].t, d.range, true);
      g.font = MONO;
      const tw = g.measureText(tl).width + 12;
      const tx = Math.min(pw - tw, Math.max(0, x - tw / 2));
      g.fillStyle = "#2a283c";
      g.fillRect(tx, H - TIME_H + 2, tw, TIME_H - 4);
      g.fillStyle = "#e0deee";
      g.textBaseline = "middle";
      g.fillText(tl, tx + 6, H - TIME_H / 2);
    }
    this.renderLegend(cs[hi_], hi_);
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
    this.legend.innerHTML = h;
  }
}

function tag(g, x, y, text, bg, fg) {
  g.font = MONO;
  g.fillStyle = bg;
  g.fillRect(x + 1, y - 9, g.measureText(text).width + 14, 18);
  g.fillStyle = fg;
  g.textBaseline = "middle";
  g.fillText(text, x + 8, y + 0.5);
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
