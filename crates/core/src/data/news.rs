//! Headlines for the open ticker.
//!
//! Stocks: Finnhub company news (with a key), then Alpaca news (with keys),
//! then Yahoo search. Crypto: Finnhub's crypto news, then Yahoo search.

use chrono::{DateTime, Duration as Days, Utc};
use serde::Deserialize;

use super::{Source, crypto, fx, keycheck::network, stocks::Keys, yahoo::yahoo_symbol};

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Headline {
    /// Unix seconds.
    pub time: i64,
    pub title: String,
    pub publisher: String,
    pub url: String,
    /// Tickers the source tagged the story with, when it says.
    pub related: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct News {
    pub items: Vec<Headline>,
    pub source: Source,
}

const MAX: usize = 20;

pub async fn fetch(client: &reqwest::Client, symbol: &str, keys: &Keys) -> Result<News, String> {
    let is_crypto = crypto::is_crypto(symbol);
    let is_fx = fx::is_fx(symbol);
    let mut errors = Vec::new();
    let done = |r: Result<Vec<Headline>, String>, source: Source, errors: &mut Vec<String>| match r {
        Ok(items) if !items.is_empty() => Some(News { items: tidy(focus(items, symbol)), source }),
        Ok(_) => {
            errors.push(format!("{}: no headlines", source.name()));
            None
        }
        Err(e) => {
            errors.push(format!("{}: {e}", source.name()));
            None
        }
    };
    if let Some(key) = &keys.finnhub
        && !is_fx
        && let Some(n) = done(finnhub(client, symbol, is_crypto, key).await, Source::Finnhub, &mut errors)
    {
        return Ok(n);
    }
    if let (Some((id, secret)), false) = (&keys.alpaca, is_crypto || is_fx)
        && let Some(n) = done(alpaca(client, symbol, id, secret).await, Source::Alpaca, &mut errors)
    {
        return Ok(n);
    }
    // Yahoo finds coin news by name ("Bitcoin"), not by "BTC-USD".
    let query = match (is_crypto, crypto::name(symbol)) {
        // Yahoo's search takes the symbol itself (GC=F, EURUSD=X) for these.
        _ if is_fx => symbol.to_string(),
        (true, Some(name)) => name.to_string(),
        (true, None) => format!("{} crypto", symbol.trim_end_matches("-USD")),
        (false, _) => yahoo_symbol(symbol),
    };
    if let Some(n) = done(yahoo(client, &query).await, Source::Yahoo, &mut errors) {
        return Ok(n);
    }
    Err(format!("Couldn't load news ({}).", errors.join("; ")))
}

/// Keeps the stories about `symbol` when a source mixes in general market
/// news: tagged with the ticker, or naming it (or the coin) in the title.
/// If that leaves almost nothing, everything is kept rather than an empty
/// panel.
fn focus(items: Vec<Headline>, symbol: &str) -> Vec<Headline> {
    let base = symbol.trim_end_matches("-USD").to_ascii_uppercase();
    let name = crypto::name(&base).map(str::to_lowercase);
    let about = |h: &Headline| {
        h.related.iter().any(|r| r.trim_end_matches("-USD").eq_ignore_ascii_case(&base))
            || h.title.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == base)
            || name.as_ref().is_some_and(|n| h.title.to_lowercase().contains(n))
    };
    let (mine, rest): (Vec<_>, Vec<_>) = items.into_iter().partition(about);
    if mine.len() >= 3 { mine } else { mine.into_iter().chain(rest).collect() }
}

/// Newest first, no repeated headlines, at most MAX.
fn tidy(mut items: Vec<Headline>) -> Vec<Headline> {
    items.retain(|h| !h.title.trim().is_empty());
    items.sort_by_key(|h| std::cmp::Reverse(h.time));
    let mut seen = std::collections::HashSet::new();
    items.retain(|h| seen.insert(h.title.trim().to_lowercase()));
    items.truncate(MAX);
    items
}

// ---------- Finnhub ----------

#[derive(Deserialize)]
struct FItem {
    datetime: i64,
    headline: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    url: String,
    /// Comma-separated tickers.
    #[serde(default)]
    related: String,
}

pub fn parse_finnhub(text: &str) -> Vec<Headline> {
    serde_json::from_str::<Vec<FItem>>(text)
        .unwrap_or_default()
        .into_iter()
        .map(|i| Headline {
            time: i.datetime,
            title: i.headline,
            publisher: i.source,
            url: i.url,
            related: i.related.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
        })
        .collect()
}

async fn finnhub(client: &reqwest::Client, symbol: &str, is_crypto: bool, key: &str) -> Result<Vec<Headline>, String> {
    let req = if is_crypto {
        client.get("https://finnhub.io/api/v1/news").query(&[("category", "crypto")])
    } else {
        let today = Utc::now().date_naive();
        let from = (today - Days::days(7)).to_string();
        client.get("https://finnhub.io/api/v1/company-news").query(&[
            ("symbol", symbol),
            ("from", &from),
            ("to", &today.to_string()),
        ])
    };
    let resp = req.header("X-Finnhub-Token", key).send().await.map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_finnhub(&resp.text().await.map_err(network)?)),
        401 | 403 => Err("key rejected".into()),
        429 => Err("free limit reached".into()),
        c => Err(format!("error {c}")),
    }
}

// ---------- Alpaca ----------

#[derive(Deserialize)]
struct ARoot {
    #[serde(default)]
    news: Vec<AItem>,
}
#[derive(Deserialize)]
struct AItem {
    created_at: DateTime<Utc>,
    headline: String,
    #[serde(default)]
    source: String,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    symbols: Vec<String>,
}

pub fn parse_alpaca(text: &str) -> Vec<Headline> {
    serde_json::from_str::<ARoot>(text)
        .map(|r| r.news)
        .unwrap_or_default()
        .into_iter()
        .map(|i| Headline {
            time: i.created_at.timestamp(),
            title: i.headline,
            publisher: capitalise(&i.source),
            url: i.url.unwrap_or_default(),
            related: i.symbols,
        })
        .collect()
}

async fn alpaca(client: &reqwest::Client, symbol: &str, id: &str, secret: &str) -> Result<Vec<Headline>, String> {
    let resp = client
        .get("https://data.alpaca.markets/v1beta1/news")
        .query(&[("symbols", symbol), ("limit", "20"), ("exclude_contentless", "true")])
        .header("APCA-API-KEY-ID", id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_alpaca(&resp.text().await.map_err(network)?)),
        c => Err(super::alpaca::error_text(c.into())),
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

// ---------- Yahoo ----------

#[derive(Deserialize)]
struct YRoot {
    #[serde(default)]
    news: Vec<YItem>,
}
#[derive(Deserialize)]
struct YItem {
    title: String,
    #[serde(default)]
    publisher: String,
    #[serde(default)]
    link: String,
    #[serde(rename = "providerPublishTime")]
    time: i64,
    #[serde(default, rename = "relatedTickers")]
    related: Vec<String>,
}

pub fn parse_yahoo(text: &str) -> Vec<Headline> {
    serde_json::from_str::<YRoot>(text)
        .map(|r| r.news)
        .unwrap_or_default()
        .into_iter()
        .map(|i| Headline { time: i.time, title: i.title, publisher: i.publisher, url: i.link, related: i.related })
        .collect()
}

async fn yahoo(client: &reqwest::Client, query: &str) -> Result<Vec<Headline>, String> {
    let resp = client
        .get("https://query1.finance.yahoo.com/v1/finance/search")
        .query(&[("q", query), ("quotesCount", "0"), ("newsCount", "20")])
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_yahoo(&resp.text().await.map_err(network)?)),
        429 => Err("limiting requests right now".into()),
        c => Err(format!("error {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_finnhub_news() {
        let body = r#"[{"category":"company","datetime":1700000000,"headline":"Apple ships","id":1,"image":"","related":"AAPL","source":"Reuters","summary":"","url":"https://x"}]"#;
        let h = parse_finnhub(body);
        assert_eq!(h[0].title, "Apple ships");
        assert_eq!(h[0].related, ["AAPL"]);
        assert_eq!((h[0].time, h[0].publisher.as_str()), (1_700_000_000, "Reuters"));
    }

    #[test]
    fn parses_alpaca_news() {
        let body = r#"{"news":[{"id":1,"headline":"Apple ships","created_at":"2023-11-14T22:13:20Z","source":"benzinga","url":"https://x","symbols":["AAPL"]}],"next_page_token":null}"#;
        let h = parse_alpaca(body);
        assert_eq!((h[0].time, h[0].publisher.as_str()), (1_700_000_000, "Benzinga"));
    }

    #[test]
    fn parses_yahoo_news() {
        let body = r#"{"quotes":[],"news":[{"uuid":"u","title":"Apple ships","publisher":"AP","link":"https://x","providerPublishTime":1700000000,"type":"STORY"}]}"#;
        assert_eq!(parse_yahoo(body)[0].publisher, "AP");
        assert!(parse_yahoo("{}").is_empty());
    }

    #[test]
    fn keeps_stories_about_the_ticker() {
        let h = |title: &str, related: &[&str]| Headline {
            time: 0,
            title: title.into(),
            publisher: String::new(),
            url: String::new(),
            related: related.iter().map(|s| s.to_string()).collect(),
        };
        let items = vec![
            h("Stock market today", &[]),
            h("Apple ships a chip", &["AAPL"]),
            h("Why AAPL fell", &[]),
            h("Tim Cook speaks", &["AAPL", "MSFT"]),
            h("Oil slips", &["XOM"]),
        ];
        let kept: Vec<String> = focus(items.clone(), "AAPL").into_iter().map(|h| h.title).collect();
        assert_eq!(kept, ["Apple ships a chip", "Why AAPL fell", "Tim Cook speaks"]);
        // Too few matches: keep everything, matches first.
        assert_eq!(focus(items, "XOM").len(), 5);
        let btc = vec![h("Bitcoin tops 100k", &[]), h("Bitcoin ETFs", &[]), h("BTC miners", &[]), h("Gold", &[])];
        assert_eq!(focus(btc, "BTC").len(), 3);
    }

    #[test]
    fn tidy_sorts_and_drops_repeats() {
        let h = |time, title: &str| Headline {
            time,
            title: title.into(),
            publisher: String::new(),
            url: String::new(),
            related: vec![],
        };
        let out = tidy(vec![h(1, "Old"), h(3, "New"), h(2, "new "), h(4, " ")]);
        assert_eq!(out.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["New", "Old"]);
    }
}
