//! Live market data.
//!
//! The network work runs on a small background tokio runtime. It sends
//! plain `Update` messages over a channel, and the UI loop picks them up on
//! each tick. The UI never waits on the network, so a slow or dead feed can
//! never freeze the screen.
//!
//! Each kind of data has an ordered list of sources. If one fails or goes
//! quiet, the next one takes over, and the screen shows which one is active.

pub mod binance;
pub mod coinbase;
pub mod crypto;

use std::sync::mpsc;
use std::time::{Duration, Instant};

use tokio::sync::watch;

/// Where a price came from. Shown next to prices so freshness is never a guess.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Binance,
    Coinbase,
}

impl Source {
    pub fn name(self) -> &'static str {
        match self {
            Source::Binance => "Binance",
            Source::Coinbase => "Coinbase",
        }
    }
}

/// The state of one feed, for the status line.
#[derive(Debug, Clone, PartialEq)]
pub enum FeedState {
    Connecting(Source),
    Live(Source),
    /// Every source failed; the text says why and when the next try is.
    Down(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Quote { symbol: String, price: f64, change_pct: f64, source: Source },
    Crypto(FeedState),
}

/// A price as the UI keeps it.
#[derive(Debug, Clone, Copy)]
pub struct LiveQuote {
    pub price: f64,
    pub change_pct: f64,
    pub source: Source,
    pub at: Instant,
}

impl LiveQuote {
    /// No tick for this long and the price is shown as stale.
    pub const STALE_AFTER: Duration = Duration::from_secs(60);

    pub fn is_stale(&self) -> bool {
        self.at.elapsed() > Self::STALE_AFTER
    }
}

/// Owns the background runtime. Dropping it stops every feed.
pub struct Hub {
    pub updates: mpsc::Receiver<Update>,
    crypto_symbols: watch::Sender<Vec<String>>,
    _runtime: tokio::runtime::Runtime,
}

impl Hub {
    pub fn start(crypto_symbols: Vec<String>) -> anyhow::Result<Self> {
        // rustls needs a crypto backend chosen once per process. "ring" builds
        // on Linux and Windows without extra tools.
        let _ = rustls::crypto::ring::default_provider().install_default();

        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let (tx, rx) = mpsc::channel();
        let (sym_tx, sym_rx) = watch::channel(crypto_symbols);
        runtime.spawn(crypto::run(sym_rx, tx));
        Ok(Self { updates: rx, crypto_symbols: sym_tx, _runtime: runtime })
    }

    /// Called when the watchlist changes; the crypto feed resubscribes.
    pub fn set_crypto_symbols(&self, symbols: Vec<String>) {
        self.crypto_symbols.send_if_modified(|cur| {
            let changed = *cur != symbols;
            *cur = symbols;
            changed
        });
    }
}

/// A shared "send or stop" helper: when the UI is gone, feeds shut down.
pub(crate) fn send(tx: &mpsc::Sender<Update>, u: Update) -> Result<(), Closed> {
    tx.send(u).map_err(|_| Closed)
}

#[derive(Debug)]
pub(crate) struct Closed;
