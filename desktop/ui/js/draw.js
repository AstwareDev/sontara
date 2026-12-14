// Drawing tools for the chart: trend lines, rays, horizontal and vertical
// lines, rectangles, Fibonacci retracements, parallel channels, arrows, a
// measure tool, notes, a freehand brush and long/short position boxes.
//
// A drawing is anchored to (time, price), not to the screen, so it stays
// put when the chart is zoomed, panned or switched to another range. They
// are saved per symbol in localStorage.
//
// Draw: pick a tool on the left, then click (or click and drag) on the
// chart. Magnet snaps points to the open, high, low and close of the
// nearest candle. Pick a drawing to move it, drag its handles, change its
// colour or delete it. Esc cancels, Delete removes, Ctrl+Z undoes.

import { icon } from "./icons.js";
import * as fmt from "./format.js";

const KEY = "sontara.draw.v1";
const COLORS = ["#5a6dff", "#eeece7", "#3acf85", "#ff6b6b", "#c8893a", "#8b97ff", "#a6aab2", "#80858f"];
const FIB = [0, 0.236, 0.382, 0.5, 0.618, 0.786, 1, 1.272, 1.618];
const HIT = 7;

/** Tool name, label, points needed, how it is drawn. */
export const TOOLS = [
  { id: "cursor", label: "Select", hint: "Esc", n: 0 },
  { id: "trend", label: "Trend line", n: 2 },
  { id: "ray", label: "Ray", n: 2 },
  { id: "hline", label: "Horizontal line", n: 1 },
  { id: "vline", label: "Vertical line", n: 1 },
  { id: "rect", label: "Rectangle", n: 2 },
  { id: "fib", label: "Fibonacci retracement", n: 2 },
  { id: "channel", label: "Parallel channel", n: 3 },
  { id: "arrow", label: "Arrow", n: 2 },
  { id: "measure", label: "Measure", n: 2 },
  { id: "position", label: "Long / short position", n: 2 },
  { id: "text", label: "Note", n: 1 },
  { id: "brush", label: "Brush", n: 0 },
];

const store = {
  load() {
    try {
      return JSON.parse(localStorage.getItem(KEY) || "{}") || {};
    } catch {
      return {};
    }
  },
  save(all) {
    try {
      localStorage.setItem(KEY, JSON.stringify(all));
    } catch {}
  },
};

let uid = 0;
const newId = () => "d" + Date.now().toString(36) + (uid++).toString(36);

export class Drawings {
  constructor(chart) {
    this.ch = chart;
    this.symbol = null;
    this.items = [];
    this.tool = "cursor";
    this.sticky = false;
    this.sel = null;
    this.creating = null; // { item, need }
    this.drag = null; // { kind: "move" | "handle", ... }
    this.hover = null;
    this.magnet = true;
    this.hidden = false;
    this.undoStack = [];
    this.color = COLORS[0];
    this.map = null;
    this.buildBar();
    this.buildStyle();
  }

  // ------------------------------------------------------------- storage

  /** Switches to another symbol's drawings. */
  load(symbol) {
    if (symbol === this.symbol) return;
    this.symbol = symbol;
    this.items = (store.load()[symbol] || []).filter((d) => d && d.pts && d.pts.length);
    this.sel = null;
    this.creating = null;
    this.undoStack = [];
    this.refreshBar();
  }

  persist() {
    if (!this.symbol) return;
    const all = store.load();
    if (this.items.length) all[this.symbol] = this.items;
    else delete all[this.symbol];
    store.save(all);
  }

  snapshot() {
    this.undoStack.push(JSON.stringify(this.items));
    if (this.undoStack.length > 60) this.undoStack.shift();
  }

  undo() {
    const s = this.undoStack.pop();
    if (s == null) return;
    this.items = JSON.parse(s);
    this.sel = null;
    this.creating = null;
    this.persist();
    this.refreshBar();
    this.ch.draw();
  }

  // ------------------------------------------------------------ toolbar

  buildBar() {
    const bar = document.createElement("div");
    bar.className = "ct-bar";
    this.bar = bar;
    const btn = (id, title, svg, onclick) => {
      const b = document.createElement("button");
      b.className = "ct-btn";
      b.dataset.id = id;
      b.title = title;
      b.innerHTML = svg;
      b.onclick = onclick;
      return b;
    };
    for (const t of TOOLS) {
      const b = btn(t.id, t.label + (t.hint ? ` (${t.hint})` : ""), icon("d_" + t.id), () => this.pick(t.id, false));
      b.ondblclick = () => this.pick(t.id, true);
      bar.appendChild(b);
    }
    bar.appendChild(Object.assign(document.createElement("i"), { className: "ct-sep" }));
    bar.appendChild(btn("magnet", "Magnet: snap to open, high, low, close", icon("d_magnet"), () => {
      this.magnet = !this.magnet;
      this.refreshBar();
    }));
    bar.appendChild(btn("eye", "Show or hide drawings", icon("d_eye"), () => {
      this.hidden = !this.hidden;
      this.sel = null;
      this.refreshBar();
      this.ch.draw();
    }));
    bar.appendChild(btn("undo", "Undo (Ctrl+Z)", icon("d_undo"), () => this.undo()));
    bar.appendChild(btn("clear", "Remove every drawing on this symbol", icon("d_trash"), () => {
      if (!this.items.length) return;
      this.snapshot();
      this.items = [];
      this.sel = null;
      this.persist();
      this.refreshBar();
      this.ch.draw();
    }));
    this.ch.outer.appendChild(bar);
  }

  refreshBar() {
    this.bar.querySelectorAll(".ct-btn").forEach((b) => {
      const id = b.dataset.id;
      if (TOOLS.some((t) => t.id === id)) b.classList.toggle("on", this.tool === id);
      if (id === "magnet") b.classList.toggle("on", this.magnet);
      if (id === "eye") {
        b.classList.toggle("on", this.hidden);
        b.innerHTML = icon(this.hidden ? "d_eyeoff" : "d_eye");
      }
      if (id === "undo") b.disabled = !this.undoStack.length;
      if (id === "clear") b.disabled = !this.items.length;
    });
    this.ch.canvas.style.cursor = this.tool === "cursor" ? "crosshair" : "copy";
  }

  pick(id, sticky) {
    this.hidden = false;
    this.tool = this.tool === id && id !== "cursor" && !sticky ? "cursor" : id;
    this.sticky = sticky && this.tool !== "cursor";
    this.creating = null;
    if (this.tool !== "cursor") this.sel = null;
    this.refreshBar();
    this.syncStyle();
    this.ch.draw();
  }

  // ---------------------------------------------------- style popover

  buildStyle() {
    const s = document.createElement("div");
    s.className = "ct-style";
    s.hidden = true;
    s.innerHTML =
      COLORS.map((c) => `<button class="sw" data-c="${c}" style="--c:${c}" title="Colour"></button>`).join("") +
      `<i class="ct-sep v"></i><button class="ct-mini" data-a="width" title="Line width">━</button>` +
      `<button class="ct-mini" data-a="dash" title="Solid or dashed">┅</button>` +
      `<button class="ct-mini" data-a="lock" title="Lock in place">${icon("d_lock")}</button>` +
      `<button class="ct-mini" data-a="copy" title="Duplicate">${icon("duplicate")}</button>` +
      `<button class="ct-mini del" data-a="del" title="Delete (Del)">${icon("d_trash")}</button>`;
    s.addEventListener("mousedown", (e) => e.stopPropagation());
    s.addEventListener("click", (e) => {
      const b = e.target.closest("button");
      const it = this.get(this.sel);
      if (!b || !it) return;
      if (b.dataset.c) {
        this.snapshot();
        it.color = b.dataset.c;
        this.color = b.dataset.c;
      } else if (b.dataset.a === "width") {
        this.snapshot();
        it.w = it.w >= 3 ? 1 : (it.w || 1.5) + 0.75;
      } else if (b.dataset.a === "dash") {
        this.snapshot();
        it.dash = !it.dash;
      } else if (b.dataset.a === "lock") {
        this.snapshot();
        it.lock = !it.lock;
      } else if (b.dataset.a === "copy") {
        this.snapshot();
        const c = JSON.parse(JSON.stringify(it));
        c.id = newId();
        const dp = (this.ch.map?.hi - this.ch.map?.lo) * 0.03 || 0;
        c.pts.forEach((p) => (p.p -= dp));
        this.items.push(c);
        this.sel = c.id;
      } else if (b.dataset.a === "del") {
        this.remove(it.id);
      }
      this.persist();
      this.syncStyle();
      this.ch.draw();
    });
    this.styleBar = s;
    this.ch.host.appendChild(s);
  }

  syncStyle() {
    const it = this.get(this.sel);
    const s = this.styleBar;
    s.hidden = !it;
    if (!it) return;
    s.querySelectorAll(".sw").forEach((b) => b.classList.toggle("on", b.dataset.c === it.color));
    s.querySelector('[data-a="lock"]').classList.toggle("on", !!it.lock);
    s.querySelector('[data-a="dash"]').classList.toggle("on", !!it.dash);
    s.querySelector('[data-a="width"]').style.fontWeight = it.w >= 2.25 ? 800 : 400;
  }

  placeStyle() {
    const it = this.get(this.sel);
    const m = this.map;
    if (!it || !m) return;
    const g = this.geom(it);
    const xs = g.handles.map((h) => h.x);
    const ys = g.handles.map((h) => h.y);
    const x = (Math.min(...xs) + Math.max(...xs)) / 2;
    const y = Math.min(...ys);
    const w = this.styleBar.offsetWidth || 330;
    const left = Math.max(6, Math.min(m.pw - w - 6, x - w / 2));
    const top = Math.max(34, Math.min(m.bottom - 40, y - 44));
    this.styleBar.style.transform = `translate(${Math.round(left)}px, ${Math.round(top)}px)`;
  }

  // ------------------------------------------------------------- model

  get(id) {
    return id ? this.items.find((d) => d.id === id) : null;
  }

  remove(id) {
    this.snapshot();
    this.items = this.items.filter((d) => d.id !== id);
    if (this.sel === id) this.sel = null;
    this.persist();
    this.refreshBar();
    this.syncStyle();
    this.ch.draw();
  }

  /** True while a tool is armed or a drawing is being made or moved. */
  busy() {
    return this.tool !== "cursor" || !!this.creating || !!this.drag;
  }

  /** Price tags on the axis for horizontal lines, and the picked drawing. */
  axisTags(g, tag) {
    if (this.hidden || !this.map) return;
    for (const it of this.items) {
      if (it.type !== "hline") continue;
      const y = this.map.yOfP(it.pts[0].p);
      if (y > this.map.top - 4 && y < this.map.bottom + 4) tag(y, fmt.price(it.pts[0].p), it.color, "#0b0d12");
    }
  }

  /** The point under screen (x, y), snapped when the magnet is on. */
  at(x, y, free = false) {
    const m = this.map;
    let t = m.tOfX(x);
    let p = m.pOfY(y);
    if (this.magnet && !free) {
      const cs = this.ch.data.candles;
      const i = Math.max(0, Math.min(cs.length - 1, Math.round(m.iOfX(x))));
      const c = cs[i];
      if (c && Math.abs(m.xOfI(i) - x) < 40) {
        t = c.t;
        let best = null;
        for (const v of [c.o, c.h, c.l, c.c]) {
          const d = Math.abs(m.yOfP(v) - y);
          if (d < 16 && (!best || d < best.d)) best = { v, d };
        }
        if (best) p = best.v;
      }
    }
    return { t, p };
  }

  newItem(type, pt) {
    const it = { id: newId(), type, pts: [pt], color: this.color, w: 1.5 };
    if (type === "fib") it.color = "#c8893a";
    if (type === "channel") it.pts = [pt];
    if (type === "text") it.text = "";
    if (type === "position") it.pts = [pt, { ...pt }, { t: pt.t, p: pt.p }];
    else if (type === "brush") it.pts = [pt];
    else if (type !== "hline" && type !== "vline" && type !== "text") it.pts = [pt, { ...pt }];
    return it;
  }

  // ------------------------------------------------------------ events

  /** Pointer down. Returns true when the drawing layer took the click. */
  down(e, x, y) {
    if (!this.map || this.hidden) return false;
    // Creating: each click places the next point.
    if (this.creating) {
      const { item, need } = this.creating;
      const pt = this.at(x, y, e.altKey);
      const k = this.creating.k;
      item.pts[k] = pt;
      if (item.type === "position") item.pts[2] = { t: item.pts[0].t, p: item.pts[0].p - (pt.p - item.pts[0].p) / 2 };
      if (k + 1 >= need) this.finish();
      else {
        this.creating.k = k + 1;
        item.pts[k + 1] = { ...pt };
      }
      this.ch.draw();
      return true;
    }
    if (this.tool !== "cursor") {
      const pt = this.at(x, y, e.altKey);
      const tool = TOOLS.find((t) => t.id === this.tool);
      const item = this.newItem(this.tool, pt);
      this.sel = null;
      this.syncStyle();
      if (this.tool === "brush") {
        this.creating = { item, need: 0, k: 0, brush: true };
        return true;
      }
      if (tool.n === 1) {
        if (item.type === "text") {
          this.items.push(item);
          this.snapshot();
          this.askText(item, x, y);
          return true;
        }
        this.snapshot();
        this.items.push(item);
        this.sel = item.id;
        this.after();
        return true;
      }
      this.creating = { item, need: tool.n, k: 1, down: { x, y }, at: Date.now() };
      return true;
    }
    // Cursor: handles first, then bodies.
    const sel = this.get(this.sel);
    if (sel && !sel.lock) {
      const g = this.geom(sel);
      const h = g.noHandleDrag ? -1 : g.handles.findIndex((q) => Math.hypot(q.x - x, q.y - y) <= 8);
      if (h >= 0) {
        this.snapshot();
        this.drag = { kind: "handle", id: sel.id, h };
        return true;
      }
    }
    const hit = this.hitTest(x, y);
    if (hit) {
      this.sel = hit.id;
      this.syncStyle();
      if (!hit.lock) {
        this.snapshot();
        this.drag = { kind: "move", id: hit.id, from: { x, y }, orig: JSON.parse(JSON.stringify(hit.pts)), moved: false };
      }
      this.ch.draw();
      return true;
    }
    if (this.sel) {
      this.sel = null;
      this.syncStyle();
      this.ch.draw();
    }
    return false;
  }

  move(e, x, y) {
    this.hover = { x, y };
    if (!this.map) return false;
    if (this.creating) {
      const { item, k } = this.creating;
      if (this.creating.brush) {
        const pt = this.at(x, y, true);
        const last = item.pts[item.pts.length - 1];
        if (Math.hypot(this.map.xOfT(pt.t) - this.map.xOfT(last.t), this.map.yOfP(pt.p) - this.map.yOfP(last.p)) > 3) item.pts.push(pt);
        return true;
      }
      item.pts[k] = this.at(x, y, e.altKey);
      if (item.type === "position") item.pts[2] = { t: item.pts[0].t, p: item.pts[0].p - (item.pts[1].p - item.pts[0].p) / 2 };
      return true;
    }
    if (this.drag) {
      const it = this.get(this.drag.id);
      if (!it) return true;
      if (this.drag.kind === "handle") {
        const pt = this.at(x, y, e.altKey);
        if (it.type === "position" && this.drag.h === 2) it.pts[2] = { t: it.pts[2].t, p: pt.p };
        else if (it.type === "position" && this.drag.h === 0) {
          const dp = pt.p - it.pts[0].p;
          it.pts[0] = pt;
          it.pts[2] = { t: pt.t, p: it.pts[2].p + dp };
        } else if (it.type === "hline") it.pts[0] = { t: it.pts[0].t, p: pt.p };
        else if (it.type === "vline") it.pts[0] = { t: pt.t, p: it.pts[0].p };
        else it.pts[this.drag.h] = pt;
      } else {
        const m = this.map;
        const dx = x - this.drag.from.x;
        const dy = y - this.drag.from.y;
        if (Math.hypot(dx, dy) > 2) this.drag.moved = true;
        const free = it.type === "hline" ? 0 : 1;
        this.drag.orig.forEach((o, i) => {
          const nx = m.xOfT(o.t) + (it.type === "hline" ? 0 : dx);
          const ny = m.yOfP(o.p) + (it.type === "vline" ? 0 : dy);
          it.pts[i] = { t: it.type === "hline" ? o.t : m.tOfX(nx), p: it.type === "vline" ? o.p : m.pOfY(ny) };
        });
        void free;
      }
      return true;
    }
    return false;
  }

  up(e, x, y) {
    if (this.creating) {
      const c = this.creating;
      if (c.brush) {
        if (c.item.pts.length > 2) {
          this.items.push(c.item);
          this.snapshot();
          this.sel = c.item.id;
        }
        this.creating = null;
        this.after();
        return true;
      }
      // A drag from the first point to a second finishes a two-point tool.
      if (c.need === 2 && c.k === 1 && c.down && Math.hypot(x - c.down.x, y - c.down.y) > 8) {
        c.item.pts[1] = this.at(x, y, e.altKey);
        if (c.item.type === "position") c.item.pts[2] = { t: c.item.pts[0].t, p: c.item.pts[0].p - (c.item.pts[1].p - c.item.pts[0].p) / 2 };
        this.finish();
      }
      c.down = null;
      return true;
    }
    if (this.drag) {
      const it = this.get(this.drag.id);
      this.drag = null;
      if (it) {
        if (it.type === "position") it.pts[2].t = it.pts[0].t;
        this.persist();
        this.syncStyle();
      }
      return true;
    }
    return false;
  }

  finish() {
    const { item } = this.creating;
    this.creating = null;
    this.snapshot();
    this.items.push(item);
    this.sel = item.id;
    if (!this.sticky) this.tool = "cursor";
    this.after();
  }

  after() {
    if (this.tool !== "cursor" && !this.sticky) this.tool = "cursor";
    this.persist();
    this.refreshBar();
    this.syncStyle();
    this.ch.draw();
  }

  askText(item, x, y) {
    const inp = document.createElement("input");
    inp.className = "ct-text";
    inp.placeholder = "Note…";
    inp.maxLength = 80;
    inp.style.transform = `translate(${Math.round(x)}px, ${Math.round(y - 12)}px)`;
    this.ch.host.appendChild(inp);
    inp.focus();
    let closed = false;
    const done = (ok) => {
      if (closed) return;
      closed = true;
      const v = inp.value.trim();
      inp.remove();
      if (ok && v) {
        item.text = v;
        this.sel = item.id;
      } else this.items = this.items.filter((d) => d !== item);
      this.after();
    };
    inp.addEventListener("keydown", (e) => {
      e.stopPropagation();
      if (e.key === "Enter") done(true);
      if (e.key === "Escape") done(false);
    });
    inp.addEventListener("blur", () => done(!!inp.value.trim()), { once: true });
  }

  key(e) {
    const tag = (e.target.tagName || "").toLowerCase();
    if (tag === "input" || tag === "textarea") return false;
    if (e.key === "Escape") {
      if (this.creating) {
        this.creating = null;
        this.ch.draw();
        return true;
      }
      if (this.tool !== "cursor") {
        this.pick("cursor");
        return true;
      }
      if (this.sel) {
        this.sel = null;
        this.syncStyle();
        this.ch.draw();
        return true;
      }
      return false;
    }
    if ((e.key === "Delete" || e.key === "Backspace") && this.sel) {
      this.remove(this.sel);
      return true;
    }
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z") {
      this.undo();
      return true;
    }
    return false;
  }

  // ---------------------------------------------------------- geometry

  /** Screen shapes for a drawing: segments to hit, areas, handles. */
  geom(it) {
    const m = this.map;
    const P = it.pts.map((q) => ({ x: m.xOfT(q.t), y: m.yOfP(q.p) }));
    const out = { P, segs: [], areas: [], handles: [], right: m.pw };
    const seg = (a, b) => out.segs.push([a.x, a.y, b.x, b.y]);
    const tp = it.type;
    if (tp === "trend" || tp === "arrow") {
      seg(P[0], P[1]);
      out.handles = [P[0], P[1]];
    } else if (tp === "ray") {
      const dx = P[1].x - P[0].x;
      const dy = P[1].y - P[0].y;
      const k = 4000 / (Math.hypot(dx, dy) || 1);
      seg(P[0], { x: P[0].x + dx * k, y: P[0].y + dy * k });
      out.handles = [P[0], P[1]];
    } else if (tp === "hline") {
      seg({ x: 0, y: P[0].y }, { x: m.pw, y: P[0].y });
      out.handles = [{ x: Math.min(m.pw - 12, Math.max(12, P[0].x)), y: P[0].y }];
    } else if (tp === "vline") {
      seg({ x: P[0].x, y: 0 }, { x: P[0].x, y: m.bottom });
      out.handles = [{ x: P[0].x, y: Math.max(20, m.top + 20) }];
    } else if (tp === "rect" || tp === "measure") {
      const [a, b] = P;
      seg({ x: a.x, y: a.y }, { x: b.x, y: a.y });
      seg({ x: b.x, y: a.y }, { x: b.x, y: b.y });
      seg({ x: b.x, y: b.y }, { x: a.x, y: b.y });
      seg({ x: a.x, y: b.y }, { x: a.x, y: a.y });
      if (tp === "rect") out.areas.push([Math.min(a.x, b.x), Math.min(a.y, b.y), Math.max(a.x, b.x), Math.max(a.y, b.y)]);
      out.handles = [a, b];
    } else if (tp === "fib") {
      const [a, b] = P;
      const x0 = Math.min(a.x, b.x);
      const x1 = Math.max(a.x, b.x, x0 + 40);
      // a is the move's start (level 1), b its end (level 0).
      out.levels = FIB.map((f) => ({ f, p: it.pts[1].p - (it.pts[1].p - it.pts[0].p) * f, y: b.y - (b.y - a.y) * f }));
      for (const l of out.levels) seg({ x: x0, y: l.y }, { x: x1, y: l.y });
      seg(a, b);
      out.x0 = x0;
      out.x1 = x1;
      out.handles = [a, b];
    } else if (tp === "channel") {
      const a = P[0];
      const b = P[1] || a;
      seg(a, b);
      if (P[2]) {
        const dy = P[2].y - (a.y + ((b.y - a.y) * (P[2].x - a.x)) / (b.x - a.x || 1));
        out.off = dy;
        seg({ x: a.x, y: a.y + dy }, { x: b.x, y: b.y + dy });
        const mid = { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 + dy / 2 };
        seg({ x: a.x, y: a.y + dy / 2 }, { x: b.x, y: b.y + dy / 2 });
        out.mid = mid;
        out.areas.push("poly");
        out.handles = [a, b, P[2]];
      } else out.handles = [a, b];
    } else if (tp === "position") {
      const [e, t, s] = P;
      const x0 = Math.min(e.x, t.x);
      const x1 = Math.max(e.x, t.x, x0 + 30);
      out.box = { x0, x1, ye: e.y, yt: t.y, ys: s.y };
      out.areas.push([x0, Math.min(e.y, t.y), x1, Math.max(e.y, t.y)], [x0, Math.min(e.y, s.y), x1, Math.max(e.y, s.y)]);
      seg({ x: x0, y: e.y }, { x: x1, y: e.y });
      out.handles = [{ x: x0, y: e.y }, { x: x1, y: t.y }, { x: (x0 + x1) / 2, y: s.y }];
    } else if (tp === "text") {
      const g = this.ch.ctx;
      g.font = '500 11px "JetBrains Mono", "Cascadia Mono", Consolas, monospace';
      const w = g.measureText(it.text || "").width + 14;
      out.areas.push([P[0].x, P[0].y - 12, P[0].x + w, P[0].y + 12]);
      out.handles = [P[0]];
    } else if (tp === "brush") {
      for (let i = 1; i < P.length; i++) seg(P[i - 1], P[i]);
      const xs = P.map((q) => q.x);
      const ys = P.map((q) => q.y);
      out.handles = [{ x: Math.min(...xs), y: Math.min(...ys) }, { x: Math.max(...xs), y: Math.max(...ys) }];
      out.noHandleDrag = true;
    }
    return out;
  }

  hitTest(x, y) {
    for (let i = this.items.length - 1; i >= 0; i--) {
      const it = this.items[i];
      const g = this.geom(it);
      for (const [x1, y1, x2, y2] of g.segs) if (distSeg(x, y, x1, y1, x2, y2) <= HIT) return it;
      for (const a of g.areas) if (Array.isArray(a) && x >= a[0] && x <= a[2] && y >= a[1] && y <= a[3]) return it;
      if (it.type === "channel" && g.P[2]) {
        const [a, b] = g.P;
        const lo = Math.min(a.x, b.x);
        const hi = Math.max(a.x, b.x);
        if (x >= lo && x <= hi) {
          const ly = a.y + ((b.y - a.y) * (x - a.x)) / (b.x - a.x || 1);
          if (y >= Math.min(ly, ly + g.off) && y <= Math.max(ly, ly + g.off)) return it;
        }
      }
    }
    return null;
  }

  // ----------------------------------------------------------- painting

  paint(g, map) {
    this.map = map;
    if (this.hidden) {
      this.styleBar.hidden = true;
      return;
    }
    const list = this.creating ? [...this.items, this.creating.item] : this.items;
    for (const it of list) this.paintOne(g, it, it.id === this.sel);
    if (this.sel) {
      this.syncStyle();
      this.placeStyle();
    }
  }

  paintOne(g, it, selected) {
    const m = this.map;
    const gm = this.geom(it);
    const col = it.color || COLORS[0];
    const w = it.w || 1.5;
    g.save();
    g.lineJoin = "round";
    g.lineCap = "round";
    g.strokeStyle = col;
    g.fillStyle = col;
    g.lineWidth = w;
    g.setLineDash(it.dash ? [6, 4] : []);
    const P = gm.P;
    const line = (a, b) => {
      g.beginPath();
      g.moveTo(a[0], a[1]);
      g.lineTo(a[2] ?? b?.x, a[3] ?? b?.y);
      g.stroke();
    };
    const label = (text, x, y, opt = {}) => {
      g.font = opt.font || '500 11px "JetBrains Mono", "Cascadia Mono", Consolas, monospace';
      const tw = g.measureText(text).width + 10;
      const tx = Math.max(2, Math.min(m.pw - tw - 2, opt.right ? x - tw : x));
      const ty = Math.max(m.top - 8, Math.min(m.bottom - 6, y));
      g.save();
      g.setLineDash([]);
      g.fillStyle = opt.bg || "#161920";
      g.strokeStyle = opt.line || alphaC(col, 0.6);
      g.lineWidth = 1;
      g.beginPath();
      g.roundRect(tx, ty - 9, tw, 18, 4);
      g.fill();
      g.stroke();
      g.fillStyle = opt.fg || col;
      g.textBaseline = "middle";
      g.fillText(text, tx + 5, ty + 0.5);
      g.restore();
    };
    switch (it.type) {
      case "trend":
        line(gm.segs[0]);
        break;
      case "ray":
        line(gm.segs[0]);
        break;
      case "arrow": {
        const [a, b] = P;
        line(gm.segs[0]);
        const ang = Math.atan2(b.y - a.y, b.x - a.x);
        const s = 9 + w * 1.5;
        g.setLineDash([]);
        g.beginPath();
        g.moveTo(b.x, b.y);
        g.lineTo(b.x - s * Math.cos(ang - 0.42), b.y - s * Math.sin(ang - 0.42));
        g.lineTo(b.x - s * Math.cos(ang + 0.42), b.y - s * Math.sin(ang + 0.42));
        g.closePath();
        g.fill();
        break;
      }
      case "hline": {
        line(gm.segs[0]);
        break;
      }
      case "vline": {
        line(gm.segs[0]);
        label(stampShort(it.pts[0].t), P[0].x - 30, m.bottom - 14);
        break;
      }
      case "rect": {
        const [x0, y0, x1, y1] = gm.areas[0];
        g.fillStyle = alphaC(col, 0.1);
        g.fillRect(x0, y0, x1 - x0, y1 - y0);
        g.strokeRect(x0, y0, x1 - x0, y1 - y0);
        break;
      }
      case "fib": {
        const lv = gm.levels;
        const { x0, x1 } = gm;
        for (let i = 1; i < lv.length; i++) {
          if (lv[i].f > 1) break;
          g.fillStyle = alphaC(FIBCOL[i % FIBCOL.length], 0.07);
          g.fillRect(x0, Math.min(lv[i - 1].y, lv[i].y), x1 - x0, Math.abs(lv[i].y - lv[i - 1].y));
        }
        g.font = '10.5px "JetBrains Mono", "Cascadia Mono", Consolas, monospace';
        g.textBaseline = "bottom";
        for (const l of lv) {
          g.strokeStyle = alphaC(l.f === 0 || l.f === 1 ? col : FIBCOL[FIB.indexOf(l.f) % FIBCOL.length], l.f > 1 ? 0.5 : 0.9);
          g.lineWidth = 1;
          g.beginPath();
          g.moveTo(x0, Math.round(l.y) + 0.5);
          g.lineTo(x1, Math.round(l.y) + 0.5);
          g.stroke();
          g.fillStyle = alphaC(col, 0.95);
          g.fillText(`${l.f} · ${fmt.price(l.p)}`, x0 + 4, l.y - 2);
        }
        g.strokeStyle = alphaC(col, 0.5);
        g.setLineDash([3, 4]);
        g.beginPath();
        g.moveTo(P[0].x, P[0].y);
        g.lineTo(P[1].x, P[1].y);
        g.stroke();
        break;
      }
      case "channel": {
        const [a, b] = P;
        if (P[2]) {
          const o = gm.off;
          g.fillStyle = alphaC(col, 0.08);
          g.beginPath();
          g.moveTo(a.x, a.y);
          g.lineTo(b.x, b.y);
          g.lineTo(b.x, b.y + o);
          g.lineTo(a.x, a.y + o);
          g.closePath();
          g.fill();
          g.beginPath();
          g.moveTo(a.x, a.y);
          g.lineTo(b.x, b.y);
          g.moveTo(a.x, a.y + o);
          g.lineTo(b.x, b.y + o);
          g.stroke();
          g.setLineDash([4, 4]);
          g.globalAlpha = 0.6;
          g.beginPath();
          g.moveTo(a.x, a.y + o / 2);
          g.lineTo(b.x, b.y + o / 2);
          g.stroke();
          g.globalAlpha = 1;
        } else {
          g.beginPath();
          g.moveTo(a.x, a.y);
          g.lineTo(b.x, b.y);
          g.stroke();
        }
        break;
      }
      case "measure": {
        const [a, b] = P;
        const up = it.pts[1].p >= it.pts[0].p;
        const mc = up ? "#3acf85" : "#ff6b6b";
        g.strokeStyle = mc;
        g.fillStyle = alphaC(mc, 0.1);
        g.setLineDash([]);
        g.fillRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
        g.strokeRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
        const dp = it.pts[1].p - it.pts[0].p;
        const pc = (dp / it.pts[0].p) * 100;
        const bars = Math.round(m.iOfX(b.x) - m.iOfX(a.x));
        const secs = it.pts[1].t - it.pts[0].t;
        const text = `${dp >= 0 ? "+" : ""}${fmt.price(dp)} (${pc >= 0 ? "+" : ""}${pc.toFixed(2)}%)  ·  ${Math.abs(bars)} bars  ·  ${span(Math.abs(secs))}`;
        label(text, (a.x + b.x) / 2 - 80, Math.min(a.y, b.y) - 16, { fg: "#0a0b0e", bg: mc, line: mc });
        break;
      }
      case "position": {
        const { x0, x1, ye, yt, ys } = gm.box;
        const long = it.pts[1].p >= it.pts[0].p;
        const gain = Math.abs(it.pts[1].p - it.pts[0].p);
        const risk = Math.abs(it.pts[2].p - it.pts[0].p);
        const rr = risk > 0 ? gain / risk : 0;
        g.setLineDash([]);
        g.fillStyle = "rgba(47, 138, 95, 0.22)";
        g.fillRect(x0, Math.min(ye, yt), x1 - x0, Math.abs(yt - ye));
        g.fillStyle = "rgba(166, 74, 74, 0.22)";
        g.fillRect(x0, Math.min(ye, ys), x1 - x0, Math.abs(ys - ye));
        g.strokeStyle = "rgba(238, 236, 231, 0.7)";
        g.lineWidth = 1;
        g.beginPath();
        g.moveTo(x0, Math.round(ye) + 0.5);
        g.lineTo(x1, Math.round(ye) + 0.5);
        g.stroke();
        g.strokeStyle = "#3acf85";
        g.beginPath();
        g.moveTo(x0, Math.round(yt) + 0.5);
        g.lineTo(x1, Math.round(yt) + 0.5);
        g.stroke();
        g.strokeStyle = "#ff6b6b";
        g.beginPath();
        g.moveTo(x0, Math.round(ys) + 0.5);
        g.lineTo(x1, Math.round(ys) + 0.5);
        g.stroke();
        const pe = it.pts[0].p;
        const tpct = ((it.pts[1].p - pe) / pe) * 100;
        const spct = ((it.pts[2].p - pe) / pe) * 100;
        label(`${long ? "Target" : "Target"} ${fmt.price(it.pts[1].p)} (${tpct >= 0 ? "+" : ""}${tpct.toFixed(2)}%)`, x0 + 6, yt + (yt < ye ? 12 : -12), { fg: "#0b0d12", bg: "#3acf85", line: "#3acf85" });
        label(`Stop ${fmt.price(it.pts[2].p)} (${spct >= 0 ? "+" : ""}${spct.toFixed(2)}%)`, x0 + 6, ys + (ys > ye ? -12 : 12), { fg: "#0b0d12", bg: "#ff6b6b", line: "#ff6b6b" });
        label(`${long ? "Long" : "Short"}  ${fmt.price(pe)}  ·  reward : risk  ${rr.toFixed(2)}`, x0 + 6, ye, { fg: "#eeece7", bg: "#161920", line: "#4d535e" });
        break;
      }
      case "text": {
        if (!it.text) break;
        label(it.text, P[0].x, P[0].y, { fg: col, bg: "rgba(15, 17, 20, 0.92)", line: col });
        g.beginPath();
        g.arc(P[0].x, P[0].y + 14, 0, 0, 0);
        break;
      }
      case "brush": {
        g.beginPath();
        P.forEach((q, i) => (i ? g.lineTo(q.x, q.y) : g.moveTo(q.x, q.y)));
        g.stroke();
        break;
      }
    }
    g.restore();
    if (selected || (this.hover && this.tool === "cursor" && !this.drag && this.hoverId === it.id)) {
      if (!selected) return;
      g.save();
      for (const h of gm.handles) {
        g.fillStyle = "#0b0d12";
        g.strokeStyle = it.lock ? "#80858f" : "#eeece7";
        g.lineWidth = 1.5;
        g.beginPath();
        g.arc(h.x, h.y, 4.5, 0, Math.PI * 2);
        g.fill();
        g.stroke();
      }
      g.restore();
    }
  }
}

const FIBCOL = ["#80858f", "#ff6b6b", "#c8893a", "#3acf85", "#8b97ff", "#5a6dff", "#a6aab2", "#c8893a"];

function alphaC(hex, a) {
  if (hex[0] !== "#") return hex;
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

function distSeg(px, py, x1, y1, x2, y2) {
  const dx = x2 - x1;
  const dy = y2 - y1;
  const l2 = dx * dx + dy * dy;
  let t = l2 ? ((px - x1) * dx + (py - y1) * dy) / l2 : 0;
  t = Math.max(0, Math.min(1, t));
  return Math.hypot(px - (x1 + t * dx), py - (y1 + t * dy));
}

function span(s) {
  const d = Math.floor(s / 86400);
  const h = Math.floor((s % 86400) / 3600);
  const mi = Math.floor((s % 3600) / 60);
  if (d >= 2) return `${d}d${h ? " " + h + "h" : ""}`;
  if (d === 1 || s >= 86400) return `1d ${h}h`;
  if (h) return `${h}h ${mi}m`;
  return `${mi}m`;
}

function stampShort(t) {
  return new Date(t * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric" });
}
