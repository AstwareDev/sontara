// The link to the Rust side. Inside the app, calls go through Tauri.
// Opened in a plain browser (for working on the look), a small demo
// backend answers instead, with made-up prices.

import { demo } from "./demo.js";

const tauri = window.__TAURI__;
export const inApp = Boolean(tauri && tauri.core);

export function call(cmd, args = {}) {
  if (inApp) return tauri.core.invoke(cmd, args);
  return demo.call(cmd, args);
}

export function on(event, fn) {
  if (inApp) return tauri.event.listen(event, (e) => fn(e.payload));
  return demo.on(event, fn);
}
