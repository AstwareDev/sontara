// Number and time formatting, the same way everywhere.

/** A currency pair, a metal or the dollar index: EURUSD=X, GC=F, DX-Y.NYB. */
export const isFx = (s) => /^.{2,}=[XF]$/i.test(s || "") || /^DX-Y\.NYB$/i.test(s || "");
export const isMetal = (s) => /^.{2,}=F$/i.test(s || "");

const CODES = new Set("USD EUR GBP JPY CHF AUD CAD NZD CNY INR RUB TRY AMD MXN BRL KRW SGD SEK NOK ZAR AED HKD PLN CZK HUF DKK ILS THB IDR GEL UAH KZT SAR EGP ARS CLP COP PHP MYR TWD".split(" "));
const METALS = { XAU: "GC=F", XAG: "SI=F", XPT: "PL=F", XPD: "PA=F", XCU: "HG=F" };

/** What was typed as the symbol the feeds use, if it names a currency pair or a metal: eur/usd and EURUSD are EURUSD=X, xau is GC=F. */
export function fxSymbol(text) {
  const t = String(text || "").trim().toUpperCase();
  if (!t || t.length > 16) return null;
  if (isFx(t)) return /^[A-Z]{6}=X$/.test(t) || /^(GC|SI|PL|PA|HG)=F$/.test(t) || t === "DX-Y.NYB" ? t : null;
  const l = t.replace(/[\/ _]/g, "");
  if (!/^[A-Z]+$/.test(l)) return null;
  if (METALS[l]) return METALS[l];
  if (l.endsWith("USD") && METALS[l.slice(0, -3)]) return METALS[l.slice(0, -3)];
  if (l.length !== 6 || l.slice(0, 3) === l.slice(3) || !CODES.has(l.slice(0, 3)) || !CODES.has(l.slice(3))) return null;
  return l + "=X";
}

/** Decimals for a price. Currencies need four under 10 (1.0791), metals three under 100; shares keep two. */
export function digits(p, sym) {
  const a = Math.abs(p);
  if (sym && isFx(sym)) return isMetal(sym) ? (a < 100 ? 3 : 2) : a < 10 ? 4 : a < 100 ? 3 : 2;
  return a >= 1 ? 2 : a >= 0.01 ? 4 : 8;
}

export function price(p, sym) {
  if (p == null || !isFinite(p)) return "—";
  const d = digits(p, sym);
  return p.toLocaleString("en-US", { minimumFractionDigits: d, maximumFractionDigits: d });
}

export function pct(p, sign = true) {
  if (p == null || !isFinite(p)) return "—";
  return (sign && p > 0 ? "+" : "") + p.toFixed(2) + "%";
}

export function size(s) {
  if (s == null || !isFinite(s)) return "—";
  const a = Math.abs(s);
  if (a >= 1e9) return (s / 1e9).toFixed(2) + "B";
  if (a >= 1e6) return (s / 1e6).toFixed(2) + "M";
  if (a >= 1e4) return (s / 1e3).toFixed(1) + "K";
  if (a >= 100) return s.toFixed(0);
  if (a >= 1) return s.toFixed(2);
  return s.toFixed(4);
}

/** Money in short form: 3.42T, 812.5B, 41.0M. */
export function money(v, cur = "") {
  if (v == null || !isFinite(v)) return "—";
  const a = Math.abs(v);
  const pre = cur && cur !== "USD" ? cur + " " : "$";
  const sgn = v < 0 ? "−" : "";
  if (a >= 1e12) return sgn + pre + (a / 1e12).toFixed(2) + "T";
  if (a >= 1e9) return sgn + pre + (a / 1e9).toFixed(1) + "B";
  if (a >= 1e6) return sgn + pre + (a / 1e6).toFixed(1) + "M";
  if (a >= 1e3) return sgn + pre + (a / 1e3).toFixed(1) + "K";
  return sgn + pre + a.toFixed(2);
}

export function tone(v) {
  return v > 0 ? "up" : v < 0 ? "down" : "dim";
}

export function clock(ms) {
  const d = new Date(ms);
  return d.toLocaleTimeString("en-GB", { hour12: false });
}

export function ago(unixSecs) {
  const s = Date.now() / 1000 - unixSecs;
  if (s < 90) return "just now";
  if (s < 3600) return Math.round(s / 60) + " min ago";
  if (s < 86400) return Math.round(s / 3600) + " h ago";
  if (s < 7 * 86400) return Math.round(s / 86400) + " d ago";
  return new Date(unixSecs * 1000).toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}

export function date(iso) {
  if (!iso) return "—";
  const d = new Date(iso + "T00:00:00");
  return d.toLocaleDateString("en-US", { month: "short", day: "numeric", year: "numeric" });
}

/** A crypto symbol as the feeds name it: BTC-USD is BTC. */
export const feedSym = (s) => (s || "").replace(/-USD$/, "");

/** Escapes text for HTML. */
export function esc(s) {
  return String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c]);
}
