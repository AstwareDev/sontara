// Settings: market data keys (kept in the system keyring, tested on save),
// the contact the SEC asks programs to send, and step-by-step guides for
// getting each key. Two panes: a side list and the page it picks.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { pub, state, sub, toast } from "./store.js";

// Where each key comes from. Plain steps, written for someone who has never
// opened a broker's developer page.
const PROVIDERS = [
  {
    id: "alpaca",
    name: "Alpaca",
    gives: "Live US stock prices, charts and the order book",
    cost: "Free, no money needed",
    keys: ["AlpacaId", "AlpacaSecret"],
    site: "https://alpaca.markets",
    open: "https://app.alpaca.markets/signup",
    openLabel: "Create Alpaca account",
    steps: [
      ["Create a free account", "Sign up at alpaca.markets. You do not have to fund anything or connect a bank."],
      ["Switch to Paper Trading", "Sign in at app.alpaca.markets. In the top left corner, open the account menu and choose <b>Paper Trading</b>."],
      ["Find the API Keys box", "On the paper dashboard, look at the right hand side for the <b>API Keys</b> panel."],
      ["Generate new keys", "Press <b>Generate New Keys</b>. You get a <b>Key ID</b> (starts with PK) and a <b>Secret Key</b>."],
      ["Copy the secret now", "Alpaca shows the secret <b>once</b>. Paste both into the boxes here before you close that page."],
    ],
  },
  {
    id: "finnhub",
    name: "Finnhub",
    gives: "Company news, profiles, analyst ratings and earnings",
    cost: "Free plan, 60 calls a minute",
    keys: ["Finnhub"],
    site: "https://finnhub.io",
    open: "https://finnhub.io/register",
    openLabel: "Create Finnhub account",
    steps: [
      ["Register", "Go to finnhub.io/register and sign up with an email, or with Google or GitHub."],
      ["Confirm your email", "Open the message Finnhub sends and follow its link, then sign in."],
      ["Open the dashboard", "Your <b>API key</b> is shown at the top of finnhub.io/dashboard, right after you sign in."],
      ["Copy it here", "Press the copy button next to the key and paste it into the box on this page."],
    ],
  },
];

const PAGES = [
  { id: "data", icon: "key", label: "Market data", sub: "Alpaca and Finnhub keys" },
  { id: "mcp", icon: "spark", label: "AI assistants", sub: "Connect Claude and others (MCP)" },
  { id: "sec", icon: "mail", label: "SEC filings", sub: "Your contact email" },
  { id: "about", icon: "shield", label: "Privacy and about", sub: "Where keys are kept" },
];

// What an AI assistant needs to start Sontara's MCP server. The terminal app
// (`sontara`) is the program that speaks MCP; the assistant starts it itself.
const MCP_CLAUDE_CODE = "claude mcp add sontara -- sontara mcp";
const MCP_JSON = JSON.stringify({ mcpServers: { sontara: { command: "sontara", args: ["mcp"] } } }, null, 2);
const MCP_TOOLS = [
  ["get_quote", "Live prices for up to 20 stocks, coins, currency pairs or metals"],
  ["get_chart_data", "Candles over 1 day to 5 years"],
  ["analyze_chart", "Every chart theory, Graham's value, the last 40 candles"],
  ["get_news", "Recent headlines for a ticker"],
  ["get_company", "Profile, sales, profit, cash, ratings"],
  ["get_graham_value", "Graham's value with every input shown"],
  ["get_macro", "Growth, inflation, jobs by country"],
  ["get_oil", "Fuel cover, reserves, stocks"],
  ["get_movers", "Today's biggest gainers and losers"],
  ["get_congress_trades", "Trades by members of Congress"],
  ["get_portfolio", "Your watchlist and holdings, live"],
];

export async function openSettings(firstRun = false, page = null) {
  if (document.querySelector(".overlay")) return;
  const keys = await call("keys").catch(() => []);
  const byKey = Object.fromEntries(keys.map((k) => [k.key, k]));
  const problems = [...new Set(keys.map((k) => k.error).filter(Boolean))];

  const status = (k) => {
    const info = byKey[k] || {};
    if (info.origin === "env") return `<span class="pill ok">${icon("check")} Set by environment</span>`;
    if (info.masked) return `<span class="pill ok">${icon("check")} Saved <span class="num">${fmt.esc(info.masked)}</span></span>`;
    return `<span class="pill">Not set</span>`;
  };
  const field = (id, k, ph) => {
    const info = byKey[k] || {};
    return `<div class="sx-field"><label for="${id}"><span>${fmt.esc(info.label || k)}</span>${status(k)}</label>
      <div class="sx-input"><input class="input" id="${id}" type="password" placeholder="${ph}" autocomplete="off" spellcheck="false">
        <button class="icon-btn sx-eye" data-eye="${id}" title="Show or hide" tabindex="-1">${icon("eye")}</button></div></div>`;
  };
  const inputs = { AlpacaId: ["k-aid", "PK…"], AlpacaSecret: ["k-asec", "Leave empty to keep the saved one"], Finnhub: ["k-fh", "Leave empty to keep the saved one"] };
  const done = (p) => p.keys.every((k) => byKey[k]?.masked || byKey[k]?.origin === "env");

  const card = (p, i) => `<section class="sx-card" data-prov="${p.id}">
    <header class="sx-card-h">
      <span class="sx-badge">${i + 1}</span>
      <div class="sx-title"><b>${p.name}</b><span class="dim">${fmt.esc(p.gives)}</span></div>
      <span class="chip off sx-cost">${fmt.esc(p.cost)}</span>
    </header>
    <div class="sx-body">
      <button class="sx-guide-toggle" aria-expanded="${done(p) ? "false" : "true"}">${icon("help")} How to get ${p.id === "alpaca" ? "these keys" : "this key"}
        <span class="sx-chev">${icon("chev")}</span></button>
      <div class="sx-guide" ${done(p) ? "hidden" : ""}>
        <img class="sx-gif" src="assets/guides/${p.id}.gif" alt="Screen recording of the real ${p.name} sign-up pages" width="720" height="405" loading="lazy">
        <ol class="sx-steps">${p.steps.map(([t, d], n) => `<li style="--n:${n}"><span class="sx-n">${n + 1}</span><div><b>${t}</b><p>${d}</p></div></li>`).join("")}</ol>
        <button class="btn sx-open" data-url="${p.open}">${icon("open")} ${p.openLabel}</button>
      </div>
      <div class="sx-fields">${p.keys.map((k) => field(...inputs[k].slice(0, 1), k, inputs[k][1])).join("")}</div>
    </div></section>`;

  const pages = {
    data: `<h3>Market data</h3>
      <p class="sx-lead">Crypto prices work right away. Add these two free accounts for live US stocks, news and company numbers. It takes about five minutes.</p>
      ${PROVIDERS.map(card).join("")}`,
    mcp: mcpPage(),
    sec: `<h3>SEC filings</h3>
      <p class="sx-lead">Company filings come straight from the SEC, which asks every program that reads them to say who is asking. There is no account and no key.</p>
      <section class="sx-card"><div class="sx-body">
        <div class="sx-field"><label for="k-sec"><span>Your email</span><span class="pill">Optional</span></label>
          <input class="input" id="k-sec" type="email" value="${fmt.esc(state.secContact)}" placeholder="you@example.com" spellcheck="false"></div>
        <p class="sx-note">It is sent only to sec.gov, inside the request header, so they can write to you if the app misbehaves. Leave it empty and Sontara uses a generic contact.</p>
      </div></section>`,
    about: `<h3>Privacy and about</h3>
      <p class="sx-lead">Your keys never sit in a file, and Sontara never sends them anywhere except to the company that issued them.</p>
      <section class="sx-card"><div class="sx-body sx-facts">
        <div>${icon("shield")}<span><b>System keyring.</b> Keys are saved in Windows Credential Manager, macOS Keychain or the Linux Secret Service, the same place your browser keeps passwords.</span></div>
        <div>${icon("check")}<span><b>Tested on save.</b> Each key is tried against its service so you find out about a typo now, not later.</span></div>
        <div>${icon("key")}<span><b>Environment variables win.</b> If ALPACA_KEY_ID, ALPACA_SECRET_KEY or FINNHUB_API_KEY is set, that is used instead of the saved one.</span></div>
        <div class="sx-ver"><span class="dim">Sontara</span> <span class="num">${fmt.esc(state.version)}</span></div>
      </div></section>`,
  };

  const ov = document.createElement("div");
  ov.className = "overlay settings-ov";
  ov.innerHTML = `<div class="dialog sx" role="dialog" aria-label="Settings">
    <aside class="sx-side">
      <div class="sx-side-h"><h2>${firstRun ? "Welcome" : "Settings"}</h2>${firstRun ? `<p>Two free accounts unlock live stocks.</p>` : ""}</div>
      <nav>${PAGES.map((pg, i) => `<button class="sx-nav${i ? "" : " active"}" data-page="${pg.id}">${icon(pg.icon)}<span><b>${pg.label}</b><i>${pg.sub}</i></span></button>`).join("")}</nav>
    </aside>
    <div class="sx-main">
      <div class="sx-scroll">${PAGES.map((pg, i) => `<div class="sx-page" data-page="${pg.id}" ${i ? "hidden" : ""}>${pages[pg.id]}</div>`).join("")}</div>
      ${problems.map((p) => `<p class="error-text" style="font-size:12px;margin:0 22px 6px">${fmt.esc(p)}</p>`).join("")}
      <footer class="sx-foot">
        <div id="k-result" class="sx-result" aria-live="polite"></div>
        <button class="btn" id="k-close">${firstRun ? "Later" : "Close"}</button>
        <button class="btn primary" id="k-save">Save and test</button>
      </footer>
    </div></div>`;
  document.body.appendChild(ov);

  const close = () => {
    ov.remove();
    unsub();
  };
  ov.addEventListener("mousedown", (e) => e.target === ov && close());
  ov.addEventListener("keydown", (e) => e.key === "Escape" && close());
  ov.querySelector("#k-close").onclick = close;

  ov.querySelectorAll(".sx-nav").forEach((b) => {
    b.onclick = () => {
      ov.querySelectorAll(".sx-nav").forEach((x) => x.classList.toggle("active", x === b));
      ov.querySelectorAll(".sx-page").forEach((pg) => (pg.hidden = pg.dataset.page !== b.dataset.page));
      ov.querySelector(".sx-scroll").scrollTop = 0;
    };
  });
  ov.querySelectorAll(".sx-guide-toggle").forEach((b) => {
    b.onclick = () => {
      const open = b.getAttribute("aria-expanded") !== "true";
      b.setAttribute("aria-expanded", String(open));
      b.nextElementSibling.hidden = !open;
    };
  });
  ov.querySelectorAll(".sx-open").forEach((b) => (b.onclick = () => call("open_link", { url: b.dataset.url }).catch(toast)));
  ov.querySelectorAll("[data-copy]").forEach((b) => {
    b.onclick = () => {
      const text = ov.querySelector("#" + b.dataset.copy)?.textContent ?? "";
      navigator.clipboard?.writeText(text).then(() => toast("Copied.", false), () => toast("Couldn't copy."));
    };
  });
  ov.querySelectorAll("[data-eye]").forEach((b) => {
    b.onclick = () => {
      const i = ov.querySelector("#" + b.dataset.eye);
      i.type = i.type === "password" ? "text" : "password";
    };
  });

  const result = ov.querySelector("#k-result");
  const checks = {};
  const unsub = sub("keycheck", ({ key, result: r }) => {
    checks[key] = r;
    result.innerHTML = Object.entries(checks)
      .map(([k, v]) => {
        const name = k === "Finnhub" ? "Finnhub" : "Alpaca";
        return v.Ok !== undefined ? `<span class="check-ok">${icon("check")} ${name} works</span>` : `<span class="check-bad">${name}: ${fmt.esc(v.Err)}</span>`;
      })
      .join("");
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
      ov.querySelectorAll(".sx-input input").forEach((i) => ((i.value = ""), (i.type = "password")));
    } catch (e) {
      result.innerHTML = `<span class="check-bad">${fmt.esc(e)}</span>`;
      toast(e);
    }
  };
  if (page) ov.querySelector(`.sx-nav[data-page="${page}"]`)?.click();
  ov.querySelector("#k-aid")?.focus();
}


function mcpPage() {
  const block = (id, text) => `<div class="sx-code"><pre id="${id}">${fmt.esc(text)}</pre>
    <button class="btn" type="button" data-copy="${id}">Copy</button></div>`;
  return `<h3>AI assistants</h3>
    <p class="sx-lead">Sontara is an MCP server. Claude, Cursor and other assistants can read its data (prices, charts, news, company numbers, macro and oil figures, Congress trades, your watchlist) and answer with it. Every tool only reads; nothing can trade or change a setting.</p>
    <section class="sx-card"><div class="sx-body">
      <div class="sx-field"><label><span>Claude Code</span><span class="dim">one command, in a terminal</span></label>${block("mcp-cc", MCP_CLAUDE_CODE)}</div>
      <div class="sx-field"><label><span>Claude Desktop, Cursor and others</span><span class="dim">add to the assistant's MCP settings</span></label>${block("mcp-json", MCP_JSON)}</div>
      <p class="sx-note">The assistant starts <b>sontara mcp</b> itself, so there is nothing to keep running. It comes with the terminal app (<b>sontara</b>); give the full path as the command if it is not on your PATH. Keys saved on the Market data page are used too, and everything also works without them.</p>
    </div></section>
    <section class="sx-card"><div class="sx-body">
      <div class="sx-field"><label><span>What it can do</span></label></div>
      <ul class="sx-tools">${MCP_TOOLS.map(([n, d]) => `<li><code>${n}</code><span class="dim">${fmt.esc(d)}</span></li>`).join("")}</ul>
    </div></section>`;
}
