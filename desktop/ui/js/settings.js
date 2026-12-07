// Settings: market data keys (kept in the system keyring, tested on save)
// and the contact the SEC asks programs to send.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { state, sub, toast } from "./store.js";

export async function openSettings(firstRun = false) {
  if (document.querySelector(".overlay")) return;
  const keys = await call("keys").catch(() => []);
  const byKey = Object.fromEntries(keys.map((k) => [k.key, k]));
  const field = (id, k, ph) => {
    const info = byKey[k] || {};
    const now = info.origin === "env" ? `set by an environment variable` : info.masked ? `saved: <span class="num">${fmt.esc(info.masked)}</span>` : "not set";
    return `<div class="field"><label><span>${fmt.esc(info.label || k)}</span><span class="dim">${now}</span></label>
      <input class="input" id="${id}" type="password" placeholder="${ph}" autocomplete="off" spellcheck="false">
      <div class="hint">${fmt.esc(info.hint || "")}</div></div>`;
  };
  // A keyring problem is the same for every key: say it once.
  const problems = [...new Set(keys.map((k) => k.error).filter(Boolean))];
  const ov = document.createElement("div");
  ov.className = "overlay";
  ov.innerHTML = `<div class="dialog">
    <h2>${firstRun ? "Welcome to Sontara" : "Settings"}</h2>
    <p>Crypto prices work right away. For live US stock prices, news and company numbers, add your free
      <b>Alpaca</b> and <b>Finnhub</b> keys. They are kept in your system's keyring, never in a file.</p>
    ${field("k-aid", "AlpacaId", "PK…")}
    ${field("k-asec", "AlpacaSecret", "Leave empty to keep the saved one")}
    ${field("k-fh", "Finnhub", "Leave empty to keep the saved one")}
    <div class="field"><label><span>Your email for SEC filings</span><span class="dim">optional</span></label>
      <input class="input" id="k-sec" type="email" value="${fmt.esc(state.secContact)}" placeholder="you@example.com" spellcheck="false">
      <div class="hint">The SEC asks every program that reads company filings to say who is asking.</div></div>
    ${problems.map((p) => `<p class="error-text" style="font-size:12px">${fmt.esc(p)}</p>`).join("")}
    <div id="k-result" class="dim" style="min-height:18px"></div>
    <div class="actions"><span class="dim" style="margin-right:auto;align-self:center;font-size:11px">Sontara ${fmt.esc(state.version)}</span>
      <button class="btn" id="k-close">${firstRun ? "Later" : "Close"}</button><button class="btn primary" id="k-save">Save and test</button></div></div>`;
  document.body.appendChild(ov);
  const close = () => {
    ov.remove();
    unsub();
  };
  ov.addEventListener("mousedown", (e) => e.target === ov && close());
  ov.addEventListener("keydown", (e) => e.key === "Escape" && close());
  ov.querySelector("#k-close").onclick = close;
  const result = ov.querySelector("#k-result");
  const checks = {};
  const unsub = sub("keycheck", ({ key, result: r }) => {
    checks[key] = r;
    result.innerHTML = Object.entries(checks)
      .map(([k, v]) => {
        const name = k === "Finnhub" ? "Finnhub" : "Alpaca";
        return v.Ok !== undefined ? `<span class="check-ok">${name} works.</span>` : `<span class="check-bad">${name}: ${fmt.esc(v.Err)}</span>`;
      })
      .join(" ");
  });
  ov.querySelector("#k-save").onclick = async () => {
    const v = (id) => ov.querySelector(id).value.trim();
    try {
      const contact = v("#k-sec");
      if (contact !== state.secContact) {
        await call("set_sec_contact", { contact });
        state.secContact = contact;
      }
      result.textContent = "Saving and testing…";
      await call("save_keys", { alpacaId: v("#k-aid"), alpacaSecret: v("#k-asec"), finnhub: v("#k-fh") });
      ov.querySelectorAll("input[type=password]").forEach((i) => (i.value = ""));
    } catch (e) {
      result.innerHTML = `<span class="check-bad">${fmt.esc(e)}</span>`;
      toast(e);
    }
  };
  ov.querySelector("#k-aid").focus();
}
