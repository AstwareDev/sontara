// The things Kimi shows in the chat: a candle chart (with its own lines),
// a card of figures, a table, bars, headlines and a forecast. Each takes the
// widget the Rust agent sent and returns a DOM node.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { openView, state, toast } from "./store.js";

const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
const el = (html) => {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
};
const alpha = (hex, a) => {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${n >> 16}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
};

// ---------------------------------------------------------------- candles

function when(t, span) {
  const d = new Date(t * 1000);
  return span < 80000
    ? d.toLocaleString("en-GB", { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" })
    : d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "2-digit" });
}

/** A canvas of candles: real ones, then `ghosts` (a forecast) see-through
 * with a dashed outline, and horizontal `levels`. Hover for the numbers. */
export function candleChart({ candles, ghosts = [], levels = [], height = 210 }) {
  const box = el(`<div class="wg-chart" style="height:${height}px"><canvas></canvas><div class="wg-tip"></div></div>`);
  const cv = box.querySelector("canvas");
  const tip = box.querySelector(".wg-tip");
  const all = [...candles, ...ghosts];
  const span = candles.length > 1 ? candles[1].t - candles[0].t : 86400;
  let hover = null;
  let geom = null;

  const draw = () => {
    const w = box.clientWidth;
    const h = box.clientHeight;
    if (!w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    cv.width = Math.round(w * dpr);
    cv.height = Math.round(h * dpr);
    cv.style.width = w + "px";
    cv.style.height = h + "px";
    const g = cv.getContext("2d");
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, w, h);
    const UP = css("--up") || "#3acf85";
    const DOWN = css("--down") || "#ff6b6b";
    const SIGNAL = css("--signal") || "#7088ff";
    const DIM = css("--dim") || "#80858f";
    const padR = 58;
    const padB = 20;
    const pw = w - padR;
    const ph = h - padB - 6;
    let lo = Math.min(...all.map((k) => k.l), ...levels.map((l) => l.price));
    let hi = Math.max(...all.map((k) => k.h), ...levels.map((l) => l.price));
    const pad = (hi - lo || hi * 0.02) * 0.08;
    lo -= pad;
    hi += pad;
    const y = (p) => 6 + (1 - (p - lo) / (hi - lo)) * ph;
    const step = pw / Math.max(1, all.length);
    const x = (i) => step * (i + 0.5);
    g.font = '10.5px "JetBrains Mono", ui-monospace, monospace';
    g.textBaseline = "middle";
    // grid and price axis
    for (let k = 0; k <= 4; k++) {
      const p = lo + ((hi - lo) * k) / 4;
      const yy = Math.round(y(p)) + 0.5;
      g.strokeStyle = "rgba(255,255,255,0.05)";
      g.beginPath();
      g.moveTo(0, yy);
      g.lineTo(pw, yy);
      g.stroke();
      g.fillStyle = DIM;
      g.textAlign = "left";
      g.fillText(fmt.price(p), pw + 6, yy);
    }
    // dates
    g.textBaseline = "alphabetic";
    g.fillStyle = DIM;
    [0, Math.floor(all.length / 2), all.length - 1].forEach((i, n) => {
      if (!all[i]) return;
      g.textAlign = n === 0 ? "left" : n === 2 ? "right" : "center";
      g.fillText(when(all[i].t, span), n === 0 ? 2 : n === 2 ? pw - 2 : x(i), h - 5);
    });
    // candles
    const bw = Math.max(2, Math.min(step * 0.66, 16));
    all.forEach((k, i) => {
      const ghost = i >= candles.length;
      const col = k.c >= k.o ? UP : DOWN;
      const cx = Math.round(x(i)) + 0.5;
      g.strokeStyle = alpha(col, ghost ? 0.6 : 0.95);
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(cx, y(k.h));
      g.lineTo(cx, y(k.l));
      g.stroke();
      const top = Math.min(y(k.o), y(k.c));
      const bh = Math.max(1.5, Math.abs(y(k.c) - y(k.o)));
      const bx = Math.round(cx - bw / 2);
      if (ghost) {
        g.fillStyle = alpha(col, 0.2);
        g.fillRect(bx, top, Math.round(bw), bh);
        g.strokeStyle = alpha(col, 0.9);
        g.setLineDash([3, 2]);
        g.strokeRect(bx + 0.5, Math.round(top) + 0.5, Math.round(bw), Math.round(bh));
        g.setLineDash([]);
      } else {
        g.fillStyle = col;
        g.fillRect(bx, top, Math.round(bw), bh);
      }
    });
    // where the forecast begins
    if (ghosts.length) {
      const dx = Math.round(step * candles.length) + 0.5;
      g.strokeStyle = alpha(SIGNAL, 0.5);
      g.setLineDash([2, 4]);
      g.beginPath();
      g.moveTo(dx, 4);
      g.lineTo(dx, ph + 6);
      g.stroke();
      g.setLineDash([]);
      g.font = '600 10.5px "Instrument Sans", system-ui, sans-serif';
      g.fillStyle = alpha(SIGNAL, 0.95);
      g.textBaseline = "top";
      g.textAlign = "left";
      g.fillText("Kimi's guess →", dx + 6, 8);
    }
    // levels
    levels.forEach((l, n) => {
      const yy = Math.round(y(l.price)) + 0.5;
      const col = n % 2 ? "#e8b04a" : SIGNAL;
      g.strokeStyle = alpha(col, 0.75);
      g.setLineDash([5, 4]);
      g.beginPath();
      g.moveTo(0, yy);
      g.lineTo(pw, yy);
      g.stroke();
      g.setLineDash([]);
      g.font = '600 10.5px "Instrument Sans", system-ui, sans-serif';
      const label = `${l.label} ${fmt.price(l.price)}`;
      const tw = g.measureText(label).width + 10;
      g.fillStyle = "rgba(8,9,11,0.82)";
      g.fillRect(6, yy - 17, tw, 15);
      g.fillStyle = col;
      g.textAlign = "left";
      g.textBaseline = "middle";
      g.fillText(label, 11, yy - 9.5);
    });
    if (hover != null && all[hover]) {
      const cx = Math.round(x(hover)) + 0.5;
      g.strokeStyle = "rgba(255,255,255,0.25)";
      g.beginPath();
      g.moveTo(cx, 4);
      g.lineTo(cx, ph + 6);
      g.stroke();
    }
    geom = { step, pw };
  };

  box.addEventListener("pointermove", (e) => {
    if (!geom) return;
    const r = box.getBoundingClientRect();
    const px = e.clientX - r.left;
    const i = Math.floor(px / geom.step);
    if (px > geom.pw || i < 0 || i >= all.length) {
      hover = null;
      tip.style.display = "none";
    } else {
      hover = i;
      const k = all[i];
      tip.style.display = "block";
      tip.innerHTML = `<b>${when(k.t, span)}</b>${i >= candles.length ? ` <i>guess</i>` : ""}<br>O ${fmt.price(k.o)} · H ${fmt.price(k.h)}<br>L ${fmt.price(k.l)} · C ${fmt.price(k.c)}`;
      tip.style.left = Math.min(px + 12, r.width - 150) + "px";
    }
    draw();
  });
  box.addEventListener("pointerleave", () => {
    hover = null;
    tip.style.display = "none";
    draw();
  });
  new ResizeObserver(draw).observe(box);
  requestAnimationFrame(draw);
  return box;
}

// ---------------------------------------------------------------- widgets

const card = (title, body, extra = "") =>
  el(`<div class="wg ${extra}"><div class="wg-head"><b>${fmt.esc(title)}</b></div>${body}</div>`);

function chartWidget(w) {
  const node = card(w.title || `${w.symbol} · ${w.range}`, "", "wg-chart-card");
  const last = w.candles[w.candles.length - 1];
  const first = w.candles[0];
  if (last && first) {
    const chg = (last.c / first.o - 1) * 100;
    node.querySelector(".wg-head").insertAdjacentHTML("beforeend", `<span class="num ${fmt.tone(chg)}">${fmt.price(last.c)} · ${fmt.pct(chg)}</span>`);
  }
  node.appendChild(candleChart({ candles: w.candles, levels: w.levels }));
  const open = el(`<button class="chip off wg-act">${icon("chart")} Open ${fmt.esc(w.symbol)}</button>`);
  open.onclick = () => openView("chart", w.symbol);
  node.querySelector(".wg-head").appendChild(open);
  return node;
}

function metricsWidget(w) {
  const cells = w.items
    .map((m) => `<div class="wg-metric"><span class="wg-ml">${fmt.esc(m.label)}</span><span class="wg-mv num ${m.tone === "up" ? "up" : m.tone === "down" ? "down" : ""}">${fmt.esc(m.value)}</span>${m.note ? `<span class="wg-mn">${fmt.esc(m.note)}</span>` : ""}</div>`)
    .join("");
  return card(w.title, `<div class="wg-metrics">${cells}</div>`);
}

const NUMERIC = /^[-+−$€£]?[\d.,]+\s?(%|x|[KMBT]|bn|m|days?)?$/i;

function tableWidget(w) {
  const num = w.columns.map((_, c) => w.rows.length && w.rows.every((r) => !r[c] || NUMERIC.test(String(r[c]).trim())));
  const head = w.columns.map((c, i) => `<th class="${num[i] ? "r" : ""}">${fmt.esc(c)}</th>`).join("");
  const rows = w.rows
    .map((r) => `<tr>${w.columns.map((_, i) => `<td class="${num[i] ? "r num" : ""}">${fmt.esc(r[i] ?? "")}</td>`).join("")}</tr>`)
    .join("");
  return card(w.title, `<div class="wg-scroll"><table class="wg-table"><thead><tr>${head}</tr></thead><tbody>${rows}</tbody></table></div>`);
}

function barsWidget(w) {
  const max = Math.max(...w.items.map((b) => Math.abs(b.value)), 1e-9);
  const neg = w.items.some((b) => b.value < 0);
  const rows = w.items
    .map((b) => {
      const pct = (Math.abs(b.value) / max) * (neg ? 50 : 100);
      const style = neg ? `left:${b.value < 0 ? 50 - pct : 50}%;width:${pct}%` : `left:0;width:${pct}%`;
      return `<div class="wg-bar"><span class="wg-bl" title="${fmt.esc(b.note || b.label)}">${fmt.esc(b.label)}</span>
        <span class="wg-track">${neg ? `<i class="wg-zero"></i>` : ""}<i class="wg-fill ${b.value < 0 ? "neg" : ""}" style="${style}"></i></span>
        <span class="wg-bv num">${fmt.esc(Number(b.value).toLocaleString("en-US", { maximumFractionDigits: 2 }))}${w.unit ? `<em>${fmt.esc(w.unit)}</em>` : ""}</span></div>`;
    })
    .join("");
  return card(w.title, `<div class="wg-bars">${rows}</div>`);
}

function newsWidget(w) {
  const rows = w.items
    .map((s) => `<a class="wg-story" href="#" data-url="${fmt.esc(s.url)}"><span class="wg-sm">${fmt.esc(s.publisher)} · ${fmt.ago(s.time)}</span><span class="wg-st">${fmt.esc(s.title)}</span></a>`)
    .join("");
  const node = card(`News · ${w.symbol}`, `<div class="wg-news">${rows}</div>`);
  node.querySelectorAll(".wg-story").forEach((a) => {
    a.onclick = (e) => {
      e.preventDefault();
      if (a.dataset.url) call("open_link", { url: a.dataset.url }).catch(toast);
    };
  });
  return node;
}

function forecastWidget(w) {
  const f = w.forecast;
  const end = f.candles[f.candles.length - 1]?.c;
  const tone = f.bias === "up" ? "up" : f.bias === "down" ? "down" : "";
  const arrow = f.bias === "up" ? "▲" : f.bias === "down" ? "▼" : "▬";
  const li = (a, cls = "") => a.map((t) => `<li class="${cls}">${fmt.esc(t)}</li>`).join("");
  const node = el(`<div class="wg wg-forecast">
    <div class="wg-head"><b>${fmt.esc(f.symbol)} forecast</b>
      <span class="wg-bias ${tone}">${arrow} leans ${f.bias}</span>
      <span class="wg-conf" title="How sure the model says it is"><i style="width:${f.confidence}%"></i></span><span class="num dim">${f.confidence}% sure</span></div>
    <div class="wg-fc-chart"></div>
    <p class="wg-sum">${fmt.esc(f.summary)}</p>
    <div class="wg-cols">
      <div><h4>Why</h4><ul>${li(f.reasons)}</ul></div>
      ${f.risks.length ? `<div><h4>What could go wrong</h4><ul>${li(f.risks, "risk")}</ul></div>` : ""}
    </div>
    <div class="wg-foot"><span class="dim">Next ${f.candles.length} bars end near <b class="num">${fmt.price(end)}</b> (last close <span class="num">${fmt.price(w.last_close)}</span>). A model's guess, not advice.</span>
      <span class="spacer"></span><button class="chip off" data-a="chart">${icon("chart")} On the chart</button><button class="chip off" data-a="clear">Clear from chart</button></div>
  </div>`);
  node.querySelector(".wg-fc-chart").appendChild(candleChart({ candles: w.recent, ghosts: f.candles, height: 200 }));
  node.querySelector('[data-a="chart"]').onclick = () => openView("chart", f.symbol);
  node.querySelector('[data-a="clear"]').onclick = () => {
    state.analyst.delete(f.symbol);
    import("./store.js").then((m) => m.pub("chart"));
    toast("Forecast cleared from the chart.", false);
  };
  return node;
}

const BUILD = { chart: chartWidget, metrics: metricsWidget, table: tableWidget, bars: barsWidget, news: newsWidget, forecast: forecastWidget };

/** The DOM node for a widget the agent sent. */
export function widget(w) {
  try {
    return BUILD[w.type]?.(w) ?? el(`<div class="wg"><span class="dim">Can't show a ${fmt.esc(w.type)} yet.</span></div>`);
  } catch (e) {
    return el(`<div class="wg"><span class="error-text">Couldn't draw this widget: ${fmt.esc(e.message)}</span></div>`);
  }
}
