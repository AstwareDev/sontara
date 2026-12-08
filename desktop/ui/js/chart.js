// The price chart: candles or a line, volume, and the studies the terminal
// app draws (Darvas boxes, 50/200 averages, Bollinger bands). Drawn on a
// canvas at the screen's real pixel density, so lines stay sharp.
//
// Mouse: wheel zooms around the pointer, drag pans, double-click resets,
// and hovering a candle shows its numbers in a card beside it.
//
// For stocks, Benjamin Graham's value per share is drawn as a dashed
// blue line, so the price can be read against it at a glance.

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
    if (hv && hv.x < pw && hv.y < H - TIME_H) this.renderTip(hi_, xOf(hi_), hv, pw, H);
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
