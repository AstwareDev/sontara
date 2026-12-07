// Small pieces every panel shares: the panel frame, HTML from a string,
// and a redraw that runs at most once a frame.

import { call } from "./api.js";
import { icon } from "./icons.js";
import { state, toast } from "./store.js";

/** Redraws at most once a frame, however many updates arrive. */
export function painter(fn) {
  let queued = false;
  return () => {
    if (queued) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      fn();
    });
  };
}

export function el(html) {
  const t = document.createElement("template");
  t.innerHTML = html.trim();
  return t.content.firstElementChild;
}

/** The frame every panel shares: a header with a title and controls. */
export function frame(id, title, { pop = true, solo = false } = {}) {
  const p = el(`<section class="panel" data-panel="${id}">
    <header class="panel-head">${title ? icon(id, "ic head-ic") : ""}<span class="panel-title">${title}</span><span class="panel-sub"></span>
      <span class="spacer"></span><span class="controls" style="display:flex;gap:6px;align-items:center"></span></header>
    <div class="panel-body"></div></section>`);
  if (pop && !solo) {
    const b = el(`<button class="icon-btn" title="Open in its own window">${icon("popout")}</button>`);
    b.onclick = () => call("open_window", { panel: id, symbol: state.symbol }).catch(toast);
    p.querySelector(".panel-head").appendChild(b);
  }
  return {
    root: p,
    head: p.querySelector(".panel-head"),
    sub: p.querySelector(".panel-sub"),
    controls: p.querySelector(".controls"),
    body: p.querySelector(".panel-body"),
  };
}

export const empty = (html) => `<div class="empty"><div>${html}</div></div>`;

