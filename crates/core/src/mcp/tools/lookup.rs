//! Finding things: a ticker from a name, and a company's supply chain.

use std::time::Duration;

use serde_json::{Value, json};

use super::{Answer, Env, int_of, tool, valid_symbol};
use crate::data::{crypto, edgar, fx, supply as peers_feed};
use crate::names;
use crate::supply::{Chain, Edge, Graph};

pub(super) fn definitions() -> Vec<Value> {
    vec![
        tool(
            "search_symbol",
            "Find a ticker",
            "Finds tickers from a company, fund, coin, currency or metal name (\"apple\", \"gold\", \"yen\", \"bitcoin\", \"semiconductor etf\"), \
or checks a ticker. Use it instead of guessing: other tools need an exact ticker. Gives the symbol, name and kind of each match.",
            json!({
                "query": {"type": "string", "minLength": 1, "maxLength": 80, "description": "A name or part of one, or a ticker."},
                "limit": {"type": "integer", "minimum": 1, "maximum": 15, "default": 8}
            }),
            &["query"],
        ),
        tool(
            "get_supply_chain",
            "Supply chain",
            "Who a company buys from (suppliers) and sells to (customers): what flows, how critical the link is, how sure Sontara is (filed, announced, reported, inferred) \
and the source, plus the chain several steps out. Covers a curated map of AI, chip, cloud, auto and other chains; `deep` also reads the company's latest annual report (SEC) and Finnhub's lists, \
which works for any US-listed company but takes longer.",
            json!({
                "company": {"type": "string", "minLength": 1, "maxLength": 60, "description": "A ticker or name: \"NVDA\", \"TSMC\", \"anthropic\"."},
                "direction": {"type": "string", "enum": ["both", "suppliers", "customers"], "default": "both"},
                "depth": {"type": "integer", "minimum": 1, "maximum": 5, "default": 2, "description": "How many steps out along the chain to list."},
                "deep": {"type": "boolean", "default": false, "description": "Also read the latest annual report and Finnhub's lists (slower)."}
            }),
            &["company"],
        ),
    ]
}

/// One search match.
#[derive(Debug, Clone, PartialEq)]
struct Hit {
    symbol: String,
    name: String,
    kind: String,
    exchange: String,
}

fn kind_of(symbol: &str) -> &'static str {
    if crypto::is_crypto(symbol) {
        "crypto"
    } else {
        match fx::kind(symbol) {
            Some(fx::Kind::Currency) => "currency",
            Some(fx::Kind::Metal) => "metal future",
            None => "stock",
        }
    }
}

/// Yahoo's search answer: `{ "quotes": [{ "symbol", "shortname", "quoteType", "exchDisp" }] }`.
fn parse_yahoo(body: &str) -> Vec<Hit> {
    let Ok(v) = serde_json::from_str::<Value>(body) else { return Vec::new() };
    let text = |q: &Value, k: &str| q[k].as_str().map(str::trim).filter(|s| !s.is_empty()).map(String::from);
    v["quotes"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|q| {
            let symbol = text(q, "symbol")?.to_ascii_uppercase();
            if !valid_symbol(&symbol) {
                return None;
            }
            let kind = match text(q, "quoteType").unwrap_or_default().as_str() {
                "EQUITY" => "stock",
                "ETF" => "ETF",
                "MUTUALFUND" => "fund",
                "CRYPTOCURRENCY" => "crypto",
                "CURRENCY" => "currency",
                "FUTURE" => "future",
                "INDEX" => "index",
                other if !other.is_empty() => return None, // options and the like
                _ => "stock",
            };
            Some(Hit {
                name: text(q, "shortname").or_else(|| text(q, "longname")).unwrap_or_default(),
                kind: kind.into(),
                exchange: text(q, "exchDisp").unwrap_or_default(),
                symbol,
            })
        })
        .collect()
}

impl Env {
    async fn yahoo_search(&self, query: &str) -> Result<Vec<Hit>, String> {
        let resp = self
            .client
            .get("https://query1.finance.yahoo.com/v1/finance/search")
            .query(&[("q", query), ("quotesCount", "10"), ("newsCount", "0")])
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(crate::data::keycheck::network)?;
        match resp.status().as_u16() {
            200 => Ok(parse_yahoo(&resp.text().await.map_err(crate::data::keycheck::network)?)),
            429 => Err("Yahoo is limiting requests right now".into()),
            c => Err(format!("Yahoo error {c}")),
        }
    }

    pub(super) async fn search_symbol(&self, a: &Value) -> Result<Answer, String> {
        let q = a["query"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("`query` is required, e.g. \"apple\"")?;
        if q.chars().count() > 80 {
            return Err("`query` is too long".into());
        }
        let limit = int_of(a, "limit", 8, 1, 15)? as usize;
        let mut hits: Vec<Hit> = Vec::new();
        let add = |h: Hit, hits: &mut Vec<Hit>| {
            if !hits.iter().any(|x| x.symbol == h.symbol) {
                hits.push(h);
            }
        };
        // "EUR/USD" or "xau" is a pair or a metal.
        if let Some(sym) = fx::resolve(q) {
            let name = fx::name(&sym).unwrap_or_default().to_string();
            add(Hit { kind: kind_of(&sym).into(), symbol: sym, name, exchange: String::new() }, &mut hits);
        }
        // The built-in list: big companies, coins, currencies, metals.
        for (t, n) in names::search(q, limit) {
            add(
                Hit { symbol: t.to_string(), name: n.to_string(), kind: kind_of(t).into(), exchange: String::new() },
                &mut hits,
            );
        }
        let mut note = None;
        if hits.len() < limit {
            match self.yahoo_search(q).await {
                Ok(list) => {
                    for h in list {
                        add(h, &mut hits);
                    }
                }
                Err(e) => note = Some(format!("Yahoo search unavailable ({e}); showing Sontara's built-in list only")),
            }
        }
        hits.truncate(limit);
        let data = json!({
            "query": q,
            "matches": hits.iter().map(|h| json!({"symbol": h.symbol, "name": h.name, "kind": h.kind, "exchange": h.exchange})).collect::<Vec<_>>(),
            "note": note,
        });
        if hits.is_empty() {
            let why = note.map(|n| format!(" ({n})")).unwrap_or_default();
            return Ok(Answer::new(
                format!("No ticker found for \"{q}\"{why}. Try another spelling or part of the name."),
                data,
            ));
        }
        let mut t = format!("Matches for \"{q}\" (symbol · name · kind · exchange):\n");
        for h in &hits {
            t.push_str(&format!("- {} · {} · {}", h.symbol, if h.name.is_empty() { "?" } else { &h.name }, h.kind));
            if !h.exchange.is_empty() {
                t.push_str(&format!(" · {}", h.exchange));
            }
            t.push('\n');
        }
        if let Some(n) = note {
            t.push_str(&format!("Note: {n}.\n"));
        }
        Ok(Answer::new(t, data))
    }

    pub(super) async fn supply_chain(&self, a: &Value) -> Result<Answer, String> {
        let query = a["company"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("`company` is required, e.g. \"NVDA\"")?;
        let direction = a["direction"].as_str().unwrap_or("both");
        if !["both", "suppliers", "customers"].contains(&direction) {
            return Err(format!("`direction` must be both, suppliers or customers, not `{direction}`"));
        }
        let depth = int_of(a, "depth", 2, 1, 5)? as usize;
        let deep = a["deep"].as_bool().unwrap_or(false);

        let graph = Graph::curated();
        let upper = fx::resolve(query).unwrap_or_else(|| query.to_ascii_uppercase());
        let root = match graph.find(query) {
            Some(c) => c.id.clone(),
            None if crypto::is_crypto(&upper) => return Err(format!("{upper} is a coin: it has no suppliers to map")),
            None if fx::is_fx(&upper) => {
                return Err(format!("{upper} is {}: it has no suppliers to map", fx::describe(&upper)));
            }
            None if valid_symbol(&upper) => upper.clone(),
            None => return Err(format!("`{query}` is not in the curated map and is not a ticker; try search_symbol")),
        };
        let curated = graph.company(&root).is_some();
        if !curated && !deep {
            return Ok(Answer::new(
                format!(
                    "{root} is not in Sontara's curated supply map ({} companies, checked {}). Ask again with deep=true to read its latest annual report (SEC) and Finnhub's lists, \
which works for any US-listed company.",
                    graph.companies.len(),
                    graph.as_of
                ),
                json!({"company": root, "curated": false, "suppliers": [], "customers": []}),
            ));
        }

        let (filing, found) = if deep {
            let q = graph.company(&root).and_then(|c| c.quote.clone()).or_else(|| (!curated).then(|| root.clone()));
            match q {
                Some(q) => {
                    let key = self.keys.finnhub.clone();
                    let (f, p) = tokio::join!(
                        tokio::time::timeout(Duration::from_secs(45), edgar::fetch(&self.client, &q, &self.contact)),
                        tokio::time::timeout(Duration::from_secs(20), peers_feed::fetch(&self.client, &q, key)),
                    );
                    (
                        Some(f.unwrap_or_else(|_| Err("timed out".to_string()))),
                        Some(p.unwrap_or_else(|_| Err("timed out".to_string()))),
                    )
                }
                None => (None, None),
            }
        } else {
            (None, None)
        };
        let chain = Chain::build(graph, &root, "", filing.as_ref(), found.as_ref());
        Ok(supply_answer(&chain, direction, depth, deep))
    }
}

const SHOWN: usize = 30;

fn edge_json(e: &Edge) -> Value {
    json!({
        "id": e.other.id,
        "name": e.other.name,
        "ticker": e.other.quote,
        "listing": e.other.listing,
        "country": e.other.country,
        "role": e.other.role,
        "group": e.group(),
        "what": e.link.what,
        "strength": e.link.strength.label(),
        "confidence": e.link.confidence.label(),
        "share": e.link.share,
        "source": e.link.source,
        "date": e.link.date,
    })
}

fn edge_line(e: &Edge) -> String {
    let id = e.other.quote.as_deref().or(e.other.listing.as_deref()).unwrap_or(&e.other.id);
    let mut s = format!(
        "- {} ({id}): {} [{}, {}]",
        e.other.name,
        e.link.what,
        e.link.strength.label(),
        e.link.confidence.label()
    );
    if let Some(share) = &e.link.share {
        s.push_str(&format!(", share {share}"));
    }
    if !e.link.source.is_empty() {
        s.push_str(&format!(" — {}", e.link.source));
    }
    if !e.link.date.is_empty() {
        s.push_str(&format!(" ({})", e.link.date));
    }
    s.push('\n');
    s
}

fn side_text(title: &str, edges: &[Edge], t: &mut String) {
    t.push_str(&format!("\n{title} ({}):\n", edges.len()));
    if edges.is_empty() {
        t.push_str("none in the map\n");
    }
    let mut group = String::new();
    for e in edges.iter().take(SHOWN) {
        let g = e.group();
        if g != group {
            t.push_str(&format!("{g}:\n"));
            group = g;
        }
        t.push_str(&edge_line(e));
    }
    if edges.len() > SHOWN {
        t.push_str(&format!("… and {} more\n", edges.len() - SHOWN));
    }
}

fn tree_text(title: &str, rows: &[crate::supply::TreeRow], depth: usize, t: &mut String) {
    let deeper: Vec<_> = rows.iter().filter(|r| r.depth >= 2 && r.depth <= depth).collect();
    if deeper.is_empty() {
        return;
    }
    t.push_str(&format!("\n{title}:\n"));
    for r in deeper.iter().take(60) {
        let e = &r.edge;
        t.push_str(&format!(
            "{}{} ← via {}: {} [{}]{}\n",
            "  ".repeat(r.depth - 1),
            e.other.name,
            if e.is_supplier() { &e.link.to } else { &e.link.from },
            e.link.what,
            e.link.strength.label(),
            if r.repeat { " (shown above)" } else { "" }
        ));
    }
    if deeper.len() > 60 {
        t.push_str(&format!("… and {} more\n", deeper.len() - 60));
    }
}

/// The answer for a built chain.
fn supply_answer(chain: &Chain, direction: &str, depth: usize, deep: bool) -> Answer {
    let r = &chain.root;
    let mut t = format!("{} ({})", r.name, r.quote.as_deref().or(r.listing.as_deref()).unwrap_or(&r.id));
    if !r.role.is_empty() {
        t.push_str(&format!(": {}", r.role));
    }
    t.push_str(&format!(
        ". Sector: {}.{} {}\n",
        r.sector.label(),
        r.country.as_deref().map(|c| format!(" Home country: {c}.")).unwrap_or_default(),
        if chain.curated {
            format!("In the curated map (checked {}).", chain.as_of)
        } else {
            "Not in the curated map: links come from the annual report and Finnhub and are not checked.".to_string()
        }
    ));
    if let Some(n) = &r.note {
        t.push_str(&format!("Note: {n}\n"));
    }
    let up = direction != "customers";
    let down = direction != "suppliers";
    if up {
        side_text("Suppliers (who it buys from)", &chain.suppliers, &mut t);
    }
    if down {
        side_text("Customers (who it sells to)", &chain.customers, &mut t);
    }
    if depth >= 2 {
        if up {
            tree_text("Further up the chain (suppliers of suppliers)", &chain.tree_up, depth, &mut t);
        }
        if down {
            tree_text("Further down the chain (customers of customers)", &chain.tree_down, depth, &mut t);
        }
    }
    t.push_str("\nConfidence: filed (in a regulatory filing), announced (by the companies), 10-K quote, reported (by the press), inferred, Finnhub (automatic, unchecked).\n");
    if deep {
        for s in &chain.sources {
            t.push_str(&format!("Source {}: {} ({})\n", s.name, s.text, s.state));
        }
    }
    let tree_json = |rows: &[crate::supply::TreeRow]| -> Vec<Value> {
        rows.iter()
            .filter(|x| x.depth >= 2 && x.depth <= depth)
            .take(60)
            .map(|x| {
                let mut v = edge_json(&x.edge);
                v["depth"] = json!(x.depth);
                v["via"] = json!(if x.edge.is_supplier() { &x.edge.link.to } else { &x.edge.link.from });
                v["repeat"] = json!(x.repeat);
                v
            })
            .collect()
    };
    let data = json!({
        "company": {"id": r.id, "name": r.name, "ticker": r.quote, "listing": r.listing, "country": r.country, "role": r.role, "sector": r.sector.label()},
        "curated": chain.curated,
        "as_of": chain.as_of,
        "suppliers": if up { chain.suppliers.iter().take(SHOWN).map(edge_json).collect::<Vec<_>>() } else { vec![] },
        "customers": if down { chain.customers.iter().take(SHOWN).map(edge_json).collect::<Vec<_>>() } else { vec![] },
        "upstream_further": if up && depth >= 2 { tree_json(&chain.tree_up) } else { vec![] },
        "downstream_further": if down && depth >= 2 { tree_json(&chain.tree_down) } else { vec![] },
        "sources": chain.sources.iter().map(|s| json!({"name": s.name, "state": s.state, "text": s.text})).collect::<Vec<_>>(),
    });
    Answer::new(t, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yahoo_matches_are_read_and_options_dropped() {
        let body = r#"{"quotes":[
            {"symbol":"AAPL","shortname":"Apple Inc.","quoteType":"EQUITY","exchDisp":"NASDAQ"},
            {"symbol":"AAPL261218C00200000","shortname":"AAPL call","quoteType":"OPTION"},
            {"symbol":"GC=F","shortname":"Gold Feb 27","quoteType":"FUTURE","exchDisp":"COMEX"},
            {"symbol":"BTC-USD","shortname":"Bitcoin USD","quoteType":"CRYPTOCURRENCY"},
            {"symbol":"bad symbol!","quoteType":"EQUITY"},
            {"shortname":"no symbol"}
        ]}"#;
        let h = parse_yahoo(body);
        let syms: Vec<&str> = h.iter().map(|x| x.symbol.as_str()).collect();
        assert_eq!(syms, ["AAPL", "GC=F", "BTC-USD"]);
        assert_eq!(h[0].kind, "stock");
        assert_eq!(h[0].exchange, "NASDAQ");
        assert_eq!(h[1].kind, "future");
        assert_eq!(h[2].kind, "crypto");
        assert!(parse_yahoo("not json").is_empty());
    }

    #[tokio::test]
    async fn search_knows_names_pairs_and_metals_without_the_network() {
        let env = Env::offline();
        // Offline, Yahoo fails and the built-in list answers.
        let a = env.search_symbol(&json!({"query": "gold"})).await.unwrap();
        assert!(a.text.contains("GC=F"), "{}", a.text);
        let a = env.search_symbol(&json!({"query": "eur/usd"})).await.unwrap();
        assert!(a.text.contains("EURUSD=X"));
        let a = env.search_symbol(&json!({"query": "nvidia", "limit": 3})).await.unwrap();
        assert!(a.text.contains("NVDA"));
        assert_eq!(a.data.as_ref().unwrap()["matches"][0]["symbol"], "NVDA");
        assert!(env.search_symbol(&json!({"query": "  "})).await.is_err());
        assert!(env.search_symbol(&json!({})).await.is_err());
    }

    #[tokio::test]
    async fn supply_chain_reads_the_curated_map() {
        let env = Env::offline();
        let a = env.supply_chain(&json!({"company": "nvda"})).await.unwrap();
        assert!(a.text.contains("Suppliers"), "{}", a.text);
        let d = a.data.unwrap();
        assert_eq!(d["curated"], true);
        assert!(!d["suppliers"].as_array().unwrap().is_empty());
        assert!(!d["customers"].as_array().unwrap().is_empty());
        let one = env.supply_chain(&json!({"company": "NVDA", "direction": "suppliers", "depth": 1})).await.unwrap();
        assert!(!one.text.contains("Customers (who"));
        assert!(one.data.unwrap()["customers"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn supply_chain_explains_what_it_does_not_know_and_rejects_nonsense() {
        let env = Env::offline();
        let a = env.supply_chain(&json!({"company": "ZZQX"})).await.unwrap();
        assert!(a.text.contains("deep=true"));
        assert_eq!(a.data.unwrap()["curated"], false);
        assert!(env.supply_chain(&json!({"company": "BTC"})).await.is_err());
        assert!(env.supply_chain(&json!({"company": "EURUSD"})).await.is_err());
        assert!(env.supply_chain(&json!({"company": "NVDA", "direction": "sideways"})).await.is_err());
        assert!(env.supply_chain(&json!({"company": "not a ticker!"})).await.is_err());
        assert!(env.supply_chain(&json!({})).await.is_err());
    }
}
