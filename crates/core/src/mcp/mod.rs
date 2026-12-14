//! Sontara as an MCP server.
//!
//! The Model Context Protocol lets an AI assistant (Claude Desktop, Claude
//! Code, Cursor, and others) call tools. This module answers over stdio:
//! one JSON-RPC 2.0 message per line in, one per line out. The terminal app
//! starts it with `sontara mcp`.
//!
//! Only standard output carries protocol messages; anything else a caller
//! wants to say must go to standard error.
//!
//! The tools (see [`tools`]) read market data and never change anything.

pub mod extras;
pub mod tools;

use std::sync::Arc;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

/// Protocol versions this server speaks, newest first.
pub const SUPPORTED: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// One tool call may take this long before the assistant is told it timed out.
const CALL_LIMIT: Duration = Duration::from_secs(90);

/// A tool's text is cut at about this many bytes, so one answer never floods the assistant.
const MAX_TEXT: usize = 100_000;

const INSTRUCTIONS: &str = "Sontara market data. Every tool only reads. Quotes and charts come from free public \
sources and can be delayed, so say when a figure is not live. Start with get_quote for prices, analyze_chart for a \
technical read of a ticker, get_company and get_graham_value for fundamentals, and get_news for headlines. \
When you do not know a ticker, call search_symbol first instead of guessing. get_supply_chain maps a company's \
suppliers and customers; get_member_profile and get_trump_trades show what politicians trade; get_whales, \
get_big_transfers, get_btc_richlist, get_crypto_treasuries and investigate_btc_address cover crypto whales and the \
Bitcoin chain (an address verdict is an inference, never proof); compare_macro correlates two economic measures across \
countries. Tools also return their facts as structured data \
next to the text. This is information, not investment advice.";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

fn failure(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message.into()}})
}

fn success(id: Value, result: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

/// Cuts `s` to at most `max` bytes, on a character edge, and says so.
fn clip(mut s: String, max: usize) -> String {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
    s.push_str("\n[cut: the answer was too long]");
    s
}

pub struct Server {
    env: tools::Env,
}

impl Server {
    /// A server with the saved keys and settings loaded.
    pub async fn new() -> Self {
        Self { env: tools::Env::new().await }
    }

    #[cfg(test)]
    fn offline() -> Self {
        Self { env: tools::Env::offline() }
    }

    /// Answers one line from the client: a request, a notification, or a
    /// batch of them. `None` when nothing is to be sent back.
    pub async fn handle_line(&self, line: &str) -> Option<String> {
        let reply = match serde_json::from_str::<Value>(line) {
            Err(e) => Some(failure(Value::Null, PARSE_ERROR, format!("Parse error: {e}"))),
            Ok(Value::Array(batch)) if batch.is_empty() => {
                Some(failure(Value::Null, INVALID_REQUEST, "Invalid Request: empty batch"))
            }
            Ok(Value::Array(batch)) => {
                let answers: Vec<Value> = futures_util::future::join_all(batch.into_iter().map(|m| self.handle(m)))
                    .await
                    .into_iter()
                    .flatten()
                    .collect();
                (!answers.is_empty()).then_some(Value::Array(answers))
            }
            Ok(msg) => self.handle(msg).await,
        };
        reply.map(|v| v.to_string())
    }

    /// Answers one message. Notifications and replies from the client get no answer.
    pub async fn handle(&self, msg: Value) -> Option<Value> {
        let Some(obj) = msg.as_object() else {
            return Some(failure(Value::Null, INVALID_REQUEST, "Invalid Request: not an object"));
        };
        let id = obj.get("id").filter(|v| !v.is_null()).cloned();
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            // A reply to something this server asked: it asks nothing.
            if obj.contains_key("result") || obj.contains_key("error") {
                return None;
            }
            return Some(failure(id.unwrap_or(Value::Null), INVALID_REQUEST, "Invalid Request: no method"));
        };
        if obj.get("jsonrpc").and_then(Value::as_str) != Some("2.0") {
            return Some(failure(
                id.unwrap_or(Value::Null),
                INVALID_REQUEST,
                "Invalid Request: jsonrpc must be \"2.0\"",
            ));
        }
        // No id: a notification (initialized, cancelled, ...). Never answered.
        let id = id?;
        let params = obj.get("params").cloned().unwrap_or(Value::Null);
        Some(match self.dispatch(method, params).await {
            Ok(result) => success(id, result),
            Err((code, message)) => failure(id, code, message),
        })
    }

    async fn dispatch(&self, method: &str, params: Value) -> Result<Value, (i64, String)> {
        match method {
            "initialize" => {
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                let version = SUPPORTED.iter().find(|v| **v == asked).copied().unwrap_or(SUPPORTED[0]);
                Ok(json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": {"listChanged": false},
                        "resources": {"subscribe": false, "listChanged": false},
                        "prompts": {"listChanged": false}
                    },
                    "serverInfo": {"name": "sontara", "title": "Sontara", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": INSTRUCTIONS
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools::definitions()})),
            "tools/call" => self.call(params).await,
            "resources/list" => Ok(json!({"resources": extras::resources()})),
            "resources/templates/list" => Ok(json!({"resourceTemplates": extras::templates()})),
            "resources/read" => {
                let uri =
                    params["uri"].as_str().ok_or((INVALID_PARAMS, "Invalid params: `uri` is required".to_string()))?;
                extras::read(&self.env, uri).await
            }
            "prompts/list" => Ok(json!({"prompts": extras::prompts()})),
            "prompts/get" => {
                let name = params["name"]
                    .as_str()
                    .ok_or((INVALID_PARAMS, "Invalid params: `name` is required".to_string()))?;
                extras::prompt(name, &params["arguments"])
            }
            other => Err((METHOD_NOT_FOUND, format!("Method not found: {other}"))),
        }
    }

    async fn call(&self, params: Value) -> Result<Value, (i64, String)> {
        let name = params["name"].as_str().ok_or((INVALID_PARAMS, "Invalid params: `name` is required".to_string()))?;
        if !tools::NAMES.contains(&name) {
            return Err((INVALID_PARAMS, format!("Unknown tool: {name}")));
        }
        let args = match &params["arguments"] {
            Value::Null => json!({}),
            v @ Value::Object(_) => v.clone(),
            _ => return Err((INVALID_PARAMS, "Invalid params: `arguments` must be an object".into())),
        };
        // A failing tool is a normal answer the assistant can read and act on,
        // not a protocol error.
        let (text, data, is_error) = match tokio::time::timeout(CALL_LIMIT, self.env.run(name, &args)).await {
            Ok(Ok(a)) => (a.text, a.data, false),
            Ok(Err(e)) => (format!("Error: {e}"), None, true),
            Err(_) => (format!("Error: {name} took longer than {} seconds", CALL_LIMIT.as_secs()), None, true),
        };
        let mut result = json!({"content": [{"type": "text", "text": clip(text, MAX_TEXT)}], "isError": is_error});
        // The same facts as data, unless they would flood the client: the text is always there.
        if let Some(d) = data.filter(|d| d.to_string().len() <= MAX_TEXT) {
            result["structuredContent"] = d;
        }
        Ok(result)
    }
}

/// Serves MCP on standard input and output until the client closes it.
pub async fn serve_stdio() -> std::io::Result<()> {
    let server = Arc::new(Server::new().await);
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    let writer = tokio::spawn(async move {
        let mut out = tokio::io::stdout();
        while let Some(line) = rx.recv().await {
            out.write_all(line.as_bytes()).await?;
            out.write_all(b"\n").await?;
            out.flush().await?;
        }
        Ok::<(), std::io::Error>(())
    });

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    let mut running = tokio::task::JoinSet::new();
    // Each message runs on its own task, so a slow tool never holds up a ping.
    while let Some(line) = lines.next_line().await? {
        if line.trim().is_empty() {
            continue;
        }
        let (server, tx) = (server.clone(), tx.clone());
        running.spawn(async move {
            if let Some(reply) = server.handle_line(&line).await {
                let _ = tx.send(reply);
            }
        });
    }
    while running.join_next().await.is_some() {}
    drop(tx);
    writer.await.map_err(std::io::Error::other)?
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn ask(line: &str) -> Value {
        let reply = Server::offline().handle_line(line).await.expect("an answer");
        serde_json::from_str(&reply).expect("the answer is JSON")
    }

    #[tokio::test]
    async fn initialize_agrees_on_a_version() {
        for v in SUPPORTED {
            let r = ask(&format!(
                r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"{v}"}}}}"#
            ))
            .await;
            assert_eq!(r["result"]["protocolVersion"], v);
            assert_eq!(r["result"]["serverInfo"]["name"], "sontara");
            assert_eq!(r["result"]["capabilities"]["tools"]["listChanged"], false);
        }
        let r =
            ask(r#"{"jsonrpc":"2.0","id":"a","method":"initialize","params":{"protocolVersion":"1999-01-01"}}"#).await;
        assert_eq!(r["id"], "a");
        assert_eq!(r["result"]["protocolVersion"], SUPPORTED[0]);
        let r = ask(r#"{"jsonrpc":"2.0","id":2,"method":"initialize"}"#).await;
        assert_eq!(r["result"]["protocolVersion"], SUPPORTED[0]);
    }

    #[tokio::test]
    async fn notifications_and_client_replies_get_no_answer() {
        let s = Server::offline();
        assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).await.is_none());
        assert!(
            s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":3}}"#)
                .await
                .is_none()
        );
        assert!(s.handle_line(r#"{"jsonrpc":"2.0","id":9,"result":{}}"#).await.is_none());
    }

    #[tokio::test]
    async fn ping_answers_with_the_same_id() {
        let r = ask(r#"{"jsonrpc":"2.0","id":41,"method":"ping"}"#).await;
        assert_eq!(r["id"], 41);
        assert_eq!(r["result"], json!({}));
    }

    #[tokio::test]
    async fn the_tool_list_is_complete() {
        let r = ask(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#).await;
        let names: Vec<&str> =
            r["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(names, tools::NAMES);
    }

    #[tokio::test]
    async fn resources_and_prompts_are_offered() {
        let init =
            ask(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#).await;
        assert!(init["result"]["capabilities"]["resources"].is_object());
        assert!(init["result"]["capabilities"]["prompts"].is_object());
        let r = ask(r#"{"jsonrpc":"2.0","id":2,"method":"resources/list"}"#).await;
        assert!(r["result"]["resources"].as_array().unwrap().iter().any(|x| x["uri"] == "sontara://guide"));
        let t = ask(r#"{"jsonrpc":"2.0","id":3,"method":"resources/templates/list"}"#).await;
        assert_eq!(t["result"]["resourceTemplates"][0]["uriTemplate"], "sontara://analysis/{symbol}");
        let g = ask(r#"{"jsonrpc":"2.0","id":4,"method":"resources/read","params":{"uri":"sontara://guide"}}"#).await;
        assert!(g["result"]["contents"][0]["text"].as_str().unwrap().contains("investment advice"));
        let missing =
            ask(r#"{"jsonrpc":"2.0","id":5,"method":"resources/read","params":{"uri":"sontara://nope"}}"#).await;
        assert_eq!(missing["error"]["code"], -32002);
        let noparam = ask(r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{}}"#).await;
        assert_eq!(noparam["error"]["code"], -32602);
        let p = ask(r#"{"jsonrpc":"2.0","id":7,"method":"prompts/list"}"#).await;
        assert!(p["result"]["prompts"].as_array().unwrap().len() >= 8);
        let got = ask(r#"{"jsonrpc":"2.0","id":8,"method":"prompts/get","params":{"name":"analyze_stock","arguments":{"symbol":"NVDA"}}}"#).await;
        assert!(got["result"]["messages"][0]["content"]["text"].as_str().unwrap().contains("NVDA"));
        let bad = ask(r#"{"jsonrpc":"2.0","id":9,"method":"prompts/get","params":{"name":"analyze_stock"}}"#).await;
        assert_eq!(bad["error"]["code"], -32602);
    }

    #[test]
    fn the_readme_documents_every_tool() {
        let readme = include_str!("../../../../README.md");
        for name in tools::NAMES {
            assert!(readme.contains(&format!("| `{name}` |")), "README.md has no table row for {name}");
        }
    }

    #[test]
    fn the_settings_page_lists_what_the_server_lists() {
        let s = tools::summaries();
        assert_eq!(s.len(), tools::NAMES.len());
        assert!(s.iter().all(|(n, d)| tools::NAMES.contains(&n.as_str()) && !d.is_empty() && !d.ends_with('.')));
    }

    #[tokio::test]
    async fn protocol_errors_have_the_right_codes() {
        let r = ask(r#"{"jsonrpc":"2.0","id":1,"method":"completion/complete"}"#).await;
        assert_eq!(r["error"]["code"], METHOD_NOT_FOUND);
        let r = ask("{not json").await;
        assert_eq!(r["error"]["code"], PARSE_ERROR);
        assert_eq!(r["id"], Value::Null);
        let r = ask(r#"{"id":1,"method":"ping"}"#).await;
        assert_eq!(r["error"]["code"], INVALID_REQUEST);
        let r = ask(r#"[]"#).await;
        assert_eq!(r["error"]["code"], INVALID_REQUEST);
        let r = ask(r#"42"#).await;
        assert_eq!(r["error"]["code"], INVALID_REQUEST);
        let r = ask(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nope"}}"#).await;
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
        let r = ask(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{}}"#).await;
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
        let r = ask(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_quote","arguments":[1]}}"#)
            .await;
        assert_eq!(r["error"]["code"], INVALID_PARAMS);
    }

    #[tokio::test]
    async fn a_failing_tool_is_a_result_the_assistant_can_read() {
        let r = ask(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"get_news","arguments":{"symbol":"bad symbol!"}}}"#).await;
        assert!(r.get("error").is_none());
        assert_eq!(r["result"]["isError"], true);
        assert!(r["result"]["content"][0]["text"].as_str().unwrap().starts_with("Error: "));
        let r = ask(r#"{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"get_news"}}"#).await;
        assert_eq!(r["result"]["isError"], true, "a missing argument is a tool error");
    }

    #[tokio::test]
    async fn a_batch_answers_each_request_and_skips_notifications() {
        let r = ask(r#"[{"jsonrpc":"2.0","id":1,"method":"ping"},{"jsonrpc":"2.0","method":"notifications/initialized"},{"jsonrpc":"2.0","id":2,"method":"ping"}]"#).await;
        let ids: Vec<&Value> = r.as_array().unwrap().iter().map(|x| &x["id"]).collect();
        assert_eq!(ids, [1, 2]);
        assert!(
            Server::offline()
                .handle_line(r#"[{"jsonrpc":"2.0","method":"notifications/initialized"}]"#)
                .await
                .is_none()
        );
    }

    #[test]
    fn long_answers_are_cut_on_a_character_edge() {
        let s = "é".repeat(100);
        let c = clip(s.clone(), 11);
        assert!(c.starts_with("ééééé") && c.contains("[cut"));
        assert_eq!(clip("short".into(), 100), "short");
    }
}
