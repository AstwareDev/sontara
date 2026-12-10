//! Sontara: a friendly full-screen market terminal.
//!
//! main.rs only sets the terminal up, runs the event loop, and puts the
//! terminal back the way it was, even after a crash.

mod anim;
mod app;
mod candles;
mod chat_view;
mod command;
mod graphics;
mod keys_form;
mod launch;
mod palette;
mod setup;
mod tabs;
mod ui;

// The data side lives in the shared `sontara-core` crate, so the desktop app
// can use it too. These names keep `crate::data::...` working here.
pub(crate) use sontara_core::{
    config, congress, data, econ, names, oil, portfolio, sample, secrets, studies, supply, theories, valuation,
};

use std::time::Duration;

use anyhow::Result;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind,
    KeyboardEnhancementFlags, PopKeyboardEnhancementFlags, PushKeyboardEnhancementFlags,
};
use ratatui::crossterm::execute;

use app::App;
use config::Config;

fn main() -> Result<()> {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("sontara {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    if std::env::args().any(|a| a == "--check-feeds") {
        return check_feeds();
    }
    if let Some(i) = std::env::args().position(|a| a == "--check-exchanges") {
        let coin = std::env::args().nth(i + 1).unwrap_or_else(|| "BTC".into()).to_ascii_uppercase();
        return check_exchanges(&coin);
    }
    if std::env::args().any(|a| a == "--check-congress") {
        return check_congress();
    }
    if std::env::args().any(|a| a == "--check-macro") {
        return check_macro();
    }
    if std::env::args().any(|a| a == "--check-oil") {
        return check_oil();
    }
    if std::env::args().any(|a| a == "--graphics") {
        // What Sontara would use for pictures here, for setting up a terminal.
        let config = Config::load()?;
        let p = graphics::detect(&config.graphics, cfg!(windows), |k| std::env::var(k).ok());
        let cell = graphics::cell_size();
        println!("graphics: {} (setting \"{}\")", p.name(), config.graphics);
        match cell {
            Some((w, h)) => println!("cell size: {w}x{h} pixels"),
            None => println!("cell size: not reported by this terminal (Sixel needs it; Kitty works without)"),
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--help" || a == "-h") {
        print!("{USAGE}");
        return Ok(());
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    // `sontara setup`: a Sontara icon that opens WezTerm straight into Sontara.
    if args.first().is_some_and(|a| a == "setup" || a == "--setup") {
        let kiosk = args.iter().any(|a| a == "--kiosk");
        return match setup::run(kiosk) {
            Ok(done) => {
                print!("{}", setup::report(&done));
                Ok(())
            }
            Err(e) => {
                eprintln!("{e:#}");
                std::process::exit(1);
            }
        };
    }
    // Windows: sontara.exe double-clicked in Explorer. Make the Sontara
    // icon (once) and open in WezTerm instead of the plain console. If
    // WezTerm isn't installed, carry on here as before.
    if args.is_empty()
        && setup::double_clicked()
        && std::env::var_os("WEZTERM_PANE").is_none()
        && std::env::var_os("WT_SESSION").is_none()
        && let Ok(done) = setup::run(false)
        && setup::open_in_wezterm(&done).is_ok()
    {
        return Ok(());
    }
    // `sontara news`, `sontara chart TSLA`: one panel in this window.
    let solo = match args.first() {
        None => None,
        // `sontara dashboard TSLA`: every panel, on a ticker (a tab moved
        // to its own window).
        Some(a) if matches!(a.as_str(), "dashboard" | "all" | "home") => None,
        Some(a) => match app::Panel::parse(a) {
            Some(p) => Some(p),
            None => {
                eprint!("Unknown panel \"{a}\".\n\n{USAGE}");
                std::process::exit(2);
            }
        },
    };
    let ticker = args.get(1).map(|t| t.to_ascii_uppercase());

    // Read the config before taking over the screen, so a mistake in it
    // prints as a normal readable error.
    let config = Config::load()?;
    let holdings = portfolio::Portfolio::load()?;

    // ratatui::init enters the full-screen mode and installs a panic hook
    // that restores the terminal if anything goes wrong.
    let mut terminal = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    // Where the terminal can tell keys apart better (WezTerm, kitty, foot,
    // Ghostty), ask it to, so Ctrl+Tab and Ctrl+Shift+T reach Sontara.
    let enhanced = matches!(ratatui::crossterm::terminal::supports_keyboard_enhancement(), Ok(true))
        && execute!(
            std::io::stdout(),
            PushKeyboardEnhancementFlags(KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES)
        )
        .is_ok();
    let first_run = !config.setup_done;
    let mut app = App::new(config);
    app.portfolio = holdings;
    if let Some(t) = ticker {
        app.ticker = t;
    }
    // Pictures, if this terminal can show them (WezTerm can).
    app.gfx = graphics::Gfx::new(graphics::detect(&app.config.graphics, cfg!(windows), |k| std::env::var(k).ok()));
    app.gfx.refresh_cell_size();
    app.anim = anim::Anim::new(anim::Anim::wanted(app.config.animations, std::env::var("SONTARA_ANIMATIONS").ok()));
    app.round_tabs = round_tabs(|k| std::env::var(k).ok());
    app.nerd_icons = nerd_icons(|k| std::env::var(k).ok());
    // The main window remembers its tabs; windows opened for one tab don't.
    let main_window = args.is_empty();
    if main_window && !app.config.tabs.is_empty() {
        let (tabs, active) = (app.config.tabs.clone(), app.config.active_tab);
        app.restore_session(&tabs, active);
    }
    if let Some(p) = solo {
        app.set_solo(p);
        // `sontara macro jobs`, `sontara oil stocks`: the page after the panel.
        if p == app::Panel::Oil {
            let word = args.get(1).map(|w| w.to_ascii_lowercase());
            match (args[0].to_ascii_lowercase().as_str(), word) {
                ("macro" | "eco" | "economy", w) => app.run(&format!("macro {}", w.unwrap_or_default())),
                ("congress" | "cong" | "capitol", w) => app.run(&format!("congress {}", w.unwrap_or_default())),
                (_, Some(w)) => app.run(&format!("oil {w}")),
                _ => {}
            }
        }
    } else if first_run {
        app.open_keys(true);
    }
    let hub = data::Hub::start(app.crypto_symbols(), app.stock_symbols());
    let result = match hub {
        Ok(hub) => run(&mut terminal, app, &hub, main_window),
        Err(e) => Err(e),
    };
    if enhanced {
        let _ = execute!(std::io::stdout(), PopKeyboardEnhancementFlags);
    }
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}

const USAGE: &str = "\
Usage: sontara [PANEL] [TICKER]

  sontara               the full terminal
  sontara dashboard TSLA every panel, on TSLA
  sontara chart TSLA    one panel, full size: watchlist, portfolio, chart, book, stats, news, movers
                        supply (sontara supply ANTHROPIC), company (sontara company NVDA)
                        or oil (sontara oil stocks: europe, reserves, stocks, ground)
                        or macro (sontara macro inflation: growth, jobs, income, debt, balance, europe, armenia)
                        or congress (sontara congress NVDA: stocks, people, or a ticker)
  sontara setup         add a Sontara icon that opens WezTerm straight into Sontara
                        (--kiosk on the device: restart if it quits, start at login)
  sontara --check-feeds test the data sources and API keys, then exit
  sontara --check-exchanges [BTC]
                        test every crypto exchange's book, trades and prices, then exit
  sontara --check-oil   test the oil stock and reserve sources, then exit
  sontara --check-macro test the World Bank, Eurostat and Armstat sources, then exit
  sontara --check-congress
                        test the Congress trade sources, then exit
  sontara --graphics    show whether charts are drawn as pictures here, and how
  sontara --version

Inside Sontara, Ctrl+T opens a new tab and `tab news TSLA` opens a panel in one;
`window news` opens a panel in a new terminal window instead.
";

/// `sontara --check-oil`: asks every oil source once and prints what came back.
fn check_oil() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let client = data::keycheck::client();
    println!("Asking EuroOilWatch, UKOilWatch, World Oil Monitor, JODI-Oil and Our World in Data…");
    println!("(JODI's yearly files are large; this can take a minute.)");
    match rt.block_on(oil::fetch(&client)) {
        Ok(r) => {
            println!("  fuel stocks: {} countries", r.countries.len());
            for c in r.countries.iter().take(5) {
                let days = c.average_days.map_or("not reported".into(), |d| format!("{d:.1} days"));
                println!("    {} {:<16} {days:>14}  {}  ({}, {})", c.code, c.name, c.level.name(), c.source, c.period);
            }
            if let Some(a) = &r.eu_average {
                println!("  EU average: petrol {:?}, diesel {:?}, jet {:?} days", a.petrol, a.diesel, a.jet);
            }
            println!("  strategic reserves: {} countries", r.reserves.len());
            for x in r.reserves.iter().take(5) {
                println!("    {} {:<16} {:>8} million barrels  ({})", x.code, x.country, oil::amount(x.mbbl), x.as_of);
            }
            if let Some(us) = &r.us {
                if let Some((d, v)) = us.spr.last() {
                    println!("  US SPR: {v:.1} million barrels ({d}), {} weeks of history", us.spr.len());
                }
                for w in &us.commercial {
                    println!("  US {}: {:.1} million barrels ({})", w.label, w.value, w.date);
                }
            }
            if let Some(h) = &r.hub {
                println!("  {} week ending {}: {} products", h.name, h.week_ending, h.stocks.len());
            }
            println!("  oil in storage (JODI): {} countries", r.stocks.len());
            for x in r.stocks.iter().take(5) {
                println!("    {} {:>8} million barrels  ({})", x.code, oil::amount(x.total_mbbl()), x.month);
            }
            for code in ["RU", "CN", "IL", "AM"] {
                match r.stock(code) {
                    Some(x) => println!("    {code} {:>8} million barrels  ({})", oil::amount(x.total_mbbl()), x.month),
                    None => println!("    {code} not reported to JODI"),
                }
            }
            println!("  oil in the ground: {} countries", r.proved.len());
            for x in r.proved.iter().take(5) {
                println!("    {} {:>8} million barrels  ({})", x.code, oil::amount(x.mbbl), x.year);
            }
            for p in &r.problems {
                println!("  problem: {p}");
            }
            Ok(())
        }
        Err(e) => {
            println!("  failed: {e}");
            std::process::exit(1);
        }
    }
}

/// `sontara --check-congress`: asks Capitol Trades (then the Congress
/// Trading Monitor) once and prints what came back.
fn check_congress() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let client = data::keycheck::client();
    println!("Asking Capitol Trades, then the Congress Trading Monitor…");
    match rt.block_on(congress::fetch(&client)) {
        Ok(r) => {
            println!("  Answered: {} ({} filings)", r.source, r.trades.len());
            for p in &r.problems {
                println!("  Skipped:  {p}");
            }
            if let Some((a, b)) = r.span() {
                println!("  Filed from {a} to {b}; {} late", r.late());
            }
            let (buys, sells) = r.flow();
            println!("  Bought about {}, sold about {}", congress::money(buys), congress::money(sells));
            for t in r.tickers().iter().take(5) {
                println!("    {:<6} {} buys, {} sells, {} members", t.ticker, t.buys, t.sells, t.people);
            }
            Ok(())
        }
        Err(e) => {
            println!("  Neither source answered: {e}");
            std::process::exit(1)
        }
    }
}

/// `sontara --check-macro`: asks the World Bank, Eurostat and Armstat once
/// and prints what came back.
fn check_macro() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    let client = data::keycheck::client();
    println!("Asking the World Bank, Eurostat and Armstat…");
    match rt.block_on(econ::fetch(&client)) {
        Ok(r) => {
            println!("  World Bank: {} economies", r.nations.len());
            for g in econ::Gauge::ALL {
                let ranked = r.ranked(g);
                let show = |c: &str| r.figure(g, c).map(|(v, p)| format!("{c} {} ({p})", econ::number(v, g.unit())));
                println!(
                    "    {:<16} {:>2} countries   highest {}   lowest {}",
                    g.name(),
                    ranked.len(),
                    ranked.first().and_then(|c| show(c)).unwrap_or_else(|| "–".into()),
                    ranked.last().and_then(|c| show(c)).unwrap_or_else(|| "–".into()),
                );
            }
            println!("  Eurostat, euro area: {} series", r.euro.len());
            for s in &r.euro {
                if let Some(p) = s.latest() {
                    println!(
                        "    {:<40} {:>6}  ({})",
                        s.label,
                        econ::number(p.value, "%"),
                        econ::period_name(&p.period)
                    );
                }
            }
            println!("  Eurostat, prices by country: {} countries", r.places.len());
            println!("  Armstat: {} series", r.armenia.len());
            for s in &r.armenia {
                if let Some(p) = s.latest() {
                    println!(
                        "    {:<40} {:>6}  ({})",
                        s.label,
                        econ::number(p.value, "%"),
                        econ::period_name(&p.period)
                    );
                }
            }
            for p in &r.problems {
                println!("  problem: {p}");
            }
            Ok(())
        }
        Err(e) => {
            println!("  failed: {e}");
            std::process::exit(1);
        }
    }
}

/// `sontara --check-exchanges ETH`: follows one coin on every crypto
/// exchange at once for up to 30 seconds and prints, per exchange, whether
/// its book, trades and price summary arrived.
fn check_exchanges(coin: &str) -> Result<()> {
    use data::venues::{self, ALL};
    use std::collections::HashMap;

    println!("Checking {coin} on {} exchanges for up to 30 seconds...", ALL.len());
    let hub = data::Hub::start(Vec::new(), Vec::new())?;
    hub.set_book_from(data::BookFrom::All);
    hub.set_book(Some(coin.to_string()));
    hub.set_compare(Some(coin.to_string()));

    #[derive(Default)]
    struct Seen {
        book: Option<String>,
        trades: usize,
        ticker: Option<String>,
        problem: Option<String>,
    }
    let mut seen: HashMap<data::Source, Seen> = HashMap::new();
    let done = |seen: &HashMap<data::Source, Seen>| {
        ALL.iter().all(|s| seen.get(s).is_some_and(|x| x.book.is_some() && x.trades > 0 && x.ticker.is_some()))
    };
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline && !done(&seen) {
        match hub.updates.recv_timeout(Duration::from_millis(500)) {
            Ok(data::Update::Book { book, source, .. }) => {
                let e = seen.entry(source).or_default();
                if e.book.is_none() {
                    e.book = Some(format!(
                        "{} bids, {} asks, best {} / {}",
                        book.bids.len(),
                        book.asks.len(),
                        book.best_bid().unwrap_or(0.0),
                        book.best_ask().unwrap_or(0.0)
                    ));
                }
            }
            Ok(data::Update::Prints { prints, source, .. }) => seen.entry(source).or_default().trades += prints.len(),
            Ok(data::Update::VenueTicker { source, result, .. }) => {
                let e = seen.entry(source).or_default();
                match result {
                    Ok(t) => {
                        e.ticker = Some(format!("last {} ({:+.2}%)", t.last, t.change_pct.unwrap_or(0.0)));
                    }
                    Err(err) => e.problem = Some(format!("prices: {err}")),
                }
            }
            Ok(data::Update::VenueFeed(source, data::FeedState::Down(msg))) => {
                seen.entry(source).or_default().problem = Some(msg);
            }
            Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => break,
        }
    }
    let mut all_ok = true;
    for s in ALL {
        let quote = venues::venue(s).map_or("", |v| v.quote());
        let e = seen.remove(&s).unwrap_or_default();
        let ok = e.book.is_some() && e.trades > 0 && e.ticker.is_some();
        all_ok &= ok;
        println!(
            "  {} {:<11} {coin}/{quote:<4} book: {}  trades: {}  {}{}",
            if ok { "ok " } else { "-- " },
            s.name(),
            e.book.unwrap_or_else(|| "none".into()),
            e.trades,
            e.ticker.unwrap_or_else(|| "no prices".into()),
            e.problem.map(|p| format!("  ({p})")).unwrap_or_default(),
        );
    }
    println!(
        "{}",
        if all_ok {
            "Every exchange answered."
        } else {
            "Some exchanges didn't answer fully. Quiet coins may simply have had no trades yet."
        }
    );
    Ok(())
}

/// `sontara --check-feeds`: connects to the data feeds without the full
/// screen, tests any stored API keys, and prints what happens in plain
/// words. Handy when prices don't show up.
fn check_feeds() -> Result<()> {
    use secrets::KeyName;

    let crypto = vec!["BTC".to_string(), "ETH".to_string()];
    let stocks = vec!["AAPL".to_string(), "MSFT".to_string()];
    println!("Checking the feeds with {crypto:?} and {stocks:?} for up to 60 seconds...");
    let hub = data::Hub::start(crypto, stocks)?;
    // The order book feed follows one ticker: test it with Bitcoin.
    hub.set_book(Some("BTC".into()));
    let (mut book_seen, mut prints_seen) = (false, 0);

    let value = |k| secrets::load(k).ok().flatten().map(|(v, _)| v);
    let mut pending = 0;
    match (value(KeyName::AlpacaId), value(KeyName::AlpacaSecret)) {
        (Some(key_id), Some(secret)) => {
            hub.request(data::Request::CheckAlpaca { key_id, secret });
            pending += 1;
        }
        _ => println!("  Alpaca: no keys stored, skipped (add them with the keys command)"),
    }
    match value(KeyName::Finnhub) {
        Some(key) => {
            hub.request(data::Request::CheckFinnhub { key });
            pending += 1;
        }
        None => println!("  Finnhub: no key stored, skipped (add it with the keys command)"),
    }

    for (symbol, range) in [("AAPL", command::Range::Year1), ("BTC", command::Range::Day1)] {
        hub.request(data::Request::History { symbol: symbol.into(), range });
        pending += 1;
    }
    for symbol in ["AAPL", "BTC"] {
        hub.request(data::Request::News { symbol: symbol.into() });
        pending += 1;
    }
    hub.request(data::Request::Movers);
    hub.request(data::Request::Fundamentals { symbol: "AAPL".into() });
    pending += 2;
    // The supply chain sources: NVIDIA's latest 10-K from SEC EDGAR, and
    // Finnhub's supplier lists (paid plans).
    let config = Config::load().unwrap_or_default();
    hub.request(data::Request::Filing { symbol: "NVDA".into(), contact: config.sec_contact() });
    hub.request(data::Request::Peers { symbol: "NVDA".into() });
    // The company view: quarterly numbers, then the revenue split and outlook.
    hub.request(data::Request::Company { symbol: "NVDA".into(), contact: config.sec_contact() });
    pending += 4;

    // Annual reports are a few MB, so allow time for one to download.
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut quotes = 0;
    let mut seen = std::collections::HashSet::new();
    while std::time::Instant::now() < deadline && (seen.len() < 4 || pending > 0 || !book_seen || prints_seen == 0) {
        match hub.updates.recv_timeout(Duration::from_millis(500)) {
            Ok(data::Update::Quote { symbol, price, change_pct, source }) => {
                quotes += 1;
                if seen.insert(symbol.clone()) {
                    println!("  {symbol:<5} {price:>12.2}  {change_pct:+.2}%  from {}", source.name());
                }
            }
            Ok(data::Update::Feed(feed, state)) => println!("  {} feed: {state:?}", feed.name()),
            Ok(data::Update::BookFeed(state)) => println!("  order book feed: {state:?}"),
            Ok(
                data::Update::VenueFeed(..)
                | data::Update::VenueTicker { .. }
                | data::Update::Oil(_)
                | data::Update::Macro(_)
                | data::Update::Congress(_)
                | data::Update::BondYield(_)
                | data::Update::Chat { .. }
                | data::Update::Logo { .. },
            ) => {}
            Ok(data::Update::Book { symbol, book, source }) => {
                if !book_seen {
                    book_seen = true;
                    let (bid, ask) = (book.best_bid().unwrap_or(0.0), book.best_ask().unwrap_or(0.0));
                    println!(
                        "  {symbol} order book from {}: {} bids, {} asks, best {bid} / {ask}",
                        source.name(),
                        book.bids.len(),
                        book.asks.len()
                    );
                }
            }
            Ok(data::Update::Prints { symbol, prints, source }) => {
                prints_seen += prints.len();
                if prints_seen == prints.len() {
                    let p = prints[0];
                    println!("  {symbol} first trade from {}: {} @ {} ({:?})", source.name(), p.size, p.price, p.side);
                }
            }
            Ok(data::Update::KeyCheck { key, result }) => {
                pending -= 1;
                let name = if key == KeyName::Finnhub { "Finnhub" } else { "Alpaca" };
                match result {
                    Ok(()) => println!("  {name} keys work."),
                    Err(e) => println!("  {name}: {e}"),
                }
            }
            Ok(data::Update::History { symbol, range, result }) => {
                pending -= 1;
                match result {
                    Ok(h) => println!(
                        "  {symbol} {} chart: {} candles from {}",
                        range.label(),
                        h.candles.len(),
                        h.source.name()
                    ),
                    Err(e) => println!("  {symbol} {} chart: {e}", range.label()),
                }
            }
            Ok(data::Update::News { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(n) => println!(
                        "  {symbol} news: {} headlines from {}, newest: {}",
                        n.items.len(),
                        n.source.name(),
                        n.items[0].title
                    ),
                    Err(e) => println!("  {symbol} news: {e}"),
                }
            }
            Ok(data::Update::Fundamentals { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(f) => println!(
                        "  {symbol} fundamentals: P/E {:?}, market cap {:?}, next earnings {:?}",
                        f.pe,
                        f.market_cap,
                        f.earnings.map(|e| e.date)
                    ),
                    Err(e) => println!("  {symbol} fundamentals: {e}"),
                }
            }
            Ok(data::Update::Filing { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(f) => {
                        println!("  {symbol} {} filed {}: {} supply chain sentences", f.form, f.date, f.findings.len());
                        for x in f.findings.iter().take(3) {
                            let names =
                                if x.names.is_empty() { String::new() } else { format!(" [{}]", x.names.join(", ")) };
                            println!("    {:?}{names}: {}", x.kind, x.text.chars().take(160).collect::<String>());
                        }
                    }
                    Err(e) => println!("  {symbol} SEC filing: {e}"),
                }
            }
            Ok(data::Update::Peers { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(p) => println!("  {symbol} Finnhub supply chain: {} companies", p.len()),
                    Err(e) => println!("  {symbol} Finnhub supply chain: {e}"),
                }
            }
            Ok(data::Update::Financials { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(f) => {
                        let last = f.quarters.last();
                        println!(
                            "  {symbol} company facts: {} quarters, latest {} sales {:?}, {} recent filings",
                            f.quarters.len(),
                            last.map(|q| f.quarter_label(q.end)).unwrap_or_default(),
                            last.and_then(|q| q.revenue),
                            f.events.len()
                        );
                    }
                    Err(e) => println!("  {symbol} company facts: {e}"),
                }
            }
            Ok(data::Update::Breakdown { symbol, result }) => {
                pending -= 1;
                match result {
                    Ok(b) => {
                        let groups: Vec<String> =
                            b.groups.iter().map(|g| format!("{} ({})", g.title, g.slices.len())).collect();
                        println!(
                            "  {symbol} {} filed {}: {}; {} outlook sentences, {} announcements",
                            b.form,
                            b.filed,
                            if groups.is_empty() { "no revenue split".into() } else { groups.join(", ") },
                            b.outlook.len(),
                            b.highlights.len()
                        );
                        for n in &b.notes {
                            println!("    {n}");
                        }
                    }
                    Err(e) => println!("  {symbol} revenue split: {e}"),
                }
            }
            Ok(data::Update::Movers(result)) => {
                pending -= 1;
                match result {
                    Ok(m) => println!("  movers: {} gainers, {} losers", m.gainers.len(), m.losers.len()),
                    Err(e) => println!("  movers: {e}"),
                }
            }
            Err(_) => {}
        }
    }
    let got = |list: &[&str]| list.iter().any(|s| seen.contains(*s));
    println!("Crypto: {}", if got(&["BTC", "ETH"]) { "prices arrived." } else { "no prices. See the messages above." });
    println!(
        "Stocks: {}",
        if got(&["AAPL", "MSFT"]) { "prices arrived." } else { "no prices. See the messages above." }
    );
    println!(
        "Order book: {}",
        if book_seen {
            format!("live, {prints_seen} trades seen.")
        } else {
            "no order book. See the messages above.".into()
        }
    );
    let _ = quotes;
    Ok(())
}

/// Rounded tab ends need Powerline glyphs, which WezTerm always has.
/// `SONTARA_ROUND_TABS=0` or `1` overrides the guess.
fn round_tabs(env: impl Fn(&str) -> Option<String>) -> bool {
    match env("SONTARA_ROUND_TABS").as_deref() {
        Some("0" | "off" | "false" | "no") => false,
        Some("1" | "on" | "true" | "yes") => true,
        _ => env("TERM_PROGRAM").is_some_and(|v| v == "WezTerm") || env("WEZTERM_PANE").is_some(),
    }
}

/// Icons in the palette come from the Nerd Font symbols, which WezTerm
/// bundles; elsewhere plain Unicode stands in. `SONTARA_ICONS=nerd` or
/// `plain` overrides the guess (for a terminal with a Nerd Font set up).
fn nerd_icons(env: impl Fn(&str) -> Option<String>) -> bool {
    match env("SONTARA_ICONS").as_deref() {
        Some("nerd" | "1" | "on") => true,
        Some("plain" | "0" | "off") => false,
        _ => env("TERM_PROGRAM").is_some_and(|v| v == "WezTerm") || env("WEZTERM_PANE").is_some(),
    }
}

fn run(terminal: &mut ratatui::DefaultTerminal, mut app: App, hub: &data::Hub, main_window: bool) -> Result<()> {
    let mut screen = graphics::Screen::new(app.gfx.protocol, ui::background(&app.config.theme));
    let result = run_loop(terminal, &mut app, hub, &mut screen);
    if main_window {
        // Open the same tabs next time.
        let mut config = config::Config::load().unwrap_or_else(|_| app.config.clone());
        config.tabs = app.session();
        config.active_tab = app.active;
        config.recent = app.config.recent.clone();
        let _ = config.save();
    }
    // Leave no pictures behind on the way out.
    let _ = screen.forget(&mut std::io::stdout());
    result
}

fn run_loop(
    terminal: &mut ratatui::DefaultTerminal,
    app: &mut App,
    hub: &data::Hub,
    screen: &mut graphics::Screen,
) -> Result<()> {
    while !app.should_quit {
        // Take every update that arrived since the last frame.
        while let Ok(u) = hub.updates.try_recv() {
            app.on_update(u);
        }
        // The watchlist or open ticker may have changed, and charts may need
        // loading or refreshing. Both are cheap when nothing changed.
        hub.set_symbols(app.crypto_symbols(), app.stock_symbols());
        let book = app.book_symbol();
        let fast = book.is_some();
        hub.set_book_from(app.book_from());
        hub.set_book(book);
        hub.set_compare(app.compare_symbol());
        app.request_history();
        app.request_news_and_movers();
        for r in app.outbox.drain(..) {
            hub.request(r);
        }
        if app.gfx.enabled() {
            app.gfx.refresh_cell_size();
        }
        terminal.draw(|f| ui::draw(f, app))?;
        // Pictures go out after the text, over the cells left for them. When
        // one is taken away, clear so the next frame redraws what was under it.
        let size = terminal.size()?;
        if screen.present(app.gfx.take(), size, &mut std::io::stdout().lock())? {
            terminal.clear()?;
        }
        // Wake at least 4 times a second so live prices can redraw, 10 times
        // a second while the order book is on screen,
        // and about 30 times a second while something animates.
        let now = std::time::Instant::now();
        let wait = if app.anim.busy(now) || app.flow_animating(now) || ui::chrome::moving(app, now) {
            33
        } else if fast {
            100
        } else {
            250
        };
        if event::poll(Duration::from_millis(wait))? {
            match event::read()? {
                // Windows reports key presses and releases; only act on presses.
                Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key),
                Event::Mouse(m) => app.on_mouse(m),
                Event::Paste(text) => app.on_paste(&text),
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{Terminal, backend::TestBackend};

    /// Renders the screen at a given size, so layout changes can be checked
    /// without a real terminal. `cargo test -- --nocapture` prints them.
    fn render(w: u16, h: u16, app: &mut App) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        let pictures = app.gfx.take();
        // SONTARA_SNAPSHOT=dir writes a coloured HTML copy of each screen,
        // for looking at the design without a terminal.
        if let Ok(dir) = std::env::var("SONTARA_SNAPSHOT") {
            let name = std::thread::current().name().unwrap_or("screen").replace("::", "_");
            let _ = std::fs::write(format!("{dir}/{name}-{w}x{h}.html"), snapshot_html(&buf, &pictures));
        }
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n").collect()
    }

    /// Like `render`, but the snapshot file gets `name`.
    fn render_named(name: &str, w: u16, h: u16, app: &mut App) -> String {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| ui::draw(f, app)).unwrap();
        let buf = term.backend().buffer().clone();
        let pictures = app.gfx.take();
        if let Ok(dir) = std::env::var("SONTARA_SNAPSHOT") {
            let _ = std::fs::write(format!("{dir}/{name}.html"), snapshot_html(&buf, &pictures));
        }
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n").collect()
    }

    /// The screen as HTML, with any pictures laid over their cells.
    fn snapshot_html(buf: &ratatui::buffer::Buffer, pictures: &[graphics::Picture]) -> String {
        use ratatui::style::Color;
        let css = |c: Color, fallback: &str| match c {
            Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
            Color::Black => "#000".into(),
            Color::White => "#fff".into(),
            Color::Gray => "#c0c0c0".into(),
            Color::DarkGray => "#777".into(),
            Color::LightGreen => "#5f5".into(),
            Color::LightRed => "#f55".into(),
            Color::Yellow => "#cc0".into(),
            _ => fallback.into(),
        };
        let mut out = String::from(
            "<html><head><meta charset='utf-8'></head><body style='background:#040407;margin:0'><div style='position:relative;margin:8px;font:15px/1.15 \"DejaVu Sans Mono\",\"Symbols Nerd Font Mono\",monospace'><pre style='font:inherit;color:#dadad4;margin:0'>",
        );
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                let c = &buf[(x, y)];
                let sym = match c.symbol() {
                    "<" => "&lt;",
                    ">" => "&gt;",
                    "&" => "&amp;",
                    s => s,
                };
                let bold = if c.modifier.contains(ratatui::style::Modifier::BOLD) { "font-weight:bold;" } else { "" };
                out += &format!(
                    "<span style='color:{};background:{};{bold}'>{sym}</span>",
                    css(c.fg, "inherit"),
                    css(c.bg, "transparent")
                );
            }
            out.push('\n');
        }
        out += "</pre>";
        for p in pictures {
            let png = graphics::base64(&p.pixmap.encode_png().unwrap());
            let r = p.rect;
            out += &format!(
                "<img src='data:image/png;base64,{png}' style='position:absolute;left:{}ch;top:{:.3}em;width:{}ch;height:{:.3}em'>",
                r.x,
                r.y as f32 * 1.15,
                r.width,
                r.height as f32 * 1.15
            );
        }
        out + "</div></body></html>"
    }

    #[test]
    fn every_window_size_draws() {
        for (w, h) in [(170, 45), (120, 35), (80, 24), (40, 12)] {
            let mut app = App::new(Config::default());
            let screen = render(w, h, &mut app);
            println!("--- {w}x{h} ---\n{screen}");
            assert!(screen.contains("◒"), "top bar missing at {w}x{h}");
            assert!(w < 50 || screen.contains("sontara"), "logo missing at {w}x{h}");
        }
    }

    /// A made-up company ("Example Robotics", ticker EXR) with every part
    /// of the company view filled in. Fictional on purpose: tests and
    /// previews shouldn't put invented numbers next to a real name.
    fn sample_company(app: &mut App) {
        use crate::data::financials::*;
        use crate::data::news::{Headline, News};
        use crate::data::{Feed, FeedState, Source, Update};
        use chrono::NaiveDate;
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let ends = [
            "2023-03-31",
            "2023-06-30",
            "2023-09-30",
            "2023-12-31",
            "2024-03-31",
            "2024-06-30",
            "2024-09-30",
            "2024-12-31",
            "2025-03-31",
            "2025-06-30",
            "2025-09-30",
            "2025-12-31",
            "2026-03-31",
            "2026-06-30",
            "2026-09-30",
        ];
        let revenue = [6.1, 6.6, 7.0, 7.9, 7.6, 8.3, 9.1, 10.4, 10.1, 11.2, 12.4, 14.0, 13.6, 14.9, 16.3];
        let net = [0.4, 0.6, 0.7, 1.1, -0.3, 0.9, 1.4, 2.0, 1.7, 2.1, 2.6, 3.2, 2.9, 3.4, 4.0];
        let quarters = ends
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let r = revenue[i] * 1e9;
                let gm = 0.55 + i as f64 * 0.005;
                Period {
                    start: None,
                    end: d(e),
                    revenue: Some(r),
                    gross: Some(r * gm),
                    operating: Some(r * (gm - 0.36) + net[i] * 0.1e9),
                    net: Some(net[i] * 1e9),
                    eps: Some(net[i] / 2.4),
                    rnd: Some(r * 0.14),
                    cash_ops: Some(r * 0.24),
                    capex: Some(r * 0.06),
                    buybacks: Some(r * (0.05 + i as f64 * 0.004)),
                    dividends: Some(0.35e9 + i as f64 * 0.01e9),
                    shares: Some(2.52e9 - i as f64 * 0.009e9),
                    cash: Some(9e9 + i as f64 * 0.45e9),
                    debt: Some(12e9 - i as f64 * 0.25e9),
                    derived: e.ends_with("12-31"),
                }
            })
            .collect();
        let events = [
            ("2026-11-24", "8-K", "Signed a major agreement"),
            ("2026-11-05", "10-Q", "Quarterly report"),
            ("2026-11-04", "8-K", "Reported results"),
            ("2026-09-15", "8-K", "Leadership or board change"),
            ("2026-08-05", "8-K", "Reported results"),
        ]
        .into_iter()
        .map(|(date, form, what)| Event {
            date: d(date),
            form: form.into(),
            what: what.into(),
            url: "https://www.sec.gov/".into(),
        })
        .collect();
        let fin = Financials {
            name: "EXAMPLE ROBOTICS CORP".into(),
            currency: "USD".into(),
            fy_end_month: 12,
            quarters,
            years: Vec::new(),
            shares: Some((2.4e9, d("2026-10-20"))),
            events,
            next_report: Some(NextReport::Scheduled(Estimate {
                date: chrono::Utc::now().date_naive() + chrono::Duration::days(62),
                hour: "amc".into(),
                eps: Some(1.41),
                revenue: Some(17.4e9),
            })),
            surprises: [(1.02, 0.95), (1.06, 1.08), (1.2, 1.1), (1.42, 1.31)]
                .into_iter()
                .enumerate()
                .map(|(i, (a, e))| Surprise { period: d(ends[11 + i]), actual: a, estimate: e })
                .collect(),
            ratings: (0..6)
                .map(|m| Ratings {
                    month: d(&format!("2026-{:02}-01", 7 + m)),
                    strong_buy: 9 + m,
                    buy: 14 + m / 2,
                    hold: 8 - m.min(3),
                    sell: 2,
                    strong_sell: 1 - m.min(1),
                })
                .collect(),
            insiders: vec![
                InsiderTrade {
                    name: "Lee Morgan (CEO)".into(),
                    date: d("2026-11-18"),
                    shares: -40_000.0,
                    price: Some(90.1),
                },
                InsiderTrade {
                    name: "Park Robin (director)".into(),
                    date: d("2026-11-10"),
                    shares: 5_000.0,
                    price: Some(84.0),
                },
                InsiderTrade {
                    name: "Diaz Sam (CFO)".into(),
                    date: d("2026-09-02"),
                    shares: -12_000.0,
                    price: Some(78.5),
                },
            ],
            filings_url: "https://www.sec.gov/".into(),
            notes: Vec::new(),
        };
        let slice = |name: &str, v: f64, p: f64| Slice { name: name.into(), value: v * 1e9, prior: Some(p * 1e9) };
        let quote = |text: &str| Quote {
            text: text.into(),
            source: "8-K earnings release, 2026-11-04".into(),
            url: "https://www.sec.gov/".into(),
        };
        let b = Breakdown {
            form: "10-Q".into(),
            filed: "2026-11-05".into(),
            url: String::new(),
            end: Some(d("2026-09-30")),
            months: 3,
            groups: vec![
                Group {
                    title: "By product",
                    total: Some(16.3e9),
                    slices: vec![
                        slice("Warehouse robots", 8.4, 6.1),
                        slice("Software", 4.3, 3.0),
                        slice("Services", 2.3, 2.1),
                        slice("Spare parts", 1.3, 1.2),
                    ],
                },
                Group {
                    title: "By region",
                    total: Some(16.3e9),
                    slices: vec![
                        slice("United States", 7.6, 5.6),
                        slice("Europe", 3.9, 3.1),
                        slice("China", 2.6, 2.4),
                        slice("Japan", 1.3, 0.9),
                        slice("Other", 0.9, 0.4),
                    ],
                },
            ],
            outlook: vec![
                quote("For the fourth quarter, revenue is expected to be $17.6 billion, plus or minus 2%."),
                quote("Gross margin is expected to be 63.5%, plus or minus 50 basis points."),
            ],
            highlights: vec![
                quote("Unveiled the Atlas 3 picking arm, which will begin shipping to customers in the first quarter."),
                quote("Announced a partnership with a European grocery chain to automate 40 distribution centers."),
            ],
            notes: Vec::new(),
        };
        let now = chrono::Utc::now().timestamp();
        let items = vec![
            Headline {
                time: now - 3600 * 20,
                title: "Example Robotics plans a home robot for 2027, its chief executive says".into(),
                publisher: "Newswire".into(),
                url: "https://example.com/a".into(),
                related: vec!["EXR".into()],
            },
            Headline {
                time: now - 3600 * 50,
                title: "Example Robotics shares rise after analyst upgrade".into(),
                publisher: "Newswire".into(),
                url: "https://example.com/b".into(),
                related: vec!["EXR".into()],
            },
        ];
        app.on_update(Update::Financials { symbol: "EXR".into(), result: Ok(fin) });
        app.on_update(Update::Breakdown { symbol: "EXR".into(), result: Ok(b) });
        app.on_update(Update::News { symbol: "EXR".into(), result: Ok(News { items, source: Source::Finnhub }) });
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        app.on_update(Update::Quote { symbol: "EXR".into(), price: 92.40, change_pct: 1.8, source: Source::Alpaca });
        // Five years of weekly prices, for valuation against its own past.
        let start = d("2021-12-03").and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
        let candles = (0..260)
            .map(|w| {
                let x = w as f64;
                let c = 38.0 + x * 0.2 + (x / 9.0).sin() * 6.0 + (x / 31.0).sin() * 9.0;
                data::history::Candle::flat(start + w * 7 * 86_400, c)
            })
            .collect();
        let history = data::history::History { candles, source: Source::Yahoo };
        app.on_update(Update::History { symbol: "EXR".into(), range: command::Range::Year5, result: Ok(history) });
    }

    #[test]
    fn congress_view_lists_trades_stocks_and_members() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut app = App::new(Config::default());
        app.run("congress");
        assert_eq!(app.focus, app::Panel::Oil);
        app.request_news_and_movers();
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Congress)));
        assert!(!app.outbox.iter().any(|r| matches!(r, data::Request::Macro | data::Request::Oil)));
        let loading = render_named("congress-loading", 200, 50, &mut app);
        assert!(loading.contains("Asking Capitol Trades"), "{loading}");
        app.on_update(data::Update::Congress(Ok(congress::sample())));
        let screen = render_named("congress-trades", 200, 50, &mut app);
        for want in ["Latest trades", "Stocks", "Members", "filings", "bought", "BUY", "NVDA", "Data:"] {
            assert!(screen.contains(want), "missing {want}\n{screen}");
        }
        assert_eq!(app.tab_title(app.active), "Congress · trades");
        // → walks the pages; Enter on a stock lists only its trades; Esc clears.
        app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        let screen = render_named("congress-stocks", 200, 50, &mut app);
        assert!(screen.contains("buys") && screen.contains("people"), "{screen}");
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        let only = app.oil.as_ref().and_then(|v| v.filter.clone()).expect("a stock is picked");
        assert_eq!(app.oil.as_ref().and_then(|v| v.congress), Some(congress::Page::Trades));
        assert!(app.congress_items().len() < congress::sample().trades.len());
        assert_eq!(app.session(), ["congress-dashboard trades"]);
        app.on_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(app.oil.as_ref().is_some_and(|v| v.filter.is_none()), "Esc clears {only} first");
        app.run("congress people");
        let screen = render_named("congress-members", 200, 50, &mut app);
        assert!(screen.contains("Marjorie Vale") || screen.contains("Priya Raman"), "{screen}");
        // A typed ticker filters the trades; a saved tab opens again.
        app.run("congress nvda");
        assert_eq!(app.oil.as_ref().and_then(|v| v.filter.clone()).as_deref(), Some("NVDA"));
        let saved = app.session();
        app.restore_session(&saved, 0);
        assert_eq!(app.oil.as_ref().and_then(|v| v.congress), Some(congress::Page::Trades));
        // A failed refresh keeps the trades on screen.
        app.on_update(data::Update::Congress(Err("offline".into())));
        assert!(matches!(app.congress_data.as_ref().map(|c| &c.state), Some(app::Load::Ready(_))));
    }

    #[test]
    fn macro_view_walks_pages_and_into_oil() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut app = App::new(Config::default());
        app.run("macro");
        assert_eq!(app.focus, app::Panel::Oil);
        app.request_news_and_movers();
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Macro)), "macro asks for its own data");
        assert!(!app.outbox.iter().any(|r| matches!(r, data::Request::Oil)), "and not the oil sources");
        let loading = render_named("macro-loading", 200, 50, &mut app);
        assert!(loading.contains("Asking the World Bank"), "{loading}");
        app.on_update(data::Update::Macro(Ok(econ::sample())));
        let screen = render_named("macro-growth", 200, 50, &mut app);
        for want in ["Growth", "Prices", "Energy", "Armenia", "median", "Georgia", "Data:"] {
            assert!(screen.contains(want), "missing {want}\n{screen}");
        }
        app.run("macro inflation");
        let screen = render_named("macro-inflation", 200, 50, &mut app);
        assert!(screen.contains("Argentina") && screen.contains("Central banks"), "{screen}");
        app.run("macro europe");
        let screen = render_named("macro-europe", 200, 50, &mut app);
        assert!(screen.contains("Euro area") && screen.contains("Germany"), "{screen}");
        app.run("macro armenia");
        let screen = render_named("macro-armenia", 200, 50, &mut app);
        for want in ["Armstat", "Consumer prices", "Georgia", "Azerbaijan", "Armenia and neighbours"] {
            assert!(screen.contains(want), "missing {want}\n{screen}");
        }
        assert_eq!(app.tab_title(app.active), "Macro · armenia");
        assert_eq!(app.session(), ["macro-dashboard armenia"]);
        // → walks on into the oil maps; ← comes back.
        app.on_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(app.oil.as_ref().is_some_and(|v| v.page.is_none() && v.scope == oil::Scope::Europe));
        app.request_news_and_movers();
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Oil)));
        assert_eq!(app.tab_title(app.active), "Oil · Europe");
        app.on_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
        assert_eq!(app.oil.as_ref().and_then(|v| v.page), Some(econ::Page::Armenia));
        // A saved tab opens again on the same page.
        app.run("macro jobs");
        let saved = app.session();
        app.restore_session(&saved, 0);
        assert_eq!(app.oil.as_ref().and_then(|v| v.page), Some(econ::Page::Gauge(econ::Gauge::Jobs)));
        // A failed refresh keeps the figures on screen.
        app.on_update(data::Update::Macro(Err("offline".into())));
        let kept = render_named("macro-kept", 200, 50, &mut app);
        assert!(kept.contains("workforce") || kept.contains("Georgia"), "{kept}");
        app.run("macro nonsense");
        assert!(app.status.is_error && app.status.text.contains("Unknown page"));
    }

    #[test]
    fn oil_view_draws_map_tanks_and_reserves() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};
        let mut app = App::new(Config::default());
        app.run("oil");
        assert_eq!(app.focus, app::Panel::Oil);
        app.request_news_and_movers();
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Oil)));
        app.on_update(data::Update::Oil(Ok(oil::sample())));
        let screen = render_named("oil-europe-text", 200, 50, &mut app);
        println!("{screen}");
        for want in [
            "Oil · days of fuel",
            "Europe",
            "EU average",
            "United Kingdom",
            "Average cover",
            "Petrol",
            "ARA hub",
            "GB 24",
            "HR 34",
            "┆ 90-day IEA line",
        ] {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        assert!(screen.chars().any(|c| ('\u{2801}'..='\u{28ff}').contains(&c)), "the map is drawn in Braille");

        // Down picks the next country; right turns to the world maps.
        app.on_key(KeyEvent::from(KeyCode::Down));
        let screen = render(200, 50, &mut app);
        assert!(screen.contains("Croatia"), "{screen}");
        app.on_key(KeyEvent::from(KeyCode::Right));
        assert_eq!(app.oil.as_ref().unwrap().scope, oil::Scope::Reserves);
        let screen = render_named("oil-world-text", 200, 50, &mut app);
        // China first: the EIA's estimate, its note and oil in the ground.
        for want in
            ["strategic reserves", "Strategic reserve", "China", "estimate", "publishes no reserve", "In the ground"]
        {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        assert_eq!(app.tab_title(app.active), "Oil · Reserves");
        assert_eq!(app.session(), ["oil-dashboard reserves"]);
        // The US card has the SPR's history and the weekly stocks.
        app.oil.as_mut().unwrap().sel = app.oil_items().iter().position(|c| c == "US").unwrap();
        let screen = render(200, 50, &mut app);
        for want in ["United States", "SPR", "% full", "Commercial stocks"] {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        app.run("oil stocks");
        let screen = render_named("oil-stocks-text", 200, 50, &mut app);
        for want in ["oil in storage", "Oil in storage", "Crude", "Fuels", "JODI"] {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        app.run("oil ground");
        let screen = render_named("oil-ground-text", 200, 50, &mut app);
        assert!(screen.contains("In the ground (proved)") && screen.contains("Venezuela"), "{screen}");
        // Armenia and Israel publish nothing for this map but can be picked.
        let items = app.oil_items();
        assert!(items.contains(&"AM".to_string()) && items.contains(&"IL".to_string()));
        let at = items.iter().position(|c| c == "AM").unwrap();
        app.oil.as_mut().unwrap().sel = at;
        let screen = render(200, 50, &mut app);
        assert!(screen.contains("Armenia") && screen.contains("Armenia produces no oil"), "{screen}");
        assert_eq!(app.session(), ["oil-dashboard ground"]);

        // Pictures on WezTerm.
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 18);
        app.oil.as_mut().unwrap().sel = 0;
        let _ = render_named("oil-ground-pixels", 200, 50, &mut app);
        app.run("oil stocks");
        let _ = render_named("oil-stocks-pixels", 200, 50, &mut app);
        app.run("oil reserves");
        let _ = render_named("oil-world-pixels", 200, 50, &mut app);
        app.run("oil europe");
        let _ = render_named("oil-europe-pixels", 200, 50, &mut app);
        let mut term = Terminal::new(TestBackend::new(200, 50)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let slots: Vec<_> = app.gfx.take().iter().map(|p| p.slot).collect();
        assert!(slots.contains(&graphics::Slot::OilMap) && slots.contains(&graphics::Slot::OilTanks));

        // Esc closes it; typing a ticker does too.
        app.on_key(KeyEvent::from(KeyCode::Esc));
        assert!(app.oil.is_none() && app.focus == app::Panel::Chart);
        app.run("oil world");
        app.run("AAPL");
        assert!(app.oil.is_none());

        // Small windows and the one-panel window still draw.
        for (w, h) in [(120, 35), (80, 24)] {
            let mut app = App::new(Config::default());
            app.set_solo(app::Panel::Oil);
            app.on_update(data::Update::Oil(Ok(oil::sample())));
            let s = render(w, h, &mut app);
            assert!(s.contains("Oil"), "{w}x{h}\n{s}");
        }
        // A failed load says so.
        let mut app = App::new(Config::default());
        app.run("oil");
        app.on_update(data::Update::Oil(Err("No oil source answered.".into())));
        assert!(render(160, 40, &mut app).contains("Couldn't load the oil figures"));
    }

    #[test]
    fn company_view_draws_numbers_split_and_plans() {
        let mut app = App::new(Config::default());
        app.run("company exr");
        assert_eq!(app.focus, app::Panel::Company);
        assert_eq!(app.ticker, "EXR");
        assert!(matches!(app.outbox.as_slice(), []), "requests go out with the frame");
        app.request_news_and_movers();
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Company { symbol, .. } if symbol == "EXR")));
        sample_company(&mut app);
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        for want in [
            "Company · EXR",
            "Q3 2026",
            "Sales and profit by quarter",
            "Margins",
            "Key numbers",
            "Where sales come from",
            "Warehouse robots",
            "What's next",
            "Analysts expect",
            "Outlook",
            "Products and plans",
            "home robot",
            "Recent filings",
            "Signed a major agreement",
        ] {
            assert!(screen.contains(want), "missing {want:?}");
        }
        assert!(!screen.contains("analyst upgrade"), "price headlines aren't plans");
        // Market value: 2.4B shares × $92.40.
        assert!(screen.contains("$221.8B"), "live market value");

        // Pictures on WezTerm and other image terminals.
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 17);
        let _ = render_named("company-pixels", 170, 45, &mut app);
        let mut term = Terminal::new(TestBackend::new(170, 45)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let slots: Vec<_> = app.gfx.take().iter().map(|p| p.slot).collect();
        assert!(slots.contains(&graphics::Slot::CompanyBars) && slots.contains(&graphics::Slot::CompanyMargins));

        // The cash page: cash flow, cash and debt, payouts, share count.
        let key = |c| ratatui::crossterm::event::KeyEvent::from(c);
        use ratatui::crossterm::event::KeyCode;
        app.on_key(key(KeyCode::Right));
        assert_eq!(app.company.as_ref().unwrap().page, app::CompanyPage::Cash);
        let screen = render_named("company-cash-pixels", 170, 45, &mut app);
        for want in [
            "Cash flow by quarter",
            "Cash and debt",
            "Paid to shareholders",
            "Share count",
            "In plain words",
            "Net cash",
            "Fewer shares",
            "dividends",
        ] {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        let mut term = Terminal::new(TestBackend::new(170, 45)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let slots: Vec<_> = app.gfx.take().iter().map(|p| p.slot).collect();
        assert!(slots.contains(&graphics::Slot::CompanyThird) && slots.contains(&graphics::Slot::CompanyFourth));
        // The market page: valuation history, forecasts, ratings, insiders.
        app.on_key(key(KeyCode::Right));
        assert_eq!(app.company.as_ref().unwrap().page, app::CompanyPage::Market);
        let screen = render_named("company-market-pixels", 170, 45, &mut app);
        for want in [
            "Price to sales, against its own history",
            "median",
            "Earnings per share against forecasts",
            "What analysts say",
            "Cheap or dear?",
            "Insider trades",
            "Lee Morgan",
        ] {
            assert!(screen.contains(want), "missing {want:?}\n{screen}");
        }
        // Round the pages back to the start.
        app.on_key(key(KeyCode::Right));
        assert_eq!(app.company.as_ref().unwrap().page, app::CompanyPage::Overview);

        // The list: down moves the highlight, Esc closes the view.
        app.on_key(key(KeyCode::Down));
        assert_eq!(app.company.as_ref().unwrap().sel, 1);
        // Typing another ticker keeps the view and follows it.
        app.run("ABC");
        assert!(app.company.is_some() && app.focus == app::Panel::Company && app.ticker == "ABC");
        app.on_key(key(KeyCode::Esc));
        assert!(app.company.is_none() && app.focus == app::Panel::Chart);

        // Smaller windows and the one-panel window still draw.
        for (w, h) in [(120, 35), (80, 24)] {
            let mut app = App::new(Config::default());
            app.run("company EXR");
            sample_company(&mut app);
            let s = render(w, h, &mut app);
            assert!(s.contains("Sales and profit"), "{w}x{h}\n{s}");
            for page in ["cash", "market"] {
                app.run(&format!("company EXR {page}"));
                let s = render(w, h, &mut app);
                assert!(s.contains(if page == "cash" { "Cash flow" } else { "Price to sales" }), "{page} {w}x{h}\n{s}");
            }
        }
        let mut app = App::new(Config::default());
        app.ticker = "EXR".into();
        app.set_solo(app::Panel::Company);
        sample_company(&mut app);
        let s = render_named("company-text", 170, 45, &mut app);
        assert!(s.contains("Where sales come from"));
        app.company.as_mut().unwrap().page = app::CompanyPage::Cash;
        let s = render_named("company-cash-text", 170, 45, &mut app);
        assert!(s.contains("Paid to shareholders"));
        app.company.as_mut().unwrap().page = app::CompanyPage::Market;
        let s = render_named("company-market-text", 170, 45, &mut app);
        assert!(s.contains("What analysts say"));
        assert!(app::Panel::parse("sales") == Some(app::Panel::Company));
        assert_eq!(command::parse("revenue nvda"), Ok(command::Command::Company(Some("NVDA".into()), None)));
        assert_eq!(
            command::parse("company nvda cash"),
            Ok(command::Command::Company(Some("NVDA".into()), Some(app::CompanyPage::Cash)))
        );
        assert_eq!(
            command::parse("co C"),
            Ok(command::Command::Company(Some("C".into()), None)),
            "Citigroup, not a page"
        );
    }

    /// Frames of the animations as HTML, for a preview:
    /// `SONTARA_SNAPSHOT=dir cargo test motion_preview -- --ignored`.
    #[test]
    #[ignore]
    fn motion_preview() {
        use crate::data::{Source, Update};
        use std::time::Duration;
        let mut app = App::new(Config::default());
        app.anim = anim::Anim::new(true);
        feed_btc_book(&mut app);
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 17);
        for (sym, a, b) in [("BTC", 96410.0, 96420.15), ("NVDA", 181.2, 180.9), ("AAPL", 230.0, 230.6)] {
            for p in [a, b] {
                let change_pct = 1.2;
                app.on_update(Update::Quote { symbol: sym.into(), price: p, change_pct, source: Source::Yahoo });
            }
        }
        let _ = render_named("f08", 170, 45, &mut app);
        for i in 0..10u64 {
            // Each frame is 100 ms after the ticks.
            let ago = Duration::from_millis(i * 100);
            let at = std::time::Instant::now() - ago;
            app.anim.set_tick_age(ago);
            app.flow.changed.values_mut().for_each(|(t, _)| *t = at);
            app.flow.fresh = app.flow.fresh.map(|(_, n)| (at, n));
            let _ = render_named(&format!("f{:02}", 9 + i), 170, 45, &mut app);
        }
    }

    /// The web-style screens as HTML, for previews:
    /// `SONTARA_SNAPSHOT=dir cargo test web_ui_preview -- --ignored`.
    #[test]
    #[ignore]
    fn web_ui_preview() {
        use crate::data::{Feed, FeedState, Source, Update};
        use ratatui::crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        use std::time::{Duration, Instant};
        let setup = |theme: &str| {
            let mut app = App::new(Config { theme: theme.into(), ..Config::default() });
            app.anim = anim::Anim::new(true);
            app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
            app.gfx.cell = (9, 17);
            app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
            app.on_update(Update::Feed(Feed::Crypto, FeedState::Live(Source::Binance)));
            for (sym, p, c) in [
                ("AAPL", 231.42, 0.84),
                ("MSFT", 512.10, -0.41),
                ("NVDA", 181.20, 2.31),
                ("TSLA", 402.55, -3.12),
                ("AMZN", 226.80, 1.05),
                ("SPY", 668.30, 0.22),
                ("ETH", 3612.0, 1.41),
            ] {
                app.on_update(Update::Quote { symbol: sym.into(), price: p, change_pct: c, source: Source::Alpaca });
            }
            feed_btc_book(&mut app);
            app.run("aapl");
            app.new_tab(Some(app::Panel::News), Some("TSLA".into()));
            app.new_tab(None, Some("NVDA".into()));
            app.run("supply nvda");
            app.new_tab(None, Some("BTC".into()));
            app.focus = app::Panel::Chart;
            app.tab_at = Instant::now() - Duration::from_secs(5);
            app.info("New tab: BTC. Ctrl+W closes it, 1-9 jumps between tabs.");
            app.status.at = Instant::now() - Duration::from_millis(1200);
            app
        };
        let mut app = setup("dark");
        app.hover = Some(ratatui::layout::Position::new(30, 0));
        let _ = render_named("ui-dashboard", 170, 45, &mut app);
        let _ = render_named("ui-dashboard", 170, 45, &mut app);
        app.hover = None;
        app.start_typing("");
        app.palette_at = Instant::now() - Duration::from_secs(1);
        let _ = render_named("ui-palette", 170, 45, &mut app);
        app.input = "news".into();
        let _ = render_named("ui-palette-search", 170, 45, &mut app);
        app.close_palette();
        let _ = render_named("ui-dashboard", 170, 45, &mut app);
        let click = |kind, col, row| MouseEvent { kind, column: col, row, modifiers: KeyModifiers::NONE };
        app.on_mouse(click(MouseEventKind::Down(MouseButton::Right), 24, 0));
        app.on_mouse(click(MouseEventKind::Moved, 30, 3));
        let _ = render_named("ui-tab-menu", 170, 45, &mut app);
        app.menu = None;
        app.show_help = true;
        let _ = render_named("ui-help", 170, 45, &mut app);
        let mut light = setup("light");
        let _ = render_named("ui-light", 170, 45, &mut light);
        let _ = render_named("ui-light", 170, 45, &mut light);
        let mut small = setup("dark");
        let _ = render_named("ui-small", 100, 30, &mut small);
    }

    /// The command palette in its states, with Nerd Font icons and logos:
    /// `SONTARA_SNAPSHOT=dir SONTARA_LOGOS=dir-of-PNGs cargo test palette_preview -- --ignored`.
    #[test]
    #[ignore]
    fn palette_preview() {
        use crate::data::{Feed, FeedState, Source, Update};
        use std::time::{Duration, Instant};
        let mut app = App::new(Config::default());
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 17);
        app.nerd_icons = true;
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        app.on_update(Update::Feed(Feed::Crypto, FeedState::Live(Source::Binance)));
        for (sym, p, c) in [
            ("AAPL", 231.42, 0.84),
            ("MSFT", 512.10, -0.41),
            ("NVDA", 181.20, 2.31),
            ("TSLA", 402.55, -3.12),
            ("AMZN", 226.80, 1.05),
            ("SPY", 668.30, 0.22),
            ("AMD", 162.75, 1.94),
            ("TSM", 289.10, 0.67),
            ("BTC", 97_412.0, 1.12),
            ("ETH", 3612.0, 1.41),
        ] {
            app.on_update(Update::Quote { symbol: sym.into(), price: p, change_pct: c, source: Source::Alpaca });
        }
        if let Ok(dir) = std::env::var("SONTARA_LOGOS") {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let sym = e.path().file_stem().unwrap().to_string_lossy().to_string();
                let bytes = std::fs::read(e.path()).unwrap();
                let logo = data::logos::Logo { mime: "image/png", bytes, from: "test" };
                app.on_update(Update::Logo { symbol: sym, logo: Some(logo) });
            }
        }
        app.config.recent = vec!["AMD".into(), "TSM".into()];
        app.run("nvda");
        let open = |app: &mut App, text: &str| {
            app.close_palette();
            app.start_typing(text);
            app.palette_at = Instant::now() - Duration::from_secs(1);
        };
        open(&mut app, "");
        let _ = render_named("palette-start", 170, 45, &mut app);
        let _ = render_named("palette-start", 170, 45, &mut app);
        open(&mut app, "aapl amd tsm");
        let _ = render_named("palette-several", 170, 45, &mut app);
        open(&mut app, "apple");
        let _ = render_named("palette-company", 170, 45, &mut app);
        open(&mut app, "");
        app.palette_cat = palette::Cat::Crypto;
        let _ = render_named("palette-crypto", 170, 45, &mut app);
        open(&mut app, "");
        app.palette_sub = Some("NVDA".into());
        let _ = render_named("palette-actions", 170, 45, &mut app);
        app.nerd_icons = false;
        app.gfx = graphics::Gfx::text();
        open(&mut app, "chart");
        let _ = render_named("palette-text", 170, 45, &mut app);
    }

    /// Frames of the tabs and palette moving, for a preview GIF:
    /// `SONTARA_SNAPSHOT=dir cargo test web_ui_motion -- --ignored`.
    #[test]
    #[ignore]
    fn web_ui_motion() {
        use crate::data::{Feed, FeedState, Source, Update};
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        use std::time::{Duration, Instant};
        let ago = |ms: u64| Instant::now() - Duration::from_millis(ms);
        let mut n = 0;
        let mut frame = |app: &mut App| {
            let _ = render_named(&format!("m{n:02}"), 170, 45, app);
            n += 1;
        };
        let mut app = App::new(Config::default());
        app.anim = anim::Anim::new(true);
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 17);
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        for (sym, p, c) in [("AAPL", 231.42, 0.84), ("TSLA", 402.55, -3.12), ("NVDA", 181.2, 2.31)] {
            app.on_update(Update::Quote { symbol: sym.into(), price: p, change_pct: c, source: Source::Alpaca });
        }
        feed_btc_book(&mut app);
        app.run("aapl");
        app.new_tab(Some(app::Panel::News), Some("TSLA".into()));
        app.switch_tab(0);
        app.tab_at = ago(5000);
        app.status.at = ago(9000);
        frame(&mut app);
        frame(&mut app);
        // Ctrl+T: a new tab fades in and the palette slides down.
        app.on_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::CONTROL));
        for ms in [20u64, 60, 110, 170, 400] {
            app.tab_at = ago(ms);
            app.palette_at = ago(ms);
            app.status.at = ago(ms);
            frame(&mut app);
        }
        for (i, c) in "btc".chars().enumerate() {
            app.on_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
            app.status.at = ago(600 + i as u64 * 200);
            frame(&mut app);
        }
        app.on_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        for ms in [30u64, 90, 150, 260, 380, 520] {
            app.status.at = ago(ms);
            frame(&mut app);
        }
        frame(&mut app);
        // 2: switch to the news tab, fading in.
        app.on_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        for ms in [20u64, 70, 130, 400] {
            app.tab_at = ago(ms);
            frame(&mut app);
        }
        frame(&mut app);
    }

    #[test]
    fn f_keys_switch_views_like_the_dock() {
        use crate::app::View;
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let mut app = App::new(Config::default());
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("F1 Dash") && screen.contains("F6 News"), "{screen}");
        assert!(!screen.contains("Crypto"), "no Crypto F key: {screen}");
        for (n, want) in [(2, View::Chart), (4, View::Energy), (6, View::News), (5, View::Supply), (1, View::Dash)] {
            app.on_key(KeyEvent::new(KeyCode::F(n), KeyModifiers::NONE));
            assert_eq!(app.current_view(), Some(want), "F{n}");
            let _ = render(170, 45, &mut app);
        }
    }

    #[test]
    fn tabs_work_from_the_keyboard_and_mouse() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
        let key = |c, m| KeyEvent::new(c, m);
        let mut app = App::new(Config::default());
        // Ctrl+T: a new tab, with the palette open to fill it.
        app.on_key(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        assert_eq!((app.tabs.len(), app.active), (2, 1));
        assert!(app.typing);
        for c in "tsla".chars() {
            app.on_key(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_key(key(KeyCode::Enter, KeyModifiers::NONE));
        assert!(!app.typing);
        assert_eq!((app.ticker.as_str(), app.tabs.len()), ("TSLA", 2));
        // Picking a panel there fills the new tab rather than adding one.
        app.on_key(key(KeyCode::Char('t'), KeyModifiers::CONTROL));
        for c in "tab news".chars() {
            app.on_key(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        app.on_key(key(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!((app.tabs.len(), app.solo), (3, Some(app::Panel::News)));
        app.on_key(key(KeyCode::Char('w'), KeyModifiers::CONTROL));
        app.switch_tab(1);
        // 1 goes back to the first tab, still on AAPL.
        app.on_key(key(KeyCode::Char('1'), KeyModifiers::NONE));
        assert_eq!((app.active, app.ticker.as_str()), (0, "AAPL"));
        app.on_key(key(KeyCode::Tab, KeyModifiers::CONTROL));
        assert_eq!(app.active, 1);
        // The top bar shows both, and they can be clicked.
        let screen = render(170, 45, &mut app);
        assert!(screen.contains(" AAPL ") && screen.contains("TSLA ×"), "{screen}");
        let first = app.hits.iter().find(|(_, h)| *h == app::Hit::Tab(0)).unwrap().0;
        let click = |kind, r: ratatui::layout::Rect| MouseEvent {
            kind,
            column: r.x + 1,
            row: r.y,
            modifiers: KeyModifiers::NONE,
        };
        app.on_mouse(click(MouseEventKind::Down(MouseButton::Left), first));
        assert_eq!(app.active, 0);
        // The palette's Shift+Enter opens a ticker in a new tab.
        app.on_key(key(KeyCode::Char('k'), KeyModifiers::CONTROL));
        for c in "nvda".chars() {
            app.on_key(key(KeyCode::Char(c), KeyModifiers::NONE));
        }
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Open NVDA"), "{screen}");
        app.on_key(key(KeyCode::Enter, KeyModifiers::SHIFT));
        assert_eq!((app.tabs.len(), app.active, app.ticker.as_str()), (3, 1, "NVDA"));
        // Ctrl+W closes it, and the + button opens another.
        app.on_key(key(KeyCode::Char('w'), KeyModifiers::CONTROL));
        assert_eq!(app.tabs.len(), 2);
        let _ = render(170, 45, &mut app);
        let plus = app.hits.iter().find(|(_, h)| *h == app::Hit::NewTab).unwrap().0;
        app.on_mouse(click(MouseEventKind::Down(MouseButton::Left), plus));
        assert_eq!(app.tabs.len(), 3);
        app.on_key(key(KeyCode::Esc, KeyModifiers::NONE));
        // Right-click a tab: a menu; its Close item closes that tab.
        let _ = render(170, 45, &mut app);
        let second = app.hits.iter().find(|(_, h)| *h == app::Hit::Tab(1)).unwrap().0;
        app.on_mouse(click(MouseEventKind::Down(MouseButton::Right), second));
        assert!(app.menu.is_some());
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Close other tabs"), "{screen}");
        let close = app.menu.as_ref().unwrap().items.iter().position(|i| i.label == "Close").unwrap();
        let row = app.hits.iter().find(|(_, h)| *h == app::Hit::Row(close)).unwrap().0;
        app.on_mouse(click(MouseEventKind::Down(MouseButton::Left), row));
        assert_eq!(app.tabs.len(), 2);
    }

    #[test]
    fn a_price_tick_glows_in_the_watchlist() {
        use crate::data::{Source, Update};
        use ratatui::style::Color;
        let mut app = App::new(Config::default());
        app.anim = anim::Anim::new(true);
        let quote = |price| Update::Quote { symbol: "AAPL".into(), price, change_pct: 1.0, source: Source::Yahoo };
        app.on_update(quote(230.00));
        app.on_update(quote(230.55));
        let mut term = Terminal::new(TestBackend::new(170, 45)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let buf = term.backend().buffer().clone();
        // Find "230.55" in the watchlist (left column) and check its background.
        let found = (0..45u16).find_map(|y| {
            let row: String = (0..40u16).map(|x| buf[(x, y)].symbol().to_string()).collect();
            row.find("230.55").map(|i| (row[..i].chars().count() as u16, y))
        });
        let (x, y) = found.expect("AAPL price in the watchlist");
        match buf[(x, y)].bg {
            Color::Rgb(r, g, b) => assert!(g > r && g > b, "green glow after an uptick, got {r},{g},{b}"),
            other => panic!("expected a glow behind the price, got {other:?}"),
        }
    }

    #[test]
    fn real_history_draws_chart_and_stats() {
        use crate::app::{Chart, ChartState};
        use crate::command::Range;
        use crate::data::{
            Source,
            history::{Candle, History},
        };
        let mut app = App::new(Config::default());
        // A repeatable random walk with an upward drift: about a year of days.
        let mut seed = 7u64;
        let mut rand = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        let mut price = 180.0;
        let candles: Vec<Candle> = (0..450)
            .map(|i| {
                let o = price;
                price *= 1.0 + rand() * 0.04 + 0.0012;
                let c = price;
                let h = o.max(c) * (1.0 + rand().abs() * 0.015);
                let l = o.min(c) * (1.0 - rand().abs() * 0.015);
                let v = 40e6 * (1.0 + rand().abs() * 2.0);
                Candle { t: 1_764_000_000 + i * 86_400, o, h, l, c, v }
            })
            .collect();
        for range in [Range::Year1, Range::Day1] {
            let state = ChartState::Ready(History { candles: candles.clone(), source: Source::Yahoo });
            app.charts.insert(("AAPL".into(), range), Chart { state, at: std::time::Instant::now() });
        }
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("chart: Yahoo"));
        assert!(screen.contains("Open      180.00"), "stats should use the first 1-day candle");
        assert!(screen.contains("Signals · daily bars") && screen.contains("Darvas"));
        assert!(screen.contains("52 weeks"), "52-week range from daily bars without a key");

        // With Finnhub numbers, Key stats shows them and the company name.
        use crate::data::fundamentals::{Earnings, Fundamentals};
        let f = Fundamentals {
            name: Some("Apple Inc".into()),
            industry: Some("Technology".into()),
            market_cap: Some(3.5e12),
            pe: Some(35.42),
            dividend_yield: Some(0.42),
            beta: Some(1.2),
            week52: Some((169.21, 260.1)),
            earnings: Some(Earnings {
                date: chrono::NaiveDate::from_ymd_opt(2027, 1, 28).unwrap(),
                hour: "amc".into(),
            }),
            ..Fundamentals::default()
        };
        app.on_update(crate::data::Update::Fundamentals { symbol: "AAPL".into(), result: Ok(f) });
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        for want in ["Apple Inc · Technology", "$3.50T", "35.4", "Jan 28 after the close", "169.21 – 260.10"] {
            assert!(screen.contains(want), "missing {want}");
        }
        assert!(screen.contains("━ 200") && screen.contains("Vol "));
    }

    #[test]
    fn pictures_replace_text_charts_and_links() {
        use crate::app::{Chart, ChartState};
        use crate::command::Range;
        use crate::data::{
            Source,
            history::{Candle, History},
        };
        let mut seed = 11u64;
        let mut rand = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        let mut price = 180.0;
        let candles: Vec<Candle> = (0..450)
            .map(|i| {
                let o = price;
                price *= 1.0 + rand() * 0.035 + 0.001;
                let c = price;
                let h = o.max(c) * (1.0 + rand().abs() * 0.012);
                let l = o.min(c) * (1.0 - rand().abs() * 0.012);
                Candle { t: 1_764_000_000 + i * 86_400, o, h, l, c, v: 40e6 * (1.0 + rand().abs() * 2.0) }
            })
            .collect();
        let kitty = || {
            let mut g = graphics::Gfx::new(graphics::Protocol::Kitty);
            // About the cell size of the HTML snapshot's font.
            g.cell = (9, 17);
            g
        };

        let mut app = App::new(Config::default());
        app.gfx = kitty();
        let state = ChartState::Ready(History { candles, source: Source::Yahoo });
        app.charts.insert(("AAPL".into(), Range::Year1), Chart { state, at: std::time::Instant::now() });
        let mut term = Terminal::new(TestBackend::new(170, 45)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let pics = app.gfx.take();
        assert_eq!(pics.len(), 1, "the chart is a picture");
        assert_eq!(pics[0].slot, graphics::Slot::Chart);
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("chart: Yahoo") && screen.contains("Vol "), "headers and axes stay text");

        // A popup over the chart turns its picture off for that frame.
        app.show_help = true;
        let mut term = Terminal::new(TestBackend::new(170, 45)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        assert!(app.gfx.take().is_empty());

        let mut app = App::new(Config::default());
        app.gfx = kitty();
        app.ticker = "ANTHROPIC".into();
        app.set_solo(app::Panel::Supply);
        let screen = render(160, 42, &mut app);
        assert!(screen.contains("Amazon (AWS)"));
        let mut term = Terminal::new(TestBackend::new(160, 42)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let slots: Vec<_> = app.gfx.take().iter().map(|p| p.slot).collect();
        assert!(slots.contains(&graphics::Slot::SupplyLeft) && slots.contains(&graphics::Slot::SupplyRight));
    }

    #[test]
    fn chart_shows_projections_theories_and_graham() {
        use crate::app::{Chart, ChartState};
        use crate::command::Range;
        use crate::data::{
            Source, Update,
            fundamentals::Fundamentals,
            history::{Candle, History},
        };
        let mut seed = 7u64;
        let mut rand = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        // Runs up broken by quiet spells, so there are boxes to find.
        let mut price = 150.0;
        let candles: Vec<Candle> = (0..450)
            .map(|i| {
                let (drift, vol) = [(0.0025, 0.022), (0.0, 0.012), (0.0008, 0.03)][(i / 45) % 3];
                let o = price;
                price *= 1.0 + rand() * vol + drift;
                let c = price;
                let h = o.max(c) * (1.0 + rand().abs() * 0.01);
                let l = o.min(c) * (1.0 - rand().abs() * 0.01);
                Candle { t: 1_764_000_000 + i as i64 * 86_400, o, h, l, c, v: 40e6 * (1.0 + rand().abs() * 2.0) }
            })
            .collect();
        let last = candles.last().unwrap().c;
        let setup = |gfx: graphics::Gfx| {
            let studies = ["box", "ma", "sr", "cloud", "cone"].map(String::from).to_vec();
            let mut app = App::new(Config { studies, ..Config::default() });
            app.gfx = gfx;
            app.range = Range::Year1;
            app.on_update(Update::Quote {
                symbol: "AAPL".into(),
                price: last,
                change_pct: 0.8,
                source: Source::Alpaca,
            });
            for range in [Range::Year1, Range::Day1] {
                let state = ChartState::Ready(History { candles: candles.clone(), source: Source::Yahoo });
                app.charts.insert(("AAPL".into(), range), Chart { state, at: std::time::Instant::now() });
            }
            // Earnings that put Graham's value a little under the price
            // (at the default 4.4% yield, value = EPS × 28.5).
            let f = Fundamentals {
                eps_ttm: Some(last * 0.93 / 28.5),
                eps_growth_5y: Some(10.0),
                ..Fundamentals::default()
            };
            app.on_update(Update::Fundamentals { symbol: "AAPL".into(), result: Ok(f) });
            app
        };

        let mut app = setup(graphics::Gfx::text());
        let value = app.graham_value().unwrap();
        assert!((value / last - 0.93).abs() < 1e-9, "Graham's value from EPS and growth: {value}");
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Next box"), "Key stats reads the next box");
        // On its own, Key stats has room for every theory's reading.
        app.set_solo(app::Panel::Stats);
        let screen = render_named("chart-theories-stats", 170, 45, &mut app);
        for want in
            ["price 8% above the value", "Ichimoku", "Weinstein", "Fibonacci", "Levels", "Channel", "Range", "Dow"]
        {
            assert!(screen.contains(want), "Key stats reads {want}");
        }
        app.set_solo(app::Panel::Chart);
        let screen = render_named("chart-theories-text", 170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("projected"), "room after today for what's projected");
        assert!(screen.contains("Graham value") && screen.contains("┄ Graham"), "the Graham line and its legend");
        assert!(screen.contains("support") || screen.contains("resistance"));

        // `study graham` hides the line and stays hidden.
        app.run("study graham");
        assert!(!app.study_on_graham() && app.config.studies.iter().any(|k| k == app::GRAHAM_OFF));
        let screen = render(170, 45, &mut app);
        assert!(!screen.contains("┄ Graham"));
        app.run("study graham");
        assert!(app.study_on_graham());

        let mut kitty = graphics::Gfx::new(graphics::Protocol::Kitty);
        kitty.cell = (9, 17);
        let mut app = setup(kitty);
        app.set_solo(app::Panel::Chart);
        let _ = render_named("chart-theories-pixels", 170, 45, &mut app);
    }

    #[test]
    fn news_and_movers_draw() {
        use crate::data::movers::{Mover, Movers};
        use crate::data::news::{Headline, News};
        use crate::data::{Feed, FeedState, Source, Update};
        let mut app = App::new(Config::default());
        let now = chrono::Utc::now().timestamp();
        let items = vec![Headline {
            time: now,
            title: "Apple unveils a new chip".into(),
            publisher: "Reuters".into(),
            url: "https://example.com/apple-chip".into(),
            related: vec!["AAPL".into()],
        }];
        app.on_update(Update::News { symbol: "AAPL".into(), result: Ok(News { items, source: Source::Finnhub }) });

        // Without market movers, the watchlist is ranked by its real moves.
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        for (symbol, change_pct) in [("MSFT", 1.0), ("NVDA", -6.5)] {
            app.on_update(Update::Quote { symbol: symbol.into(), price: 100.0, change_pct, source: Source::Alpaca });
        }
        app.on_update(Update::Movers(Err("Market movers need Alpaca keys.".into())));
        assert_eq!(app.watchlist_movers()[0].0, "NVDA");
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("News · AAPL · Finnhub") && screen.contains("Apple unveils a new chip"));
        // Focused news shows the selected story's publisher and how to open it.
        app.focus = app::Panel::News;
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Reuters · Enter opens it in your browser"), "{screen}");
        assert!(screen.contains("Movers · your watchlist") && screen.contains("-6.50%"));

        let gainer = Mover { symbol: "ZZUP".into(), price: 4.2, change_pct: 31.0 };
        app.on_update(Update::Movers(Ok(Movers { gainers: vec![gainer], losers: vec![] })));
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Movers · US market") && screen.contains("ZZUP"));
    }

    /// A live BTC book and a few trades, as the feed would send them.
    fn feed_btc_book(app: &mut App) {
        use crate::data::book::{Book, Level, Print, Side};
        use crate::data::{FeedState, Source, Update};
        app.ticker = "BTC".into();
        app.on_update(Update::BookFeed(FeedState::Live(Source::Binance)));
        let lvl = |price: f64, size: f64| Level { price, size };
        let bids = (0..20).map(|i| lvl(96420.10 - i as f64 * 0.5, 0.2 + (i % 5) as f64 * 0.7)).collect();
        let mut asks: Vec<Level> =
            (0..20).map(|i| lvl(96420.20 + i as f64 * 0.5, 0.1 + (i % 4) as f64 * 0.9)).collect();
        asks[3].size = 12.5; // a wall of sellers
        let book = Book { bids, asks, full_depth: true };
        app.on_update(Update::Book { symbol: "BTC".into(), book, source: Source::Binance });
        let prints = (0..40)
            .map(|i| Print {
                price: 96420.10 + (i % 3) as f64 * 0.1,
                size: if i == 39 { 4.2 } else { 0.01 + (i % 7) as f64 * 0.02 },
                time_ms: 1_796_270_000_000 + i * 350,
                side: if i % 3 == 0 { Side::Sell } else { Side::Buy },
                venue: None,
            })
            .collect();
        app.on_update(Update::Prints { symbol: "BTC".into(), prints, source: Source::Binance });

        // A year of daily candles for the chart above it.
        use crate::app::{Chart, ChartState};
        use crate::data::history::{Candle, History};
        let mut seed = 11u64;
        let mut rand = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64 - 0.5
        };
        let mut price = 68_000.0;
        let candles: Vec<Candle> = (0..420)
            .map(|i| {
                let o = price;
                price *= 1.0 + rand() * 0.05 + 0.0009;
                let (h, l) = (o.max(price) * (1.0 + rand().abs() * 0.02), o.min(price) * (1.0 - rand().abs() * 0.02));
                Candle { t: 1_764_000_000 + i * 86_400, o, h, l, c: price, v: 2e4 * (1.0 + rand().abs() * 2.0) }
            })
            .collect();
        for range in [command::Range::Year1, command::Range::Day1] {
            let state = ChartState::Ready(History { candles: candles.clone(), source: Source::Binance });
            app.charts.insert(("BTC".into(), range), Chart { state, at: std::time::Instant::now() });
        }
    }

    #[test]
    fn order_book_draws_under_the_chart() {
        let mut app = App::new(Config::default());
        feed_btc_book(&mut app);
        assert_eq!(app.book_symbol().as_deref(), Some("BTC"));
        for (w, h) in [(170, 45), (120, 35)] {
            let screen = render(w, h, &mut app);
            println!("--- {w}x{h} ---\n{screen}");
            assert!(screen.contains("Order book · BTC · Binance"), "{w}x{h}");
            assert!(screen.contains("96,420.10") && screen.contains("── spread"), "{w}x{h}");
            assert!(screen.contains("Buyers") && screen.contains("Sellers"), "{w}x{h}");
            assert!(screen.contains("Key stats") && screen.contains("News"), "{w}x{h}");
        }
        // The newest trade is on top and the big one is marked.
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("4.2000 ▼ ◆"), "{screen}");
        // Another ticker drops BTC's data rather than showing it under the wrong name.
        app.run("ETH");
        assert!(app.order_flow().is_none());
        let screen = render(160, 40, &mut app);
        assert!(screen.contains("Order book · ETH") && screen.contains("Waiting for the order book"));
    }

    #[test]
    fn one_exchange_all_exchanges_and_the_price_comparison() {
        use crate::app::BookView;
        use crate::data::book::{Book, Level, Print, Side};
        use crate::data::venues::Ticker;
        use crate::data::{BookFrom, FeedState, Source, Update};
        let mut app = App::new(Config::default());
        feed_btc_book(&mut app);

        // One exchange by name: the panel says which, and others are ignored.
        app.run("book btc kraken");
        assert_eq!((app.book_view, app.book_from()), (BookView::One(Source::Kraken), BookFrom::One(Source::Kraken)));
        assert!(app.order_flow().is_none_or(|f| f.book.is_none()), "Binance's book was dropped");
        let lvl = |price: f64, size: f64| Level { price, size };
        let kraken = Book { bids: vec![lvl(96410.0, 1.0)], asks: vec![lvl(96411.0, 2.0)], full_depth: true };
        app.on_update(Update::Book { symbol: "BTC".into(), book: kraken.clone(), source: Source::Binance });
        assert!(app.order_flow().is_none_or(|f| f.book.is_none()), "late Binance data is not Kraken's");
        app.on_update(Update::Book { symbol: "BTC".into(), book: kraken.clone(), source: Source::Kraken });
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Order book · BTC/USD · Kraken"), "{screen}");

        // All exchanges: books merge, and each level and trade says where it is.
        app.run("book all");
        assert_eq!(app.book_from(), BookFrom::All);
        for s in [Source::Kraken, Source::Okx, Source::Bybit] {
            app.on_update(Update::VenueFeed(s, FeedState::Live(s)));
        }
        let okx =
            Book { bids: vec![lvl(96410.0, 3.0), lvl(96409.5, 1.0)], asks: vec![lvl(96412.0, 1.0)], full_depth: true };
        let bybit = Book { bids: vec![lvl(96409.8, 0.5)], asks: vec![lvl(96410.5, 4.0)], full_depth: true };
        for (s, b) in [(Source::Kraken, kraken), (Source::Okx, okx), (Source::Bybit, bybit)] {
            app.on_update(Update::Book { symbol: "BTC".into(), book: b, source: s });
        }
        let flow = app.order_flow().unwrap();
        let book = flow.book.as_ref().unwrap();
        assert_eq!(book.bids[0], lvl(96410.0, 4.0), "Kraken and OKX at the same price add up");
        assert_eq!(book.asks[0], lvl(96410.5, 4.0));
        let print = |price, venue| Print { price, size: 0.25, time_ms: 1_796_270_000_000, side: Side::Buy, venue };
        app.on_update(Update::Prints { symbol: "BTC".into(), prints: vec![print(96410.5, None)], source: Source::Okx });
        assert_eq!(app.order_flow().unwrap().prints[0].venue, Some(Source::Okx));
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("all exchanges · 3/10 live"), "{screen}");
        assert!(screen.contains("KRK+1") && screen.contains("BYB"), "{screen}");
        assert!(screen.contains(" OKX"), "the tape names the exchange");

        // The comparison: the book stream stops and tickers are asked for.
        app.run("ex");
        assert_eq!(app.book_symbol(), None);
        assert_eq!(app.compare_symbol().as_deref(), Some("BTC"));
        let t = |last: f64, bid: f64, ask: f64| Ticker {
            last,
            bid: Some(bid),
            ask: Some(ask),
            change_pct: Some(1.5),
            volume: Some(1234.0),
        };
        let answers = [
            (Source::Binance, Ok(t(96420.0, 96419.9, 96420.1))),
            (Source::Coinbase, Ok(t(96455.0, 96454.0, 96456.0))),
            (Source::Kraken, Ok(t(96400.0, 96399.5, 96400.5))),
            (Source::Okx, Ok(t(96421.0, 96420.9, 96421.1))),
            (Source::Mexc, Err("blocked in this region".to_string())),
        ];
        for (source, result) in answers {
            app.on_update(Update::VenueTicker { symbol: "BTC".into(), source, result });
        }
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("Exchanges · BTC"), "{screen}");
        assert!(screen.contains("Coinbase") && screen.contains("96,455.00"), "{screen}");
        assert!(screen.contains("blocked in this region") && screen.contains("asking…"), "{screen}");
        assert!(screen.contains("Cheapest ask Kraken 96,400.50"), "{screen}");
        assert!(screen.contains("highest bid Coinbase 96,454.00"), "{screen}");

        // [ and ] step through the choices while the book has focus.
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        app.focus = app::Panel::Book;
        app.on_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::NONE));
        assert_eq!(app.book_view, BookView::One(Source::Binance));
        app.on_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE));
        assert_eq!(app.book_view, BookView::Compare);
    }

    /// `SONTARA_SNAPSHOT=dir cargo test exchanges_preview -- --ignored`.
    #[test]
    #[ignore]
    fn exchanges_preview() {
        use crate::data::book::{Book, Level, Print, Side};
        use crate::data::venues::{ALL, Ticker};
        use crate::data::{FeedState, Update};
        let mut app = App::new(Config::default());
        feed_btc_book(&mut app);
        app.run("book all");
        let mut seed = 5u64;
        let mut rand = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) as f64 / (1u64 << 31) as f64
        };
        for (i, s) in ALL.into_iter().enumerate() {
            app.on_update(Update::VenueFeed(s, FeedState::Live(s)));
            let off = (i as f64 - 4.0) * 0.6;
            let bids =
                (0..12).map(|j| Level { price: 96420.0 + off - j as f64 * 0.7, size: 0.05 + rand() * 1.6 }).collect();
            let asks =
                (0..12).map(|j| Level { price: 96421.0 + off + j as f64 * 0.7, size: 0.05 + rand() * 1.6 }).collect();
            app.on_update(Update::Book {
                symbol: "BTC".into(),
                book: Book { bids, asks, full_depth: true },
                source: s,
            });
            let prints = (0..4)
                .map(|k| Print {
                    price: 96420.5 + off + rand(),
                    size: 0.002 + rand() * 0.3,
                    time_ms: 1_796_270_000_000 + (i * 4 + k) as i64 * 410,
                    side: if rand() > 0.45 { Side::Buy } else { Side::Sell },
                    venue: None,
                })
                .collect();
            app.on_update(Update::Prints { symbol: "BTC".into(), prints, source: s });
        }
        let screen = render_named("exchanges-combined", 170, 45, &mut app);
        println!("{screen}");
        app.run("exchanges");
        for (i, s) in ALL.into_iter().enumerate() {
            let _ = i;
            let last = 96420.0 + (rand() - 0.5) * 30.0;
            let spread = 0.1 + rand() * 2.0;
            let t = Ticker {
                last,
                bid: Some(last - spread / 2.0),
                ask: Some(last + spread / 2.0),
                change_pct: Some(1.2 + rand() * 0.6),
                volume: Some(800.0 + rand() * 30_000.0),
            };
            app.on_update(Update::VenueTicker { symbol: "BTC".into(), source: s, result: Ok(t) });
        }
        let screen = render_named("exchanges-compare", 170, 45, &mut app);
        println!("{screen}");
    }

    #[test]
    fn stocks_show_best_bid_and_ask_not_a_fake_ladder() {
        use crate::data::book::{Book, Level, Print, Side};
        use crate::data::{Feed, FeedState, Source, Update};
        let mut app = App::new(Config::default());
        // Without keys there is nothing to show yet, and it says why.
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Yahoo)));
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("need a free Alpaca key"), "{screen}");

        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        let book = Book {
            bids: vec![Level { price: 231.39, size: 300.0 }],
            asks: vec![Level { price: 231.42, size: 200.0 }],
            full_depth: false,
        };
        app.on_update(Update::Book { symbol: "AAPL".into(), book, source: Source::Alpaca });
        // Trades arrive without a side: at the ask is a buy, at the bid a sell.
        let print = |price| Print { price, size: 100.0, time_ms: 1_796_270_000_000, side: Side::Unknown, venue: None };
        let prints = vec![print(231.39), print(231.42)];
        app.on_update(Update::Prints { symbol: "AAPL".into(), prints, source: Source::Alpaca });
        let sides: Vec<Side> = app.order_flow().unwrap().prints.iter().map(|p| p.side).collect();
        assert_eq!(sides, [Side::Buy, Side::Sell]);
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("Quotes & trades · AAPL · Alpaca IEX"));
        assert!(screen.contains("231.39 × 300") && screen.contains("231.42 × 200"));
        assert!(screen.contains("IEX's best bid and ask only"));
        assert!(!screen.contains("Price  Size"), "no ladder header for a one-level book");
    }

    #[test]
    fn order_book_in_its_own_window() {
        let mut app = App::new(Config::default());
        app.set_solo(app::Panel::Book);
        feed_btc_book(&mut app);
        let screen = render(80, 24, &mut app);
        println!("{screen}");
        assert!(screen.contains("Order book · BTC") && !screen.contains("Watchlist"));
        assert_eq!(app::Panel::parse("depth"), Some(app::Panel::Book));
        // Typing another ticker keeps this window on the order book.
        app.run("SOL");
        assert_eq!(app.focus, app::Panel::Book);
        // Other one-panel windows don't stream a book.
        let mut news = App::new(Config::default());
        news.set_solo(app::Panel::News);
        assert_eq!(news.book_symbol(), None);
    }

    #[test]
    fn order_book_depth_chart_is_a_picture() {
        let mut app = App::new(Config::default());
        app.set_solo(app::Panel::Book);
        feed_btc_book(&mut app);
        app.gfx = graphics::Gfx::new(graphics::Protocol::Kitty);
        app.gfx.cell = (9, 17);
        let screen = render(100, 40, &mut app);
        assert!(screen.contains("Order book · BTC"));
        let mut term = Terminal::new(TestBackend::new(100, 40)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        let slots: Vec<_> = app.gfx.take().iter().map(|p| p.slot).collect();
        assert_eq!(slots, [graphics::Slot::OrderBook]);
        // Too short for it: the ladder keeps all the room.
        let mut term = Terminal::new(TestBackend::new(100, 16)).unwrap();
        term.draw(|f| ui::draw(f, &mut app)).unwrap();
        assert!(app.gfx.take().is_empty());
    }

    #[test]
    fn one_panel_window_draws_only_that_panel() {
        let mut app = App::new(Config::default());
        app.set_solo(app::Panel::News);
        let screen = render(80, 24, &mut app);
        println!("{screen}");
        assert!(screen.contains("News · AAPL") && !screen.contains("Watchlist") && !screen.contains("Next panel"));
        assert_eq!(app::Panel::parse("Movers"), Some(app::Panel::Movers));
    }

    #[test]
    fn portfolio_values_holdings_at_live_prices() {
        use crate::data::{Feed, FeedState, Source, Update};
        let mut app = App::new(Config::default());
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        app.on_update(Update::Quote { symbol: "AAPL".into(), price: 200.0, change_pct: 1.0, source: Source::Alpaca });
        app.portfolio.add("AAPL", 10.0, 180.0);
        app.portfolio.add("MSFT", 2.0, 400.0);
        assert!(app.stock_symbols().contains(&"MSFT".to_string()), "holdings get live prices");
        app.focus = app::Panel::Portfolio;
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("Portfolio") && screen.contains("2,000.00") && screen.contains("10 @ 180.00"));
        assert!(screen.contains("P/L    +200.00 (+7.7%)"), "MSFT has no real price yet, so it counts at cost");
        assert!(screen.contains("+200.00"), "AAPL is up 200 on its cost");
        app.set_solo(app::Panel::Portfolio);
        let screen = render(120, 30, &mut app);
        println!("{screen}");
        assert!(screen.contains("Avg cost") && screen.contains("+11.1%"));
    }

    #[test]
    fn key_screen_draws() {
        use crate::keys_form::{FieldStatus, KeysForm};
        use crate::secrets::Origin;
        let mut app = App::new(Config::default());
        app.keys_form = Some(KeysForm {
            field: 1,
            input: [String::new(), "SECRETVALUE9X2Q".into(), String::new()],
            status: [
                FieldStatus::Stored(Origin::Keyring, "••••••••AB12".into()),
                FieldStatus::Missing,
                FieldStatus::Rejected("Finnhub rejected this key. Copy it again from finnhub.io/dashboard.".into()),
            ],
        });
        let screen = render(120, 35, &mut app);
        println!("{screen}");
        assert!(screen.contains("Alpaca Secret Key") && screen.contains("9X2Q") && !screen.contains("SECRETVALUE"));
    }

    #[test]
    fn live_quote_replaces_sample_price() {
        use crate::app::Badge;
        use crate::data::{Feed, FeedState, Source, Update};
        let mut app = App::new(Config::default());
        assert_eq!(app.price("BTC").badge, Badge::Sample);
        app.on_update(Update::Feed(Feed::Crypto, FeedState::Live(Source::Coinbase)));
        app.on_update(Update::Quote {
            symbol: "BTC".into(),
            price: 101_000.0,
            change_pct: 2.5,
            source: Source::Coinbase,
        });
        let p = app.price("BTC");
        assert_eq!((p.price, p.badge), (101_000.0, Badge::Live(Source::Coinbase)));
        // The feed drops: the price stays, marked as last known.
        app.on_update(Update::Feed(Feed::Crypto, FeedState::Down("offline".into())));
        assert_eq!(app.price("BTC").badge, Badge::Stale(Source::Coinbase));
        assert!(app.status.is_error);
        assert_eq!(app.crypto_symbols(), ["BTC", "ETH"]);
        assert_eq!(app.stock_symbols(), ["AAPL", "MSFT", "NVDA", "TSLA", "AMZN", "SPY"]);
    }

    #[test]
    fn supply_map_draws_and_drills_down() {
        use crate::data::edgar::{Filing, Finding, FindingKind};
        use crate::data::{Feed, FeedState, Source, Update};
        use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let key = |c| KeyEvent::new(c, KeyModifiers::NONE);
        let mut app = App::new(Config::default());
        app.on_update(Update::Feed(Feed::Stocks, FeedState::Live(Source::Alpaca)));
        for (symbol, price, change_pct) in [("NVDA", 181.2, 2.3), ("TSM", 212.3, -1.1), ("MSFT", 512.0, 0.4)] {
            app.on_update(Update::Quote { symbol: symbol.into(), price, change_pct, source: Source::Alpaca });
        }
        app.run("supply nvda");
        assert_eq!(app.focus, app::Panel::Supply);
        assert!(app.stock_symbols().contains(&"TSM".to_string()), "neighbours get live prices");
        // The 10-K arrives with a named supplier the curated map lacks.
        let filing = Filing {
            form: "10-K".into(),
            date: "2025-02-26".into(),
            url: "https://www.sec.gov/x.htm".into(),
            findings: vec![
                Finding {
                    kind: FindingKind::Customer,
                    text: "Customer A accounted for 12% of total revenue.".into(),
                    names: vec![],
                    others: vec![],
                },
                Finding {
                    kind: FindingKind::Supplier,
                    text: "We rely on a sole source, Lam Research, and Acme Widgets Co., Ltd. for etch.".into(),
                    names: vec!["LRCX".into()],
                    others: vec!["Acme Widgets Co., Ltd.".into()],
                },
            ],
        };
        app.on_update(Update::Filing { symbol: "NVDA".into(), result: Ok(filing) });
        app.on_update(Update::Peers {
            symbol: "NVDA".into(),
            result: Err("Finnhub's supplier lists need a paid plan; showing the curated map.".into()),
        });
        let screen = render(180, 50, &mut app);
        println!("{screen}");
        for want in [
            "Supply chain · NVIDIA",
            "DEPENDS ON",
            "DEPENDED ON BY",
            "TSMC",
            "212.30",
            "Lam Research",
            "10-K filed 2025-02-26, 2 quotes",
            "paid plan",
            "▰▰▰",
        ] {
            assert!(screen.contains(want), "missing {want}");
        }
        assert!(!screen.contains("Key stats"), "the map takes over the chart columns");
        // TSMC leads the suppliers; Enter follows it, Backspace comes back.
        app.on_key(key(KeyCode::Enter));
        assert_eq!(app.supply.as_ref().unwrap().root, "TSM");
        let screen = render(170, 48, &mut app);
        assert!(screen.contains("NVIDIA › TSMC") && screen.contains("ASML"), "{screen}");
        app.on_key(key(KeyCode::Backspace));
        assert_eq!(app.supply.as_ref().unwrap().root, "NVDA");
        // Space shows the whole chain as a tree.
        app.on_key(key(KeyCode::Char(' ')));
        let screen = render(170, 60, &mut app);
        println!("{screen}");
        assert!(screen.contains("UPSTREAM") && screen.contains("DOWNSTREAM") && screen.contains("Carl Zeiss SMT"));
        // Esc closes it and brings the chart back.
        app.on_key(key(KeyCode::Esc));
        assert!(app.supply.is_none() && app.focus == app::Panel::Chart);
        // Smaller windows still draw it.
        app.run("supply anthropic");
        for (w, h) in [(120, 35), (90, 30), (60, 20)] {
            let screen = render(w, h, &mut app);
            assert!(screen.contains("Anthropic"), "{w}x{h}\n{screen}");
        }
        app.run("supply BTC");
        assert!(app.status.is_error);
    }

    #[test]
    fn apple_map_groups_suppliers_by_part() {
        let mut app = App::new(Config::default());
        app.run("supply apple");
        let screen = render(190, 60, &mut app);
        println!("{screen}");
        for want in [
            "DISPLAYS",
            "MEMORY",
            "BATTERIES",
            "ASSEMBLY",
            "Sony JP",
            "Corning US",
            "United States",
            "CARRIERS AND SELLERS",
        ] {
            assert!(screen.contains(want), "missing {want}");
        }
        app.run("supply apple tree");
        let screen = render(180, 62, &mut app);
        assert!(screen.contains("Displays ·"), "{screen}");
    }

    #[test]
    fn supply_window_on_its_own() {
        let mut app = App::new(Config::default());
        app.ticker = "ANTHROPIC".into();
        app.set_solo(app::Panel::Supply);
        let screen = render(140, 40, &mut app);
        println!("{screen}");
        assert!(screen.contains("Amazon (AWS)") && screen.contains("no SEC filings (private)"));
        app.run("asml");
        assert_eq!(app.supply.as_ref().unwrap().root, "ASML", "typing a ticker re-centres the map");
    }

    #[test]
    fn typing_a_ticker_opens_it() {
        let mut app = App::new(Config::default());
        app.run("msft");
        assert_eq!(app.ticker, "MSFT");
        app.run("nws aapl");
        assert!(app.status.is_error && app.status.text.contains("news"));
    }

    #[test]
    fn kimi_chat_streams_asks_and_shows_widgets() {
        use ratatui::crossterm::event::{KeyCode, KeyEvent};
        use sontara_core::chat::{Bar, Event, Metric, Widget};
        let mut app = App::new(Config::default());
        app.run("kimi");
        assert_eq!(app.solo, Some(app::Panel::Chat));
        let s = render(120, 36, &mut app);
        assert!(s.contains("Ask Kimi"), "{s}");

        // Typing goes to the chat, Enter sends it to the hub.
        for c in "what moved NVDA?".chars() {
            app.on_key(KeyEvent::from(KeyCode::Char(c)));
        }
        app.on_key(KeyEvent::from(KeyCode::Enter));
        assert!(app.outbox.iter().any(|r| matches!(r, data::Request::Chat { text, .. } if text == "what moved NVDA?")));
        assert!(app.chat.busy);

        // The answer streams in, with a tool step and widgets.
        fn ev(app: &mut App, e: Event) {
            app.on_update(data::Update::Chat { id: 1, event: e });
        }
        ev(
            &mut app,
            Event::ToolStart { call: "1".into(), name: "get_news".into(), label: "Reading NVDA headlines".into() },
        );
        ev(&mut app, Event::ToolDone { call: "1".into(), ok: true, note: "8 stories".into() });
        ev(
            &mut app,
            Event::Widget {
                call: "2".into(),
                widget: Widget::Metrics {
                    title: "NVDA today".into(),
                    items: vec![
                        Metric {
                            label: "Price".into(),
                            value: "$912.10".into(),
                            tone: "up".into(),
                            note: "+2.4%".into(),
                        },
                        Metric {
                            label: "Volume".into(),
                            value: "48.2M".into(),
                            tone: String::new(),
                            note: String::new(),
                        },
                    ],
                },
            },
        );
        ev(
            &mut app,
            Event::Widget {
                call: "3".into(),
                widget: Widget::Bars {
                    title: "Reserves".into(),
                    unit: "Mb".into(),
                    items: vec![
                        Bar { label: "Germany".into(), value: 120.0, note: String::new() },
                        Bar { label: "France".into(), value: 80.0, note: "down".into() },
                    ],
                },
            },
        );
        ev(
            &mut app,
            Event::Text { delta: "NVDA rose on **strong demand**.\n\n- Data centre sales\n- New chips".into() },
        );
        let s = render_named("kimi_chat_midway", 120, 36, &mut app);
        println!("{s}");
        assert!(s.contains("Reading NVDA headlines") && s.contains("what moved NVDA?"), "{s}");
        assert!(s.contains("$912.10") && s.contains("Germany") && s.contains("strong demand"), "{s}");
        ev(&mut app, Event::Done);
        assert!(!app.chat.busy);

        // Settings open as a form and Esc leaves the chat.
        app.run("kimi settings");
        let s = render(120, 36, &mut app);
        assert!(s.contains("Kimi settings") && s.contains("Reasoning effort"), "{s}");
        app.on_key(KeyEvent::from(KeyCode::Esc));
        app.on_key(KeyEvent::from(KeyCode::Esc));
        assert_eq!(app.solo, None);
        // Small windows still draw.
        app.run("kimi");
        assert!(render(80, 24, &mut app).contains("Kimi"));
    }
}
