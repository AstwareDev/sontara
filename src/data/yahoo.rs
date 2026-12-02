//! Yahoo Finance: the last-resort source for stocks. Needs no account.
//!
//! Yahoo has no official API and no stream, so Sontara asks for each quote
//! every 15 seconds. It can change or block without notice, which is why it
//! comes last.

use serde::Deserialize;

/// Yahoo writes class shares with a dash: BRK.B is BRK-B.
pub fn yahoo_symbol(symbol: &str) -> String {
    symbol.replace('.', "-")
}

#[derive(Deserialize)]
struct Root {
    chart: Chart,
}
#[derive(Deserialize)]
struct Chart {
    result: Option<Vec<Item>>,
}
#[derive(Deserialize)]
struct Item {
    meta: Meta,
}
#[derive(Deserialize)]
struct Meta {
    #[serde(rename = "regularMarketPrice")]
    price: Option<f64>,
    #[serde(rename = "chartPreviousClose")]
    chart_prev: Option<f64>,
    #[serde(rename = "previousClose")]
    prev: Option<f64>,
}

/// (last price, previous close) from a chart response.
pub fn parse_quote(text: &str) -> Option<(f64, f64)> {
    let root: Root = serde_json::from_str(text).ok()?;
    let meta = &root.chart.result?.into_iter().next()?.meta;
    let price = meta.price?;
    Some((price, meta.prev.or(meta.chart_prev).unwrap_or(price)))
}

pub async fn quote(client: &reqwest::Client, symbol: &str) -> Result<Option<(f64, f64)>, String> {
    let url = format!("https://query1.finance.yahoo.com/v8/finance/chart/{}", yahoo_symbol(symbol));
    let resp =
        client.get(url).query(&[("range", "1d"), ("interval", "1d")]).send().await.map_err(super::keycheck::network)?;
    match resp.status().as_u16() {
        200 => Ok(parse_quote(&resp.text().await.map_err(super::keycheck::network)?)),
        404 => Ok(None),
        429 => Err("Yahoo is limiting requests right now".into()),
        c => Err(format!("Yahoo error {c}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_chart_meta() {
        let body = r#"{"chart":{"result":[{"meta":{"symbol":"AAPL","regularMarketPrice":231.4,"chartPreviousClose":228.6}}],"error":null}}"#;
        assert_eq!(parse_quote(body), Some((231.4, 228.6)));
        assert_eq!(parse_quote(r#"{"chart":{"result":null,"error":{"code":"Not Found"}}}"#), None);
        assert_eq!(yahoo_symbol("BRK.B"), "BRK-B");
    }
}
