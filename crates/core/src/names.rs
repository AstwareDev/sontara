//! Everyday names for well-known tickers, so a search for "apple" or
//! "berkshire" finds the ticker, and lists can show "Apple" beside AAPL.
//!
//! It is a short built-in list (the largest US companies, popular funds
//! and the coins Sontara follows), not a full directory: any other ticker
//! still opens when it is typed.

use crate::data::{crypto, fx};

/// Ticker and name, largest companies first.
const STOCKS: &[(&str, &str)] = &[
    ("AAPL", "Apple"),
    ("MSFT", "Microsoft"),
    ("NVDA", "Nvidia"),
    ("AMZN", "Amazon"),
    ("GOOGL", "Alphabet (Google) class A"),
    ("GOOG", "Alphabet (Google) class C"),
    ("META", "Meta Platforms (Facebook)"),
    ("TSLA", "Tesla"),
    ("AVGO", "Broadcom"),
    ("BRK.B", "Berkshire Hathaway"),
    ("TSM", "Taiwan Semiconductor (TSMC)"),
    ("LLY", "Eli Lilly"),
    ("JPM", "JPMorgan Chase"),
    ("WMT", "Walmart"),
    ("V", "Visa"),
    ("ORCL", "Oracle"),
    ("MA", "Mastercard"),
    ("XOM", "Exxon Mobil"),
    ("UNH", "UnitedHealth"),
    ("COST", "Costco"),
    ("NFLX", "Netflix"),
    ("PG", "Procter & Gamble"),
    ("JNJ", "Johnson & Johnson"),
    ("HD", "Home Depot"),
    ("ABBV", "AbbVie"),
    ("BAC", "Bank of America"),
    ("KO", "Coca-Cola"),
    ("PLTR", "Palantir"),
    ("CRM", "Salesforce"),
    ("CVX", "Chevron"),
    ("AMD", "Advanced Micro Devices (AMD)"),
    ("ASML", "ASML"),
    ("TMUS", "T-Mobile US"),
    ("CSCO", "Cisco"),
    ("WFC", "Wells Fargo"),
    ("PEP", "PepsiCo"),
    ("MRK", "Merck"),
    ("ADBE", "Adobe"),
    ("IBM", "IBM"),
    ("MCD", "McDonald's"),
    ("DIS", "Walt Disney"),
    ("GS", "Goldman Sachs"),
    ("MS", "Morgan Stanley"),
    ("INTU", "Intuit"),
    ("QCOM", "Qualcomm"),
    ("TXN", "Texas Instruments"),
    ("NOW", "ServiceNow"),
    ("CAT", "Caterpillar"),
    ("GE", "GE Aerospace"),
    ("AMAT", "Applied Materials"),
    ("ISRG", "Intuitive Surgical"),
    ("UBER", "Uber"),
    ("VZ", "Verizon"),
    ("T", "AT&T"),
    ("PFE", "Pfizer"),
    ("NKE", "Nike"),
    ("INTC", "Intel"),
    ("MU", "Micron"),
    ("LRCX", "Lam Research"),
    ("ARM", "Arm Holdings"),
    ("SHOP", "Shopify"),
    ("SBUX", "Starbucks"),
    ("BA", "Boeing"),
    ("LMT", "Lockheed Martin"),
    ("RTX", "RTX (Raytheon)"),
    ("HON", "Honeywell"),
    ("UPS", "UPS"),
    ("F", "Ford"),
    ("GM", "General Motors"),
    ("RIVN", "Rivian"),
    ("NIO", "NIO"),
    ("BABA", "Alibaba"),
    ("PDD", "PDD (Temu)"),
    ("SONY", "Sony"),
    ("TM", "Toyota"),
    ("SAP", "SAP"),
    ("NVO", "Novo Nordisk"),
    ("SHEL", "Shell"),
    ("BP", "BP"),
    ("COP", "ConocoPhillips"),
    ("OXY", "Occidental Petroleum"),
    ("SLB", "Schlumberger (SLB)"),
    ("PYPL", "PayPal"),
    ("SQ", "Block (Square)"),
    ("COIN", "Coinbase"),
    ("HOOD", "Robinhood"),
    ("MSTR", "MicroStrategy (Strategy)"),
    ("SNOW", "Snowflake"),
    ("CRWD", "CrowdStrike"),
    ("PANW", "Palo Alto Networks"),
    ("NET", "Cloudflare"),
    ("DDOG", "Datadog"),
    ("ABNB", "Airbnb"),
    ("SPOT", "Spotify"),
    ("RBLX", "Roblox"),
    ("SMCI", "Super Micro Computer"),
    ("DELL", "Dell"),
    ("HPQ", "HP"),
    ("SPY", "S&P 500 fund (SPDR)"),
    ("VOO", "S&P 500 fund (Vanguard)"),
    ("QQQ", "Nasdaq-100 fund (Invesco)"),
    ("DIA", "Dow Jones fund (SPDR)"),
    ("IWM", "Russell 2000 fund (iShares)"),
    ("VTI", "Total US market fund (Vanguard)"),
    ("GLD", "Gold fund (SPDR)"),
    ("SLV", "Silver fund (iShares)"),
    ("USO", "US Oil Fund"),
    ("XLE", "Energy sector fund (SPDR)"),
    ("TLT", "20+ year Treasury bond fund"),
    ("ARKK", "ARK Innovation fund"),
];

/// The everyday name for a ticker, if it is a well-known one.
pub fn name(symbol: &str) -> Option<&'static str> {
    let s = symbol.trim().to_ascii_uppercase();
    STOCKS.iter().find(|(t, _)| *t == s).map(|(_, n)| *n).or_else(|| crypto::name(&s)).or_else(|| fx::name(&s))
}

/// Coins Sontara knows by name, in the order people usually look for them.
pub const COINS: [&str; 23] = [
    "BTC", "ETH", "SOL", "XRP", "BNB", "DOGE", "ADA", "AVAX", "LINK", "DOT", "LTC", "TRX", "TON", "SHIB", "XLM", "BCH",
    "UNI", "NEAR", "SUI", "PEPE", "ATOM", "ETC", "AAVE",
];

/// Tickers whose symbol or name matches what was typed, best first: an
/// exact ticker, then tickers starting with it, then names with a word
/// starting with it, then names containing it.
pub fn search(query: &str, limit: usize) -> Vec<(&'static str, &'static str)> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let all = STOCKS
        .iter()
        .copied()
        .chain(COINS.iter().filter_map(|c| crypto::name(c).map(|n| (*c, n))))
        .chain(fx::ALL.iter().map(|i| (i.symbol, i.name)));
    let mut scored: Vec<(u8, usize, (&str, &str))> = all
        .enumerate()
        .filter_map(|(i, (t, n))| {
            let tl = t.to_ascii_lowercase();
            let nl = n.to_ascii_lowercase();
            let rank = if tl == q {
                0
            } else if tl.starts_with(&q) || nl == q {
                1
            } else if nl.starts_with(&q) || nl.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                2
            } else if q.len() >= 3 && nl.contains(&q) {
                3
            } else {
                return None;
            };
            Some((rank, i, (t, n)))
        })
        .collect();
    scored.sort_by_key(|(r, i, _)| (*r, *i));
    scored.into_iter().take(limit).map(|(_, _, x)| x).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_name_and_ticker() {
        assert_eq!(search("apple", 3)[0].0, "AAPL");
        assert_eq!(search("AAPL", 3)[0].0, "AAPL");
        assert_eq!(search("berk", 3)[0].0, "BRK.B");
        assert_eq!(search("bitcoin", 3)[0].0, "BTC");
        assert_eq!(search("google", 3)[0].0, "GOOGL");
        assert!(search("zzzz", 3).is_empty());
        assert_eq!(name("nvda"), Some("Nvidia"));
        assert_eq!(name("ETH"), Some("Ethereum"));
    }

    #[test]
    fn finds_currencies_and_metals() {
        assert_eq!(search("gold", 3)[0].0, "GC=F");
        assert_eq!(search("silver", 3)[0].0, "SI=F");
        assert_eq!(search("eurusd", 3)[0].0, "EURUSD=X");
        assert_eq!(search("franc", 3)[0].0, "USDCHF=X");
        assert_eq!(name("gc=f"), Some("Gold"));
        assert_eq!(name("EURUSD=X"), Some("Euro / US dollar"));
    }
}
