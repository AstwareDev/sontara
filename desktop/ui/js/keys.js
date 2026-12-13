// Keyboard: the same keys as the terminal app.
//
//   Ctrl+K  Ctrl+P  /  :   search tickers, tabs and commands (or just type; + > @ too)
//   ?                      help          q (twice)   quit
//   Tab  Shift+Tab         next or previous panel
//   ↑ ↓  PgUp PgDn  Enter  move in a list and open the row
//   ← →                    chart range (chart), page (company), oil map (Europe, reserves, stocks, in the ground),
//                          suppliers or customers (supply)
//   Enter  Backspace  Space  supply map: map the picked company, go back, map or tree
//   [  ]                   order book source (book, crypto)
//   Ctrl+O                 SEC filings (company)
//   Ctrl+T  Ctrl+W  Ctrl+Shift+T          new, close, reopen a tab
//   Ctrl+Tab  Ctrl+PgUp/PgDn  Alt+← →     next or previous tab
//   Ctrl+Shift+PgUp/PgDn  Alt+Shift+← →   move the tab
//   1-8  9 (also Alt or Ctrl)             go to a tab, 9 is the last
//   F1-F8                  the dock: Dashboard, Chart, Company, Energy, Supply, News, Kimi, Whales

import { call, inApp } from "./api.js";
import { go } from "./dock.js";
import { activate, moveCursor, paintFocus } from "./nav.js";
import { openPalette } from "./palette.js";
import { openSettings } from "./settings.js";
import {
  closeTab, cycleTab, DASH_ORDER, isCrypto, newTab, pub, pushWants, RANGES, reopenTab, setFocus, setRange, shiftTab,
  state, switchTab, toast, view,
} from "./store.js";

const appWindow = inApp ? window.__TAURI__.window.getCurrentWindow() : null;
let quitAsked = 0;

export function installKeys({ solo }) {
  window.addEventListener("keydown", (e) => onKey(e, solo));
  // Clicking a panel gives it the keys.
  window.addEventListener("mousedown", (e) => {
    const p = e.target.closest?.(".panel[data-panel]");
    if (p) setFocus(p.dataset.panel);
  }, true);
}

const typingIn = (e) => ["INPUT", "TEXTAREA", "SELECT"].includes(e.target.tagName) || e.target.isContentEditable;

function onKey(e, solo) {
  if (document.querySelector(".overlay")) return; // the palette and dialogs handle their own keys
  const help = document.querySelector(".help");
  if (help) {
    // Any key closes help, so nobody gets stuck in it.
    help.remove();
    e.preventDefault();
    return;
  }
  const ctrl = e.ctrlKey || e.metaKey;
  const { altKey: alt, shiftKey: shift } = e;
  const k = e.key;
  const lower = k.length === 1 ? k.toLowerCase() : k;
  const done = () => e.preventDefault();

  // Keys for tabs work from anywhere, even a text box.
  if (!solo) {
    if (/^F[1-8]$/.test(k) && !ctrl && !alt && !shift) return done(), go(k);
    if (ctrl && shift && lower === "t") return done(), reopenTab();
    if (ctrl && lower === "t") return done(), ctrlT();
    if (ctrl && shift && k === "PageDown") return done(), shiftTab(1);
    if (ctrl && shift && k === "PageUp") return done(), shiftTab(-1);
    if (ctrl && k === "Tab") return done(), cycleTab(shift ? -1 : 1);
    if (ctrl && k === "PageDown") return done(), cycleTab(1);
    if (ctrl && k === "PageUp") return done(), cycleTab(-1);
    if (alt && shift && k === "ArrowRight") return done(), shiftTab(1);
    if (alt && shift && k === "ArrowLeft") return done(), shiftTab(-1);
    if (alt && k === "ArrowRight") return done(), cycleTab(1);
    if (alt && k === "ArrowLeft") return done(), cycleTab(-1);
    if ((ctrl || alt) && /^Digit[1-9]$/.test(e.code)) return done(), goTab(e.code.slice(5));
  }
  if (ctrl && lower === "w") {
    done();
    if (!solo && state.tabs.length > 1) closeTab(state.active);
    else if (solo && appWindow) appWindow.close();
    return;
  }
  if (ctrl && (lower === "k" || lower === "p")) return done(), openPalette();
  if (ctrl && k === ",") return done(), openSettings();
  if (typingIn(e)) return;

  if (ctrl && lower === "c" && !String(getSelection())) return done(), askQuit();
  if (ctrl && lower === "o" && view() === "company") return done(), openFilings();
  if (ctrl || alt) return;

  const f = focusOn();
  if (f === "supply" && ["ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "PageUp", "PageDown", "Enter", "Backspace", "Escape", " "].includes(k)) {
    return done(), pub("supply-key", k);
  }
  switch (k) {
    case "/":
    case ":":
      return done(), openPalette();
    case "?":
      return done(), showHelp();
    case "q":
      return done(), askQuit();
    case "Tab":
      return done(), cycleFocus(shift ? -1 : 1);
    case "Escape":
      quitAsked = 0;
      if (f === "congress") pub("congress-back");
      return pub("toast", { msg: "", err: false, clear: true });
    case "ArrowUp":
    case "ArrowDown": {
      done();
      const step = k === "ArrowUp" ? -1 : 1;
      if (f === "oil") return pub("oil-move", step);
      if (f === "macro") return pub("macro-move", step);
      if (f === "congress") return pub("congress-move", step);
      if (f === "whales") return pub("whales-move", step);
      const list = ["news", "portfolio", "company", "movers"].includes(f) ? f : "watchlist";
      return moveCursor(list, step);
    }
    case "PageUp":
    case "PageDown": {
      if (f === "oil") return done(), pub("oil-move", k === "PageUp" ? -8 : 8);
      if (f === "macro") return done(), pub("macro-move", k === "PageUp" ? -8 : 8);
      if (f === "congress") return done(), pub("congress-move", k === "PageUp" ? -8 : 8);
      if (f === "whales") return done(), pub("whales-move", k === "PageUp" ? -8 : 8);
      const list = ["news", "portfolio", "company", "movers", "watchlist"].includes(f) ? f : null;
      if (list) done(), moveCursor(list, k === "PageUp" ? -8 : 8);
      return;
    }
    case "Enter": {
      if (f === "congress") return done(), pub("congress-enter");
      if (f === "whales") return done(), pub("whales-enter");
      const list = ["news", "portfolio", "company", "movers", "watchlist"].includes(f) ? f : "watchlist";
      return done(), activate(list, e);
    }
    case "ArrowLeft":
    case "ArrowRight": {
      const step = k === "ArrowLeft" ? -1 : 1;
      if (f === "chart") {
        done();
        const i = RANGES.indexOf(state.range);
        return setRange(RANGES[Math.max(0, Math.min(RANGES.length - 1, i + step))]);
      }
      if (f === "company") return done(), pub("company-page", step);
      if (f === "oil") return done(), pub("oil-scope", step);
      if (f === "macro") return done(), pub("macro-page", step);
      if (f === "congress") return done(), pub("congress-page", step);
      if (f === "whales") return done(), pub("whales-page", step);
      if (f === "news") return done(), pub("news-scope");
      return;
    }
    case "[":
    case "]":
      if (f === "book" || f === "trades") done(), stepBook(k === "[" ? -1 : 1);
      return;
    default:
      break;
  }
  // 1 to 8 pick a tab, 9 the last one, as in a web browser.
  if (!solo && /^[1-9]$/.test(k)) return done(), goTab(k);
  // Just start typing: letters go straight to search.
  // `+` starts adding to the watchlist, `>` commands, `@` tabs.
  if (k.length === 1 && /[a-z0-9.\-^=+>@]/i.test(k)) {
    done();
    openPalette(/[+>@]/.test(k) ? k + " " : k.toUpperCase());
  }
}

/** The panel with the keys, among those on screen. */
function focusOn() {
  const v = view();
  return v === "dashboard" ? state.focus : v;
}

function goTab(d) {
  const n = Number(d);
  switchTab(n === 9 ? state.tabs.length - 1 : Math.min(n, state.tabs.length) - 1);
}

/** Ctrl+T: a new tab on the same ticker, with search open to pick what
 * goes in it. Esc keeps the tab as it is. */
function ctrlT() {
  const before = state.tabs.length;
  newTab("dashboard");
  if (state.tabs.length > before) openPalette("", { hint: "New tab: type a ticker or pick a panel, or press Esc to keep this one." });
}

function cycleFocus(step) {
  if (view() !== "dashboard") return;
  const i = Math.max(0, DASH_ORDER.indexOf(state.focus));
  setFocus(DASH_ORDER[(i + step + DASH_ORDER.length) % DASH_ORDER.length]);
  paintFocus();
}

/** [ and ]: the order book's source, as in the terminal app. */
function stepBook(step) {
  if (!isCrypto(state.symbol)) return toast("Stock books come from one feed; [ and ] switch crypto exchanges.", false);
  const all = ["auto", "all", "compare", ...state.venues.map((v) => v.name.toLowerCase())];
  const cur = state.bookMode === "compare" ? "compare" : state.bookFrom;
  const next = all[(all.indexOf(cur) + step + all.length) % all.length];
  if (next === "compare") state.bookMode = "compare";
  else {
    state.bookMode = "book";
    state.bookFrom = next;
    state.book = null;
    state.prints = [];
  }
  const names = { auto: "auto (Binance, then Coinbase)", all: "all exchanges combined", compare: "prices on every exchange" };
  toast("Order book: " + (names[next] || state.venues.find((v) => v.name.toLowerCase() === next)?.name), false);
  pushWants();
  pub("book");
  pub("prints", 0);
}

function openFilings() {
  const url = state.financials.get(state.symbol)?.ok?.filings_url;
  if (!url) return toast("The SEC filings haven't loaded yet.");
  call("open_link", { url }).then(() => toast("Opened the SEC filings in your browser.", false)).catch(toast);
}

function askQuit() {
  if (Date.now() - quitAsked < 5000) {
    if (appWindow) appWindow.close();
    else toast("Quit works in the app window.", false);
    return;
  }
  quitAsked = Date.now();
  toast("Quit Sontara? Press q again to quit, any other key to stay.", false);
}

const HELP = [
  ["Tabs", [
    ["Ctrl T", "New tab (then type what goes in it)"],
    ["Ctrl W", "Close the tab · Ctrl Shift T brings it back"],
    ["1-8  9", "Go to tab 1-8 · the last tab (also Alt or Ctrl)"],
    ["Ctrl Tab  Alt →", "Next tab (Ctrl Shift Tab, Alt ← back)"],
    ["Alt Shift ← →", "Move the tab left or right (also Ctrl Shift PgUp/PgDn)"],
    ["Mouse", "Click a tab, drag it, drag it off the bar for its own window, middle-click closes, right-click for more"],
  ]],
  ["Keys", [
    ["F1-F8", "The dock: Dashboard, Chart, Company, Energy, Supply, News, Kimi, Whales"],
    ["Ctrl K  /", "Search everything: tickers, companies, views, tabs (or just start typing)"],
    ["Ctrl S  →", "In search: the ticker on or off the watchlist, or all its actions"],
    ["NVDA AMD", "In search: several tickers go on the watchlist at once (+ adds, - removes)"],
    ["Tab", "Next panel (Shift Tab goes back)"],
    ["↑ ↓  Enter", "Pick a row or a story, and open it (Ctrl Enter: in a new tab)"],
    ["← →", "Chart range on the chart · page in Company · ticker or watchlist in News · suppliers or customers in Supply"],
    ["Supply", "Enter maps the picked company · Backspace goes back · Space switches map and tree · double-click a card"],
    ["[  ]", "Order book source: auto, all exchanges, compare, one exchange"],
    ["Ctrl O", "SEC filings, in Company"],
    ["Ctrl Click", "A watchlist ticker opens in a new tab"],
    ["Chart", "Wheel zooms, drag pans, double-click resets, hover a candle for its numbers"],
    ["q", "Quit (asks first)"],
  ]],
];

export function showHelp() {
  document.querySelector(".help")?.remove();
  const d = document.createElement("div");
  d.className = "help";
  d.innerHTML = `<div class="help-card"><div class="help-head"><span>Help</span><span class="dim">press any key to close</span></div>
    <div class="help-cols">${HELP.map(([title, rows]) => `<div><div class="section-title">${title}</div>${rows
      .map(([k, v]) => `<div class="help-row"><span class="kbd">${k}</span><span>${v}</span></div>`)
      .join("")}</div>`).join("")}</div></div>`;
  d.addEventListener("mousedown", () => d.remove());
  document.body.appendChild(d);
}
