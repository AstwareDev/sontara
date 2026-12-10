//! Kimi in the terminal: a chat tab where the model answers as a stream,
//! uses tools over Sontara's own data, and shows widgets (charts, figures,
//! tables, bars, headlines, forecasts) right in the conversation. The
//! forecasts it makes are also drawn as ghost candles on the chart.

use std::cell::Cell;
use std::collections::HashMap;
use std::time::Instant;

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph};
use sontara_core::analyst::{self, Forecast};
use sontara_core::chat::{self, Context, Event, Widget};
use sontara_core::data::history::Candle;

use crate::app::{App, Panel, View};
use crate::data::Request;
use crate::secrets::{self, KeyName};
use crate::ui::{Theme, centered, format_price};

/// Kimi's blue: the dot in its mark.
const KIMI_BLUE: Color = Color::Rgb(23, 131, 255);
/// The one conversation of this terminal process.
const CHAT_ID: u64 = 1;
const EFFORTS: [&str; 4] = ["none", "low", "high", "max"];

/// What `kimi …` can ask for.
#[derive(Debug, Clone, PartialEq)]
pub enum Kimi {
    /// Open the chat.
    Open,
    /// Open it and ask this.
    Ask(String),
    /// Start a new conversation.
    New,
    /// The URL, model, effort and key form.
    Settings,
    /// Take Kimi's forecast off the open ticker's chart.
    Off,
    /// Save the Tavily key for web search.
    Key(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Step {
    Running,
    Done { ok: bool, note: String },
}

#[derive(Debug, Clone, PartialEq)]
enum Entry {
    User(String),
    Text(String),
    Thinking(String),
    Tool { call: String, label: String, state: Step },
    Widget(Box<Widget>),
    Error(String),
}

/// The chat on screen.
pub struct ChatView {
    entries: Vec<Entry>,
    pub input: String,
    pub busy: bool,
    /// Lines scrolled up from the bottom; 0 follows the newest.
    scroll: usize,
    max_scroll: Cell<usize>,
    show_thinking: bool,
    started: Instant,
    /// Kimi's forecasts by ticker, drawn as ghost candles.
    forecasts: HashMap<String, Forecast>,
    form: Option<AiForm>,
}

impl Default for ChatView {
    fn default() -> Self {
        ChatView {
            entries: Vec::new(),
            input: String::new(),
            busy: false,
            scroll: 0,
            max_scroll: Cell::new(0),
            show_thinking: false,
            started: Instant::now(),
            forecasts: HashMap::new(),
            form: None,
        }
    }
}

impl ChatView {
    /// Puts one event of the turn into the conversation.
    fn apply(&mut self, event: Event) {
        match event {
            Event::Text { delta } => match self.entries.last_mut() {
                Some(Entry::Text(s)) => s.push_str(&delta),
                _ => self.entries.push(Entry::Text(delta)),
            },
            Event::Thinking { delta } => match self.entries.last_mut() {
                Some(Entry::Thinking(s)) => s.push_str(&delta),
                _ => self.entries.push(Entry::Thinking(delta)),
            },
            Event::ToolStart { call, label, .. } => {
                self.entries.push(Entry::Tool { call, label, state: Step::Running });
            }
            Event::ToolDone { call, ok, note } => {
                for e in self.entries.iter_mut().rev() {
                    if let Entry::Tool { call: c, state, .. } = e
                        && *c == call
                    {
                        *state = Step::Done { ok, note };
                        break;
                    }
                }
            }
            Event::Widget { widget, .. } => self.entries.push(Entry::Widget(Box::new(widget))),
            Event::Done => self.busy = false,
            Event::Error { message } => {
                self.busy = false;
                self.entries.push(Entry::Error(message));
            }
        }
    }

    fn reset(&mut self) {
        self.entries.clear();
        self.scroll = 0;
        self.busy = false;
    }
}

impl App {
    /// The open ticker's forecast from Kimi, once it has made one.
    pub fn forecast(&self) -> Option<&Forecast> {
        self.chat.forecasts.get(&self.ticker)
    }

    pub fn kimi_command(&mut self, cmd: Kimi) {
        match cmd {
            Kimi::Open => self.open_chat(),
            Kimi::Ask(q) => {
                self.open_chat();
                self.send_chat(q);
            }
            Kimi::New => {
                self.outbox.push(Request::ChatReset { id: CHAT_ID });
                self.chat.reset();
                self.open_chat();
                self.info("New conversation with Kimi.");
            }
            Kimi::Settings => {
                self.open_chat();
                self.chat.form = Some(AiForm::load(&self.config));
            }
            Kimi::Off => {
                self.chat.forecasts.remove(&self.ticker);
                self.info(format!("Kimi's forecast removed from the {} chart.", self.ticker));
            }
            Kimi::Key(key) => match secrets::save(KeyName::Tavily, &key) {
                Ok(()) => self.info("Tavily key saved. Kimi can now search the web."),
                Err(e) => self.error(e),
            },
        }
    }

    fn open_chat(&mut self) {
        self.supply = None;
        self.company = None;
        self.oil = None;
        self.solo = Some(Panel::Chat);
        self.focus = Panel::Chat;
    }

    /// What Kimi should know about the screen.
    fn chat_context(&self) -> Context {
        let price = |s: &str| self.quotes.get(s).map(|q| q.price);
        Context {
            symbol: self.ticker.clone(),
            range: self.range.label().to_string(),
            watchlist: self
                .config
                .watchlist
                .iter()
                .map(|s| chat::Quote {
                    symbol: s.clone(),
                    price: price(s),
                    change_pct: self.quotes.get(s).map(|q| q.change_pct),
                })
                .collect(),
            holdings: self
                .portfolio
                .holdings
                .iter()
                .map(|h| chat::Holding {
                    symbol: h.symbol.clone(),
                    shares: h.shares,
                    avg_cost: h.avg_cost,
                    price: price(&h.symbol),
                })
                .collect(),
            graham: self.graham_value(),
            studies: self.config.studies.clone(),
            contact: self.config.sec_contact(),
        }
    }

    fn send_chat(&mut self, text: String) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        if self.chat.busy {
            return self.info("Kimi is still answering. Esc stops it.");
        }
        // The key is read here, off the draw path, only when a message goes.
        let tavily = secrets::load(KeyName::Tavily).ok().flatten().map(|(k, _)| k);
        let settings = self.config.analyst(tavily);
        self.chat.entries.push(Entry::User(text.clone()));
        self.chat.busy = true;
        self.chat.scroll = 0;
        self.chat.started = Instant::now();
        let context = Box::new(self.chat_context());
        self.outbox.push(Request::Chat { id: CHAT_ID, text, settings, context });
    }

    /// An event from the agent.
    pub fn on_chat(&mut self, id: u64, event: Event) {
        if id != CHAT_ID {
            return;
        }
        if let Event::Widget { widget: Widget::Forecast { forecast, .. }, .. } = &event {
            let symbol = forecast.symbol.clone();
            self.chat.forecasts.insert(symbol.clone(), forecast.clone());
            self.info(format!("Kimi's forecast for {symbol} is on its chart as ghost candles."));
        }
        if let Event::Error { message } = &event {
            self.error(message.clone());
        }
        self.chat.apply(event);
        // The newest text stays in view unless the person scrolled up.
    }

    pub fn chat_paste(&mut self, text: &str) -> bool {
        if let Some(form) = &mut self.chat.form {
            form.paste(text);
            return true;
        }
        if self.solo == Some(Panel::Chat) && !self.typing {
            self.chat.input.push_str(&text.replace(['\r', '\n'], " "));
            return true;
        }
        false
    }

    pub fn chat_scroll(&mut self, lines: isize) {
        let max = self.chat.max_scroll.get();
        let now = self.chat.scroll as isize - lines;
        self.chat.scroll = now.clamp(0, max as isize) as usize;
    }

    /// Keys in the chat tab. True when the key was used here.
    pub fn chat_key(&mut self, key: KeyEvent) -> bool {
        if self.chat.form.is_some() {
            self.form_key(key);
            return true;
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        match key.code {
            KeyCode::Char('c') if ctrl && self.chat.busy => self.stop_chat(),
            KeyCode::Char('e') if ctrl => {
                self.chat.show_thinking = !self.chat.show_thinking;
                let on = if self.chat.show_thinking { "shown" } else { "hidden" };
                self.info(format!("Kimi's reasoning is {on}."));
            }
            KeyCode::Char('n') if ctrl => self.kimi_command(Kimi::New),
            KeyCode::Char('o') if ctrl => self.kimi_command(Kimi::Settings),
            KeyCode::Char('u') if ctrl => self.chat.input.clear(),
            KeyCode::Char('w') if ctrl && !self.chat.input.is_empty() => {
                let trimmed = self.chat.input.trim_end().len();
                let cut = self.chat.input[..trimmed].rfind(' ').map_or(0, |i| i + 1);
                self.chat.input.truncate(cut);
            }
            // Everything else with Ctrl or Alt belongs to the app (tabs, the palette).
            _ if ctrl || alt => return false,
            KeyCode::F(_) | KeyCode::Tab | KeyCode::BackTab => return false,
            KeyCode::Esc => {
                if self.chat.busy {
                    self.stop_chat();
                } else if !self.chat.input.is_empty() {
                    self.chat.input.clear();
                } else {
                    self.go_view(View::Dash);
                }
            }
            KeyCode::Enter => {
                let text = std::mem::take(&mut self.chat.input);
                if let Some(cmd) = text.strip_prefix('/').or_else(|| text.strip_prefix(':')) {
                    self.run(cmd);
                } else if self.chat.busy {
                    self.chat.input = text;
                    self.info("Kimi is still answering. Esc stops it.");
                } else {
                    self.send_chat(text);
                }
            }
            KeyCode::Backspace => {
                self.chat.input.pop();
            }
            KeyCode::PageUp => self.chat_scroll(10),
            KeyCode::PageDown => self.chat_scroll(-10),
            KeyCode::Up => self.chat_scroll(1),
            KeyCode::Down => self.chat_scroll(-1),
            KeyCode::Home => self.chat_scroll(isize::MAX / 2),
            KeyCode::End => self.chat.scroll = 0,
            KeyCode::Char(c) => {
                if self.chat.input.is_empty() && (c == '/' || c == ':') {
                    return false;
                }
                self.chat.input.push(c);
            }
            _ => {}
        }
        true
    }

    fn stop_chat(&mut self) {
        self.outbox.push(Request::ChatStop { id: CHAT_ID });
        self.chat.busy = false;
        self.info("Stopped.");
    }

    fn form_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        let Some(form) = self.chat.form.as_mut() else { return };
        match key.code {
            KeyCode::Esc => self.chat.form = None,
            KeyCode::Enter => self.save_form(),
            KeyCode::Tab | KeyCode::Down => form.field = (form.field + 1) % AiForm::FIELDS,
            KeyCode::BackTab | KeyCode::Up => form.field = (form.field + AiForm::FIELDS - 1) % AiForm::FIELDS,
            KeyCode::Left => form.step(-1),
            KeyCode::Right => form.step(1),
            KeyCode::Char('u') if ctrl => form.text().clear(),
            KeyCode::Backspace => {
                form.text().pop();
            }
            KeyCode::Char(c) if !ctrl => form.type_char(c),
            _ => {}
        }
    }

    fn save_form(&mut self) {
        let Some(form) = self.chat.form.take() else { return };
        self.config.ai_url = form.url.trim().trim_end_matches('/').to_string();
        self.config.ai_model = form.model.trim().to_string();
        self.config.ai_effort = EFFORTS[form.effort].to_string();
        self.config.ai_bars = form.bars;
        let key = form.tavily.trim();
        let mut msg = "Kimi settings saved.".to_string();
        if !key.is_empty() {
            match secrets::save(KeyName::Tavily, key) {
                Ok(()) => msg.push_str(" Web search key saved."),
                Err(e) => return self.error(format!("Could not save the Tavily key: {e}")),
            }
        }
        match self.config.save() {
            Ok(()) => self.info(msg),
            Err(e) => self.error(format!("Could not save settings: {e:#}")),
        }
    }
}

/// The Kimi settings form: where it lives, which model, how hard it thinks.
pub struct AiForm {
    field: usize,
    url: String,
    model: String,
    effort: usize,
    bars: usize,
    tavily: String,
    has_key: bool,
}

impl AiForm {
    const FIELDS: usize = 5;

    fn load(c: &sontara_core::config::Config) -> Self {
        AiForm {
            field: 0,
            url: c.ai_url.clone(),
            model: c.ai_model.clone(),
            effort: EFFORTS.iter().position(|e| *e == c.ai_effort).unwrap_or(1),
            bars: c.ai_bars.clamp(1, analyst::MAX_BARS),
            tavily: String::new(),
            has_key: secrets::load(KeyName::Tavily).ok().flatten().is_some(),
        }
    }

    /// The text field the cursor is in (the others have none).
    fn text(&mut self) -> &mut String {
        match self.field {
            0 => &mut self.url,
            1 => &mut self.model,
            _ => &mut self.tavily,
        }
    }

    fn type_char(&mut self, c: char) {
        match self.field {
            2 => {}
            3 => {
                if let Some(d) = c.to_digit(10) {
                    let n = if self.bars >= 10 { d as usize } else { self.bars * 10 + d as usize };
                    self.bars = n.clamp(1, analyst::MAX_BARS);
                }
            }
            _ => self.text().push(c),
        }
    }

    fn step(&mut self, by: isize) {
        match self.field {
            2 => self.effort = (self.effort as isize + by).rem_euclid(EFFORTS.len() as isize) as usize,
            3 => self.bars = (self.bars as isize + by).clamp(1, analyst::MAX_BARS as isize) as usize,
            _ => {}
        }
    }

    fn paste(&mut self, s: &str) {
        if matches!(self.field, 0 | 1 | 4) {
            self.text().push_str(s.lines().next().unwrap_or("").trim());
        }
    }
}

// --- drawing ---------------------------------------------------------------

pub fn title(app: &App) -> Line<'static> {
    let c = &app.config;
    Line::from(vec![
        Span::raw(" "),
        Span::raw("K").bold(),
        Span::styled("●", Style::new().fg(KIMI_BLUE)),
        Span::raw(format!(
            " Kimi · {} · {} effort ",
            c.ai_model.rsplit('/').next().unwrap_or(&c.ai_model),
            c.ai_effort
        )),
    ])
}

pub fn draw(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let [body, input, hint] =
        Layout::vertical([Constraint::Min(3), Constraint::Length(3), Constraint::Length(1)]).areas(area);
    draw_transcript(f, app, t, body);
    draw_input(f, app, t, input);
    let key = |k: &'static str, what: &'static str| {
        [
            Span::styled(format!(" {k} "), Style::new().fg(t.chip_fg).bg(t.chip_bg)),
            Span::styled(format!(" {what}  "), t.dim),
        ]
    };
    let mut spans: Vec<Span> = Vec::new();
    spans.extend(key("Enter", "send"));
    spans.extend(key("Esc", if app.chat.busy { "stop" } else { "back" }));
    spans.extend(key("PgUp/PgDn", "scroll"));
    spans.extend(key("Ctrl+E", if app.chat.show_thinking { "hide reasoning" } else { "show reasoning" }));
    spans.extend(key("Ctrl+N", "new chat"));
    spans.extend(key("Ctrl+O", "settings"));
    f.render_widget(Paragraph::new(Line::from(spans)), hint);
    if let Some(form) = &app.chat.form {
        draw_form(f, form, t);
    }
}

fn draw_input(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let busy = app.chat.busy;
    let title = if busy {
        let spin = app.anim.spinner(Instant::now());
        format!(" {}Kimi is working · {}s ", spin, app.chat.started.elapsed().as_secs())
    } else {
        " Ask Kimi ".to_string()
    };
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(if busy { t.border } else { t.focus }))
        .style(Style::new().bg(t.raised))
        .title(title.fg(t.title).bold());
    let inner = block.inner(area);
    f.render_widget(block, area);
    let room = (inner.width as usize).saturating_sub(3);
    let line = if app.chat.input.is_empty() {
        Line::from(vec![
            Span::styled("› ", t.accent),
            Span::styled("Ask about a chart, the news, the macro picture or your portfolio…", t.dim),
        ])
    } else {
        let chars: Vec<char> = app.chat.input.chars().collect();
        let from = chars.len().saturating_sub(room);
        let shown: String = chars[from..].iter().collect();
        Line::from(vec![Span::styled("› ", t.accent), Span::styled(shown, t.text), Span::styled("▌", t.accent)])
    };
    f.render_widget(Paragraph::new(line), inner);
}

fn draw_transcript(f: &mut Frame, app: &App, t: &Theme, area: Rect) {
    let width = area.width.saturating_sub(1).max(20) as usize;
    let lines = transcript(app, t, width);
    let h = area.height as usize;
    let max = lines.len().saturating_sub(h);
    app.chat.max_scroll.set(max);
    let scroll = app.chat.scroll.min(max);
    let start = max - scroll;
    let shown: Vec<Line> = lines.into_iter().skip(start).take(h).collect();
    f.render_widget(Paragraph::new(shown), area);
    if max > 0 {
        // A thin scroll thumb on the right edge.
        let x = area.x + area.width - 1;
        let thumb = ((h * h) / (h + max)).clamp(1, h);
        let top = (start * (h - thumb)) / max;
        for i in 0..thumb {
            f.buffer_mut()[(x, area.y + (top + i) as u16)].set_char('▐').set_fg(t.border);
        }
    }
}

fn mark(t: &Theme) -> Vec<Span<'static>> {
    vec![Span::styled("K", Style::new().fg(t.title).bold()), Span::styled("●", Style::new().fg(KIMI_BLUE))]
}

fn empty_state(t: &Theme) -> Vec<Line<'static>> {
    let mut v = vec![Line::raw(""), Line::raw("")];
    let mut head = vec![Span::raw("  ")];
    head.extend(mark(t));
    head.push(Span::styled("  Ask Kimi", Style::new().fg(t.title).bold()));
    v.push(Line::from(head));
    v.push(Line::styled("  An assistant that can read your charts, theories, news, macro data and portfolio,", t.dim));
    v.push(Line::styled("  search the web, and show what it finds right here.", t.dim));
    v.push(Line::raw(""));
    for s in [
        "Analyse the chart on screen and forecast the next candles",
        "What is moving my watchlist today, and why?",
        "Compare oil reserves across Europe and chart the biggest",
        "How is my portfolio doing against the market?",
        "What does the macro picture say about inflation and jobs?",
    ] {
        v.push(Line::from(vec![Span::styled("  › ", t.accent), Span::styled(s, t.text)]));
    }
    v.push(Line::raw(""));
    v.push(Line::styled("  Forecasts are a model's best guess, not advice or a promise.", t.dim));
    v
}

/// The whole conversation as lines, `width` wide.
fn transcript(app: &App, t: &Theme, width: usize) -> Vec<Line<'static>> {
    let c = &app.chat;
    if c.entries.is_empty() {
        return empty_state(t);
    }
    let now = Instant::now();
    let spin = {
        let s = app.anim.spinner(now);
        if s.is_empty() { "… " } else { s }
    };
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut in_answer = false;
    let n = c.entries.len();
    for (i, e) in c.entries.iter().enumerate() {
        match e {
            Entry::User(text) => {
                in_answer = false;
                if !out.is_empty() {
                    out.push(Line::raw(""));
                }
                let toks = vec![(text.clone(), Style::new().fg(t.title))];
                out.extend(wrap(toks, width, "› ", "  ", Style::new().fg(t.accent).bold()));
                out.push(Line::raw(""));
            }
            _ if !in_answer => {
                in_answer = true;
                let mut head = mark(t);
                head.push(Span::styled(" Kimi", Style::new().fg(t.subtitle).bold()));
                out.push(Line::from(head));
                render_entry(&mut out, e, i + 1 == n, c, app, t, width, spin);
            }
            _ => render_entry(&mut out, e, i + 1 == n, c, app, t, width, spin),
        }
    }
    if c.busy && !matches!(c.entries.last(), Some(Entry::Tool { state: Step::Running, .. })) {
        let thinking = matches!(c.entries.last(), Some(Entry::User(_) | Entry::Tool { .. } | Entry::Widget(_)));
        if thinking {
            out.push(Line::styled(format!("{spin}thinking…"), t.dim));
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_entry(
    out: &mut Vec<Line<'static>>,
    e: &Entry,
    last: bool,
    c: &ChatView,
    _app: &App,
    t: &Theme,
    width: usize,
    spin: &str,
) {
    match e {
        Entry::User(_) => {}
        Entry::Text(s) => out.extend(markdown(s, width, t)),
        Entry::Thinking(s) => {
            if c.show_thinking {
                let toks = vec![(s.trim().to_string(), Style::new().fg(t.dim).italic())];
                out.extend(wrap(toks, width, "┆ ", "┆ ", Style::new().fg(t.dim)));
            } else if last && c.busy {
                out.push(Line::styled(format!("{spin}thinking…"), t.dim));
            }
        }
        Entry::Tool { label, state, .. } => {
            let (glyph, style, note) = match state {
                Step::Running => (spin.to_string(), Style::new().fg(t.accent), String::new()),
                Step::Done { ok: true, note } => ("✓ ".to_string(), Style::new().fg(t.up), note.clone()),
                Step::Done { ok: false, note } => ("✗ ".to_string(), Style::new().fg(t.down), note.clone()),
            };
            let mut spans = vec![Span::styled(glyph, style), Span::styled(label.clone(), t.dim)];
            if !note.is_empty() {
                let room = width.saturating_sub(w(label) + 6);
                spans.push(Span::styled(format!(" · {}", clip(&note, room)), Style::new().fg(t.dim)));
            }
            out.push(Line::from(spans));
        }
        Entry::Widget(wd) => {
            if out.last().is_some_and(|l| !l.spans.is_empty()) {
                out.push(Line::raw(""));
            }
            out.extend(widget(wd, width, t));
            out.push(Line::raw(""));
        }
        Entry::Error(m) => {
            let toks = vec![(m.clone(), Style::new().fg(t.down))];
            out.extend(wrap(toks, width, "✗ ", "  ", Style::new().fg(t.down).bold()));
            out.push(Line::styled("  Check the URL and model in settings (Ctrl+O), then ask again.", t.dim));
        }
    }
}

fn draw_form(f: &mut Frame, form: &AiForm, t: &Theme) {
    let area = centered(f.area(), 78, 20);
    let mut lines = vec![
        Line::styled("Kimi settings", Style::new().fg(t.title).bold()),
        Line::styled("Any OpenAI-compatible gateway works. Saved to your config; the key goes in the keyring.", t.dim),
        Line::raw(""),
    ];
    let row = |i: usize, label: &str, value: Vec<Span<'static>>| {
        let here = i == form.field;
        let mut spans = vec![
            Span::styled(if here { "› " } else { "  " }, t.accent),
            Span::styled(format!("{label:<16}"), Style::new().fg(if here { t.title } else { t.text }).bold()),
        ];
        spans.extend(value);
        Line::from(spans)
    };
    let text = |s: &str, here: bool| vec![Span::styled(format!("{s}{}", if here { "▌" } else { "" }), t.text)];
    lines.push(row(0, "Gateway URL", text(&form.url, form.field == 0)));
    lines.push(row(1, "Model", text(&form.model, form.field == 1)));
    let efforts: Vec<Span> = EFFORTS
        .iter()
        .enumerate()
        .flat_map(|(i, e)| {
            let on = i == form.effort;
            [Span::styled(
                format!(" {e} "),
                if on { Style::new().fg(t.chip_fg).bg(t.chip_bg).bold() } else { Style::new().fg(t.dim) },
            )]
        })
        .collect();
    lines.push(row(2, "Reasoning effort", efforts));
    lines.push(row(
        3,
        "Forecast candles",
        vec![
            Span::styled(format!("{}", form.bars), t.text),
            Span::styled(format!("  (1 to {})", analyst::MAX_BARS), t.dim),
        ],
    ));
    let key = if form.tavily.is_empty() {
        let state = if form.has_key { "saved (type to replace)" } else { "not set" };
        vec![Span::styled(format!("{state}{}", if form.field == 4 { "▌" } else { "" }), t.dim)]
    } else {
        vec![Span::styled(format!("{}▌", secrets::mask(&form.tavily)), t.text)]
    };
    lines.push(row(4, "Tavily key", key));
    lines.push(Line::raw(""));
    lines.push(Line::styled(" Web search (optional) ", Style::new().fg(t.accent).bold()));
    for s in [
        "Kimi can search the web through Tavily. Make a free account at tavily.com,",
        "copy the key that starts with tvly-, and paste it above.",
    ] {
        lines.push(Line::styled(format!("  {s}"), t.text));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::styled(" Tab ", Style::new().fg(t.chip_fg).bg(t.chip_bg)),
        Span::styled(" next  ", t.text),
        Span::styled(" ←/→ ", Style::new().fg(t.chip_fg).bg(t.chip_bg)),
        Span::styled(" change  ", t.text),
        Span::styled(" Enter ", Style::new().fg(t.chip_fg).bg(t.chip_bg)),
        Span::styled(" save  ", t.text),
        Span::styled(" Esc ", Style::new().fg(t.chip_fg).bg(t.chip_bg)),
        Span::styled(" cancel", t.text),
    ]));
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(KIMI_BLUE))
        .style(Style::new().bg(t.raised))
        .padding(ratatui::widgets::Padding::horizontal(1))
        .title(" Kimi ".fg(t.title).bold());
    f.render_widget(Clear, area);
    let inner = block.inner(area);
    f.render_widget(block, area);
    f.render_widget(Paragraph::new(lines), inner);
}

// --- text helpers ------------------------------------------------------------

fn w(s: &str) -> usize {
    Span::raw(s).width()
}

/// `s` cut to `n` columns, with an ellipsis when it was longer.
fn clip(s: &str, n: usize) -> String {
    if w(s) <= n {
        return s.to_string();
    }
    let mut out = String::new();
    for ch in s.chars() {
        if w(&out) + w(ch.encode_utf8(&mut [0; 4])) + 1 > n {
            break;
        }
        out.push(ch);
    }
    out.push('…');
    out
}

fn pad(s: &str, n: usize) -> String {
    let len = w(s);
    if len >= n { s.to_string() } else { format!("{s}{}", " ".repeat(n - len)) }
}

fn pad_left(s: &str, n: usize) -> String {
    let len = w(s);
    if len >= n { s.to_string() } else { format!("{}{s}", " ".repeat(n - len)) }
}

/// Words of styled text, wrapped to `width`; the first line starts with
/// `first`, the others with `rest`.
fn wrap(tokens: Vec<(String, Style)>, width: usize, first: &str, rest: &str, prefix: Style) -> Vec<Line<'static>> {
    let mut lines: Vec<Line<'static>> = Vec::new();
    let mut cur: Vec<Span<'static>> = vec![Span::styled(first.to_string(), prefix)];
    let mut used = w(first);
    let mut fresh = true;
    // Whether a space comes before the next word: tokens that touch (bold
    // then a full stop) stay together.
    let mut gap = false;
    for (text, style) in tokens {
        if text.starts_with(' ') {
            gap = true;
        }
        let ends_open = text.ends_with(' ');
        let words: Vec<&str> = text.split(' ').filter(|s| !s.is_empty()).collect();
        let count = words.len();
        for (n, word) in words.into_iter().enumerate() {
            let mut word = word.to_string();
            loop {
                let sp = usize::from(!fresh && gap);
                let need = w(&word) + sp;
                if used + need <= width {
                    if sp == 1 {
                        cur.push(Span::raw(" "));
                    }
                    used += need;
                    cur.push(Span::styled(word, style));
                    fresh = false;
                    break;
                }
                if !fresh {
                    lines.push(Line::from(std::mem::take(&mut cur)));
                    cur = vec![Span::styled(rest.to_string(), prefix)];
                    used = w(rest);
                    fresh = true;
                    continue;
                }
                // A word longer than the line: cut it.
                let room = width.saturating_sub(used).max(1);
                let mut head = String::new();
                let mut tail = String::new();
                for ch in word.chars() {
                    if tail.is_empty() && w(&head) + w(ch.encode_utf8(&mut [0; 4])) <= room {
                        head.push(ch);
                    } else {
                        tail.push(ch);
                    }
                }
                cur.push(Span::styled(head, style));
                lines.push(Line::from(std::mem::take(&mut cur)));
                cur = vec![Span::styled(rest.to_string(), prefix)];
                used = w(rest);
                word = tail;
                if word.is_empty() {
                    break;
                }
            }
            gap = n + 1 < count || ends_open;
        }
    }
    lines.push(Line::from(cur));
    lines
}

/// `**bold**` and `code` inside one line.
fn inline(s: &str, base: Style, t: &Theme) -> Vec<(String, Style)> {
    let mut out: Vec<(String, Style)> = Vec::new();
    let (mut bold, mut code) = (false, false);
    let mut buf = String::new();
    let style = |bold: bool, code: bool| {
        if code {
            Style::new().fg(t.accent)
        } else if bold {
            base.bold().fg(t.title)
        } else {
            base
        }
    };
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let ch = chars[i];
        if ch == '`' {
            if !buf.is_empty() {
                out.push((std::mem::take(&mut buf), style(bold, code)));
            }
            code = !code;
        } else if ch == '*' && !code && chars.get(i + 1) == Some(&'*') {
            if !buf.is_empty() {
                out.push((std::mem::take(&mut buf), style(bold, code)));
            }
            bold = !bold;
            i += 1;
        } else {
            buf.push(ch);
        }
        i += 1;
    }
    if !buf.is_empty() {
        out.push((buf, style(bold, code)));
    }
    out
}

/// Answers are Markdown: headings, lists, quotes, code, tables.
fn markdown(text: &str, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let mut out: Vec<Line<'static>> = Vec::new();
    let mut fence = false;
    let mut table: Vec<Vec<String>> = Vec::new();
    let flush = |table: &mut Vec<Vec<String>>, out: &mut Vec<Line<'static>>| {
        if table.is_empty() {
            return;
        }
        let cols = table.remove(0);
        out.extend(table_lines(&cols, table, width, t));
        table.clear();
    };
    for raw in text.lines() {
        let line = raw.trim_end();
        if line.trim_start().starts_with("```") {
            flush(&mut table, &mut out);
            fence = !fence;
            continue;
        }
        if fence {
            out.push(Line::styled(format!("  {}", clip(line, width.saturating_sub(2))), Style::new().fg(t.accent)));
            continue;
        }
        let tl = line.trim();
        if tl.starts_with('|') && tl.matches('|').count() >= 2 {
            let cells: Vec<String> = tl.trim_matches('|').split('|').map(|c| c.trim().to_string()).collect();
            let rule = cells.iter().all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')));
            if !rule {
                table.push(cells);
            }
            continue;
        }
        flush(&mut table, &mut out);
        if tl.is_empty() {
            if out.last().is_some_and(|l| !l.spans.is_empty()) {
                out.push(Line::raw(""));
            }
        } else if let Some(h) = tl.trim_start_matches('#').strip_prefix(' ').filter(|_| tl.starts_with('#')) {
            let toks = inline(h, Style::new().fg(t.title).bold(), t);
            out.extend(wrap(toks, width, "", "", Style::new()));
        } else if let Some(item) =
            tl.strip_prefix("- ").or_else(|| tl.strip_prefix("* ")).or_else(|| tl.strip_prefix("• "))
        {
            let indent = " ".repeat(line.len() - line.trim_start().len());
            let toks = inline(item, Style::new().fg(t.text), t);
            out.extend(wrap(toks, width, &format!("{indent}• "), &format!("{indent}  "), Style::new().fg(t.dim)));
        } else if let Some((num, item)) =
            tl.split_once(". ").filter(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
        {
            let toks = inline(item, Style::new().fg(t.text), t);
            out.extend(wrap(toks, width, &format!("{num}. "), &" ".repeat(num.len() + 2), Style::new().fg(t.dim)));
        } else if let Some(q) = tl.strip_prefix("> ") {
            let toks = inline(q, Style::new().fg(t.dim), t);
            out.extend(wrap(toks, width, "▎ ", "▎ ", Style::new().fg(t.border)));
        } else if tl.chars().all(|c| c == '-' || c == '*' || c == '_') && tl.len() >= 3 {
            out.push(Line::styled("─".repeat(width.min(40)), Style::new().fg(t.border)));
        } else {
            out.extend(wrap(inline(tl, Style::new().fg(t.text), t), width, "", "", Style::new()));
        }
    }
    flush(&mut table, &mut out);
    while out.last().is_some_and(|l| l.spans.is_empty()) {
        out.pop();
    }
    out
}

// --- widgets --------------------------------------------------------------------

fn widget(wd: &Widget, width: usize, t: &Theme) -> Vec<Line<'static>> {
    let head = |title: &str| {
        Line::from(vec![
            Span::styled("▍", Style::new().fg(KIMI_BLUE)),
            Span::styled(format!(" {title}"), Style::new().fg(t.title).bold()),
        ])
    };
    let mut out = Vec::new();
    match wd {
        Widget::Chart { symbol, range, candles, levels, title } => {
            let name = if title.is_empty() { format!("{symbol} · {range}") } else { title.clone() };
            out.push(head(&name));
            let lv: Vec<(f64, String)> = levels.iter().map(|l| (l.price, l.label.clone())).collect();
            out.extend(candle_rows(candles, &[], &lv, range, width, 11, t));
            for (p, label) in &lv {
                out.push(Line::from(vec![
                    Span::styled("  ┄ ", Style::new().fg(t.graham)),
                    Span::styled(format!("{label} "), t.text),
                    Span::styled(format_price(*p), t.dim),
                ]));
            }
        }
        Widget::Metrics { title, items } => {
            out.push(head(title));
            let cols = (width / 22).clamp(1, 4);
            let cell = width / cols;
            for row in items.chunks(cols) {
                let mut l1 = Vec::new();
                let mut l2 = Vec::new();
                for m in row {
                    let tone = match m.tone.as_str() {
                        "up" => t.up,
                        "down" => t.down,
                        _ => t.text,
                    };
                    l1.push(Span::styled(pad(&clip(&m.label, cell - 2), cell), t.dim));
                    let value = clip(&m.value, cell - 2);
                    let note = if m.note.is_empty() { String::new() } else { format!(" {}", m.note) };
                    let note = clip(&note, (cell - 2).saturating_sub(w(&value)));
                    let used = w(&value) + w(&note);
                    l2.push(Span::styled(value, Style::new().fg(tone).bold()));
                    l2.push(Span::styled(note, t.dim));
                    l2.push(Span::raw(" ".repeat(cell.saturating_sub(used))));
                }
                out.push(Line::from(l1));
                out.push(Line::from(l2));
            }
        }
        Widget::Table { title, columns, rows } => {
            out.push(head(title));
            out.extend(table_lines(columns, rows, width, t));
        }
        Widget::Bars { title, unit, items } => {
            out.push(head(&if unit.is_empty() { title.clone() } else { format!("{title} ({unit})") }));
            let lw = items.iter().map(|b| w(&b.label)).max().unwrap_or(0).min(18);
            let vals: Vec<String> = items.iter().map(|b| num(b.value)).collect();
            let vw = vals.iter().map(|v| w(v)).max().unwrap_or(0);
            let room = width.saturating_sub(lw + vw + 4).clamp(4, (width * 6 / 10).max(4));
            let top = items.iter().map(|b| b.value.abs()).fold(0.0, f64::max).max(f64::MIN_POSITIVE);
            for (b, v) in items.iter().zip(&vals) {
                let color = if b.value < 0.0 { t.down } else { KIMI_BLUE };
                let mut spans = vec![
                    Span::styled(pad(&clip(&b.label, lw), lw), t.text),
                    Span::raw(" "),
                    Span::styled(bar(b.value.abs() / top, room), Style::new().fg(color)),
                    Span::raw(" "),
                    Span::styled(pad_left(v, vw), Style::new().fg(t.title).bold()),
                ];
                if !b.note.is_empty() {
                    let left = width.saturating_sub(lw + room + vw + 3);
                    spans.push(Span::styled(format!(" {}", clip(&b.note, left.saturating_sub(1))), t.dim));
                }
                out.push(Line::from(spans));
            }
        }
        Widget::News { symbol, items } => {
            out.push(head(&format!("Headlines · {symbol}")));
            for s in items {
                let when = chrono::DateTime::from_timestamp(s.time, 0)
                    .map(|d| d.with_timezone(&chrono::Local).format("%b %d %H:%M").to_string())
                    .unwrap_or_default();
                let toks =
                    vec![(s.title.clone(), Style::new().fg(t.text)), (format!("· {}", s.publisher), t.dim.into())];
                out.extend(wrap(toks, width, &format!("{when}  "), &" ".repeat(when.len() + 2), t.dim.into()));
            }
        }
        Widget::Forecast { forecast: fc, last_close, recent } => {
            let tone = match fc.bias {
                analyst::Bias::Up => t.up,
                analyst::Bias::Down => t.down,
                analyst::Bias::Sideways => t.accent,
            };
            let end = fc.candles.last().map_or(*last_close, |c| c.c);
            out.push(Line::from(vec![
                Span::styled("▍", Style::new().fg(KIMI_BLUE)),
                Span::styled(format!(" {} ", fc.symbol), Style::new().fg(t.title).bold()),
                Span::styled(format!("leans {}", fc.bias.word()), Style::new().fg(tone).bold()),
                Span::styled(
                    format!(
                        " · {}% sure · {} bars end near {} (last {})",
                        fc.confidence,
                        fc.candles.len(),
                        format_price(end),
                        format_price(*last_close)
                    ),
                    t.dim,
                ),
            ]));
            out.extend(candle_rows(recent, &fc.candles, &[], "1y", width, 11, t));
            out.extend(wrap(vec![(fc.summary.clone(), Style::new().fg(t.text))], width, "", "", Style::new()));
            for (title, list, color) in [("Why", &fc.reasons, t.dim), ("What could go wrong", &fc.risks, t.down)] {
                if list.is_empty() {
                    continue;
                }
                out.push(Line::styled(title, Style::new().fg(t.subtitle).bold()));
                for r in list {
                    out.extend(wrap(
                        vec![(r.clone(), Style::new().fg(t.text))],
                        width,
                        "  • ",
                        "    ",
                        Style::new().fg(color),
                    ));
                }
            }
            out.push(Line::styled(
                "A model's guess, not advice or a promise. The ghost candles are one possible path.",
                t.dim,
            ));
        }
    }
    out
}

fn num(v: f64) -> String {
    let a = v.abs();
    if a >= 1e12 {
        format!("{:.2}T", v / 1e12)
    } else if a >= 1e9 {
        format!("{:.2}B", v / 1e9)
    } else if a >= 1e6 {
        format!("{:.2}M", v / 1e6)
    } else if a >= 1e4 {
        format!("{:.1}k", v / 1e3)
    } else if (v - v.round()).abs() < 0.005 {
        format!("{v:.0}")
    } else {
        format!("{v:.2}")
    }
}

/// A bar `frac` (0 to 1) of `room` columns, with eighths at the end.
fn bar(frac: f64, room: usize) -> String {
    const PARTS: [char; 8] = [' ', '▏', '▎', '▍', '▌', '▋', '▊', '▉'];
    let eighths = (frac.clamp(0.0, 1.0) * room as f64 * 8.0).round() as usize;
    let mut s = "█".repeat(eighths / 8);
    if !eighths.is_multiple_of(8) {
        s.push(PARTS[eighths % 8]);
    }
    pad(&s, room)
}

fn table_lines(columns: &[String], rows: &[Vec<String>], width: usize, t: &Theme) -> Vec<Line<'static>> {
    let n = columns.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
    if n == 0 {
        return Vec::new();
    }
    let cell = |r: &[String], i: usize| r.get(i).cloned().unwrap_or_default();
    let mut widths: Vec<usize> =
        (0..n).map(|i| rows.iter().map(|r| w(&cell(r, i))).chain([w(&cell(columns, i))]).max().unwrap_or(1)).collect();
    // Too wide: the widest column gives way first.
    let gaps = 2 * (n - 1);
    while widths.iter().sum::<usize>() + gaps > width {
        let (i, &widest) = widths.iter().enumerate().max_by_key(|(_, v)| **v).unwrap();
        if widest <= 4 {
            break;
        }
        widths[i] -= 1;
    }
    let numeric = |s: &str| {
        s.trim_start_matches(['+', '-', '−', '$', '€', '£']).chars().next().is_some_and(|c| c.is_ascii_digit())
    };
    let mut out = Vec::new();
    let head: Vec<Span> = (0..n)
        .flat_map(|i| {
            [
                Span::styled(pad(&clip(&cell(columns, i), widths[i]), widths[i]), Style::new().fg(t.subtitle).bold()),
                Span::raw("  "),
            ]
        })
        .collect();
    out.push(Line::from(head));
    out.push(Line::styled("─".repeat((widths.iter().sum::<usize>() + gaps).min(width)), Style::new().fg(t.border)));
    for r in rows {
        let mut spans = Vec::new();
        for (i, wd) in widths.iter().enumerate() {
            let text = cell(r, i);
            let color = if text.starts_with('+') && numeric(&text) {
                t.up
            } else if (text.starts_with('-') || text.starts_with('−')) && numeric(&text) {
                t.down
            } else {
                t.text
            };
            let shown = clip(&text, *wd);
            let shown = if i > 0 && numeric(&text) { pad_left(&shown, *wd) } else { pad(&shown, *wd) };
            spans.push(Span::styled(shown, Style::new().fg(color)));
            spans.push(Span::raw("  "));
        }
        out.push(Line::from(spans));
    }
    out
}

/// Candles as text: a column each, wicks thin, bodies solid. Ghost candles
/// (a forecast) continue to the right, see-through, in the accent colour.
fn candle_rows(
    candles: &[Candle],
    ghosts: &[Candle],
    levels: &[(f64, String)],
    range: &str,
    width: usize,
    height: usize,
    t: &Theme,
) -> Vec<Line<'static>> {
    if candles.is_empty() {
        return vec![Line::styled("  (no candles)", t.dim)];
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for c in candles.iter().chain(ghosts) {
        lo = lo.min(c.l);
        hi = hi.max(c.h);
    }
    let span = (hi - lo).max(f64::EPSILON);
    for (p, _) in levels {
        if *p >= lo - span * 0.25 && *p <= hi + span * 0.25 {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    let pad_by = (hi - lo) * 0.04;
    let (lo, hi) = (lo - pad_by, hi + pad_by);
    let labels: Vec<String> = [hi, (hi + lo) / 2.0, lo].iter().map(|p| format_price(*p)).collect();
    let lw = labels.iter().map(|l| w(l)).max().unwrap_or(0) + 1;
    let plot = width.saturating_sub(lw + 1).max(8);
    // One column per candle; airy (a gap between) when there is room.
    let total = candles.len() + ghosts.len();
    let step = if total * 2 <= plot { 2 } else { 1 };
    let fit = plot / step;
    let g = ghosts.len().min(fit / 2);
    let real = candles.len().min(fit.saturating_sub(g));
    let shown_real = &candles[candles.len() - real..];
    let shown_ghosts = &ghosts[..g];
    let row_of = |p: f64| (((hi - p) / (hi - lo)) * height as f64).floor().clamp(0.0, (height - 1) as f64) as usize;
    let mut grid = vec![vec![(' ', t.text); plot]; height];
    for (p, _) in levels {
        if *p >= lo && *p <= hi {
            let r = row_of(*p);
            for cell in grid[r].iter_mut() {
                *cell = ('┄', t.graham);
            }
        }
    }
    let mut put = |col: usize, k: &Candle, ghost: bool| {
        let x = col * step;
        if x >= plot {
            return;
        }
        let up = k.c >= k.o;
        let color = if ghost {
            t.accent
        } else if up {
            t.up
        } else {
            t.down
        };
        let (top, bot) = (row_of(k.o.max(k.c)), row_of(k.o.min(k.c)));
        for (r, line) in grid.iter_mut().enumerate().take(row_of(k.l) + 1).skip(row_of(k.h)) {
            let body = r >= top && r <= bot;
            let ch = match (body, ghost) {
                (true, false) => '█',
                (true, true) => '▒',
                (false, false) => '│',
                (false, true) => '┊',
            };
            line[x] = (ch, color);
        }
    };
    for (i, k) in shown_real.iter().enumerate() {
        put(i, k, false);
    }
    for (i, k) in shown_ghosts.iter().enumerate() {
        put(real + i, k, true);
    }
    let mut out = Vec::new();
    for (r, row) in grid.into_iter().enumerate() {
        let label = match r {
            0 => labels[0].clone(),
            r if r == height / 2 => labels[1].clone(),
            r if r == height - 1 => labels[2].clone(),
            _ => String::new(),
        };
        let mut spans = vec![Span::styled(pad_left(&label, lw), t.dim), Span::raw(" ")];
        let mut run = String::new();
        let mut color = None;
        for (ch, c) in row {
            if color != Some(c) && !run.is_empty() {
                spans.push(Span::styled(std::mem::take(&mut run), Style::new().fg(color.unwrap_or(t.text))));
            }
            color = Some(c);
            run.push(ch);
        }
        spans.push(Span::styled(run, Style::new().fg(color.unwrap_or(t.text))));
        out.push(Line::from(spans));
    }
    // Dates under the first and the last real candle.
    let stamp = |k: &Candle| {
        let fmt = match range {
            "1d" => "%H:%M",
            "5d" => "%a %H:%M",
            "5y" => "%b %Y",
            _ => "%b %d",
        };
        chrono::DateTime::from_timestamp(k.t, 0)
            .map(|d| d.with_timezone(&chrono::Local).format(fmt).to_string())
            .unwrap_or_default()
    };
    if let (Some(a), Some(b)) = (shown_real.first(), shown_real.last()) {
        let (a, b) = (stamp(a), stamp(b));
        let right = (real.saturating_sub(1)) * step + 1;
        let gap = right.saturating_sub(w(&a) + w(&b)).max(1);
        out.push(Line::styled(format!("{}{a}{}{b}", " ".repeat(lw + 1), " ".repeat(gap)), t.dim));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dark() -> Theme {
        crate::ui::theme("dark")
    }

    fn text(lines: &[Line]) -> String {
        lines
            .iter()
            .map(|l| l.spans.iter().map(|s| s.content.as_ref()).collect::<String>())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn candle(i: i64, o: f64, c: f64) -> Candle {
        Candle { t: 1_700_000_000 + i * 86_400, o, h: o.max(c) + 1.0, l: o.min(c) - 1.0, c, v: 1.0 }
    }

    #[test]
    fn a_turn_builds_up_in_order() {
        let mut v = ChatView::default();
        v.entries.push(Entry::User("hi".into()));
        v.busy = true;
        v.apply(Event::Text { delta: "Hel".into() });
        v.apply(Event::Text { delta: "lo".into() });
        v.apply(Event::ToolStart { call: "1".into(), name: "get_news".into(), label: "Reading news".into() });
        v.apply(Event::ToolDone { call: "1".into(), ok: true, note: "5 stories".into() });
        v.apply(Event::Text { delta: "Done".into() });
        assert_eq!(v.entries.len(), 4);
        assert_eq!(v.entries[1], Entry::Text("Hello".into()));
        assert!(matches!(&v.entries[2], Entry::Tool { state: Step::Done { ok: true, .. }, .. }));
        v.apply(Event::Done);
        assert!(!v.busy);
    }

    #[test]
    fn long_text_wraps_inside_the_width() {
        let t = dark();
        let lines = markdown("A **bold** claim that goes on for quite a while and must wrap around the edge.", 24, &t);
        assert!(lines.len() >= 3);
        assert!(lines.iter().all(|l| l.width() <= 24), "{lines:?}");
    }

    #[test]
    fn markdown_tables_line_up() {
        let t = dark();
        let md = "| Name | Price |\n|---|---|\n| AAPL | 190.10 |\n| MSFT | 410.00 |\n\nDone";
        let s = text(&markdown(md, 40, &t));
        assert!(s.contains("Name"), "{s}");
        assert!(s.contains("AAPL") && s.contains("410.00") && s.contains("Done"), "{s}");
        assert!(!s.contains("---"), "{s}");
    }

    #[test]
    fn the_candle_chart_fits_and_shows_the_forecast() {
        let t = dark();
        let real: Vec<Candle> = (0..60).map(|i| candle(i, 100.0 + i as f64, 101.0 + i as f64)).collect();
        let ghosts: Vec<Candle> = (60..65).map(|i| candle(i, 160.0, 158.0)).collect();
        let lines = candle_rows(&real, &ghosts, &[(120.0, "Support".into())], "1y", 60, 9, &t);
        assert_eq!(lines.len(), 10);
        assert!(lines.iter().all(|l| l.width() <= 60));
        let s = text(&lines);
        assert!(s.contains('█') && s.contains('▒') && s.contains('┄'), "{s}");
    }

    #[test]
    fn widgets_draw_without_trouble_at_narrow_widths() {
        let t = dark();
        let wd = Widget::Bars {
            title: "Reserves".into(),
            unit: "Mb".into(),
            items: vec![
                chat::Bar { label: "Germany".into(), value: 12.0, note: "up".into() },
                chat::Bar { label: "France".into(), value: -4.5, note: String::new() },
            ],
        };
        for width in [20, 40, 100] {
            let lines = widget(&wd, width, &t);
            assert!(lines.iter().all(|l| l.width() <= width), "{width}: {lines:?}");
        }
        let m = Widget::Metrics {
            title: "Key figures".into(),
            items: (0..5)
                .map(|i| chat::Metric {
                    label: format!("Metric {i}"),
                    value: "12.3%".into(),
                    tone: "up".into(),
                    note: "x".into(),
                })
                .collect(),
        };
        assert!(!widget(&m, 50, &t).is_empty());
    }

    #[test]
    fn numbers_read_short() {
        assert_eq!(num(1_234_000_000.0), "1.23B");
        assert_eq!(num(42.0), "42");
        assert_eq!(num(7.256), "7.26");
    }
}
