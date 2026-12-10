//! The command bar language.
//!
//! Every action in Sontara can be typed as a plain-word command
//! (`chart AAPL 1y`) or as a short alias (`gp AAPL 1y`). Typing a bare
//! ticker (`AAPL`) opens it. Unknown commands get a "did you mean" hint
//! instead of a silent failure.

pub use sontara_core::range::Range;

/// Portfolio record-keeping (Sontara never places trades).
#[derive(Debug, Clone, PartialEq)]
pub enum Hold {
    Show,
    /// Shares bought, at a price (or the current price if none is given).
    Add {
        symbol: String,
        shares: f64,
        price: Option<f64>,
    },
    /// Shares sold (all if none given), at a price (or the current one).
    Sell {
        symbol: String,
        shares: Option<f64>,
        price: Option<f64>,
    },
    Remove(String),
}

/// A parsed command, ready for the app to act on.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Open(String),
    Chart(String, Range),
    News(Option<String>),
    /// One or more tickers onto the watchlist, or off it.
    WatchAdd(Vec<String>),
    WatchRemove(Vec<String>),
    Compare(Vec<String>),
    Crypto(String),
    Movers,
    /// The order book and live trades, for a ticker or the open one, and
    /// for crypto where they come from (one exchange, all, or a price
    /// comparison across exchanges).
    Book(Option<String>, Option<crate::app::BookView>),
    Theme(String),
    /// Animations on or off.
    Motion(bool),
    /// "candles" or "line"; checked by the app.
    View(String),
    /// Toggle an overlay ("box", "ma", "bb"), or "off" to clear them all.
    Study(String),
    /// Tabs inside Sontara: open, switch, close, bring back.
    Tab(TabCmd),
    CloseTab,
    Reopen,
    /// Move a panel (or this tab) to its own terminal window: what to
    /// show (a panel name or "dashboard") and the ticker.
    Window(Option<String>, Option<String>),
    /// Show every panel in this tab again.
    Dashboard,
    /// The supply chain map for a company (or the open one), and whether
    /// to show it as a tree.
    Supply(Option<String>, Option<bool>),
    /// Sales, profits and plans for a company (or the open one).
    Company(Option<String>, Option<crate::app::CompanyPage>),
    /// Oil stocks and reserves on a map, at a scope (Europe, reserves,
    /// stocks or in the ground).
    Oil(Option<crate::oil::Scope>),
    /// Growth, prices, jobs and more by country (World Bank, Eurostat,
    /// Armstat); oil is its energy page.
    Macro(Option<crate::econ::Page>),
    /// Stock trades by members of Congress: a page, or one stock's trades.
    Congress(Option<crate::congress::Page>, Option<String>),
    Hold(Hold),
    /// The email sent to the SEC when reading filings.
    SecContact(String),
    /// Kimi: the chat tab (and what to do in it).
    Kimi(crate::chat_view::Kimi),
    Keys,
    Help,
    Quit,
}

/// `tab`, `tab news TSLA`, `tab next`, `tab 3`.
#[derive(Debug, Clone, PartialEq)]
pub enum TabCmd {
    /// A new tab: one panel (None: the dashboard) and a ticker (None:
    /// the one open now).
    New(Option<crate::app::Panel>, Option<String>),
    Next,
    Prev,
    /// Go to a tab by its number, counting from 1.
    Go(usize),
}

/// One row of the command reference: used for autocomplete, the help
/// overlay and "did you mean" suggestions, so they never drift apart.
pub struct Spec {
    pub name: &'static str,
    pub alias: &'static str,
    pub usage: &'static str,
    pub about: &'static str,
}

pub const SPECS: &[Spec] = &[
    Spec { name: "chart", alias: "gp", usage: "chart AAPL 1y", about: "Price chart (1d 5d 1m 6m 1y 5y)" },
    Spec { name: "news", alias: "n", usage: "news TSLA", about: "Headlines for a ticker, or the market" },
    Spec {
        name: "watch",
        alias: "w",
        usage: "watch add NVDA AMD TSM",
        about: "Add tickers to the watchlist, or remove them (watch rm); + NVDA works too",
    },
    Spec {
        name: "hold",
        alias: "pf",
        usage: "hold add AAPL 10 @ 180",
        about: "Record holdings: hold add, hold sell AAPL 5 @ 200, hold rm AAPL",
    },
    Spec { name: "compare", alias: "cmp", usage: "compare AAPL MSFT", about: "Overlay two or more charts" },
    Spec { name: "crypto", alias: "c", usage: "crypto BTC", about: "Open a crypto pair" },
    Spec { name: "movers", alias: "mov", usage: "movers", about: "Top gainers and losers" },
    Spec {
        name: "book",
        alias: "ob",
        usage: "book BTC kraken",
        about: "Live order book and trades; for crypto add an exchange, all (combined) or auto",
    },
    Spec {
        name: "exchanges",
        alias: "ex",
        usage: "exchanges BTC",
        about: "A coin's price on every exchange side by side",
    },
    Spec { name: "view", alias: "v", usage: "view line", about: "Chart as candles or a line" },
    Spec {
        name: "study",
        alias: "st",
        usage: "study bb",
        about: "Toggle box (Darvas + projected boxes), ma, bb, sr (support/resistance), fib, cloud (Ichimoku), trend (channel), cone (expected range), graham, or off",
    },
    Spec {
        name: "supply",
        alias: "sc",
        usage: "supply NVDA",
        about: "Who a company depends on and who depends on it (add tree for the full chain)",
    },
    Spec {
        name: "company",
        alias: "co",
        usage: "company NVDA",
        about: "Sales, profit, cash, buybacks, valuation, analysts and insiders (add cash or market for a page)",
    },
    Spec {
        name: "macro",
        alias: "eco",
        usage: "macro inflation",
        about: "How economies do: growth, inflation, jobs, income, debt, balance, europe, armenia, energy (oil)",
    },
    Spec {
        name: "congress",
        alias: "cong",
        usage: "congress NVDA",
        about: "Stocks members of Congress trade (add stocks or people for a ranking, or a ticker for its trades)",
    },
    Spec {
        name: "oil",
        alias: "spr",
        usage: "oil stocks",
        about: "Oil on a map with tanks and flags: europe, reserves, stocks or ground (oil in the ground)",
    },
    Spec {
        name: "tab",
        alias: "",
        usage: "tab news TSLA",
        about: "New tab: a ticker, a panel, or both (tab next, tab 2 switch)",
    },
    Spec { name: "close", alias: "", usage: "close", about: "Close this tab (Ctrl+W)" },
    Spec { name: "reopen", alias: "", usage: "reopen", about: "Bring back the last closed tab" },
    Spec { name: "dashboard", alias: "home", usage: "dashboard", about: "Show every panel in this tab" },
    Spec {
        name: "window",
        alias: "pop",
        usage: "window news",
        about: "Move this tab, or open a panel, in its own terminal window",
    },
    Spec {
        name: "sec",
        alias: "",
        usage: "sec you@example.com",
        about: "Your email for SEC filing requests (the SEC asks)",
    },
    Spec { name: "theme", alias: "", usage: "theme dark", about: "Switch colour theme (dark, light)" },
    Spec { name: "motion", alias: "", usage: "motion off", about: "Turn animations on or off" },
    Spec {
        name: "kimi",
        alias: "ai",
        usage: "kimi what moved NVDA today?",
        about: "Chat with Kimi: it reads charts, news and data, searches the web and shows widgets (kimi forecast, kimi new, kimi settings, kimi off, kimi key tvly-…)",
    },
    Spec { name: "keys", alias: "", usage: "keys", about: "Add or update API keys" },
    Spec { name: "help", alias: "?", usage: "help", about: "Show every command and key" },
    Spec { name: "quit", alias: "q", usage: "quit", about: "Leave Sontara" },
];

/// Why a line could not be run, written for the person, not the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError(pub String);

/// `book`, `book ETH`, `book ETH okx`, `book all`, `book SOL compare`.
fn parse_book(args: &[&str], mut view: Option<crate::app::BookView>) -> Result<Command, ParseError> {
    use crate::app::BookView;
    let mut ticker = None;
    for w in args {
        let pick = match w.to_ascii_lowercase().as_str() {
            "all" | "combined" | "merged" | "every" => Some(BookView::All),
            "auto" | "default" => Some(BookView::Auto),
            "compare" | "prices" | "exchanges" | "vs" => Some(BookView::Compare),
            _ => crate::data::venues::find(w).map(BookView::One),
        };
        match pick {
            Some(v) => view = Some(v),
            None if ticker.is_none() => ticker = Some(w.to_ascii_uppercase()),
            None => {
                return Err(ParseError(format!(
                    "Unknown exchange \"{w}\". Try binance, coinbase, kraken, okx, bybit, kucoin, gate, bitget, crypto.com, mexc or all."
                )));
            }
        }
    }
    Ok(Command::Book(ticker, view))
}

pub fn parse(line: &str) -> Result<Command, ParseError> {
    // `+ NVDA AMD` adds to the watchlist, `- NVDA` takes off it.
    let t = line.trim_start();
    if let Some(rest) = t.strip_prefix('+') {
        return parse(&format!("watch add {rest}"));
    }
    if let Some(rest) = t.strip_prefix('-') {
        return parse(&format!("watch rm {rest}"));
    }
    let words: Vec<&str> = line.split_whitespace().collect();
    let Some((&first, args)) = words.split_first() else {
        return Err(ParseError("Type a ticker like AAPL, or a command. Press ? for help.".into()));
    };
    let mut head = first.to_ascii_lowercase();
    // Other words people reach for.
    if matches!(head.as_str(), "analyst" | "chat") {
        head = "kimi".into();
    }
    if matches!(head.as_str(), "fin" | "financials" | "sales" | "revenue" | "fa" | "earnings") {
        head = "company".into();
    }
    let spec = SPECS.iter().find(|s| s.name == head || (!s.alias.is_empty() && s.alias == head));

    let need_ticker = |usage: &str| -> Result<String, ParseError> {
        args.first()
            .map(|t| t.to_ascii_uppercase())
            .ok_or_else(|| ParseError(format!("Which ticker? For example: {usage}")))
    };

    match spec.map(|s| s.name) {
        Some("chart") => {
            let t = need_ticker("chart AAPL 1y")?;
            let range = match args.get(1) {
                None => Range::Year1,
                Some(r) => Range::parse(r)
                    .ok_or_else(|| ParseError(format!("Unknown range \"{r}\". Use 1d, 5d, 1m, 6m, 1y or 5y.")))?,
            };
            Ok(Command::Chart(t, range))
        }
        Some("hold") => parse_hold(args).map(Command::Hold),
        Some("news") => Ok(Command::News(args.first().map(|t| t.to_ascii_uppercase()))),
        Some("watch") => {
            let help = || ParseError("Try: watch add NVDA AMD, or watch rm NVDA".into());
            let (verb, rest) = args.split_first().ok_or_else(help)?;
            let (remove, rest) = match verb.to_ascii_lowercase().as_str() {
                "add" | "+" => (false, rest),
                "rm" | "remove" | "del" | "-" => (true, rest),
                // `watch NVDA AMD`: add them.
                _ => (false, args),
            };
            let list = ticker_list(rest)?;
            if list.is_empty() {
                return Err(help());
            }
            Ok(if remove { Command::WatchRemove(list) } else { Command::WatchAdd(list) })
        }
        Some("compare") if args.len() >= 2 => {
            Ok(Command::Compare(args.iter().map(|t| t.to_ascii_uppercase()).collect()))
        }
        Some("compare") => Err(ParseError("Compare needs two tickers: compare AAPL MSFT".into())),
        Some("crypto") => Ok(Command::Crypto(need_ticker("crypto BTC")?)),
        Some("movers") => Ok(Command::Movers),
        Some("book") => parse_book(args, None),
        Some("exchanges") => parse_book(args, Some(crate::app::BookView::Compare)),
        Some("theme") => {
            Ok(Command::Theme(args.first().map(|s| s.to_ascii_lowercase()).unwrap_or_else(|| "dark".into())))
        }
        Some("motion") => match args.first().map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("on" | "yes" | "1") => Ok(Command::Motion(true)),
            Some("off" | "no" | "0") => Ok(Command::Motion(false)),
            _ => Err(ParseError("Try: motion on, or motion off".into())),
        },
        Some("view") => match args.first() {
            Some(v) => Ok(Command::View(v.to_ascii_lowercase())),
            None => Err(ParseError("Try: view candles, or view line".into())),
        },
        Some("study") => match args.first() {
            Some(v) => Ok(Command::Study(v.to_ascii_lowercase())),
            None => Err(ParseError("Try: study box, ma, bb, sr, fib, cloud, trend, cone, graham, or off".into())),
        },
        Some("supply") => {
            let mut tree = None;
            let mut words = Vec::new();
            for w in args {
                match w.to_ascii_lowercase().as_str() {
                    "tree" | "chain" => tree = Some(true),
                    "map" => tree = Some(false),
                    _ => words.push(*w),
                }
            }
            // Names can have spaces: supply sk hynix.
            let query = (!words.is_empty()).then(|| words.join(" "));
            Ok(Command::Supply(query, tree))
        }
        Some("company") => {
            // `company NVDA cash` opens a page; the page word can come alone too.
            let mut ticker = None;
            let mut page = None;
            for w in args {
                match crate::app::CompanyPage::parse(w) {
                    Some(p) if page.is_none() => page = Some(p),
                    _ => ticker = ticker.or(Some(w.to_ascii_uppercase())),
                }
            }
            Ok(Command::Company(ticker, page))
        }
        Some("macro") => match args.first() {
            None => Ok(Command::Macro(None)),
            Some(w) => crate::econ::Page::parse(w).map(|p| Command::Macro(Some(p))).ok_or_else(|| {
                ParseError(format!(
                    "Unknown page \"{w}\". Try: macro growth, inflation, jobs, income, debt, balance, europe, armenia or energy"
                ))
            }),
        },
        Some("congress") => {
            let mut page = None;
            let mut ticker = None;
            for w in args {
                match crate::congress::Page::parse(w) {
                    Some(p) => page = Some(p),
                    None => ticker = Some(w.to_ascii_uppercase()),
                }
            }
            Ok(Command::Congress(page.or(ticker.as_ref().map(|_| crate::congress::Page::Trades)), ticker))
        }
        Some("oil") => match args.first() {
            None => Ok(Command::Oil(None)),
            Some(w) => crate::oil::Scope::parse(w).map(|s| Command::Oil(Some(s))).ok_or_else(|| {
                ParseError(format!("Unknown map \"{w}\". Try: oil europe, oil reserves, oil stocks or oil ground"))
            }),
        },
        Some("tab") => parse_tab(args).map(Command::Tab),
        Some("close") => Ok(Command::CloseTab),
        Some("reopen") => Ok(Command::Reopen),
        Some("dashboard") => Ok(Command::Dashboard),
        Some("window") => {
            let what = args.first().map(|s| s.to_ascii_lowercase());
            Ok(Command::Window(what, args.get(1).map(|t| t.to_ascii_uppercase())))
        }
        Some("sec") => match args.first() {
            Some(e) => Ok(Command::SecContact(e.to_string())),
            None => Err(ParseError("Try: sec you@example.com (the SEC asks programs to say who is asking)".into())),
        },
        Some("kimi") => {
            use crate::chat_view::Kimi;
            let rest = line.trim_start().split_once(char::is_whitespace).map_or("", |(_, r)| r.trim());
            let word = rest.to_ascii_lowercase();
            Ok(Command::Kimi(match word.as_str() {
                "" => Kimi::Open,
                "new" | "reset" | "clear" => Kimi::New,
                "settings" | "setup" | "config" => Kimi::Settings,
                "off" | "hide" => Kimi::Off,
                "forecast" | "predict" | "run" => Kimi::Ask(
                    "Read the chart on screen with its news and theories, then forecast the next candles and show the forecast."
                        .into(),
                ),
                _ if word.starts_with("key") => match args.get(1) {
                    Some(k) => Kimi::Key(k.to_string()),
                    None => {
                        return Err(ParseError(
                            "Try: kimi key tvly-… (a free key from tavily.com lets Kimi search the web)".into(),
                        ));
                    }
                },
                _ => Kimi::Ask(rest.to_string()),
            }))
        }
        Some("keys") => Ok(Command::Keys),
        Some("help") => Ok(Command::Help),
        Some("quit") => Ok(Command::Quit),
        _ if args.is_empty() && looks_like_ticker(first) => Ok(Command::Open(first.to_ascii_uppercase())),
        _ => Err(match closest(&head) {
            Some(s) => ParseError(format!("Unknown command \"{first}\". Did you mean \"{}\"?", s.name)),
            None => ParseError(format!("Unknown command \"{first}\". Press ? to see every command.")),
        }),
    }
}

fn parse_tab(args: &[&str]) -> Result<TabCmd, ParseError> {
    use crate::app::Panel;
    let Some(first) = args.first() else { return Ok(TabCmd::New(None, None)) };
    let word = first.to_ascii_lowercase();
    let ticker = |i: usize| args.get(i).map(|t| t.to_ascii_uppercase());
    match word.as_str() {
        "next" | "n" | ">" => Ok(TabCmd::Next),
        "prev" | "previous" | "p" | "<" => Ok(TabCmd::Prev),
        "new" | "dashboard" | "home" | "all" => Ok(TabCmd::New(None, ticker(1))),
        w if w.chars().all(|c| c.is_ascii_digit()) => match w.parse::<usize>() {
            Ok(n) if n >= 1 => Ok(TabCmd::Go(n)),
            _ => Err(ParseError("Tabs count from 1: tab 1, tab 2...".into())),
        },
        w => match Panel::parse(w) {
            Some(p) => Ok(TabCmd::New(Some(p), ticker(1))),
            None if looks_like_ticker(first) => Ok(TabCmd::New(None, ticker(0))),
            None => Err(ParseError(format!(
                "\"{first}\" isn't a ticker or a panel. Try: tab TSLA, tab news, or tab news TSLA"
            ))),
        },
    }
}

/// `add AAPL 10 @ 180`, `add AAPL 10 180`, `add AAPL 10`, `sell AAPL 5 @ 200`,
/// `sell AAPL all`, `rm AAPL`, or nothing (show the panel).
fn parse_hold(args: &[&str]) -> Result<Hold, ParseError> {
    let help = || ParseError("Try: hold add AAPL 10 @ 180, hold sell AAPL 5 @ 200, or hold rm AAPL".into());
    let Some((verb, rest)) = args.split_first() else { return Ok(Hold::Show) };
    let rest: Vec<&str> = rest.iter().copied().filter(|w| *w != "@" && *w != "at").collect();
    let num = |s: &str| -> Result<f64, ParseError> {
        s.trim_start_matches(['$', '@'])
            .replace(',', "")
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n > 0.0)
            .ok_or_else(|| ParseError(format!("\"{s}\" isn't a number above zero.")))
    };
    let symbol = rest.first().map(|t| t.to_ascii_uppercase()).ok_or_else(help)?;
    let price = rest.get(2).map(|p| num(p)).transpose()?;
    match verb.to_ascii_lowercase().as_str() {
        "add" | "buy" | "+" => {
            let shares = num(rest.get(1).ok_or_else(help)?)?;
            Ok(Hold::Add { symbol, shares, price })
        }
        "sell" | "sold" | "-" => {
            let shares = match rest.get(1) {
                None => None,
                Some(w) if w.eq_ignore_ascii_case("all") => None,
                Some(w) => Some(num(w)?),
            };
            Ok(Hold::Sell { symbol, shares, price })
        }
        "rm" | "remove" | "del" => Ok(Hold::Remove(symbol)),
        _ => Err(help()),
    }
}

/// Tickers written with spaces or commas between them (`NVDA, amd tsm`),
/// upper-cased, each once.
pub fn ticker_list(words: &[&str]) -> Result<Vec<String>, ParseError> {
    let mut out: Vec<String> = Vec::new();
    for w in words.iter().flat_map(|w| w.split(',')).map(str::trim).filter(|w| !w.is_empty()) {
        if !looks_like_ticker(w) {
            return Err(ParseError(format!("\"{w}\" doesn't look like a ticker.")));
        }
        let t = w.to_ascii_uppercase();
        if !out.contains(&t) {
            out.push(t);
        }
    }
    Ok(out)
}

/// Is every word a ticker, with at least two of them (`NVDA AMD TSM`)?
pub fn several_tickers(line: &str) -> Option<Vec<String>> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let list = ticker_list(&words).ok()?;
    (list.len() >= 2 && words.iter().all(|w| SPECS.iter().all(|s| !s.name.eq_ignore_ascii_case(w.trim_matches(',')))))
        .then_some(list)
}

pub fn looks_like_ticker(s: &str) -> bool {
    (1..=10).contains(&s.len())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '/')
        && s.chars().any(|c| c.is_ascii_alphabetic())
}

/// The command name closest to a typo, if it is close enough to be a guess.
fn closest(word: &str) -> Option<&'static Spec> {
    SPECS.iter().map(|s| (s, distance(word, s.name))).filter(|(_, d)| *d <= 2).min_by_key(|(_, d)| *d).map(|(s, _)| s)
}

/// Levenshtein edit distance, small and allocation-light.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            let cost = usize::from(ca != *cb);
            cur.push((prev[j] + cost).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_holdings() {
        let add = |s: &str| parse(s).unwrap();
        let want = Command::Hold(Hold::Add { symbol: "AAPL".into(), shares: 10.0, price: Some(180.0) });
        assert_eq!(add("hold add aapl 10 @ 180"), want);
        assert_eq!(add("pf add AAPL 10 $180"), want);
        assert_eq!(
            add("hold add AAPL 10"),
            Command::Hold(Hold::Add { symbol: "AAPL".into(), shares: 10.0, price: None })
        );
        assert_eq!(
            add("hold sell AAPL all"),
            Command::Hold(Hold::Sell { symbol: "AAPL".into(), shares: None, price: None })
        );
        assert_eq!(
            add("hold sell AAPL 2.5 at 200"),
            Command::Hold(Hold::Sell { symbol: "AAPL".into(), shares: Some(2.5), price: Some(200.0) })
        );
        assert_eq!(add("hold rm AAPL"), Command::Hold(Hold::Remove("AAPL".into())));
        assert_eq!(add("hold"), Command::Hold(Hold::Show));
        assert!(parse("hold add AAPL -3").is_err());
        assert!(parse("hold add AAPL").is_err());
    }

    #[test]
    fn bare_ticker_opens_it() {
        assert_eq!(parse("aapl"), Ok(Command::Open("AAPL".into())));
        assert_eq!(parse("BRK.B"), Ok(Command::Open("BRK.B".into())));
    }

    #[test]
    fn aliases_work_like_names() {
        assert_eq!(parse("gp msft 5d"), Ok(Command::Chart("MSFT".into(), Range::Day5)));
        assert_eq!(parse("chart msft"), Ok(Command::Chart("MSFT".into(), Range::Year1)));
        assert_eq!(parse("n"), Ok(Command::News(None)));
        assert_eq!(parse("ob eth"), Ok(Command::Book(Some("ETH".into()), None)));
        use crate::app::BookView;
        use crate::data::Source;
        assert_eq!(parse("book eth okx"), Ok(Command::Book(Some("ETH".into()), Some(BookView::One(Source::Okx)))));
        assert_eq!(parse("book Gate.io"), Ok(Command::Book(None, Some(BookView::One(Source::Gate)))));
        assert_eq!(parse("book sol all"), Ok(Command::Book(Some("SOL".into()), Some(BookView::All))));
        assert_eq!(parse("ex btc"), Ok(Command::Book(Some("BTC".into()), Some(BookView::Compare))));
        assert!(parse("book btc nyse").is_err());
    }

    #[test]
    fn watch_add_and_remove() {
        assert_eq!(parse("watch add nvda"), Ok(Command::WatchAdd(vec!["NVDA".into()])));
        assert_eq!(parse("w rm nvda"), Ok(Command::WatchRemove(vec!["NVDA".into()])));
        assert!(parse("watch").is_err());
        let three = vec!["NVDA".to_string(), "AMD".into(), "TSM".into()];
        assert_eq!(parse("watch add nvda, amd tsm amd"), Ok(Command::WatchAdd(three.clone())));
        assert_eq!(parse("watch nvda amd tsm"), Ok(Command::WatchAdd(three.clone())));
        assert_eq!(parse("+ nvda amd tsm"), Ok(Command::WatchAdd(three.clone())));
        assert_eq!(parse("-nvda"), Ok(Command::WatchRemove(vec!["NVDA".into()])));
        assert!(parse("watch add n@pe").is_err());
        assert_eq!(several_tickers("nvda amd tsm"), Some(three));
        assert_eq!(several_tickers("nvda"), None);
        assert_eq!(several_tickers("news tsla"), None);
    }

    #[test]
    fn supply_takes_names_and_a_view() {
        assert_eq!(parse("supply"), Ok(Command::Supply(None, None)));
        assert_eq!(parse("sc nvda tree"), Ok(Command::Supply(Some("nvda".into()), Some(true))));
        assert_eq!(parse("supply sk hynix"), Ok(Command::Supply(Some("sk hynix".into()), None)));
        assert_eq!(parse("sec me@example.com"), Ok(Command::SecContact("me@example.com".into())));
        assert!(parse("sec").is_err());
    }

    #[test]
    fn tab_commands() {
        use crate::app::Panel;
        assert_eq!(parse("tab"), Ok(Command::Tab(TabCmd::New(None, None))));
        assert_eq!(parse("tab tsla"), Ok(Command::Tab(TabCmd::New(None, Some("TSLA".into())))));
        assert_eq!(parse("tab news tsla"), Ok(Command::Tab(TabCmd::New(Some(Panel::News), Some("TSLA".into())))));
        assert_eq!(parse("tab 3"), Ok(Command::Tab(TabCmd::Go(3))));
        assert_eq!(parse("tab next"), Ok(Command::Tab(TabCmd::Next)));
        assert_eq!(parse("pop news"), Ok(Command::Window(Some("news".into()), None)));
        assert_eq!(parse("close"), Ok(Command::CloseTab));
        assert!(parse("tab 0").is_err());
    }

    #[test]
    fn typos_get_a_suggestion() {
        let err = parse("nws aapl").unwrap_err();
        assert!(err.0.contains("Did you mean \"news\""), "{}", err.0);
    }

    #[test]
    fn bad_range_explains_itself() {
        assert!(parse("chart AAPL 3w").unwrap_err().0.contains("1d, 5d"));
    }
}
