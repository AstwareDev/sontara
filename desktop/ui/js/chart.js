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
import { icon } from "./icons.js";
import { Drawings } from "./draw.js";

const C = {
  grid: "#15181e",
  axis: "#80858f",
  text: "#a6aab2",
  up: "#3acf85",
  down: "#ff6b6b",
  volUp: "rgba(47, 138, 95, 0.45)",
  volDown: "rgba(166, 74, 74, 0.45)",
  signal: "#5a6dff",
  boxFill: "rgba(90, 109, 255, 0.06)",
  boxLine: "rgba(90, 109, 255, 0.55)",
  maFast: "#8b97ff",
  maSlow: "#8a8f99",
  band: "rgba(140, 146, 160, 0.45)",
  bandFill: "rgba(110, 120, 150, 0.06)",
  cross: "rgba(238, 236, 231, 0.35)",
  label: "#161920",
  graham: "#5a6dff",
  grahamFill: "rgba(90, 109, 255, 0.06)",
  fib: "#c8893a",
  channel: "#c4c6ce",
  cone: "#8a8f99",
  future: "rgba(128, 133, 143, 0.06)",
  ema: "#c8893a",
  vwap: "#8b97ff",
  rsi: "#5a6dff",
  upFill: "#2f8a5f",
  downFill: "#a64a4a",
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
  constructor(outer) {
    // The drawing toolbar sits left of the plot, which gets the rest.
    this.outer = outer;
    outer.classList.add("has-tools");
    const host = document.createElement("div");
    host.className = "chart-plot";
    outer.appendChild(host);
    this.host = host;
    this.ui = loadUi();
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
    this.dr = new Drawings(this);
    this.buildExtras();
    this.bind();
    this.dr.refreshBar();
  }

  /** Scale, indicator and snapshot buttons under the drawing tools. */
  buildExtras() {
    const bar = this.dr.bar;
    const mk = (id, title, svg, fn) => {
      const b = document.createElement("button");
      b.className = "ct-btn";
      b.dataset.id = id;
      b.title = title;
      b.innerHTML = svg;
      b.onclick = fn;
      return b;
    };
    bar.appendChild(Object.assign(document.createElement("i"), { className: "ct-sep" }));
    this.logBtn = mk("log", "Logarithmic price scale", icon("d_log"), () => {
      this.ui.log = !this.ui.log;
      this.saveUi();
    });
    const ind = mk("ind", "Indicators: EMA 20, VWAP, RSI", icon("d_ind"), (e) => {
      e.stopPropagation();
      this.indMenu.hidden = !this.indMenu.hidden;
    });
    this.indMenu = document.createElement("div");
    this.indMenu.className = "ct-menu";
    this.indMenu.hidden = true;
    this.indMenu.addEventListener("mousedown", (e) => e.stopPropagation());
    for (const [k, name, about] of [
      ["ema", "EMA 20", "Exponential average of 20 bars"],
      ["vwap", "VWAP", "Volume-weighted price, per day (1d and 5d)"],
      ["rsi", "RSI 14", "Momentum from 0 to 100, in its own pane"],
    ]) {
      const r = document.createElement("button");
      r.className = "theory-row";
      r.dataset.k = k;
      r.innerHTML = `<span class="tick"></span><span><b>${name}</b><em>${about}</em></span>`;
      r.onclick = () => {
        this.ui[k] = !this.ui[k];
        this.saveUi();
      };
      this.indMenu.appendChild(r);
    }
    document.addEventListener("click", (e) => {
      if (!this.indMenu.contains(e.target)) this.indMenu.hidden = true;
    });
    const cam = mk("cam", "Copy the chart as a picture", icon("d_cam"), () => this.snap(cam));
    bar.append(this.logBtn, ind, cam);
    this.outer.appendChild(this.indMenu);
    this.indBtn = ind;
    this.syncUi();
  }

  saveUi() {
    try {
      localStorage.setItem("sontara.chart.ui", JSON.stringify(this.ui));
    } catch {}
    this.syncUi();
    this.draw();
  }

  syncUi() {
    this.logBtn.classList.toggle("on", !!this.ui.log);
    const n = ["ema", "vwap", "rsi"].filter((k) => this.ui[k]).length;
    this.indBtn.classList.toggle("on", n > 0);
    this.indMenu.querySelectorAll(".theory-row").forEach((r) => r.classList.toggle("on", !!this.ui[r.dataset.k]));
  }

  /** The chart as a PNG: on the clipboard, or saved when that is refused. */
  snap(btn) {
    this.canvas.toBlob(async (blob) => {
      if (!blob) return;
      try {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
        btn.title = "Copied";
      } catch {
        const a = document.createElement("a");
        a.href = URL.createObjectURL(blob);
        a.download = `${this.data?.symbol || "chart"}.png`;
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 4000);
      }
      btn.classList.add("flash");
      setTimeout(() => btn.classList.remove("flash"), 700);
    });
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
    this.dr.load(data ? data.symbol : null);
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
    let f = 0;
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
    const xy = (e) => {
      const r = cv.getBoundingClientRect();
      return [e.clientX - r.left, e.clientY - r.top];
    };
    cv.addEventListener("mousemove", (e) => {
      const r = cv.getBoundingClientRect();
      this.hover = { x: e.clientX - r.left, y: e.clientY - r.top };
      if (this.data && this.dr.move(e, this.hover.x, this.hover.y)) {
        this.draw();
        return;
      }
      if (this.data && this.dr.map && !drag) {
        const over = this.dr.tool === "cursor" && !this.dr.hidden && this.hover.x < this.dr.map.pw && this.dr.hitTest(this.hover.x, this.hover.y);
        cv.style.cursor = over ? "pointer" : "crosshair";
      }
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
      if (e.button !== 0) return;
      const [x, y] = xy(e);
      if (this.data && x < this.plotW() && y < this.host.clientHeight - TIME_H && this.dr.down(e, x, y)) {
        e.preventDefault();
        return;
      }
      drag = { x: e.clientX, view: this.view?.slice() };
    });
    window.addEventListener("mouseup", (e) => {
      drag = null;
      if (this.data && (this.dr.drag || this.dr.creating)) {
        const [x, y] = xy(e);
        this.dr.up(e, x, y);
        this.draw();
      }
    });
    cv.addEventListener("dblclick", (e) => {
      const [x, y] = xy(e);
      if (this.dr.tool !== "cursor" || this.dr.creating || (this.dr.map && this.dr.hitTest(x, y))) return;
      this.reset();
      this.draw();
    });
    cv.addEventListener("mouseenter", () => (this.inside = true));
    this.outer.addEventListener("mouseenter", () => (this.inside = true));
    this.outer.addEventListener("mouseleave", () => (this.inside = false));
    document.addEventListener(
      "keydown",
      (e) => {
        if (this.inside && this.data && this.dr.key(e)) {
          e.preventDefault();
          e.stopPropagation();
        }
      },
      true,
    );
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

  /** A price written for this chart's market (a currency needs more decimals than a share). */
  px(v) {
    return fmt.price(v, this.data?.symbol);
  }

  /** The price axis is as wide as its longest label. */
  measureAxis(hi) {
    this.ctx.font = MONO;
    const w = this.ctx.measureText(this.px(hi * 1.1)).width;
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
    const rsiH = this.ui.rsi ? 66 : 0;
    const priceBottom = H - TIME_H - volH - 8 - (rsiH ? rsiH + 12 : 0);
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
    // A log scale spaces equal percentages equally; it needs a positive floor.
    const lg = this.ui.log && lo > 0;
    const llo = lg ? Math.log(lo) : 0;
    const lhi = lg ? Math.log(hi) : 0;
    const yOf = lg
      ? (p) => top + ((lhi - Math.log(Math.max(p, 1e-9))) / (lhi - llo)) * (priceBottom - top)
      : (p) => top + ((hi - p) / (hi - lo)) * (priceBottom - top);
    const pOf = lg
      ? (y) => Math.exp(lhi - ((y - top) / (priceBottom - top)) * (lhi - llo))
      : (y) => hi - ((y - top) / (priceBottom - top)) * (hi - lo);
    const barSecs = this.barSecs();
    const xOfT = (t) => xOf(idxOfT(cs, t, barSecs));
    const tOfX = (x) => tOfIdx(cs, vf + x / step - 0.5, barSecs);
    this.map = { pw, top, bottom: priceBottom, step, vf, lo, hi, xOfI: xOf, iOfX: (x) => vf + x / step - 0.5, yOfP: yOf, pOfY: pOf, xOfT, tOfX };

    // Grid and price labels.
    g.font = MONO;
    g.textBaseline = "middle";
    const ticks = (lg ? logTicks : niceTicks)(lo, hi, Math.max(3, Math.floor((priceBottom - top) / 56)));
    g.strokeStyle = C.grid;
    g.lineWidth = 1;
    g.fillStyle = C.axis;
    for (const t of ticks) {
      const y = Math.round(yOf(t)) + 0.5;
      g.beginPath();
      g.moveTo(0, y);
      g.lineTo(pw, y);
      g.stroke();
      g.fillText(this.px(t), pw + 8, y);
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
        const t = m.ink === "Fib" ? `${m.label} ${this.px(y1)}` : m.label;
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
      g.beginPath();
      for (let i = i0; i < i1; i++) (i === i0 ? g.moveTo : g.lineTo).call(g, xOf(i), yOf(cs[i].c));
      g.lineTo(xOf(i1 - 1), priceBottom);
      g.lineTo(xOf(i0), priceBottom);
      g.closePath();
      g.fillStyle = "rgba(90, 109, 255, 0.08)";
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
        const col = up ? C.upFill : C.downFill;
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
    // EMA 20 and the day's VWAP.
    const line = (arr, col, w = 1.3, dash) => {
      g.beginPath();
      let started = false;
      for (let i = i0; i < i1; i++) {
        if (arr[i] == null) {
          started = false;
          continue;
        }
        started ? g.lineTo(xOf(i), yOf(arr[i])) : g.moveTo(xOf(i), yOf(arr[i]));
        started = true;
      }
      g.strokeStyle = col;
      g.lineWidth = w;
      g.setLineDash(dash || []);
      g.stroke();
      g.setLineDash([]);
    };
    if (this.ui.ema) line(this.series("ema", cs, () => emaOf(cs, 20)), C.ema);
    if (this.ui.vwap && intraday(d.range)) line(this.series("vwap", cs, () => vwapOf(cs)), C.vwap, 1.3, [5, 3]);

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
          g.fillStyle = "#0a0b0e";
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
    this.dr.paint(g, this.map);
    g.restore();
    this.dr.axisTags(g, (y, text, bg, fg) => tag(g, pw, y, text, bg, fg));
    if (rsiH) this.paintRsi(g, cs, i0, i1, xOf, pw, priceBottom + 12, rsiH);

    if (grahamY != null) {
      const label = this.px(gv);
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
      tag(g, pw, ly, this.px(last.c), lastUp ? "#2f8a5f" : "#a64a4a", "#eeece7");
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
      if (hv.y <= priceBottom) tag(g, pw, y, this.px(pOf(hv.y)), "#252932", "#eeece7");
      const tl = stamp(cs[hi_].t, d.range, true);
      g.font = MONO;
      const tw = g.measureText(tl).width + 12;
      const tx = Math.min(pw - tw, Math.max(0, x - tw / 2));
      g.fillStyle = "#252932";
      g.fillRect(tx, H - TIME_H + 2, tw, TIME_H - 4);
      g.fillStyle = "#eeece7";
      g.textBaseline = "middle";
      g.fillText(tl, tx + 6, H - TIME_H / 2);
    }
    this.renderLegend(cs[n - 1], n - 1);
    const proj = hv && hv.x > nowX && (this.projHit || []).find((p) => hv.x >= p.x0 && hv.x <= p.x1 && hv.y >= p.y0 && hv.y <= p.y1);
    if (proj) this.renderProjTip(proj, hv, pw, H);
    else if (hv && hv.x < pw && hv.y < H - TIME_H && !this.dr.busy()) this.renderTip(hi_, xOf(hi_), hv, pw, H);
    else this.tip.style.display = "none";
  }

  /** Cached indicator series, rebuilt when the candles change. */
  series(key, cs, make) {
    const k = key + cs.length + ":" + (cs[0]?.t || 0) + ":" + (cs[cs.length - 1]?.c ?? 0);
    this.cache = this.cache || {};
    if (!this.cache[key] || this.cache[key].k !== k) this.cache[key] = { k, v: make() };
    return this.cache[key].v;
  }

  /** Seconds between two bars, so drawings can reach past the last one. */
  barSecs() {
    const cs = this.data.candles;
    const gaps = [];
    for (let i = Math.max(1, cs.length - 40); i < cs.length; i++) gaps.push(cs[i].t - cs[i - 1].t);
    gaps.sort((a, b) => a - b);
    return gaps[gaps.length >> 1] || 86400;
  }

  /** RSI 14 in a pane under the price: 30 and 70 marked. */
  paintRsi(g, cs, i0, i1, xOf, pw, y0, h) {
    const rsi = this.series("rsi", cs, () => rsiOf(cs, 14));
    const y = (v) => y0 + h - (v / 100) * h;
    g.save();
    g.beginPath();
    g.rect(0, y0 - 2, pw + this.axisW, h + 4);
    g.clip();
    g.fillStyle = "rgba(90, 109, 255, 0.04)";
    g.fillRect(0, y(70), pw, y(30) - y(70));
    g.strokeStyle = C.grid;
    g.lineWidth = 1;
    g.strokeRect(0.5, y0 + 0.5, pw - 1, h - 1);
    g.setLineDash([3, 4]);
    g.strokeStyle = "rgba(128, 133, 143, 0.5)";
    for (const v of [30, 70]) {
      g.beginPath();
      g.moveTo(0, Math.round(y(v)) + 0.5);
      g.lineTo(pw, Math.round(y(v)) + 0.5);
      g.stroke();
    }
    g.setLineDash([]);
    g.beginPath();
    let on = false;
    for (let i = i0; i < i1; i++) {
      if (rsi[i] == null) continue;
      on ? g.lineTo(xOf(i), y(rsi[i])) : g.moveTo(xOf(i), y(rsi[i]));
      on = true;
    }
    g.strokeStyle = C.rsi;
    g.lineWidth = 1.4;
    g.stroke();
    g.font = MONO;
    g.fillStyle = C.axis;
    g.textBaseline = "middle";
    for (const v of [30, 70]) g.fillText(String(v), pw + 8, y(v));
    const hv = this.hover;
    const last = hv && hv.x < pw ? Math.max(i0, Math.min(i1 - 1, Math.round(this.view[0] + hv.x / ((this.view[1] - this.view[0]) ? pw / (this.view[1] - this.view[0]) : 1) - 0.5))) : i1 - 1;
    const v = rsi[last];
    g.font = '500 11px "Instrument Sans", system-ui, sans-serif';
    g.fillStyle = C.axis;
    g.textBaseline = "top";
    g.fillText("RSI 14", 8, y0 + 4);
    if (v != null) {
      const lw = g.measureText("RSI 14").width;
      g.font = MONO;
      g.fillStyle = C.text;
      g.fillText(v.toFixed(1), 16 + lw, y0 + 4);
    }
    g.restore();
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
    h += row("Open", this.px(c.o)) + row("High", this.px(c.h)) + row("Low", this.px(c.l)) + row("Close", this.px(c.c), fmt.tone(ch));
    h += `<div class="tsep"></div>`;
    h += row(prev != null ? "Change" : "Open to close", `${ch >= 0 ? "+" : ""}${this.px(ch)}`, fmt.tone(ch));
    h += row("Range", `${this.px(range)} <span class="dim">${((range / c.o) * 100).toFixed(2)}%</span>`);
    if (c.v) h += row("Volume", `${fmt.size(c.v)}${avgV ? ` <span class="${c.v > avgV * 1.5 ? "accent" : "dim"}">${(c.v / avgV).toFixed(1)}× avg</span>` : ""}`);
    if (this.opts.studies.has("ma")) {
      if (d.sma_fast[i] != null) h += row(`<i style="background:${C.maFast}"></i>MA 50`, this.px(d.sma_fast[i]));
      if (d.sma_slow[i] != null) h += row(`<i style="background:${C.maSlow}"></i>MA 200`, this.px(d.sma_slow[i]));
    }
    if (this.opts.studies.has("bb") && d.bands[i]) h += row("Bollinger", `${this.px(d.bands[i].lower)} – ${this.px(d.bands[i].upper)}`);
    const gv = this.opts.graham?.value;
    if (gv > 0) {
      const gap = (c.c / gv - 1) * 100;
      h += `<div class="tsep"></div>` + row(`<i style="background:${C.graham}"></i>Graham`, `${this.px(gv)} <span class="${gap > 0 ? "down" : "up"}">${gap >= 0 ? "+" : ""}${gap.toFixed(0)}%</span>`);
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
    h += row("Box", `${this.px(b.bottom)} – ${this.px(b.top)}`);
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
    let h = part("O", this.px(c.o)) + part("H", this.px(c.h)) + part("L", this.px(c.l)) + part("C", this.px(c.c), fmt.tone(ch));
    h += part("", fmt.pct(ch), fmt.tone(ch));
    if (c.v) h += part("Vol", fmt.size(c.v));
    if (this.opts.studies.has("ma")) {
      if (d.sma_fast[i] != null) h += `<span style="color:${C.maFast}">MA50 ${this.px(d.sma_fast[i])}</span>`;
      if (d.sma_slow[i] != null) h += `<span style="color:${C.maSlow}">MA200 ${this.px(d.sma_slow[i])}</span>`;
    }
    const gr = this.opts.graham;
    if (gr?.value > 0) {
      const gap = (c.c / gr.value - 1) * 100;
      h += `<span style="color:${C.graham}">Graham ${this.px(gr.value)} <span class="${gap > 0 ? "down" : "up"}">(${gap >= 0 ? "price +" : "price "}${gap.toFixed(0)}%)</span></span>`;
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
  g.fillStyle = "rgba(90, 109, 255, 0.16)";
  g.strokeStyle = "rgba(90, 109, 255, 0.6)";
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

// ------------------------------------------------------------ chart maths

function loadUi() {
  try {
    return { log: false, ema: false, vwap: false, rsi: false, ...JSON.parse(localStorage.getItem("sontara.chart.ui") || "{}") };
  } catch {
    return { log: false, ema: false, vwap: false, rsi: false };
  }
}

/** Fractional bar index of a time; beyond either end it is extrapolated. */
function idxOfT(cs, t, dt) {
  const n = cs.length;
  if (t <= cs[0].t) return (t - cs[0].t) / dt;
  if (t >= cs[n - 1].t) return n - 1 + (t - cs[n - 1].t) / dt;
  let lo = 0;
  let hi = n - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    cs[mid].t <= t ? (lo = mid) : (hi = mid);
  }
  return lo + (t - cs[lo].t) / (cs[hi].t - cs[lo].t || 1);
}

function tOfIdx(cs, i, dt) {
  const n = cs.length;
  if (i <= 0) return Math.round(cs[0].t + i * dt);
  if (i >= n - 1) return Math.round(cs[n - 1].t + (i - (n - 1)) * dt);
  const a = Math.floor(i);
  return Math.round(cs[a].t + (i - a) * (cs[a + 1].t - cs[a].t));
}

function emaOf(cs, n) {
  const k = 2 / (n + 1);
  const out = new Array(cs.length).fill(null);
  let e = null;
  cs.forEach((c, i) => {
    e = e == null ? c.c : c.c * k + e * (1 - k);
    if (i >= n - 1) out[i] = e;
  });
  return out;
}

/** VWAP that starts over each day. */
function vwapOf(cs) {
  const out = new Array(cs.length).fill(null);
  let day = "";
  let pv = 0;
  let v = 0;
  cs.forEach((c, i) => {
    const d = new Date(c.t * 1000).toDateString();
    if (d !== day) {
      day = d;
      pv = 0;
      v = 0;
    }
    const tp = (c.h + c.l + c.c) / 3;
    pv += tp * (c.v || 0);
    v += c.v || 0;
    out[i] = v > 0 ? pv / v : null;
  });
  return out;
}

/** Wilder's RSI. */
function rsiOf(cs, n) {
  const out = new Array(cs.length).fill(null);
  if (cs.length <= n) return out;
  let up = 0;
  let dn = 0;
  for (let i = 1; i <= n; i++) {
    const d = cs[i].c - cs[i - 1].c;
    d >= 0 ? (up += d) : (dn -= d);
  }
  up /= n;
  dn /= n;
  out[n] = dn === 0 ? (up === 0 ? 50 : 100) : 100 - 100 / (1 + up / dn);
  for (let i = n + 1; i < cs.length; i++) {
    const d = cs[i].c - cs[i - 1].c;
    up = (up * (n - 1) + Math.max(0, d)) / n;
    dn = (dn * (n - 1) + Math.max(0, -d)) / n;
    out[i] = dn === 0 ? (up === 0 ? 50 : 100) : 100 - 100 / (1 + up / dn);
  }
  return out;
}

/** Axis ticks for a log scale: 1, 2, 5 times a power of ten, thinned to fit. */
function logTicks(lo, hi, count) {
  const out = [];
  const a = Math.floor(Math.log10(lo));
  const b = Math.ceil(Math.log10(hi));
  for (let e = a; e <= b; e++) for (const m of [1, 2, 2.5, 5]) {
    const v = m * Math.pow(10, e);
    if (v >= lo && v <= hi) out.push(v);
  }
  if (out.length < 3) return niceTicks(lo, hi, count);
  const keep = Math.max(1, Math.ceil(out.length / count));
  return out.filter((_, i) => i % keep === 0);
}
