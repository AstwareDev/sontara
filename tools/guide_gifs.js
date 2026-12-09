// Animated walkthroughs for Settings > How to get these keys.
//   node tools/guide_gifs.js desktop/ui/assets/guides
// Draws simplified drawings of each sign-up page (not screenshots: the real
// pages change, and a key must never appear in a picture), moves a pointer to
// the thing to press, and builds one GIF per provider with ffmpeg.
const { chromium } = require("playwright");
const { execFileSync } = require("child_process");
const fs = require("fs");
const out = process.argv[2] || "guides";
fs.mkdirSync(out, { recursive: true });
const W = 720, H = 405;

const css = `*{box-sizing:border-box}body{margin:0;width:${W}px;height:${H}px;background:#08090b;color:#eeece7;font:13px "Instrument Sans",system-ui,sans-serif;overflow:hidden;position:relative}
.bar{height:34px;background:#0f1114;border-bottom:1px solid #262a33;display:flex;align-items:center;gap:8px;padding:0 12px}
.d{width:9px;height:9px;border-radius:50%;background:#363c47}.url{flex:1;margin-left:10px;height:20px;border-radius:10px;background:#161920;color:#a6aab2;font:11px "JetBrains Mono",monospace;display:flex;align-items:center;padding:0 12px}
.page{position:absolute;top:34px;left:0;right:0;bottom:54px;padding:22px 40px}
h1{font-size:20px;margin:0 0 4px;font-weight:600}.sub{color:#80858f;margin-bottom:16px}
.in{height:30px;border:1px solid #363c47;border-radius:7px;background:#0f1114;margin-bottom:10px;padding:7px 10px;color:#4d535e;font-size:12px;width:300px}
.btn{display:inline-block;height:30px;border-radius:7px;background:#2b3ff0;color:#fff;padding:7px 16px;font-size:12px;font-weight:600}
.btn.g{background:#161920;border:1px solid #363c47;color:#eeece7}
.card{background:#0f1114;border:1px solid #262a33;border-radius:10px;padding:14px}
.m{font:12px "JetBrains Mono",monospace;color:#c4ceff;background:#161920;border-radius:6px;padding:7px 10px;margin-top:6px}
.hl{position:relative;outline:2px solid #7088ff;outline-offset:3px;border-radius:8px;box-shadow:0 0 0 6px rgba(112,136,255,.18)}
.cap{position:absolute;left:0;right:0;bottom:0;height:54px;background:#0f1114;border-top:1px solid #262a33;display:flex;align-items:center;gap:12px;padding:0 18px}
.n{width:26px;height:26px;border-radius:8px;background:#1e2654;color:#c4ceff;display:grid;place-items:center;font:600 12px "JetBrains Mono",monospace}
.cap b{font-size:14px}.cap span{color:#a6aab2;font-size:12px}.dots{margin-left:auto;display:flex;gap:5px}.dots i{width:18px;height:3px;border-radius:2px;background:#262a33}.dots i.on{background:#7088ff}
.cur{position:absolute;width:18px;height:18px;z-index:9;filter:drop-shadow(0 2px 3px #000)}
.row{display:flex;gap:16px}.side{width:150px}.pill{display:inline-block;padding:3px 9px;border-radius:10px;background:#1e2654;color:#c4ceff;font-size:11px}
.menu{width:190px;margin-top:6px;padding:5px;border-radius:9px}.menu div{padding:7px 9px;border-radius:6px;color:#a6aab2}
.warn{color:#e8b04a;font-size:12px;margin-top:10px}`;
const cursor = `<svg class="cur" id="cur" viewBox="0 0 18 18"><path d="M2 1l12 7.5-5.2 1.3L11 15.5 8.7 16.5 6.5 11 2 14.2z" fill="#fff" stroke="#000" stroke-width="1"/></svg>`;

const providers = {
  alpaca: [
    { url: "alpaca.markets/signup", t: "Create a free account", d: "No money or bank needed.", to: [168, 214],
      body: `<h1>Create your account</h1><div class="sub">Trade and build with the Alpaca API</div><div class="in">Email</div><div class="in">Password</div><span class="btn hl">Sign up</span>` },
    { url: "app.alpaca.markets", t: "Switch to Paper Trading", d: "Top left, open the account menu.", to: [118, 112],
      body: `<div class="row"><div class="side"><span class="pill">Live account ▾</span><div class="card menu"><div>Live Trading</div><div class="hl" style="color:#eeece7;background:#1e2654">Paper Trading</div></div></div><div style="flex:1"><h1>Overview</h1><div class="sub">Paper account · $100,000</div></div></div>` },
    { url: "app.alpaca.markets/paper", t: "Find the API Keys box", d: "Right hand side of the paper dashboard.", to: [540, 110],
      body: `<div class="row"><div style="flex:1"><h1>Paper overview</h1><div class="sub">Equity $100,000</div><div class="card" style="height:90px"></div></div><div class="card hl" style="width:220px;height:150px"><b>API Keys</b><div class="sub" style="margin-top:6px">Generate keys to connect apps</div></div></div>` },
    { url: "app.alpaca.markets/paper", t: "Press Generate New Keys", d: "Alpaca makes a Key ID and a Secret.", to: [470, 160],
      body: `<div class="row"><div style="flex:1"><h1>Paper overview</h1><div class="sub">Equity $100,000</div></div><div class="card" style="width:240px"><b>API Keys</b><div class="sub" style="margin:6px 0 14px">No keys yet</div><span class="btn hl">Generate New Keys</span></div></div>` },
    { url: "app.alpaca.markets/paper", t: "Copy both, now", d: "The secret is shown once. Paste both into Sontara.", to: [300, 238],
      body: `<div class="card" style="width:440px;margin:0 auto"><b>Your API keys</b><div class="sub">Key ID</div><div class="m">PK••••••••••••••••</div><div class="sub" style="margin-top:12px">Secret Key</div><div class="m hl">••••••••••••••••••••••••••••••••••</div><div class="warn">Save the secret now. You will not see it again.</div></div>` },
  ],
  finnhub: [
    { url: "finnhub.io/register", t: "Register", d: "Email, Google or GitHub all work.", to: [170, 215],
      body: `<h1>Get your free API key</h1><div class="sub">Real-time stock, forex and crypto data</div><div class="in">Email</div><div class="in">Password</div><span class="btn hl">Create account</span>` },
    { url: "mail.example.com", t: "Confirm your email", d: "Follow the link in Finnhub's message.", to: [250, 190],
      body: `<div class="card" style="width:460px;margin:0 auto"><b>Welcome to Finnhub</b><div class="sub" style="margin:6px 0 14px">Please confirm your email address.</div><span class="btn hl">Confirm email</span></div>` },
    { url: "finnhub.io/dashboard", t: "Open the dashboard", d: "Your API key is at the top.", to: [330, 140],
      body: `<h1>Dashboard</h1><div class="sub">Free plan · 60 API calls / minute</div><div class="card hl" style="width:430px"><div class="sub">API Key</div><div class="m" style="font-size:14px">c••••••••••••••••••••••</div></div>` },
    { url: "finnhub.io/dashboard", t: "Copy it into Sontara", d: "Press copy, then paste it in the Finnhub box.", to: [486, 140],
      body: `<h1>Dashboard</h1><div class="sub">Free plan · 60 API calls / minute</div><div class="row" style="width:520px;align-items:center"><div class="card" style="width:430px"><div class="sub">API Key</div><div class="m" style="font-size:14px">c••••••••••••••••••••••</div></div><span class="btn g hl">Copy</span></div>` },
  ],
};

const page = (s, i, n) => `<style>${css}</style><div class="bar"><i class="d"></i><i class="d"></i><i class="d"></i><div class="url">${s.url}</div></div>
<div class="page">${s.body}</div>
<div class="cap"><div class="n">${i + 1}</div><div><b>${s.t}</b><br><span>${s.d}</span></div><div class="dots">${Array.from({ length: n }, (_, k) => `<i class="${k === i ? "on" : ""}"></i>`).join("")}</div></div>${cursor}`;

(async () => {
  const b = await chromium.launch();
  const p = await b.newPage({ viewport: { width: W, height: H } });
  for (const [name, steps] of Object.entries(providers)) {
    const dir = fs.mkdtempSync(`/tmp/guide-${name}-`);
    let f = 0, from = [W - 80, H - 120];
    const snap = async () => p.screenshot({ path: `${dir}/f${String(f++).padStart(4, "0")}.png` });
    for (let i = 0; i < steps.length; i++) {
      const s = steps[i];
      await p.setContent(page(s, i, steps.length));
      await p.evaluate(() => document.fonts.ready);
      for (let k = 0; k <= 6; k++) { // pointer glides to the target
        const e = 1 - Math.pow(1 - k / 6, 3);
        await p.evaluate(([x, y]) => { const c = document.getElementById("cur"); c.style.left = x + "px"; c.style.top = y + "px"; }, [from[0] + (s.to[0] - from[0]) * e, from[1] + (s.to[1] - from[1]) * e]);
        await snap();
      }
      for (let k = 0; k < 12; k++) await snap(); // hold so it can be read
      from = s.to;
    }
    execFileSync("ffmpeg", ["-y", "-loglevel", "error", "-framerate", "6", "-i", `${dir}/f%04d.png`,
      "-vf", "scale=640:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=64[p];[b][p]paletteuse=dither=bayer:bayer_scale=4", "-loop", "0", `${out}/${name}.gif`]);
    console.log(name, fs.statSync(`${out}/${name}.gif`).size);
  }
  await b.close();
})();
