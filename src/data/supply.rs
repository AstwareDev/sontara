//! Finnhub's supplier and customer lists (`/stock/supply-chain`).
//!
//! This endpoint is part of Finnhub's paid plans. With a free key Finnhub
//! answers 401/403, and the map simply shows the curated links with a note.

use serde::Deserialize;

use super::keycheck::network;
use crate::supply::Peer;

#[derive(Deserialize)]
struct Root {
    #[serde(default)]
    data: Vec<Item>,
}

#[derive(Deserialize)]
struct Item {
    #[serde(default)]
    symbol: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    industry: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    customer: bool,
    #[serde(default)]
    supplier: bool,
}

pub fn parse(text: &str) -> Result<Vec<Peer>, String> {
    let root: Root = serde_json::from_str(text).map_err(|_| "Finnhub sent supply chain data Sontara can't read.")?;
    Ok(root
        .data
        .into_iter()
        .filter(|i| !i.symbol.is_empty() && (i.customer || i.supplier))
        .map(|i| Peer {
            symbol: i.symbol.to_ascii_uppercase(),
            name: i.name,
            industry: i.industry,
            country: i.country,
            customer: i.customer,
            supplier: i.supplier,
        })
        .collect())
}

pub async fn fetch(client: &reqwest::Client, symbol: &str, key: Option<String>) -> Result<Vec<Peer>, String> {
    let Some(key) = key else {
        return Err("Add a Finnhub key with a paid plan for automatic supplier lists.".into());
    };
    let resp = client
        .get("https://finnhub.io/api/v1/stock/supply-chain")
        .query(&[("symbol", symbol)])
        .header("X-Finnhub-Token", key)
        .send()
        .await
        .map_err(network)?;
    match resp.status().as_u16() {
        200 => parse(&resp.text().await.map_err(network)?),
        401 | 403 => Err("Finnhub's supplier lists need a paid plan; showing the curated map.".into()),
        429 => Err("Finnhub's limit was reached; trying again later.".into()),
        c => Err(format!("Finnhub error {c} for supplier lists.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_suppliers_and_customers() {
        let body = r#"{"symbol":"AAPL","data":[
            {"symbol":"tsm","name":"Taiwan Semiconductor","country":"TW","industry":"Semiconductors","customer":false,"supplier":true,"oneMonthCorrelation":0.5},
            {"symbol":"BBY","name":"Best Buy","country":"US","industry":"Retail","customer":true,"supplier":false},
            {"symbol":"XYZ","name":"Neither","customer":false,"supplier":false}
        ]}"#;
        let peers = parse(body).unwrap();
        assert_eq!(peers.len(), 2);
        assert_eq!((peers[0].symbol.as_str(), peers[0].supplier), ("TSM", true));
        assert!(peers[1].customer);
        assert!(parse("<html>").is_err());
        assert_eq!(parse(r#"{"symbol":"X"}"#).unwrap(), vec![]);
    }
}
