//! Sontara's core: everything that is not a screen.
//!
//! Live prices, order books, exchange feeds, price history, news, company
//! numbers, oil stocks and reserves, the supply chain map, chart studies (Darvas boxes and
//! their projections, moving averages, Bollinger bands, RSI), trading theories drawn on the chart,
//! Graham's value, the MCP server that gives an AI assistant tools over all of it, settings, keys and the portfolio.
//!
//! Both front ends build on it: the terminal app (`sontara`) draws it with
//! ratatui, and the desktop app (`sontara-desktop`) sends it to a web UI
//! through Tauri. Neither one talks to the network itself.

pub mod analyst;
pub mod config;
pub mod congress;
pub mod data;
pub mod econ;
pub mod mcp;
pub mod names;
pub mod oil;
pub mod portfolio;
pub mod range;
pub mod sample;
pub mod secrets;
pub mod studies;
pub mod supply;
pub mod theories;
pub mod valuation;
pub mod whales;

pub use range::Range;
