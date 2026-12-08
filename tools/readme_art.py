#!/usr/bin/env python3
"""Draws the pictures in README.md: the banner, diagrams and charts.

    python3 tools/readme_art.py        # writes docs/readme/*.svg

Plain SVG in the Sontara palette (tokens from the design system), with the
two brand fonts subset and embedded, so GitHub shows them as designed.
Needs fontTools and brotli (`pip install fonttools brotli`) for the fonts;
without them the SVGs fall back to system fonts. All figures in the
illustrations are made up for the picture, not market data.
"""
import base64, io, math, random, re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "docs" / "readme"
FONTS = ROOT / "desktop" / "ui" / "assets" / "fonts"

# Night theme tokens (desktop/ui/css/app.css, src/ui.rs).
BG0, BG1, BG2, BG3 = "#08090b", "#0f1114", "#161920", "#1f232b"
LINE1, LINE2 = "#262a33", "#363c47"
INK1, INK2, INK3 = "#eeece7", "#a6aab2", "#80858f"
SIGNAL, ULTRA = "#7088ff", "#2b3ff0"
UP, DOWN, WARN = "#3acf85", "#ff6b6b", "#e8b04a"
S = ["#6f86ff", "#e57a35", "#a57cf2", "#1d9460", "#ea6ca8", "#b98a0e", "#4f9fd8", "#e05a4e"]
SEQ = ["#1a2154", "#25339a", "#3a52e0", "#7d92ff", "#c3cdff"]

SANS = "'Instrument Sans','SF Pro Text','Segoe UI',system-ui,sans-serif"
MONO = "'JetBrains Mono','SF Mono',Consolas,ui-monospace,monospace"

# The level mark: tank wall and a fill that steps up (from the brand kit).
MARK = ('<circle cx="24" cy="24" r="20.5" fill="none" stroke="{c}" stroke-width="3"/>'
        '<path d="M9.329 29H24V19H38.671A15.5 15.5 0 0 1 9.329 29Z" fill="{c}"/>')


def wordmark_path():
    src = (ROOT / "docs" / "readme" / "logo-chalk.svg").read_text()
    m = re.search(r'<path transform="translate\(54 32.22\)" d="([^"]+)"', src)
    return m.group(1)


def font_css(text):
    """@font-face rules with both fonts cut down to the characters used."""
    try:
        from fontTools import subset
        from fontTools.ttLib import TTFont
    except ImportError:
        return ""
    css = ""
    chars = set(text) | set(" 0123456789.,%+-")
    for family, file in (("Instrument Sans", "instrument-sans.woff2"), ("JetBrains Mono", "jetbrains-mono.woff2")):
        font = TTFont(FONTS / file)
        opts = subset.Options()
        opts.flavor = "woff2"
        opts.layout_features = ["kern", "liga", "tnum"]
        sub = subset.Subsetter(opts)
        sub.populate(text="".join(sorted(chars)))
        sub.subset(font)
        buf = io.BytesIO()
        font.flavor = "woff2"
        font.save(buf)
        b64 = base64.b64encode(buf.getvalue()).decode()
        css += f"@font-face{{font-family:'{family}';font-weight:100 900;src:url(data:font/woff2;base64,{b64}) format('woff2')}}"
    return css


def esc(s):
    return str(s).replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;")


class Svg:
    def __init__(self, w, h, title):
        self.w, self.h, self.title, self.parts = w, h, title, []

    def add(self, s):
        self.parts.append(s)

    def text(self, x, y, s, size=14, fill=INK1, weight=400, mono=False, anchor="start", extra=""):
        fam = "m" if mono else "s"
        self.add(f'<text x="{x:.1f}" y="{y:.1f}" class="{fam}" font-size="{size}" font-weight="{weight}" '
                 f'fill="{fill}" text-anchor="{anchor}" {extra}>{esc(s)}</text>')

    def rect(self, x, y, w, h, fill=BG1, r=12, stroke=None, sw=1, extra=""):
        st = f' stroke="{stroke}" stroke-width="{sw}"' if stroke else ""
        self.add(f'<rect x="{x:.1f}" y="{y:.1f}" width="{w:.1f}" height="{h:.1f}" rx="{r}" fill="{fill}"{st} {extra}/>')

    def line(self, x1, y1, x2, y2, stroke=LINE1, sw=1, extra=""):
        self.add(f'<line x1="{x1:.1f}" y1="{y1:.1f}" x2="{x2:.1f}" y2="{y2:.1f}" stroke="{stroke}" stroke-width="{sw}" {extra}/>')

    def path(self, d, stroke=SIGNAL, sw=1.6, fill="none", extra=""):
        self.add(f'<path d="{d}" stroke="{stroke}" stroke-width="{sw}" fill="{fill}" '
                 f'stroke-linecap="round" stroke-linejoin="round" {extra}/>')

    def mark(self, x, y, size, color=INK1):
        k = size / 48
        self.add(f'<g transform="translate({x} {y}) scale({k:.4f})">{MARK.format(c=color)}</g>')

    def frame(self, title=None, sub=None):
        """The card every picture sits on: bg-0 with a hairline edge."""
        self.parts.insert(0, f'<rect x=".5" y=".5" width="{self.w-1}" height="{self.h-1}" rx="16" fill="{BG0}" stroke="{LINE1}"/>')
        if title:
            self.text(32, 44, title, 20, INK1, 600)
        if sub:
            self.text(32, 68, sub, 13.5, INK2)

    def save(self, name):
        body = "\n".join(self.parts)
        visible = re.sub(r"<[^>]+>", "", body)
        css = font_css(visible + self.title)
        svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {self.w} {self.h}" width="{self.w}" height="{self.h}" '
               f'role="img" aria-label="{esc(self.title)}"><title>{esc(self.title)}</title>'
               f'<style>{css}.s{{font-family:{SANS}}}.m{{font-family:{MONO};font-feature-settings:"tnum"}}</style>\n'
               f'{body}\n</svg>\n')
        (OUT / name).write_text(svg)
        print(f"{name}: {len(svg)//1024} KB")


def arrow(svg, x1, y1, x2, y2, color=LINE2, sw=1.5, dashed=False, curve=0):
    """A line with a small open arrowhead at the end."""
    dash = 'stroke-dasharray="4 4"' if dashed else ""
    if curve:
        mx = (x1 + x2) / 2
        svg.path(f"M{x1},{y1} C{mx},{y1} {mx},{y2} {x2},{y2}", color, sw, extra=dash)
        ang = 0
    else:
        svg.path(f"M{x1},{y1} L{x2},{y2}", color, sw, extra=dash)
        ang = math.atan2(y2 - y1, x2 - x1)
    a1, a2 = ang + 2.6, ang - 2.6
    svg.path(f"M{x2+7*math.cos(a1):.1f},{y2+7*math.sin(a1):.1f} L{x2},{y2} L{x2+7*math.cos(a2):.1f},{y2+7*math.sin(a2):.1f}", color, sw)


def head(svg, x, y, ang, color=LINE2, sw=1.5):
    a1, a2 = ang + 2.6, ang - 2.6
    svg.path(f"M{x+7*math.cos(a1):.1f},{y+7*math.sin(a1):.1f} L{x},{y} L{x+7*math.cos(a2):.1f},{y+7*math.sin(a2):.1f}", color, sw)


def walk(n, seed, start=100, vol=1.6, drift=0.05):
    rnd = random.Random(seed)
    bars, p = [], start
    for _ in range(n):
        o = p
        c = o + rnd.gauss(drift, vol)
        h = max(o, c) + abs(rnd.gauss(0, vol * 0.6))
        l = min(o, c) - abs(rnd.gauss(0, vol * 0.6))
        bars.append((o, h, l, c))
        p = c
    return bars


def sma(vals, n):
    out = []
    for i in range(len(vals)):
        w = vals[max(0, i - n + 1): i + 1]
        out.append(sum(w) / len(w))
    return out


def candles(svg, bars, x, y, w, h, lo=None, hi=None, body=0.62):
    lo = lo if lo is not None else min(b[2] for b in bars)
    hi = hi if hi is not None else max(b[1] for b in bars)
    step = w / len(bars)
    Y = lambda v: y + h - (v - lo) / (hi - lo) * h
    for i, (o, hh, l, c) in enumerate(bars):
        cx = x + step * (i + 0.5)
        col = UP if c >= o else DOWN
        svg.line(cx, Y(hh), cx, Y(l), col, 1)
        top, bot = Y(max(o, c)), Y(min(o, c))
        svg.rect(cx - step * body / 2, top, step * body, max(1.2, bot - top), col, 1)
    return Y, step


def polyline(svg, xs, ys, color, sw=1.6, extra=""):
    d = "M" + " L".join(f"{a:.1f},{b:.1f}" for a, b in zip(xs, ys))
    svg.path(d, color, sw, extra=extra)


# ---------------------------------------------------------------- banner
def banner():
    v = Svg(1280, 440, "Sontara: a market terminal for the desktop and the terminal")
    v.add(f'<defs><linearGradient id="fade" x1="0" x2="1"><stop offset="0" stop-color="{BG0}"/>'
          f'<stop offset=".5" stop-color="{BG0}" stop-opacity=".95"/><stop offset=".85" stop-color="{BG0}" stop-opacity="0"/></linearGradient>'
          f'<linearGradient id="vol" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="{SIGNAL}" stop-opacity=".22"/>'
          f'<stop offset="1" stop-color="{SIGNAL}" stop-opacity="0"/></linearGradient></defs>')
    # Chart on the right half.
    bars = walk(96, 7, 180, 2.2, 0.32)
    x0, y0, w, h = 430, 58, 740, 300
    for i in range(6):
        yy = y0 + i * h / 5
        v.line(x0, yy, x0 + w, yy, LINE1, 1)
    closes = [b[3] for b in bars]
    lo, hi = min(b[2] for b in bars) - 4, max(b[1] for b in bars) + 4
    Y, step = candles(v, bars, x0, y0, w, h, lo, hi)
    xs = [x0 + step * (i + 0.5) for i in range(len(bars))]
    polyline(v, xs, [Y(p) for p in sma(closes, 20)], S[0], 1.8)
    polyline(v, xs, [Y(p) for p in sma(closes, 50)], S[1], 1.8)
    # A Darvas box.
    a, b = 52, 70
    top, bot = max(x[1] for x in bars[a:b]), min(x[2] for x in bars[a:b])
    v.rect(xs[a] - step / 2, Y(top), step * (b - a), Y(bot) - Y(top), SIGNAL, 2, SIGNAL, 1,
           'fill-opacity=".08" stroke-dasharray="4 3" stroke-opacity=".8"')
    v.text(xs[a] - step / 2 + 6, Y(top) - 8, "DARVAS BOX", 10.5, SIGNAL, 600, True, extra='letter-spacing="1"')
    last = closes[-1]
    v.rect(x0 + w - 6, Y(last) - 11, 72, 22, UP, 4)
    v.text(x0 + w + 30, Y(last) + 4.5, f"{last:.2f}", 12, BG0, 700, True, "middle")
    v.line(x0, Y(last), x0 + w - 6, Y(last), UP, 1, 'stroke-dasharray="2 4" stroke-opacity=".6"')
    v.add(f'<rect x="0" y="0" width="1000" height="440" fill="url(#fade)"/>')
    # Lockup.
    v.mark(64, 96, 64, INK1)
    v.add(f'<path transform="translate(146 148) scale(2.05)" d="{wordmark_path()}" fill="{INK1}"/>')
    v.text(66, 222, "A market terminal you can read at a glance.", 26, INK1, 500)
    v.text(66, 256, "Live prices, charts, order books, company numbers, supply chains", 16.5, INK2)
    v.text(66, 280, "and oil stocks. One Rust core, two apps: a desktop window and a terminal.", 16.5, INK2)
    # Quote strip.
    quotes = [("AAPL", "231.42", "+0.84%", UP), ("NVDA", "181.20", "+2.31%", UP), ("TSLA", "402.55", "-3.12%", DOWN),
              ("BTC", "96,420", "+0.18%", UP), ("CL1", "71.84", "+1.80%", UP)]
    x = 66
    for t, p, c, col in quotes:
        v.text(x, 340, t, 13, INK1, 600, True)
        v.text(x, 360, p, 13, INK2, 400, True)
        v.text(x + 64, 360, c, 13, col, 500, True)
        x += 150
    v.line(66, 384, 820, 384, LINE1)
    v.text(66, 410, "RUST · TAURI · RATATUI · WINDOWS · MACOS · LINUX", 11.5, INK3, 600, True, extra='letter-spacing="1.6"')
    v.frame()
    v.save("banner.svg")


# ------------------------------------------------------- two apps, one core
def architecture():
    v = Svg(1280, 520, "How Sontara fits together: live sources, one shared core, two apps")
    v.frame("Two apps, one core", "Every feed, study and data model lives in sontara-core. The apps only draw.")
    # Sources column.
    groups = [("Stocks", ["Alpaca", "Finnhub", "Yahoo"]), ("Crypto", ["Binance", "Coinbase", "+ 8 exchanges"]),
              ("Filings & macro", ["SEC EDGAR", "FRED"]), ("Oil", ["EuroOilWatch", "World Oil Monitor"])]
    y = 106
    src_mid = []
    for g, items in groups:
        hgt = 30 + 24 * len(items)
        v.rect(32, y, 250, hgt, BG1, 10, LINE1)
        v.text(48, y + 22, g.upper(), 10.5, INK3, 600, True, extra='letter-spacing="1.2"')
        for i, it in enumerate(items):
            v.add(f'<circle cx="54" cy="{y + 44 + 24*i - 4}" r="3.5" fill="{UP if i == 0 else LINE2}"/>')
            v.text(66, y + 44 + 24 * i, it, 14, INK1 if i == 0 else INK2)
        src_mid.append(y + hgt / 2)
        y += hgt + 12
    # Core.
    cx, cy, cw, ch = 400, 120, 400, 360
    v.rect(cx, cy, cw, ch, BG1, 14, SIGNAL, 1.2)
    v.mark(cx + 22, cy + 20, 26, SIGNAL)
    v.text(cx + 58, cy + 40, "sontara-core", 18, INK1, 600, True)
    v.text(cx + 22, cy + 66, "crates/core · shared by both apps", 12.5, INK2)
    mods = [("Hub", "starts the feeds, falls back by itself"), ("studies", "Darvas, 50/200, RSI, Bollinger"),
            ("financials", "SEC company facts, outlook"), ("supply", "curated map + 10-K quotes"),
            ("oil", "stocks, reserves, tanks"), ("config · secrets", "config.toml, system keyring"),
            ("portfolio", "holdings, cost, P/L")]
    for i, (m, d) in enumerate(mods):
        yy = cy + 98 + i * 36
        v.rect(cx + 18, yy - 18, cw - 36, 30, BG2, 7)
        v.text(cx + 32, yy + 2, m, 13, SIGNAL, 600, True)
        v.text(cx + 170, yy + 2, d, 13, INK2)
    for m in src_mid:
        arrow(v, 284, m, cx - 4, cy + ch / 2, LINE2, 1.3, curve=1)
    # Apps.
    apps = [("Desktop app", "desktop/ · Tauri 2", ["Real window, mouse everywhere", "Glass dock, Ctrl K command bar",
                                                    "Pop any panel into its own window", "WebView2 · WebKitGTK"], 120),
            ("Terminal app", "src/ · ratatui + crossterm", ["Plain-word commands, F1–F7 views", "Pixel charts in WezTerm (Kitty)",
                                                         "Text fallback in any terminal", "Kiosk mode for the device"], 310)]
    for name, sub, feats, ay in apps:
        ax = 920
        v.rect(ax, ay, 328, 170, BG1, 14, LINE2)
        v.text(ax + 20, ay + 34, name, 18, INK1, 600)
        v.text(ax + 20, ay + 56, sub, 12.5, INK3, 400, True)
        for i, f in enumerate(feats):
            v.text(ax + 20, ay + 88 + i * 22, "›", 14, SIGNAL, 600)
            v.text(ax + 36, ay + 88 + i * 22, f, 13.5, INK2)
        arrow(v, cx + cw + 4, cy + ch / 2, ax - 4, ay + 85, SIGNAL, 1.5, curve=1)
    v.text(cx + cw + 60, cy + ch / 2 + 26, "updates", 11.5, INK3, 500, True, "middle")
    v.save("architecture.svg")


# -------------------------------------------------------- source fallbacks
def sources():
    rows = [("US stock prices", [("Alpaca", "stream · keys"), ("Finnhub", "stream · key"), ("Yahoo", "every 15 s · no key")]),
            ("Crypto prices", [("Binance", "stream"), ("Coinbase", "stream")]),
            ("Crypto order book", [("Binance", "20 levels"), ("Coinbase", "full book"), ("Any of 10", "or all merged", "or pick")]),
            ("Stock order book", [("Alpaca", "IEX bid/ask"), ("Finnhub", "trades only")]),
            ("Charts", [("Alpaca / Binance", "bars"), ("Yahoo", "history")]),
            ("News", [("Finnhub", "key"), ("Alpaca", "keys"), ("Yahoo", "no key")]),
            ("Company numbers", [("SEC EDGAR", "filings · free"), ("Finnhub", "estimates, ratings")]),
            ("Top movers", [("Alpaca screener", "keys"), ("Your watchlist", "ranked by move")])]
    rh = 54
    v = Svg(1280, 110 + rh * len(rows), "Where prices come from, and what takes over when a source fails")
    v.frame("Where the data comes from", "Left to right in the order they are tried. If one fails, the next takes over by itself.")
    for r, (label, chain) in enumerate(rows):
        y = 100 + r * rh
        if r % 2 == 0:
            v.rect(20, y - 4, 1240, rh, BG1, 8)
        v.text(40, y + 28, label, 15, INK1, 500)
        x = 290
        for i, item in enumerate(chain):
            name, note = item[0], item[1]
            w = 250
            v.rect(x, y + 6, w, 38, BG2 if i else "#141a33", 8, SIGNAL if i == 0 else LINE2, 1)
            v.text(x + 16, y + 30, name, 14, INK1, 600 if i == 0 else 500)
            v.text(x + w - 14, y + 30, note, 12, INK3, 400, True, "end")
            if i < len(chain) - 1:
                link = chain[i + 1][2] if len(chain[i + 1]) > 2 else "fails"
                arrow(v, x + w + 8, y + 25, x + w + 62, y + 25, LINE2, 1.4, dashed=True)
                v.text(x + w + 35, y + 16, link, 10, INK3, 500, True, "middle")
            x += w + 70
    v.save("sources.svg")


# ------------------------------------------------------------ frameworks
def frameworks():
    v = Svg(1280, 640, "Investing frameworks drawn on the chart: Darvas boxes, 50/200 averages, RSI 14, Bollinger bands")
    v.frame("Investing frameworks, in plain words", "Each one is drawn on the chart and read out under Key stats. Reading aids, not advice.")
    cells = [(32, 96), (656, 96), (32, 368), (656, 368)]
    W, H = 592, 248

    def panel(x, y, title, verdict, vcol):
        v.rect(x, y, W, H, BG1, 12, LINE1)
        v.text(x + 20, y + 30, title, 15, INK1, 600)
        v.text(x + W - 20, y + 30, verdict, 13, vcol, 600, True, "end")

    # Darvas.
    x, y = cells[0]
    panel(x, y, "Darvas box", "breakout · confirmed", UP)
    rnd = random.Random(3)
    bars = walk(26, 11, 100, 1.0, 0.25)
    flat = []
    p = bars[-1][3]
    for i in range(22):
        o = p
        c = 104 + 3.2 * math.sin(i * 0.9) + rnd.gauss(0, 0.6)
        flat.append((o, max(o, c) + 0.6, min(o, c) - 0.6, c))
        p = c
    brk = [(p, p + 2.5, p - 0.3, p + 2.2), (p + 2.2, p + 5, p + 1.8, p + 4.6), (p + 4.6, p + 6.4, p + 3.9, p + 5.9),
           (p + 5.9, p + 7, p + 5.1, p + 6.6)]
    allb = bars + flat + brk
    Yd, st = candles(v, allb, x + 20, y + 50, W - 40, 150)
    top = max(b[1] for b in flat)
    bot = min(b[2] for b in flat)
    bx = x + 20 + st * len(bars)
    v.rect(bx, Yd(top), st * len(flat), Yd(bot) - Yd(top), SIGNAL, 2, SIGNAL, 1, 'fill-opacity=".09" stroke-dasharray="4 3"')
    # Volume.
    for i in range(len(allb)):
        hh = 10 + rnd.random() * 10 + (24 if i >= len(bars) + len(flat) else 0)
        col = UP if allb[i][3] >= allb[i][0] else DOWN
        v.rect(x + 20 + st * i + st * 0.2, y + H - 18 - hh, st * 0.6, hh, col, 1, extra='fill-opacity=".45"')
    v.text(bx + st * len(flat) - 8, y + H - 5, "1.5× volume on the break", 10.5, UP, 600, True, "end")

    # 50/200.
    x, y = cells[1]
    panel(x, y, "Trend · 50 and 200-day averages", "golden cross", UP)
    pts = 140
    xs = [x + 20 + (W - 40) * i / (pts - 1) for i in range(pts)]
    price = [100 - 14 * math.sin(i / 40) + 0.06 * i * i / 10 + random.Random(i).gauss(0, 1.1) for i in range(pts)]
    m50 = [p + 0 for p in sma(price, 25)]
    m200 = [101 + 0.05 * i for i in range(pts)]
    lo, hi = min(price + m50) - 2, max(price + m50) + 2
    Y = lambda p: y + 50 + 170 - (p - lo) / (hi - lo) * 170
    polyline(v, xs, [Y(p) for p in price], INK3, 1.2)
    polyline(v, xs, [Y(p) for p in m50], S[0], 2.2)
    polyline(v, xs, [Y(p) for p in m200], S[1], 2.2)
    cross = next(i for i in range(60, pts) if m50[i] > m200[i] and m50[i - 1] <= m200[i - 1])
    v.add(f'<circle cx="{xs[cross]:.1f}" cy="{Y(m50[cross]):.1f}" r="7" fill="none" stroke="{UP}" stroke-width="2"/>')
    v.text(xs[cross] + 12, Y(m50[cross]) + 26, "50 crosses above 200", 11.5, UP, 600, True)
    v.text(x + 20, y + H - 16, "— 50-day", 12, S[0], 600, True)
    v.text(x + 110, y + H - 16, "— 200-day", 12, S[1], 600, True)

    # RSI.
    x, y = cells[2]
    panel(x, y, "RSI 14 · momentum from 0 to 100", "58 · neutral", INK2)
    gx, gw, gy, gh = x + 50, W - 70, y + 52, 160
    Yr = lambda r: gy + gh - r / 100 * gh
    v.rect(gx, Yr(100), gw, Yr(70) - Yr(100), DOWN, 0, extra='fill-opacity=".08"')
    v.rect(gx, Yr(30), gw, Yr(0) - Yr(30), UP, 0, extra='fill-opacity=".08"')
    for lv, lab in ((70, "70 overbought"), (30, "30 oversold")):
        v.line(gx, Yr(lv), gx + gw, Yr(lv), LINE2, 1, 'stroke-dasharray="3 4"')
        v.text(gx - 8, Yr(lv) + 4, str(lv), 11, INK3, 400, True, "end")
    v.text(gx + gw - 4, Yr(70) - 6, "overbought", 11, DOWN, 500, True, "end")
    v.text(gx + gw - 4, Yr(30) + 16, "oversold", 11, UP, 500, True, "end")
    n = 120
    rs = [50 + 26 * math.sin(i / 9) + 9 * math.sin(i / 3.3) for i in range(n)]
    rs[-1] = 58
    xs = [gx + gw * i / (n - 1) for i in range(n)]
    polyline(v, xs, [Yr(r) for r in rs], S[2], 1.8)

    # Bollinger.
    x, y = cells[3]
    panel(x, y, "Bollinger bands · the normal range", "squeeze", WARN)
    n = 130
    rnd = random.Random(5)
    mid, wid, pr = [], [], []
    p = 100
    for i in range(n):
        squeeze = 0.35 if 60 < i < 95 else 1.0
        p += rnd.gauss(0.03, 1.0 * squeeze) + (0.45 if i >= 95 else 0)
        pr.append(p)
    m = sma(pr, 14)
    sd = []
    for i in range(n):
        w_ = pr[max(0, i - 13): i + 1]
        mu = sum(w_) / len(w_)
        sd.append(math.sqrt(sum((q - mu) ** 2 for q in w_) / len(w_)) + 0.4)
    up_ = [a + 2 * b for a, b in zip(m, sd)]
    dn_ = [a - 2 * b for a, b in zip(m, sd)]
    lo, hi = min(dn_) - 1, max(up_) + 1
    Y = lambda q: y + 50 + 170 - (q - lo) / (hi - lo) * 170
    xs = [x + 20 + (W - 40) * i / (n - 1) for i in range(n)]
    band = "M" + " L".join(f"{a:.1f},{Y(b):.1f}" for a, b in zip(xs, up_)) + " L" + \
           " L".join(f"{a:.1f},{Y(b):.1f}" for a, b in zip(reversed(xs), reversed(dn_))) + "Z"
    v.add(f'<path d="{band}" fill="{S[0]}" fill-opacity=".12"/>')
    polyline(v, xs, [Y(q) for q in up_], S[0], 1.2, 'stroke-opacity=".7"')
    polyline(v, xs, [Y(q) for q in dn_], S[0], 1.2, 'stroke-opacity=".7"')
    polyline(v, xs, [Y(q) for q in m], S[0], 1, 'stroke-dasharray="3 3"')
    polyline(v, xs, [Y(q) for q in pr], INK1, 1.5)
    v.text(xs[64], Y(up_[78]) - 14, "narrow bands: a squeeze", 11.5, WARN, 600, True)
    v.save("frameworks.svg")


# ------------------------------------------------------------ order book
def orderbook():
    v = Svg(1280, 520, "How to read the order book: asks above, bids below, the spread between, trades on the right")
    v.frame("Reading the order book", "Who wants to buy and sell right now, ten times a second.")
    x, y = 32, 96
    v.rect(x, y, 700, 396, BG1, 12, LINE1)
    asks = [(96422.20, 0.10), (96421.70, 12.5), (96421.20, 1.9), (96420.70, 1.0), (96420.20, 0.10)]
    bids = [(96420.10, 0.20), (96419.60, 0.90), (96419.10, 1.6), (96418.60, 2.3), (96418.10, 3.0)]
    mx = 12.5
    v.text(x + 24, y + 30, "Price", 12, INK3, 500, True)
    v.text(x + 200, y + 30, "Size", 12, INK3, 500, True, "end")
    rows = [(p, s, DOWN) for p, s in asks] + [None] + [(p, s, UP) for p, s in bids]
    for i, r in enumerate(rows):
        yy = y + 62 + i * 29
        if r is None:
            v.line(x + 24, yy - 5, x + 676, yy - 5, LINE2, 1, 'stroke-dasharray="3 4"')
            v.rect(x + 280, yy - 19, 150, 24, BG0, 6)
            v.text(x + 355, yy - 2, "spread 0.10", 12.5, SIGNAL, 600, True, "middle")
            continue
        p, s, col = r
        bw = 400 * s / mx
        v.rect(x + 230, yy - 15, max(3, bw), 18, col, 3, extra='fill-opacity=".38"')
        v.text(x + 24, yy, f"{p:,.2f}", 14, col, 500, True)
        v.text(x + 200, yy, f"{s:.4f}", 14, INK1, 400, True, "end")
    v.text(x + 24, y + 380, "Buyers 57%", 12.5, UP, 600, True)
    v.text(x + 676, y + 380, "43% Sellers", 12.5, DOWN, 600, True, "end")
    v.rect(x + 120, y + 371, 456 * 0.57, 6, UP, 3)
    v.rect(x + 120 + 456 * 0.57 + 4, y + 371, 456 * 0.43 - 4, 6, DOWN, 3)
    # Callouts.
    notes = [(y + 56, "Asks", "Sellers, cheapest at the bottom, shown in red."),
             (y + 115, "A wall", "A big level stands out as a long bar."),
             (y + 206, "Spread", "The gap between the best ask and best bid."),
             (y + 270, "Bids", "Buyers, highest at the top, shown in green."),
             (y + 376, "Pressure", "Who started the last few hundred trades.")]
    for ny, t, d in notes:
        arrow(v, 800, ny, 740 if t != "A wall" else 672, ny, LINE2, 1.2)
        v.text(816, ny - 4, t, 15, INK1, 600)
        v.text(816, ny + 16, d, 13, INK2)
    v.text(816, y + 322, "▲ buyer paid the ask   ▼ seller hit the bid   ◆ 4× usual size", 12.5, INK3, 400, True)
    v.save("orderbook.svg")


# ------------------------------------------------------------- exchanges
def exchanges():
    data = [("Binance", 20, "10× a second"), ("Coinbase", 1000, "full book, every 50 ms"), ("Kraken", 25, "live changes"),
            ("OKX", 400, "live changes"), ("Bybit", 50, "live changes"), ("KuCoin", 50, "10× a second"),
            ("Gate.io", 20, "10× a second"), ("Bitget", 15, "live"), ("Crypto.com", 50, "live changes"),
            ("MEXC", 20, "about once a second")]
    rh = 36
    v = Svg(1280, 150 + rh * len(data), "Book depth per crypto exchange, levels a side on a log scale")
    v.frame("Ten exchanges, one ladder", "Levels a side each exchange sends for free (log scale). book BTC all merges them into one book.")
    x0, x1 = 200, 900
    L = lambda n: x0 + (x1 - x0) * math.log10(n) / 3
    for t in (10, 100, 1000):
        v.line(L(t), 92, L(t), 104 + rh * len(data), LINE1, 1, 'stroke-dasharray="2 4"')
        v.text(L(t), 120 + rh * len(data), str(t) if t < 1000 else "full", 11.5, INK3, 400, True, "middle")
    for i, (n, lv, how) in enumerate(data):
        y = 104 + i * rh
        v.text(x0 - 20, y + 18, n, 14.5, INK1, 500, anchor="end")
        v.rect(x0, y + 5, L(lv) - x0, 18, SEQ[4] if lv >= 1000 else SIGNAL, 4, extra='fill-opacity=".9"')
        v.text(L(lv) + 10, y + 19, "full" if lv >= 1000 else f"{lv}", 13, INK1, 600, True)
        v.text(1248, y + 19, how, 12.5, INK2, 400, True, "end")
    v.save("exchanges.svg")


# ---------------------------------------------------------- supply chain
def supply():
    v = Svg(1280, 400, "A supply chain followed five steps: an AI lab, its cloud, NVIDIA, TSMC, ASML, Zeiss")
    v.frame("Follow the supply chain", "Enter follows a link; Space shows the whole tree. Every link says how sure it is and where it comes from.")
    chain = [("AI lab", "Anthropic", "private"), ("Cloud", "Amazon (AWS)", "AMZN"), ("Chips", "NVIDIA", "NVDA"),
             ("Foundry", "TSMC", "TSM"), ("Lithography", "ASML", "ASML"), ("Optics", "Zeiss", "private")]
    marks = [("◐", "announced", "compute deal"), ("●", "filed", "GPU servers"), ("●", "filed", "wafers"),
             ("●", "filed", "EUV scanners"), ("○", "reported", "mirrors, lenses")]
    w, gap = 168, 41
    x = 32
    for i, (kind, name, tick) in enumerate(chain):
        y = 118
        hi = name == "NVIDIA"
        v.rect(x, y, w, 96, "#141a33" if hi else BG1, 12, SIGNAL if hi else LINE2, 1.2)
        v.text(x + 16, y + 26, kind.upper(), 10.5, INK3, 600, True, extra='letter-spacing="1.2"')
        v.text(x + 16, y + 54, name, 17, INK1, 600)
        v.text(x + 16, y + 78, tick, 12.5, SIGNAL if tick != "private" else INK3, 500, True)
        if i < len(marks):
            m, how, what = marks[i]
            ax = x + w + 4
            arrow(v, x + w + gap - 4, y + 48, ax, y + 48, LINE2, 1.4)
            v.text(x + w + gap / 2, y + 40, m, 14, INK1, 500, True, "middle")
        x += w + gap
    # Legend.
    leg = [("●", "filed", "in a 10-K, 20-F, S-1 or 8-K"), ("◐", "announced", "by the companies"),
           ("◆", "10-K quote", "found in the annual report, quoted"), ("○", "reported", "press, not confirmed"),
           ("◌", "inferred", "how the industry works"), ("◇", "Finnhub", "automatic lists, paid")]
    for i, (m, t, d) in enumerate(leg):
        lx, ly = 32 + (i % 3) * 410, 270 + (i // 3) * 46
        v.text(lx + 8, ly, m, 18, SIGNAL, 500, True, "middle")
        v.text(lx + 28, ly, t, 14.5, INK1, 600)
        v.text(lx + 28 + len(t) * 8.2 + 10, ly, d, 13, INK2)
    lx = 32
    for k, t in ((3, "critical"), (2, "major"), (1, "minor")):
        for j in range(3):
            v.rect(lx + j * 11, 366, 9, 9, SIGNAL if j < k else LINE2, 2)
        v.text(lx + 40, 375, t, 12.5, INK2, 400, True)
        lx += 130
    v.text(lx + 10, 375, "how much each link matters", 12.5, INK3)
    v.save("supply.svg")


# ------------------------------------------------------------------- oil
def oil():
    data = [("GB", 25), ("HR", 34), ("LU", 44), ("LV", 47), ("BG", 58), ("IE", 65), ("IT", 71), ("RO", 74), ("BE", 78),
            ("PL", 81), ("PT", 84), ("NL", 88), ("FR", 92), ("ES", 95), ("HU", 97), ("DE", 98), ("AT", 101),
            ("CZ", 104), ("SE", 112), ("EE", 120), ("FI", 140)]
    v = Svg(1280, 420, "Days of fuel in stock per European country, drawn as tanks against the 90-day line")
    v.frame("Oil stocks as tanks", "Days of fuel each country holds, against the EU's 90-day minimum. Sample figures for the picture.")
    lvl = lambda d: DOWN if d < 60 else (S[1] if d < 75 else (WARN if d < 90 else UP))
    n = len(data)
    tw, gap = 44, (1216 - 44 * n) / (n - 1)
    base, full, cap = 350, 220, 150
    v.add(f'<defs><linearGradient id="glass" x1="0" x2="1"><stop offset="0" stop-color="#fff" stop-opacity=".06"/>'
          f'<stop offset=".5" stop-color="#fff" stop-opacity="0"/><stop offset="1" stop-color="#000" stop-opacity=".25"/></linearGradient></defs>')
    yline = base - full * 90 / cap
    for i, (c, d) in enumerate(data):
        x = 32 + i * (tw + gap)
        top = base - full
        col = lvl(d)
        v.rect(x, top, tw, full, BG2, 0)
        v.add(f'<ellipse cx="{x+tw/2}" cy="{top}" rx="{tw/2}" ry="6" fill="{BG3}" stroke="{LINE2}"/>')
        fy = base - full * min(d, cap) / cap
        v.rect(x, fy, tw, base - fy, col, 0, extra='fill-opacity=".85"')
        v.add(f'<rect x="{x}" y="{fy}" width="{tw}" height="{base-fy}" fill="url(#glass)"/>')
        v.add(f'<ellipse cx="{x+tw/2}" cy="{fy}" rx="{tw/2}" ry="6" fill="{col}"/>')
        v.add(f'<ellipse cx="{x+tw/2}" cy="{fy}" rx="{tw/2}" ry="6" fill="#fff" fill-opacity=".18"/>')
        v.add(f'<ellipse cx="{x+tw/2}" cy="{base}" rx="{tw/2}" ry="6" fill="{col}"/>')
        v.text(x + tw / 2, base + 30, c, 12.5, INK1, 600, True, "middle")
        v.text(x + tw / 2, base + 48, f"{d}d", 12, col, 500, True, "middle")
    v.line(24, yline, 1256, yline, INK1, 1, 'stroke-dasharray="5 5" stroke-opacity=".55"')
    v.rect(36, yline - 24, 70, 18, BG0, 4)
    v.text(40, yline - 10, "90 days", 11.5, INK1, 600, True)
    legend = [("critical", DOWN), ("warning", S[1]), ("watch", WARN), ("safe", UP)]
    for i, (t, c) in enumerate(legend):
        v.add(f'<circle cx="{900 + i*92}" cy="{40}" r="5" fill="{c}"/>')
        v.text(910 + i * 92, 44.5, t, 12.5, INK2)
    v.save("oil.svg")


# ------------------------------------------------------------- event loop
def event_loop():
    v = Svg(1280, 330, "The terminal app's loop: events change state, drawing reads it, feeds send updates over a channel")
    v.frame("How a frame happens", "State in one place, events that change it, drawing that only reads it. The network never blocks the screen.")
    boxes = [(60, "Events", "key, mouse, paste", "App::on_key · on_mouse"),
             (420, "State", "one App struct", "app.rs"),
             (780, "Draw", "paints the whole screen", "ui::draw · ~4× a second")]
    for x, t, d, code in boxes:
        v.rect(x, 110, 300, 110, BG1, 12, SIGNAL if t == "State" else LINE2, 1.2)
        v.text(x + 22, 146, t, 19, INK1, 600)
        v.text(x + 22, 172, d, 13.5, INK2)
        v.text(x + 22, 200, code, 12.5, SIGNAL, 500, True)
    arrow(v, 364, 165, 414, 165, SIGNAL, 1.6)
    arrow(v, 724, 165, 774, 165, SIGNAL, 1.6)
    v.path("M930,226 C930,300 220,300 210,232", LINE2, 1.4, extra='stroke-dasharray="4 4"')
    head(v, 210, 232, math.atan2(232 - 300, 210 - 220), LINE2, 1.4)
    v.text(570, 300, "next frame", 11.5, INK3, 500, True, "middle")
    v.rect(1110, 110, 140, 110, BG2, 12, LINE1)
    v.text(1180, 146, "Hub", 16, INK1, 600, anchor="middle")
    v.text(1180, 170, "background", 12, INK2, anchor="middle")
    v.text(1180, 188, "thread", 12, INK2, anchor="middle")
    v.path("M1110,130 C1000,70 660,70 600,104", UP, 1.4, extra='stroke-dasharray="4 4"')
    head(v, 600, 104, math.atan2(104 - 70, 600 - 660), UP, 1.4)
    v.text(860, 72, "Update messages over a channel", 12, UP, 500, True, "middle")
    v.save("event-loop.svg")


def logos(kit=None):
    """Copies the brand lockup from the brand kit, stripped of editor metadata
    (`python3 tools/readme_art.py path/to/Logo`); logo-*.svg are committed."""
    if kit is None:
        return
    kit = Path(kit)
    for tone in ("chalk", "ink"):
        src = kit / f"sontara-lockup-{tone}.svg"
        if not src.exists():
            continue
        s = src.read_text()
        s = re.sub(r"<metadata>.*?</metadata>", "", s, flags=re.S)
        s = s.replace(' xmlns:c2pa="http://c2pa.org/manifest"', "")
        s = re.sub(r"(\d+\.\d{3})\d+", r"\1", s)
        (OUT / f"logo-{tone}.svg").write_text(s)


if __name__ == "__main__":
    OUT.mkdir(parents=True, exist_ok=True)
    import sys
    logos(sys.argv[1] if len(sys.argv) > 1 else None)
    banner()
    architecture()
    sources()
    frameworks()
    orderbook()
    exchanges()
    supply()
    oil()
    event_loop()
