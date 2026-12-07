//! Tests API keys right after they are entered, with one small request
//! each, so a typo shows up immediately instead of as missing prices later.
//!
//! Keys go in request headers, never in the URL, so they can't end up in
//! logs or error messages.

use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(10);

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(TIMEOUT)
        .user_agent(concat!("sontara/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

/// Asks Alpaca's market data API for one snapshot.
pub async fn alpaca(client: &reqwest::Client, key_id: &str, secret: &str) -> Result<(), String> {
    let resp = client
        .get("https://data.alpaca.markets/v2/stocks/AAPL/snapshot")
        .query(&[("feed", "iex")])
        .header("APCA-API-KEY-ID", key_id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(()),
        401 | 403 => Err("Alpaca rejected these keys. Copy both again from the Paper Trading dashboard.".into()),
        429 => Err("Alpaca says too many requests. Wait a minute and try again.".into()),
        s => Err(format!("Alpaca answered with error {s}. Try again in a few minutes.")),
    }
}

/// Asks Finnhub for one quote.
pub async fn finnhub(client: &reqwest::Client, key: &str) -> Result<(), String> {
    let resp = client
        .get("https://finnhub.io/api/v1/quote")
        .query(&[("symbol", "AAPL")])
        .header("X-Finnhub-Token", key)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(()),
        401 | 403 => Err("Finnhub rejected this key. Copy it again from finnhub.io/dashboard.".into()),
        429 => Err("Finnhub's free limit was reached. Wait a minute and try again.".into()),
        s => Err(format!("Finnhub answered with error {s}. Try again in a few minutes.")),
    }
}

pub(crate) fn network(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "No answer within 10 seconds. Check the internet connection.".into()
    } else if e.is_connect() {
        "Couldn't connect. Check the internet connection.".into()
    } else {
        // without_url drops the address so nothing sensitive is shown.
        format!("Network error: {}", e.without_url())
    }
}
