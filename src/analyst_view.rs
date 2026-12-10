//! The AI analyst in the terminal: the `ai` command, the report popup, and
//! the forecast the chart draws as ghost candles.

use std::time::Instant;

use ratatui::Frame;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, Paragraph, Wrap};

use crate::analyst::{Bias, Forecast};
use crate::app::{App, ChartState, Load};
use crate::command::{Ai, Range};
use crate::data::Request;
use crate::secrets::{self, KeyName};
use crate::ui::{Theme, centered};

/// Where the analyst is for one ticker.
pub enum AnalystState {
    Running(Instant),
    Ready(Forecast),
    Failed,
}

impl App {
    /// The open ticker's forecast, once the analyst has one.
    pub fn forecast(&self) -> Option<&Forecast> {
        match self.analyst.get(&self.ticker) {
            Some(AnalystState::Ready(f)) => Some(f),
            _ => None,
        }
    }

    /// Seconds the analyst has been reading the open ticker, while it is.
    pub fn analyst_running(&self) -> Option<u64> {
        match self.analyst.get(&self.ticker) {
            Some(AnalystState::Running(at)) => Some(at.elapsed().as_secs()),
            _ => None,
        }
    }

    pub fn analyst_command(&mut self, cmd: Ai) {
        match cmd {
            Ai::Key(key) => match secrets::save(KeyName::Tavily, &key) {
                Ok(()) => self.info("Tavily key saved. The analyst can now search the web."),
                Err(e) => self.error(e),
            },
            Ai::Off => {
                self.analyst.remove(&self.ticker);
                self.show_analyst = false;
                self.info(format!("AI forecast removed from the {} chart.", self.ticker));
            }
            Ai::Run => self.start_analyst(),
            Ai::Toggle => match self.analyst.get(&self.ticker) {
                Some(AnalystState::Ready(_)) => self.show_analyst = !self.show_analyst,
                Some(AnalystState::Running(_)) => self.info(format!("The analyst is still reading {}…", self.ticker)),
                _ => self.start_analyst(),
            },
        }
    }

    fn start_analyst(&mut self) {
        if matches!(self.analyst.get(&self.ticker), Some(AnalystState::Running(_))) {
            return;
        }
        let candles = match self.chart(Range::Year1) {
            Some(ChartState::Ready(h)) => h.candles.clone(),
            Some(Load::Failed(e)) => return self.error(format!("No daily chart to read: {e}")),
            _ => return self.error("The daily chart is still loading. Try again in a moment."),
        };
        // Keys are read here, off the draw path, only when asked.
        let tavily = secrets::load(KeyName::Tavily).ok().flatten().map(|(k, _)| k);
        let settings = self.config.analyst(tavily.clone());
        self.analyst.insert(self.ticker.clone(), AnalystState::Running(Instant::now()));
        self.outbox.push(Request::Analyst {
            symbol: self.ticker.clone(),
            candles,
            graham: self.graham_value(),
            settings,
        });
        let web = if tavily.is_some() { "" } else { " (no web search: add a Tavily key with: ai key tvly-…)" };
        self.info(format!(
            "The analyst is reading {}: news, theories and the chart. About a minute{web}.",
            self.ticker
        ));
    }

    pub fn on_analyst(&mut self, symbol: String, result: Result<Forecast, String>) {
        match result {
            Ok(f) => {
                let msg = format!(
                    "AI analyst on {symbol}: {} ({}% sure). Ghost candles are on the chart; type ai to read the report.",
                    f.bias.word(),
                    f.confidence
                );
                self.analyst.insert(symbol, AnalystState::Ready(f));
                self.info(msg);
            }
            Err(e) => {
                self.analyst.insert(symbol, AnalystState::Failed);
                self.error(e);
            }
        }
    }
}

/// The report popup.
pub fn draw_report(f: &mut Frame, app: &App, t: &Theme) {
    let Some(fc) = app.forecast() else { return };
    let area = centered(f.area(), 96, 32);
    let head = |s: &str| Line::styled(s.to_string(), Style::new().fg(t.title).bold());
    let tone = match fc.bias {
        Bias::Up => t.up,
        Bias::Down => t.down,
        Bias::Sideways => t.accent,
    };
    let last = fc.candles.last().map(|c| c.c).unwrap_or_default();
    let mut lines = vec![
        Line::from(vec![
            Span::styled(format!("{} ", fc.symbol), Style::new().fg(t.title).bold()),
            Span::styled(format!("leans {}", fc.bias.word()), Style::new().fg(tone).bold()),
            Span::styled(
                format!(
                    " · {}% sure · next {} bars end near {}",
                    fc.confidence,
                    fc.candles.len(),
                    crate::ui::format_price(last)
                ),
                t.dim,
            ),
        ]),
        Line::raw(""),
        Line::styled(fc.summary.clone(), t.text),
        Line::raw(""),
        head("Why"),
    ];
    for r in &fc.reasons {
        lines.push(Line::from(vec![Span::styled("  • ", t.dim), Span::styled(r.clone(), t.text)]));
    }
    if !fc.risks.is_empty() {
        lines.push(Line::raw(""));
        lines.push(head("What could go wrong"));
        for r in &fc.risks {
            lines
                .push(Line::from(vec![Span::styled("  • ", Style::new().fg(t.down)), Span::styled(r.clone(), t.text)]));
        }
    }
    lines.push(Line::raw(""));
    let web = if fc.searches.is_empty() {
        "no web search".to_string()
    } else {
        format!("searched: {}", fc.searches.join(" · "))
    };
    lines.push(Line::styled(format!("Read {} headlines, {web}. Model {}.", fc.headlines_read, fc.model), t.dim));
    lines.push(Line::styled(
        "A model's guess, not advice or a promise. The ghost candles are one possible path.",
        t.dim,
    ));
    let block = Block::bordered()
        .border_type(BorderType::Rounded)
        .border_style(Style::new().fg(t.accent))
        .style(Style::new().bg(t.raised))
        .title(" AI analyst · press any key to close ".fg(t.title).bold());
    f.render_widget(Clear, area);
    let inner = block.inner(area);
    f.render_widget(block, area);
    f.render_widget(Paragraph::new(lines).wrap(Wrap { trim: false }), inner);
}
