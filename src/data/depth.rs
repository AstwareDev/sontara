//! The crypto order book feed: follows the one coin that is open on screen.
//!
//! Same fallback loop as the price feeds (see crypto.rs): Binance first,
//! Coinbase if Binance can't be reached, then retry with a growing pause.
//! Switching coins reconnects at once. Stocks are handled by the stock
//! feed (stocks.rs), which already holds the one connection Alpaca allows.

use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use super::book::{self, CoinbaseBook, Msg};
use super::crypto::{friendly, is_crypto};
use super::{FeedState, Source, Update, send};

const SOURCES: [Source; 2] = [Source::Binance, Source::Coinbase];
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A live book changes many times a second; this much silence means the
/// connection is dead.
const QUIET_TIMEOUT: Duration = Duration::from_secs(20);
/// Coinbase sends changes every 50 ms; the screen needs at most ten books
/// a second.
const BOOK_EVERY: Duration = Duration::from_millis(100);

/// `symbol` is the coin to follow (`BTC`), or None when no order book is
/// on screen or the open ticker is a stock.
pub async fn run(mut symbol: watch::Receiver<Option<String>>, tx: Sender<Update>) {
    let mut backoff = Duration::from_secs(5);
    loop {
        let sym = symbol.borrow_and_update().clone().filter(|s| is_crypto(s));
        let Some(sym) = sym.map(|s| s.trim_end_matches("-USD").to_string()) else {
            if symbol.changed().await.is_err() {
                return;
            }
            continue;
        };

        let mut errors = Vec::new();
        let mut restart = false;
        for source in SOURCES {
            if send(&tx, Update::BookFeed(FeedState::Connecting(source))).is_err() {
                return;
            }
            let ended = tokio::select! {
                e = stream(source, &sym, &tx) => e,
                c = symbol.changed() => {
                    if c.is_err() { return; }
                    restart = true;
                    break;
                }
            };
            let Some(why) = ended.why else { return };
            errors.push(format!("{}: {}", source.name(), friendly(&why).trim_end_matches('.')));
            if ended.got_data {
                backoff = Duration::from_secs(5);
                restart = true;
                break;
            }
        }
        if restart {
            continue;
        }
        let msg = format!("Order book offline ({}). Retrying in {}s.", errors.join("; "), backoff.as_secs());
        if send(&tx, Update::BookFeed(FeedState::Down(msg))).is_err() {
            return;
        }
        tokio::select! {
            _ = sleep(backoff) => {}
            c = symbol.changed() => if c.is_err() { return; },
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

struct Ended {
    got_data: bool,
    /// None: the app is closing.
    why: Option<String>,
}

fn failed(got_data: bool, why: impl ToString) -> Ended {
    Ended { got_data, why: Some(why.to_string()) }
}

const CLOSING: Ended = Ended { got_data: true, why: None };

async fn stream(source: Source, sym: &str, tx: &Sender<Update>) -> Ended {
    let url = match source {
        Source::Binance => book::binance_url(sym),
        _ => crate::data::coinbase::URL.to_string(),
    };
    let mut ws = match timeout(CONNECT_TIMEOUT, connect_async(url.as_str())).await {
        Err(_) => return failed(false, "connection timed out"),
        Ok(Err(e)) => return failed(false, e),
        Ok(Ok((ws, _))) => ws,
    };
    if source == Source::Coinbase
        && let Err(e) = ws.send(Message::Text(book::coinbase_subscribe(sym).into())).await
    {
        return failed(false, e);
    }

    let mut cb = CoinbaseBook::default();
    let mut live = false;
    let mut last_book = Instant::now() - BOOK_EVERY;
    loop {
        let wait = if live { QUIET_TIMEOUT } else { CONNECT_TIMEOUT };
        let text = match timeout(wait, ws.next()).await {
            Err(_) => return failed(live, format!("no order data for {}s", wait.as_secs())),
            Ok(None) => return failed(live, "connection closed"),
            Ok(Some(Err(e))) => return failed(live, e),
            Ok(Some(Ok(Message::Text(t)))) => t,
            Ok(Some(Ok(Message::Ping(p)))) => {
                let _ = ws.send(Message::Pong(p)).await;
                continue;
            }
            Ok(Some(Ok(Message::Close(_)))) => return failed(live, "server closed the connection"),
            Ok(Some(Ok(_))) => continue,
        };
        let msg = match source {
            Source::Binance => book::parse_binance(text.as_str()),
            _ => cb.apply(text.as_str()),
        };
        let update = match msg {
            Msg::Book(b) => {
                if last_book.elapsed() < BOOK_EVERY {
                    continue;
                }
                last_book = Instant::now();
                Update::Book { symbol: sym.to_string(), book: b, source }
            }
            Msg::Print(p) => Update::Prints { symbol: sym.to_string(), prints: vec![p], source },
            Msg::Other => continue,
        };
        if !live {
            live = true;
            if send(tx, Update::BookFeed(FeedState::Live(source))).is_err() {
                return CLOSING;
            }
        }
        if send(tx, update).is_err() {
            return CLOSING;
        }
    }
}
