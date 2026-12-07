// The keyboard cursor in lists (watchlist, portfolio, news, company,
// movers), as in the terminal app: ↑ ↓ move it, Enter opens the row.
// Rows mark themselves with data-nav; panels call markCursor after drawing.

import { pub, state } from "./store.js";

/** The panel of that kind on screen now (each view keeps its own). */
export function visiblePanel(id) {
  return [...document.querySelectorAll(`.panel[data-panel="${id}"]`)].find((p) => p.offsetParent !== null) || null;
}

const rows = (root) => [...root.querySelectorAll("[data-nav]")].filter((r) => r.offsetParent !== null);

export function markCursor(root, id) {
  const list = rows(root);
  const at = Math.min(state.cursor[id] ?? 0, Math.max(0, list.length - 1));
  list.forEach((r, i) => r.classList.toggle("cursor", state.focus === id && i === at));
}

/** Moves the cursor; small steps wrap round, page steps stop at the ends. */
export function moveCursor(id, step) {
  const root = visiblePanel(id);
  if (!root) return false;
  const list = rows(root);
  if (!list.length) return false;
  const n = list.length;
  const cur = Math.min(state.cursor[id] ?? 0, n - 1);
  state.cursor[id] = Math.abs(step) === 1 ? (((cur + step) % n) + n) % n : Math.max(0, Math.min(n - 1, cur + step));
  if (state.focus !== id) {
    state.focus = id;
    pub("focus");
  }
  markCursor(root, id);
  list[state.cursor[id]].scrollIntoView({ block: "nearest" });
  pub("cursor", id);
  return true;
}

/** Enter: does what a click on the row does. */
export function activate(id, e) {
  const root = visiblePanel(id);
  const r = root && rows(root)[state.cursor[id] ?? 0];
  if (!r) return false;
  r.dispatchEvent(new MouseEvent("click", { bubbles: true, ctrlKey: !!e?.ctrlKey }));
  return true;
}

/** Shows which panel has the keys. */
export function paintFocus() {
  document.querySelectorAll(".panel[data-panel]").forEach((p) => {
    p.classList.toggle("focused", p.dataset.panel === state.focus);
    markCursor(p, p.dataset.panel);
  });
}
