// The dock: a floating glass bar under the panels that switches what this
// tab shows, as F1 to F6 do in the terminal app. Each item is one view;
// the tab keeps its ticker (Company opens the first watched stock when it
// is a coin). Crypto has no dock item: the palette and commands open it.

import { icon } from "./icons.js";
import { isCrypto, setView, state, sub } from "./store.js";

export const DOCK = [
  { key: "F1", name: "Dashboard", view: "dashboard", icon: "dashboard" },
  { key: "F2", name: "Chart", view: "chart", icon: "chart" },
  { key: "F3", name: "Company", view: "company", icon: "company", stock: true },
  { key: "F4", name: "Macro", view: "macro", icon: "macro" },
  { key: "F5", name: "Supply", view: "supply", icon: "supply", stock: true },
  { key: "F6", name: "News", view: "news", icon: "news" },
  { key: "F7", name: "Kimi", view: "chat", icon: "kimi" },
  { key: "F8", name: "Whales", view: "whales", icon: "whales" },
];

/** What the dock item for this tab is, if it has one. */
function current() {
  const t = state.tabs[state.active];
  if (!t) return null;
  return DOCK.find((d) => d.view === t.view || (d.view === "macro" && t.view === "oil"))?.key ?? null;
}

export function go(key) {
  const d = DOCK.find((x) => x.key === key);
  if (!d) return false;
  let symbol = state.symbol;
  // Company pages and supply chains are for stocks: from a coin, open the
  // first stock watched.
  if (d.stock && isCrypto(symbol)) symbol = state.watchlist.find((s) => !isCrypto(s)) || "AAPL";
  setView(d.view, symbol);
  return true;
}

export function dock() {
  const bar = document.createElement("nav");
  bar.className = "dock";
  bar.setAttribute("aria-label", "Views");
  bar.innerHTML = DOCK.map(
    (d) => `<button class="dock-item" data-key="${d.key}" title="${d.name} (${d.key})">
      ${icon(d.icon)}<span class="dock-name">${d.name}</span></button>`,
  ).join("");
  bar.querySelectorAll(".dock-item").forEach((b) => (b.onclick = () => go(b.dataset.key)));
  const paint = () => {
    const on = current();
    bar.querySelectorAll(".dock-item").forEach((b) => b.classList.toggle("on", b.dataset.key === on));
  };
  sub("tabs", paint);
  sub("view", paint);
  paint();
  return bar;
}
