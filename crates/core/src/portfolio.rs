//! Your holdings, kept in a local `portfolio.toml` next to `config.toml`.
//!
//! Sontara never places trades. You record what you own (`hold add AAPL 10
//! @ 180`) and what you sell, and it values the holdings at live prices.
//! Buying more of a holding averages the cost; selling records the profit
//! or loss against that average.

use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Holding {
    pub symbol: String,
    pub shares: f64,
    /// Average price paid per share.
    pub avg_cost: f64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Portfolio {
    pub holdings: Vec<Holding>,
    /// Profit or loss already taken by selling.
    pub realized: f64,
}

/// One holding valued at a price.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Valued {
    pub value: f64,
    pub cost: f64,
    pub pnl: f64,
    pub pnl_pct: f64,
    /// Change since yesterday's close, in money.
    pub today: f64,
}

pub fn value(h: &Holding, price: f64, change_pct: f64) -> Valued {
    let value = h.shares * price;
    let cost = h.shares * h.avg_cost;
    let pnl = value - cost;
    let prev = price / (1.0 + change_pct / 100.0);
    Valued {
        value,
        cost,
        pnl,
        pnl_pct: if cost > 0.0 { pnl / cost * 100.0 } else { 0.0 },
        today: h.shares * (price - prev),
    }
}

impl Portfolio {
    pub fn path() -> Option<PathBuf> {
        crate::config::Config::path().map(|p| p.with_file_name("portfolio.toml"))
    }

    pub fn load() -> Result<Self> {
        let Some(path) = Self::path() else { return Ok(Self::default()) };
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("{} has a mistake in it", path.display()))
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::path() else { return Ok(()) };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, toml::to_string_pretty(self)?).with_context(|| format!("writing {}", path.display()))
    }

    /// Records a purchase. Buying more averages the cost.
    pub fn add(&mut self, symbol: &str, shares: f64, price: f64) {
        match self.holdings.iter_mut().find(|h| h.symbol == symbol) {
            Some(h) => {
                let total = h.shares + shares;
                h.avg_cost = (h.shares * h.avg_cost + shares * price) / total;
                h.shares = total;
            }
            None => self.holdings.push(Holding { symbol: symbol.into(), shares, avg_cost: price }),
        }
    }

    /// Records a sale and returns its profit or loss. `None` sells everything.
    pub fn sell(&mut self, symbol: &str, shares: Option<f64>, price: f64) -> Result<f64, String> {
        let i = self.holdings.iter().position(|h| h.symbol == symbol).ok_or(format!("You don't hold {symbol}."))?;
        let h = &mut self.holdings[i];
        let n = shares.unwrap_or(h.shares);
        if n > h.shares + 1e-9 {
            return Err(format!("You hold {} {symbol}, not {}.", trim(h.shares), trim(n)));
        }
        let pnl = n * (price - h.avg_cost);
        h.shares -= n;
        if h.shares <= 1e-9 {
            self.holdings.remove(i);
        }
        self.realized += pnl;
        Ok(pnl)
    }

    pub fn remove(&mut self, symbol: &str) -> bool {
        let before = self.holdings.len();
        self.holdings.retain(|h| h.symbol != symbol);
        self.holdings.len() != before
    }

    pub fn symbols(&self) -> Vec<String> {
        self.holdings.iter().map(|h| h.symbol.clone()).collect()
    }
}

/// 10.0 → "10", 2.5 → "2.5".
pub fn trim(n: f64) -> String {
    let s = format!("{n:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buying_more_averages_the_cost() {
        let mut p = Portfolio::default();
        p.add("AAPL", 10.0, 100.0);
        p.add("AAPL", 10.0, 200.0);
        assert_eq!(p.holdings, [Holding { symbol: "AAPL".into(), shares: 20.0, avg_cost: 150.0 }]);
    }

    #[test]
    fn selling_records_profit_and_drops_empty_holdings() {
        let mut p = Portfolio::default();
        p.add("AAPL", 20.0, 150.0);
        assert_eq!(p.sell("AAPL", Some(5.0), 170.0), Ok(100.0));
        assert_eq!(p.holdings[0].shares, 15.0);
        assert!(p.sell("AAPL", Some(99.0), 1.0).is_err());
        assert_eq!(p.sell("AAPL", None, 140.0), Ok(-150.0));
        assert!(p.holdings.is_empty());
        assert_eq!(p.realized, -50.0);
        assert!(p.sell("MSFT", None, 1.0).is_err());
    }

    #[test]
    fn values_a_holding() {
        let h = Holding { symbol: "AAPL".into(), shares: 10.0, avg_cost: 180.0 };
        let v = value(&h, 198.0, 10.0);
        assert_eq!((v.value, v.cost, v.pnl), (1980.0, 1800.0, 180.0));
        assert!((v.pnl_pct - 10.0).abs() < 1e-9);
        assert!((v.today - 180.0).abs() < 1e-9, "up 10% today from 180");
        assert_eq!(trim(10.0), "10");
        assert_eq!(trim(2.5), "2.5");
    }

    #[test]
    fn round_trips_through_toml() {
        let mut p = Portfolio::default();
        p.add("BTC", 0.25, 60_000.0);
        let text = toml::to_string_pretty(&p).unwrap();
        assert_eq!(toml::from_str::<Portfolio>(&text).unwrap(), p);
    }
}
