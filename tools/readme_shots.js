// Screenshots for README.md, from both apps' demo data.
//
//   SONTARA_SNAPSHOT=/tmp/snap cargo test -p sontara        (terminal screens as HTML)
//   SONTARA_SNAPSHOT=/tmp/snap cargo test -p sontara -- --ignored preview
//   python3 -m http.server 8765 &                          (from the repo root)
//   node tools/readme_shots.js /tmp/snap /tmp/shots
//
// Writes PNGs at 2x; convert them to docs/readme/screens/*.webp.
const { chromium } = require("playwright");
const fs = require("fs");
const [snap, out] = process.argv.slice(2);
const font = fs.readFileSync(__dirname + "/../desktop/ui/assets/fonts/jetbrains-mono.woff2").toString("base64");
const terminal = [
  ["ui-dashboard.html", "terminal-dashboard", "WezTerm · sontara"],
  ["company-pixels.html", "terminal-company", "WezTerm · sontara company EXR"],
  ["oil-europe-pixels.html", "terminal-oil", "WezTerm · sontara oil"],
  ["exchanges-combined.html", "terminal-order-book", "WezTerm · sontara book BTC all"],
  ["tests_supply_map_draws_and_drills_down-170x48.html", "terminal-supply", "WezTerm · sontara supply"],
  ["ui-palette-search.html", "terminal-search", "WezTerm · sontara"],
];
const desktop = [["desktop-dashboard", null], ["desktop-chart", "F2"], ["desktop-company", "F3"], ["desktop-oil", "F4"]];
(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ deviceScaleFactor: 2, viewport: { width: 2000, height: 1400 } });
  // Terminal snapshots inside a window frame, in JetBrains Mono.
  for (const [src, name, title] of terminal) {
    let html = fs.readFileSync(`${snap}/${src}`, "utf8");
    const style = `<style>@font-face{font-family:JBM;src:url(data:font/woff2;base64,${font})}
      body{background:#08090b!important;margin:0;padding:28px}
      .win{display:inline-block;border-radius:12px;overflow:hidden;border:1px solid #262a33;background:#08090b}
      .bar{height:30px;background:#0f1114;border-bottom:1px solid #262a33;display:flex;align-items:center;gap:8px;padding:0 12px;font:12px JBM;color:#a6aab2}
      .dot{width:11px;height:11px;border-radius:50%;background:#363c47}.t{flex:1;text-align:center;margin-right:60px}
      .win>div{margin:10px!important;font-family:JBM,monospace!important;font-size:14px!important}</style>`;
    html = html
      .replace(/<body[^>]*>/, `<body>${style}<div class=win><div class=bar><span class=dot></span><span class=dot></span><span class=dot></span><span class=t>${title}</span></div>`)
      .replace("</body>", "</div></body>");
    await p.setContent(html);
    await p.evaluate(() => document.fonts.ready);
    await p.locator(".win").screenshot({ path: `${out}/${name}.png` });
  }
  // The desktop app's web page on its demo data; F-keys switch views.
  await p.setViewportSize({ width: 1600, height: 960 });
  await p.goto("http://localhost:8765/desktop/ui/");
  await p.waitForTimeout(2500);
  for (const [name, key] of desktop) {
    if (key) { await p.keyboard.press(key); await p.waitForTimeout(5000); }
    await p.screenshot({ path: `${out}/${name}.png` });
  }
  await b.close();
})();
