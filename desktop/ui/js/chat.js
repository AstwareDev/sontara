// The Kimi tab: a chat with an agent that has tools. Answers stream in word
// by word; while it works you see each step it takes (reading a chart,
// searching the web); what it wants to show arrives as widgets (charts,
// figures, tables, bars, headlines, forecasts) between its sentences.
// Rust runs the agent (crates/core/src/chat); this file only draws it.

import { call } from "./api.js";
import * as fmt from "./format.js";
import { icon } from "./icons.js";
import { md } from "./markdown.js";
import { openSettings } from "./settings.js";
import { isCrypto, pub, setView, state, sub, toast } from "./store.js";
import { el, frame, painter } from "./ui.js";
import * as value from "./value.js";
import { widget } from "./widgets.js";

// One conversation per window. The number tells windows apart when Rust
// broadcasts events to all of them.
const ID = Date.now() * 1000 + Math.floor(Math.random() * 1000);
const C = (state.chat = { id: ID, messages: [], busy: false });
let AI = null; // the settings: model, effort, whether web search is set up

const last = () => C.messages[C.messages.length - 1];

// ----------------------------------------------------------------- events

function apply(ev) {
  const m = last();
  if (!m || m.role !== "assistant") return;
  const tail = m.parts[m.parts.length - 1];
  switch (ev.kind) {
    case "text":
      if (tail?.type === "text") tail.text += ev.delta;
      else m.parts.push({ type: "text", text: ev.delta });
      break;
    case "thinking":
      if (tail?.type === "thinking") tail.text += ev.delta;
      else m.parts.push({ type: "thinking", text: ev.delta });
      break;
    case "tool_start":
      m.parts.push({ type: "tool", call: ev.call, label: ev.label, state: "run", note: "" });
      break;
    case "tool_done": {
      const t = m.parts.find((p) => p.type === "tool" && p.call === ev.call);
      if (t) Object.assign(t, { state: ev.ok ? "ok" : "bad", note: ev.note });
      break;
    }
    case "widget":
      m.parts.push({ type: "widget", widget: ev.widget });
      if (ev.widget.type === "forecast") {
        // The forecast's candles also go on that ticker's chart as ghosts.
        state.analyst.set(ev.widget.forecast.symbol, { ok: ev.widget.forecast, at: Date.now() });
        pub("chart");
      }
      break;
    case "done":
      m.done = true;
      C.busy = false;
      break;
    case "error":
      m.error = ev.message;
      m.done = true;
      C.busy = false;
      break;
  }
  pub("chat");
}

sub("chat-event", ({ id, event }) => id === ID && apply(event));

// --------------------------------------------------------------- actions

export async function send(text) {
  text = String(text || "").trim();
  if (!text || C.busy) return false;
  C.messages.push({ role: "user", text });
  C.messages.push({ role: "assistant", parts: [], done: false });
  C.busy = true;
  pub("chat");
  const s = state.symbol || "";
  const model = s && !isCrypto(s) && state.grahamLine ? (value.need(s), value.model(s)) : null;
  try {
    await call("chat_send", { id: ID, text, symbol: s, range: state.range, graham: model?.value || null });
  } catch (e) {
    apply({ kind: "error", message: String(e?.message ?? e) });
  }
  return true;
}

function stop() {
  call("chat_stop", { id: ID }).catch(toast);
  const m = last();
  if (m?.role === "assistant") m.done = true;
  C.busy = false;
  pub("chat");
}

function reset() {
  call("chat_reset", { id: ID }).catch(toast);
  C.messages.length = 0;
  C.busy = false;
  pub("chat");
}

/** Opens the Kimi tab and asks it something (the chart's Kimi button). */
export function askKimi(prompt) {
  setView("chat", state.symbol);
  setTimeout(() => send(prompt), 60);
}

async function loadSettings() {
  AI = await call("ai_settings").catch(() => AI);
  pub("ai-settings");
}
sub("ai-settings-saved", loadSettings);

// ------------------------------------------------------------------ view

const EFFORTS = ["none", "low", "high", "max"];

function suggestions() {
  const s = state.symbol || "AAPL";
  const bars = AI?.bars || 10;
  const list = [
    [`Analyze ${s} and forecast the next ${bars} days`, "chart", "Chart theories, news and a forecast drawn on the chart"],
    [`Show ${s} with its key support and resistance levels`, "candles", "A chart with lines the model picks"],
    [`What is the news on ${s}, and what could it mean for the price?`, "news", "Headlines, read together with the chart"],
    ["How is my watchlist doing? Rank it and flag anything unusual", "watchlist", "Reads every price you follow"],
    ["Where is fuel cover lowest in Europe, and which reserves are biggest?", "oil", "Oil stocks and reserves, with bars"],
    ["Which economies grow fastest, and where is inflation highest?", "macro", "World Bank and Eurostat figures"],
  ];
  return list;
}

export function chat(opts = {}) {
  const f = frame("chat", "Kimi", opts);
  f.root.classList.add("chat-panel");
  const body = f.body;
  body.innerHTML = `<div class="chat">
    <div class="chat-scroll"><div class="chat-col">
      <div class="chat-empty"></div><div class="chat-msgs"></div>
    </div></div>
    <div class="chat-composer"><div class="chat-box">
      <textarea rows="1" placeholder="Ask Kimi about a ticker, your portfolio, oil, the economy…" spellcheck="false"></textarea>
      <button class="chat-send" title="Send (Enter)">${icon("right")}</button>
    </div>
    <div class="chat-meta"><span class="cm-ctx"></span><span class="cm-web"></span><button class="chip off cm-eff" title="How hard the model thinks"></button><span class="spacer"></span><span class="faint cm-hint">Enter to send · Shift+Enter for a new line</span></div></div>
  </div>`;
  const scroll = body.querySelector(".chat-scroll");
  const msgs = body.querySelector(".chat-msgs");
  const emptyEl = body.querySelector(".chat-empty");
  const ta = body.querySelector("textarea");
  const sendBtn = body.querySelector(".chat-send");
  const nodes = new Map(); // message -> { root, body, parts: Map(part -> node) }

  // header buttons
  const fresh = el(`<button class="chip off" title="Start a new conversation">${icon("plus")} New chat</button>`);
  fresh.onclick = reset;
  const gear = el(`<button class="icon-btn" title="Kimi settings: gateway, model, effort, web search">${icon("settings")}</button>`);
  gear.onclick = () => openSettings(false, "ai");
  f.controls.append(fresh, gear);

  const paintMeta = () => {
    f.sub.textContent = AI ? AI.model.split("/").pop() : "";
    const s = state.symbol;
    body.querySelector(".cm-ctx").innerHTML = s ? `${icon("chart")}<span>${fmt.esc(s)} · ${fmt.esc(state.range)}</span>` : "";
    body.querySelector(".cm-ctx").title = "Kimi knows which ticker and range you have open";
    const web = body.querySelector(".cm-web");
    web.innerHTML = AI ? `${icon("search")}<span>Web search ${AI.tavily ? "on" : "off"}</span>` : "";
    web.className = "cm-web" + (AI?.tavily ? " on" : "");
    web.title = AI?.tavily ? "Tavily key saved" : "Add a Tavily key in settings to let Kimi search the web";
    web.onclick = () => !AI?.tavily && openSettings(false, "ai");
    body.querySelector(".cm-eff").textContent = AI ? `Effort: ${AI.effort}` : "Effort";
  };
  body.querySelector(".cm-eff").onclick = async () => {
    if (!AI) return;
    const next = EFFORTS[(EFFORTS.indexOf(AI.effort) + 1) % EFFORTS.length];
    try {
      await call("save_ai_settings", { url: AI.url, model: AI.model, effort: next, bars: AI.bars, tavily: "" });
      await loadSettings();
    } catch (e) {
      toast(e);
    }
  };

  const paintEmpty = () => {
    if (C.messages.length) {
      emptyEl.innerHTML = "";
      emptyEl.hidden = true;
      return;
    }
    emptyEl.hidden = false;
    if (emptyEl.dataset.sym === String(state.symbol) && emptyEl.firstChild) return;
    emptyEl.dataset.sym = String(state.symbol);
    emptyEl.innerHTML = `<div class="ce-mark">${icon("kimi", "ic ce-logo")}</div>
      <h2>Ask Kimi</h2>
      <p>An analyst that can read your charts, theories, news, company numbers, the economy and oil stocks, search the web, and show what it finds right here.</p>
      <div class="ce-grid">${suggestions()
        .map(([q, ic, hint]) => `<button class="ce-card" data-q="${fmt.esc(q)}">${icon(ic)}<span><b>${fmt.esc(q)}</b><i>${fmt.esc(hint)}</i></span></button>`)
        .join("")}</div>`;
    emptyEl.querySelectorAll(".ce-card").forEach((b) => (b.onclick = () => send(b.dataset.q)));
  };

  // --- one message
  const buildMsg = (m) => {
    if (m.role === "user") {
      const root = el(`<div class="msg user"><div class="bubble"></div></div>`);
      root.querySelector(".bubble").textContent = m.text;
      return { root, body: null, parts: new Map() };
    }
    const root = el(`<div class="msg ai"><span class="av">${icon("kimi", "ic")}</span><div class="mbody"></div></div>`);
    return { root, body: root.querySelector(".mbody"), parts: new Map() };
  };

  const buildPart = (p, m) => {
    if (p.type === "text") return el(`<div class="md"></div>`);
    if (p.type === "thinking") return el(`<details class="think"><summary></summary><div class="think-body"></div></details>`);
    if (p.type === "tool") return el(`<div class="step"><span class="step-ic"></span><span class="step-l"></span><span class="step-n"></span></div>`);
    if (p.type === "widget") return widget(p.widget);
    return el(`<div></div>`);
  };

  const updatePart = (p, node, m) => {
    if (p.type === "text") {
      if (node._t !== p.text) {
        node._t = p.text;
        node.innerHTML = md(p.text);
      }
    } else if (p.type === "thinking") {
      const live = !m.done && p === m.parts[m.parts.length - 1];
      node.querySelector("summary").textContent = live ? "Thinking…" : "Thought process";
      const tb = node.querySelector(".think-body");
      if (node._t !== p.text) {
        node._t = p.text;
        tb.textContent = p.text;
      }
    } else if (p.type === "tool") {
      node.className = "step " + p.state;
      node.querySelector(".step-ic").innerHTML = p.state === "run" ? `<i class="spin"></i>` : p.state === "ok" ? icon("check") : icon("close");
      node.querySelector(".step-l").textContent = p.label;
      node.querySelector(".step-n").textContent = p.note && p.state !== "run" ? p.note : "";
    }
  };

  const paint = () => {
    paintEmpty();
    paintMeta();
    const near = scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 120;
    for (const m of C.messages) {
      let n = nodes.get(m);
      if (!n) {
        n = buildMsg(m);
        nodes.set(m, n);
        msgs.appendChild(n.root);
      }
      if (!n.body) continue;
      m.parts.forEach((p) => {
        let node = n.parts.get(p);
        if (!node) {
          node = buildPart(p, m);
          n.parts.set(p, node);
          n.body.insertBefore(node, n.tail || null);
        }
        updatePart(p, node, m);
      });
      // the "working" dots and the error
      n.tail ??= null;
      const busy = !m.done && !m.error;
      const stillThinking = busy && (!m.parts.length || m.parts[m.parts.length - 1].type === "widget" || m.parts[m.parts.length - 1].type === "tool" && m.parts[m.parts.length - 1].state !== "run");
      if (stillThinking && !n.dots) {
        n.dots = el(`<div class="dots"><i></i><i></i><i></i></div>`);
        n.body.appendChild(n.dots);
      } else if (!stillThinking && n.dots) {
        n.dots.remove();
        n.dots = null;
      }
      if (n.dots) n.body.appendChild(n.dots);
      if (m.error && !n.err) {
        n.err = el(`<div class="chat-err"><b>Kimi couldn't finish</b><p></p><div class="chat-err-a"><button class="chip" data-a="retry">Try again</button><button class="chip off" data-a="settings">Settings</button></div></div>`);
        n.err.querySelector("p").textContent = m.error;
        n.err.querySelector('[data-a="retry"]').onclick = () => {
          const i = C.messages.indexOf(m);
          const q = C.messages[i - 1]?.text;
          C.messages.splice(i - 1, 2);
          for (const k of [m, C.messages[i - 1]]) k && nodes.get(k)?.root.remove();
          nodes.delete(m);
          pub("chat");
          if (q) send(q);
        };
        n.err.querySelector('[data-a="settings"]').onclick = () => openSettings(false, "ai");
        n.body.appendChild(n.err);
      }
    }
    // messages removed (new chat)
    for (const [m, n] of nodes) {
      if (!C.messages.includes(m)) {
        n.root.remove();
        nodes.delete(m);
      }
    }
    sendBtn.classList.toggle("stop", C.busy);
    sendBtn.innerHTML = C.busy ? `<i class="sq"></i>` : icon("right");
    sendBtn.title = C.busy ? "Stop (Esc)" : "Send (Enter)";
    if (near) scroll.scrollTop = scroll.scrollHeight;
  };
  const draw = painter(paint);
  sub("chat", draw);
  sub("ai-settings", draw);
  sub("symbol", draw);
  sub("chart", draw);

  // --- composer
  const grow = () => {
    ta.style.height = "auto";
    ta.style.height = Math.min(180, ta.scrollHeight) + "px";
  };
  const go = async () => {
    if (C.busy) return;
    const t = ta.value;
    if (await send(t)) {
      ta.value = "";
      grow();
    }
  };
  ta.addEventListener("input", grow);
  ta.addEventListener("keydown", (e) => {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      go();
    } else if (e.key === "Escape" && C.busy) {
      e.preventDefault();
      stop();
    }
  });
  sendBtn.onclick = () => (C.busy ? stop() : go());
  // links in answers open in the browser
  msgs.addEventListener("click", (e) => {
    const a = e.target.closest("a[data-href]");
    if (a) {
      e.preventDefault();
      call("open_link", { url: a.dataset.href }).catch(toast);
    }
  });
  // typing anywhere in the tab goes to the box
  sub("focus", () => state.focus === "chat" && ta.focus());
  loadSettings();
  paint();
  setTimeout(() => ta.focus(), 100);
  return f.root;
}
