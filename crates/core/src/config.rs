//! Settings that live in a readable `config.toml`.
//!
//! Linux:   ~/.config/sontara/config.toml
//! Windows: %APPDATA%\sontara\config\config.toml
//!
//! API keys are deliberately NOT stored here. They go in the operating
//! system keyring (added in Step 3), so this file is safe to share.

use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Tickers shown in the watchlist and ticker tape, in order.
    pub watchlist: Vec<String>,
    /// "dark" or "light".
    pub theme: String,
    /// True once the first-run key setup was shown and closed.
    pub setup_done: bool,
    /// "candles" or "line".
    pub chart_style: String,
    /// Overlays drawn on the chart: any of "box", "ma", "bb".
    pub studies: Vec<String>,
    /// Your email, sent to the SEC when reading filings, as it asks of
    /// every program. Optional.
    pub sec_contact: String,
    /// How charts and maps are drawn: "auto" (pictures when the terminal
    /// can show them), "kitty", "sixel", or "text". The SONTARA_GRAPHICS
    /// environment variable overrides it.
    pub graphics: String,
    /// Price flashes, chart sweeps and the start-up screen. The
    /// SONTARA_ANIMATIONS environment variable (0 or 1) overrides it.
    pub animations: bool,
    /// The tabs open when Sontara last quit (`dashboard AAPL`, `news TSLA`),
    /// opened again at start-up, and which one was showing.
    pub tabs: Vec<String>,
    pub active_tab: usize,
    /// Tickers opened lately, newest first (the palette's Recent list).
    pub recent: Vec<String>,
    /// The AI analyst: an OpenAI-compatible gateway, the model, how hard it
    /// thinks ("none", "low", "high", "max") and how many candles it draws.
    pub ai_url: String,
    pub ai_model: String,
    pub ai_effort: String,
    pub ai_bars: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            watchlist: ["AAPL", "MSFT", "NVDA", "TSLA", "AMZN", "SPY", "BTC", "ETH"].map(String::from).to_vec(),
            theme: "dark".into(),
            setup_done: false,
            chart_style: "candles".into(),
            studies: vec!["box".into(), "ma".into()],
            sec_contact: String::new(),
            graphics: "auto".into(),
            animations: true,
            tabs: Vec::new(),
            active_tab: 0,
            recent: Vec::new(),
            ai_url: crate::analyst::DEFAULT_URL.into(),
            ai_model: crate::analyst::DEFAULT_MODEL.into(),
            ai_effort: crate::analyst::DEFAULT_EFFORT.into(),
            ai_bars: crate::analyst::DEFAULT_BARS,
        }
    }
}

impl Config {
    /// The contact sent to the SEC: `SONTARA_SEC_CONTACT` first, then the
    /// `sec_contact` setting.
    pub fn sec_contact(&self) -> String {
        std::env::var("SONTARA_SEC_CONTACT").ok().filter(|v| !v.trim().is_empty()).unwrap_or(self.sec_contact.clone())
    }

    /// What the AI analyst needs, with the Tavily key (if any) from the keyring.
    pub fn analyst(&self, tavily: Option<String>) -> crate::analyst::Settings {
        crate::analyst::Settings {
            url: self.ai_url.clone(),
            model: self.ai_model.clone(),
            effort: self.ai_effort.clone(),
            bars: self.ai_bars,
            tavily,
        }
    }

    pub fn path() -> Option<PathBuf> {
        ProjectDirs::from("", "", "sontara").map(|d| d.config_dir().join("config.toml"))
    }

    /// Loads the config, or the defaults on first run. A broken file is
    /// reported instead of silently replaced, so hand edits are never lost.
    pub fn load() -> Result<Self> {
        let Some(path) = Self::path() else { return Ok(Self::default()) };
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("could not read {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} has a mistake in it", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::path() else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, toml::to_string_pretty(self)?)
            .with_context(|| format!("could not write {}", path.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_fills_missing_fields() {
        let c = Config::default();
        let text = toml::to_string_pretty(&c).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), c);
        let partial: Config = toml::from_str("theme = \"light\"").unwrap();
        assert_eq!(partial.watchlist, Config::default().watchlist);
    }
}
