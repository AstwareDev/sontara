//! The stock feed: Alpaca first, then Finnhub, then Yahoo.
//!
//! Same fallback pattern as the crypto feed (see crypto.rs), with three
//! differences:
//! - Sources that need a key are skipped when the key isn't set, so the
//!   feed works with no keys at all (on Yahoo).
//! - Saving new keys reconnects straight away.
//! - Stocks don't trade at night or at weekends, so a quiet stream is
//!   normal. Instead of treating silence as failure, the connection is
//!   checked with a ping.
//!
//! Currencies and metals (see fx.rs) are on this feed too, but only Yahoo
//! has them. Whatever source is live for the stocks, they are asked of
//! Yahoo alongside it.
//!
//! The stream also feeds the order book panel for the stock that is open:
//! its trades (time and sales) and, on Alpaca, the best bid and ask on IEX.
//! Free stock feeds don't publish deeper levels.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio::time::{interval, sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use super::book::{Book, Print, Side};
use super::{Feed, FeedState, Source, Update, alpaca, crypto, finnhub, fx, keycheck, send, yahoo};
use crate::secrets::{self, KeyName};
use crypto::friendly;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// With no message for this long, send a ping; a second silence means the
/// connection is dead.
const IDLE: Duration = Duration::from_secs(45);
const YAHOO_EVERY: Duration = Duration::from_secs(15);

#[derive(Default, Clone)]
pub struct Keys {
    pub alpaca: Option<(String, String)>,
    pub finnhub: Option<String>,
}

pub fn load_keys() -> Keys {
    let get = |k| secrets::load(k).ok().flatten().map(|(v, _)| v);
    Keys { alpaca: get(KeyName::AlpacaId).zip(get(KeyName::AlpacaSecret)), finnhub: get(KeyName::Finnhub) }
}

/// Sources to try, in order, given which keys exist.
fn sources(keys: &Keys) -> Vec<Source> {
    let mut list = Vec::new();
    if keys.alpaca.is_some() {
        list.push(Source::Alpaca);
    }
    if keys.finnhub.is_some() {
        list.push(Source::Finnhub);
    }
    list.push(Source::Yahoo);
    list
}

pub async fn run(
    mut symbols: watch::Receiver<Vec<String>>,
    mut keys_changed: watch::Receiver<u64>,
    mut book: watch::Receiver<Option<String>>,
    tx: Sender<Update>,
) {
    let client = keycheck::client();
    let mut backoff = Duration::from_secs(5);
    loop {
        let syms = symbols.borrow_and_update().clone();
        keys_changed.borrow_and_update();
        if syms.is_empty() {
            tokio::select! {
                c = symbols.changed() => if c.is_err() { return; },
                _ = keys_changed.changed() => {}
            }
            continue;
        }
        // The keyring may block briefly (it can ask to be unlocked), so read it off the async threads.
        let keys = tokio::task::spawn_blocking(load_keys).await.unwrap_or_default();

        let mut errors: Vec<String> = Vec::new();
        let mut restart = false;
        for source in sources(&keys) {
            if send(&tx, Update::Feed(Feed::Stocks, FeedState::Connecting(source))).is_err() {
                return;
            }
            let ended = tokio::select! {
                e = stream(source, &keys, &syms, &client, &mut book, &tx) => e,
                c = symbols.changed() => {
                    if c.is_err() { return; }
                    restart = true;
                    break;
                }
                _ = keys_changed.changed() => {
                    restart = true;
                    break;
                }
            };
            match ended.why {
                None => return,
                Some(why) => errors.push(format!("{}: {}", source.name(), friendly(&why).trim_end_matches('.'))),
            }
            if ended.got_data {
                backoff = Duration::from_secs(5);
                restart = true;
                break;
            }
        }
        if restart {
            continue;
        }

        let msg = format!("Stock prices are offline ({}). Retrying in {}s.", errors.join("; "), backoff.as_secs());
        if send(&tx, Update::Feed(Feed::Stocks, FeedState::Down(msg))).is_err() {
            return;
        }
        tokio::select! {
            _ = sleep(backoff) => {}
            c = symbols.changed() => if c.is_err() { return; },
            _ = keys_changed.changed() => backoff = Duration::from_secs(5),
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

/// How a source ended. `why: None` means the app is closing.
struct Ended {
    got_data: bool,
    why: Option<String>,
}

impl Ended {
    fn failed(got_data: bool, why: impl ToString) -> Self {
        Self { got_data, why: Some(why.to_string()) }
    }
    fn closing() -> Self {
        Self { got_data: true, why: None }
    }
}

/// Sends a price with its day change. Returns false when the app is closing.
fn emit(tx: &Sender<Update>, symbol: &str, price: f64, prev_close: f64, source: Source) -> bool {
    let change_pct = if prev_close > 0.0 { (price - prev_close) / prev_close * 100.0 } else { 0.0 };
    send(tx, Update::Quote { symbol: symbol.to_string(), price, change_pct, source }).is_ok()
}

fn live(tx: &Sender<Update>, source: Source) -> bool {
    send(tx, Update::Feed(Feed::Stocks, FeedState::Live(source))).is_ok()
}

/// The stock whose order book is on screen, if it is a stock.
fn book_stock(book: &watch::Receiver<Option<String>>) -> Option<String> {
    book.borrow().clone().filter(|s| !crypto::is_crypto(s) && !fx::is_fx(s))
}

/// Sends one trade to the order book panel. Returns false when the app is closing.
fn print(tx: &Sender<Update>, symbol: &str, price: f64, size: f64, time_ms: i64, source: Source) -> bool {
    let prints = vec![Print { price, size, time_ms, side: Side::Unknown, venue: None }];
    send(tx, Update::Prints { symbol: symbol.to_string(), prints, source }).is_ok()
}

fn quote(tx: &Sender<Update>, symbol: &str, book: Book) -> bool {
    send(tx, Update::Book { symbol: symbol.to_string(), book, source: Source::Alpaca }).is_ok()
}

async fn stream(
    source: Source,
    keys: &Keys,
    syms: &[String],
    client: &reqwest::Client,
    book: &mut watch::Receiver<Option<String>>,
    tx: &Sender<Update>,
) -> Ended {
    // Alpaca and Finnhub know stocks only; the currencies and metals go to Yahoo.
    let (money, stocks): (Vec<String>, Vec<String>) = syms.iter().cloned().partition(|s| fx::is_fx(s));
    if source == Source::Yahoo || stocks.is_empty() {
        return poll_yahoo(syms, client, tx).await;
    }
    let main = async {
        match source {
            Source::Alpaca => match &keys.alpaca {
                Some((id, secret)) => stream_alpaca(id, secret, &stocks, client, book, tx).await,
                None => Ended::failed(false, "no keys"),
            },
            Source::Finnhub => match &keys.finnhub {
                Some(key) => stream_finnhub(key, &stocks, client, book, tx).await,
                None => Ended::failed(false, "no key"),
            },
            _ => poll_yahoo(&stocks, client, tx).await,
        }
    };
    if money.is_empty() {
        return main.await;
    }
    tokio::select! {
        ended = main => ended,
        // It only returns when the app is closing.
        () = poll_money(&money, client, tx) => Ended::closing(),
    }
}

/// Asks Yahoo for the currencies and metals every 15 seconds, next to a
/// stock source that cannot. A failed round is skipped quietly: the stocks
/// beside them decide whether the feed is up. Returns when the app closes.
async fn poll_money(syms: &[String], client: &reqwest::Client, tx: &Sender<Update>) {
    let mut tick = interval(YAHOO_EVERY);
    loop {
        tick.tick().await;
        for sym in syms {
            if let Ok(Some((price, pc))) = yahoo::quote(client, sym).await
                && !emit(tx, sym, price, pc, Source::Yahoo)
            {
                return;
            }
        }
    }
}

async fn stream_alpaca(
    id: &str,
    secret: &str,
    syms: &[String],
    client: &reqwest::Client,
    book: &mut watch::Receiver<Option<String>>,
    tx: &Sender<Update>,
) -> Ended {
    // 1. Last price, yesterday's close and the last quote, so prices show
    //    even when the market is shut.
    let mut prev: HashMap<String, f64> = HashMap::new();
    let mut quoted = book_stock(book);
    match alpaca::snaps(client, id, secret, syms).await {
        Ok(list) => {
            for s in list {
                if !emit(tx, &s.symbol, s.price, s.prev, Source::Alpaca) {
                    return Ended::closing();
                }
                if quoted.as_ref() == Some(&s.symbol)
                    && let Some(q) = s.quote
                    && !quote(tx, &s.symbol, q)
                {
                    return Ended::closing();
                }
                prev.insert(s.symbol, s.prev);
            }
        }
        Err(e) => return Ended::failed(false, e),
    }

    // 2. The live stream: connect, log in, subscribe.
    let mut ws = match timeout(CONNECT_TIMEOUT, connect_async(alpaca::STREAM_URL)).await {
        Err(_) => return Ended::failed(false, "connection timed out"),
        Ok(Err(e)) => return Ended::failed(false, e),
        Ok(Ok((ws, _))) => ws,
    };
    if let Err(e) = ws.send(Message::Text(alpaca::auth_message(id, secret).into())).await {
        return Ended::failed(false, e);
    }

    let mut authed = false;
    let mut pinged = false;
    loop {
        let wait = if authed { IDLE } else { CONNECT_TIMEOUT };
        let next = tokio::select! {
            n = timeout(wait, ws.next()) => n,
            c = book.changed() => {
                if c.is_err() {
                    return Ended::closing();
                }
                // Another ticker opened: move the quotes over without
                // reconnecting (the free plan allows one connection).
                let want = book_stock(book);
                if authed && want != quoted {
                    let msgs = quoted.iter().map(|s| alpaca::quotes_message(false, s))
                        .chain(want.iter().map(|s| alpaca::quotes_message(true, s)));
                    for m in msgs.collect::<Vec<_>>() {
                        if let Err(e) = ws.send(Message::Text(m.into())).await {
                            return Ended::failed(true, e);
                        }
                    }
                    // The last quote, so the panel isn't empty until the next one.
                    if let Some(w) = &want
                        && let Ok(list) = alpaca::snaps(client, id, secret, std::slice::from_ref(w)).await
                    {
                        for s in list {
                            if let Some(q) = s.quote && !quote(tx, &s.symbol, q) {
                                return Ended::closing();
                            }
                        }
                    }
                }
                quoted = want;
                continue;
            }
        };
        let msg = match next {
            Err(_) if authed && !pinged => {
                pinged = true;
                let _ = ws.send(Message::Ping(Vec::new().into())).await;
                continue;
            }
            Err(_) => return Ended::failed(authed, "no answer from Alpaca"),
            Ok(None) => return Ended::failed(authed, "connection closed"),
            Ok(Some(Err(e))) => return Ended::failed(authed, e),
            Ok(Some(Ok(m))) => m,
        };
        pinged = false;
        let text = match msg {
            Message::Text(t) => t,
            Message::Ping(p) => {
                let _ = ws.send(Message::Pong(p)).await;
                continue;
            }
            Message::Close(_) => return Ended::failed(authed, "Alpaca closed the connection"),
            _ => continue,
        };
        for m in alpaca::parse(text.as_str()) {
            match m {
                alpaca::Msg::Authenticated => {
                    authed = true;
                    quoted = book_stock(book);
                    let sub = alpaca::subscribe_message(syms, quoted.as_deref());
                    if let Err(e) = ws.send(Message::Text(sub.into())).await {
                        return Ended::failed(true, e);
                    }
                    if !live(tx, Source::Alpaca) {
                        return Ended::closing();
                    }
                }
                alpaca::Msg::Error(code) => return Ended::failed(authed, alpaca::error_text(code)),
                alpaca::Msg::Trade { symbol, price, size, time_ms } => {
                    let pc = prev.get(&symbol).copied().unwrap_or(price);
                    if !emit(tx, &symbol, price, pc, Source::Alpaca) {
                        return Ended::closing();
                    }
                    if quoted.as_ref() == Some(&symbol) && !print(tx, &symbol, price, size, time_ms, Source::Alpaca) {
                        return Ended::closing();
                    }
                }
                alpaca::Msg::Quote { symbol, book: b } => {
                    if quoted.as_ref() == Some(&symbol) && !quote(tx, &symbol, b) {
                        return Ended::closing();
                    }
                }
                alpaca::Msg::Other => {}
            }
        }
    }
}

async fn stream_finnhub(
    key: &str,
    syms: &[String],
    client: &reqwest::Client,
    book: &watch::Receiver<Option<String>>,
    tx: &Sender<Update>,
) -> Ended {
    let mut prev: HashMap<String, f64> = HashMap::new();
    for sym in syms {
        match finnhub::quote(client, key, sym).await {
            Ok(Some((price, pc))) => {
                if !emit(tx, sym, price, pc, Source::Finnhub) {
                    return Ended::closing();
                }
                prev.insert(sym.clone(), pc);
            }
            Ok(None) => {}
            Err(e) => return Ended::failed(false, e),
        }
    }

    let mut ws = match timeout(CONNECT_TIMEOUT, connect_async(finnhub::stream_url(key))).await {
        Err(_) => return Ended::failed(false, "connection timed out"),
        // Shown without the address, which holds the key.
        Ok(Err(e)) => return Ended::failed(false, e),
        Ok(Ok((ws, _))) => ws,
    };
    for sym in syms {
        if let Err(e) = ws.send(Message::Text(finnhub::subscribe_message(sym).into())).await {
            return Ended::failed(false, e);
        }
    }
    if !live(tx, Source::Finnhub) {
        return Ended::closing();
    }

    let mut pinged = false;
    loop {
        let msg = match timeout(IDLE, ws.next()).await {
            Err(_) if !pinged => {
                pinged = true;
                let _ = ws.send(Message::Ping(Vec::new().into())).await;
                continue;
            }
            Err(_) => return Ended::failed(true, "no answer from Finnhub"),
            Ok(None) => return Ended::failed(true, "connection closed"),
            Ok(Some(Err(e))) => return Ended::failed(true, e),
            Ok(Some(Ok(m))) => m,
        };
        pinged = false;
        let text = match msg {
            Message::Text(t) => t,
            Message::Ping(p) => {
                let _ = ws.send(Message::Pong(p)).await;
                continue;
            }
            Message::Close(_) => return Ended::failed(true, "Finnhub closed the connection"),
            _ => continue,
        };
        // Finnhub sends trades only (no bids or asks); the order book
        // panel shows them as time and sales.
        let shown = book_stock(book);
        for (sym, price, size, time_ms) in finnhub::parse(text.as_str()) {
            let pc = prev.get(&sym).copied().unwrap_or(price);
            if !emit(tx, &sym, price, pc, Source::Finnhub) {
                return Ended::closing();
            }
            if shown.as_ref() == Some(&sym) && !print(tx, &sym, price, size, time_ms, Source::Finnhub) {
                return Ended::closing();
            }
        }
    }
}

async fn poll_yahoo(syms: &[String], client: &reqwest::Client, tx: &Sender<Update>) -> Ended {
    let mut tick = interval(YAHOO_EVERY);
    let mut got_any = false;
    let mut failed_rounds = 0;
    loop {
        tick.tick().await;
        let mut last_error = None;
        let mut ok = 0;
        for sym in syms {
            match yahoo::quote(client, sym).await {
                Ok(Some((price, pc))) => {
                    ok += 1;
                    if !emit(tx, sym, price, pc, Source::Yahoo) {
                        return Ended::closing();
                    }
                }
                Ok(None) => {}
                Err(e) => last_error = Some(e),
            }
        }
        if ok > 0 {
            failed_rounds = 0;
            if !got_any {
                got_any = true;
                if !live(tx, Source::Yahoo) {
                    return Ended::closing();
                }
            }
        } else if let Some(e) = last_error {
            failed_rounds += 1;
            if !got_any || failed_rounds >= 3 {
                return Ended::failed(got_any, e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sources_follow_available_keys() {
        assert_eq!(sources(&Keys::default()), [Source::Yahoo]);
        let all = Keys { alpaca: Some(("id".into(), "s".into())), finnhub: Some("k".into()) };
        assert_eq!(sources(&all), [Source::Alpaca, Source::Finnhub, Source::Yahoo]);
    }
}
