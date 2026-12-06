//! The shared connection loop for every exchange: connect, subscribe,
//! keep the connection alive, keep the book, pass on books and trades.
//! Also the ticker requests behind the exchange comparison.

use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::time::{interval, sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use super::{Connect, Event, LevelBook, Ticker, Venue, cryptocom, kucoin};
use crate::data::book::{Book, Print};
use crate::data::crypto::friendly;
use crate::data::{Closed, Source};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// A live book changes many times a second; this much silence means the
/// connection is dead. Quiet coins on small exchanges can go a while
/// without a change, so this is generous.
const QUIET_TIMEOUT: Duration = Duration::from_secs(45);
/// The screen needs at most ten books a second from each exchange.
const BOOK_EVERY: Duration = Duration::from_millis(100);
/// How often to ask exchanges that have no websocket we can read.
const POLL_EVERY: Duration = Duration::from_millis(1200);

/// What a stream passes on.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// The first data arrived.
    Live,
    Book(Book),
    /// Trades, oldest first.
    Prints(Vec<Print>),
}

/// How a stream ended. `why: None` means the app is closing.
pub struct Ended {
    pub got_data: bool,
    pub why: Option<String>,
}

fn failed(got_data: bool, why: impl ToString) -> Ended {
    Ended { got_data, why: Some(why.to_string()) }
}

const CLOSING: Ended = Ended { got_data: true, why: None };

/// Keeps the book and turns events into what the screen wants. Shared by
/// the websocket and polling paths.
struct Keeper<'a, F> {
    book: LevelBook,
    live: bool,
    last_book: Instant,
    on: &'a mut F,
}

impl<F: FnMut(Out) -> Result<(), Closed>> Keeper<'_, F> {
    /// Ok(true) when this event carried market data.
    fn take(&mut self, e: Event) -> Result<bool, Closed> {
        let out = match e {
            Event::Snapshot { .. } | Event::Delta { .. } => {
                let snapshot = matches!(e, Event::Snapshot { .. });
                if !self.book.apply(&e) {
                    return Ok(false);
                }
                // A snapshot always goes out (it may be the first); changes
                // are thinned to what the screen can show.
                if !snapshot && self.last_book.elapsed() < BOOK_EVERY {
                    return Ok(true);
                }
                self.last_book = Instant::now();
                Out::Book(self.book.book())
            }
            Event::Trades(mut prints) => {
                prints.sort_by_key(|p| p.time_ms);
                Out::Prints(prints)
            }
            Event::Reply(_) => return Ok(false),
        };
        if !self.live {
            self.live = true;
            (self.on)(Out::Live)?;
        }
        (self.on)(out)?;
        Ok(true)
    }
}

/// Streams one exchange's book and trades for a coin (`BTC`) until the
/// connection fails, calling `on` with what arrives. Only returns on
/// failure, or when `on` says the app is closing.
pub async fn stream<F>(venue: &dyn Venue, coin: &str, client: &reqwest::Client, on: &mut F) -> Ended
where
    F: FnMut(Out) -> Result<(), Closed>,
{
    let mut keeper = Keeper { book: LevelBook::new(venue.keep()), live: false, last_book: Instant::now(), on };
    let (url, subscribe, ping) = match venue.connect(coin) {
        Connect::Ws { url, subscribe, ping } => (url, subscribe, ping),
        Connect::Poll { book, trades } => return poll(client, venue, &book, &trades, &mut keeper).await,
        Connect::KucoinToken => {
            let body = match client.post(kucoin::TOKEN_URL).send().await {
                Ok(r) => r.text().await.unwrap_or_default(),
                Err(e) => return failed(false, e),
            };
            match kucoin::bullet(&body) {
                Ok((url, every)) => (url, kucoin::subscribe(coin), Some((every, String::new()))),
                Err(e) => return failed(false, e),
            }
        }
    };

    let mut ws = match timeout(CONNECT_TIMEOUT, connect_async(url.as_str())).await {
        Err(_) => return failed(false, "connection timed out"),
        Ok(Err(e)) => return failed(false, e),
        Ok(Ok((ws, _))) => ws,
    };
    if venue.source() == Source::CryptoCom {
        sleep(cryptocom::SETTLE).await;
    }
    for msg in subscribe {
        if let Err(e) = ws.send(Message::Text(msg.into())).await {
            return failed(false, e);
        }
    }

    // Exchanges that want to hear from us get a ping on a timer. KuCoin's
    // carries a fresh id each time, so it is built when sent.
    let every = ping.as_ref().map_or(Duration::from_secs(3600), |(d, _)| *d);
    let mut ticks = interval(every);
    ticks.tick().await;
    let mut last_data = Instant::now();
    loop {
        let wait = if keeper.live { QUIET_TIMEOUT } else { CONNECT_TIMEOUT + Duration::from_secs(5) };
        let left = wait.saturating_sub(last_data.elapsed());
        let msg = tokio::select! {
            m = timeout(left, ws.next()) => m,
            _ = ticks.tick(), if ping.is_some() => {
                let text = match &ping {
                    Some((_, t)) if !t.is_empty() => t.clone(),
                    _ => kucoin::ping(),
                };
                if let Err(e) = ws.send(Message::Text(text.into())).await {
                    return failed(keeper.live, e);
                }
                continue;
            }
        };
        let text = match msg {
            Err(_) => return failed(keeper.live, format!("no market data for {}s", wait.as_secs())),
            Ok(None) => return failed(keeper.live, "connection closed"),
            Ok(Some(Err(e))) => return failed(keeper.live, e),
            Ok(Some(Ok(Message::Text(t)))) => t,
            Ok(Some(Ok(Message::Ping(p)))) => {
                let _ = ws.send(Message::Pong(p)).await;
                continue;
            }
            Ok(Some(Ok(Message::Close(_)))) => return failed(keeper.live, "server closed the connection"),
            Ok(Some(Ok(_))) => continue,
        };
        for e in venue.parse(text.as_str()) {
            if let Event::Reply(r) = &e
                && let Err(err) = ws.send(Message::Text(r.clone().into())).await
            {
                return failed(keeper.live, err);
            }
            match keeper.take(e) {
                Ok(true) => last_data = Instant::now(),
                Ok(false) => {}
                Err(Closed) => return CLOSING,
            }
        }
    }
}

/// The polling path: the book and recent trades over the web, on a timer.
/// Only trades newer than the last ones seen are passed on.
async fn poll<F>(
    client: &reqwest::Client,
    venue: &dyn Venue,
    book_url: &str,
    trades_url: &str,
    keeper: &mut Keeper<'_, F>,
) -> Ended
where
    F: FnMut(Out) -> Result<(), Closed>,
{
    let mut newest: Option<i64> = None;
    let mut failures = 0;
    loop {
        let (book, trades) = tokio::join!(get(client, book_url), get(client, trades_url));
        let mut got = false;
        for body in [book, trades] {
            let body = match body {
                Ok(b) => b,
                Err(e) => {
                    failures += 1;
                    if failures >= 3 {
                        return failed(keeper.live, e);
                    }
                    continue;
                }
            };
            for mut e in venue.parse(&body) {
                if let Event::Trades(prints) = &mut e {
                    let since = newest;
                    newest = prints.iter().map(|p| p.time_ms).max().max(newest);
                    prints.retain(|p| since.is_none_or(|n| p.time_ms > n));
                    if prints.is_empty() {
                        continue;
                    }
                }
                match keeper.take(e) {
                    Ok(g) => got |= g,
                    Err(Closed) => return CLOSING,
                }
            }
        }
        if got {
            failures = 0;
        } else if !keeper.live {
            return failed(false, "no market data for this coin");
        }
        sleep(POLL_EVERY).await;
    }
}

/// One GET, giving the body even for an error status (exchanges explain
/// "unknown symbol" in the body).
async fn get(client: &reqwest::Client, url: &str) -> Result<String, String> {
    let resp = client.get(url).send().await.map_err(|e| friendly(&e.to_string()))?;
    let status = resp.status();
    if status.as_u16() == 451 || status.as_u16() == 403 {
        return Err("blocked in this region".into());
    }
    resp.text().await.map_err(|e| e.to_string())
}

/// The ticker for a coin on one exchange.
pub async fn ticker(client: &reqwest::Client, venue: &dyn Venue, coin: &str) -> Result<Ticker, String> {
    let mut bodies = Vec::new();
    for url in venue.ticker_urls(coin) {
        bodies.push(get(client, &url).await?);
    }
    venue.parse_ticker(&bodies)
}

/// Keeps one exchange's stream going for a coin: reconnects straight away
/// after a dropped connection, and after a pause that grows from 5 seconds
/// to a minute when the exchange can't be reached. `state` reports each
/// change of state; it returns Err when the app is closing.
pub async fn follow<S, F>(venue: &dyn Venue, coin: &str, client: &reqwest::Client, mut state: S, mut on: F)
where
    S: FnMut(crate::data::FeedState) -> Result<(), Closed>,
    F: FnMut(Out) -> Result<(), Closed>,
{
    use crate::data::FeedState;
    let source = venue.source();
    let mut backoff = Duration::from_secs(5);
    loop {
        if state(FeedState::Connecting(source)).is_err() {
            return;
        }
        let mut forward = |o: Out| match o {
            Out::Live => state(FeedState::Live(source)),
            o => on(o),
        };
        let ended = stream(venue, coin, client, &mut forward).await;
        let Some(why) = ended.why else { return };
        if ended.got_data {
            backoff = Duration::from_secs(5);
            continue;
        }
        let msg =
            format!("{}: {}. Retrying in {}s.", source.name(), friendly(&why).trim_end_matches('.'), backoff.as_secs());
        if state(FeedState::Down(msg)).is_err() {
            return;
        }
        sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::book::{Level, Side};

    #[test]
    fn keeper_thins_changes_but_never_snapshots() {
        let mut seen = Vec::new();
        let mut on = |o: Out| {
            seen.push(o);
            Ok(())
        };
        let mut k = Keeper { book: LevelBook::new(20), live: false, last_book: Instant::now(), on: &mut on };
        let l = |p| Level { price: p, size: 1.0 };
        assert_eq!(k.take(Event::Delta { bids: vec![l(1.0)], asks: vec![] }).ok(), Some(false));
        k.take(Event::Snapshot { bids: vec![l(1.0)], asks: vec![l(2.0)] }).ok();
        // Straight after a book: counted as data, but not sent again yet.
        assert_eq!(k.take(Event::Delta { bids: vec![l(1.5)], asks: vec![] }).ok(), Some(true));
        let p = |t| Print { price: 1.0, size: 1.0, time_ms: t, side: Side::Buy, venue: None };
        k.take(Event::Trades(vec![p(3), p(1)])).ok();
        assert!(matches!(seen[0], Out::Live));
        assert!(matches!(&seen[1], Out::Book(b) if b.bids.len() == 1));
        assert!(matches!(&seen[2], Out::Prints(ps) if ps[0].time_ms == 1));
        assert_eq!(seen.len(), 3);
    }
}
