// Line icons, drawn for Sontara: 16-unit grid, 1.4 stroke, round ends,
// never filled. They take the text colour, so they dim and light up with it.

const P = {
  dashboard: '<rect x="2" y="2.5" width="4.5" height="11" rx="1"/><rect x="8" y="2.5" width="6" height="5" rx="1"/><rect x="8" y="9" width="6" height="4.5" rx="1"/>',
  watchlist: '<path d="M8 2.2l1.7 3.5 3.8.5-2.8 2.6.7 3.8L8 10.8l-3.4 1.8.7-3.8-2.8-2.6 3.8-.5z"/>',
  chart: '<path d="M4 3v10M4 5.5h0M2.8 5.5h2.4v4H2.8zM8 2v12M6.8 4h2.4v6.5H6.8zM12 4.5v8M10.8 6.5h2.4v3.5h-2.4z"/>',
  book: '<path d="M2.5 4h6M2.5 6.5h8M2.5 9h4.5M2.5 11.5h7"/><path d="M12.5 3.5v9" opacity=".55"/>',
  trades: '<path d="M3 5.5h9.5M10 3l2.5 2.5L10 8M13 10.5H3.5M6 8l-2.5 2.5L6 13"/>',
  stats: '<path d="M2.5 13.5h11M4.5 11V8M8 11V4.5M11.5 11V6.5"/>',
  news: '<rect x="2.5" y="3" width="11" height="10" rx="1.2"/><path d="M5 6h6M5 8.5h6M5 11h3.5"/>',
  company: '<path d="M2.5 13.5h11M4 13.5V3.5h5v10M9 6.5h3v7M5.8 5.5h1.4M5.8 8h1.4M5.8 10.5h1.4"/>',
  movers: '<path d="M2.5 11l3.5-3.5 2.5 2.5 5-5M10 5h3.5v3.5"/>',
  portfolio: '<rect x="2.5" y="5" width="11" height="8" rx="1.2"/><path d="M6 5V3.5h4V5M2.5 8.5h11"/>',
  value: '<path d="M8 2.5v11M4 13.5h8M3 5h10M3 5l-1.5 4h3zM13 5l-1.5 4h3z"/>',
  search: '<circle cx="7" cy="7" r="4.3"/><path d="M10.3 10.3l3.2 3.2"/>',
  settings: '<circle cx="8" cy="8" r="2.1"/><path d="M8 1.8v1.7M8 12.5v1.7M14.2 8h-1.7M3.5 8H1.8M12.4 3.6l-1.2 1.2M4.8 11.2l-1.2 1.2M12.4 12.4l-1.2-1.2M4.8 4.8L3.6 3.6"/>',
  plus: '<path d="M8 3.5v9M3.5 8h9"/>',
  close: '<path d="M4.5 4.5l7 7M11.5 4.5l-7 7"/>',
  popout: '<path d="M9.5 2.5h4v4M13.5 2.5L8 8M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3"/>',
  min: '<path d="M3.5 8h9"/>',
  max: '<rect x="3.5" y="3.5" width="9" height="9" rx="1"/>',
  restore: '<rect x="3.5" y="5.5" width="7" height="7" rx="1"/><path d="M5.5 5.5V3.5h7v7h-2"/>',
  link: '<path d="M6.5 9.5l3-3M7 4.5l1-1a2.5 2.5 0 0 1 3.5 3.5l-1 1M9 11.5l-1 1A2.5 2.5 0 0 1 4.5 9l1-1"/>',
  duplicate: '<rect x="5" y="5" width="8.5" height="8.5" rx="1.2"/><path d="M3 10.5V3.5a1 1 0 0 1 1-1h6.5"/>',
  keys: '<circle cx="5.5" cy="10.5" r="3"/><path d="M7.7 8.3L13.5 2.5M11 5l1.8 1.8M12.5 3.5l1.5 1.5"/>',
  live: '<circle cx="8" cy="8" r="2"/><path d="M4.5 4.5a5 5 0 0 0 0 7M11.5 4.5a5 5 0 0 1 0 7"/>',
  clock: '<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2 1.3"/>',
  coin: '<circle cx="8" cy="8" r="5.5"/><path d="M6.2 5.5h2.6a1.25 1.25 0 0 1 0 2.5H6.2h3a1.25 1.25 0 0 1 0 2.5H6.2zM7 4.5v1M7 10.5v1"/>',
  compare: '<path d="M5 3v10M11 3v10M2.5 6h5M8.5 10h5"/>',
  candles: '<path d="M5 3v10M3.8 5.5h2.4v5H3.8zM11 2.5v11M9.8 4.5h2.4v4h-2.4z"/>',
  left: '<path d="M10 3.5L5.5 8l4.5 4.5"/>',
  right: '<path d="M6 3.5L10.5 8 6 12.5"/>',
  open: '<path d="M9.5 2.5h4v4M13.5 2.5L8 8M11.5 9.5v3a1 1 0 0 1-1 1h-7a1 1 0 0 1-1-1v-7a1 1 0 0 1 1-1h3"/>',
  filter: '<path d="M2.5 3.5h11l-4.2 5v4l-2.6 1.2V8.5z"/>',
  help: '<circle cx="8" cy="8" r="5.5"/><path d="M6.4 6.3a1.7 1.7 0 0 1 3.2.6c0 1.2-1.6 1.4-1.6 2.5M8 11.3v.1"/>',
  line: '<path d="M2 11.5l3.5-4 3 2.5 5.5-6"/>',
  supply: '<circle cx="3.5" cy="8" r="1.6"/><circle cx="12.5" cy="3.8" r="1.6"/><circle cx="12.5" cy="12.2" r="1.6"/><path d="M5 7.2l6-2.6M5 8.8l6 2.6"/>',
  macro: '<path d="M2.5 13.5h11M3 11l3-3.5 2.6 2 4.4-5.5"/><path d="M10.6 4.5H13V7"/>',
  congress: '<path d="M2.5 13.5h11M3.5 13.5V7M6.5 13.5V7M9.5 13.5V7M12.5 13.5V7M2.5 6.5L8 2.5l5.5 4z"/>',
  key: '<circle cx="5.2" cy="10.8" r="2.6"/><path d="M7.1 8.9L13 3M10.6 5.4l1.6 1.6M12 4l1.4 1.4"/>',
  eye: '<path d="M1.6 8s2.2-4.2 6.4-4.2S14.4 8 14.4 8s-2.2 4.2-6.4 4.2S1.6 8 1.6 8z"/><circle cx="8" cy="8" r="1.9"/>',
  check: '<path d="M3.2 8.4l3 3 6.6-6.8"/>',
  mail: '<rect x="2" y="3.5" width="12" height="9" rx="1.6"/><path d="M2.4 4.6L8 8.8l5.6-4.2"/>',
  shield: '<path d="M8 1.8l5 1.8v4c0 3-2.2 5.1-5 6.6-2.8-1.5-5-3.6-5-6.6v-4z"/><path d="M5.8 8l1.7 1.7L10.4 6.6"/>',
  chev: '<path d="M4.5 6.2L8 9.8l3.5-3.6"/>',
  spark: '<path d="M8 2l1.5 4.5L14 8l-4.5 1.5L8 14l-1.5-4.5L2 8l4.5-1.5z"/>',
  whales: '<path d="M1.8 9.4c0-2 2.3-3.4 5.3-3.4 2.8 0 4.6 1.2 5.4 2.9l1.7-1.9v4.3l-1.8-.8c-.9 1.9-2.8 2.9-5.3 2.9-3.1 0-5.3-1.6-5.3-4z"/><path d="M4.7 9.1v.01M6.4 4.4V2.6M6.4 2.6c-.6-.5-1.3-.6-2-.4M6.4 2.6c.6-.5 1.3-.6 2-.4"/>',
  oil: '<path d="M3.5 4.2c0-1 2-1.7 4.5-1.7s4.5.7 4.5 1.7v7.6c0 1-2 1.7-4.5 1.7s-4.5-.7-4.5-1.7z"/><path d="M3.5 4.2c0 1 2 1.7 4.5 1.7s4.5-.7 4.5-1.7M3.5 8.5c0 1 2 1.7 4.5 1.7s4.5-.7 4.5-1.7"/>',
};

// Kimi's own mark (Moonshot AI): the K in the text colour, its dot in
// Kimi blue. Not a line icon, so it is drawn filled.
const KIMI =
  '<path d="M21.846 0a1.923 1.923 0 110 3.846H20.15a.226.226 0 01-.227-.226V1.923C19.923.861 20.784 0 21.846 0z" fill="#1783FF"/><path d="M11.065 11.199l7.257-7.2c.137-.136.06-.41-.116-.41H14.3a.164.164 0 00-.117.051l-7.82 7.756c-.122.12-.302.013-.302-.179V3.82c0-.127-.083-.23-.185-.23H3.186c-.103 0-.186.103-.186.23V19.77c0 .128.083.23.186.23h2.69c.103 0 .186-.102.186-.23v-3.25c0-.069.025-.135.069-.178l2.424-2.406a.158.158 0 01.205-.023l6.484 4.772a7.677 7.677 0 003.453 1.283c.108.012.2-.095.2-.23v-3.06c0-.117-.07-.212-.164-.227a5.028 5.028 0 01-2.027-.807l-5.613-4.064c-.117-.078-.132-.279-.028-.381z" fill="currentColor"/>';

export function icon(name, cls = "ic") {
  if (name === "kimi" || name === "chat") return `<svg class="${cls} kimi" viewBox="0 0 24 24" aria-hidden="true">${KIMI}</svg>`;
  return `<svg class="${cls}" viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${P[name] || ""}</svg>`;
}

export const PANEL_ICON = {
  dashboard: "dashboard", watchlist: "watchlist", chart: "chart", book: "book", trades: "trades",
  stats: "stats", news: "news", company: "company", movers: "movers", portfolio: "portfolio", oil: "oil", macro: "macro", congress: "congress", whales: "whales", supply: "supply", chat: "kimi",
};
