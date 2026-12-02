//! Sontara: a friendly full-screen market terminal.
//!
//! main.rs only sets the terminal up, runs the event loop, and puts the
//! terminal back the way it was, even after a crash.

mod app;
mod command;
mod config;
mod data;
mod keys_form;
mod sample;
mod secrets;
mod ui;

use std::time::Duration;

use anyhow::Result;
use ratatui::crossterm::event::{
    self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste, EnableMouseCapture, Event, KeyEventKind,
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

    // Read the config before taking over the screen, so a mistake in it
    // prints as a normal readable error.
    let config = Config::load()?;

    // ratatui::init enters the full-screen mode and installs a panic hook
    // that restores the terminal if anything goes wrong.
    let mut terminal = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture, EnableBracketedPaste)?;
    let first_run = !config.setup_done;
    let mut app = App::new(config);
    if first_run {
        app.open_keys(true);
    }
    let hub = data::Hub::start(app.crypto_symbols(), app.stock_symbols());
    let result = match hub {
        Ok(hub) => run(&mut terminal, app, &hub),
        Err(e) => Err(e),
    };
    let _ = execute!(std::io::stdout(), DisableMouseCapture, DisableBracketedPaste);
    ratatui::restore();
    result
}

/// `sontara --check-feeds`: connects to the data feeds without the full
/// screen, tests any stored API keys, and prints what happens in plain
/// words. Handy when prices don't show up.
fn check_feeds() -> Result<()> {
    use secrets::KeyName;

    let crypto = vec!["BTC".to_string(), "ETH".to_string()];
    let stocks = vec!["AAPL".to_string(), "MSFT".to_string()];
    println!("Checking the feeds with {crypto:?} and {stocks:?} for up to 30 seconds...");
    let hub = data::Hub::start(crypto, stocks)?;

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
    pending += 1;

    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    let mut quotes = 0;
    let mut seen = std::collections::HashSet::new();
    while std::time::Instant::now() < deadline && (seen.len() < 4 || pending > 0) {
        match hub.updates.recv_timeout(Duration::from_millis(500)) {
            Ok(data::Update::Quote { symbol, price, change_pct, source }) => {
                quotes += 1;
                if seen.insert(symbol.clone()) {
                    println!("  {symbol:<5} {price:>12.2}  {change_pct:+.2}%  from {}", source.name());
                }
            }
            Ok(data::Update::Feed(feed, state)) => println!("  {} feed: {state:?}", feed.name()),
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
                        "  {symbol} {} chart: {} points from {}",
                        range.label(),
                        h.points.len(),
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
    let _ = quotes;
    Ok(())
}

fn run(terminal: &mut ratatui::DefaultTerminal, mut app: App, hub: &data::Hub) -> Result<()> {
    while !app.should_quit {
        // Take every update that arrived since the last frame.
        while let Ok(u) = hub.updates.try_recv() {
            app.on_update(u);
        }
        // The watchlist or open ticker may have changed, and charts may need
        // loading or refreshing. Both are cheap when nothing changed.
        hub.set_symbols(app.crypto_symbols(), app.stock_symbols());
        app.request_history();
        app.request_news_and_movers();
        for r in app.outbox.drain(..) {
            hub.request(r);
        }
        terminal.draw(|f| ui::draw(f, &mut app))?;
        // Wake at least 4 times a second so live prices can redraw.
        if event::poll(Duration::from_millis(250))? {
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
        (0..h).map(|y| (0..w).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n").collect()
    }

    #[test]
    fn every_window_size_draws() {
        for (w, h) in [(170, 45), (120, 35), (80, 24), (40, 12)] {
            let mut app = App::new(Config::default());
            let screen = render(w, h, &mut app);
            println!("--- {w}x{h} ---\n{screen}");
            assert!(screen.contains("Sontara"), "command bar missing at {w}x{h}");
        }
    }

    #[test]
    fn real_history_draws_chart_and_stats() {
        use crate::app::{Chart, ChartState};
        use crate::command::Range;
        use crate::data::{Source, history::History};
        let mut app = App::new(Config::default());
        let points: Vec<(i64, f64)> =
            (0..50).map(|i| (1_796_135_400 + i * 300, 200.0 + (i as f64).sin() * 5.0)).collect();
        for range in [Range::Year1, Range::Day1] {
            let state = ChartState::Ready(History { points: points.clone(), source: Source::Yahoo });
            app.charts.insert(("AAPL".into(), range), Chart { state, at: std::time::Instant::now() });
        }
        let screen = render(170, 45, &mut app);
        println!("{screen}");
        assert!(screen.contains("chart: Yahoo") && screen.contains("Day data Yahoo"));
        assert!(screen.contains("Open     200.00"), "stats should use the first 1-day point");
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
            url: String::new(),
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
        assert!(screen.contains("News · AAPL · Finnhub") && screen.contains("Apple unveils a new chip · Reuters"));
        assert!(screen.contains("Movers · your watchlist") && screen.contains("-6.50%"));

        let gainer = Mover { symbol: "ZZUP".into(), price: 4.2, change_pct: 31.0 };
        app.on_update(Update::Movers(Ok(Movers { gainers: vec![gainer], losers: vec![] })));
        let screen = render(170, 45, &mut app);
        assert!(screen.contains("Movers · US market") && screen.contains("ZZUP"));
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
    fn typing_a_ticker_opens_it() {
        let mut app = App::new(Config::default());
        app.run("msft");
        assert_eq!(app.ticker, "MSFT");
        app.run("nws aapl");
        assert!(app.status.is_error && app.status.text.contains("news"));
    }
}
