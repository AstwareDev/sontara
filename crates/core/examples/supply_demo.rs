//! Writes the desktop UI's demo supply chains (desktop/ui/js/demo-supply.js),
//! so the browser preview shows the real curated map:
//!
//!     cargo run -p sontara-core --example supply_demo > desktop/ui/js/demo-supply.js

use sontara_core::supply::{Chain, Graph};

const ROOTS: &[&str] =
    &["AAPL", "NVDA", "TSM", "ANTHROPIC", "AMZN", "MSFT", "GOOGL", "META", "TSLA", "ASML", "OPENAI", "SAMSUNG"];

fn main() {
    let g = Graph::curated();
    let off: Result<Vec<_>, String> = Err("Demo data: Finnhub isn't asked in the browser preview.".into());
    let no_sec: Result<_, String> = Err("Demo data: SEC EDGAR isn't asked in the browser preview.".into());
    let mut out = serde_json::Map::new();
    for id in ROOTS {
        let Some(c) = g.find(id) else { continue };
        let chain = Chain::build(g, &c.id, "", Some(&no_sec), Some(&off));
        out.insert(c.id.clone(), serde_json::to_value(&chain).expect("a chain is plain data"));
    }
    println!("// Made by `cargo run -p sontara-core --example supply_demo`; don't edit by hand.");
    println!("export const SUPPLY = {};", serde_json::Value::Object(out));
}
