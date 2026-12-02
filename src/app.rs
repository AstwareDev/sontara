//! App state and input handling. Drawing lives in `ui.rs`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::{Position, Rect};

use crate::command::{self, Command, Range};
use crate::config::Config;
use crate::data::history::History;
use crate::data::{Feed, FeedState, LiveQuote, Request, Source, Update, crypto};
use crate::keys_form::{FormAction, KeysForm};
use crate::sample;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Watchlist,
    Chart,
    Stats,
    News,
    Movers,
}

impl Panel {
    /// Order used by Tab / Shift+Tab: left to right, top to bottom.
    pub const ORDER: [Panel; 5] = [Panel::Watchlist, Panel::Chart, Panel::Stats, Panel::News, Panel::Movers];
}

pub struct Status {
    pub text: String,
    pub is_error: bool,
}

pub struct App {
    pub config: Config,
    pub focus: Panel,
    /// Selected row in the watchlist.
    pub selected: usize,
    /// Ticker shown in the chart and stats panels.
    pub ticker: String,
    pub range: Range,
    /// Text in the command bar, and whether keys go to it.
    pub input: String,
    pub typing: bool,
    pub show_help: bool,
    pub confirm_quit: bool,
    pub should_quit: bool,
    pub status: Status,
    /// Where each panel was drawn last frame, for mouse clicks.
    pub panel_rects: Vec<(Panel, Rect)>,
    /// Latest live price per symbol (`BTC`, `AAPL`), from the data feeds.
    pub quotes: HashMap<String, LiveQuote>,
    /// State of each live feed, shown at the bottom right.
    pub feeds: HashMap<Feed, FeedState>,
    /// The API key screen, when open.
    pub keys_form: Option<KeysForm>,
    /// Requests for the background side, sent by the main loop.
    pub outbox: Vec<Request>,
    /// Price history per (ticker, range), loaded on demand.
    pub charts: HashMap<(String, Range), Chart>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChartState {
    Loading,
    Ready(History),
    Failed(String),
}

pub struct Chart {
    pub state: ChartState,
    pub at: Instant,
}

impl Chart {
    /// Intraday charts refresh every minute, longer ones every 15 minutes,
    /// and a failed load is retried after 30 seconds.
    fn expired(&self, range: Range) -> bool {
        let max = match (&self.state, range) {
            (ChartState::Loading, _) => Duration::from_secs(30),
            (ChartState::Failed(_), _) => Duration::from_secs(30),
            (ChartState::Ready(_), Range::Day1 | Range::Day5) => Duration::from_secs(60),
            (ChartState::Ready(_), _) => Duration::from_secs(15 * 60),
        };
        self.at.elapsed() > max
    }
}

/// Where a displayed price comes from, so the screen can label it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Live(Source),
    Stale(Source),
    Sample,
}

pub struct Price {
    pub price: f64,
    pub change_pct: f64,
    pub badge: Badge,
}

impl App {
    pub fn new(config: Config) -> Self {
        let ticker = config.watchlist.first().cloned().unwrap_or_else(|| "AAPL".into());
        Self {
            config,
            focus: Panel::Chart,
            selected: 0,
            ticker,
            range: Range::Year1,
            input: String::new(),
            typing: false,
            show_help: false,
            confirm_quit: false,
            should_quit: false,
            status: Status {
                text: "Crypto prices are live. Stocks show sample data (marked ·) until the next update.".into(),
                is_error: false,
            },
            panel_rects: Vec::new(),
            quotes: HashMap::new(),
            feeds: HashMap::new(),
            keys_form: None,
            outbox: Vec::new(),
            charts: HashMap::new(),
        }
    }

    /// Applies one message from the data feeds.
    pub fn on_update(&mut self, u: Update) {
        match u {
            Update::Quote { symbol, price, change_pct, source } => {
                self.quotes.insert(symbol, LiveQuote { price, change_pct, source });
            }
            Update::KeyCheck { key, result } => {
                if let Some(form) = &mut self.keys_form {
                    form.on_check(key, result);
                } else if let Err(e) = result {
                    self.error(e);
                }
            }
            Update::History { symbol, range, result } => {
                let state = match result {
                    Ok(h) => ChartState::Ready(h),
                    Err(e) => ChartState::Failed(e),
                };
                self.charts.insert((symbol, range), Chart { state, at: Instant::now() });
            }
            Update::Feed(feed, state) => {
                let was_down = matches!(self.feeds.get(&feed), Some(FeedState::Down(_)));
                if let FeedState::Down(msg) = &state {
                    self.error(msg.clone());
                } else if was_down && matches!(state, FeedState::Live(_)) {
                    self.info(format!("{} prices are back.", capitalise(feed.name())));
                }
                self.feeds.insert(feed, state);
            }
        }
    }

    /// The best price we have for a symbol. Live while its feed is up and
    /// streaming from the same source; stale if the feed has since dropped
    /// or moved to another source; sample data if no feed has priced it yet.
    pub fn price(&self, symbol: &str) -> Price {
        let key = symbol.trim_end_matches("-USD");
        if let Some(q) = self.quotes.get(key) {
            let feed = if crypto::is_crypto(symbol) { Feed::Crypto } else { Feed::Stocks };
            let live = self.feeds.get(&feed) == Some(&FeedState::Live(q.source));
            let badge = if live { Badge::Live(q.source) } else { Badge::Stale(q.source) };
            return Price { price: q.price, change_pct: q.change_pct, badge };
        }
        let q = sample::quote(symbol);
        Price { price: q.price, change_pct: q.change_pct, badge: Badge::Sample }
    }

    /// Asks for any history the screen needs: the open chart, and the 1-day
    /// chart behind the key stats. Called once per frame; cheap when cached.
    pub fn request_history(&mut self) {
        for range in [self.range, Range::Day1] {
            let key = (self.ticker.clone(), range);
            if self.charts.get(&key).is_some_and(|c| !c.expired(range)) {
                continue;
            }
            // Keep showing the old chart while the new one loads.
            let entry = self.charts.entry(key).or_insert(Chart { state: ChartState::Loading, at: Instant::now() });
            entry.at = Instant::now();
            if matches!(entry.state, ChartState::Failed(_)) {
                entry.state = ChartState::Loading;
            }
            self.outbox.push(Request::History { symbol: self.ticker.clone(), range });
        }
    }

    pub fn chart(&self, range: Range) -> Option<&ChartState> {
        self.charts.get(&(self.ticker.clone(), range)).map(|c| &c.state)
    }

    /// Watchlist plus the open ticker: everything that needs a price.
    fn followed(&self) -> Vec<String> {
        let mut list = self.config.watchlist.clone();
        if !list.contains(&self.ticker) {
            list.push(self.ticker.clone());
        }
        list
    }

    /// Stock symbols the stock feed should follow.
    pub fn stock_symbols(&self) -> Vec<String> {
        self.followed().into_iter().filter(|s| !crypto::is_crypto(s)).collect()
    }

    /// Crypto symbols the feed should follow, from the watchlist and the
    /// ticker that is open.
    pub fn crypto_symbols(&self) -> Vec<String> {
        crypto::symbols_in(&self.followed())
    }

    /// Opens the key screen. On first run it only opens if no keys exist.
    pub fn open_keys(&mut self, first_run: bool) {
        let form = KeysForm::load();
        if first_run && !form.all_missing() {
            self.mark_setup_done();
            return;
        }
        self.keys_form = Some(form);
    }

    fn mark_setup_done(&mut self) {
        if !self.config.setup_done {
            self.config.setup_done = true;
            let _ = self.config.save();
        }
    }

    pub fn on_paste(&mut self, text: &str) {
        if let Some(form) = &mut self.keys_form {
            form.on_paste(text);
        } else {
            if !self.typing {
                self.start_typing("");
            }
            self.input.push_str(text.lines().next().unwrap_or(""));
        }
    }

    pub fn on_key(&mut self, key: KeyEvent) {
        if let Some(form) = &mut self.keys_form {
            let (action, requests) = form.on_key(key);
            if !requests.is_empty() {
                // Keys were saved: the stock feed reconnects with them.
                self.outbox.push(Request::ReloadKeys);
            }
            self.outbox.extend(requests);
            if let FormAction::Close = action {
                self.keys_form = None;
                self.mark_setup_done();
                self.info("Key screen closed. Open it again any time with the keys command.");
            }
            return;
        }
        if self.confirm_quit {
            match key.code {
                KeyCode::Char('q' | 'y') | KeyCode::Enter => self.should_quit = true,
                _ => {
                    self.confirm_quit = false;
                    self.info("Still here.");
                }
            }
            return;
        }
        if self.typing {
            self.on_typing_key(key);
            return;
        }
        if self.show_help {
            // Any key closes help, so nobody gets stuck in it.
            self.show_help = false;
            return;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Char('c') if ctrl => self.should_quit = true,
            KeyCode::Char('k') if ctrl => self.start_typing(""),
            KeyCode::Char('/' | ':') => self.start_typing(""),
            KeyCode::Char('?') => self.show_help = true,
            KeyCode::Char('q') => {
                self.confirm_quit = true;
                self.info("Quit Sontara? Press q again to quit, any other key to stay.");
            }
            KeyCode::Tab => self.cycle_focus(1),
            KeyCode::BackTab => self.cycle_focus(-1),
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            KeyCode::Left if self.focus == Panel::Chart => self.shift_range(-1),
            KeyCode::Right if self.focus == Panel::Chart => self.shift_range(1),
            KeyCode::Enter if self.focus == Panel::Watchlist => self.open_selected(),
            KeyCode::Esc => self.status.text.clear(),
            // Just start typing: letters go straight to the command bar.
            KeyCode::Char(c) if c.is_ascii_alphanumeric() && !ctrl => self.start_typing(&c.to_string()),
            _ => {}
        }
    }

    fn on_typing_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.typing = false;
                self.input.clear();
            }
            KeyCode::Enter => {
                let line = std::mem::take(&mut self.input);
                self.typing = false;
                if !line.trim().is_empty() {
                    self.run(&line);
                }
            }
            KeyCode::Tab => {
                if let Some(s) = command::suggestions(&self.input).first() {
                    self.input = format!("{} ", s.name);
                }
            }
            KeyCode::Backspace => {
                self.input.pop();
            }
            KeyCode::Char(c) => self.input.push(c),
            _ => {}
        }
    }

    pub fn on_mouse(&mut self, m: MouseEvent) {
        let pos = Position::new(m.column, m.row);
        let Some(&(panel, rect)) = self.panel_rects.iter().find(|(_, r)| r.contains(pos)) else {
            return;
        };
        match m.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.focus = panel;
                // Rows start one line below the panel's top border.
                if panel == Panel::Watchlist && m.row > rect.y {
                    let row = (m.row - rect.y - 1) as usize;
                    if row < self.config.watchlist.len() {
                        self.selected = row;
                        self.open_selected();
                    }
                }
            }
            MouseEventKind::ScrollDown if panel == Panel::Watchlist => self.move_selection(1),
            MouseEventKind::ScrollUp if panel == Panel::Watchlist => self.move_selection(-1),
            _ => {}
        }
    }

    pub fn run(&mut self, line: &str) {
        match command::parse(line) {
            Ok(cmd) => self.apply(cmd),
            Err(e) => self.error(e.0),
        }
    }

    fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Open(t) | Command::Crypto(t) => self.open(t),
            Command::Chart(t, r) => {
                self.range = r;
                self.open(t);
            }
            Command::News(t) => {
                self.focus = Panel::News;
                if let Some(t) = t {
                    self.ticker = t;
                }
            }
            Command::WatchAdd(t) => {
                if self.config.watchlist.contains(&t) {
                    self.info(format!("{t} is already on the watchlist."));
                } else {
                    self.config.watchlist.push(t.clone());
                    self.save_config(format!("Added {t} to the watchlist."));
                }
            }
            Command::WatchRemove(t) => {
                let before = self.config.watchlist.len();
                self.config.watchlist.retain(|x| x != &t);
                if self.config.watchlist.len() == before {
                    self.error(format!("{t} isn't on the watchlist."));
                } else {
                    self.selected = self.selected.min(self.config.watchlist.len().saturating_sub(1));
                    self.save_config(format!("Removed {t} from the watchlist."));
                }
            }
            Command::Compare(ts) => self.info(format!("Compare {} is coming in a later step.", ts.join(", "))),
            Command::Movers => self.focus = Panel::Movers,
            Command::Theme(t) if t == "dark" || t == "light" => {
                self.config.theme = t.clone();
                self.save_config(format!("Theme set to {t}."));
            }
            Command::Theme(t) => self.error(format!("Unknown theme \"{t}\". Use dark or light.")),
            Command::Keys => self.open_keys(false),
            Command::Help => self.show_help = true,
            Command::Quit => self.should_quit = true,
        }
    }

    fn open(&mut self, ticker: String) {
        if let Some(i) = self.config.watchlist.iter().position(|t| t == &ticker) {
            self.selected = i;
        }
        self.info(format!("Opened {ticker}."));
        self.ticker = ticker;
        self.focus = Panel::Chart;
    }

    fn open_selected(&mut self) {
        if let Some(t) = self.config.watchlist.get(self.selected).cloned() {
            self.open(t);
        }
    }

    fn start_typing(&mut self, seed: &str) {
        self.typing = true;
        self.input = seed.to_string();
    }

    fn cycle_focus(&mut self, step: isize) {
        let n = Panel::ORDER.len() as isize;
        let i = Panel::ORDER.iter().position(|p| *p == self.focus).unwrap_or(0) as isize;
        self.focus = Panel::ORDER[((i + step).rem_euclid(n)) as usize];
    }

    fn move_selection(&mut self, step: isize) {
        let n = self.config.watchlist.len() as isize;
        if n > 0 {
            self.focus = Panel::Watchlist;
            self.selected = ((self.selected as isize + step).rem_euclid(n)) as usize;
        }
    }

    fn shift_range(&mut self, step: isize) {
        let i = Range::ALL.iter().position(|r| *r == self.range).unwrap_or(0) as isize;
        self.range = Range::ALL[(i + step).clamp(0, Range::ALL.len() as isize - 1) as usize];
    }

    fn save_config(&mut self, ok: String) {
        match self.config.save() {
            Ok(()) => self.info(ok),
            Err(e) => self.error(format!("{ok} But saving failed: {e:#}")),
        }
    }

    fn info(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: false };
    }

    fn error(&mut self, text: impl Into<String>) {
        self.status = Status { text: text.into(), is_error: true };
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}
