//! Logos for the UI. The disk cache and the sources are in the core
//! crate (`data::logos::cached`); this keeps them in memory as `data:`
//! addresses, so each one is read from disk once per run.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::Engine;
use sontara_core::data::logos;

use crate::bridge::lock;

#[derive(Default)]
pub struct Logos {
    /// Ticker to a `data:` address, or None when it has no logo.
    memory: Mutex<HashMap<String, Option<String>>>,
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

impl Logos {
    pub async fn get(&self, client: &reqwest::Client, symbol: &str) -> Option<String> {
        let symbol = symbol.trim().trim_end_matches("-USD").to_ascii_uppercase();
        if let Some(hit) = lock(&self.memory).get(&symbol) {
            return hit.clone();
        }
        let url = logos::cached(client, &symbol).await.map(|l| data_url(l.mime, &l.bytes));
        lock(&self.memory).insert(symbol, url.clone());
        url
    }
}
