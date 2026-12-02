# Sontara

A friendly, full-screen market terminal for Linux and Windows, written in Rust.

Sontara aims to have the power and the keyboard-driven feel of a professional
market terminal without the learning curve. Commands are plain words, the keys
that work right now are always shown at the bottom, and the mouse works too.

> **Status:** early. Prices, charts, key stats, news and movers are all
> **live**. Next up: polish and packages for Fedora, Arch and Windows.

Where prices come from, in the order they are tried:

| Prices | 1st | 2nd | 3rd |
| --- | --- | --- | --- |
| US stocks | Alpaca stream (needs free keys) | Finnhub stream (needs a free key) | Yahoo, every 15 seconds (no key) |
| Crypto | Binance stream | Coinbase stream | |
| Charts, stocks | Alpaca bars (needs keys) | Yahoo | |
| Charts, crypto | Binance | Yahoo | |
| News, stocks | Finnhub (needs key) | Alpaca (needs keys) | Yahoo |
| News, crypto | Finnhub (needs key) | Yahoo | |
| Company numbers (P/E, market cap, dividend yield, next earnings, 52-week range) | Finnhub (needs key) | 52-week range from daily prices | |
| Top movers | Alpaca screener and most-active list (needs keys), without warrants, units, rights, stocks under $5 or barely traded ones | Your watchlist, ranked by today's move | |

If a source fails, the next one takes over by itself and the bottom right
corner shows which one is active.

## Try it

You need Rust (https://rustup.rs). Then:

```sh
git clone https://github.com/AstwareDev/sontara
cd sontara
cargo run --release
```

Works in any modern terminal: GNOME Terminal, Konsole, kitty, Alacritty,
WezTerm, and Windows Terminal on Windows 11. A window about **160 columns
wide** shows the full layout. Smaller windows still work: panels fold into tabs.

Ready-made binaries for Linux and Windows are built by CI on every push
(see the Actions tab, then "Artifacts").

## Using it

Just start typing. A ticker such as `AAPL` opens it; anything else is a command.

| Command | Short | What it does |
| --- | --- | --- |
| `AAPL` | | Open a ticker |
| `chart AAPL 1y` | `gp` | Price chart: 1d 5d 1m 6m 1y 5y |
| `news TSLA` | `n` | Headlines for a ticker, or the market |
| `watch add NVDA` | `w` | Add to the watchlist (`watch rm NVDA` removes) |
| `hold add AAPL 10 @ 180` | `pf` | Record a holding (`hold sell AAPL 5 @ 200`, `hold sell AAPL all`, `hold rm AAPL`) |
| `crypto BTC` | `c` | Open a crypto pair |
| `movers` | `mov` | Top gainers and losers |
| `view line` | `v` | Chart as candles (default) or a line |
| `study bb` | `st` | Toggle a chart overlay: `box` (Darvas), `ma` (50/200), `bb` (Bollinger), or `off` |
| `tab news` | `pop` | Open a panel in a new terminal tab or window |
| `theme light` | | Switch between dark and light |
| `help` | `?` | Every command and key |
| `quit` | `q` | Leave |

| Key | Action |
| --- | --- |
| `/`, `:` or `Ctrl+K` | Open the command bar (with every command listed) |
| `Tab` / `Shift+Tab` | Next / previous panel |
| `↑` `↓` `Enter` | Pick a watchlist row and open it; in News, pick a story and open it in the browser |
| `←` `→` | Change the chart range |
| `?` | Help |
| `q` | Quit (asks first) |

Typos get a suggestion: `nws aapl` answers *Did you mean "news"?*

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

| Framework | What it says |
| --- | --- |
| Darvas box | After a new high holds for 3 bars and the low after it holds for 3 bars, the price is "in a box". A close above it is a breakout, below it a breakdown. A break on 1.5× normal volume or more is confirmed; on light volume it isn't. Boxes are shaded on the chart. |
| Trend (50/200 averages) | Golden cross (the 50 rises above the 200) or death cross, and where the price sits. |
| RSI 14 | Momentum from 0 to 100: above 70 overbought, below 30 oversold. |
| Bollinger bands | The normal range. Outside it is stretched; very narrow bands (a squeeze) often come before a big move. |

The readings always use daily bars, whatever chart is open. Boxes and the
50/200 averages are drawn on the 6m, 1y and 5y charts, which load about 200
extra bars in front so the 200-day average covers the whole chart. Volume
bars sit under the candles when the source reports volume. These are
reading aids, not advice.

## Portfolio

The Portfolio panel (under the watchlist) values what you own at live
prices: total value, today's change, profit or loss in money and percent,
and each holding's shares, average cost and P/L. Leave out the price
(`hold add AAPL 10`) to use the current one. Buying more averages the cost;
selling records the realized profit or loss.

Holdings are kept in `portfolio.toml` next to `config.toml`, on your
computer only. Sontara keeps the record; it never places trades.

## One panel per window

Any panel can run on its own, full size, in its own terminal:

```sh
sontara chart TSLA      # or: watchlist, portfolio, stats, news, movers
```

Inside Sontara, `tab news` does it for you: it opens a new Windows Terminal
tab on Windows, a new tmux window inside tmux, or a new window of your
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

## How the code is organised

```
src/
├── main.rs     Starts the full-screen mode, runs the event loop, restores the terminal
├── app.rs      All app state (focus, watchlist, command bar) and what each key does
├── ui.rs       Draws the screen; picks the layout from the window width
├── candles.rs  The chart: candles, Braille lines, Darvas boxes, axes
├── studies.rs  Investing frameworks: Darvas, moving averages, RSI, Bollinger
├── launch.rs   Opens a panel in a new terminal tab or window
├── portfolio.rs Holdings, average cost and P/L, saved in portfolio.toml
├── command.rs  The command language: parsing, aliases, autocomplete, typo hints
├── config.rs   Loads and saves config.toml
├── secrets.rs  Reads and writes API keys in the system keyring
├── keys_form.rs The key screen: typing, pasting, saving, test results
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
│   ├── keycheck.rs Tests Alpaca and Finnhub keys with one small request each
│   ├── binance.rs  Binance stream address and message format
│   └── coinbase.rs Coinbase stream address and message format
└── sample.rs   Placeholder price shown (marked ·) until a feed connects
```

The pattern is the usual one for terminal apps (often called "the Elm
architecture"):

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
- [ ] First-run setup tour, alerts, saved layouts
- [ ] Packages: AUR, Fedora COPR, winget

## License

MIT
