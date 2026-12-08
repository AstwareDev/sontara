// Small charts over a row of periods, for the company view: grouped bars,
// stacked bars or lines, a value axis, period names, an optional % row
// above the bars (growth, or a beat) and a dashed reference line (a
// median). Hovering a period shows every number for it.

import * as fmt from "./format.js";

const MONO = '11px "JetBrains Mono", "Cascadia Mono", Consolas, "DejaVu Sans Mono", monospace';
const GRID = "#1a1d24";
const AXIS = "#8b909a";

/**
 * spec = {
 *   kind: "bars" | "stack" | "lines",
 *   series: [{ name, color, values: [number|null] }],
 *   labels: [string],
 *   fmt: (v) => string,
 *   above?: { name, values: [number|null], downGood?: boolean },
 *   ref?: { value, label },
 * }
 */
export function miniChart(spec) {
  const box = document.createElement("div");
  box.className = "mc";
  box.innerHTML = `<div class="mc-legend"></div><div class="mc-plot"><canvas></canvas><div class="mc-tip"></div></div>`;
  const legend = box.querySelector(".mc-legend");
  const plot = box.querySelector(".mc-plot");
  const cv = box.querySelector("canvas");
  const tip = box.querySelector(".mc-tip");
  let hover = null;
  let geom = null;

  const last = (vals) => {
    for (let i = vals.length - 1; i >= 0; i--) if (vals[i] != null) return vals[i];
    return null;
  };
  legend.innerHTML = spec.series
    .map((s) => `<span class="mc-key"><i style="background:${s.color}"></i>${fmt.esc(s.name)} <b class="num">${last(s.values) != null ? spec.fmt(last(s.values)) : "—"}</b></span>`)
    .join("") + (spec.ref ? `<span class="mc-key ref"><i></i>${fmt.esc(spec.ref.label)}</span>` : "");

  const draw = () => {
    const dpr = window.devicePixelRatio || 1;
    const W = plot.clientWidth;
    const H = plot.clientHeight;
    if (!W || !H) return;
    cv.width = Math.round(W * dpr);
    cv.height = Math.round(H * dpr);
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const n = spec.labels.length;
    if (!n) return;

    // The value range.
    let lo = Infinity;
    let hi = -Infinity;
    if (spec.kind === "stack") {
      for (let i = 0; i < n; i++) {
        const sum = spec.series.reduce((a, s) => a + (s.values[i] || 0), 0);
        hi = Math.max(hi, sum);
      }
      lo = 0;
    } else {
      for (const s of spec.series) for (const v of s.values) if (v != null && isFinite(v)) {
        lo = Math.min(lo, v);
        hi = Math.max(hi, v);
      }
      if (spec.ref) {
        lo = Math.min(lo, spec.ref.value);
        hi = Math.max(hi, spec.ref.value);
      }
      if (spec.kind === "bars") {
        lo = Math.min(0, lo);
        hi = Math.max(0, hi);
      }
    }
    if (!isFinite(lo) || !isFinite(hi)) {
      g.fillStyle = AXIS;
      g.font = '12px "Instrument Sans", system-ui, sans-serif';
      g.fillText("Not reported.", 8, 20);
      return;
    }
    if (hi === lo) {
      hi += Math.abs(hi) * 0.1 || 1;
      lo -= spec.kind === "lines" ? Math.abs(lo) * 0.1 || 1 : 0;
    }
    if (spec.kind === "lines") {
      const pad = (hi - lo) * 0.12;
      hi += pad;
      lo -= pad;
    } else hi += (hi - lo) * 0.04;

    g.font = MONO;
    const ticks = nice(lo, hi, Math.max(2, Math.floor(H / 46)));
    const axisW = Math.ceil(Math.max(...ticks.map((t) => g.measureText(spec.fmt(t)).width))) + 12;
    const aboveH = spec.above ? 18 : 4;
    const bottom = H - 20;
    const top = aboveH + 4;
    const left = axisW;
    const pw = W - left - 4;
    const yOf = (v) => top + ((hi - v) / (hi - lo)) * (bottom - top);
    const slot = pw / n;
    const xOf = (i) => left + slot * (i + 0.5);
    geom = { left, slot, n, top, bottom, W };

    // Grid and axis.
    g.textBaseline = "middle";
    for (const t of ticks) {
      const y = Math.round(yOf(t)) + 0.5;
      g.strokeStyle = GRID;
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(left, y);
      g.lineTo(W, y);
      g.stroke();
      g.fillStyle = AXIS;
      g.textAlign = "right";
      g.fillText(spec.fmt(t), left - 8, y);
    }
    g.textAlign = "left";
    if (lo < 0 && hi > 0) {
      g.strokeStyle = "#2c323e";
      g.beginPath();
      g.moveTo(left, Math.round(yOf(0)) + 0.5);
      g.lineTo(W, Math.round(yOf(0)) + 0.5);
      g.stroke();
    }

    // The hovered period.
    if (hover != null) {
      g.fillStyle = "rgba(112, 136, 255, 0.07)";
      g.fillRect(left + slot * hover, top - 2, slot, bottom - top + 4);
    }

    // Period names, as many as fit.
    g.fillStyle = AXIS;
    g.textBaseline = "alphabetic";
    const lw = Math.max(...spec.labels.map((l) => g.measureText(l).width)) + 10;
    const every = Math.max(1, Math.ceil(lw / slot));
    for (let i = n - 1; i >= 0; i -= every) {
      const w = g.measureText(spec.labels[i]).width;
      g.fillStyle = i === hover ? "#eeece7" : AXIS;
      g.fillText(spec.labels[i], Math.max(0, Math.min(W - w, xOf(i) - w / 2)), H - 5);
    }

    // The data.
    const k = spec.series.length;
    if (spec.kind === "bars") {
      const group = Math.min(slot * 0.74, 18 * k + 4);
      const bw = Math.max(2, (group - (k - 1) * 2) / k);
      spec.series.forEach((s, j) => {
        g.fillStyle = s.color;
        s.values.forEach((v, i) => {
          if (v == null) return;
          const x = xOf(i) - group / 2 + j * (bw + 2);
          const y0 = yOf(0);
          const y1 = yOf(v);
          g.globalAlpha = hover == null || hover === i ? 0.92 : 0.55;
          roundBar(g, x, Math.min(y0, y1), bw, Math.max(1, Math.abs(y1 - y0)), v >= 0);
        });
      });
      g.globalAlpha = 1;
    } else if (spec.kind === "stack") {
      const bw = Math.min(slot * 0.62, 26);
      for (let i = 0; i < n; i++) {
        let acc = 0;
        spec.series.forEach((s) => {
          const v = s.values[i] || 0;
          if (!v) return;
          g.fillStyle = s.color;
          g.globalAlpha = hover == null || hover === i ? 0.95 : 0.6;
          g.fillRect(xOf(i) - bw / 2, yOf(acc + v), bw, yOf(acc) - yOf(acc + v) - 1);
          acc += v;
        });
      }
      g.globalAlpha = 1;
    } else {
      spec.series.forEach((s) => {
        g.strokeStyle = s.color;
        g.lineWidth = 1.8;
        g.lineJoin = "round";
        g.beginPath();
        let on = false;
        s.values.forEach((v, i) => {
          if (v == null) {
            on = false;
            return;
          }
          on ? g.lineTo(xOf(i), yOf(v)) : g.moveTo(xOf(i), yOf(v));
          on = true;
        });
        g.stroke();
        s.values.forEach((v, i) => {
          if (v == null) return;
          g.fillStyle = i === hover ? s.color : "#0f1114";
          g.strokeStyle = s.color;
          g.lineWidth = 1.4;
          g.beginPath();
          g.arc(xOf(i), yOf(v), i === hover ? 3.6 : 2.4, 0, Math.PI * 2);
          g.fill();
          g.stroke();
        });
      });
    }

    // The reference line.
    if (spec.ref) {
      const y = Math.round(yOf(spec.ref.value)) + 0.5;
      g.strokeStyle = "rgba(238, 236, 231, 0.45)";
      g.setLineDash([4, 4]);
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(left, y);
      g.lineTo(W, y);
      g.stroke();
      g.setLineDash([]);
    }

    // The % row above.
    if (spec.above) {
      g.font = '10.5px "JetBrains Mono", Consolas, monospace';
      g.textBaseline = "middle";
      const cw = g.measureText("+00%").width + 6;
      const step = Math.max(1, Math.ceil(cw / slot));
      for (let i = n - 1; i >= 0; i -= step) {
        const v = spec.above.values[i];
        if (v == null) continue;
        const good = spec.above.downGood ? v < 0 : v > 0;
        g.fillStyle = Math.abs(v) < 0.5 ? AXIS : good ? "#3acf85" : "#ff6b6b";
        const t = (v > 0 ? "+" : "") + v.toFixed(0) + "%";
        const w = g.measureText(t).width;
        g.fillText(t, xOf(i) - w / 2, 9);
      }
    }
  };

  const showTip = (i, mx) => {
    if (i == null) {
      tip.style.display = "none";
      return;
    }
    let h = `<div class="th">${fmt.esc(spec.labels[i])}</div>`;
    for (const s of spec.series) {
      const v = s.values[i];
      h += `<div class="tr"><span class="tk"><i style="background:${s.color}"></i>${fmt.esc(s.name)}</span><span class="tv num">${v == null ? "—" : spec.fmt(v)}</span></div>`;
    }
    if (spec.kind === "stack") {
      const sum = spec.series.reduce((a, s) => a + (s.values[i] || 0), 0);
      h += `<div class="tr"><span class="tk">total</span><span class="tv num">${spec.fmt(sum)}</span></div>`;
    }
    if (spec.above && spec.above.values[i] != null) {
      const v = spec.above.values[i];
      const good = spec.above.downGood ? v < 0 : v > 0;
      h += `<div class="tsep"></div><div class="tr"><span class="tk">${fmt.esc(spec.above.name)}</span><span class="tv num ${good ? "up" : "down"}">${fmt.pct(v)}</span></div>`;
    }
    if (spec.ref) h += `<div class="tr"><span class="tk">${fmt.esc(spec.ref.label)}</span><span class="tv num"></span></div>`;
    tip.innerHTML = h;
    tip.style.display = "block";
    const tw = tip.offsetWidth;
    let x = mx + 14;
    if (x + tw > geom.W - 4) x = mx - tw - 14;
    tip.style.transform = `translate(${Math.max(0, x)}px, ${geom.top}px)`;
  };

  cv.addEventListener("mousemove", (e) => {
    if (!geom) return;
    const r = cv.getBoundingClientRect();
    const mx = e.clientX - r.left;
    const i = Math.floor((mx - geom.left) / geom.slot);
    const at = i >= 0 && i < geom.n ? i : null;
    if (at !== hover) {
      hover = at;
      draw();
    }
    showTip(at, mx);
  });
  cv.addEventListener("mouseleave", () => {
    hover = null;
    showTip(null);
    draw();
  });
  new ResizeObserver(() => draw()).observe(plot);
  requestAnimationFrame(draw);
  return box;
}

function roundBar(g, x, y, w, h, up) {
  const r = Math.min(2.5, w / 2, h / 2);
  g.beginPath();
  if (up) g.roundRect(x, y, w, h, [r, r, 0, 0]);
  else g.roundRect(x, y, w, h, [0, 0, r, r]);
  g.fill();
}

function nice(lo, hi, count) {
  const raw = (hi - lo) / count;
  const mag = Math.pow(10, Math.floor(Math.log10(raw)));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw) || raw;
  const out = [];
  for (let v = Math.ceil(lo / step) * step; v <= hi + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return out;
}
