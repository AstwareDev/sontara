//! Logos for the UI, kept on disk so each one is downloaded once.
//!
//! Linux:   ~/.cache/sontara/logos/
//! Windows: %LOCALAPPDATA%\sontara\cache\logos\
//!
//! A ticker with no logo anywhere is remembered too (an empty `.none`
//! file), and asked about again after a few days.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use base64::Engine;
use sontara_core::data::logos;
use sontara_core::data::stocks;

use crate::bridge::lock;

const RETRY_MISSING: Duration = Duration::from_secs(3 * 86_400);

#[derive(Default)]
pub struct Logos {
    /// Ticker to a `data:` address, or None when it has no logo.
    memory: Mutex<HashMap<String, Option<String>>>,
}

fn dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", "sontara").map(|d| d.cache_dir().join("logos"))
}

/// A file name that is safe on every system.
fn file_stem(symbol: &str) -> String {
    symbol.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' }).collect()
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
        let stem = file_stem(&symbol);
        let dir = dir();
        if let Some(d) = &dir {
            if let Ok(bytes) = std::fs::read(d.join(format!("{stem}.img")))
                && let Some(mime) = logos::sniff(&bytes)
            {
                let url = data_url(mime, &bytes);
                lock(&self.memory).insert(symbol, Some(url.clone()));
                return Some(url);
            }
            let missing = std::fs::metadata(d.join(format!("{stem}.none"))).and_then(|m| m.modified()).ok();
            if missing.and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age < RETRY_MISSING) {
                lock(&self.memory).insert(symbol, None);
                return None;
            }
        }
        // The keyring can block, so it is read off the async threads.
        let key = tauri::async_runtime::spawn_blocking(stocks::load_keys).await.ok().and_then(|k| k.finnhub);
        let found = logos::fetch(client, &symbol, key).await.ok();
        if let Some(d) = &dir {
            let _ = std::fs::create_dir_all(d);
            match &found {
                Some(l) => {
                    let _ = std::fs::write(d.join(format!("{stem}.img")), &l.bytes);
                    let _ = std::fs::remove_file(d.join(format!("{stem}.none")));
                }
                None => {
                    let _ = std::fs::write(d.join(format!("{stem}.none")), b"");
                }
            }
        }
        let url = found.map(|l| data_url(l.mime, &l.bytes));
        lock(&self.memory).insert(symbol, url.clone());
        url
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_plain() {
        assert_eq!(file_stem("BRK.B"), "BRK_B");
        assert_eq!(file_stem("^GSPC"), "_GSPC");
        assert_eq!(file_stem("BTC"), "BTC");
    }
}
