//! Today's biggest moves among real, tradable US stocks.
//!
//! Alpaca's free screener lists the day's top percentage moves, but most of
//! them are warrants, units, rights and sub-dollar shares that barely trade.
//! Sontara takes the screener's movers plus the 100 most active stocks,
//! looks up a snapshot of each, and keeps only:
//! - ordinary shares (no `.WS`, `.U`, `.RT`, or 5-letter W/U/R/Z endings),
//! - priced at $5 or more,
//! - with real trading today (enough volume on the IEX feed).
//!
//! Needs Alpaca keys. Without them the UI ranks the watchlist instead.

use serde::Deserialize;

use super::alpaca::{self, Snap};
use super::keycheck::network;

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Mover {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default, serde::Serialize)]
pub struct Movers {
    pub gainers: Vec<Mover>,
    pub losers: Vec<Mover>,
}

pub const MIN_PRICE: f64 = 5.0;
/// IEX carries roughly 2–3% of US volume, so 10,000 shares there is about
/// 400,000 market-wide: thin, but really trading.
pub const MIN_IEX_VOLUME: f64 = 10_000.0;
const SHOWN: usize = 10;

/// True for warrants, units, rights and other non-common listings.
pub fn is_odd_listing(symbol: &str) -> bool {
    if symbol.contains('.') || symbol.contains('/') || symbol.contains('-') {
        return true;
    }
    symbol.len() == 5 && symbol.ends_with(['W', 'U', 'R', 'Z'])
}

/// Applies the filters and ranks what is left.
pub fn rank(snaps: Vec<Snap>) -> Movers {
    let mut list: Vec<Mover> = snaps
        .into_iter()
        .filter(|s| !is_odd_listing(&s.symbol))
        .filter(|s| s.price >= MIN_PRICE && s.prev > 0.0 && s.iex_volume >= MIN_IEX_VOLUME)
        .map(|s| Mover { change_pct: (s.price / s.prev - 1.0) * 100.0, symbol: s.symbol, price: s.price })
        .collect();
    list.sort_by(|a, b| b.change_pct.total_cmp(&a.change_pct));
    let gainers = list.iter().filter(|m| m.change_pct > 0.0).take(SHOWN).cloned().collect();
    let losers = list.iter().rev().filter(|m| m.change_pct < 0.0).take(SHOWN).cloned().collect();
    Movers { gainers, losers }
}

#[derive(Deserialize)]
struct Screener {
    #[serde(default)]
    gainers: Vec<Sym>,
    #[serde(default)]
    losers: Vec<Sym>,
    #[serde(default)]
    most_actives: Vec<Sym>,
}
#[derive(Deserialize)]
struct Sym {
    symbol: String,
}

/// Symbols from either screener reply (movers or most-actives).
pub fn parse_symbols(text: &str) -> Vec<String> {
    let Ok(s) = serde_json::from_str::<Screener>(text) else { return Vec::new() };
    s.gainers.into_iter().chain(s.losers).chain(s.most_actives).map(|x| x.symbol).collect()
}

async fn screener(
    client: &reqwest::Client,
    path_and_query: &str,
    id: &str,
    secret: &str,
) -> Result<Vec<String>, String> {
    let resp = client
        .get(format!("https://data.alpaca.markets/v1beta1/screener/stocks/{path_and_query}"))
        .header("APCA-API-KEY-ID", id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_symbols(&resp.text().await.map_err(network)?)),
        c => Err(alpaca::error_text(c.into())),
    }
}

pub async fn fetch(client: &reqwest::Client, keys: Option<(String, String)>) -> Result<Movers, String> {
    let Some((id, secret)) = keys else { return Err("Market movers need Alpaca keys.".into()) };
    let mut symbols = screener(client, "movers?top=50", &id, &secret).await?;
    // Most-actives is extra; the list still works without it.
    symbols.extend(screener(client, "most-actives?by=volume&top=100", &id, &secret).await.unwrap_or_default());
    symbols.retain(|s| !is_odd_listing(s));
    symbols.sort();
    symbols.dedup();
    if symbols.is_empty() {
        return Ok(Movers::default());
    }
    Ok(rank(alpaca::snaps(client, &id, &secret, &symbols).await?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(symbol: &str, price: f64, prev: f64, vol: f64) -> Snap {
        Snap { symbol: symbol.into(), price, prev, iex_volume: vol, quote: None }
    }

    #[test]
    fn spots_warrants_units_and_rights() {
        for s in ["SLND.WS", "KCAC.WS", "BZFDW", "MSAIW", "RIBBU", "NMZ.RT", "HUBCZ", "BRK.B"] {
            assert!(is_odd_listing(s), "{s}");
        }
        for s in ["AAPL", "GOOGL", "NVDA", "F", "SMCI"] {
            assert!(!is_odd_listing(s), "{s}");
        }
    }

    #[test]
    fn keeps_only_real_liquid_movers() {
        let m = rank(vec![
            snap("CRIS", 3.81, 0.34, 900_000.0), // under $5
            snap("SLNDW", 12.0, 6.0, 90_000.0),  // warrant
            snap("THIN", 40.0, 20.0, 300.0),     // barely trades
            snap("SMCI", 44.0, 40.0, 50_000.0),  // +10%
            snap("PLTR", 30.0, 29.0, 80_000.0),  // +3.4%
            snap("INTC", 19.0, 20.0, 60_000.0),  // -5%
        ]);
        let names = |v: &[Mover]| v.iter().map(|m| m.symbol.clone()).collect::<Vec<_>>();
        assert_eq!(names(&m.gainers), ["SMCI", "PLTR"]);
        assert_eq!(names(&m.losers), ["INTC"]);
        assert!((m.gainers[0].change_pct - 10.0).abs() < 1e-9);
    }

    #[test]
    fn parses_both_screeners() {
        let movers = r#"{"gainers":[{"symbol":"ABC","percent_change":12.5,"change":1.1,"price":9.9}],"losers":[{"symbol":"XYZ","percent_change":-8.0,"change":-2,"price":23}],"market_type":"stocks"}"#;
        assert_eq!(parse_symbols(movers), ["ABC", "XYZ"]);
        let actives = r#"{"most_actives":[{"symbol":"NVDA","volume":1,"trade_count":2}],"last_updated":"x"}"#;
        assert_eq!(parse_symbols(actives), ["NVDA"]);
    }
}
