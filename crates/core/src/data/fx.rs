//! Currencies and metals.
//!
//! They ride the same feed as stocks, but none of the stock sources carry
//! them: only Yahoo does. So a pair is stored the way Yahoo writes it
//! (`EURUSD=X`) and a metal as its front-month future (`GC=F` is gold).
//! Yahoo has no spot gold or silver, so those are futures prices, a little
//! above or below the spot price.
//!
//! People type them in many ways (`EUR/USD`, `eurusd`, `XAUUSD`), and
//! [`resolve`] turns all of those into the symbol the feeds use.

/// What kind of market an instrument is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Currency,
    Metal,
}

/// A currency pair or metal Sontara knows by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Instrument {
    /// The symbol the feeds use: `EURUSD=X`, `GC=F`.
    pub symbol: &'static str,
    pub name: &'static str,
    pub kind: Kind,
}

const fn pair(symbol: &'static str, name: &'static str) -> Instrument {
    Instrument { symbol, name, kind: Kind::Currency }
}
const fn metal(symbol: &'static str, name: &'static str) -> Instrument {
    Instrument { symbol, name, kind: Kind::Metal }
}

/// Everything shown in the lists, in the order people look for it.
pub const ALL: &[Instrument] = &[
    metal("GC=F", "Gold"),
    metal("SI=F", "Silver"),
    metal("PL=F", "Platinum"),
    metal("PA=F", "Palladium"),
    metal("HG=F", "Copper"),
    pair("DX-Y.NYB", "US Dollar Index"),
    pair("EURUSD=X", "Euro / US dollar"),
    pair("GBPUSD=X", "British pound / US dollar"),
    pair("USDJPY=X", "US dollar / Japanese yen"),
    pair("USDCHF=X", "US dollar / Swiss franc"),
    pair("AUDUSD=X", "Australian dollar / US dollar"),
    pair("USDCAD=X", "US dollar / Canadian dollar"),
    pair("NZDUSD=X", "New Zealand dollar / US dollar"),
    pair("USDCNY=X", "US dollar / Chinese yuan"),
    pair("USDINR=X", "US dollar / Indian rupee"),
    pair("USDRUB=X", "US dollar / Russian ruble"),
    pair("USDTRY=X", "US dollar / Turkish lira"),
    pair("USDAMD=X", "US dollar / Armenian dram"),
    pair("USDMXN=X", "US dollar / Mexican peso"),
    pair("USDBRL=X", "US dollar / Brazilian real"),
    pair("USDKRW=X", "US dollar / South Korean won"),
    pair("USDSGD=X", "US dollar / Singapore dollar"),
    pair("USDSEK=X", "US dollar / Swedish krona"),
    pair("USDNOK=X", "US dollar / Norwegian krone"),
    pair("USDZAR=X", "US dollar / South African rand"),
    pair("USDAED=X", "US dollar / UAE dirham"),
    pair("EURGBP=X", "Euro / British pound"),
    pair("EURJPY=X", "Euro / Japanese yen"),
    pair("EURCHF=X", "Euro / Swiss franc"),
    pair("GBPJPY=X", "British pound / Japanese yen"),
];

/// Currency codes that can stand on either side of a pair.
const CODES: &[&str] = &[
    "USD", "EUR", "GBP", "JPY", "CHF", "AUD", "CAD", "NZD", "CNY", "INR", "RUB", "TRY", "AMD", "MXN", "BRL", "KRW",
    "SGD", "SEK", "NOK", "ZAR", "AED", "HKD", "PLN", "CZK", "HUF", "DKK", "ILS", "THB", "IDR", "GEL", "UAH", "KZT",
    "SAR", "EGP", "ARS", "CLP", "COP", "PHP", "MYR", "TWD",
];

/// Metals by their ISO code, and the future that stands in for each.
const METALS: &[(&str, &str)] = &[("XAU", "GC=F"), ("XAG", "SI=F"), ("XPT", "PL=F"), ("XPD", "PA=F"), ("XCU", "HG=F")];

/// Whether `symbol` is a currency pair, a metal or the dollar index (they
/// are fetched from Yahoo only, and have no company behind them).
pub fn is_fx(symbol: &str) -> bool {
    let s = symbol.trim();
    let tail = |t: &str| s.len() > t.len() + 1 && s.ends_with(t);
    tail("=X") || tail("=F") || s.eq_ignore_ascii_case("DX-Y.NYB")
}

/// The pair or metal in a known list, if `symbol` is in it.
pub fn find(symbol: &str) -> Option<&'static Instrument> {
    ALL.iter().find(|i| i.symbol.eq_ignore_ascii_case(symbol.trim()))
}

/// Everyday name: "Gold", "Euro / US dollar".
pub fn name(symbol: &str) -> Option<&'static str> {
    find(symbol).map(|i| i.name)
}

pub fn kind(symbol: &str) -> Option<Kind> {
    if let Some(i) = find(symbol) {
        return Some(i.kind);
    }
    let s = symbol.trim().to_ascii_uppercase();
    if s.ends_with("=F") {
        Some(Kind::Metal)
    } else if is_fx(&s) {
        Some(Kind::Currency)
    } else {
        None
    }
}

/// How the market is described in a sentence: "a currency pair".
pub fn describe(symbol: &str) -> &'static str {
    match kind(symbol) {
        Some(Kind::Metal) => "a metal future",
        _ => "a currency pair",
    }
}

/// Reads what someone typed as a currency pair or metal.
///
/// Understands `EURUSD`, `EUR/USD`, `eur usd`, `XAUUSD`, `XAU/USD`, a bare
/// `XAU`/`XAG`/`XPT`/`XPD`, and the Yahoo form itself (`EURUSD=X`). A bare
/// currency code (`EUR`) is not read, as it could be a stock's ticker.
pub fn resolve(input: &str) -> Option<String> {
    let t: String = input.trim().to_ascii_uppercase();
    if t.is_empty() || t.len() > 16 {
        return None;
    }
    if is_fx(&t) {
        // Already Yahoo's form, but only if it is shaped like a pair or a known future.
        if let Some(i) = find(&t) {
            return Some(i.symbol.to_string());
        }
        let body = t.strip_suffix("=X")?;
        return (body.len() == 6 && body.chars().all(|c| c.is_ascii_alphabetic())).then_some(t);
    }
    let letters: String = t.chars().filter(|c| !matches!(c, '/' | ' ' | '_')).collect();
    if !letters.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    if let Some((_, fut)) = METALS.iter().find(|(c, _)| *c == letters) {
        return Some((*fut).to_string());
    }
    // A metal priced in dollars: XAUUSD.
    if let Some(code) = letters.strip_suffix("USD")
        && let Some((_, fut)) = METALS.iter().find(|(c, _)| *c == code)
    {
        return Some((*fut).to_string());
    }
    if letters.len() != 6 {
        return None;
    }
    let (a, b) = letters.split_at(3);
    if a == b || !CODES.contains(&a) || !CODES.contains(&b) {
        return None;
    }
    // Yahoo writes every pair as its own symbol, e.g. `EURUSD=X`.
    Some(format!("{letters}=X"))
}

/// Decimals that suit a price: pairs under 10 need four (1.0791), the
/// yen-like ones three, metals two or three. None for anything that is not
/// a pair or metal, which keeps its own rule.
pub fn digits(symbol: &str, price: f64) -> Option<usize> {
    let a = price.abs();
    Some(match kind(symbol)? {
        Kind::Currency if a < 10.0 => 4,
        Kind::Currency if a < 100.0 => 3,
        Kind::Currency => 2,
        Kind::Metal if a < 100.0 => 3,
        Kind::Metal => 2,
    })
}

/// Pairs and metals whose symbol or name matches what was typed, best first.
pub fn search(query: &str, limit: usize) -> Vec<&'static Instrument> {
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let squashed: String = q.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut hits: Vec<(u8, usize, &Instrument)> = ALL
        .iter()
        .enumerate()
        .filter_map(|(n, i)| {
            let sym = i.symbol.to_ascii_lowercase();
            let code = sym.trim_end_matches("=x").trim_end_matches("=f").to_string();
            let name = i.name.to_ascii_lowercase();
            let rank = if sym == q || code == squashed {
                0
            } else if code.starts_with(&squashed) && squashed.len() >= 2 {
                1
            } else if name.starts_with(&q) || name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(&q)) {
                2
            } else if q.len() >= 3 && name.contains(&q) {
                3
            } else {
                return None;
            };
            Some((rank, n, i))
        })
        .collect();
    hits.sort_by_key(|(r, n, _)| (*r, *n));
    // Typing a metal's other names finds it too ("xau", "bullion").
    if hits.is_empty()
        && let Some(sym) = resolve(&q)
        && let Some(i) = find(&sym)
    {
        hits.push((0, 0, i));
    }
    hits.into_iter().take(limit).map(|(_, _, i)| i).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_pairs_and_metals_by_their_symbol() {
        for s in ["EURUSD=X", "GC=F", "DX-Y.NYB", "dx-y.nyb", "USDJPY=X"] {
            assert!(is_fx(s), "{s}");
        }
        for s in ["AAPL", "BTC", "BTC-USD", "BRK.B", "=X", "X", "GOLD", "^GSPC", ""] {
            assert!(!is_fx(s), "{s}");
        }
    }

    #[test]
    fn reads_what_people_type() {
        let r = |s: &str| resolve(s);
        assert_eq!(r("EURUSD").as_deref(), Some("EURUSD=X"));
        assert_eq!(r("eur/usd").as_deref(), Some("EURUSD=X"));
        assert_eq!(r("usd jpy").as_deref(), Some("USDJPY=X"));
        assert_eq!(r("EURUSD=X").as_deref(), Some("EURUSD=X"));
        assert_eq!(r("GBPJPY").as_deref(), Some("GBPJPY=X"));
        assert_eq!(r("XAUUSD").as_deref(), Some("GC=F"));
        assert_eq!(r("xau/usd").as_deref(), Some("GC=F"));
        assert_eq!(r("XAU").as_deref(), Some("GC=F"));
        assert_eq!(r("XAG").as_deref(), Some("SI=F"));
        assert_eq!(r("XPTUSD").as_deref(), Some("PL=F"));
        assert_eq!(r("GC=F").as_deref(), Some("GC=F"));
        assert_eq!(r("dx-y.nyb").as_deref(), Some("DX-Y.NYB"));
    }

    #[test]
    fn leaves_everything_else_alone() {
        // Stock tickers, coins, and words that merely look like pairs.
        for s in ["AAPL", "EUR", "USD", "GOLD", "BTC", "BTC-USD", "USDUSD", "ABCDEF", "EURUSDX", "", "EUR/", "12/34"] {
            assert_eq!(resolve(s), None, "{s}");
        }
        // Not a pair, however it is spelled.
        assert_eq!(resolve("FOO=X"), None);
        assert_eq!(resolve("ZZZ=F"), None);
    }

    #[test]
    fn every_listed_symbol_is_itself_resolvable() {
        for i in ALL {
            assert_eq!(resolve(i.symbol).as_deref(), Some(i.symbol), "{}", i.symbol);
            assert!(is_fx(i.symbol), "{}", i.symbol);
        }
    }

    #[test]
    fn decimals_fit_the_market() {
        assert_eq!(digits("EURUSD=X", 1.0791), Some(4));
        assert_eq!(digits("USDTRY=X", 50.845), Some(3));
        assert_eq!(digits("USDJPY=X", 161.37), Some(2));
        assert_eq!(digits("GC=F", 3743.7), Some(2));
        assert_eq!(digits("SI=F", 43.682), Some(3));
        assert_eq!(digits("AAPL", 231.4), None);
    }

    #[test]
    fn search_finds_by_name_symbol_and_alias() {
        let top = |q: &str| search(q, 3).first().map(|i| i.symbol);
        assert_eq!(top("gold"), Some("GC=F"));
        assert_eq!(top("silver"), Some("SI=F"));
        assert_eq!(top("eurusd"), Some("EURUSD=X"));
        assert_eq!(top("yen"), Some("USDJPY=X"));
        assert_eq!(top("xau"), Some("GC=F"));
        assert_eq!(top("dram"), Some("USDAMD=X"));
        assert!(search("", 5).is_empty());
        assert!(search("zzzzqq", 5).is_empty());
    }

    #[test]
    fn describes_and_names() {
        assert_eq!(name("GC=F"), Some("Gold"));
        assert_eq!(kind("SI=F"), Some(Kind::Metal));
        assert_eq!(kind("EURUSD=X"), Some(Kind::Currency));
        assert_eq!(kind("AAPL"), None);
    }
}
