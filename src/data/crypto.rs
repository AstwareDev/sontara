//! The crypto feed: Binance first, Coinbase as the backup, then retry.
//!
//! The loop below is the fallback pattern every Sontara feed will use:
//!   1. Try each source in order. A source "fails" if it can't connect, or
//!      goes quiet for too long.
//!   2. If all of them fail, say so on screen and retry after a pause that
//!      grows from 5 seconds up to a minute.
//!   3. If the watchlist changes, reconnect at once with the new symbols.

use std::sync::mpsc::Sender;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

use super::{Feed, FeedState, Source, Update, binance, coinbase, send};

/// Common coins recognised by plain name. Anything written as `XYZ-USD` in
/// the watchlist counts as crypto too.
const KNOWN: &[&str] = &[
    "BTC", "ETH", "SOL", "XRP", "BNB", "DOGE", "ADA", "AVAX", "LINK", "DOT", "LTC", "TRX", "TON", "SHIB", "XLM", "BCH",
    "UNI", "NEAR", "APT", "ARB", "OP", "SUI", "PEPE", "ATOM", "FIL", "ETC", "AAVE",
];

/// The coin's everyday name, which news searches understand better than
/// the ticker.
pub fn name(symbol: &str) -> Option<&'static str> {
    Some(match symbol.trim_end_matches("-USD") {
        "BTC" => "Bitcoin",
        "ETH" => "Ethereum",
        "SOL" => "Solana",
        "XRP" => "XRP",
        "BNB" => "BNB",
        "DOGE" => "Dogecoin",
        "ADA" => "Cardano",
        "AVAX" => "Avalanche",
        "LINK" => "Chainlink",
        "DOT" => "Polkadot",
        "LTC" => "Litecoin",
        "TRX" => "Tron",
        "TON" => "Toncoin",
        "SHIB" => "Shiba Inu",
        "XLM" => "Stellar",
        "BCH" => "Bitcoin Cash",
        "UNI" => "Uniswap",
        "NEAR" => "NEAR Protocol",
        "SUI" => "Sui",
        "PEPE" => "Pepe coin",
        "ATOM" => "Cosmos",
        "ETC" => "Ethereum Classic",
        "AAVE" => "Aave",
        _ => return None,
    })
}

pub fn is_crypto(symbol: &str) -> bool {
    KNOWN.contains(&symbol) || symbol.ends_with("-USD")
}

/// The crypto symbols in a watchlist, as the base coin name (`BTC`).
pub fn symbols_in(watchlist: &[String]) -> Vec<String> {
    watchlist.iter().filter(|s| is_crypto(s)).map(|s| s.trim_end_matches("-USD").to_string()).collect()
}

const SOURCES: [Source; 2] = [Source::Binance, Source::Coinbase];
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const FIRST_TICK_TIMEOUT: Duration = Duration::from_secs(15);
const QUIET_TIMEOUT: Duration = Duration::from_secs(60);

pub async fn run(mut symbols: watch::Receiver<Vec<String>>, tx: Sender<Update>) {
    let mut backoff = Duration::from_secs(5);
    loop {
        let syms = symbols.borrow_and_update().clone();
        if syms.is_empty() {
            // Nothing to follow: sleep until the watchlist gains a coin.
            if symbols.changed().await.is_err() {
                return;
            }
            continue;
        }

        let mut errors: Vec<String> = Vec::new();
        let mut resubscribe = false;
        for source in SOURCES {
            if send(&tx, Update::Feed(Feed::Crypto, FeedState::Connecting(source))).is_err() {
                return;
            }
            let ended = tokio::select! {
                e = stream(source, &syms, &tx) => e,
                c = symbols.changed() => {
                    if c.is_err() { return; }
                    resubscribe = true;
                    break;
                }
            };
            match ended.why {
                None => return, // the app is closing
                Some(why) => errors.push(format!("{}: {}", source.name(), friendly(&why).trim_end_matches('.'))),
            }
            if ended.got_data {
                // It worked for a while, so this is a dropped connection, not
                // a dead source. Reconnect straight away, starting from the top.
                backoff = Duration::from_secs(5);
                resubscribe = true;
                break;
            }
        }
        if resubscribe {
            continue;
        }

        let msg = format!("Crypto prices are offline ({}). Retrying in {}s.", errors.join("; "), backoff.as_secs());
        if send(&tx, Update::Feed(Feed::Crypto, FeedState::Down(msg))).is_err() {
            return;
        }
        tokio::select! {
            _ = sleep(backoff) => {}
            c = symbols.changed() => if c.is_err() { return; },
        }
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

/// Rewords common network errors into something a person can act on.
pub(crate) fn friendly(err: &str) -> String {
    let e = err.to_ascii_lowercase();
    if e.contains("lookup address") || e.contains("no such host") || e.contains("name or service") {
        "can't reach the site, check the internet connection".into()
    } else if e.contains("451") || e.contains("403") {
        "blocked in this region".into()
    } else if e.contains("timed out") {
        "no answer, the connection timed out".into()
    } else {
        err.to_string()
    }
}

/// How a stream ended. `why: None` means the app is closing.
struct Ended {
    got_data: bool,
    why: Option<String>,
}

impl Ended {
    fn failed(got_data: bool, why: impl ToString) -> Self {
        Self { got_data, why: Some(why.to_string()) }
    }
}

/// Streams one source until it fails. Only returns on failure.
async fn stream(source: Source, syms: &[String], tx: &Sender<Update>) -> Ended {
    let url = match source {
        Source::Binance => binance::url(syms),
        _ => coinbase::URL.to_string(),
    };
    let mut ws = match timeout(CONNECT_TIMEOUT, connect_async(url.as_str())).await {
        Err(_) => return Ended::failed(false, "connection timed out"),
        Ok(Err(e)) => return Ended::failed(false, e),
        Ok(Ok((ws, _response))) => ws,
    };
    if source == Source::Coinbase
        && let Err(e) = ws.send(Message::Text(coinbase::subscribe(syms).into())).await
    {
        return Ended::failed(false, e);
    }

    let mut live = false;
    loop {
        let wait = if live { QUIET_TIMEOUT } else { FIRST_TICK_TIMEOUT };
        let msg = match timeout(wait, ws.next()).await {
            Err(_) => return Ended::failed(live, format!("no prices for {}s", wait.as_secs())),
            Ok(None) => return Ended::failed(live, "connection closed"),
            Ok(Some(Err(e))) => return Ended::failed(live, e),
            Ok(Some(Ok(m))) => m,
        };
        let text = match msg {
            Message::Text(t) => t,
            Message::Ping(p) => {
                let _ = ws.send(Message::Pong(p)).await;
                continue;
            }
            Message::Close(_) => return Ended::failed(live, "server closed the connection"),
            _ => continue,
        };
        let parsed = match source {
            Source::Binance => binance::parse(text.as_str()),
            _ => coinbase::parse(text.as_str()),
        };
        let Some((symbol, price, change_pct)) = parsed else { continue };
        if !live {
            live = true;
            if send(tx, Update::Feed(Feed::Crypto, FeedState::Live(source))).is_err() {
                return Ended { got_data: true, why: None };
            }
        }
        if send(tx, Update::Quote { symbol, price, change_pct, source }).is_err() {
            return Ended { got_data: true, why: None };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_errors_are_reworded() {
        assert!(friendly("IO error: failed to lookup address information").contains("internet"));
        assert!(friendly("HTTP error: 451 Unavailable For Legal Reasons").contains("region"));
        assert_eq!(friendly("something odd"), "something odd");
    }

    #[test]
    fn finds_crypto_in_watchlist() {
        let wl: Vec<String> = ["AAPL", "BTC", "ETH", "MATIC-USD", "SPY"].map(String::from).to_vec();
        assert_eq!(symbols_in(&wl), ["BTC", "ETH", "MATIC"]);
    }
}
