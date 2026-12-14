//! Price history for the chart and key stats.
//!
//! Stocks: Alpaca bars (with keys), then Yahoo.
//! Crypto: Binance klines, then Yahoo (BTC-USD and so on).
//!
//! Every source is turned into the same shape: a list of candles.

use chrono::{DateTime, Duration as Days, Utc};
use serde::Deserialize;

use super::{Source, crypto, fx, keycheck::network, yahoo::yahoo_symbol};
use crate::range::Range;

/// One bar: start time (Unix seconds), open, high, low, close, and volume
/// (shares or coins; 0 when the source doesn't say).
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize)]
pub struct Candle {
    pub t: i64,
    pub o: f64,
    pub h: f64,
    pub l: f64,
    pub c: f64,
    pub v: f64,
}

impl Candle {
    /// A candle where only the close is known.
    #[doc(hidden)]
    pub fn flat(t: i64, c: f64) -> Self {
        Self { t, o: c, h: c, l: c, c, v: 0.0 }
    }
}

/// How much time a range shows. Daily and weekly ranges are fetched with
/// about 200 extra bars in front, so the 200-bar average and the Darvas
/// rules have history to work from; only this span is drawn.
pub fn span_secs(range: Range) -> i64 {
    const DAY: i64 = 86_400;
    match range {
        Range::Day1 => DAY,
        Range::Day5 => 5 * DAY,
        Range::Month1 => 31 * DAY,
        Range::Month6 => 183 * DAY,
        Range::Year1 => 366 * DAY,
        Range::Year5 => 5 * 366 * DAY,
    }
}

/// Index of the first candle to draw for `range`: the extra warm-up bars
/// in front are kept for the studies but not shown.
pub fn display_start(candles: &[Candle], range: Range) -> usize {
    match (range, candles.last()) {
        (Range::Month6 | Range::Year1 | Range::Year5, Some(last)) => {
            let cutoff = last.t - span_secs(range);
            candles.partition_point(|c| c.t < cutoff)
        }
        _ => 0,
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct History {
    pub candles: Vec<Candle>,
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
            Ok(points) if !points.is_empty() => return Ok(History { candles: points, source: Source::Binance }),
            Ok(_) => errors.push("Binance: no data".to_string()),
            Err(e) => errors.push(format!("Binance: {e}")),
        }
    } else if fx::is_fx(symbol) {
        // Alpaca has no currencies or metals: Yahoo only.
    } else if let Some((id, secret)) = &alpaca_keys {
        match alpaca(client, symbol, range, id, secret).await {
            Ok(points) if !points.is_empty() => return Ok(History { candles: points, source: Source::Alpaca }),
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
        Ok(points) if !points.is_empty() => Ok(History { candles: points, source: Source::Yahoo }),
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
        // Two years of days covers 6m or 1y plus ~200 warm-up bars.
        Range::Month6 => ("2y", "1d"),
        Range::Year1 => ("2y", "1d"),
        Range::Year5 => ("10y", "1wk"),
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
    #[serde(default)]
    open: Vec<Option<f64>>,
    #[serde(default)]
    high: Vec<Option<f64>>,
    #[serde(default)]
    low: Vec<Option<f64>>,
    close: Vec<Option<f64>>,
    #[serde(default)]
    volume: Vec<Option<f64>>,
}

pub fn parse_yahoo(text: &str) -> Vec<Candle> {
    let Ok(root) = serde_json::from_str::<YRoot>(text) else { return Vec::new() };
    let Some(item) = root.chart.result.and_then(|r| r.into_iter().next()) else { return Vec::new() };
    let times = item.timestamp.unwrap_or_default();
    let Some(q) = item.indicators.quote.into_iter().next() else { return Vec::new() };
    let at = |v: &[Option<f64>], i: usize| v.get(i).copied().flatten();
    // Yahoo leaves gaps as null; skip bars with no close, and fill a missing
    // open/high/low from the close.
    times
        .into_iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let c = at(&q.close, i)?;
            let o = at(&q.open, i).unwrap_or(c);
            let h = at(&q.high, i).unwrap_or(c).max(o).max(c);
            let l = at(&q.low, i).unwrap_or(c).min(o).min(c);
            Some(Candle { t, o, h, l, c, v: at(&q.volume, i).unwrap_or(0.0) })
        })
        .collect()
}

async fn yahoo(client: &reqwest::Client, ysym: &str, range: Range) -> Result<Vec<Candle>, String> {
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
        // Plus ~200 trading days (or weeks) of warm-up.
        Range::Month6 => ("1Day", 183 + 300),
        Range::Year1 => ("1Day", 366 + 300),
        Range::Year5 => ("1Week", 9 * 366),
    }
}

#[derive(Deserialize)]
struct ABars {
    bars: Option<Vec<ABar>>,
}
#[derive(Deserialize)]
struct ABar {
    t: DateTime<Utc>,
    o: f64,
    h: f64,
    l: f64,
    c: f64,
    #[serde(default)]
    v: f64,
}

pub fn parse_alpaca(text: &str) -> Vec<Candle> {
    serde_json::from_str::<ABars>(text)
        .ok()
        .and_then(|b| b.bars)
        .unwrap_or_default()
        .into_iter()
        .map(|b| Candle { t: b.t.timestamp(), o: b.o, h: b.h, l: b.l, c: b.c, v: b.v })
        .collect()
}

async fn alpaca(
    client: &reqwest::Client,
    symbol: &str,
    range: Range,
    id: &str,
    secret: &str,
) -> Result<Vec<Candle>, String> {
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
fn last_session(points: Vec<Candle>) -> Vec<Candle> {
    last_sessions(points, 1)
}

/// Keeps the points from the last `n` distinct (UTC) days.
fn last_sessions(points: Vec<Candle>, n: usize) -> Vec<Candle> {
    let day = |t: i64| t.div_euclid(86_400);
    let mut days: Vec<i64> = points.iter().map(|p| day(p.t)).collect();
    days.dedup();
    let Some(&first_kept) = days.iter().rev().nth(n.saturating_sub(1)).or(days.first()) else { return points };
    points.into_iter().filter(|p| day(p.t) >= first_kept).collect()
}

// ---------- Binance ----------

fn binance_params(range: Range) -> (&'static str, u32) {
    match range {
        Range::Day1 => ("5m", 288),
        Range::Day5 => ("30m", 240),
        Range::Month1 => ("2h", 360),
        Range::Month6 => ("1d", 183 + 200),
        Range::Year1 => ("1d", 365 + 200),
        Range::Year5 => ("1w", 261 + 200),
    }
}

/// Binance klines are arrays: [open time ms, open, high, low, close, ...].
pub fn parse_binance(text: &str) -> Vec<Candle> {
    let rows: Vec<Vec<serde_json::Value>> = serde_json::from_str(text).unwrap_or_default();
    rows.iter()
        .filter_map(|r| {
            let num = |i: usize| r.get(i)?.as_str()?.parse::<f64>().ok();
            let t = r.first()?.as_i64()? / 1000;
            Some(Candle { t, o: num(1)?, h: num(2)?, l: num(3)?, c: num(4)?, v: num(5).unwrap_or(0.0) })
        })
        .collect()
}

async fn binance(client: &reqwest::Client, symbol: &str, range: Range) -> Result<Vec<Candle>, String> {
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
        let body = r#"{"chart":{"result":[{"meta":{},"timestamp":[100,200,300],"indicators":{"quote":[{"open":[1.0,null,2.0],"high":[2.0,null,3.0],"low":[0.5,null,null],"close":[1.5,null,2.5],"volume":[100,null,null]}]}}]}}"#;
        assert_eq!(
            parse_yahoo(body),
            [
                Candle { t: 100, o: 1.0, h: 2.0, l: 0.5, c: 1.5, v: 100.0 },
                Candle { t: 300, o: 2.0, h: 3.0, l: 2.0, c: 2.5, v: 0.0 }
            ]
        );
        let close_only = r#"{"chart":{"result":[{"timestamp":[1],"indicators":{"quote":[{"close":[4.0]}]}}]}}"#;
        assert_eq!(parse_yahoo(close_only), [Candle::flat(1, 4.0)]);
    }

    #[test]
    fn parses_alpaca_bars() {
        let body = r#"{"bars":[{"t":"2026-12-01T14:30:00Z","o":229,"h":231,"l":228.5,"c":230.5,"v":10}],"symbol":"AAPL","next_page_token":null}"#;
        assert_eq!(parse_alpaca(body), [Candle { t: 1_796_135_400, o: 229.0, h: 231.0, l: 228.5, c: 230.5, v: 10.0 }]);
        assert!(parse_alpaca(r#"{"bars":null}"#).is_empty());
    }

    #[test]
    fn parses_binance_klines() {
        let body = r#"[[1700000000000,"1","2","0.5","1.75","100",1700000299999,"1",1,"1","1","0"]]"#;
        assert_eq!(parse_binance(body), [Candle { t: 1_700_000_000, o: 1.0, h: 2.0, l: 0.5, c: 1.75, v: 100.0 }]);
    }

    #[test]
    fn warm_up_bars_are_hidden() {
        let day = 86_400;
        let candles: Vec<Candle> = (0..500).map(|i| Candle::flat(i * day, 1.0)).collect();
        // A year of days is shown; the ~134 bars before that are warm-up.
        assert_eq!(display_start(&candles, Range::Year1), 499 - 366);
        assert_eq!(display_start(&candles, Range::Day1), 0);
    }

    #[test]
    fn keeps_only_the_last_trading_days() {
        let d = 86_400;
        let c = Candle::flat;
        let pts = vec![c(d + 10, 1.0), c(d + 20, 2.0), c(3 * d + 10, 3.0), c(4 * d + 5, 4.0)];
        assert_eq!(last_session(pts.clone()), [c(4 * d + 5, 4.0)]);
        assert_eq!(last_sessions(pts.clone(), 2), [c(3 * d + 10, 3.0), c(4 * d + 5, 4.0)]);
        assert_eq!(last_sessions(pts.clone(), 9), pts);
    }
}
