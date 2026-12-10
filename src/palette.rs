//! The command palette (Ctrl+K, or just start typing), and the small
//! right-click menus.
//!
//! One searchable list of everything, in categories: tickers (with their
//! logos), views, tabs, chart settings, the watchlist, crypto, energy and
//! settings. Enter runs the highlighted row; if nothing matches, what was
//! typed runs as a command.
//!
//! Shortcuts inside it:
//! - Several tickers at once (`NVDA AMD TSM`) offer to add them all to the
//!   watchlist, or open each one in a new tab.
//! - `+ NVDA AMD` adds to the watchlist, `- NVDA` removes, `>` lists only
//!   commands and actions, `@` only tabs.
//! - Ctrl+S puts the highlighted ticker on the watchlist (or takes it off)
//!   without closing the palette; → lists everything you can do with it.
//! - Shift+Tab (or a click) picks a category.

use crate::app::{App, Badge, Panel, View, join_and};
use crate::command::{self, Command};
use crate::data::{crypto, venues};
use crate::studies::Study;
use crate::tabs::{TabAct, short_name};

/// What a row does when chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Runs a command line, exactly as if it was typed.
    Line(String),
    /// Runs several command lines, one after another.
    Lines(Vec<String>),
    /// Shows tab `n`.
    Goto(usize),
    Tab(TabAct, usize),
    /// Switches this tab to a view (F1 to F6).
    View(View),
    /// Lists what can be done with a ticker (→).
    Actions(String),
}

/// The categories along the top of the palette. Each row belongs to one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cat {
    All,
    Tickers,
    Views,
    Tabs,
    Chart,
    Watchlist,
    Crypto,
    Energy,
    Settings,
}

impl Cat {
    pub const ALL: [Cat; 9] = [
        Cat::All,
        Cat::Tickers,
        Cat::Views,
        Cat::Tabs,
        Cat::Chart,
        Cat::Watchlist,
        Cat::Crypto,
        Cat::Energy,
        Cat::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Cat::All => "All",
            Cat::Tickers => "Tickers",
            Cat::Views => "Views",
            Cat::Tabs => "Tabs",
            Cat::Chart => "Chart",
            Cat::Watchlist => "Watchlist",
            Cat::Crypto => "Crypto",
            Cat::Energy => "Energy",
            Cat::Settings => "Settings",
        }
    }

    /// The next category (Shift+Tab), or the one before.
    pub fn step(self, by: isize) -> Cat {
        let i = Cat::ALL.iter().position(|c| *c == self).unwrap_or(0) as isize;
        let n = Cat::ALL.len() as isize;
        Cat::ALL[(i + by).rem_euclid(n) as usize]
    }
}

/// A row's picture. Drawn from the Nerd Font symbols where the terminal
/// has them (WezTerm always does), else from plain Unicode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Search,
    Open,
    Star,
    Unstar,
    Plus,
    Close,
    Reopen,
    Next,
    Prev,
    PopOut,
    Duplicate,
    Dashboard,
    Chart,
    Line,
    Study,
    Range,
    Company,
    Oil,
    Kimi,
    Coin,
    Supply,
    News,
    Book,
    Compare,
    Watchlist,
    Movers,
    Portfolio,
    Theme,
    Motion,
    Keys,
    Mail,
    Help,
    Quit,
    Command,
    Tab,
    More,
}

impl Icon {
    pub fn glyph(self, nerd: bool) -> &'static str {
        // Font Awesome code points, which every Nerd Font carries.
        let (nf, plain) = match self {
            Icon::Search => ("\u{f002}", "⌕"),
            Icon::Open => ("\u{f061}", "↗"),
            Icon::Star => ("\u{f005}", "★"),
            Icon::Unstar => ("\u{f006}", "☆"),
            Icon::Plus => ("\u{f067}", "+"),
            Icon::Close => ("\u{f00d}", "×"),
            Icon::Reopen => ("\u{f0e2}", "↺"),
            Icon::Next => ("\u{f054}", "→"),
            Icon::Prev => ("\u{f053}", "←"),
            Icon::PopOut => ("\u{f08e}", "⧉"),
            Icon::Duplicate => ("\u{f0c5}", "⧉"),
            Icon::Dashboard => ("\u{f009}", "▦"),
            Icon::Chart => ("\u{f201}", "◫"),
            Icon::Line => ("\u{f201}", "∿"),
            Icon::Study => ("\u{f080}", "◫"),
            Icon::Range => ("\u{f017}", "◷"),
            Icon::Company => ("\u{f1ad}", "▥"),
            Icon::Oil => ("\u{f043}", "◒"),
            Icon::Kimi => ("\u{f075}", "◖"),
            Icon::Coin => ("\u{f15a}", "₿"),
            Icon::Supply => ("\u{f0e8}", "⛓"),
            Icon::News => ("\u{f1ea}", "▤"),
            Icon::Book => ("\u{f0ca}", "≡"),
            Icon::Compare => ("\u{f0ec}", "⇄"),
            Icon::Watchlist => ("\u{f03a}", "☰"),
            Icon::Movers => ("\u{f0e7}", "↕"),
            Icon::Portfolio => ("\u{f0b1}", "▣"),
            Icon::Theme => ("\u{f042}", "◐"),
            Icon::Motion => ("\u{f0d0}", "≈"),
            Icon::Keys => ("\u{f084}", "⚿"),
            Icon::Mail => ("\u{f0e0}", "✉"),
            Icon::Help => ("\u{f059}", "?"),
            Icon::Quit => ("\u{f011}", "⏻"),
            Icon::Command => ("\u{f120}", "›"),
            Icon::Tab => ("\u{f2d0}", "▢"),
            Icon::More => ("\u{f141}", "…"),
        };
        if nerd { nf } else { plain }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The heading it sits under ("Tickers", "Views").
    pub group: &'static str,
    pub cat: Cat,
    pub icon: Icon,
    /// A ticker row: its logo stands in for the icon, and Ctrl+S and →
    /// work on it.
    pub symbol: Option<String>,
    pub label: String,
    /// Quieter text after the label: a company's name, what a row does.
    pub caption: String,
    /// Grey text on the right: a price or a short note.
    pub hint: String,
    /// A key that does the same thing, shown as a key cap (F2, Ctrl+T).
    pub key: String,
    /// Extra words it can be found by.
    pub keywords: String,
    pub action: Action,
    /// What Tab puts in the search box.
    pub fill: Option<String>,
    /// Shift+Enter (or Alt+Enter): the same thing in a new tab.
    pub new_tab: Option<String>,
    /// Coloured green or red (a price change in the hint).
    pub change: Option<f64>,
    /// For tickers: is it on the watchlist?
    pub starred: Option<bool>,
}

impl Item {
    fn new(group: &'static str, cat: Cat, icon: Icon, label: impl Into<String>, action: Action) -> Self {
        Self {
            group,
            cat,
            icon,
            symbol: None,
            label: label.into(),
            caption: String::new(),
            hint: String::new(),
            key: String::new(),
            keywords: String::new(),
            action,
            fill: None,
            new_tab: None,
            change: None,
            starred: None,
        }
    }

    fn line(group: &'static str, cat: Cat, icon: Icon, label: impl Into<String>, line: impl Into<String>) -> Self {
        Self::new(group, cat, icon, label, Action::Line(line.into()))
    }

    fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = h.into();
        self
    }

    fn key(mut self, k: impl Into<String>) -> Self {
        self.key = k.into();
        self
    }

    fn caption(mut self, c: impl Into<String>) -> Self {
        self.caption = c.into();
        self
    }

    fn keys(mut self, k: impl Into<String>) -> Self {
        self.keywords = k.into();
        self
    }

    fn fill(mut self, f: impl Into<String>) -> Self {
        self.fill = Some(f.into());
        self
    }
}

/// A ticker row: logo, symbol, name, star, price and change.
fn ticker_item(app: &App, group: &'static str, s: &str) -> Item {
    let p = app.price(s);
    let name = crate::names::name(s).unwrap_or("");
    let mut it = Item::line(group, Cat::Tickers, Icon::Open, s, s).caption(name).keys(format!("{s} {name}"));
    it.symbol = Some(s.to_string());
    if p.badge != Badge::Sample {
        it.hint = format!("{} {:+.2}%", fmt(p.price), p.change_pct);
        it.change = Some(p.change_pct);
    }
    it.starred = Some(app.config.watchlist.iter().any(|w| w == s));
    it.new_tab = Some(format!("tab {s}"));
    it
}

/// What the palette is showing: everything, one category, or the actions
/// for one ticker.
pub struct Query<'a> {
    pub input: &'a str,
    pub cat: Cat,
    /// The ticker whose actions are listed (after → on it).
    pub sub: Option<&'a str>,
}

/// Every row for what's typed, best first within each group. Groups keep
/// their order: top match, recent, tickers, views, tabs, chart, watchlist,
/// crypto, energy, panels, settings, commands.
pub fn items(app: &App, input: &str) -> Vec<Item> {
    list(app, &Query { input, cat: app.palette_cat, sub: app.palette_sub.as_deref() })
}

pub fn list(app: &App, q: &Query) -> Vec<Item> {
    if let Some(sym) = q.sub {
        return ranked(ticker_actions(app, sym), q.input.trim());
    }
    // Prefixes pick what to search: `>` commands, `@` tabs, `+`/`-` the watchlist.
    let raw = q.input.trim();
    let (text, cat, only_commands) = match raw.chars().next() {
        Some('>') => (raw[1..].trim(), q.cat, true),
        Some('@') => (raw[1..].trim(), Cat::Tabs, false),
        Some('+' | '-') => (raw, Cat::Watchlist, false),
        _ => (raw, q.cat, false),
    };
    let mut out = Vec::new();
    if !text.is_empty() && !only_commands {
        out.extend(top_match(app, text));
    }
    let mut groups = Vec::new();
    if !only_commands {
        if text.is_empty() {
            groups.push(recent(app));
        }
        groups.push(tickers(app, text, cat));
        groups.push(views(app));
    }
    groups.extend([
        tabs(app),
        chart(app),
        watchlist(app, raw),
        crypto_rows(app, text, cat),
        energy(),
        congress(),
        panels(app),
        settings(app),
    ]);
    // The command list is long and the help screen has it; show it once
    // something is typed.
    if !text.is_empty() || only_commands {
        groups.push(commands());
    }
    for g in groups {
        let g: Vec<Item> = g.into_iter().filter(|it| cat == Cat::All || it.cat == cat).collect();
        // `+ NVDA`: the typed tickers are the search, not the watchlist rows' words.
        let search = if matches!(raw.chars().next(), Some('+' | '-')) { "" } else { text };
        out.extend(ranked(g, search));
    }
    if cat != Cat::All {
        out.retain(|it| it.group == "Top match" || it.cat == cat);
    }
    // A typed ticker shouldn't show twice (top match and the watchlist).
    if let Some(Item { action: Action::Line(first), .. }) = out.first().cloned() {
        let mut seen_first = false;
        out.retain(|it| {
            if it.action == Action::Line(first.clone()) {
                let keep = !seen_first;
                seen_first = true;
                keep
            } else {
                true
            }
        });
    }
    out
}

/// Rows that match `q`, best first; all of them when `q` is empty.
fn ranked(g: Vec<Item>, q: &str) -> Vec<Item> {
    let mut scored: Vec<(i32, Item)> = g
        .into_iter()
        .filter_map(|it| {
            if q.is_empty() {
                return Some((0, it));
            }
            let s = score(q, &it.label)
                .max(score(q, &it.keywords) - 5)
                .max(score(q, &it.caption) - 10)
                .max(score(q, &it.hint) - 20);
            (s > 0).then_some((s, it))
        })
        .collect();
    scored.sort_by_key(|x| std::cmp::Reverse(x.0));
    scored.into_iter().map(|(_, it)| it).collect()
}

/// What the typed line itself would do, when it's a valid command, and
/// what can be done with several tickers typed at once.
fn top_match(app: &App, q: &str) -> Vec<Item> {
    let g = "Top match";
    if let Some(list) = command::several_tickers(q) {
        let names = join_and(&list);
        let new: Vec<String> = list.iter().filter(|t| !app.config.watchlist.contains(t)).cloned().collect();
        let mut v = Vec::new();
        if new.is_empty() {
            v.push(
                Item::line(
                    g,
                    Cat::Watchlist,
                    Icon::Unstar,
                    format!("Remove {names} from the watchlist"),
                    format!("watch rm {}", list.join(" ")),
                )
                .caption("all are on it"),
            );
        } else {
            v.push(
                Item::line(
                    g,
                    Cat::Watchlist,
                    Icon::Star,
                    format!("Add {} to the watchlist", join_and(&new)),
                    format!("watch add {}", new.join(" ")),
                )
                .caption(if new.len() < list.len() { "the rest are on it already" } else { "" }),
            );
        }
        v.push(Item::new(
            g,
            Cat::Tabs,
            Icon::Tab,
            format!("Open {names}, each in a new tab"),
            Action::Lines(list.iter().map(|t| format!("tab {t}")).collect()),
        ));
        v.extend(list.iter().map(|t| ticker_item(app, g, t)));
        return v;
    }
    let Ok(cmd) = command::parse(q) else { return Vec::new() };
    let item = match cmd {
        // A company name that also looks like a ticker ("apple", "ford"):
        // the company first, the word as a ticker second.
        Command::Open(t)
            if crate::names::name(&t).is_none()
                && let Some((best, _)) = crate::names::search(q, 1).first().copied() =>
        {
            let mut it = ticker_item(app, g, best);
            it.label = format!("Open {best}");
            let raw =
                Item::line(g, Cat::Tickers, Icon::Open, format!("Open \u{201c}{t}\u{201d} as a ticker"), t.clone())
                    .caption("if it's a ticker Sontara doesn't know by name");
            return vec![it, raw];
        }
        Command::Open(t) => {
            let mut it = ticker_item(app, g, &t);
            it.label = format!("Open {t}");
            if it.hint.is_empty() {
                it.hint = "Shift+Enter: new tab".into();
            }
            it
        }
        Command::WatchAdd(ts) => {
            let new: Vec<String> = ts.iter().filter(|t| !app.config.watchlist.contains(t)).cloned().collect();
            if new.is_empty() {
                Item::line(g, Cat::Watchlist, Icon::Star, format!("{} already on the watchlist", join_and(&ts)), q)
            } else {
                Item::line(g, Cat::Watchlist, Icon::Star, format!("Add {} to the watchlist", join_and(&new)), q)
            }
        }
        Command::WatchRemove(ts) => {
            Item::line(g, Cat::Watchlist, Icon::Unstar, format!("Remove {} from the watchlist", join_and(&ts)), q)
        }
        _ => {
            let head = q.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            let about = command::SPECS
                .iter()
                .find(|s| s.name == head || (!s.alias.is_empty() && s.alias == head))
                .map(|s| s.about)
                .unwrap_or("");
            Item::line(g, Cat::All, Icon::Command, format!("Run \u{201c}{q}\u{201d}"), q).caption(about)
        }
    };
    vec![item]
}

/// Tickers opened lately, newest first.
fn recent(app: &App) -> Vec<Item> {
    app.config
        .recent
        .iter()
        .filter(|s| **s != app.ticker)
        .take(4)
        .map(|s| {
            let mut it = ticker_item(app, "Recent", s);
            it.cat = Cat::Tickers;
            it
        })
        .collect()
}

/// The watchlist and holdings, each with its live price, then well-known
/// companies and coins whose ticker or name matches.
fn tickers(app: &App, q: &str, cat: Cat) -> Vec<Item> {
    let mut syms: Vec<String> = app.config.watchlist.clone();
    for h in &app.portfolio.holdings {
        if !syms.contains(&h.symbol) {
            syms.push(h.symbol.clone());
        }
    }
    // With nothing typed, the list stays short (unless it's the only list).
    if q.is_empty() && cat == Cat::All {
        syms.truncate(6);
    }
    let mut v: Vec<Item> = syms.iter().map(|s| ticker_item(app, "Tickers", s)).collect();
    if !q.is_empty() {
        for (t, _) in crate::names::search(q, 8) {
            if !syms.iter().any(|s| s == t) {
                v.push(ticker_item(app, "Tickers", t));
            }
        }
    }
    v
}

/// F1 to F6.
fn views(app: &App) -> Vec<Item> {
    let now = app.current_view();
    View::ALL
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let (icon, label, about, words) = match v {
                View::Dash => (Icon::Dashboard, "Dashboard", "every panel", "home all panels"),
                View::Chart => (Icon::Chart, "Chart", "the price chart, full size", "graph candles"),
                View::Company => {
                    (Icon::Company, "Company", "sales, profit, cash, valuation", "financials fundamentals")
                }
                View::Energy => (
                    Icon::Oil,
                    "Macro",
                    "growth, prices, jobs, Armenia, and oil with tanks",
                    "energy oil spr tanks economy gdp inflation",
                ),
                View::Supply => (Icon::Supply, "Supply chain", "suppliers and customers on a map", "suppliers"),
                View::News => (Icon::News, "News", "headlines", "headlines"),
                View::Kimi => (
                    Icon::Kimi,
                    "Kimi",
                    "chat with an AI that reads your data and draws widgets",
                    "ai assistant analyst forecast chat",
                ),
            };
            let mut it = Item::new("Views", Cat::Views, icon, label, Action::View(*v))
                .caption(about)
                .key(format!("F{}", i + 1))
                .keys(format!("view go {words}"));
            if Some(*v) == now {
                it.hint = "showing".into();
            }
            it
        })
        .collect()
}

fn tabs(app: &App) -> Vec<Item> {
    let g = "Tabs";
    let c = Cat::Tabs;
    let mut v: Vec<Item> = if app.tabs.len() < 2 {
        Vec::new()
    } else {
        (0..app.tabs.len())
            .map(|i| {
                let mut it = Item::new(g, c, Icon::Tab, app.tab_title(i), Action::Goto(i)).keys("tab switch go");
                if i == app.active {
                    it.hint = "this tab".into();
                } else if i < 8 {
                    it.key = format!("{}", i + 1);
                }
                it
            })
            .collect()
    };
    v.push(Item::line(g, c, Icon::Plus, "New tab", "tab").key("Ctrl+T").keys("open add"));
    v.push(Item::line(g, c, Icon::Close, "Close this tab", "close").key("Ctrl+W").keys("tab remove"));
    if !app.closed.is_empty() {
        v.push(
            Item::line(g, c, Icon::Reopen, "Reopen closed tab", "reopen").key("Ctrl+Shift+T").keys("undo restore tab"),
        );
    }
    if app.tabs.len() > 1 {
        v.push(Item::line(g, c, Icon::Next, "Next tab", "tab next").key("Ctrl+Tab"));
        v.push(Item::line(g, c, Icon::Prev, "Previous tab", "tab prev").key("Ctrl+Shift+Tab"));
    }
    v.push(
        Item::new(g, c, Icon::PopOut, "Move this tab to its own window", Action::Tab(TabAct::PopOut, app.active))
            .keys("pop out detach terminal window split pane"),
    );
    v.push(
        Item::new(g, c, Icon::Duplicate, "Duplicate this tab", Action::Tab(TabAct::Duplicate, app.active))
            .keys("copy clone"),
    );
    if app.solo.is_some() {
        v.push(
            Item::line(g, c, Icon::Dashboard, format!("Show the full dashboard for {}", app.ticker), "dashboard")
                .keys("all panels home"),
        );
    }
    v
}

fn chart(app: &App) -> Vec<Item> {
    let g = "Chart";
    let c = Cat::Chart;
    let t = &app.ticker;
    let mut v: Vec<Item> =
        [("1d", "1 day"), ("5d", "5 days"), ("1m", "1 month"), ("6m", "6 months"), ("1y", "1 year"), ("5y", "5 years")]
            .into_iter()
            .map(|(k, name)| {
                let mut it = Item::line(g, c, Icon::Range, format!("Chart {t} over {name}"), format!("chart {t} {k}"))
                    .keys(format!("range period {k} {name}"));
                if app.range.label() == k {
                    it.hint = "showing".into();
                }
                it
            })
            .collect();
    let line_view = app.config.chart_style == "line";
    v.push(Item::line(
        g,
        c,
        if line_view { Icon::Chart } else { Icon::Line },
        if line_view { "Chart as candles" } else { "Chart as a line" },
        if line_view { "view candles" } else { "view line" },
    ));
    for s in Study::ALL {
        let on = app.study_on(s);
        v.push(
            Item::line(
                g,
                c,
                Icon::Study,
                format!("{} {}", if on { "Hide" } else { "Show" }, s.name()),
                format!("study {}", s.key()),
            )
            .hint(if on { "on" } else { "" })
            .keys("study overlay indicator framework theory darvas ichimoku fibonacci support resistance channel"),
        );
    }
    let on = app.study_on_graham();
    v.push(
        Item::line(
            g,
            c,
            Icon::Study,
            format!("{} the Graham value line", if on { "Hide" } else { "Show" }),
            "study graham",
        )
        .hint(if on { "on" } else { "" })
        .keys("study intrinsic value benjamin graham"),
    );
    v.push(Item::line(g, c, Icon::Close, "Clear every overlay", "study off").keys("study none remove"));
    v
}

/// Watchlist rows: the open ticker, and what was typed after + or -.
fn watchlist(app: &App, raw: &str) -> Vec<Item> {
    let g = "Watchlist";
    let c = Cat::Watchlist;
    let t = &app.ticker;
    let mut v = Vec::new();
    if raw.starts_with('+') || raw.starts_with('-') {
        // Popular names not watched yet, one key away.
        if raw.trim_start_matches(['+', '-']).trim().is_empty() {
            for s in ["AAPL", "MSFT", "NVDA", "GOOGL", "AMZN", "META", "TSLA", "BTC", "ETH", "SPY", "QQQ"] {
                if !app.config.watchlist.iter().any(|w| w == s) {
                    let mut it = ticker_item(app, g, s);
                    it.cat = c;
                    it.label = format!("Add {s}");
                    it.action = Action::Line(format!("watch add {s}"));
                    v.push(it);
                }
            }
        }
        return v;
    }
    if app.config.watchlist.contains(t) {
        v.push(
            Item::line(g, c, Icon::Unstar, format!("Remove {t} from the watchlist"), format!("watch rm {t}"))
                .key("Ctrl+S"),
        );
    } else {
        v.push(
            Item::line(g, c, Icon::Star, format!("Add {t} to the watchlist"), format!("watch add {t}")).key("Ctrl+S"),
        );
    }
    v.push(
        Item::line(g, c, Icon::Plus, "Add several tickers", "")
            .caption("type them with spaces: + NVDA AMD TSM")
            .fill("+ ")
            .keys("watch add many multiple"),
    );
    v.push(Item::line(g, c, Icon::Watchlist, "Watchlist in a new tab", "tab watchlist").keys("panel open"));
    v
}

fn crypto_rows(app: &App, q: &str, cat: Cat) -> Vec<Item> {
    let g = "Crypto";
    let c = Cat::Crypto;
    let mut v = Vec::new();
    // Coins to open, when browsing the category (typed ones show as tickers).
    if cat == Cat::Crypto && q.is_empty() {
        for s in crate::names::COINS.iter().take(10) {
            let mut it = ticker_item(app, g, s);
            it.cat = c;
            v.push(it);
        }
    }
    let t = &app.ticker;
    if crypto::is_crypto(t) {
        v.push(
            Item::line(g, c, Icon::Book, format!("{t} order book from all ten exchanges"), "book all")
                .keys("combined merged depth"),
        );
        v.push(
            Item::line(g, c, Icon::Compare, format!("{t} price on every exchange"), "exchanges")
                .keys("compare venues spread"),
        );
        v.push(
            Item::line(g, c, Icon::Book, format!("{t} order book from the best exchange"), "book auto")
                .keys("binance default"),
        );
        for s in venues::ALL {
            v.push(
                Item::line(
                    g,
                    c,
                    Icon::Book,
                    format!("{t} order book from {}", s.name()),
                    format!("book {}", s.name().to_lowercase()),
                )
                .keys("exchange venue depth"),
            );
        }
    } else {
        v.push(Item::line(g, c, Icon::Coin, "Open Bitcoin", "BTC").keys("btc crypto coin"));
        v.push(
            Item::line(g, c, Icon::Compare, "Bitcoin's price on every exchange", "exchanges BTC")
                .keys("compare venues spread"),
        );
    }
    v
}

fn congress() -> Vec<Item> {
    let g = "Views";
    let c = Cat::Views;
    vec![
        Item::line(g, c, Icon::Portfolio, "Congress trades", "congress")
            .caption("stocks members of Congress buy and sell")
            .keys("congress senate house stock act politicians pelosi insider capitol"),
        Item::line(g, c, Icon::Portfolio, "Stocks Congress trades most", "congress stocks")
            .caption("ranked by how many members trade them")
            .keys("congress tickers hot"),
        Item::line(g, c, Icon::Portfolio, "Members of Congress who trade most", "congress people")
            .caption("ranked by estimated dollars")
            .keys("congress members politicians"),
    ]
}

fn energy() -> Vec<Item> {
    let g = "Energy";
    let c = Cat::Energy;
    vec![
        Item::line(g, c, Icon::Oil, "Growth around the world", "macro growth")
            .caption("GDP by country, World Bank")
            .keys("macro economy gdp"),
        Item::line(g, c, Icon::Oil, "Inflation around the world", "macro inflation")
            .caption("prices by country, World Bank")
            .keys("macro cpi prices"),
        Item::line(g, c, Icon::Oil, "Unemployment around the world", "macro jobs").keys("macro work"),
        Item::line(g, c, Icon::Oil, "Prices in Europe, month by month", "macro europe")
            .caption("Eurostat")
            .keys("macro eurostat hicp euro"),
        Item::line(g, c, Icon::Oil, "Armenia's economy", "macro armenia")
            .caption("Armstat and the World Bank")
            .keys("macro armstat"),
        Item::line(g, c, Icon::Oil, "Oil stocks in Europe", "oil europe")
            .caption("days of fuel, by country")
            .keys("fuel map eu"),
        Item::line(g, c, Icon::Oil, "Strategic oil reserves of the world", "oil world")
            .caption("barrels held, with tanks")
            .keys("spr map reserves"),
        Item::line(g, c, Icon::PopOut, "Oil map in its own window", "window oil").keys("energy pop"),
    ]
}

/// One panel in a new tab, or in its own window.
fn panels(app: &App) -> Vec<Item> {
    let g = "Panels";
    let t = &app.ticker;
    let mut v = Vec::new();
    for p in Panel::ORDER {
        let general = matches!(p, Panel::Watchlist | Panel::Portfolio | Panel::Movers);
        let (line, label) = if general {
            (format!("tab {}", p.key()), format!("{} in a new tab", short_name(p)))
        } else {
            (format!("tab {} {t}", p.key()), format!("{} · {t} in a new tab", short_name(p)))
        };
        v.push(Item::line(g, Cat::Views, panel_icon(p), label, line).keys(format!("open panel {}", p.key())));
    }
    for p in [Panel::Chart, Panel::Book, Panel::News, Panel::Watchlist] {
        v.push(
            Item::line(
                g,
                Cat::Views,
                Icon::PopOut,
                format!("{} in its own window", short_name(p)),
                format!("window {} {t}", p.key()),
            )
            .keys("pop terminal separate"),
        );
    }
    v
}

fn panel_icon(p: Panel) -> Icon {
    match p {
        Panel::Watchlist => Icon::Watchlist,
        Panel::Portfolio => Icon::Portfolio,
        Panel::Chart => Icon::Chart,
        Panel::Book => Icon::Book,
        Panel::Stats => Icon::Study,
        Panel::News => Icon::News,
        Panel::Movers => Icon::Movers,
        Panel::Supply => Icon::Supply,
        Panel::Company => Icon::Company,
        Panel::Oil => Icon::Oil,
        Panel::Chat => Icon::Kimi,
    }
}

fn settings(app: &App) -> Vec<Item> {
    let g = "Settings";
    let c = Cat::Settings;
    let dark = app.config.theme != "light";
    vec![
        Item::line(
            g,
            c,
            Icon::Theme,
            if dark { "Light theme" } else { "Dark theme" },
            if dark { "theme light" } else { "theme dark" },
        ),
        Item::line(
            g,
            c,
            Icon::Motion,
            if app.config.animations { "Turn animations off" } else { "Turn animations on" },
            if app.config.animations { "motion off" } else { "motion on" },
        ),
        Item::line(g, c, Icon::Keys, "API keys", "keys").keys("alpaca finnhub settings"),
        Item::line(g, c, Icon::Mail, "Email for SEC filings", "")
            .fill("sec ")
            .caption("the SEC asks who is reading")
            .keys("contact"),
        Item::line(g, c, Icon::Help, "Help: every key and command", "help").key("?"),
        Item::line(g, c, Icon::Quit, "Quit Sontara", "quit").key("q").keys("exit"),
    ]
}

fn commands() -> Vec<Item> {
    command::SPECS
        .iter()
        .map(|s| {
            Item::line("Commands", Cat::All, Icon::Command, s.usage, s.usage)
                .caption(s.about)
                .keys(format!("{} {}", s.name, s.alias))
                .fill(format!("{} ", s.name))
        })
        .collect()
}

/// Everything that can be done with one ticker (→ on its row).
pub fn ticker_actions(app: &App, sym: &str) -> Vec<Item> {
    let g = "Actions";
    let c = Cat::Tickers;
    let on = app.config.watchlist.iter().any(|w| w == sym);
    let coin = crypto::is_crypto(sym);
    let mut v = vec![
        Item::line(g, c, Icon::Open, format!("Open {sym}"), sym).key("↵"),
        Item::line(g, c, Icon::Tab, "Open in a new tab", format!("tab {sym}")).key("⇧↵"),
        Item::line(g, c, Icon::PopOut, "Open in its own window", format!("window dashboard {sym}")),
        if on {
            Item::line(g, c, Icon::Unstar, "Remove from the watchlist", format!("watch rm {sym}")).key("Ctrl+S")
        } else {
            Item::line(g, c, Icon::Star, "Add to the watchlist", format!("watch add {sym}")).key("Ctrl+S")
        },
        Item::line(g, c, Icon::Range, "Chart: today", format!("chart {sym} 1d")),
        Item::line(g, c, Icon::Range, "Chart: five years", format!("chart {sym} 5y")),
        Item::line(g, c, Icon::News, "News", format!("tab news {sym}")),
    ];
    if coin {
        v.push(Item::line(g, c, Icon::Book, "Order book from all ten exchanges", format!("book {sym} all")));
        v.push(Item::line(g, c, Icon::Compare, "Price on every exchange", format!("exchanges {sym}")));
    } else {
        v.push(Item::line(g, c, Icon::Company, "Company: sales and profit", format!("company {sym}")));
        v.push(Item::line(g, c, Icon::Company, "Company: cash and shareholders", format!("company {sym} cash")));
        v.push(Item::line(g, c, Icon::Company, "Company: valuation and analysts", format!("company {sym} market")));
        v.push(Item::line(g, c, Icon::Supply, "Supply chain map", format!("supply {sym}")));
        v.push(Item::line(g, c, Icon::Book, "Order book and trades", format!("tab book {sym}")));
    }
    v.push(
        Item::line(g, c, Icon::Portfolio, "Record a buy in the portfolio", "")
            .fill(format!("hold add {sym} "))
            .caption(format!("hold add {sym} 10 @ 180")),
    );
    v
}

/// The menu for right-clicking tab `i`.
pub fn tab_menu(app: &App, i: usize) -> Vec<Item> {
    let g = "";
    let c = Cat::Tabs;
    let mut v = vec![
        Item::new(g, c, Icon::Duplicate, "Duplicate", Action::Tab(TabAct::Duplicate, i)),
        Item::new(g, c, Icon::PopOut, "Move to its own window", Action::Tab(TabAct::PopOut, i)),
    ];
    if app.tabs.len() > 1 {
        v.push(Item::new(g, c, Icon::Close, "Close", Action::Tab(TabAct::Close, i)).key("Ctrl+W"));
        v.push(Item::new(g, c, Icon::Close, "Close other tabs", Action::Tab(TabAct::CloseOthers, i)));
    }
    v
}

/// The menu for right-clicking a ticker in the watchlist.
pub fn ticker_menu(sym: &str) -> Vec<Item> {
    let g = "";
    let c = Cat::Tickers;
    vec![
        Item::line(g, c, Icon::Open, format!("Open {sym}"), sym).key("Click"),
        Item::line(g, c, Icon::Tab, "Open in a new tab", format!("tab {sym}")).key("Ctrl+Click"),
        Item::line(g, c, Icon::PopOut, "Open in its own window", format!("window dashboard {sym}")),
        Item::line(g, c, Icon::News, "News in a new tab", format!("tab news {sym}")),
        Item::line(g, c, Icon::Supply, "Supply chain", format!("supply {sym}")),
        Item::line(g, c, Icon::Unstar, "Remove from watchlist", format!("watch rm {sym}")),
        Item::new(g, c, Icon::More, "Everything else…", Action::Actions(sym.to_string())).keys("more actions"),
    ]
}

/// How well `q` matches `text`: 0 for no match. Whole-word and prefix
/// matches beat letters found in order ("nt" finds "New tab").
pub fn score(q: &str, text: &str) -> i32 {
    if q.is_empty() || text.is_empty() {
        return 0;
    }
    let q = q.to_lowercase();
    let t = text.to_lowercase();
    if t == q {
        return 1000;
    }
    if t.starts_with(&q) {
        return 800 - t.len() as i32;
    }
    if let Some(i) = t.find(&q) {
        let word_start = i == 0 || !t.as_bytes()[i - 1].is_ascii_alphanumeric();
        return if word_start { 600 } else { 400 } - i as i32;
    }
    // Letters in order, preferring ones at the start of words.
    let tc: Vec<char> = t.chars().collect();
    let mut at = 0;
    let mut s = 200;
    for c in q.chars().filter(|c| !c.is_whitespace()) {
        let Some(found) = tc[at..].iter().position(|x| *x == c) else { return 0 };
        let pos = at + found;
        let word_start = pos == 0 || !tc[pos - 1].is_alphanumeric();
        s += if word_start { 10 } else { -(found as i32).min(8) };
        at = pos + 1;
    }
    s.max(1)
}

fn fmt(p: f64) -> String {
    if p >= 1000.0 { format!("{p:.0}") } else { format!("{p:.2}") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app() -> App {
        App::new(Config::default())
    }

    #[test]
    fn typing_a_ticker_offers_to_open_it_first() {
        let app = app();
        let list = items(&app, "nvda");
        assert_eq!(list[0].label, "Open NVDA");
        assert_eq!(list[0].action, Action::Line("NVDA".into()));
        assert_eq!(list[0].symbol.as_deref(), Some("NVDA"));
        assert_eq!(list.iter().filter(|i| i.action == Action::Line("NVDA".into())).count(), 1);
    }

    #[test]
    fn company_names_find_tickers() {
        let app = app();
        let list = items(&app, "apple");
        assert_eq!(list[0].label, "Open AAPL", "{list:?}");
        assert_eq!(list[1].action, Action::Line("APPLE".into()));
        let list = items(&app, "palantir");
        assert!(list.iter().any(|i| i.symbol.as_deref() == Some("PLTR")));
    }

    #[test]
    fn several_tickers_go_on_the_watchlist_at_once() {
        let app = app();
        // AAPL is on the default watchlist, AMD and TSM are not.
        let list = items(&app, "aapl amd tsm");
        assert_eq!(list[0].label, "Add AMD and TSM to the watchlist");
        assert_eq!(list[0].action, Action::Line("watch add AMD TSM".into()));
        assert!(matches!(&list[1].action, Action::Lines(l) if l.len() == 3));
        let plus = items(&app, "+ amd tsm");
        assert_eq!(plus[0].label, "Add AMD and TSM to the watchlist");
        let minus = items(&app, "- aapl");
        assert_eq!(minus[0].label, "Remove AAPL from the watchlist");
    }

    #[test]
    fn fuzzy_finds_actions() {
        let app = app();
        let list = items(&app, "new tab");
        assert!(list.iter().take(3).any(|i| i.label == "New tab"), "{list:?}");
        assert!(items(&app, "light").iter().any(|i| i.label == "Light theme"));
        assert!(items(&app, "energy").iter().any(|i| i.action == Action::View(View::Energy)));
        assert!(score("nt", "New tab") > 0);
        assert_eq!(score("zzz", "New tab"), 0);
        assert!(score("news", "News · AAPL in a new tab") > score("news", "Open NVDA"));
    }

    #[test]
    fn empty_search_lists_views_and_tickers() {
        let app = app();
        let list = items(&app, "");
        assert!(list.iter().any(|i| i.group == "Tickers" && i.starred == Some(true)));
        assert!(list.iter().any(|i| i.label == "New tab"));
        assert!(list.iter().any(|i| i.key == "F4"));
        assert!(!list.iter().any(|i| i.group == "Commands"));
    }

    #[test]
    fn categories_filter_the_list() {
        let mut app = app();
        app.palette_cat = Cat::Energy;
        let list = items(&app, "");
        assert!(!list.is_empty());
        assert!(list.iter().all(|i| i.cat == Cat::Energy), "{list:?}");
        app.palette_cat = Cat::Crypto;
        assert!(items(&app, "").iter().any(|i| i.symbol.as_deref() == Some("BTC")));
        assert_eq!(Cat::All.step(-1), Cat::Settings);
        // `@` searches tabs, `>` commands.
        app.palette_cat = Cat::All;
        assert!(items(&app, "@").iter().all(|i| i.cat == Cat::Tabs));
        assert!(items(&app, ">").iter().all(|i| i.symbol.is_none()));
    }

    #[test]
    fn a_ticker_has_its_own_actions() {
        let app = app();
        let v = list(&app, &Query { input: "", cat: Cat::All, sub: Some("NVDA") });
        assert!(v.iter().any(|i| i.action == Action::Line("supply NVDA".into())));
        let v = list(&app, &Query { input: "cash", cat: Cat::All, sub: Some("NVDA") });
        assert_eq!(v[0].action, Action::Line("company NVDA cash".into()));
        let btc = ticker_actions(&app, "BTC");
        assert!(btc.iter().any(|i| i.action == Action::Line("exchanges BTC".into())));
    }
}
