//! Sontara: a friendly full-screen market terminal.
//!
//! main.rs only sets the terminal up, runs the event loop, and puts the
//! terminal back the way it was, even after a crash.

mod app;
mod command;
mod config;
mod sample;
mod ui;

use std::time::Duration;

use anyhow::Result;
use ratatui::crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use ratatui::crossterm::execute;

use app::App;
use config::Config;

fn main() -> Result<()> {
    if std::env::args().any(|a| a == "--version" || a == "-V") {
        println!("sontara {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    // Read the config before taking over the screen, so a mistake in it
    // prints as a normal readable error.
    let config = Config::load()?;

    // ratatui::init enters the full-screen mode and installs a panic hook
    // that restores the terminal if anything goes wrong.
    let mut terminal = ratatui::init();
    execute!(std::io::stdout(), EnableMouseCapture)?;
    let result = run(&mut terminal, App::new(config));
    let _ = execute!(std::io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, mut app: App) -> Result<()> {
    while !app.should_quit {
        terminal.draw(|f| ui::draw(f, &mut app))?;
        // Wake at least 4 times a second so live data (Step 3) can redraw.
        if event::poll(Duration::from_millis(250))? {
            match event::read()? {
                // Windows reports key presses and releases; only act on presses.
                Event::Key(key) if key.kind == KeyEventKind::Press => app.on_key(key),
                Event::Mouse(m) => app.on_mouse(m),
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
    fn typing_a_ticker_opens_it() {
        let mut app = App::new(Config::default());
        app.run("msft");
        assert_eq!(app.ticker, "MSFT");
        app.run("nws aapl");
        assert!(app.status.is_error && app.status.text.contains("news"));
    }
}
