# Sontara

A friendly, full-screen market terminal for Linux and Windows, written in Rust.

Sontara aims to have the power and the keyboard-driven feel of a professional
market terminal without the learning curve. Commands are plain words, the keys
that work right now are always shown at the bottom, and the mouse works too.

> **Status:** early skeleton. The screens, the command bar and the layout work,
> but prices are **sample data** for now. Live data from Alpaca, Finnhub,
> Binance and Coinbase is the next milestone.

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
| `crypto BTC` | `c` | Open a crypto pair |
| `movers` | `mov` | Top gainers and losers |
| `theme light` | | Switch between dark and light |
| `help` | `?` | Every command and key |
| `quit` | `q` | Leave |

| Key | Action |
| --- | --- |
| `/`, `:` or `Ctrl+K` | Open the command bar (with every command listed) |
| `Tab` / `Shift+Tab` | Next / previous panel |
| `↑` `↓` `Enter` | Pick a watchlist row and open it |
| `←` `→` | Change the chart range |
| `?` | Help |
| `q` | Quit (asks first) |

Typos get a suggestion: `nws aapl` answers *Did you mean "news"?*

## Settings

Settings live in a readable `config.toml`, created the first time you change
something:

- Linux: `~/.config/sontara/config.toml`
- Windows: `%APPDATA%\sontara\config\config.toml`

API keys will **not** be stored there. They will go in your operating
system's keyring (Secret Service or KWallet on Linux, Credential Manager on
Windows).

## How the code is organised

```
src/
├── main.rs     Starts the full-screen mode, runs the event loop, restores the terminal
├── app.rs      All app state (focus, watchlist, command bar) and what each key does
├── ui.rs       Draws the screen; picks the layout from the window width
├── command.rs  The command language: parsing, aliases, autocomplete, typo hints
├── config.rs   Loads and saves config.toml
└── sample.rs   Fake prices and headlines, removed once live data lands
```

The pattern is the usual one for terminal apps (often called "the Elm
architecture"):

1. **State** lives in one `App` struct (`app.rs`).
2. **Events** (key presses, mouse clicks) change the state in `App::on_key` and `App::on_mouse`. They never draw anything.
3. **Drawing** (`ui::draw`) reads the state and paints the whole screen, about 4 times a second or after every key. It never changes state, apart from remembering where each panel is for the mouse.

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
- [ ] Live data with automatic fallback between providers, API keys in the keyring
- [ ] First-run setup tour, alerts, saved layouts
- [ ] Packages: AUR, Fedora COPR, winget

## License

MIT
