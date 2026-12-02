//! Price history for the chart and key stats.
//!
//! Stocks: Alpaca bars (with keys), then Yahoo.
//! Crypto: Binance klines, then Yahoo (BTC-USD and so on).
//!
//! Every source is turned into the same shape: a list of (time, close).

use chrono::{DateTime, Duration as Days, Utc};
use serde::Deserialize;

use super::{Source, crypto, keycheck::network, yahoo::yahoo_symbol};
use crate::command::Range;

/// One point on the chart: time (Unix seconds) and closing price.
pub type Point = (i64, f64);

#[derive(Debug, Clone, PartialEq)]
pub struct History {
    pub points: Vec<Point>,
    pub source: Source,
}

/// Fetches history, trying each source in turn. The error lists what each said.
pub async fn fetch(
    client: &reqwest::Client,
    symbol: &str,
    range: Range,
    alpaca_keys: Option<(String, String)>,
) -> Result<History, String> {
    let mut errors = Vec::new();
    if crypto::is_crypto(symbol) {
        match binance(client, symbol, range).await {
            Ok(points) if !points.is_empty() => return Ok(History { points, source: Source::Binance }),
            Ok(_) => errors.push("Binance: no data".to_string()),
            Err(e) => errors.push(format!("Binance: {e}")),
        }
    } else if let Some((id, secret)) = &alpaca_keys {
        match alpaca(client, symbol, range, id, secret).await {
            Ok(points) if !points.is_empty() => return Ok(History { points, source: Source::Alpaca }),
            Ok(_) => errors.push("Alpaca: no data".to_string()),
            Err(e) => errors.push(format!("Alpaca: {e}")),
        }
    }
    let ysym = if crypto::is_crypto(symbol) {
        format!("{}-USD", symbol.trim_end_matches("-USD"))
    } else {
        yahoo_symbol(symbol)
    };
    match yahoo(client, &ysym, range).await {
        Ok(points) if !points.is_empty() => Ok(History { points, source: Source::Yahoo }),
        Ok(_) => {
            errors.push("Yahoo: no data".to_string());
            Err(format!("No price history for {symbol} ({}).", errors.join("; ")))
        }
        Err(e) => {
            errors.push(format!("Yahoo: {e}"));
            Err(format!("Couldn't load the chart ({}).", errors.join("; ")))
        }
    }
}

// ---------- Yahoo ----------

fn yahoo_params(range: Range) -> (&'static str, &'static str) {
    match range {
        Range::Day1 => ("1d", "5m"),
        Range::Day5 => ("5d", "15m"),
        Range::Month1 => ("1mo", "60m"),
        Range::Month6 => ("6mo", "1d"),
        Range::Year1 => ("1y", "1d"),
        Range::Year5 => ("5y", "1wk"),
    }
}

#[derive(Deserialize)]
struct YRoot {
    chart: YChart,
}
#[derive(Deserialize)]
struct YChart {
    result: Option<Vec<YItem>>,
}
#[derive(Deserialize)]
struct YItem {
    timestamp: Option<Vec<i64>>,
    indicators: YIndicators,
}
#[derive(Deserialize)]
struct YIndicators {
    quote: Vec<YQuote>,
}
#[derive(Deserialize)]
struct YQuote {
    close: Vec<Option<f64>>,
}

pub fn parse_yahoo(text: &str) -> Vec<Point> {
    let Ok(root) = serde_json::from_str::<YRoot>(text) else { return Vec::new() };
    let Some(item) = root.chart.result.and_then(|r| r.into_iter().next()) else { return Vec::new() };
    let times = item.timestamp.unwrap_or_default();
    let closes = item.indicators.quote.into_iter().next().map(|q| q.close).unwrap_or_default();
    // Yahoo leaves gaps as null; skip them.
    times.into_iter().zip(closes).filter_map(|(t, c)| c.map(|c| (t, c))).collect()
}

async fn yahoo(client: &reqwest::Client, ysym: &str, range: Range) -> Result<Vec<Point>, String> {
    let (r, i) = yahoo_params(range);
    let resp = client
        .get(format!("https://query1.finance.yahoo.com/v8/finance/chart/{ysym}"))
        .query(&[("range", r), ("interval", i)])
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_yahoo(&resp.text().await.map_err(network)?)),
        404 => Ok(Vec::new()),
        c => Err(format!("error {c}")),
    }
}

// ---------- Alpaca ----------

/// Bar size and how far back to start. Short ranges start further back so
/// weekends and holidays still leave a full trading day to show.
fn alpaca_params(range: Range) -> (&'static str, i64) {
    match range {
        Range::Day1 => ("5Min", 5),
        Range::Day5 => ("30Min", 9),
        Range::Month1 => ("1Hour", 31),
        Range::Month6 => ("1Day", 183),
        Range::Year1 => ("1Day", 366),
        Range::Year5 => ("1Week", 5 * 366),
    }
}

#[derive(Deserialize)]
struct ABars {
    bars: Option<Vec<ABar>>,
}
#[derive(Deserialize)]
struct ABar {
    t: DateTime<Utc>,
    c: f64,
}

pub fn parse_alpaca(text: &str) -> Vec<Point> {
    serde_json::from_str::<ABars>(text)
        .ok()
        .and_then(|b| b.bars)
        .unwrap_or_default()
        .into_iter()
        .map(|b| (b.t.timestamp(), b.c))
        .collect()
}

async fn alpaca(
    client: &reqwest::Client,
    symbol: &str,
    range: Range,
    id: &str,
    secret: &str,
) -> Result<Vec<Point>, String> {
    let (timeframe, days_back) = alpaca_params(range);
    let start = (Utc::now() - Days::days(days_back)).format("%Y-%m-%dT00:00:00Z").to_string();
    let resp = client
        .get(format!("https://data.alpaca.markets/v2/stocks/{symbol}/bars"))
        .query(&[
            ("timeframe", timeframe),
            ("start", &start),
            ("feed", "iex"),
            ("adjustment", "split"),
            ("limit", "10000"),
        ])
        .header("APCA-API-KEY-ID", id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => {
            let points = parse_alpaca(&resp.text().await.map_err(network)?);
            Ok(match range {
                Range::Day1 => last_session(points),
                Range::Day5 => last_sessions(points, 5),
                _ => points,
            })
        }
        code => Err(super::alpaca::error_text(code.into())),
    }
}

/// Keeps only the points from the most recent trading day.
fn last_session(points: Vec<Point>) -> Vec<Point> {
    last_sessions(points, 1)
}

/// Keeps the points from the last `n` distinct (UTC) days.
fn last_sessions(points: Vec<Point>, n: usize) -> Vec<Point> {
    let day = |t: i64| t.div_euclid(86_400);
    let mut days: Vec<i64> = points.iter().map(|p| day(p.0)).collect();
    days.dedup();
    let Some(&first_kept) = days.iter().rev().nth(n.saturating_sub(1)).or(days.first()) else { return points };
    points.into_iter().filter(|p| day(p.0) >= first_kept).collect()
}

// ---------- Binance ----------

fn binance_params(range: Range) -> (&'static str, u32) {
    match range {
        Range::Day1 => ("5m", 288),
        Range::Day5 => ("30m", 240),
        Range::Month1 => ("2h", 360),
        Range::Month6 => ("1d", 183),
        Range::Year1 => ("1d", 365),
        Range::Year5 => ("1w", 261),
    }
}

/// Binance klines are arrays: [open time ms, open, high, low, close, ...].
pub fn parse_binance(text: &str) -> Vec<Point> {
    let rows: Vec<Vec<serde_json::Value>> = serde_json::from_str(text).unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let t = r.first()?.as_i64()? / 1000;
            let c = r.get(4)?.as_str()?.parse().ok()?;
            Some((t, c))
        })
        .collect()
}

async fn binance(client: &reqwest::Client, symbol: &str, range: Range) -> Result<Vec<Point>, String> {
    let (interval, limit) = binance_params(range);
    let pair = format!("{}USDT", symbol.trim_end_matches("-USD"));
    let resp = client
        .get("https://api.binance.com/api/v3/klines")
        .query(&[("symbol", pair.as_str()), ("interval", interval), ("limit", &limit.to_string())])
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_binance(&resp.text().await.map_err(network)?)),
        451 | 403 => Err("blocked in this region".into()),
        400 => Ok(Vec::new()), // unknown pair
        c => Err(format!("error {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_yahoo_and_skips_gaps() {
        let body = r#"{"chart":{"result":[{"meta":{},"timestamp":[100,200,300],"indicators":{"quote":[{"close":[1.5,null,2.5]}]}}]}}"#;
        assert_eq!(parse_yahoo(body), [(100, 1.5), (300, 2.5)]);
    }

    #[test]
    fn parses_alpaca_bars() {
        let body = r#"{"bars":[{"t":"2026-12-01T14:30:00Z","o":1,"h":1,"l":1,"c":230.5,"v":10}],"symbol":"AAPL","next_page_token":null}"#;
        assert_eq!(parse_alpaca(body), [(1_796_135_400, 230.5)]);
        assert!(parse_alpaca(r#"{"bars":null}"#).is_empty());
    }

    #[test]
    fn parses_binance_klines() {
        let body = r#"[[1700000000000,"1","2","0.5","1.75","100",1700000299999,"1",1,"1","1","0"]]"#;
        assert_eq!(parse_binance(body), [(1_700_000_000, 1.75)]);
    }

    #[test]
    fn keeps_only_the_last_trading_days() {
        let d = 86_400;
        let pts = vec![(d + 10, 1.0), (d + 20, 2.0), (3 * d + 10, 3.0), (4 * d + 5, 4.0)];
        assert_eq!(last_session(pts.clone()), [(4 * d + 5, 4.0)]);
        assert_eq!(last_sessions(pts.clone(), 2), [(3 * d + 10, 3.0), (4 * d + 5, 4.0)]);
        assert_eq!(last_sessions(pts.clone(), 9), pts);
    }
}
