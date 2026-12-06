//! The crypto order book feed: follows the one coin that is open on screen.
//!
//! Three ways to follow it (`BookFrom`):
//! - **Auto**: Binance first, Coinbase if Binance can't be reached, then
//!   retry with a growing pause (the same fallback as the price feeds).
//! - **One exchange**, picked by name (`book BTC kraken`).
//! - **All** exchanges at once, for the combined book (`book BTC all`).
//!
//! The connections themselves are in venues/run.rs, shared by every
//! exchange. Switching coins or exchanges reconnects at once. Stocks are
//! handled by the stock feed (stocks.rs), which already holds the one
//! connection Alpaca allows.

use std::sync::mpsc::Sender;
use std::time::Duration;

use futures_util::future::join_all;
use tokio::sync::watch;
use tokio::time::sleep;

use super::crypto::{friendly, is_crypto};
use super::venues::{self, run};
use super::{BookFrom, FeedState, Source, Update, send};

const AUTO: [Source; 2] = [Source::Binance, Source::Coinbase];

/// `symbol` is the coin to follow (`BTC`), or None when no order book is
/// on screen or the open ticker is a stock.
pub async fn run(mut symbol: watch::Receiver<Option<String>>, mut from: watch::Receiver<BookFrom>, tx: Sender<Update>) {
    let client = super::keycheck::client();
    loop {
        let sym = symbol.borrow_and_update().clone().filter(|s| is_crypto(s));
        let choice = *from.borrow_and_update();
        let Some(coin) = sym.map(|s| s.trim_end_matches("-USD").to_string()) else {
            tokio::select! {
                c = symbol.changed() => if c.is_err() { return; },
                c = from.changed() => if c.is_err() { return; },
            }
            continue;
        };
        let work = async {
            match choice {
                BookFrom::Auto => auto(&coin, &client, &tx).await,
                BookFrom::One(s) => one(s, &coin, &client, &tx).await,
                BookFrom::All => all(&coin, &client, &tx).await,
            }
        };
        tokio::select! {
            () = work => return, // the app is closing
            c = symbol.changed() => if c.is_err() { return; },
            c = from.changed() => if c.is_err() { return; },
        }
    }
}

/// Book and trade updates for the screen, from one exchange.
fn forward<'a>(
    coin: &'a str,
    source: Source,
    tx: &'a Sender<Update>,
) -> impl FnMut(run::Out) -> Result<(), super::Closed> + 'a {
    move |o| match o {
        run::Out::Book(book) => send(tx, Update::Book { symbol: coin.to_string(), book, source }),
        run::Out::Prints(prints) => send(tx, Update::Prints { symbol: coin.to_string(), prints, source }),
        run::Out::Live => Ok(()),
    }
}

async fn one(source: Source, coin: &str, client: &reqwest::Client, tx: &Sender<Update>) {
    let Some(venue) = venues::venue(source) else { return };
    run::follow(venue, coin, client, |s| send(tx, Update::BookFeed(s)), forward(coin, source, tx)).await;
}

/// Every exchange at once, each on its own connection and retry loop. Their
/// states go out one by one, for the combined book's header.
async fn all(coin: &str, client: &reqwest::Client, tx: &Sender<Update>) {
    let each = venues::ALL.into_iter().filter_map(venues::venue).map(|venue| {
        let source = venue.source();
        run::follow(venue, coin, client, move |s| send(tx, Update::VenueFeed(source, s)), forward(coin, source, tx))
    });
    join_all(each).await;
}

/// Binance, then Coinbase, then a growing pause.
async fn auto(coin: &str, client: &reqwest::Client, tx: &Sender<Update>) {
    let mut backoff = Duration::from_secs(5);
    loop {
        let mut errors = Vec::new();
        let mut restart = false;
        for source in AUTO {
            let Some(venue) = venues::venue(source) else { continue };
            if send(tx, Update::BookFeed(FeedState::Connecting(source))).is_err() {
                return;
            }
            let mut fwd = forward(coin, source, tx);
            let mut on = |o: run::Out| match o {
                run::Out::Live => send(tx, Update::BookFeed(FeedState::Live(source))),
                o => fwd(o),
            };
            let ended = run::stream(venue, coin, client, &mut on).await;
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
        if send(tx, Update::BookFeed(FeedState::Down(msg))).is_err() {
            return;
        }
        sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

/// While the exchange comparison is open: every exchange's ticker for the
/// coin, asked for together every few seconds. Each answer goes out as it
/// lands, so one slow exchange never holds up the rest.
pub async fn tickers(mut symbol: watch::Receiver<Option<String>>, tx: Sender<Update>) {
    const EVERY: Duration = Duration::from_secs(5);
    let client = super::keycheck::client();
    loop {
        let Some(coin) = symbol.borrow_and_update().clone().filter(|s| is_crypto(s)) else {
            if symbol.changed().await.is_err() {
                return;
            }
            continue;
        };
        let coin = coin.trim_end_matches("-USD").to_string();
        let round = venues::ALL.into_iter().filter_map(venues::venue).map(|venue| {
            let (client, tx, coin) = (&client, &tx, &coin);
            async move {
                let result = run::ticker(client, venue, coin).await;
                send(tx, Update::VenueTicker { symbol: coin.clone(), source: venue.source(), result })
            }
        });
        let sent = join_all(round).await;
        if sent.iter().any(Result::is_err) {
            return;
        }
        tokio::select! {
            _ = sleep(EVERY) => {}
            c = symbol.changed() => if c.is_err() { return; },
        }
    }
}
