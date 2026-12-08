// Benjamin Graham's value formula, for any stock:
//
//   value per share = EPS × (8.5 + 2g) × 4.4 ÷ Y
//
//   EPS  earnings per share over the last 12 months
//   g    expected yearly growth over the next 7 to 10 years, in percent
//   8.5  the price-to-earnings ratio Graham gave a company with no growth
//   4.4  the AAA corporate bond yield when he wrote it (1962)
//   Y    today's AAA corporate bond yield, in percent
//
// Where each number comes from is shown next to it, growth and the yield
// can be typed over, and the answer is compared with the live price.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { isCrypto, needCompany, pub, quote, state } from "./store.js";

/** Graham's value, or null when earnings aren't positive. */
export function grahamValue(eps, g, y) {
  if (!(eps > 0) || !(y > 0) || !isFinite(g)) return null;
  return (eps * (8.5 + 2 * g) * 4.4) / y;
}

const clampG = (g) => Math.max(0, Math.min(15, g));

/** Compound yearly growth of fiscal-year EPS, oldest to newest. */
export function epsGrowth(years) {
  const pts = (years || []).filter((p) => p.eps != null);
  if (pts.length < 3) return null;
  const first = pts[0].eps;
  const last = pts[pts.length - 1].eps;
  if (!(first > 0) || !(last > 0)) return null;
  return (Math.pow(last / first, 1 / (pts.length - 1)) - 1) * 100;
}

function saved(symbol) {
  try {
    return JSON.parse(localStorage.getItem("sontara.graham." + symbol) || "{}");
  } catch {
    return {};
  }
}

/** Every input with where it came from, and the answer. */
export function model(symbol) {
  const F = state.fundamentals.get(symbol)?.ok;
  const fin = state.financials.get(symbol)?.ok;
  const own = saved(symbol);
  const ownY = Number(localStorage.getItem("sontara.graham.yield"));

  let eps = null;
  let epsFrom = "";
  if (F?.eps_ttm != null) {
    eps = F.eps_ttm;
    epsFrom = "last 12 months · Finnhub";
  } else if (fin?.quarters?.length >= 4) {
    const last4 = fin.quarters.slice(-4);
    if (last4.every((q) => q.eps != null)) {
      eps = last4.reduce((a, q) => a + q.eps, 0);
      epsFrom = "last 4 quarters · SEC filings";
    }
  }

  let g;
  let gFrom;
  if (own.g != null && isFinite(own.g)) {
    g = own.g;
    gFrom = "your estimate";
  } else if (F?.eps_growth_5y != null) {
    g = clampG(F.eps_growth_5y);
    gFrom = `past 5 years${F.eps_growth_5y > 15 ? ", capped at 15%" : F.eps_growth_5y < 0 ? ", floored at 0%" : ""}`;
  } else if (epsGrowth(fin?.years) != null) {
    const raw = epsGrowth(fin.years);
    g = clampG(raw);
    gFrom = `past ${fin.years.filter((p) => p.eps != null).length - 1} years${raw > 15 ? ", capped at 15%" : raw < 0 ? ", floored at 0%" : ""}`;
  } else {
    g = 5;
    gFrom = "a careful guess";
  }

  let y;
  let yFrom;
  if (ownY > 0) {
    y = ownY;
    yFrom = "your figure";
  } else if (state.bond?.percent) {
    y = state.bond.percent;
    yFrom = `AAA bonds · FRED, ${state.bond.date.length > 7 ? state.bond.date : state.bond.date.slice(0, 7)}`;
  } else {
    y = 4.4;
    yFrom = "Graham's 1962 rate (live rate unavailable)";
  }

  const value = grahamValue(eps, g, y);
  const price = quote(symbol)?.price ?? null;
  const gap = value && price ? (price / value - 1) * 100 : null;
  return { eps, epsFrom, g, gFrom, y, yFrom, value, price, gap, loading: eps == null && !fin && !F };
}

/** Asks for what the formula needs. */
export function need(symbol) {
  if (!symbol || isCrypto(symbol)) return;
  const F = state.fundamentals.get(symbol);
  // Without a Finnhub key, earnings come from the SEC filings instead.
  if (F && F.ok?.eps_ttm == null) needCompany(symbol);
  if (!state.bond) {
    state.bond = { pending: true };
    call("bond_yield")
      .then((b) => (state.bond = b))
      .catch(() => (state.bond = { err: true }))
      .finally(() => pub("stats"));
  }
}

/** One plain sentence: the price against the value. */
export function verdict(m) {
  if (m.value == null) return m.eps != null && m.eps <= 0 ? "Earnings are negative, so the formula gives no value." : "";
  if (m.gap == null) return "";
  const a = Math.abs(m.gap).toFixed(0);
  if (Math.abs(m.gap) < 5) return "The price is close to this value.";
  return m.gap > 0 ? `The price is ${a}% above this value.` : `The price is ${a}% below this value: a margin of safety.`;
}

/** The full card: the formula with its three numbers, then the answer. */
export function card(symbol) {
  const m = model(symbol);
  const n = (x, d = 2) => (x == null ? "—" : Number(x).toFixed(d));
  const tone = m.gap == null ? "" : m.gap > 0 ? "down" : "up";
  const bar = m.value && m.price ? Math.max(4, Math.min(96, 50 + (m.gap / 2))) : null;
  return `<div class="value-card">
    <div class="value-top">
      <div class="eyebrow">${icon("value")} A stock's value, by Benjamin Graham</div>
      <div class="formula">
        <span class="term"><i>1</i><b>${n(m.eps)}</b><em>Earnings</em></span><span class="op">×</span>
        <span class="paren">(</span><span class="term">8.5</span><span class="op">+</span><span class="term">2</span><span class="op">×</span><span class="term"><i>2</i><b>${n(m.g, 1)}</b><em>Growth</em></span><span class="paren">)</span>
        <span class="op">×</span><span class="term">4.4</span><span class="op">÷</span>
        <span class="term"><i>3</i><b>${n(m.y, 2)}</b><em>Bond yield</em></span>
        <span class="op">=</span><span class="term result"><b>${m.value ? fmt.price(m.value) : "—"}</b><em>Value per share</em></span>
      </div>
    </div>
    <div class="value-inputs">
      <div class="vin"><div class="vk"><i>1</i>Earnings per share</div><div class="vv">${m.eps != null ? "$" + n(m.eps) : m.loading ? "…" : "—"}</div><div class="vs">${fmt.esc(m.epsFrom || "not reported yet")}</div></div>
      <label class="vin"><div class="vk"><i>2</i>Growth a year</div><div class="vv"><input class="vinput" data-v="g" value="${n(m.g, 1)}" size="${n(m.g, 1).length}" inputmode="decimal">%</div><div class="vs">${fmt.esc(m.gFrom)}</div></label>
      <label class="vin"><div class="vk"><i>3</i>AAA bond yield</div><div class="vv"><input class="vinput" data-v="y" value="${n(m.y, 2)}" size="${n(m.y, 2).length}" inputmode="decimal">%</div><div class="vs">${fmt.esc(m.yFrom)}</div></label>
    </div>
    <div class="value-verdict">
      <div><span class="dim">Price</span> <span class="num">${m.price ? fmt.price(m.price) : "—"}</span>
        <span class="dim" style="margin-left:14px">Value</span> <span class="num">${m.value ? fmt.price(m.value) : "—"}</span>
        <span class="${tone}" style="margin-left:14px">${fmt.esc(verdict(m))}</span></div>
      ${bar != null ? `<div class="vbar"><span class="vmid"></span><span class="vdot ${tone}" style="left:${bar}%"></span></div>` : ""}
      <div class="vnote">A rough guide from a simple rule, not a price target. Growth is the number that matters most: type your own.</div>
    </div>
  </div>`;
}

/** Makes the card's growth and yield boxes editable. */
export function bind(root, symbol, redraw) {
  root.querySelectorAll(".vinput").forEach((inp) => {
    inp.addEventListener("change", () => {
      const v = Number(inp.value.replace(",", "."));
      if (inp.dataset.v === "g") {
        const own = saved(symbol);
        if (inp.value.trim() === "" || !isFinite(v)) delete own.g;
        else own.g = Math.max(-5, Math.min(30, v));
        localStorage.setItem("sontara.graham." + symbol, JSON.stringify(own));
      } else if (inp.value.trim() === "" || !(v > 0)) {
        localStorage.removeItem("sontara.graham.yield");
      } else {
        localStorage.setItem("sontara.graham.yield", String(v));
      }
      redraw();
    });
    inp.addEventListener("keydown", (e) => e.key === "Enter" && inp.blur());
  });
}
