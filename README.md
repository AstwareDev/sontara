<p align="center">
  <img src="docs/readme/banner.svg" alt="Sontara: a market terminal you can read at a glance" width="100%">
</p>

<p align="center">
  <a href="https://github.com/AstwareDev/sontara/releases/latest"><b>Download</b></a> ·
  <a href="#the-desktop-app"><b>Desktop app</b></a> ·
  <a href="#using-it"><b>Terminal app</b></a> ·
  <a href="#how-the-code-is-organised"><b>How it works</b></a> ·
  <a href="#roadmap"><b>Roadmap</b></a>
</p>

A friendly, full-screen market terminal for Windows, macOS and Linux, written in Rust.
It aims to have the power and the keyboard-driven feel of a professional market
terminal without the learning curve: commands are plain words, the keys that work
right now are always shown at the bottom, and the mouse works too.

> **Status:** early. Prices, charts, key stats, news and movers are all
> **live**. Ready-made downloads for Windows, macOS and Linux are on the
> [releases page](https://github.com/AstwareDev/sontara/releases/latest).

## Two apps

### On the desktop

A normal window with real charts, the mouse everywhere, panels you can resize, a
glass dock for the views, and any panel in a window of its own. See
[The desktop app](#the-desktop-app).

<p align="center">
  <img src="docs/readme/screens/desktop-dashboard.webp" alt="The Sontara desktop app: watchlist, candlestick chart with Darvas boxes and the Graham value, order book, trades, key stats, news and movers" width="100%">
</p>

<table>
  <tr>
    <td width="50%"><img src="docs/readme/screens/desktop-chart.webp" alt="Desktop app, the chart view"><br><sub><b>Chart</b> · candles, 50/200 averages, Darvas boxes, Graham value</sub></td>
    <td width="50%"><img src="docs/readme/screens/desktop-company.webp" alt="Desktop app, the company view"><br><sub><b>Company</b> · sales and profit by quarter, margins, how sales split</sub></td>
  </tr>
  <tr>
    <td colspan="2"><img src="docs/readme/screens/desktop-oil.webp" alt="Desktop app, oil stocks in Europe as a map and tanks"><br><sub><b>Energy</b> · days of fuel each European country holds, as a map and a row of tanks</sub></td>
  </tr>
</table>

### In the terminal

Everything in a terminal (`src/`), driven by plain-word commands. In WezTerm the
charts, maps and tanks are drawn as real pictures; in any other terminal they fall
back to thin strokes and Braille.

<p align="center">
  <img src="docs/readme/screens/terminal-dashboard.webp" alt="The Sontara terminal app in WezTerm: watchlist, pixel candlestick chart, order book and time and sales, signals and movers" width="100%">
</p>

<table>
  <tr>
    <td width="50%"><img src="docs/readme/screens/terminal-company.webp" alt="Terminal app, the company view"><br><sub><b>company EXR</b> · a sample company, drawn as pictures</sub></td>
    <td width="50%"><img src="docs/readme/screens/terminal-oil.webp" alt="Terminal app, the oil map and tanks"><br><sub><b>oil</b> · Europe's fuel stocks, map and tanks</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/readme/screens/terminal-order-book.webp" alt="Terminal app, every exchange merged into one order book"><br><sub><b>book BTC all</b> · ten exchanges merged into one ladder</sub></td>
    <td width="50%"><img src="docs/readme/screens/terminal-supply.webp" alt="Terminal app, TSMC's supply chain map"><br><sub><b>supply TSM</b> · who a company depends on, and who depends on it</sub></td>
  </tr>
</table>

Both are built on the same data code:

<p align="center">
  <img src="docs/readme/architecture.svg" alt="Diagram: live sources feed sontara-core, which both the desktop app and the terminal app use" width="100%">
</p>

## Where the data comes from

<p align="center">
  <img src="docs/readme/sources.svg" alt="Diagram: for each kind of data, the sources Sontara tries in order, and which takes over when one fails" width="100%">
</p>

If a source fails, the next one takes over by itself and the bottom right
corner shows which one is active.

<details>
<summary>The same, as a table</summary>

| Prices | 1st | 2nd | 3rd |
| --- | --- | --- | --- |
| US stocks | Alpaca stream (needs free keys) | Finnhub stream (needs a free key) | Yahoo, every 15 seconds (no key) |
| Crypto | Binance stream | Coinbase stream | |
| Order book, crypto (20 levels a side + every trade) | Binance stream | Coinbase stream | or any one exchange, or all ten merged (`book BTC okx`, `book BTC all`) |
| Price comparison, crypto (`exchanges BTC`) | Binance, Coinbase, Kraken, OKX, Bybit, KuCoin, Gate.io, Bitget, Crypto.com, MEXC, every 5 seconds | | |
| Order book, stocks (best bid and ask on IEX + every trade) | Alpaca stream (needs keys) | Finnhub (trades only, needs a key) | |
| Charts, stocks | Alpaca bars (needs keys) | Yahoo | |
| Charts, crypto | Binance | Yahoo | |
| News, stocks | Finnhub (needs key) | Alpaca (needs keys) | Yahoo |
| News, crypto | Finnhub (needs key) | Yahoo | |
| Company numbers (P/E, market cap, dividend yield, next earnings, 52-week range) | Finnhub (needs key) | 52-week range from daily prices | |
| Top movers | Alpaca screener and most-active list (needs keys), without warrants, units, rights, stocks under $5 or barely traded ones | Your watchlist, ranked by today's move | |

</details>

## Download and run (no Rust needed)

Grab the file for your computer from the
[latest release](https://github.com/AstwareDev/sontara/releases/latest):

| Computer | File |
| --- | --- |
| Windows (most PCs) | `sontara-x86_64-pc-windows-msvc.zip` |
| Windows on ARM (Snapdragon laptops, Surface Pro X) | `sontara-aarch64-pc-windows-msvc.zip` |
| Mac with Apple Silicon (M1 and newer) | `sontara-aarch64-apple-darwin.tar.gz` |
| Mac with Intel | `sontara-x86_64-apple-darwin.tar.gz` |
| Linux PC (any distribution) | `sontara-x86_64-unknown-linux-musl.tar.gz` |
| Linux on ARM (Raspberry Pi 4/5, other ARM boards) | `sontara-aarch64-unknown-linux-musl.tar.gz` |

Each download is a single program with nothing else to install. The Linux
ones are fully self-contained, so they run on Fedora, Arch, Ubuntu, Debian,
Raspberry Pi OS and the rest alike.

**Mac or Linux, one line** (picks the right file and puts `sontara` in
`~/.local/bin`):

```sh
curl -fsSL https://github.com/AstwareDev/sontara/releases/latest/download/install.sh | sh
```

**Windows:** unzip, move `sontara.exe` to a folder it can stay in (say
`C:\Sontara`) and double-click it (see below). Windows may show "Windows
protected your PC" the first time, because the app is not signed yet: click
**More info**, then **Run anyway**.

**Mac, if you downloaded with a browser:** macOS blocks unsigned apps it
downloaded. Run `xattr -d com.apple.quarantine sontara` in the folder once,
or use the one-line install above, which avoids this.

Works in any modern terminal: GNOME Terminal, Konsole, kitty, Alacritty,
WezTerm, macOS Terminal and Windows Terminal on Windows 11. A window about
**160 columns wide** shows the full layout. Smaller windows still work:
panels fold into tabs.

### Build it yourself

You need Rust (https://rustup.rs). Then:

```sh
git clone https://github.com/AstwareDev/sontara
cd sontara
cargo run --release
```

### Making a release (for maintainers)

On GitHub, open **Releases**, click **Draft a new release**, type a new tag
such as `v0.2.0` under "Choose a tag", and click **Publish release**. About
ten minutes later that release has downloads for all six computers above,
plus `SHA256SUMS.txt` and `install.sh`. Pushing a tag like `v0.2.0` does the
same.

### One click: a Sontara icon that opens WezTerm

Sontara looks best in [WezTerm](https://wezterm.org/install/) (charts are
drawn as real pictures there). You don't need to open WezTerm and type
`sontara` each time:

- **Windows:** install WezTerm (`winget install wez.wezterm`), put
  `sontara.exe` in a folder it can stay in (say `C:\Sontara`), and
  **double-click it once**. It adds a **Sontara** icon to the desktop and the
  Start menu, then opens fullscreen in WezTerm. From then on, use the icon
  (right-click it in the Start menu to pin it to the taskbar).
- **Linux:** run `sontara setup` once. Sontara appears in the app list with
  its own icon. On the Sontara device, `sontara setup --kiosk` also starts it
  at login and restarts it if it ever quits.
- Any system: `sontara setup` does the same as the Windows double-click.
  Run it again if you move `sontara` to another folder.

The icon opens WezTerm with Sontara's own settings
([`device/wezterm.lua`](device/wezterm.lua)), so your normal WezTerm setup
is left alone. **F11** leaves or returns to fullscreen.

## Using it

Just start typing, or press **Ctrl+K**: a search box opens over the screen
with everything in one list: your tabs, your tickers with live prices,
actions (new tab, light theme, chart as a line…) and every command. Arrows
pick, Enter opens, Shift+Enter opens a ticker in a new tab. A ticker such as
`AAPL` opens it; anything else runs as a command.

| Command | Short | What it does |
| --- | --- | --- |
| `AAPL` | | Open a ticker |
| `chart AAPL 1y` | `gp` | Price chart: 1d 5d 1m 6m 1y 5y |
| `news TSLA` | `n` | Headlines for a ticker, or the market |
| `watch add NVDA` | `w` | Add to the watchlist (`watch rm NVDA` removes) |
| `hold add AAPL 10 @ 180` | `pf` | Record a holding (`hold sell AAPL 5 @ 200`, `hold sell AAPL all`, `hold rm AAPL`) |
| `crypto BTC` | `c` | Open a crypto pair |
| `movers` | `mov` | Top gainers and losers |
| `book BTC` | `ob` | Jump to the live order book and trades (under the chart); for crypto add an exchange (`book BTC kraken`), `all` for every exchange merged, or `auto` |
| `exchanges BTC` | `ex` | The coin's price on every exchange side by side, in the order book's place |
| `company NVDA` | `co` | Sales, profit and margins by quarter, revenue by product and region, outlook and plans (also `sales`, `revenue`, `fin`) |
| `view line` | `v` | Chart as candles (default) or a line |
| `study bb` | `st` | Toggle a chart overlay: `box` (Darvas and projected boxes), `ma` (50/200), `bb` (Bollinger), `sr` (support and resistance), `fib` (Fibonacci), `cloud` (Ichimoku), `trend` (trend channel), `cone` (expected range), `graham` (the Graham value line), or `off` |
| `tab TSLA` | | New tab: a ticker, a panel (`tab news`), or both (`tab news TSLA`); `tab next`, `tab 2` switch |
| `close` | | Close this tab (`reopen` brings it back) |
| `dashboard` | `home` | Show every panel in this tab again |
| `window news` | `pop` | Open a panel (or `window` alone: this tab) in its own terminal window |
| `theme light` | | Switch between dark and light |
| `motion off` | | Turn animations off (or back `on`) |
| `help` | `?` | Every command and key |
| `quit` | `q` | Leave |

| Key | Action |
| --- | --- |
| `Ctrl+K`, `/` or any letter | Search everything (the palette) |
| `Tab` / `Shift+Tab` | Next / previous panel |
| `↑` `↓` `Enter` | Pick a watchlist row and open it; in News, pick a story and open it in the browser |
| `←` `→` | Change the chart range |
| `?` | Help |
| `q` | Quit (asks first) |

Typos get a suggestion: `nws aapl` answers *Did you mean "news"?*

<p align="center">
  <img src="docs/readme/screens/terminal-search.webp" alt="The search box over the terminal app, listing a command, tabs and actions" width="80%">
</p>

### Tabs

Sontara has tabs inside the one window, like a web browser. Each tab keeps
its own ticker, chart range and view: the full dashboard, one panel full
size (`tab news TSLA`) or the supply chain map. They're on the top bar,
with the live move of each tab's ticker.

| Key or mouse | Action |
| --- | --- |
| `Ctrl+T` or click `+` | New tab (the search box opens to pick what goes in it) |
| `Ctrl+W`, click `×` or middle-click | Close the tab (`reopen` or `Ctrl+Shift+T` brings it back) |
| `1`-`8`, `9` (or `Alt+1`-`9`) | Go to tab 1-8, or the last tab |
| `Ctrl+Tab`, `Alt+→`, `Ctrl+PageDown` | Next tab (`Ctrl+Shift+Tab`, `Alt+←`, `Ctrl+PageUp` go back) |
| `Alt+Shift+←` `→`, or drag | Move the tab |
| Right-click a tab | Duplicate it, move it to its own window, close others |
| `Ctrl+Click` or middle-click a watchlist ticker | Open it in a new tab |
| Right-click a watchlist ticker | Open in a new tab, its own window, news, supply chain, remove |

The tabs open again next time you start Sontara. Rounded tab ends show in
WezTerm (`SONTARA_ROUND_TABS=1` turns them on elsewhere, `0` off).

The dot in front of each watchlist row says where its price comes from:
`●` live, `◌` last known price while the feed reconnects, `·` sample data.
The bottom right corner shows the state of the stock and crypto feeds.

## Charts and investing frameworks

Charts are candlesticks by default. They are drawn with thin strokes and
half-height characters, so each terminal row holds two price levels and
nothing looks blocky. Lines (averages, bands) use Braille dots for a finer
grid. When a range has more bars than the chart has columns, neighbouring
bars are merged and the header says so ("≈3 bars per candle").

Under **Key stats**, every framework gives a plain-language reading of the
chart you're looking at:

<p align="center">
  <img src="docs/readme/frameworks.svg" alt="Four small charts: a Darvas box breakout, a golden cross of the 50 and 200-day averages, RSI 14 between 30 and 70, and a Bollinger band squeeze" width="100%">
</p>

<details>
<summary>What each one says</summary>

| Framework | What it says |
| --- | --- |
| Darvas box | After a high holds for 3 bars and the low after it holds for 3 bars, the price is "in a box" (a true Darvas box when the top was a new high, otherwise a plain trading range). A close above it is a breakout, below it a breakdown; back inside within 3 bars is a false breakout. A break on 1.5× normal volume or more is confirmed. Boxes thinner than 0.6 ATR or taller than 8 ATR are skipped as noise or crashes. |
| Next box (projected) | The chart's own boxes, carried forward: inside a box, one box above and one below with how often boxes in this chart broke each way; after a breakout, the next two steps of Darvas's staircase. Boxes are the typical length and height so far. Dashed, right of today: a guide, not a forecast. |
| Graham value | The price against Benjamin Graham's value per share, and the last close that crossed it. |
| Dow theory | Higher highs and higher lows (uptrend), lower highs and lower lows (downtrend), or mixed. |
| Weinstein stage | Against the 30-week (150-day) average: basing (1), advancing (2), topping (3) or declining (4). |
| Support and resistance | Prices the chart turned at two or more times (swing points within half an ATR), nearest first. |
| Fibonacci retracement | How far the price has pulled back from the year's big move, and the nearest 23.6/38.2/50/61.8/78.6% line. |
| Ichimoku cloud | Above the cloud is an uptrend, below a downtrend, inside undecided; the cloud is drawn 26 bars into the future. |
| Trend channel | The best-fit line of the last 100 closes, ±2 standard deviations, carried forward; the trend per month and where the price sits in it. |
| Expected range | From the last 60 days' swings: where the price would end a month from now 2 times in 3, and 19 in 20. |
| Trend (50/200 averages) | Golden cross (the 50 rises above the 200) or death cross, and where the price sits. |
| RSI 14 | Momentum from 0 to 100: above 70 overbought, below 30 oversold. |
| Bollinger bands | The normal range. Outside it is stretched; very narrow bands (a squeeze) often come before a big move. |

</details>

The readings always use daily bars, whatever chart is open. Boxes and the
50/200 averages are drawn on the 6m, 1y and 5y charts, which load about 200
extra bars in front so the 200-day average covers the whole chart. Volume
bars sit under the candles when the source reports volume. These are
reading aids, not advice.

## Order book and time and sales

Under the chart, the **Order book** panel shows who wants to buy and sell
the open ticker right now, updating ten times a second:

<p align="center">
  <img src="docs/readme/orderbook.svg" alt="An annotated order book: asks in red above, a wall of orders, the spread, bids in green below, and the buyers against sellers bar" width="100%">
</p>

The ladder is on the left, with a thin bar after each level showing how much is
waiting there. **Time and sales** on the right lists every trade as it happens,
newest on top: `▲` green means a buyer paid the ask, `▼` red means a seller hit
the bid, and trades four or more times the usual size are marked `◆`.
**Buyers vs sellers** at the bottom splits the volume of the last few hundred
trades by who started them.

What free data can show:

| | Ladder | Trades |
| --- | --- | --- |
| Crypto | 20 levels a side, Binance (Coinbase if Binance is blocked) | Every trade, with its side from the exchange |
| US stocks, Alpaca keys | Best bid and ask on IEX only | Every IEX trade; side worked out from the quote |
| US stocks, Finnhub key only | None | Trades; side worked out from the price moves |
| US stocks, no keys | None | None (Yahoo only gives a delayed price) |

Full stock depth (every exchange, every level) is a paid feed, so for
stocks the panel shows the best bid and ask and says so, rather than
drawing a ladder it can't fill. `sontara book BTC` or `tab book` opens the
panel on its own, full height, in its own terminal.

### Crypto exchanges

For coins the panel can follow any of ten exchanges, all through their
free public market data (no accounts, no keys). Sontara only reads prices;
it can't place orders or touch an account.

<p align="center">
  <img src="docs/readme/exchanges.svg" alt="Bar chart of order book levels a side for each of ten crypto exchanges, on a log scale" width="100%">
</p>

<details>
<summary>Pairs, books and trades per exchange</summary>

| Exchange | Pair | Book | Trades |
| --- | --- | --- | --- |
| Binance | USDT | top 20, 10 times a second | every trade |
| Coinbase | USD | full book, changes every 50 ms | every trade |
| Kraken | USD | 25 levels, live changes | every trade |
| OKX | USDT | 400 levels, live changes | every trade |
| Bybit | USDT | 50 levels, live changes | every trade |
| KuCoin | USDT | top 50, 10 times a second | every trade |
| Gate.io | USDT | top 20, 10 times a second | every trade |
| Bitget | USDT | top 15 | every trade |
| Crypto.com | USDT | 50 levels, live changes | every trade |
| MEXC | USDT | top 20, about once a second (its stream is protobuf only) | latest trades, about once a second |

</details>

- `book BTC kraken` (or `okx`, `bybit`, `gate.io`, `crypto.com`...) shows
  one exchange's ladder and trades.
- `book BTC all` merges every exchange's book into one ladder. Sizes at the
  same price add up, and each level shows which exchanges it comes from
  (`OKX+2` is OKX and two more). The tape names the exchange of each trade.
  When one exchange sells below where another buys, the middle line says
  the exchanges overlap and by how much.
- `exchanges BTC` (or `ex`) swaps the order book for a table: last price,
  how far it is from the middle of the pack, best bid and ask, spread,
  24-hour change and volume on each exchange. The cheapest ask and the
  highest bid are marked in the signal blue.
- With the order book focused, `[` and `]` step through auto, all, the
  comparison and each exchange.
- `sontara --check-exchanges ETH` connects to every exchange for up to 30
  seconds and prints which ones sent a book, trades and prices.

USDT is counted as one US dollar. Kraken's 24-hour change is measured from
midnight UTC, the others over the last 24 hours. Some exchanges refuse
certain countries (Binance and Bybit refuse the US, for example); those
rows say "blocked in this region".

## Pictures in the terminal

Terminals that can show images get real pictures instead of characters:
the chart (candles, volume, averages, bands and Darvas boxes) is drawn
with smooth anti-aliased lines and true candle widths, and the supply map's
links become curves coloured by business. Prices, dates and all other text
stay as text, so they're as sharp as the rest of the screen.

| Terminal | How |
| --- | --- |
| kitty, Ghostty, WezTerm with `enable_kitty_graphics = true` | Kitty graphics |
| WezTerm (default), foot, mlterm | Sixel |
| anything else, or inside tmux | text, as before |

Sontara picks one by itself. To choose, set `graphics = "kitty"`,
`"sixel"`, `"text"` or `"auto"` in config.toml, or the `SONTARA_GRAPHICS`
environment variable. `sontara --graphics` prints what it would use and the
cell size the terminal reports. When a popup covers a chart, that chart
switches to text until the popup closes.

### Motion

Small animations make changes easy to follow: prices glow green or red for
a moment when they tick, the focused panel's border fades in to the signal blue,
tabs fade in when you switch, the search box slides down, messages slide
in on the status bar and then settle, and order book sizes flash when they
change and new trades glow as they land. Charts appear at once, and the
ticker tape along the top stands still. Sontara opens
straight into the dashboard, with no loading screen. Everything works
the same in plain text terminals. `motion off`, `animations = false` in
config.toml, or `SONTARA_ANIMATIONS=0` turns it all off.

### The Sontara device

[`device/wezterm.lua`](device/wezterm.lua) sets WezTerm up as a kiosk: one
fullscreen window running Sontara (restarted if it quits), no tab bar or
title bar (Sontara draws its own tabs), chalk on graphite with the signal blue, Kitty graphics
on. `sontara setup --kiosk` installs it with the Sontara icon and starts it
at login. `window news` opens a pane
beside Sontara; Ctrl+Shift+arrows move between panes, Ctrl+Shift+W closes
one, Ctrl+Shift+Enter opens a maintenance shell.

## Portfolio

The Portfolio panel (under the watchlist) values what you own at live
prices: total value, today's change, profit or loss in money and percent,
and each holding's shares, average cost and P/L. Leave out the price
(`hold add AAPL 10`) to use the current one. Buying more averages the cost;
selling records the realized profit or loss.

Holdings are kept in `portfolio.toml` next to `config.toml`, on your
computer only. Sontara keeps the record; it never places trades.

## Supply chain map

`supply NVDA` (or `supply anthropic`, `sc tsm`) shows who a company depends
on and who depends on it: suppliers on the left, customers on the right,
joined by lines that follow the way goods flow. Suppliers are grouped by what they provide
(displays, memory, batteries, assembly, chips, power…) and customers by
what kind of business they are, with each company's home country. Each link
shows what it is (a part, power, a data center lease, a contract and its
size), how much it matters (▰▰▰ critical, ▰▰▱ major, ▰▱▱ minor), how sure it is, and where the
fact comes from. Listed companies show live prices.

- ↑ ↓ pick a company, ← → switch between suppliers and customers
- Enter follows the chain to that company; Backspace goes back
- Space switches to the tree view: the whole chain, five steps up and down
  (an AI lab → its clouds → NVIDIA → TSMC → ASML → Zeiss)
- Ctrl+O opens the company's SEC filings, to check a link at its source
- `sontara supply ANTHROPIC` or `tab supply` opens it in its own window

<p align="center">
  <img src="docs/readme/supply.svg" alt="A supply chain followed five steps, from an AI lab through its cloud, NVIDIA, TSMC and ASML to Zeiss, with the confidence marks" width="100%">
</p>

<details>
<summary>How sure each link is</summary>

| Mark | Meaning |
|---|---|
| ● filed | Stated in a regulatory filing (10-K, 20-F, S-1, 8-K) |
| ◐ announced | Announced by the companies |
| ◆ 10-K quote | Found automatically in the company's latest annual report; the quote is shown |
| ○ reported | Press reports, not confirmed by the companies |
| ◌ inferred | Follows from how the industry works; size unknown |
| ◇ Finnhub | Finnhub's automatic lists (paid plans); not checked |

</details>

Where the data comes from:

1. **A curated map** shipped with Sontara (`src/supply/links.toml`): about
   80 companies across AI labs, clouds, data center sites, power, servers,
   phones and cars, chips, displays, memory, batteries, assembly, the
   foundry and chipmaking equipment, every link with its source and date.
   Apple alone has more than 30 suppliers on it. It is hand-made, so it is not complete and gets older;
   corrections are welcome.
2. **SEC EDGAR, free**: the company's latest 10-K or 20-F, read live. US
   companies must disclose any customer worth 10% or more of revenue and any
   sole or limited source of supply; Sontara quotes those sentences word for
   word, along with any sentence about suppliers, manufacturing or customers
   that names a company, and adds every company named (even ones the curated
   map doesn't know, by their legal name). Many filings name customers only as
   "Customer A", which Sontara shows as is. The SEC asks programs to say who
   is asking; Sontara sends its name and its maintainer's public GitHub
   address. To send your own email instead, type `sec you@example.com`
   (saved in `config.toml`) or set `SONTARA_SEC_CONTACT`.
3. **Finnhub's supply chain lists**, if your Finnhub plan includes them
   (paid). With a free key the map says so and carries on.

What free data can't tell you: private companies (OpenAI, Anthropic, TSMC's
suppliers like Zeiss) file nothing, contract prices are rarely public, and
most companies don't name customers below 10% of revenue.

## Company: sales, profits and plans

`company NVDA` (or `sales nvda`, `revenue aapl`) opens a full view of how a
company is doing and what it says is next:

- **Sales and profit by quarter**: the last 12 quarters as bars, with the
  growth on the same quarter a year before above each one. Quarters are
  named the company's way (Apple's quarter to December is Q1 FY26).
- **Margins**: gross, operating and net margin as lines under the bars, on
  the same quarters, so a squeeze or a jump is easy to see.
- **Key numbers**: the latest quarter and the last 12 months, earnings per
  share, research spending, free cash, and a **live market value** (the
  live price times the shares on the latest report), with price to sales
  and price to earnings moving with every tick.
- **Where sales come from**: revenue by product, by business segment and
  by region for the latest quarter, with each part's share and growth.
- **What's next**: the next results date and what analysts expect (with a
  Finnhub key; without one, Sontara estimates it from last year's dates),
  how the last four reports compared with forecasts, the company's own
  **outlook** quoted from its latest earnings release, **products and
  plans** (launches and announcements from the release, and product
  headlines from the news, not share-price chatter), and **recent filings**
  in plain words ("Signed a major agreement", "Leadership change").

← → turns to the view's other two pages (or open one straight away with
`company NVDA cash` or `company NVDA market`):

- **Cash & shareholders**: cash from operations and free cash by quarter,
  cash against debt, what was paid to shareholders (buybacks and
  dividends), and the diluted share count with its change on a year ago.
  A short "In plain words" column sums it up: free cash and how much of
  each 100 in sales it is, net cash or net debt, the share of free cash
  paid out, and whether the share count is shrinking or growing.
- **Valuation & Wall Street**: price to sales and price to earnings at the
  end of each quarter (five years of prices times that quarter's shares),
  with a dashed median and a live "now" point, and a plain answer to
  "cheap or dear against its own past". Next to it: earnings per share
  against forecasts, what analysts rate it month by month (strong buy to
  strong sell), and insiders' open-market buys and sales over six months.
  Analyst ratings and insider trades need the free Finnhub key. Price
  targets, peer comparisons and fund ownership need paid data, so they're
  left out and the page says so.

↑ ↓ pick a line in "What's next", Enter opens its source (the filing or
the story), Ctrl+O opens the company's SEC filing list, Esc closes the
view. Typing another ticker keeps the view open on that company.
`sontara company NVDA` or `tab company` opens it in its own window. On
WezTerm every chart is drawn as a picture; elsewhere they
use the same thin strokes and Braille as the price chart.

Where the numbers come from, all free:

| What | Source |
| --- | --- |
| Quarterly and yearly sales, profit, EPS, R&D, cash flow, buybacks, dividends, shares, cash and debt | SEC EDGAR company facts (every figure the company tagged in its 10-Q and 10-K reports) |
| Revenue by product, segment and region | The tagged figures inside the latest 10-Q or 10-K, with the filing's own names for each part |
| Outlook, launches and plans | The latest earnings press release (8-K, exhibit 99), quoted word for word |
| Recent events, rough next results date | The SEC filing list |
| Analysts' estimates, beats and misses, ratings, insider trades | Finnhub (free key) |
| Price history for valuation | Your price source (five years of prices) |
| Product headlines | Your news source (Finnhub, Alpaca or Yahoo) |

Things to know: companies report the fourth quarter only inside the full
year, so Q4 is worked out as the year minus the first nine months (the
chart says so). Foreign companies that report in another currency show
their own currency, and the price ratios are left out. Many companies (Apple
among them) give no outlook figures in their release; the view says so
rather than leaving a gap.

## Congress trades

`congress` shows the stocks members of the US House and Senate buy and sell, as they report them under the STOCK Act. ← → walk three pages: **Latest trades** (newest filings first, with who, buy or sell, the stock, the size and how many days after the trade it was filed), **Stocks** (ranked by how many filings, buys against sells) and **Members** (ranked by estimated dollars traded). Enter on a trade opens its chart; Enter on a stock lists only its trades; Esc clears that. `congress NVDA` opens the trades in one stock, `congress people` the members.

- Members must file within 45 days and give a size only as one of a few dollar brackets ($1,001-$15,000 and up), so every total is an estimate, taken from the middle of each bracket. Filings past 45 days are marked late.
- Data comes from [Capitol Trades](https://www.capitoltrades.com) (free, no key, both chambers, the newest filings) and, if that is down, the open [Congress Trading Monitor](https://github.com/kadoa-org/congress-trading-monitor) (MIT), a daily copy of the House Clerk and Senate eFD filings. The most recent 400 filings are kept and refreshed every ten minutes.
- `sontara --check-congress` tests both sources and prints what came back. The desktop app has the same view, in its command palette (Ctrl+K, "congress").
- Based on a friend's `congress-updater` idea. Its House Clerk and Senate eFD page readers, Stockcircle scraping and Quiver's paid API are not part of Sontara.

## Macroeconomics

`macro` opens how economies are doing, country by country. ← → walk the pages
(or `macro inflation`, `macro jobs`…), and keep going into the oil maps: oil is
the **Energy** page of the same view (F4, "Macro").

- **Growth, Prices, Jobs, Income, Debt, Balance**: the World Bank's yearly figures
  for 36 economies (the big ones, Armenia and its neighbours, the oil states).
  Ranked, with a line for each country's last eleven years and a plain-words
  reading ("Prices in Armenia rose 4.1% in 2024, 1.2 points lower than 2023").
  The desktop app shades the world map by the figure too.
- **Europe**: consumer prices month by month in 31 European countries, beside
  the euro area's prices, energy prices, unemployment and growth (Eurostat).
- **Armenia**: monthly consumer prices and economic activity from Armstat
  (ArmStatBank), then Armenia next to Georgia, Azerbaijan, Türkiye, Iran and Russia.

None needs a key. `sontara --check-macro` asks all three once and prints what
came back. Armstat's tables are read by their own descriptions first and values
are picked by their words, so a table that changes is reported, not guessed.
Data: [World Bank](https://data.worldbank.org) (CC BY 4.0),
[Eurostat](https://ec.europa.eu/eurostat),
[ArmStatBank](https://statbank.armstat.am).

## MCP server: let an AI assistant use Sontara

`sontara mcp` runs Sontara as an [MCP](https://modelcontextprotocol.io) server
over standard input and output. Claude, Cursor and other assistants start it
themselves and can then call Sontara's data as tools, so you can ask them
"what is NVDA doing and is it cheap by Graham's value?" and they answer with
live numbers. Every tool only reads: nothing can trade, write a file or change
a setting.

Claude Code:

```
claude mcp add sontara -- sontara mcp
```

Claude Desktop, Cursor and others (the assistant's MCP settings file):

```json
{ "mcpServers": { "sontara": { "command": "sontara", "args": ["mcp"] } } }
```

Give the full path to `sontara` as the command if it is not on your PATH.
`sontara mcp --help` prints this again. The desktop app's Settings has an
**AI assistants** page with the same commands and a copy button.

| Tool | What it gives |
|---|---|
| `get_quote` | Price, previous close and change today for up to 20 stocks, coins, currency pairs (`EURUSD`) or metals (`XAU`, `XAG`) |
| `get_chart_data` | Candles over 1 day to 5 years, with the change, high and low |
| `analyze_chart` | A technical read of the daily chart: moves, 52-week range, Graham's value, every chart theory's reading, the last 40 candles. It states what the chart shows and predicts nothing |
| `get_news` | Up to 15 recent headlines, with publisher and link |
| `get_company` | Profile, market cap, P/E, quarterly sales and profit with growth, cash, debt, analyst ratings, next report date (stocks) |
| `get_graham_value` | Graham's value per share with every input shown and how far the price is from it (stocks) |
| `get_macro` | Growth, inflation, jobs, income, debt by country (World Bank, Eurostat, Armstat) |
| `get_oil` | Days of fuel cover, strategic reserves, US stocks, the Amsterdam-Rotterdam-Antwerp hub |
| `get_movers` | Today's top US gainers and losers |
| `get_congress_trades` | Trades by members of Congress, filtered by ticker, member, buy or sell, and days back |
| `get_portfolio` | Your watchlist and holdings with live prices, cost, value and profit |
| `search_symbol` | Finds the ticker for a company, fund, coin, currency or metal name, so an assistant never has to guess one |
| `get_supply_chain` | A company's suppliers and customers: what flows, how critical, how sure Sontara is, the source, and the chain several steps out (`deep` also reads its annual report) |
| `get_member_profile` | One member of Congress in depth: dollars bought and sold, what they probably hold, late filings and recent trades |
| `get_trump_trades` | President Trump's OGE 278-T stock trades, with totals and the stocks he trades most |
| `get_whales` | The biggest and most profitable Hyperliquid traders, what they are long and short now, and how that changed over days |
| `get_big_transfers` | Bitcoin and Ether transfers of 500 BTC / 5,000 ETH or more in the last day (Blockchair) |
| `get_btc_richlist` | The largest Bitcoin addresses, with names where the owner is publicly documented |
| `get_crypto_treasuries` | Companies and governments holding Bitcoin and Ether, with what they paid and their share of supply |
| `investigate_btc_address` | Who might own a Bitcoin address: a verdict with confidence, the evidence, counterparties and monthly flow; says when only part of the history was read |
| `compare_macro` | Two measures across countries (correlation r, slope, the countries furthest from the line, one country placed against it), or a heatmap of all six measures |

Besides tools, the server offers **resources** an assistant can read (a guide to
the data and its limits, your portfolio, the companies the supply map covers,
the currencies and metals followed, the macro measures, and
`sontara://analysis/{symbol}` for any ticker's chart analysis) and **prompts**
a person can pick in the assistant (analyze a stock, compare stocks, what a
politician trades, a crypto whale report, a macro snapshot, supply chain
risks, investigate a Bitcoin address, a morning brief). Every tool also
returns its facts as structured data (`structuredContent`) next to the text.

Keys saved with the `keys` command (Alpaca, Finnhub) are used when present, and
`SONTARA_SEC_CONTACT` sets the email the SEC asks for; everything also works
without them from the free sources. Two optional environment variables:
`SONTARA_BLOCKCHAIR_KEY` lifts Blockchair's limit on big transfers and the
Bitcoin rich list (without it, a blocked address gets a clear message; big
Ether transfers are then read from a public Ethereum node for the last hour
or two, and the rich list shows the labelled wallets only), and
`SONTARA_COINGECKO_KEY` raises CoinGecko's limit for treasuries. Quotes and charts can be delayed, so an
assistant should say when a figure is not live. Nothing here is investment advice.

## Oil stocks and reserves

`oil` opens a map of how much fuel each European country holds, with a row of
oil tanks underneath, each with its country's flag. ← → on the map (or
`oil reserves`, `oil stocks`, `oil ground`) switch between four maps:

- **Europe**: every EU country and the UK, tinted by its average days of fuel
  cover (safe, watch, warning, critical, as the sources rate them). Each one
  gets a tank filled to its days against the dashed 90-day line, the EU's
  minimum stock. The card on the right shows petrol, diesel and jet fuel one
  by one, with tonnes held and used a month, plus the weekly stocks at the
  ARA hub (Amsterdam–Rotterdam–Antwerp).
- **Reserves**: strategic reserves as bubbles sized by barrels, a tank each.
  Countries outside the IEA (China, Saudi Arabia, Iran, the UAE, India) use
  the EIA's end-2025 estimates where World Oil Monitor has none, marked as
  estimates. The US card adds the SPR's fill against its 714 million barrel
  capacity, its last ten years, and weekly commercial stocks.
- **Stocks**: all oil in storage, crude and fuels, for about 100 countries
  (Russia, Saudi Arabia, Brazil, Kazakhstan…) from the JODI-Oil World
  Database, with a year of monthly history on the card.
- **In the ground**: proved reserves for every country, shaded by size
  (Venezuela, Saudi Arabia, Iran, Canada, Iraq, Russia…).
- The card on the right shows everything known about the picked country,
  whichever map is open. Countries that publish nothing get a plain note
  instead of a made-up number: Russia keeps no public strategic reserve,
  Israel doesn't publish its emergency stocks, Armenia imports all its fuel
  and publishes no figures.
- ↑ ↓ pick a country (in the desktop app, click any country on the map or a
  tank). In WezTerm the map and tanks are drawn as pictures; elsewhere in
  Braille.
- `sontara oil stocks` opens it in its own window; `sontara --check-oil` asks
  every source once and prints what came back.

<p align="center">
  <img src="docs/readme/oil.svg" alt="Tanks for 21 European countries filled to their days of fuel, against the dashed 90-day line" width="100%">
</p>

The figures come from free sources that need no key:
[EuroOilWatch](https://eurooilwatch.com/api) (Eurostat stocks, Argus ARA
stocks), [UKOilWatch](https://ukoilwatch.com/api) (DESNZ),
[World Oil Monitor](https://worldoilmonitor.com/downloads) (EIA, IEA and
national agencies), the [JODI-Oil World Database](https://www.jodidata.org/oil/)
(monthly stocks reported by about 100 countries), proved reserves from the US
EIA via [Our World in Data](https://ourworldindata.org/grapher/oil-proved-reserves)
(CC BY 4.0), and the EIA's
[2026 note on strategic stocks](https://www.eia.gov/todayinenergy/detail.php?id=67504).
They ask to be credited, and the screen does. They update daily to yearly, so
Sontara asks once an hour, and JODI's large yearly files once every 12 hours.
Desktop flags are from [flag-icons](https://github.com/lipis/flag-icons) (MIT). If one is down the others
still show, and the footer says which failed. The map outlines are Natural
Earth's (public domain), simplified by `tools/worldmap.py`.

## One panel per window

Any panel can run on its own, full size, in its own terminal:

```sh
sontara chart TSLA      # or: watchlist, portfolio, book, stats, news, movers, supply, company, oil, macro
sontara dashboard TSLA  # every panel
```

Inside Sontara, `window news` does it for you (or right-click a tab and
pick *Move to its own window*): it opens a new Windows Terminal
tab on Windows, a new tmux window inside tmux, a new tab inside WezTerm
(a split pane when `SONTARA_WEZTERM_SPLIT=1`), or a new window of your
terminal on Linux (`$TERMINAL` first, then GNOME Terminal, Ptyxis, Konsole,
kitty, WezTerm, Alacritty, foot, Xfce Terminal or xterm).

The free Alpaca plan allows one live stock connection at a time, so extra
windows quietly use the next source (Finnhub, then Yahoo) for stock prices.

## Prices not showing?

Run `sontara --check-feeds` (or `cargo run -- --check-feeds`). It connects to
the feeds without the full screen, tests your stored API keys, and prints
what happens, in plain words.
Binance refuses connections from some countries; Sontara then switches to
Coinbase by itself.

## API keys

Stock prices and news need two free accounts: **Alpaca** (the Paper Trading
account is enough) and **Finnhub**. Crypto works without any keys.

On first launch Sontara opens the key screen. Paste each key and press Enter:
it is saved to your system keyring and tested straight away, so a typo shows
up immediately. Open the screen again any time with the `keys` command.

Prefer environment variables? `ALPACA_KEY_ID`, `ALPACA_SECRET` and
`FINNHUB_KEY` take priority over the keyring (Alpaca's own `APCA_API_KEY_ID`
and `APCA_API_SECRET_KEY` work too). On Linux without a keyring service
(no GNOME Keyring, KWallet or KeePassXC), use these.

## Settings

Settings live in a readable `config.toml`, created the first time you change
something:

- Linux: `~/.config/sontara/config.toml`
- Windows: `%APPDATA%\sontara\config\config.toml`

API keys are never stored there. They live in your operating system's
keyring (Secret Service on Linux, Credential Manager on Windows).

## The desktop app

The desktop app shows the same live data as the terminal app in a real
window, made with [Tauri](https://tauri.app): the Rust side runs the feeds,
and the screen is a small web page drawn by the system's own web view
(WebView2 on Windows 11, WebKitGTK on Linux), so it starts fast and stays small.

- **Same layout as the terminal**: Sontara's own title bar with browser-style
  tabs (each tab is the dashboard or one panel, for one ticker), the watchlist in a
  still quote strip, then watchlist and portfolio | chart over order book and
  trades | key stats, news and movers, and a status bar with the keys and feeds.
  Drag any divider to resize; sizes and tabs are remembered.
- **Tabs by mouse**: click to switch, drag to reorder, drag a tab down off the
  bar to give it its own window, middle-click or × to close, scroll over the
  bar to step through, right-click for new, duplicate, move, close others or
  to the right, and reopen closed.
- **Logos** for every ticker, stocks and coins: from Finnhub (with a key),
  Financial Modeling Prep or Parqet for stocks, and CoinCap,
  cryptocurrency-icons or CoinGecko for coins. Each is downloaded once and
  kept in the cache folder; a letter badge stands in until then.
- **Graham value**: Benjamin Graham's formula, value = EPS × (8.5 + 2g) × 4.4 ÷ Y,
  drawn on the chart as a dashed blue line (on by default; the Graham chip
  turns it off), in Key stats, and in full on the Company tab. EPS is the last 12 months
  (Finnhub, or the last four quarters from SEC filings), g is past five-year
  earnings growth kept between 0 and 15%, and Y is Moody's AAA corporate bond
  yield from FRED. Growth and the yield can be typed over. The answer is
  compared with the live price.
- **Charts**: smooth candles or a line, volume, Darvas boxes with projected
  next boxes, 50/200 moving averages, Bollinger bands and a Theories menu
  (support and resistance, Fibonacci, Ichimoku cloud, trend channel, expected
  range), worked out by the same Rust code as the terminal's. Hovering a
  projected box tells what it assumes and how often that happened in the chart. Scroll to zoom, drag to pan, double-click to reset; hovering a
  candle shows its open, high, low, close, change, range, volume against
  normal, averages and distance from the Graham value. The last candle moves
  with the live price.
- **Company**: the terminal's three pages (← → or the tabs): Overview (sales
  and profit, margins, key numbers, how sales split, what's next), Cash &
  shareholders (cash flow, cash and debt, buybacks and dividends, share count,
  a plain-words summary) and Valuation & Wall Street (the Graham value, price
  to sales and to earnings against their own history, earnings against
  forecasts, analyst ratings, insider trades). Hover any chart for its numbers.
- **News**: grouped by day, for this ticker or the whole watchlist (← →), with
  each story's tickers and their moves. As its own tab it adds a search box,
  a filter by source and a reading pane showing how far each ticker has moved
  since the story came out.
- **Supply chain** (F6 or the dock): the terminal's `supply` map, drawn as
  suppliers | the company | customers joined by curves coloured by kind of
  business, heavier for links that matter more, solid when a company or a
  filing says so and dashed or dotted for press reports, inference and
  Finnhub's unchecked lists. Each card keeps its mark (filed, announced, 10-K
  quote, reported, inferred, Finnhub); click one for its source, date and
  quote, double-click (or Enter) to map that company, Backspace to go back,
  Space for the tree five steps up and down. The latest 10-K and Finnhub's lists
  are read at most twice a day.
- **Order book**: 20 levels a side from Binance (Coinbase as backup), any one
  of ten exchanges, or all ten merged with the exchanges at each level shown.
  **Compare** puts every exchange's price side by side.
- **Separate windows**: the arrow at the top right of any panel opens it in a
  window of its own, for a second screen.
- **Keys**: the same as the terminal app; `?` lists them all. `Ctrl K` or `/`
  search (or just type a ticker), `Tab` next panel, `↑ ↓ Enter` pick and open,
  `← →` chart range or page, `[ ]` order book source, `Ctrl T`/`Ctrl W`/
  `Ctrl Shift T` new, close and reopen a tab, `1-9`, `Ctrl Tab` or `Alt ← →`
  switch tabs, `Alt Shift ← →` move one, `q` quit.
- **Settings** (gear icon or `Ctrl ,`): the same Alpaca and Finnhub keys as the
  terminal app, kept in the system keyring and tested when saved.

Settings, the watchlist and the portfolio are the same files the terminal
app uses, so both stay in step.

**Install:** each release has a Windows installer (`Sontara_…_x64-setup.exe`
or `.msi`), and `.deb`, `.rpm` and `.AppImage` files for Linux. Installers from
any pull request are under that run's Artifacts in the Desktop workflow.

**Build it yourself:**

```sh
# Linux only, once: the web view libraries
sudo apt install libwebkit2gtk-4.1-dev libsoup-3.0-dev libgtk-3-dev librsvg2-dev   # Ubuntu, Debian
sudo dnf install webkit2gtk4.1-devel libsoup3-devel gtk3-devel librsvg2-devel     # Fedora
sudo pacman -S webkit2gtk-4.1 libsoup3 gtk3 librsvg                                # Arch

cargo run -p sontara-desktop                  # run it
cd desktop && npx @tauri-apps/cli@2 build     # make the installers (needs Node.js)
```

Windows 11 already has everything it needs (WebView2 comes with it).

**Working on the look:** `desktop/ui` is plain HTML, CSS and JavaScript with no
build step. Serve it (`python3 -m http.server -d desktop/ui`) and open it in a
browser: outside the app it runs on made-up demo prices, so every panel can be
styled without the backend.

## How the code is organised

```
crates/core/    sontara-core: everything that is not a screen, shared by both apps
                (data/, supply/, studies.rs, config.rs, secrets.rs, portfolio.rs)
desktop/        The desktop app (Tauri)
├── src/main.rs     Starts the window and lists the commands the UI can call
├── src/bridge.rs   Sends hub updates to the windows as events, ~12 times a second
├── src/commands.rs What the UI can ask for: charts, news, keys, windows, …
├── ui/             The web page: index.html, css/app.css, js/*.js
└── tauri.conf.json Window, icons and installer settings
src/            The terminal app. The data files listed under it below (data/, supply/,
                studies.rs, config.rs, secrets.rs, portfolio.rs, sample.rs) now live in
                crates/core/src/, with the same names.
├── main.rs     Starts the full-screen mode, runs the event loop, restores the terminal
├── app.rs      All app state (focus, watchlist, command bar) and what each key does
├── ui.rs       Draws the screen; picks the layout from the window width
├── candles.rs  The chart: candles, Braille lines, Darvas boxes, axes
├── studies.rs  Investing frameworks: Darvas (and projected boxes), moving averages, RSI, Bollinger
├── theories.rs Trading theories drawn on the chart: levels, Fibonacci, Ichimoku, channel, range cone
├── valuation.rs Graham's value and where the price crossed it
├── launch.rs   Opens a panel in a new terminal tab or window
├── portfolio.rs Holdings, average cost and P/L, saved in portfolio.toml
├── command.rs  The command language: parsing, aliases, autocomplete, typo hints
├── config.rs   Loads and saves config.toml
├── secrets.rs  Reads and writes API keys in the system keyring
├── keys_form.rs The key screen: typing, pasting, saving, test results
├── supply/     The supply chain map: the curated links.toml and the graph
├── supply_view.rs Draws the map and tree views
├── book_view.rs Draws the order book ladder and time and sales
├── company_view.rs Draws the company view: sales bars, margins, revenue split, what's next
├── data/       Live feeds, run in the background
│   ├── mod.rs      The Hub: starts the feeds, passes updates to the UI
│   ├── crypto.rs   Fallback loop: Binance, then Coinbase, then retry
│   ├── stocks.rs   Fallback loop: Alpaca, then Finnhub, then Yahoo
│   ├── alpaca.rs   Alpaca snapshots and stream messages
│   ├── finnhub.rs  Finnhub quotes and stream messages
│   ├── yahoo.rs    Yahoo quotes (polled)
│   ├── history.rs  Chart history from Alpaca, Binance and Yahoo
│   ├── news.rs     Headlines from Finnhub, Alpaca and Yahoo
│   ├── movers.rs   Market-wide gainers and losers from Alpaca
│   ├── fundamentals.rs  P/E, market cap, earnings date and more from Finnhub
│   ├── edgar.rs    Reads supplier and customer sentences from SEC filings
│   ├── financials.rs Sales, profits, revenue split, outlook and events from SEC filings
│   ├── supply.rs   Finnhub's supply chain lists (paid plans)
│   ├── keycheck.rs Tests Alpaca and Finnhub keys with one small request each
│   ├── depth.rs    Crypto order book feed: auto, one exchange, or all; and the price comparison
│   ├── book.rs     Order book and trade types, and Binance's messages
│   ├── venues/     One file per crypto exchange behind one `Venue` trait, plus
│   │               run.rs (the shared connect, keep-alive and book-keeping loop)
│   ├── binance.rs  Binance stream address and message format
│   └── coinbase.rs Coinbase stream address and message format
└── sample.rs   Placeholder price shown (marked ·) until a feed connects
```

The pattern is the usual one for terminal apps (often called "the Elm
architecture"):

<p align="center">
  <img src="docs/readme/event-loop.svg" alt="Diagram: events change the App state, drawing reads it each frame, and the Hub thread sends updates over a channel" width="100%">
</p>

1. **State** lives in one `App` struct (`app.rs`).
2. **Events** (key presses, mouse clicks) change the state in `App::on_key` and `App::on_mouse`. They never draw anything.
3. **Drawing** (`ui::draw`) reads the state and paints the whole screen, about 4 times a second or after every key. It never changes state, apart from remembering where each panel is for the mouse.

Live data runs on a separate background thread. It sends small `Update`
messages over a channel, and the main loop applies them before each frame.
The screen never waits on the network, so a slow feed can't freeze it.

Because drawing is separate from logic, the tests can render the screen into
memory at different window sizes and check it, with no real terminal needed:

```sh
cargo test                                   # run all tests
cargo test every_window -- --nocapture       # also print the rendered screens
```

Built with [ratatui](https://ratatui.rs) and crossterm, which handle the
differences between Linux terminals and Windows Terminal.

## Roadmap

- [x] Layout, command bar, help, mouse, themes, Linux and Windows builds
- [x] Live crypto prices with automatic fallback (Binance, Coinbase)
- [x] API keys in the system keyring, checked as you enter them
- [x] Live stock prices with automatic fallback (Alpaca, Finnhub, Yahoo)
- [x] Price history charts and key stats
- [x] News and top movers
- [x] Candlestick charts, Darvas boxes, 50/200 averages, RSI, Bollinger bands
- [x] Any panel in its own terminal tab or window
- [x] Cleaner movers, focused news, volume, daily signals, company numbers, portfolio
- [x] Live order book and time and sales under the chart
- [x] Ten crypto exchanges: one at a time, merged into one book, or compared side by side
- [x] Company view: sales and profit by quarter, margins, revenue split, outlook and plans
- [x] Desktop app (Tauri) on the same core, with resizable panels and separate windows
- [x] Desktop app: supply chain map
- [ ] First-run setup tour, alerts, saved layouts
- [ ] Packages: AUR, Fedora COPR, winget

## License

MIT

## Brand

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/readme/logo-chalk.svg">
    <img src="docs/readme/logo-ink.svg" alt="The Sontara lockup: the level mark and the wordmark" height="40">
  </picture>
</p>

The Sontara mark is a level: a ring (a tank wall) with a fill that steps
up from left to right, next to the lowercase wordmark in Instrument Sans
SemiBold. In the terminal the mark is the glyph `◒`. Colours: ultramarine
`#2B3FF0` for the app icon, the signal blue `#7088FF` (day `#3352E8`) in
the interface, chalk `#EEECE7` on graphite `#08090B`. Figures and the
terminal use JetBrains Mono. App icons are made by
[`device/icons/make_icon.py`](device/icons/make_icon.py) (`sontara.png`,
`sontara.ico`, the graphite `sontara-night.png`, and the desktop app's
icon set). The pictures in this README are drawn by
[`tools/readme_art.py`](tools/readme_art.py) (the diagrams and charts, from
the same palette and fonts) and [`tools/readme_shots.js`](tools/readme_shots.js)
(screenshots of both apps on their demo data).
