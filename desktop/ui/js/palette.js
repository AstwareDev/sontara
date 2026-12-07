// Ctrl+K: search tickers and run commands from one box.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { openSettings } from "./settings.js";
import { closeTab, isCrypto, newTab, open, openView, pub, pushWants, setRange, state, toast } from "./store.js";

function commands() {
  const s = state.symbol;
  const list = [
    ...["1d", "5d", "1m", "6m", "1y", "5y"].map((r) => ({ label: `Chart range ${r}`, kind: "chart", run: () => setRange(r) })),
    { label: "Darvas boxes on or off", kind: "study", run: () => toggleStudy("box") },
    { label: "50/200 moving averages on or off", kind: "study", run: () => toggleStudy("ma") },
    { label: "Bollinger bands on or off", kind: "study", run: () => toggleStudy("bb") },
    { label: "Candles or line chart", kind: "chart", run: () => { state.chartStyle = state.chartStyle === "candles" ? "line" : "candles"; call("set_chart_style", { style: state.chartStyle }); pub("chart"); } },
    { label: "New tab", kind: "tab", run: () => newTab("dashboard") },
    { label: "Close this tab", kind: "tab", run: () => closeTab(state.active) },
    ...[["dashboard", "Dashboard"], ["chart", "Chart"], ["book", "Order book"], ["trades", "Trades"], ["news", "News"], ["stats", "Key stats"], ["company", "Company and Graham value"], ["watchlist", "Watchlist"], ["movers", "Movers"], ["portfolio", "Portfolio"]].flatMap(([p, name]) => [
      { label: `${name} tab`, kind: "tab", run: () => openView(p) },
      { label: `${name} in a new window`, kind: "window", run: () => call("open_window", { panel: p, symbol: s }).catch(toast) },
    ]),
    { label: "Settings and API keys", kind: "app", run: () => openSettings() },
  ];
  if (s && !state.watchlist.includes(s)) {
    list.unshift({ label: `Add ${s} to the watchlist`, kind: "watchlist", run: async () => { state.watchlist = await call("watch_add", { symbol: s }); pub("watchlist"); } });
  }
  if (isCrypto(s)) {
    list.push({ label: "Order book from all ten exchanges", kind: "book", run: () => setBook("all") });
    list.push({ label: "Order book from Binance, then Coinbase", kind: "book", run: () => setBook("auto") });
    list.push({ label: "Compare prices across exchanges", kind: "book", run: () => { state.bookMode = "compare"; pushWants(); pub("book"); } });
    for (const v of state.venues) list.push({ label: `Order book from ${v.name}`, kind: "book", run: () => setBook(v.name.toLowerCase()) });
  }
  return list;
}

function setBook(from) {
  state.bookMode = "book";
  state.bookFrom = from;
  state.book = null;
  state.prints = [];
  pushWants();
  pub("book");
  pub("prints", 0);
}

function toggleStudy(k) {
  state.studies.has(k) ? state.studies.delete(k) : state.studies.add(k);
  call("set_studies", { studies: [...state.studies] });
  pub("chart");
}

export function openPalette(initial = "") {
  if (document.querySelector(".overlay")) return;
  const ov = document.createElement("div");
  ov.className = "overlay";
  ov.innerHTML = `<div class="palette"><input placeholder="Ticker, coin or command" spellcheck="false"><div class="list"></div>
    <div class="foot"><span><span class="kbd">↑↓</span> choose</span><span><span class="kbd">Enter</span> open</span><span><span class="kbd">Esc</span> close</span></div></div>`;
  document.body.appendChild(ov);
  const input = ov.querySelector("input");
  const listEl = ov.querySelector(".list");
  let items = [];
  let sel = 0;
  let seq = 0;
  const close = () => ov.remove();
  ov.addEventListener("mousedown", (e) => e.target === ov && close());

  const render = () => {
    listEl.innerHTML = items
      .map((it, i) => `<div class="item${i === sel ? " sel" : ""}" data-i="${i}"><span class="s">${fmt.esc(it.s || "")}</span><span class="n">${fmt.esc(it.label)}</span><span class="kind">${it.kind}</span></div>`)
      .join("") || `<div class="empty" style="min-height:60px">Nothing matches.</div>`;
    listEl.querySelectorAll(".item").forEach((d) => {
      d.onmousemove = () => { if (sel !== +d.dataset.i) { sel = +d.dataset.i; render(); } };
      d.onclick = () => run(items[+d.dataset.i]);
    });
    listEl.querySelector(".sel")?.scrollIntoView({ block: "nearest" });
  };
  const run = (it) => {
    if (!it) return;
    close();
    it.run();
  };
  const update = async () => {
    const q = input.value.trim();
    const my = ++seq;
    const hits = await call("search", { query: q }).catch(() => []);
    if (my !== seq) return;
    const words = q.toLowerCase().split(/\s+/).filter(Boolean);
    const cmds = commands().filter((c) => words.every((w) => c.label.toLowerCase().includes(w)));
    items = [
      ...hits.map((h) => ({ s: h.symbol, label: h.name || (h.kind === "ticker" ? "Open this ticker" : ""), kind: h.kind, run: () => open(h.symbol) })),
      ...(q ? cmds : cmds.slice(0, 8)),
    ];
    sel = 0;
    render();
  };
  input.addEventListener("input", update);
  input.addEventListener("keydown", (e) => {
    if (e.key === "Escape") close();
    else if (e.key === "ArrowDown") { sel = Math.min(items.length - 1, sel + 1); render(); e.preventDefault(); }
    else if (e.key === "ArrowUp") { sel = Math.max(0, sel - 1); render(); e.preventDefault(); }
    else if (e.key === "Enter") run(items[sel]);
  });
  input.value = initial;
  input.focus();
  update();
}
