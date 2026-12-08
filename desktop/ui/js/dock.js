// The dock: a floating glass bar under the panels that switches what this
// tab shows, as F1 to F7 do in the terminal app. Each item is one view;
// the tab keeps its ticker (Crypto opens BTC when the ticker is a stock,
// Company the first watched stock when it is a coin).

import { icon } from "./icons.js";
import { isCrypto, setView, state, sub, toast } from "./store.js";

export const DOCK = [
  { key: "F1", name: "Dashboard", view: "dashboard", icon: "dashboard" },
  { key: "F2", name: "Chart", view: "chart", icon: "chart" },
  { key: "F3", name: "Company", view: "company", icon: "company", stock: true },
  { key: "F4", name: "Energy", view: "oil", icon: "oil" },
  { key: "F5", name: "Crypto", view: "book", icon: "coin", crypto: true },
  { key: "F6", name: "Supply", view: null, icon: "supply" },
  { key: "F7", name: "News", view: "news", icon: "news" },
];

/** What the dock item for this tab is (Crypto is the book on a coin). */
function current() {
  const t = state.tabs[state.active];
  if (!t) return null;
  return DOCK.find((d) => d.view === t.view && (!d.crypto || isCrypto(t.symbol)))?.key
    ?? (t.view === "book" ? "F5" : null);
}

export function go(key) {
  const d = DOCK.find((x) => x.key === key);
  if (!d) return false;
  if (!d.view) {
    toast("The supply chain map is in the terminal app for now (F6 there).", false);
    return true;
  }
  let symbol = state.symbol;
  if (d.crypto && !isCrypto(symbol)) symbol = "BTC";
  // Company pages are for stocks: from a coin, open the first stock watched.
  if (d.stock && isCrypto(symbol)) symbol = state.watchlist.find((s) => !isCrypto(s)) || "AAPL";
  setView(d.view, symbol);
  return true;
}

export function dock() {
  const bar = document.createElement("nav");
  bar.className = "dock";
  bar.setAttribute("aria-label", "Views");
  bar.innerHTML = DOCK.map(
    (d) => `<button class="dock-item${d.view ? "" : " later"}" data-key="${d.key}" title="${d.name} (${d.key})">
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
