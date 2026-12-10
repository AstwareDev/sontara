//! The AI analyst.
//!
//! It reads what Sontara already knows about a ticker (daily candles, the
//! readings of every chart theory, Graham's value and the news), may search
//! the web through Tavily when the headlines are not enough, and answers
//! with a short report plus the next few candles it expects. The chart
//! draws those candles as ghosts after today.
//!
//! The model is reached through an OpenAI-compatible gateway (by default
//! the unified NVIDIA gateway, Kimi K3 at low effort). Nothing here is a
//! promise: the forecast is a model's best guess, and is labelled so.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::data::history::Candle;
use crate::data::news::Headline;
use crate::{studies, theories};

pub const DEFAULT_URL: &str = "https://unified-nvidia-api.vercel.app/v1";
pub const DEFAULT_MODEL: &str = "moonshotai/kimi-k3";
pub const DEFAULT_EFFORT: &str = "low";
/// How many candles the analyst predicts, unless the settings say otherwise.
pub const DEFAULT_BARS: usize = 10;
const MAX_BARS: usize = 30;
/// Rounds of web searching the model may ask for before it must answer.
const MAX_SEARCH_ROUNDS: usize = 3;

/// Where and how to ask. Comes from the config (the keys are separate).
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub url: String,
    pub model: String,
    pub effort: String,
    pub bars: usize,
    /// Tavily's key; without one the analyst never searches the web.
    pub tavily: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Bias {
    Up,
    Down,
    Sideways,
}

impl Bias {
    pub fn word(self) -> &'static str {
        match self {
            Bias::Up => "up",
            Bias::Down => "down",
            Bias::Sideways => "sideways",
        }
    }

    fn parse(s: &str) -> Bias {
        let s = s.to_ascii_lowercase();
        if s.contains("up") || s.contains("bull") || s.contains("rise") {
            Bias::Up
        } else if s.contains("down") || s.contains("bear") || s.contains("fall") {
            Bias::Down
        } else {
            Bias::Sideways
        }
    }
}

/// What the analyst concluded.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Forecast {
    pub symbol: String,
    pub bias: Bias,
    /// 0 to 100: how sure the model says it is.
    pub confidence: u8,
    pub summary: String,
    pub reasons: Vec<String>,
    pub risks: Vec<String>,
    /// The next candles, one per trading day after the last real one.
    pub candles: Vec<Candle>,
    /// Web searches it ran.
    pub searches: Vec<String>,
    pub headlines_read: usize,
    pub model: String,
    /// Unix seconds when the forecast was made.
    pub made_at: i64,
}

/// Everything the model is shown.
pub struct Evidence<'a> {
    pub symbol: &'a str,
    /// Daily candles, oldest first (the warm-up bars included).
    pub candles: &'a [Candle],
    pub headlines: &'a [Headline],
    pub graham: Option<f64>,
    pub crypto: bool,
}

pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(170))
        .user_agent(concat!("sontara/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

const SYSTEM: &str = "You are the analyst inside Sontara, a market terminal. You are given one ticker's \
recent daily candles, the readings of classic chart theories (Darvas boxes, moving averages, Bollinger bands, \
Ichimoku, Fibonacci, Dow, Weinstein, support and resistance), Graham's value when known, and recent headlines. \
Weigh the news and the chart together. If the headlines leave an important question open (an earnings result, a \
deal, a lawsuit, a macro event), you may call the web_search tool, at most a few times. Then predict the next \
daily candles as realistically as you can: real candles wobble, they do not go in a straight line, and one \
candle rarely moves more than the recent typical daily range. Be honest about uncertainty and never promise \
anything. Reply with ONLY one JSON object, no markdown, in this shape:\n\
{\"bias\":\"up|down|sideways\",\"confidence\":0-100,\"summary\":\"2-3 plain sentences\",\
\"reasons\":[\"short reason\",...],\"risks\":[\"short risk\",...],\
\"candles\":[{\"o\":0,\"h\":0,\"l\":0,\"c\":0},...]}\n\
The candles array must have exactly the requested number of entries, the first opening near the last close.";

/// The text the model reads.
pub fn brief(e: &Evidence, bars: usize) -> String {
    use std::fmt::Write;
    let mut s = String::new();
    let date =
        |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    let Some(last) = e.candles.last() else { return s };
    let _ = writeln!(s, "Ticker: {}{}", e.symbol, if e.crypto { " (crypto, trades every day)" } else { "" });
    let _ = writeln!(s, "Today: {}. Last close: {}.", date(last.t), fmt(last.c));
    let _ = writeln!(s, "Predict the next {bars} daily candles.\n");

    let closes: Vec<f64> = e.candles.iter().map(|c| c.c).collect();
    let back = |n: usize| closes.len().checked_sub(n + 1).map(|i| (last.c / closes[i] - 1.0) * 100.0);
    let mut moves = Vec::new();
    for (name, n) in [("5d", 5), ("1m", 21), ("3m", 63), ("1y", 252)] {
        if let Some(p) = back(n) {
            moves.push(format!("{name} {p:+.1}%"));
        }
    }
    let year = &e.candles[e.candles.len().saturating_sub(252)..];
    let (hi, lo) = year.iter().fold((f64::MIN, f64::MAX), |(h, l), c| (h.max(c.h), l.min(c.l)));
    let _ = writeln!(s, "Moves: {}. 52-week range {} to {}.", moves.join(", "), fmt(lo), fmt(hi));
    if let Some(sigma) = daily_move(e.candles) {
        let _ = writeln!(s, "Typical daily move (close to close): {:.2}%.", sigma * 100.0);
    }
    if let Some(g) = e.graham {
        let _ =
            writeln!(s, "Graham value per share: {} (price is {:+.0}% from it).", fmt(g), (last.c / g - 1.0) * 100.0);
    }

    let _ = writeln!(s, "\nChart theory readings:");
    let when = |i: usize| date(e.candles[i].t);
    for sig in studies::signals(e.candles, when) {
        let _ = writeln!(s, "- {}: {}", sig.name, sig.text);
    }
    for sig in theories::signals(e.candles) {
        let _ = writeln!(s, "- {}: {}", sig.name, sig.text);
    }
    if let Some(o) = studies::outlook(e.candles, &studies::darvas(e.candles)) {
        let _ = writeln!(s, "- Projected boxes: {}", o.text);
    }

    let _ = writeln!(s, "\nLast 40 daily candles (date open high low close volume):");
    for c in &e.candles[e.candles.len().saturating_sub(40)..] {
        let _ = writeln!(s, "{} {} {} {} {} {}", date(c.t), fmt(c.o), fmt(c.h), fmt(c.l), fmt(c.c), short(c.v));
    }

    let _ = writeln!(s, "\nHeadlines, newest first ({}):", e.headlines.len());
    for h in e.headlines {
        let _ = writeln!(s, "- {} · {} · {}", date(h.time), h.publisher, h.title);
    }
    if e.headlines.is_empty() {
        let _ = writeln!(s, "(none found)");
    }
    s
}

fn fmt(v: f64) -> String {
    if v.abs() >= 100.0 {
        format!("{v:.2}")
    } else if v.abs() >= 1.0 {
        format!("{v:.3}")
    } else {
        format!("{v:.5}")
    }
}

fn short(v: f64) -> String {
    if v >= 1e9 {
        format!("{:.1}B", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.1}M", v / 1e6)
    } else if v >= 1e3 {
        format!("{:.0}K", v / 1e3)
    } else {
        format!("{v:.0}")
    }
}

/// Standard deviation of daily close-to-close returns over the last 60 bars.
fn daily_move(candles: &[Candle]) -> Option<f64> {
    let tail = &candles[candles.len().saturating_sub(61)..];
    let r: Vec<f64> = tail.windows(2).filter(|w| w[0].c > 0.0).map(|w| w[1].c / w[0].c - 1.0).collect();
    if r.len() < 5 {
        return None;
    }
    let mean = r.iter().sum::<f64>() / r.len() as f64;
    Some((r.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / r.len() as f64).sqrt())
}

fn tools() -> Value {
    json!([{
        "type": "function",
        "function": {
            "name": "web_search",
            "description": "Search the web (news first) for current facts about the company, its sector or the market. Returns short snippets with sources.",
            "parameters": {
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {"type": "string", "description": "What to look up, specific, with the company name"},
                    "recent": {"type": "string", "enum": ["day", "week", "month"], "description": "How far back to look"}
                }
            }
        }
    }])
}

/// Runs the analysis end to end.
pub async fn analyze(client: &reqwest::Client, settings: &Settings, e: &Evidence<'_>) -> Result<Forecast, String> {
    if e.candles.len() < 30 {
        return Err("Not enough price history to analyse yet (needs 30 daily bars).".into());
    }
    let bars = settings.bars.clamp(3, MAX_BARS);
    let mut messages =
        vec![json!({"role": "system", "content": SYSTEM}), json!({"role": "user", "content": brief(e, bars)})];
    let mut searches = Vec::new();
    let can_search = settings.tavily.is_some();

    let mut content = String::new();
    for round in 0..=MAX_SEARCH_ROUNDS {
        let allow_tools = can_search && round < MAX_SEARCH_ROUNDS;
        let reply = chat(client, settings, &messages, allow_tools).await?;
        let calls = reply["tool_calls"].as_array().cloned().unwrap_or_default();
        if calls.is_empty() || !allow_tools {
            content = reply["content"].as_str().unwrap_or_default().to_string();
            break;
        }
        messages.push(json!({"role": "assistant", "content": reply["content"].clone(), "tool_calls": calls.clone()}));
        for call in &calls {
            let args: Value =
                serde_json::from_str(call["function"]["arguments"].as_str().unwrap_or("{}")).unwrap_or(Value::Null);
            let query = args["query"].as_str().unwrap_or_default().trim().to_string();
            let found = if query.is_empty() {
                "No query given.".to_string()
            } else {
                searches.push(query.clone());
                let key = settings.tavily.as_deref().unwrap_or_default();
                web_search(client, key, &query, args["recent"].as_str())
                    .await
                    .unwrap_or_else(|e| format!("Search failed: {e}"))
            };
            messages.push(json!({"role": "tool", "tool_call_id": call["id"].clone(), "content": found}));
        }
    }
    if content.trim().is_empty() {
        return Err("The model answered with nothing. Try again, or raise ai_effort in the config.".into());
    }
    let mut forecast = parse_forecast(&content, e, bars)?;
    forecast.searches = searches;
    forecast.headlines_read = e.headlines.len();
    forecast.model = settings.model.clone();
    forecast.made_at = chrono::Utc::now().timestamp();
    Ok(forecast)
}

/// One chat completion; returns the assistant message.
async fn chat(client: &reqwest::Client, s: &Settings, messages: &[Value], with_tools: bool) -> Result<Value, String> {
    let mut body = json!({
        "model": s.model,
        "messages": messages,
        "max_tokens": 16000,
        "temperature": 0.4,
        "reasoning_effort": s.effort,
    });
    if with_tools {
        body["tools"] = tools();
    }
    let url = format!("{}/chat/completions", s.url.trim_end_matches('/'));
    let resp = client.post(&url).json(&body).send().await.map_err(|e| {
        if e.is_timeout() {
            "The AI didn't answer in time. Try again.".to_string()
        } else {
            format!("Couldn't reach the AI gateway: {}", e.without_url())
        }
    })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| e.without_url().to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|_| format!("The AI gateway answered with error {status}."))?;
    if !status.is_success() {
        let why = v["error"]["message"].as_str().unwrap_or("unknown error");
        return Err(match status.as_u16() {
            429 => "The AI gateway is busy (all keys rate-limited). Try again in a minute.".to_string(),
            _ => format!("The AI gateway refused ({status}): {why}"),
        });
    }
    let msg = v["choices"][0]["message"].clone();
    if msg.is_null() {
        return Err("The AI gateway sent no answer.".into());
    }
    Ok(msg)
}

#[derive(Deserialize)]
struct TavilyHit {
    title: String,
    url: String,
    #[serde(default)]
    content: String,
    #[serde(default)]
    published_date: Option<String>,
}

#[derive(Deserialize)]
struct TavilyReply {
    #[serde(default)]
    answer: Option<String>,
    #[serde(default)]
    results: Vec<TavilyHit>,
}

/// A Tavily news-first search, returned as text for the model.
async fn web_search(client: &reqwest::Client, key: &str, query: &str, recent: Option<&str>) -> Result<String, String> {
    let mut body = json!({
        "query": query,
        "topic": "news",
        "search_depth": "basic",
        "max_results": 6,
        "include_answer": true,
    });
    if let Some(r @ ("day" | "week" | "month")) = recent {
        body["time_range"] = json!(r);
    }
    let resp = client
        .post("https://api.tavily.com/search")
        .bearer_auth(key)
        .json(&body)
        .send()
        .await
        .map_err(|e| e.without_url().to_string())?;
    match resp.status().as_u16() {
        200 => {}
        401 => return Err("Tavily rejected the key.".into()),
        429 | 432 | 433 => return Err("Tavily's limit was reached.".into()),
        s => return Err(format!("Tavily answered with error {s}.")),
    }
    let r: TavilyReply = resp.json().await.map_err(|e| e.without_url().to_string())?;
    let mut out = String::new();
    if let Some(a) = r.answer.filter(|a| !a.is_empty()) {
        out.push_str(&format!("Summary: {a}\n\n"));
    }
    for h in r.results {
        let snippet: String = h.content.chars().take(400).collect();
        out.push_str(&format!(
            "- {} ({}){}\n  {}\n",
            h.title,
            h.url,
            h.published_date.map(|d| format!(" {d}")).unwrap_or_default(),
            snippet
        ));
    }
    Ok(if out.is_empty() { "No results.".into() } else { out })
}

/// The first `{...}` object in the text, whatever fences or chatter surround it.
fn json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let mut depth = 0i32;
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in text[start..].char_indices() {
        if in_str {
            match (esc, ch) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                _ => {}
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[start..start + i + 1]);
                }
            }
            _ => {}
        }
    }
    None
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).filter(|x| x.is_finite() && *x > 0.0)
}

fn strings(v: &Value, max: usize) -> Vec<String> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .take(max)
                .collect()
        })
        .unwrap_or_default()
}

/// Turns the model's reply into a forecast, repairing small mistakes in
/// the candles so the ghosts always look like plausible candles.
fn parse_forecast(text: &str, e: &Evidence, bars: usize) -> Result<Forecast, String> {
    let raw = json_object(text).ok_or("The AI's answer had no forecast in it. Try again.")?;
    let v: Value = serde_json::from_str(raw).map_err(|_| "The AI's answer was not readable. Try again.".to_string())?;
    let last = *e.candles.last().ok_or("No candles.")?;
    let sigma = daily_move(e.candles).unwrap_or(0.02);
    // One candle may not stray further than this from the previous close.
    let reach = (sigma * 4.0).clamp(0.01, 0.25);

    let mut out: Vec<Candle> = Vec::new();
    let mut prev = last.c;
    let mut t = last.t;
    for raw in v["candles"].as_array().map(|a| a.as_slice()).unwrap_or_default().iter().take(bars) {
        let (Some(o), Some(h), Some(l), Some(c)) = (num(&raw["o"]), num(&raw["h"]), num(&raw["l"]), num(&raw["c"]))
        else {
            break;
        };
        let (min, max) = (prev * (1.0 - reach), prev * (1.0 + reach));
        let o = o.clamp(min, max);
        let c = c.clamp(min, max);
        let h = h.max(o).max(c).min(max * (1.0 + sigma));
        let l = l.min(o).min(c).max(min * (1.0 - sigma));
        t = next_bar(t, e.crypto);
        out.push(Candle { t, o, h: h.max(o).max(c), l: l.min(o).min(c), c, v: 0.0 });
        prev = c;
    }
    if out.len() < 3 {
        return Err("The AI gave too few candles to draw. Try again.".into());
    }
    // The first candle opens at the last close, as the next day would.
    out[0].o = last.c;
    out[0].h = out[0].h.max(last.c);
    out[0].l = out[0].l.min(last.c);

    Ok(Forecast {
        symbol: e.symbol.to_string(),
        bias: Bias::parse(v["bias"].as_str().unwrap_or("sideways")),
        confidence: v["confidence"]
            .as_f64()
            .or_else(|| v["confidence"].as_str().and_then(|s| s.trim_end_matches('%').parse().ok()))
            .unwrap_or(50.0)
            .clamp(0.0, 100.0)
            .round() as u8,
        summary: v["summary"].as_str().unwrap_or_default().trim().to_string(),
        reasons: strings(&v["reasons"], 6),
        risks: strings(&v["risks"], 4),
        candles: out,
        searches: Vec::new(),
        headlines_read: 0,
        model: String::new(),
        made_at: 0,
    })
}

/// The next trading day's timestamp (weekends skipped unless it is crypto).
fn next_bar(t: i64, crypto: bool) -> i64 {
    use chrono::Datelike;
    const DAY: i64 = 86_400;
    let mut n = t + DAY;
    if !crypto {
        while let Some(d) = chrono::DateTime::from_timestamp(n, 0) {
            if d.weekday().number_from_monday() <= 5 {
                break;
            }
            n += DAY;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candles(n: usize) -> Vec<Candle> {
        // 2026-01-05 is a Monday.
        (0..n)
            .map(|i| {
                let c = 100.0 + (i as f64 * 0.7).sin() * 3.0 + i as f64 * 0.1;
                Candle { t: 1_767_571_200 + i as i64 * 86_400, o: c - 0.4, h: c + 1.0, l: c - 1.0, c, v: 1e6 }
            })
            .collect()
    }

    fn evidence(c: &[Candle]) -> Evidence<'_> {
        Evidence { symbol: "TEST", candles: c, headlines: &[], graham: None, crypto: false }
    }

    #[test]
    fn finds_the_json_in_chatter_and_fences() {
        let text = "Sure!\n```json\n{\"a\": \"}{\", \"b\": {\"c\": 1}}\n```\nDone.";
        assert_eq!(json_object(text), Some("{\"a\": \"}{\", \"b\": {\"c\": 1}}"));
        assert_eq!(json_object("no object"), None);
    }

    #[test]
    fn parses_and_repairs_a_forecast() {
        let c = candles(80);
        let last = c.last().unwrap().c;
        let reply = format!(
            "{{\"bias\":\"Bullish\",\"confidence\":\"72%\",\"summary\":\"Up.\",\"reasons\":[\"a\",\"b\"],\"risks\":[\"x\"],\
              \"candles\":[{{\"o\":{o},\"h\":{h},\"l\":{l},\"c\":{c1}}},{{\"o\":{c1},\"h\":9999,\"l\":0.1,\"c\":{c2}}},\
              {{\"o\":{c2},\"h\":{h},\"l\":{l},\"c\":{c3}}}]}}",
            o = last,
            h = last * 1.01,
            l = last * 0.99,
            c1 = last * 1.005,
            c2 = last * 1.01,
            c3 = last * 1.012
        );
        let f = parse_forecast(&reply, &evidence(&c), 10).unwrap();
        assert_eq!(f.bias, Bias::Up);
        assert_eq!(f.confidence, 72);
        assert_eq!(f.candles.len(), 3);
        assert_eq!(f.candles[0].o, last);
        for (k, p) in f.candles.iter().zip(std::iter::once(&c[c.len() - 1]).chain(f.candles.iter())) {
            assert!(k.h >= k.o.max(k.c) && k.l <= k.o.min(k.c));
            assert!(k.h < p.c * 1.4 && k.l > p.c * 0.6, "wild wicks are pulled in");
        }
        assert!(f.candles.windows(2).all(|w| w[1].t > w[0].t));
    }

    #[test]
    fn too_few_candles_is_an_error() {
        let c = candles(80);
        assert!(parse_forecast("{\"candles\":[{\"o\":1,\"h\":1,\"l\":1,\"c\":1}]}", &evidence(&c), 10).is_err());
        assert!(parse_forecast("nothing here", &evidence(&c), 10).is_err());
    }

    #[test]
    fn weekends_are_skipped_for_stocks_only() {
        let friday = 1_767_571_200 + 4 * 86_400;
        assert_eq!(next_bar(friday, false), friday + 3 * 86_400);
        assert_eq!(next_bar(friday, true), friday + 86_400);
    }

    #[test]
    fn the_brief_carries_the_evidence() {
        let c = candles(80);
        let news = [Headline {
            time: c[79].t,
            title: "Big deal announced".into(),
            publisher: "Wire".into(),
            url: String::new(),
            related: vec![],
        }];
        let e = Evidence { headlines: &news, graham: Some(90.0), ..evidence(&c) };
        let b = brief(&e, 10);
        assert!(b.contains("Ticker: TEST") && b.contains("next 10 daily candles"));
        assert!(b.contains("Big deal announced") && b.contains("Graham value"));
        assert!(b.contains("Darvas"));
    }
}
