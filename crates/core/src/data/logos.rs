//! Company and coin logos, for the desktop app (and any other front end).
//!
//! Each kind of ticker has a list of free sources, tried in order:
//!
//! - **Coins:** CoinCap's icon set, the open cryptocurrency-icons set,
//!   then CoinGecko's search (which knows nearly every coin).
//! - **Stocks:** Finnhub's company profile (with a key), then two public
//!   logo services that need no key.
//!
//! Only real images are accepted: an answer is checked by its first bytes,
//! not by what the server says it is, so an error page never shows up as a
//! broken picture. Saving them is up to the caller.

use serde::Deserialize;

use super::crypto;

/// Largest logo accepted, so a wrong answer can't fill memory.
const MAX_BYTES: usize = 512 * 1024;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Logo {
    /// "image/png", "image/svg+xml", …
    pub mime: &'static str,
    pub bytes: Vec<u8>,
    /// Where it came from, for the curious.
    pub from: &'static str,
}

/// What kind of image these bytes are, or None if they aren't one.
pub fn sniff(b: &[u8]) -> Option<&'static str> {
    if b.len() < 64 {
        return None;
    }
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some("image/png");
    }
    if b.starts_with(b"\xff\xd8\xff") {
        return Some("image/jpeg");
    }
    if b.starts_with(b"GIF8") {
        return Some("image/gif");
    }
    if b.len() > 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if b.starts_with(&[0, 0, 1, 0]) {
        return Some("image/x-icon");
    }
    let head = String::from_utf8_lossy(&b[..b.len().min(512)]).trim_start().to_ascii_lowercase();
    if head.starts_with("<svg") || (head.starts_with("<?xml") && head.contains("<svg")) {
        return Some("image/svg+xml");
    }
    None
}

/// The ticker as the logo services spell it.
fn clean(symbol: &str) -> String {
    symbol.trim().trim_end_matches("-USD").to_ascii_uppercase()
}

/// Direct image addresses to try for a coin.
pub fn coin_urls(symbol: &str) -> Vec<String> {
    let s = clean(symbol).to_ascii_lowercase();
    vec![
        format!("https://assets.coincap.io/assets/icons/{s}@2x.png"),
        format!("https://cdn.jsdelivr.net/gh/spothq/cryptocurrency-icons@master/128/color/{s}.png"),
    ]
}

/// Direct image addresses to try for a stock (after Finnhub).
pub fn stock_urls(symbol: &str) -> Vec<String> {
    // Class shares: BRK.B is BRK-B to these services.
    let s = clean(symbol).replace('.', "-");
    vec![
        format!("https://financialmodelingprep.com/image-stock/{s}.png"),
        format!("https://assets.parqet.com/logos/symbol/{s}?format=png"),
    ]
}

/// Downloads one image, if the answer really is one.
async fn image(client: &reqwest::Client, url: &str) -> Option<(&'static str, Vec<u8>)> {
    let resp = client.get(url).send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    if resp.content_length().is_some_and(|n| n as usize > MAX_BYTES) {
        return None;
    }
    let bytes = resp.bytes().await.ok()?;
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mime = sniff(&bytes)?;
    Some((mime, bytes.to_vec()))
}

#[derive(Deserialize)]
struct Profile {
    #[serde(default)]
    logo: String,
}

#[derive(Deserialize)]
struct GeckoSearch {
    #[serde(default)]
    coins: Vec<GeckoCoin>,
}

#[derive(Deserialize)]
struct GeckoCoin {
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    large: String,
}

/// CoinGecko's best match for a coin symbol: the first result with exactly
/// that symbol (results come ranked by market value).
pub fn gecko_pick(text: &str, symbol: &str) -> Option<String> {
    let found: GeckoSearch = serde_json::from_str(text).ok()?;
    found
        .coins
        .into_iter()
        .find(|c| c.symbol.eq_ignore_ascii_case(symbol) && c.large.starts_with("https://"))
        .map(|c| c.large)
}

/// Finds a logo for any ticker. The error says it simply has none.
pub async fn fetch(client: &reqwest::Client, symbol: &str, finnhub_key: Option<String>) -> Result<Logo, String> {
    let sym = clean(symbol);
    if crypto::is_crypto(symbol) || crypto::is_crypto(&sym) {
        for (url, from) in coin_urls(&sym).into_iter().zip(["CoinCap", "cryptocurrency-icons"]) {
            if let Some((mime, bytes)) = image(client, &url).await {
                return Ok(Logo { mime, bytes, from });
            }
        }
        let search =
            client.get("https://api.coingecko.com/api/v3/search").query(&[("query", sym.as_str())]).send().await.ok();
        if let Some(resp) = search.filter(|r| r.status().is_success())
            && let Ok(text) = resp.text().await
            && let Some(url) = gecko_pick(&text, &sym)
            && let Some((mime, bytes)) = image(client, &url).await
        {
            return Ok(Logo { mime, bytes, from: "CoinGecko" });
        }
        return Err(format!("no logo found for {sym}"));
    }

    if let Some(key) = finnhub_key {
        let profile = client
            .get("https://finnhub.io/api/v1/stock/profile2")
            .query(&[("symbol", sym.as_str())])
            .header("X-Finnhub-Token", key)
            .send()
            .await
            .ok();
        if let Some(resp) = profile.filter(|r| r.status().is_success())
            && let Ok(p) = resp.json::<Profile>().await
            && p.logo.starts_with("https://")
            && let Some((mime, bytes)) = image(client, &p.logo).await
        {
            return Ok(Logo { mime, bytes, from: "Finnhub" });
        }
    }
    for (url, from) in stock_urls(&sym).into_iter().zip(["Financial Modeling Prep", "Parqet"]) {
        if let Some((mime, bytes)) = image(client, &url).await {
            return Ok(Logo { mime, bytes, from });
        }
    }
    Err(format!("no logo found for {sym}"))
}

/// How long "no logo anywhere" is remembered before asking again.
const RETRY_MISSING: std::time::Duration = std::time::Duration::from_secs(3 * 86_400);

/// Where logos are kept, so each one is downloaded once.
///
/// Linux:   ~/.cache/sontara/logos/
/// Windows: %LOCALAPPDATA%\sontara\cache\logos\
pub fn cache_dir() -> Option<std::path::PathBuf> {
    directories::ProjectDirs::from("", "", "sontara").map(|d| d.cache_dir().join("logos"))
}

/// A file name that is safe on every system.
pub fn file_stem(symbol: &str) -> String {
    clean(symbol).chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
}

/// A ticker's logo from the disk cache, or downloaded (and saved) when it
/// isn't there. A ticker with no logo anywhere is remembered too (an empty
/// `.none` file) and asked about again after a few days. None: no logo.
pub async fn cached(client: &reqwest::Client, symbol: &str) -> Option<Logo> {
    let stem = file_stem(symbol);
    let dir = cache_dir();
    if let Some(d) = &dir {
        if let Ok(bytes) = std::fs::read(d.join(format!("{stem}.img")))
            && let Some(mime) = sniff(&bytes)
        {
            return Some(Logo { mime, bytes, from: "cache" });
        }
        let missing = std::fs::metadata(d.join(format!("{stem}.none"))).and_then(|m| m.modified()).ok();
        if missing.and_then(|t| std::time::SystemTime::now().duration_since(t).ok()).is_some_and(|a| a < RETRY_MISSING)
        {
            return None;
        }
    }
    // The keyring can block, so it is read off the async threads.
    let key = tokio::task::spawn_blocking(super::stocks::load_keys).await.ok().and_then(|k| k.finnhub);
    let found = fetch(client, symbol, key).await.ok();
    if let Some(d) = &dir {
        let _ = std::fs::create_dir_all(d);
        match &found {
            Some(l) => {
                let _ = std::fs::write(d.join(format!("{stem}.img")), &l.bytes);
                let _ = std::fs::remove_file(d.join(format!("{stem}.none")));
            }
            None => {
                let _ = std::fs::write(d.join(format!("{stem}.none")), b"");
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_images_pass() {
        let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
        png.resize(100, 0);
        assert_eq!(sniff(&png), Some("image/png"));
        let svg = format!("  <svg xmlns=\"http://www.w3.org/2000/svg\">{}</svg>", " ".repeat(80));
        assert_eq!(sniff(svg.as_bytes()), Some("image/svg+xml"));
        let html = format!("<!doctype html><html>Not found{}</html>", " ".repeat(80));
        assert_eq!(sniff(html.as_bytes()), None);
        assert_eq!(sniff(b"\x89PNG"), None);
    }

    #[test]
    fn file_names_are_plain() {
        assert_eq!(file_stem("BRK.B"), "BRK_B");
        assert_eq!(file_stem("^GSPC"), "_GSPC");
        assert_eq!(file_stem("BTC-USD"), "BTC");
    }

    #[test]
    fn addresses() {
        assert!(coin_urls("BTC-USD")[0].ends_with("/btc@2x.png"));
        assert!(stock_urls("brk.b")[0].ends_with("/BRK-B.png"));
    }

    #[test]
    fn coingecko_match_is_exact() {
        let text =
            r#"{"coins":[{"symbol":"SUIX","large":"https://x/a.png"},{"symbol":"SUI","large":"https://x/sui.png"}]}"#;
        assert_eq!(gecko_pick(text, "SUI").as_deref(), Some("https://x/sui.png"));
        assert_eq!(gecko_pick(text, "ETH"), None);
    }
}
