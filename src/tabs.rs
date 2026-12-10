//! Tabs inside one terminal, like a web browser.
//!
//! Each tab remembers what it shows: the full "Trader" dashboard or one
//! panel full size, the ticker, the chart range, the focused panel and
//! the supply map. The live copy of those lives on `App` (so the rest of
//! the code doesn't need to know about tabs); switching tabs saves the
//! live copy into the old tab and loads the new one.
//!
//! Keys: Ctrl+T new, Ctrl+W close, 1-9 or Alt+1-9 jump, Ctrl+Tab /
//! Alt+→ next, Alt+Shift+→ move. The mouse works like a browser: click,
//! middle-click to close, drag to reorder, right-click for a menu.
//! `window` (or the tab menu) moves a tab out into its own terminal.

use std::time::Instant;

use crate::app::{App, CompanyView, OilView, Panel, SupplyView};
use crate::command::Range;

/// Most tabs kept after closing, for `reopen`.
const CLOSED_KEPT: usize = 10;
/// Most tabs open at once. Past this, tabs get too narrow to read.
pub const MAX_TABS: usize = 12;

/// What one tab shows. The active tab's copy is stale while it is active:
/// the live values are on `App`.
#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// One panel full size, or None for the whole dashboard.
    pub solo: Option<Panel>,
    pub ticker: String,
    pub range: Range,
    pub focus: Panel,
    pub supply: Option<SupplyView>,
    pub company: Option<CompanyView>,
    pub oil: Option<OilView>,
    pub selected: usize,
    pub news_selected: usize,
    pub pf_selected: usize,
}

/// Something done to one tab, from its right-click menu or the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabAct {
    Duplicate,
    PopOut,
    Close,
    CloseOthers,
}

impl App {
    /// The live state as a tab.
    pub fn snapshot(&self) -> Tab {
        Tab {
            solo: self.solo,
            ticker: self.ticker.clone(),
            range: self.range,
            focus: self.focus,
            supply: self.supply.clone(),
            company: self.company.clone(),
            oil: self.oil.clone(),
            selected: self.selected,
            news_selected: self.news_selected,
            pf_selected: self.pf_selected,
        }
    }

    fn load(&mut self, tab: Tab) {
        self.solo = tab.solo;
        self.ticker = tab.ticker;
        self.range = tab.range;
        self.focus = tab.focus;
        self.supply = tab.supply;
        self.company = tab.company;
        self.oil = tab.oil;
        self.selected = tab.selected;
        self.news_selected = tab.news_selected;
        self.pf_selected = tab.pf_selected;
        self.tab_at = Instant::now();
    }

    /// Tab `i` as it is now (the live copy for the active tab).
    pub fn tab(&self, i: usize) -> Tab {
        if i == self.active { self.snapshot() } else { self.tabs[i].clone() }
    }

    /// The name on a tab: `AAPL`, `News · TSLA`, `Supply · NVIDIA`.
    pub fn tab_title(&self, i: usize) -> String {
        let tab = self.tab(i);
        if let Some(v) = &tab.oil {
            if let Some(p) = v.congress {
                return format!("Congress · {}", v.filter.clone().unwrap_or_else(|| p.word().to_string()));
            }
            return match v.page {
                Some(p) => format!("Macro · {}", p.word()),
                None => format!("Oil · {}", v.scope.name()),
            };
        }
        if let Some(v) = &tab.supply {
            return format!("Supply · {}", self.supply_company(&v.root).name);
        }
        if tab.company.is_some() && tab.solo.is_none() {
            return format!("Company · {}", tab.ticker);
        }
        match tab.solo {
            None => tab.ticker,
            Some(p @ (Panel::Watchlist | Panel::Portfolio | Panel::Movers)) => short_name(p).to_string(),
            Some(p) => format!("{} · {}", short_name(p), tab.ticker),
        }
    }

    /// The ticker a tab follows, when its title is about one.
    pub fn tab_ticker(&self, i: usize) -> Option<String> {
        let tab = self.tab(i);
        match tab.solo {
            _ if tab.supply.is_some() || tab.oil.is_some() => None,
            Some(Panel::Watchlist | Panel::Portfolio | Panel::Movers) => None,
            _ => Some(tab.ticker),
        }
    }

    /// Opens a new tab right of the active one and switches to it. It
    /// starts as a copy of the active tab, then shows `solo` (a panel, or
    /// the dashboard) and `ticker` if given.
    pub fn new_tab(&mut self, solo: Option<Panel>, ticker: Option<String>) {
        if self.tabs.len() >= MAX_TABS && !self.fresh_tab {
            return self.error(format!("{MAX_TABS} tabs is the most. Close one with Ctrl+W first."));
        }
        let mut tab = self.snapshot();
        tab.solo = solo;
        tab.supply = None;
        tab.company = (solo == Some(Panel::Company)).then(CompanyView::default);
        tab.oil = (solo == Some(Panel::Oil)).then(OilView::default);
        tab.focus = solo.unwrap_or(Panel::Chart);
        if let Some(t) = ticker {
            if let Some(i) = self.config.watchlist.iter().position(|w| *w == t) {
                tab.selected = i;
            }
            if t != tab.ticker {
                tab.news_selected = 0;
            }
            tab.ticker = t;
        }
        if self.fresh_tab {
            // Ctrl+T made an empty tab a moment ago: fill that one.
            self.fresh_tab = false;
            self.load(tab);
        } else {
            self.insert_tab(self.active + 1, tab);
        }
        if solo == Some(Panel::Supply) {
            self.open_supply(Some(self.ticker.clone()), None);
        }
        self.info(format!("New tab: {}. Ctrl+W closes it, 1-9 jumps between tabs.", self.tab_title(self.active)));
    }

    fn insert_tab(&mut self, at: usize, tab: Tab) {
        self.tabs[self.active] = self.snapshot();
        let at = at.min(self.tabs.len());
        self.tabs.insert(at, tab.clone());
        self.active = at;
        self.load(tab);
    }

    /// Shows tab `i`.
    pub fn switch_tab(&mut self, i: usize) {
        if i >= self.tabs.len() || i == self.active {
            return;
        }
        self.tabs[self.active] = self.snapshot();
        self.active = i;
        let tab = self.tabs[i].clone();
        self.load(tab);
    }

    /// The tab `step` places along (wrapping round).
    pub fn cycle_tab(&mut self, step: isize) {
        let n = self.tabs.len() as isize;
        if n > 1 {
            self.switch_tab((self.active as isize + step).rem_euclid(n) as usize);
        }
    }

    /// Moves the active tab `step` places left or right.
    pub fn move_tab(&mut self, step: isize) {
        let to = (self.active as isize + step).clamp(0, self.tabs.len() as isize - 1) as usize;
        self.move_tab_to(self.active, to);
    }

    /// Moves tab `from` to position `to`, keeping the same tab active.
    pub fn move_tab_to(&mut self, from: usize, to: usize) {
        let n = self.tabs.len();
        if from >= n || to >= n || from == to {
            return;
        }
        self.tabs[self.active] = self.snapshot();
        let active_tab = self.active;
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        // The same tab stays active, wherever it went.
        self.active = if active_tab == from {
            to
        } else if from < active_tab && to >= active_tab {
            active_tab - 1
        } else if from > active_tab && to <= active_tab {
            active_tab + 1
        } else {
            active_tab
        };
    }

    /// Closes tab `i`. The last tab stays: there is always something open.
    pub fn close_tab(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.tabs.len() == 1 {
            return self.info("This is the only tab, so it stays open. q quits Sontara.");
        }
        let title = self.tab_title(i);
        let closed = self.tab(i);
        let was_active = i == self.active;
        self.tabs[self.active] = self.snapshot();
        self.tabs.remove(i);
        self.closed.push((i, closed));
        if self.closed.len() > CLOSED_KEPT {
            self.closed.remove(0);
        }
        if i < self.active || (was_active && self.active == self.tabs.len()) {
            self.active -= 1;
        }
        if was_active {
            let tab = self.tabs[self.active].clone();
            self.load(tab);
        }
        self.info(format!("Closed {title}. Type reopen (or Ctrl+Shift+T) to bring it back."));
    }

    /// Closes every tab but `keep`.
    pub fn close_others(&mut self, keep: usize) {
        if keep >= self.tabs.len() || self.tabs.len() == 1 {
            return;
        }
        let tab = self.tab(keep);
        for i in (0..self.tabs.len()).rev().filter(|i| *i != keep) {
            let gone = self.tab(i);
            self.closed.push((i, gone));
        }
        let n = self.closed.len();
        if n > CLOSED_KEPT {
            self.closed.drain(..n - CLOSED_KEPT);
        }
        self.tabs = vec![tab.clone()];
        self.active = 0;
        self.load(tab);
        self.info("Closed the other tabs.");
    }

    /// Brings back the last closed tab, where it was.
    pub fn reopen_tab(&mut self) {
        match self.closed.pop() {
            Some((at, tab)) => {
                self.insert_tab(at, tab);
                self.info(format!("Reopened {}.", self.tab_title(self.active)));
            }
            None => self.info("No closed tabs to bring back."),
        }
    }

    /// Moves tab `i` into its own terminal window (or WezTerm pane).
    pub fn pop_out(&mut self, i: usize) {
        let tab = self.tab(i);
        let (what, subject) = match (&tab.supply, tab.solo) {
            (Some(v), _) => ("supply".to_string(), v.root.clone()),
            (None, Some(p)) => (p.key().to_string(), tab.ticker.clone()),
            (None, None) => ("dashboard".to_string(), tab.ticker.clone()),
        };
        let title = self.tab_title(i);
        match crate::launch::open(&[what, subject]) {
            Ok(place) => {
                // Moved, like dragging a browser tab out: unless it's the only one.
                if self.tabs.len() > 1 {
                    self.close_tab(i);
                    self.closed.pop();
                }
                self.info(format!("Moved {title} to {place}."));
            }
            Err(e) => self.error(e),
        }
    }

    pub fn tab_act(&mut self, act: TabAct, i: usize) {
        match act {
            TabAct::Duplicate => {
                let tab = self.tab(i);
                self.switch_tab(i);
                self.insert_tab(i + 1, tab);
                self.info(format!("Duplicated {}.", self.tab_title(self.active)));
            }
            TabAct::PopOut => self.pop_out(i),
            TabAct::Close => self.close_tab(i),
            TabAct::CloseOthers => self.close_others(i),
        }
    }

    /// The open tabs as lines for config.toml (`news TSLA`), to open them
    /// again next time.
    pub fn session(&self) -> Vec<String> {
        (0..self.tabs.len())
            .map(|i| {
                let t = self.tab(i);
                match (&t.supply, t.solo) {
                    _ if t.oil.is_some() => {
                        let v = t.oil.as_ref();
                        let (kind, word) = match (v.and_then(|v| v.congress), v.and_then(|v| v.page)) {
                            (Some(p), _) => ("congress", p.word()),
                            (None, Some(p)) => ("macro", p.word()),
                            _ => ("oil", v.map_or("europe", |v| v.scope.word())),
                        };
                        format!("{kind}{} {word}", if t.solo.is_some() { "" } else { "-dashboard" })
                    }
                    (Some(v), _) => format!("supply {}", v.root),
                    (None, Some(p)) => format!("{} {}", p.key(), t.ticker),
                    (None, None) if t.company.is_some() => format!("company {}", t.ticker),
                    (None, None) => format!("dashboard {}", t.ticker),
                }
            })
            .collect()
    }

    /// Opens the tabs saved by [`App::session`]. Lines that no longer make
    /// sense are skipped.
    pub fn restore_session(&mut self, lines: &[String], active: usize) {
        let base = self.snapshot();
        let mut tabs = Vec::new();
        for line in lines.iter().take(MAX_TABS) {
            let mut words = line.split_whitespace();
            let (Some(kind), Some(ticker)) = (words.next(), words.next()) else { continue };
            let solo = match kind {
                "dashboard" | "oil-dashboard" | "macro-dashboard" | "congress-dashboard" => None,
                k => match Panel::parse(k) {
                    Some(p) => Some(p),
                    None => continue,
                },
            };
            let mut tab = base.clone();
            tab.solo = solo;
            tab.focus = solo.unwrap_or(Panel::Chart);
            let oil = matches!(
                kind,
                "oil" | "oil-dashboard" | "macro" | "macro-dashboard" | "congress" | "congress-dashboard"
            );
            let congress_page =
                kind.starts_with("congress").then(|| crate::congress::Page::parse(ticker).unwrap_or_default());
            let macro_page = kind.starts_with("macro").then(|| {
                crate::econ::Page::parse(ticker)
                    .filter(|p| *p != crate::econ::Page::Energy)
                    .unwrap_or(crate::econ::Page::Gauge(crate::econ::Gauge::Growth))
            });
            if !oil {
                tab.ticker = ticker.to_ascii_uppercase();
            }
            tab.supply = None;
            tab.company = (solo == Some(Panel::Company)).then(CompanyView::default);
            tab.oil = oil.then(|| OilView {
                scope: crate::oil::Scope::parse(ticker).unwrap_or_default(),
                sel: 0,
                page: macro_page,
                congress: congress_page,
                filter: None,
            });
            if oil {
                tab.focus = Panel::Oil;
            }
            self.load(tab);
            if solo == Some(Panel::Supply) {
                self.open_supply(Some(self.ticker.clone()), None);
            }
            tabs.push(self.snapshot());
        }
        if tabs.is_empty() {
            return self.load(base);
        }
        self.active = active.min(tabs.len() - 1);
        self.tabs = tabs;
        let tab = self.tabs[self.active].clone();
        self.load(tab);
        // Opening the saved tabs isn't news: no fade, no toast.
        self.tab_at = Instant::now() - std::time::Duration::from_secs(5);
        self.status.text = "Welcome back. Your tabs are where you left them.".into();
    }
}

/// Short panel names for tab titles.
pub fn short_name(p: Panel) -> &'static str {
    match p {
        Panel::Watchlist => "Watchlist",
        Panel::Portfolio => "Portfolio",
        Panel::Chart => "Chart",
        Panel::Book => "Book",
        Panel::Stats => "Stats",
        Panel::News => "News",
        Panel::Movers => "Movers",
        Panel::Supply => "Supply",
        Panel::Company => "Company",
        Panel::Oil => "Oil",
        Panel::Chat => "Kimi",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn app() -> App {
        App::new(Config::default())
    }

    #[test]
    fn new_switch_and_close_keep_each_tab_separate() {
        let mut a = app();
        assert_eq!(a.tabs.len(), 1);
        a.run("msft");
        a.new_tab(Some(Panel::News), Some("TSLA".into()));
        assert_eq!((a.active, a.ticker.as_str(), a.solo), (1, "TSLA", Some(Panel::News)));
        assert_eq!(a.tab_title(1), "News · TSLA");
        a.switch_tab(0);
        assert_eq!((a.ticker.as_str(), a.solo), ("MSFT", None), "the first tab kept its ticker");
        a.run("nvda");
        a.switch_tab(1);
        assert_eq!(a.ticker, "TSLA", "typing in one tab doesn't change another");
        a.close_tab(1);
        assert_eq!((a.tabs.len(), a.active, a.ticker.as_str()), (1, 0, "NVDA"));
        a.reopen_tab();
        assert_eq!((a.tabs.len(), a.active, a.tab_title(1).as_str()), (2, 1, "News · TSLA"));
        a.close_tab(0);
        a.close_tab(0);
        assert_eq!(a.tabs.len(), 1, "the last tab stays");
    }

    #[test]
    fn closing_a_tab_left_of_the_active_one_keeps_it_active() {
        let mut a = app();
        a.new_tab(None, Some("ETH".into()));
        a.new_tab(None, Some("SOL".into()));
        a.close_tab(0);
        assert_eq!((a.active, a.ticker.as_str()), (1, "SOL"));
        a.close_tab(0);
        assert_eq!((a.active, a.ticker.as_str()), (0, "SOL"));
    }

    #[test]
    fn closing_a_tab_right_of_the_active_one_keeps_it_active() {
        let mut a = app();
        a.new_tab(None, Some("ETH".into()));
        a.new_tab(None, Some("SOL".into()));
        a.switch_tab(0);
        a.run("nvda");
        a.close_tab(2);
        assert_eq!((a.active, a.ticker.as_str()), (0, "NVDA"));
        a.close_tab(0);
        assert_eq!((a.active, a.ticker.as_str()), (0, "ETH"));
    }

    #[test]
    fn moving_tabs_keeps_the_active_one() {
        let mut a = app();
        a.new_tab(None, Some("ETH".into()));
        a.new_tab(None, Some("SOL".into()));
        a.move_tab(-2);
        assert_eq!(a.active, 0);
        assert_eq!(a.tab_title(0), "SOL");
        a.move_tab_to(2, 0);
        assert_eq!((a.active, a.tab_title(0).as_str(), a.tab_title(1).as_str()), (1, "ETH", "SOL"));
        a.cycle_tab(1);
        assert_eq!(a.tab_title(a.active), "AAPL");
        a.cycle_tab(1);
        assert_eq!(a.active, 0, "wraps round");
    }

    #[test]
    fn session_round_trips() {
        let mut a = app();
        a.new_tab(Some(Panel::News), Some("TSLA".into()));
        a.run("supply nvda");
        a.new_tab(None, Some("BTC".into()));
        let lines = a.session();
        assert_eq!(lines, ["dashboard AAPL", "supply NVDA", "dashboard BTC"]);
        let mut b = app();
        b.restore_session(&lines, 1);
        assert_eq!(b.session(), lines);
        assert_eq!(b.active, 1);
        assert!(b.supply.is_some());
    }
}
