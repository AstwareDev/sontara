// Ticker logos. Rust finds and caches them; until one arrives (or when
// none exists) a quiet letter badge stands in, so rows never jump.

import { call } from "./api.js";
import { esc, feedSym } from "./format.js";

const cache = new Map(); // symbol -> Promise<string | null>
const ready = new Map(); // symbol -> string | null, once known

function fetchLogo(symbol) {
  const s = feedSym(symbol).toUpperCase();
  if (!cache.has(s)) {
    cache.set(s, call("logo", { symbol: s }).catch(() => null).then((url) => (ready.set(s, url || null), url)));
  }
  return cache.get(s);
}

/** A round badge with the ticker's logo, `size` pixels across. */
export function logo(symbol, size = 22) {
  const s = feedSym(symbol || "").toUpperCase();
  const span = document.createElement("span");
  span.className = "logo";
  span.style.width = span.style.height = size + "px";
  span.style.fontSize = Math.max(8, Math.round(size * 0.38)) + "px";
  span.textContent = s.slice(0, s.length > 3 ? 2 : 3).replace(/[^A-Z0-9]/g, "") || "·";
  span.style.setProperty("--hue", String(hue(s)));
  span.title = s;
  const known = ready.get(s);
  if (known) {
    // Already loaded once: show it straight away.
    span.textContent = "";
    span.classList.add("has-img");
    const img = new Image();
    img.alt = "";
    img.src = known;
    span.appendChild(img);
    return span;
  }
  fetchLogo(s).then((url) => {
    if (!url) return;
    const img = new Image();
    img.alt = "";
    img.onload = () => {
      span.textContent = "";
      span.classList.add("has-img");
      span.appendChild(img);
    };
    img.src = url;
  });
  return span;
}

/** The same badge as HTML, filled in once it is in the page. */
export function logoHtml(symbol, size = 22) {
  return `<span class="logo-slot" data-logo="${esc(symbol)}" data-size="${size}"></span>`;
}

/** Fills every logo slot inside `root`. */
export function fillLogos(root) {
  root.querySelectorAll(".logo-slot[data-logo]").forEach((slot) => {
    slot.replaceWith(logo(slot.dataset.logo, Number(slot.dataset.size) || 22));
  });
}

// A steady tint per ticker for the letter badge, kept in the signal blue
// to violet family (never cyan): hues 225 to 285.
function hue(s) {
  let h = 0;
  for (const c of s) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return 225 + (h % 60);
}
