// Walkthrough GIFs for Settings > How to get these keys, recorded from the
// real sites in headless Chromium (no sketches).
//   node tools/guide_gifs.js desktop/ui/assets/guides
// Records only public pages. Steps behind a sign-in are not recorded here.
const { chromium } = require("playwright");
const { execFileSync } = require("child_process");
const fs = require("fs");
const out = process.argv[2] || "guides";
fs.mkdirSync(out, { recursive: true });

const flows = {
  finnhub: [
    { url: "https://finnhub.io/", cap: "Open finnhub.io and press Register", click: "Register", hold: 6 },
    { cap: "Fill in name, email and password, then create the account", scroll: 260, hold: 10 },
    { url: "https://finnhub.io/login", cap: "After you confirm your email, sign in here", hold: 8 },
  ],
  alpaca: [
    { url: "https://alpaca.markets/", cap: "Open alpaca.markets and press Sign up", click: "Sign up", hold: 6 },
    { url: "https://app.alpaca.markets/signup", cap: "Create a free Trading API account. No funding needed", hold: 10 },
    { url: "https://docs.alpaca.markets/docs/paper-trading", cap: "Paper Trading has its own keys, and $100k of pretend money", scroll: 240, hold: 10 },
  ],
};

const init = () => {
  const mk = () => {
    if (document.getElementById("__cur")) return;
    const c = document.createElement("div");
    c.id = "__cur";
    c.style.cssText = "position:fixed;z-index:2147483647;left:-40px;top:-40px;width:22px;height:22px;pointer-events:none;background:url(\"data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 18 18'%3E%3Cpath d='M2 1l12 7.5-5.2 1.3L11 15.5 8.7 16.5 6.5 11 2 14.2z' fill='%23fff' stroke='%23000'/%3E%3C/svg%3E\") no-repeat;filter:drop-shadow(0 2px 3px rgba(0,0,0,.6))";
    document.documentElement.appendChild(c);
    const b = document.createElement("div");
    b.id = "__cap";
    b.style.cssText = "position:fixed;z-index:2147483647;left:0;right:0;bottom:0;height:54px;display:flex;align-items:center;gap:12px;padding:0 20px;background:#0f1114;border-top:1px solid #262a33;color:#eeece7;font:600 15px system-ui,sans-serif;pointer-events:none";
    b.innerHTML = '<span id="__n" style="width:28px;height:28px;border-radius:8px;background:#1e2654;color:#c4ceff;display:grid;place-items:center;font:600 12px monospace"></span><span id="__t"></span>';
    document.documentElement.appendChild(b);
    window.addEventListener("mousemove", (e) => { c.style.left = e.clientX + "px"; c.style.top = e.clientY + "px"; }, true);
  };
  document.addEventListener("DOMContentLoaded", mk);
  setInterval(mk, 300);
};

(async () => {
  const b = await chromium.launch();
  for (const [name, steps] of Object.entries(flows)) {
    const ctx = await b.newContext({ viewport: { width: 1280, height: 720 } });
    const p = await ctx.newPage();
    await p.addInitScript(init);
    const dir = fs.mkdtempSync(`/tmp/guide-${name}-`);
    let f = 0;
    const snap = (n = 1) => (async () => { for (let i = 0; i < n; i++) await p.screenshot({ path: `${dir}/f${String(f++).padStart(4, "0")}.png` }); })();
    const caption = (i, t) => p.evaluate(([i, t]) => { const n = document.getElementById("__n"), x = document.getElementById("__t"); if (n) { n.textContent = i; x.textContent = t; } }, [i, t]);
    let mouse = [900, 500];
    const glide = async (to) => { // smooth pointer travel, one frame per move
      for (let k = 1; k <= 6; k++) {
        const e = 1 - Math.pow(1 - k / 6, 3);
        await p.mouse.move(mouse[0] + (to[0] - mouse[0]) * e, mouse[1] + (to[1] - mouse[1]) * e);
        await snap();
      }
      mouse = to;
    };
    for (let i = 0; i < steps.length; i++) {
      const s = steps[i];
      if (s.url && !s.click) {
        await p.goto(s.url, { waitUntil: "networkidle", timeout: 45000 }).catch(() => {});
        await p.waitForTimeout(1500);
        await p.mouse.move(mouse[0], mouse[1]);
      } else if (s.url) {
        await p.goto(s.url, { waitUntil: "networkidle", timeout: 45000 }).catch(() => {});
        await p.waitForTimeout(1500);
      }
      await caption(i + 1, s.cap);
      await snap(2);
      if (s.click) {
        const el = p.getByRole("link", { name: s.click }).first();
        const box = await el.boundingBox().catch(() => null);
        if (box) {
          await glide([box.x + box.width / 2, box.y + box.height / 2]);
          await snap(3);
          await Promise.all([p.waitForLoadState("networkidle").catch(() => {}), el.click()]);
          await p.waitForTimeout(1500);
          await caption(i + 1, s.cap);
        }
      }
      if (s.scroll) {
        for (let k = 1; k <= 8; k++) { await p.mouse.wheel(0, s.scroll / 8); await p.waitForTimeout(60); await snap(); }
      }
      await snap(s.hold || 6);
    }
    await ctx.close();
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-framerate", "5", "-i", `${dir}/f%04d.png`,
      "-vf", "scale=720:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=3", "-loop", "0", `${out}/${name}.gif`]);
    console.log(name, f, "frames", fs.statSync(`${out}/${name}.gif`).size);
  }
  await b.close();
})();
