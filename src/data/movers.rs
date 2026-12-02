//! Today's biggest US stock moves, from Alpaca's free screener (needs keys).
//! Without keys the UI ranks the watchlist instead.

use serde::Deserialize;

use super::keycheck::network;

#[derive(Debug, Clone, PartialEq)]
pub struct Mover {
    pub symbol: String,
    pub price: f64,
    pub change_pct: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Movers {
    pub gainers: Vec<Mover>,
    pub losers: Vec<Mover>,
}

#[derive(Deserialize)]
struct Root {
    #[serde(default)]
    gainers: Vec<Item>,
    #[serde(default)]
    losers: Vec<Item>,
}
#[derive(Deserialize)]
struct Item {
    symbol: String,
    price: f64,
    percent_change: f64,
}

pub fn parse(text: &str) -> Option<Movers> {
    let r: Root = serde_json::from_str(text).ok()?;
    let conv = |v: Vec<Item>| {
        v.into_iter().map(|i| Mover { symbol: i.symbol, price: i.price, change_pct: i.percent_change }).collect()
    };
    Some(Movers { gainers: conv(r.gainers), losers: conv(r.losers) })
}

pub async fn fetch(client: &reqwest::Client, keys: Option<(String, String)>) -> Result<Movers, String> {
    let Some((id, secret)) = keys else { return Err("Market movers need Alpaca keys.".into()) };
    let resp = client
        .get("https://data.alpaca.markets/v1beta1/screener/stocks/movers")
        .query(&[("top", "10")])
        .header("APCA-API-KEY-ID", id)
        .header("APCA-API-SECRET-KEY", secret)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => {
            parse(&resp.text().await.map_err(network)?).ok_or_else(|| "Alpaca sent movers in an unknown format.".into())
        }
        c => Err(super::alpaca::error_text(c.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_screener() {
        let body = r#"{"gainers":[{"symbol":"ABC","percent_change":12.5,"change":1.1,"price":9.9}],"losers":[{"symbol":"XYZ","percent_change":-8.0,"change":-2,"price":23}],"market_type":"stocks","last_updated":"2026-12-01T21:00:00Z"}"#;
        let m = parse(body).unwrap();
        assert_eq!(m.gainers[0], Mover { symbol: "ABC".into(), price: 9.9, change_pct: 12.5 });
        assert_eq!(m.losers[0].change_pct, -8.0);
    }
}
