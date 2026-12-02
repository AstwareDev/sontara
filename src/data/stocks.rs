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

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio::time::{interval, sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use super::{Feed, FeedState, Source, Update, alpaca, crypto::friendly, finnhub, keycheck, send, yahoo};
use crate::secrets::{self, KeyName};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// With no message for this long, send a ping; a second silence means the
/// connection is dead.
const IDLE: Duration = Duration::from_secs(45);
const YAHOO_EVERY: Duration = Duration::from_secs(15);

#[derive(Default, Clone)]
pub(crate) struct Keys {
    pub alpaca: Option<(String, String)>,
    pub finnhub: Option<String>,
}

pub(crate) fn load_keys() -> Keys {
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
                e = stream(source, &keys, &syms, &client, &tx) => e,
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

async fn stream(source: Source, keys: &Keys, syms: &[String], client: &reqwest::Client, tx: &Sender<Update>) -> Ended {
    match source {
        Source::Alpaca => match &keys.alpaca {
            Some((id, secret)) => stream_alpaca(id, secret, syms, client, tx).await,
            None => Ended::failed(false, "no keys"),
        },
        Source::Finnhub => match &keys.finnhub {
            Some(key) => stream_finnhub(key, syms, client, tx).await,
            None => Ended::failed(false, "no key"),
        },
        _ => poll_yahoo(syms, client, tx).await,
    }
}

async fn stream_alpaca(
    id: &str,
    secret: &str,
    syms: &[String],
    client: &reqwest::Client,
    tx: &Sender<Update>,
) -> Ended {
    // 1. Last price and yesterday's close, so prices show even when the market is shut.
    let mut prev: HashMap<String, f64> = HashMap::new();
    match alpaca::snapshots(client, id, secret, syms).await {
        Ok(list) => {
            for (sym, price, pc) in list {
                if !emit(tx, &sym, price, pc, Source::Alpaca) {
                    return Ended::closing();
                }
                prev.insert(sym, pc);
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
        let msg = match timeout(wait, ws.next()).await {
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
                    if let Err(e) = ws.send(Message::Text(alpaca::subscribe_message(syms).into())).await {
                        return Ended::failed(true, e);
                    }
                    if !live(tx, Source::Alpaca) {
                        return Ended::closing();
                    }
                }
                alpaca::Msg::Error(code) => return Ended::failed(authed, alpaca::error_text(code)),
                alpaca::Msg::Trade { symbol, price } => {
                    let pc = prev.get(&symbol).copied().unwrap_or(price);
                    if !emit(tx, &symbol, price, pc, Source::Alpaca) {
                        return Ended::closing();
                    }
                }
                alpaca::Msg::Other => {}
            }
        }
    }
}

async fn stream_finnhub(key: &str, syms: &[String], client: &reqwest::Client, tx: &Sender<Update>) -> Ended {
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
        for (sym, price) in finnhub::parse(text.as_str()) {
            let pc = prev.get(&sym).copied().unwrap_or(price);
            if !emit(tx, &sym, price, pc, Source::Finnhub) {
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
