//! The chat: Kimi as an agent that can look things up and show them.
//!
//! One turn works like this: the person's message is added to the
//! conversation, the model answers as a stream (text shows up word by word),
//! and whenever it asks for a tool the app runs it, gives it the result and
//! lets it carry on, until it answers without asking for more. Tools read
//! what Sontara knows (charts, theories, news, company numbers, macro, oil,
//! the portfolio), search the web through Tavily, and *show* things: a
//! widget is a small chart, table, set of figures, bar graph, news list or
//! forecast that appears in the conversation, drawn by whichever app
//! (terminal or desktop) is showing the chat.
//!
//! The model is reached through an OpenAI-compatible gateway (by default the
//! unified NVIDIA gateway, Kimi K3 at low effort). Nothing here is advice:
//! forecasts are a model's best guess, and are labelled so.

mod tools;

use std::time::Duration;

use futures_util::StreamExt;
use serde::Serialize;
use serde_json::{Value, json};

use crate::analyst::{Forecast, Settings};
use crate::data::history::Candle;

/// Rounds of tool use the model gets before it must answer.
const MAX_ROUNDS: usize = 10;
/// Longest tool result kept in the conversation (characters).
const RESULT_CAP: usize = 7000;
/// Most messages kept in the conversation sent to the model.
const KEEP: usize = 80;

/// What the app tells the agent about the screen, so "this stock" and "my
/// portfolio" mean something.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Context {
    /// The ticker on screen, and the chart range.
    pub symbol: String,
    pub range: String,
    pub watchlist: Vec<Quote>,
    pub holdings: Vec<Holding>,
    /// Graham's value per share for the ticker on screen, when known.
    pub graham: Option<f64>,
    /// Chart overlays switched on (box, ma, bb, ...).
    pub studies: Vec<String>,
    /// Who to tell the SEC is asking, from the settings.
    pub contact: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quote {
    pub symbol: String,
    pub price: Option<f64>,
    pub change_pct: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Holding {
    pub symbol: String,
    pub shares: f64,
    pub avg_cost: f64,
    /// The live price, when the app has one.
    pub price: Option<f64>,
}

/// What happens during a turn, in order. Apps turn these into pictures.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Event {
    /// More of the answer.
    Text { delta: String },
    /// More of the model's reasoning, when the gateway sends it.
    Thinking { delta: String },
    /// A tool started: `label` says what it is doing in plain words.
    ToolStart { call: String, name: String, label: String },
    /// A tool finished; `note` is a short line about what came back.
    ToolDone { call: String, ok: bool, note: String },
    /// Something to draw in the conversation.
    Widget { call: String, widget: Widget },
    /// The turn is over.
    Done,
    /// The turn failed, in plain words.
    Error { message: String },
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Metric {
    pub label: String,
    pub value: String,
    /// "up", "down" or "" (plain).
    pub tone: String,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Bar {
    pub label: String,
    pub value: f64,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Level {
    pub price: f64,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Story {
    pub time: i64,
    pub title: String,
    pub publisher: String,
    pub url: String,
}

/// A thing the agent shows in the conversation.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Widget {
    /// Candles (thinned to about a hundred), with the agent's own lines.
    Chart {
        symbol: String,
        range: String,
        candles: Vec<Candle>,
        levels: Vec<Level>,
        title: String,
    },
    Metrics {
        title: String,
        items: Vec<Metric>,
    },
    Table {
        title: String,
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    Bars {
        title: String,
        unit: String,
        items: Vec<Bar>,
    },
    News {
        symbol: String,
        items: Vec<Story>,
    },
    /// A forecast: also drawn as ghost candles on that ticker's chart.
    Forecast {
        forecast: Forecast,
        last_close: f64,
        recent: Vec<Candle>,
    },
}

/// A client for chat: no overall time limit (answers stream for minutes),
/// but a stall of two minutes ends the request.
pub fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(120))
        .user_agent(concat!("sontara/", env!("CARGO_PKG_VERSION")))
        .build()
        .unwrap_or_default()
}

fn system_prompt(s: &Settings, ctx: &Context) -> String {
    use std::fmt::Write;
    let mut p = String::from(
        "You are Kimi, the assistant inside Sontara, a market terminal. You can look things up with tools and \
SHOW results to the person as widgets that appear in the chat. Be agentic: when a question needs data, fetch it \
yourself instead of asking the person to; chain several tools when it helps; run independent tools in the same \
step.\n\n\
How to work:\n\
- Prefer widgets to prose for data. Use show_chart for price action (with levels for support, resistance or \
targets), show_metrics for a handful of figures, show_table for comparisons, show_bars for rankings, show_news for \
headlines. Then add a short plain-language comment: what it means, not a repeat of the numbers.\n\
- For analysis of a ticker call analyze_chart first, then news or company data if relevant, then answer.\n\
- For a prediction call analyze_chart (and get_news or web_search if the outlook depends on events), then \
show_forecast with realistic candles: real candles wobble, they do not go in straight lines, and one candle rarely \
moves more than the recent typical daily range. show_forecast draws the candles as ghosts on that ticker's chart.\n\
- Only state numbers that a tool gave you. If a tool fails or data is missing, say so plainly and carry on with \
what you have.\n\
- Predictions are guesses: say how sure you are, name what could go wrong, and never promise anything or give \
personal financial advice.\n\
- Write short. Markdown is fine: **bold**, `code`, bullet lists, ## headings. No tables in markdown (use \
show_table), no images.\n\
- Reply in the language the person writes in.\n",
    );
    if s.tavily.is_some() {
        p.push_str("- web_search finds news and facts the other tools lack (events, deals, lawsuits, macro).\n");
    } else {
        p.push_str(
            "- Web search is not set up (no Tavily key). If the person needs it, tell them to add one in Settings.\n",
        );
    }
    let _ = writeln!(p, "\nToday is {}.", chrono::Utc::now().format("%A %Y-%m-%d"));
    if !ctx.symbol.is_empty() {
        let _ = write!(p, "On screen now: {}, chart range {}.", ctx.symbol, ctx.range);
        if !ctx.studies.is_empty() {
            let _ = write!(p, " Chart overlays on: {}.", ctx.studies.join(", "));
        }
        p.push('\n');
    }
    if !ctx.watchlist.is_empty() {
        let list: Vec<String> = ctx
            .watchlist
            .iter()
            .map(|q| match (q.price, q.change_pct) {
                (Some(px), Some(ch)) => format!("{} {} ({ch:+.2}%)", q.symbol, crate::analyst::fmt(px)),
                (Some(px), None) => format!("{} {}", q.symbol, crate::analyst::fmt(px)),
                _ => q.symbol.clone(),
            })
            .collect();
        let _ = writeln!(p, "Watchlist: {}.", list.join(", "));
    }
    if !ctx.holdings.is_empty() {
        let _ = writeln!(p, "The person holds {} positions (use get_portfolio for details).", ctx.holdings.len());
    }
    p
}

/// What a round of the model said.
struct Round {
    content: String,
    calls: Vec<Call>,
}

struct Call {
    id: String,
    name: String,
    args: String,
}

fn net_error(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "The AI stopped answering in time. Try again.".to_string()
    } else {
        format!("Couldn't reach the AI gateway: {}", e.without_url())
    }
}

/// A gateway error as one plain sentence.
fn gateway_error(status: reqwest::StatusCode, body: &str) -> String {
    let v: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    let why = v["error"]["message"].as_str().or_else(|| v["detail"].as_str()).or_else(|| v["message"].as_str());
    match status.as_u16() {
        429 => "The AI gateway is busy (rate-limited). Try again in a minute.".to_string(),
        401 | 403 => "The AI gateway refused (not allowed). Check the gateway address in Settings.".to_string(),
        404 => "The AI gateway has no such model or address. Check the model and address in Settings.".to_string(),
        _ => format!("The AI gateway refused ({status}): {}", why.unwrap_or("no reason given")),
    }
}

/// One request to the model, streamed: text and reasoning go out through
/// `emit` as they arrive, tool calls are gathered and returned.
async fn stream_round(
    client: &reqwest::Client,
    s: &Settings,
    messages: &[Value],
    with_tools: bool,
    emit: &(dyn Fn(Event) + Send + Sync),
) -> Result<Round, String> {
    let mut body = json!({
        "model": s.model,
        "messages": messages,
        "stream": true,
        "max_tokens": 16000,
        "temperature": 0.5,
        "reasoning_effort": s.effort,
    });
    if with_tools {
        body["tools"] = tools::definitions(s.tavily.is_some());
        body["tool_choice"] = json!("auto");
    }
    let url = format!("{}/chat/completions", s.url.trim_end_matches('/'));
    let resp = client.post(&url).json(&body).send().await.map_err(net_error)?;
    let status = resp.status();
    if !status.is_success() {
        let text = resp.text().await.unwrap_or_default();
        return Err(gateway_error(status, &text));
    }
    let streaming = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("event-stream"));

    let mut round = Round { content: String::new(), calls: Vec::new() };
    if !streaming {
        // A gateway that ignored `stream`: one complete message.
        let text = resp.text().await.map_err(net_error)?;
        let v: Value = serde_json::from_str(&text).map_err(|_| "The AI gateway sent something unreadable.")?;
        if let Some(m) = v["error"]["message"].as_str() {
            return Err(format!("The AI gateway said: {m}"));
        }
        let msg = &v["choices"][0]["message"];
        if let Some(t) = msg["content"].as_str().filter(|t| !t.is_empty()) {
            round.content = t.to_string();
            emit(Event::Text { delta: round.content.clone() });
        }
        for c in msg["tool_calls"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
            round.calls.push(Call {
                id: c["id"].as_str().unwrap_or_default().to_string(),
                name: c["function"]["name"].as_str().unwrap_or_default().to_string(),
                args: c["function"]["arguments"].as_str().unwrap_or("{}").to_string(),
            });
        }
        return Ok(round);
    }

    let mut bytes = resp.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    'read: while let Some(chunk) = bytes.next().await {
        buf.extend_from_slice(&chunk.map_err(net_error)?);
        while let Some(nl) = buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = buf.drain(..=nl).collect();
            let line = String::from_utf8_lossy(&line);
            let line = line.trim();
            let Some(data) = line.strip_prefix("data:") else { continue };
            let data = data.trim();
            if data == "[DONE]" {
                break 'read;
            }
            let Ok(v) = serde_json::from_str::<Value>(data) else { continue };
            if let Some(m) = v["error"]["message"].as_str() {
                return Err(format!("The AI gateway said: {m}"));
            }
            let delta = &v["choices"][0]["delta"];
            if let Some(t) = delta["content"].as_str().filter(|t| !t.is_empty()) {
                round.content.push_str(t);
                emit(Event::Text { delta: t.to_string() });
            }
            if let Some(t) =
                delta["reasoning_content"].as_str().or_else(|| delta["reasoning"].as_str()).filter(|t| !t.is_empty())
            {
                emit(Event::Thinking { delta: t.to_string() });
            }
            for tc in delta["tool_calls"].as_array().map(|a| a.as_slice()).unwrap_or_default() {
                let i = tc["index"].as_u64().unwrap_or(0) as usize;
                while round.calls.len() <= i {
                    round.calls.push(Call { id: String::new(), name: String::new(), args: String::new() });
                }
                let c = &mut round.calls[i];
                if let Some(id) = tc["id"].as_str().filter(|x| !x.is_empty()) {
                    c.id = id.to_string();
                }
                if let Some(n) = tc["function"]["name"].as_str().filter(|x| !x.is_empty())
                    && c.name.is_empty()
                {
                    c.name = n.to_string();
                }
                if let Some(a) = tc["function"]["arguments"].as_str() {
                    c.args.push_str(a);
                }
            }
        }
    }
    Ok(round)
}

fn cap(mut s: String) -> String {
    if s.chars().count() > RESULT_CAP {
        s = s.chars().take(RESULT_CAP).collect::<String>() + "\n[cut: too long]";
    }
    s
}

/// Keeps the conversation to its latest messages, starting at a person's
/// message so a tool result never loses its call.
fn trim(history: &mut Vec<Value>) {
    if history.len() <= KEEP {
        return;
    }
    let mut cut = history.len() - KEEP;
    while cut < history.len() && history[cut]["role"] != "user" {
        cut += 1;
    }
    history.drain(..cut.min(history.len().saturating_sub(1)));
}

/// Runs one turn. `history` ends with the person's message; the assistant's
/// messages and tool results are added to it as they happen.
pub async fn run(
    client: &reqwest::Client,
    settings: &Settings,
    history: &mut Vec<Value>,
    ctx: &Context,
    emit: &(dyn Fn(Event) + Send + Sync),
) -> Result<(), String> {
    let env = tools::Env::new(client, settings, ctx).await;
    let system = json!({"role": "system", "content": system_prompt(settings, ctx)});
    for round_no in 0..=MAX_ROUNDS {
        trim(history);
        let mut messages = vec![system.clone()];
        messages.extend(history.iter().cloned());
        let with_tools = round_no < MAX_ROUNDS;
        let round = stream_round(client, settings, &messages, with_tools, emit).await?;
        let mut calls = round.calls;
        calls.retain(|c| !c.name.is_empty());
        if round.content.trim().is_empty() && calls.is_empty() {
            return Err("The model answered with nothing. Try again, or raise the effort in Settings.".into());
        }
        for (i, c) in calls.iter_mut().enumerate() {
            if c.id.is_empty() {
                c.id = format!("call_{round_no}_{i}");
            }
        }
        let mut msg = json!({"role": "assistant", "content": round.content});
        if !calls.is_empty() {
            msg["tool_calls"] = calls
                .iter()
                .map(|c| {
                    json!({"id": c.id, "type": "function", "function": {
                        "name": c.name,
                        "arguments": if c.args.trim().is_empty() { "{}" } else { c.args.as_str() }
                    }})
                })
                .collect();
        }
        history.push(msg);
        if calls.is_empty() || !with_tools {
            return Ok(());
        }
        let parsed: Vec<(String, String, Value)> = calls
            .iter()
            .map(|c| (c.id.clone(), c.name.clone(), serde_json::from_str(&c.args).unwrap_or(Value::Null)))
            .collect();
        for (id, name, args) in &parsed {
            emit(Event::ToolStart { call: id.clone(), name: name.clone(), label: tools::label(name, args) });
        }
        let results = futures_util::future::join_all(parsed.iter().map(|(id, name, args)| async {
            let out = env.run(name, args).await;
            emit(Event::ToolDone { call: id.clone(), ok: out.ok, note: out.note.clone() });
            if let Some(w) = out.widget.clone() {
                emit(Event::Widget { call: id.clone(), widget: w });
            }
            out
        }))
        .await;
        for ((id, _, _), out) in parsed.iter().zip(results) {
            history.push(json!({"role": "tool", "tool_call_id": id, "content": cap(out.text)}));
        }
    }
    Ok(())
}

/// A tiny request that proves the address, the model and the gateway work.
pub async fn ping(client: &reqwest::Client, s: &Settings) -> Result<String, String> {
    let body = json!({
        "model": s.model,
        "messages": [{"role": "user", "content": "Reply with the single word: ready"}],
        "max_tokens": 200,
        "reasoning_effort": "none",
    });
    let url = format!("{}/chat/completions", s.url.trim_end_matches('/'));
    let resp = client.post(&url).json(&body).send().await.map_err(net_error)?;
    let status = resp.status();
    let text = resp.text().await.map_err(net_error)?;
    if !status.is_success() {
        return Err(gateway_error(status, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "The AI gateway sent something unreadable.".to_string())?;
    let model = v["model"].as_str().unwrap_or(&s.model).to_string();
    Ok(model)
}

/// The models the gateway offers (`GET /models`).
pub async fn models(client: &reqwest::Client, url: &str) -> Result<Vec<String>, String> {
    let resp = client
        .get(format!("{}/models", url.trim_end_matches('/')))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(net_error)?;
    let status = resp.status();
    let text = resp.text().await.map_err(net_error)?;
    if !status.is_success() {
        return Err(gateway_error(status, &text));
    }
    let v: Value = serde_json::from_str(&text).map_err(|_| "The AI gateway sent something unreadable.".to_string())?;
    let mut ids: Vec<String> = v["data"]
        .as_array()
        .map(|a| a.iter().filter_map(|m| m["id"].as_str()).map(String::from).collect())
        .unwrap_or_default();
    ids.sort();
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A gateway on localhost that answers each request with the next
    /// canned event stream, and keeps the request bodies it saw.
    async fn gateway(replies: Vec<String>) -> (String, Arc<Mutex<Vec<Value>>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        tokio::spawn(async move {
            for reply in replies {
                let (mut sock, _) = listener.accept().await.unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let (head, len) = loop {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                    if let Some(end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..end]).to_lowercase();
                        let len = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length:"))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        break (end + 4, len);
                    }
                };
                while buf.len() < head + len {
                    let n = sock.read(&mut chunk).await.unwrap();
                    buf.extend_from_slice(&chunk[..n]);
                }
                log.lock().unwrap().push(serde_json::from_slice(&buf[head..head + len]).unwrap());
                let out =
                    format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{reply}");
                sock.write_all(out.as_bytes()).await.unwrap();
            }
        });
        (url, seen)
    }

    fn sse(chunks: &[Value]) -> String {
        let mut s: String = chunks.iter().map(|c| format!("data: {c}\n\n")).collect();
        s.push_str("data: [DONE]\n\n");
        s
    }

    fn test_client() -> reqwest::Client {
        let _ = rustls::crypto::ring::default_provider().install_default();
        reqwest::Client::builder().no_proxy().build().unwrap()
    }

    fn settings(url: String) -> Settings {
        Settings { url, model: "m".into(), effort: "low".into(), bars: 10, tavily: None }
    }

    #[tokio::test]
    async fn a_turn_streams_runs_a_tool_and_answers() {
        let args = r#"{"title":"Key figures","items":[{"label":"P/E","value":"24","tone":"up"}]}"#;
        let (a, b) = args.split_at(20);
        let first = sse(&[
            json!({"choices":[{"delta":{"reasoning_content":"thinking"}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"show_metrics","arguments":a}}]}}]}),
            json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":b}}]}}]}),
        ]);
        let second = sse(&[
            json!({"choices":[{"delta":{"content":"Looks "}}]}),
            json!({"choices":[{"delta":{"content":"fine."}}]}),
        ]);
        let (url, seen) = gateway(vec![first, second]).await;
        let events = Arc::new(Mutex::new(Vec::new()));
        let sink = events.clone();
        let emit = move |e: Event| sink.lock().unwrap().push(e);
        let mut history = vec![json!({"role": "user", "content": "show me figures"})];
        let ctx = Context { symbol: "AAPL".into(), range: "6m".into(), ..Context::default() };
        run(&test_client(), &settings(url), &mut history, &ctx, &emit).await.unwrap();

        let ev = events.lock().unwrap().clone();
        assert!(ev.contains(&Event::Thinking { delta: "thinking".into() }));
        assert!(ev.iter().any(|e| matches!(e, Event::ToolStart { name, .. } if name == "show_metrics")));
        assert!(ev.iter().any(
            |e| matches!(e, Event::Widget { widget: Widget::Metrics { items, .. }, .. } if items[0].tone == "up")
        ));
        let text: String =
            ev.iter().filter_map(|e| if let Event::Text { delta } = e { Some(delta.as_str()) } else { None }).collect();
        assert_eq!(text, "Looks fine.");
        // user, assistant(tool call), tool result, assistant(answer)
        let roles: Vec<&str> = history.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["user", "assistant", "tool", "assistant"]);
        assert_eq!(history[1]["tool_calls"][0]["function"]["arguments"], args);
        // The second request carried the tool result back to the model.
        let bodies = seen.lock().unwrap();
        assert_eq!(bodies.len(), 2);
        assert_eq!(bodies[0]["stream"], true);
        assert_eq!(bodies[0]["reasoning_effort"], "low");
        assert!(bodies[0]["tools"].as_array().unwrap().len() > 10);
        assert_eq!(bodies[1]["messages"].as_array().unwrap().last().unwrap()["role"], "tool");
    }

    #[tokio::test]
    async fn a_refusal_becomes_a_plain_error() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut chunk = [0u8; 8192];
            let _ = sock.read(&mut chunk).await;
            let body = r#"{"error":{"message":"no such model"}}"#;
            let out = format!(
                "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(out.as_bytes()).await.unwrap();
        });
        let mut history = vec![json!({"role": "user", "content": "hi"})];
        let err = run(&test_client(), &settings(url), &mut history, &Context::default(), &|_| {}).await.unwrap_err();
        assert!(err.contains("no such model"), "{err}");
    }

    #[test]
    fn trimming_starts_at_a_persons_message() {
        let mut h: Vec<Value> = Vec::new();
        for i in 0..60 {
            h.push(json!({"role": "user", "content": i}));
            h.push(json!({"role": "assistant", "content": null, "tool_calls": []}));
            h.push(json!({"role": "tool", "tool_call_id": "x", "content": "r"}));
        }
        trim(&mut h);
        assert!(h.len() <= KEEP);
        assert_eq!(h[0]["role"], "user");
    }

    #[test]
    fn long_results_are_cut() {
        let long = "x".repeat(RESULT_CAP * 2);
        assert!(cap(long).len() < RESULT_CAP + 40);
        assert_eq!(cap("short".into()), "short");
    }

    #[test]
    fn gateway_errors_read_plainly() {
        let busy = gateway_error(reqwest::StatusCode::TOO_MANY_REQUESTS, "{}");
        assert!(busy.contains("busy"));
        let other = gateway_error(reqwest::StatusCode::BAD_REQUEST, r#"{"error":{"message":"bad model"}}"#);
        assert!(other.contains("bad model"));
    }

    #[test]
    fn the_prompt_names_the_screen() {
        let s = Settings { url: String::new(), model: String::new(), effort: "low".into(), bars: 10, tavily: None };
        let ctx = Context {
            symbol: "AAPL".into(),
            range: "6m".into(),
            watchlist: vec![Quote { symbol: "AAPL".into(), price: Some(190.0), change_pct: Some(1.2) }],
            ..Context::default()
        };
        let p = system_prompt(&s, &ctx);
        assert!(p.contains("On screen now: AAPL") && p.contains("AAPL 190.00 (+1.20%)"));
        assert!(p.contains("not set up"));
    }
}
