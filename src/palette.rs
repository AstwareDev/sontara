//! The command palette (Ctrl+K, or just start typing), and the small
//! right-click menus. One searchable list of everything: open tabs,
//! tickers, actions and commands. Enter runs the highlighted row; if
//! nothing matches, what was typed runs as a command.

use crate::app::{App, Badge, Panel};
use crate::command::{self, Command};
use crate::studies::Study;
use crate::tabs::{TabAct, short_name};

/// What a row does when chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    /// Runs a command line, exactly as if it was typed.
    Line(String),
    /// Shows tab `n`.
    Goto(usize),
    Tab(TabAct, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// The heading it sits under ("Tabs", "Actions").
    pub group: &'static str,
    pub icon: &'static str,
    pub label: String,
    /// Grey text on the right: a shortcut, a price, or what a command does.
    pub hint: String,
    /// Extra words it can be found by.
    pub keywords: String,
    pub action: Action,
    /// What Tab puts in the search box.
    pub fill: Option<String>,
    /// Shift+Enter (or Alt+Enter): the same thing in a new tab.
    pub new_tab: Option<String>,
    /// Coloured green or red (a price change in the hint).
    pub change: Option<f64>,
}

impl Item {
    fn new(group: &'static str, icon: &'static str, label: impl Into<String>, action: Action) -> Self {
        Self {
            group,
            icon,
            label: label.into(),
            hint: String::new(),
            keywords: String::new(),
            action,
            fill: None,
            new_tab: None,
            change: None,
        }
    }

    fn hint(mut self, h: impl Into<String>) -> Self {
        self.hint = h.into();
        self
    }

    fn keys(mut self, k: impl Into<String>) -> Self {
        self.keywords = k.into();
        self
    }

    fn line(group: &'static str, icon: &'static str, label: impl Into<String>, line: impl Into<String>) -> Self {
        Self::new(group, icon, label, Action::Line(line.into()))
    }
}

/// Every row for what's typed, best first within each group. Groups keep
/// their order: top match, tickers, tabs, actions, commands.
pub fn items(app: &App, input: &str) -> Vec<Item> {
    let q = input.trim();
    let mut out = Vec::new();
    if !q.is_empty() {
        out.extend(top_match(app, q));
    }
    let mut groups = vec![tickers(app, q), tabs(app), actions(app), commands()];
    if q.is_empty() {
        // The command list is long and the help screen has it; show it
        // once something is typed.
        groups.pop();
    }
    for g in groups {
        let mut scored: Vec<(i32, Item)> = g
            .into_iter()
            .filter_map(|it| {
                if q.is_empty() {
                    return Some((0, it));
                }
                let s = score(q, &it.label).max(score(q, &it.keywords) - 5).max(score(q, &it.hint) - 20);
                (s > 0).then_some((s, it))
            })
            .collect();
        scored.sort_by_key(|x| std::cmp::Reverse(x.0));
        out.extend(scored.into_iter().map(|(_, it)| it));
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

/// What the typed line itself would do, when it's a valid command.
fn top_match(app: &App, q: &str) -> Option<Item> {
    let cmd = command::parse(q).ok()?;
    let item = match cmd {
        Command::Open(t) => {
            let p = app.price(&t);
            let mut it = Item::line("Top match", "↗", format!("Open {t}"), t.clone());
            if p.badge != Badge::Sample {
                it.hint = format!("{} {:+.2}%", fmt(p.price), p.change_pct);
                it.change = Some(p.change_pct);
            } else {
                it.hint = "in this tab · Shift+Enter in a new one".into();
            }
            it.new_tab = Some(format!("tab {t}"));
            it
        }
        _ => {
            let head = q.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
            let about = command::SPECS
                .iter()
                .find(|s| s.name == head || (!s.alias.is_empty() && s.alias == head))
                .map(|s| s.about)
                .unwrap_or("");
            Item::line("Top match", "›", format!("Run \u{201c}{q}\u{201d}"), q).hint(about)
        }
    };
    Some(item)
}

fn tabs(app: &App) -> Vec<Item> {
    if app.tabs.len() < 2 {
        return Vec::new();
    }
    (0..app.tabs.len())
        .map(|i| {
            let hint = match i {
                _ if i == app.active => "this tab".to_string(),
                0..=7 => format!("{}", i + 1),
                _ => String::new(),
            };
            Item::new("Tabs", if app.tab(i).solo.is_some() { "▢" } else { "▦" }, app.tab_title(i), Action::Goto(i))
                .hint(hint)
                .keys("tab switch go")
        })
        .collect()
}

/// The watchlist and holdings, each with its live price.
fn tickers(app: &App, q: &str) -> Vec<Item> {
    let mut syms: Vec<String> = app.config.watchlist.clone();
    for h in &app.portfolio.holdings {
        if !syms.contains(&h.symbol) {
            syms.push(h.symbol.clone());
        }
    }
    // With nothing typed, the list stays short.
    if q.is_empty() {
        syms.truncate(6);
    }
    syms.into_iter()
        .map(|s| {
            let p = app.price(&s);
            let mut it = Item::line("Tickers", "↗", format!("Open {s}"), s.clone()).keys(s.clone());
            it.hint = format!("{} {:+.2}%", fmt(p.price), p.change_pct);
            it.change = Some(p.change_pct);
            it.new_tab = Some(format!("tab {s}"));
            it
        })
        .collect()
}

fn actions(app: &App) -> Vec<Item> {
    let g = "Actions";
    let t = &app.ticker;
    let mut v = vec![
        Item::line(g, "+", "New tab", "tab").hint("Ctrl+T").keys("open add"),
        Item::line(g, "×", "Close this tab", "close").hint("Ctrl+W").keys("tab remove"),
    ];
    if !app.closed.is_empty() {
        v.push(Item::line(g, "↺", "Reopen closed tab", "reopen").hint("Ctrl+Shift+T").keys("undo restore tab"));
    }
    if app.tabs.len() > 1 {
        v.push(Item::line(g, "→", "Next tab", "tab next").hint("Ctrl+Tab · Alt+→"));
        v.push(Item::line(g, "←", "Previous tab", "tab prev").hint("Ctrl+Shift+Tab · Alt+←"));
    }
    v.push(
        Item::new(g, "⧉", "Move this tab to its own window", Action::Tab(TabAct::PopOut, app.active))
            .keys("pop out detach terminal window split pane"),
    );
    v.push(Item::new(g, "⧉", "Duplicate this tab", Action::Tab(TabAct::Duplicate, app.active)).keys("copy clone"));
    if app.solo.is_some() {
        v.push(Item::line(g, "▦", format!("Show the full dashboard for {t}"), "dashboard").keys("all panels home"));
    }
    for p in Panel::ORDER {
        let line = match p {
            Panel::Watchlist | Panel::Portfolio | Panel::Movers => format!("tab {}", p.key()),
            _ => format!("tab {} {t}", p.key()),
        };
        let label = match p {
            Panel::Watchlist | Panel::Portfolio | Panel::Movers => format!("{} in a new tab", short_name(p)),
            _ => format!("{} · {t} in a new tab", short_name(p)),
        };
        v.push(Item::line(g, "▢", label, line).keys(format!("open panel {}", p.key())));
    }
    v.push(Item::line(g, "⛓", format!("Supply chain of {t}"), "supply").keys("suppliers customers map"));
    v.push(Item::line(g, "⛓", format!("Supply chain of {t} as a tree"), "supply tree").keys("suppliers chain"));
    let line_view = app.config.chart_style == "line";
    v.push(Item::line(
        g,
        "◫",
        if line_view { "Chart as candles" } else { "Chart as a line" },
        if line_view { "view candles" } else { "view line" },
    ));
    for s in [Study::Boxes, Study::Averages, Study::Bands] {
        let on = app.study_on(s);
        v.push(
            Item::line(
                g,
                "◫",
                format!("{} {}", if on { "Hide" } else { "Show" }, s.name()),
                format!("study {}", s.key()),
            )
            .keys("study overlay indicator"),
        );
    }
    let dark = app.config.theme != "light";
    v.push(Item::line(
        g,
        "◐",
        if dark { "Light theme" } else { "Dark theme" },
        if dark { "theme light" } else { "theme dark" },
    ));
    v.push(Item::line(
        g,
        "≈",
        if app.config.animations { "Turn animations off" } else { "Turn animations on" },
        if app.config.animations { "motion off" } else { "motion on" },
    ));
    v.push(Item::line(g, "⚿", "API keys", "keys").keys("alpaca finnhub settings"));
    v.push(Item::line(g, "?", "Help: every key and command", "help").hint("?"));
    v.push(Item::line(g, "⏻", "Quit Sontara", "quit").hint("q").keys("exit"));
    v
}

fn commands() -> Vec<Item> {
    command::SPECS
        .iter()
        .map(|s| {
            let mut it =
                Item::line("Commands", "›", s.usage, s.usage).hint(s.about).keys(format!("{} {}", s.name, s.alias));
            it.fill = Some(format!("{} ", s.name));
            it
        })
        .collect()
}

/// The menu for right-clicking tab `i`.
pub fn tab_menu(app: &App, i: usize) -> Vec<Item> {
    let g = "";
    let mut v = vec![
        Item::new(g, "⧉", "Duplicate", Action::Tab(TabAct::Duplicate, i)),
        Item::new(g, "⧉", "Move to its own window", Action::Tab(TabAct::PopOut, i)),
    ];
    if app.tabs.len() > 1 {
        v.push(Item::new(g, "×", "Close", Action::Tab(TabAct::Close, i)).hint("Ctrl+W"));
        v.push(Item::new(g, "×", "Close other tabs", Action::Tab(TabAct::CloseOthers, i)));
    }
    v
}

/// The menu for right-clicking a ticker in the watchlist.
pub fn ticker_menu(sym: &str) -> Vec<Item> {
    let g = "";
    vec![
        Item::line(g, "↗", format!("Open {sym}"), sym).hint("Click"),
        Item::line(g, "+", "Open in a new tab", format!("tab {sym}")).hint("Ctrl+Click"),
        Item::line(g, "⧉", "Open in its own window", format!("window dashboard {sym}")),
        Item::line(g, "▢", "News in a new tab", format!("tab news {sym}")),
        Item::line(g, "⛓", "Supply chain", format!("supply {sym}")),
        Item::line(g, "×", "Remove from watchlist", format!("watch rm {sym}")),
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

    #[test]
    fn typing_a_ticker_offers_to_open_it_first() {
        let app = App::new(Config::default());
        let list = items(&app, "nvda");
        assert_eq!(list[0].label, "Open NVDA");
        assert_eq!(list[0].action, Action::Line("NVDA".into()));
        assert_eq!(list.iter().filter(|i| i.action == Action::Line("NVDA".into())).count(), 1);
    }

    #[test]
    fn fuzzy_finds_actions() {
        let app = App::new(Config::default());
        let list = items(&app, "new tab");
        assert!(list.iter().take(3).any(|i| i.label == "New tab"), "{list:?}");
        assert!(items(&app, "light").iter().any(|i| i.label == "Light theme"));
        assert!(score("nt", "New tab") > 0);
        assert_eq!(score("zzz", "New tab"), 0);
        assert!(score("news", "News · AAPL in a new tab") > score("news", "Open NVDA"));
    }

    #[test]
    fn empty_search_lists_actions_and_tickers() {
        let app = App::new(Config::default());
        let list = items(&app, "");
        assert!(list.iter().any(|i| i.group == "Tickers"));
        assert!(list.iter().any(|i| i.label == "New tab"));
        assert!(!list.iter().any(|i| i.group == "Commands"));
    }
}
