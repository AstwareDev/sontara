//! Crypto whales and on-chain data, for the MCP server.
//!
//! The desktop app reads the same sources from its web page; this is the
//! same logic in Rust so an assistant can ask for it too:
//!
//! - [`hyperliquid`]: the biggest and most profitable traders, their open
//!   bets and how their longs and shorts changed;
//! - [`onchain`]: the biggest transfers of the last day, the Bitcoin rich
//!   list and the companies and governments holding Bitcoin and Ether;
//! - [`btc`]: who might own a Bitcoin address, with the evidence.

pub mod btc;
pub mod hyperliquid;
pub mod onchain;
