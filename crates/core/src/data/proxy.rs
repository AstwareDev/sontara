//! A narrow door for the web UI's own data pages (Whales, address lookups).
//!
//! The pages used to call the sources straight from the web view, which
//! needs each host in the CSP and each source to allow cross-origin reads.
//! Asking from here has neither limit, and it keeps one place that says
//! which hosts the UI may reach: only the ones listed below, over https.

use std::time::Duration;

/// Hosts the UI may read. Everything else is refused.
pub const HOSTS: &[&str] = &[
    "api.hyperliquid.xyz",
    "stats-data.hyperliquid.xyz",
    "api.blockchair.com",
    "api.coingecko.com",
    "mempool.space",
    "ethereum-rpc.publicnode.com",
    "blockstream.info",
    "www.walletexplorer.com",
    "api.worldbank.org",
    "bff.capitoltrades.com",
];

/// True when `url` is https and its host is on the list.
pub fn allowed(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .is_some_and(|u| u.scheme() == "https" && u.host_str().is_some_and(|h| HOSTS.contains(&h)))
}

/// GETs `url`, or POSTs `body` (JSON) when there is one, and returns the text.
pub async fn fetch(client: &reqwest::Client, url: &str, body: Option<&str>) -> Result<String, String> {
    if !allowed(url) {
        return Err(format!("not allowed: {url}"));
    }
    // The leaderboard file is large; every other answer is small.
    let limit = if url.contains("stats-data.") { 180 } else { 45 };
    let req = match body {
        Some(b) => client.post(url).header("Content-Type", "application/json").body(b.to_owned()),
        None => client.get(url),
    };
    let resp = req.timeout(Duration::from_secs(limit)).send().await.map_err(|e| format!("{e}"))?;
    let status = resp.status();
    if !status.is_success() {
        let host = resp.url().host_str().unwrap_or("source").to_owned();
        return Err(format!("{host} answered {}", status.as_u16()));
    }
    resp.text().await.map_err(|e| format!("{e}"))
}

#[cfg(test)]
mod tests {
    use super::allowed;

    #[test]
    fn only_listed_https_hosts() {
        assert!(allowed("https://mempool.space/api/address/abc"));
        assert!(allowed("https://api.hyperliquid.xyz/info"));
        assert!(!allowed("http://mempool.space/api"));
        assert!(!allowed("https://evil.example/mempool.space"));
        assert!(!allowed("https://mempool.space.evil.example/x"));
        assert!(!allowed("file:///etc/passwd"));
    }
}
