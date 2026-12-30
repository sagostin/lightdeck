//! MCP server: lets an AI client on this computer (Claude Code, opencode…) set up the show
//! that's open. This side only speaks the protocol over HTTP on 127.0.0.1. The tools are in the
//! UI (`src/lib/mcp/tools.ts`), which owns editing: each call is passed to it as an `mcp_call`
//! event and answered with the `mcp_reply` command.
//!
//! Both kinds of client are served, statelessly: those that describe themselves on every request
//! (2026-07-28) and those that start with `initialize` (2025-11-25 and earlier).

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

const MODERN: &str = "2026-07-28";
const LEGACY: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];
const META_VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const META_CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const META_SERVER: &str = "io.modelcontextprotocol/serverInfo";
/// Fixture files are the biggest thing sent.
const MAX_BODY: usize = 8 * 1024 * 1024;
const CALL_TIMEOUT: Duration = Duration::from_secs(60);

/// Kept in its own file, so it's never part of a project or a settings export.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub port: u16,
    /// Clients must send this: other programs and web pages on this computer can reach the port too.
    pub token: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self { enabled: false, port: 47810, token: String::new() }
    }
}

#[derive(Debug, Clone, Default)]
struct Catalog {
    tools: Vec<Value>,
    instructions: String,
}

/// The UI's answer to a tool call.
#[derive(Debug, Clone, Deserialize)]
pub struct Reply {
    pub text: String,
    /// The tool refused or failed; `text` says why.
    pub error: bool,
}

type Pending = Pin<Box<dyn Future<Output = Reply> + Send>>;

/// Answers requests. Knows nothing about sockets or the app, so tests can drive it.
struct Handler {
    token: String,
    catalog: Mutex<Option<Catalog>>,
    call: Box<dyn Fn(String, Value) -> Pending + Send + Sync>,
}

struct Answer {
    status: StatusCode,
    body: Option<Value>,
}

fn rpc_error(status: StatusCode, id: Value, code: i32, message: impl Into<String>, data: Option<Value>) -> Answer {
    let mut error = json!({"code": code, "message": message.into()});
    if let Some(d) = data {
        error["data"] = d;
    }
    let mut body = json!({"jsonrpc": "2.0", "error": error});
    if !id.is_null() {
        body["id"] = id;
    }
    Answer { status, body: Some(body) }
}

fn plain(status: StatusCode) -> Answer {
    Answer { status, body: None }
}

fn header<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get(name).and_then(|v| v.to_str().ok()).map(str::trim)
}

/// Is a "host" or "host:port" this computer? Anything else is a web page using a name that
/// has been pointed at 127.0.0.1.
fn is_local(host: &str) -> bool {
    let name = match host.rsplit_once(':') {
        Some((n, port)) if port.chars().all(|c| c.is_ascii_digit()) => n,
        _ => host,
    };
    ["127.0.0.1", "localhost", "[::1]"].contains(&name.to_ascii_lowercase().as_str())
}

fn origin_ok(origin: &str) -> bool {
    origin.strip_prefix("http://").or_else(|| origin.strip_prefix("https://")).is_some_and(is_local)
}

/// Compares every byte, so timing doesn't give the token away.
fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

/// Header values that aren't plain text arrive as `=?base64?…?=`.
fn decoded(v: &str) -> Option<String> {
    use base64::Engine;
    match v.strip_prefix("=?base64?").and_then(|x| x.strip_suffix("?=")) {
        Some(b) => String::from_utf8(base64::engine::general_purpose::STANDARD.decode(b).ok()?).ok(),
        None => Some(v.to_string()),
    }
}

fn server_info() -> Value {
    json!({"name": "lightdeck", "title": "LightDeck", "version": env!("CARGO_PKG_VERSION")})
}

impl Handler {
    /// Who may talk to us at all. None = go ahead.
    fn refuse(&self, h: &HeaderMap) -> Option<StatusCode> {
        if !header(h, "host").is_some_and(is_local) || h.get("origin").is_some_and(|o| !o.to_str().is_ok_and(origin_ok)) {
            return Some(StatusCode::FORBIDDEN);
        }
        let given = header(h, "authorization").and_then(|a| a.split_once(' ')).filter(|(k, _)| k.eq_ignore_ascii_case("bearer")).map(|(_, t)| t.trim());
        if self.token.is_empty() || !given.is_some_and(|t| same_secret(t, &self.token)) {
            return Some(StatusCode::UNAUTHORIZED);
        }
        None
    }

    async fn post(&self, h: &HeaderMap, body: &[u8]) -> Answer {
        use StatusCode as S;
        let Ok(msg) = serde_json::from_slice::<Value>(body) else {
            return rpc_error(S::BAD_REQUEST, Value::Null, -32700, "The request isn't JSON", None);
        };
        if !msg.is_object() || msg["jsonrpc"] != "2.0" {
            return rpc_error(S::BAD_REQUEST, Value::Null, -32600, "Expected one JSON-RPC 2.0 message", None);
        }
        let id = msg["id"].clone();
        let Some(method) = msg["method"].as_str() else {
            return plain(S::ACCEPTED); // a response; we never ask anything
        };
        if id.is_null() {
            return plain(S::ACCEPTED); // a notification
        }
        let params = &msg["params"];
        let meta = &params["_meta"];
        let sent = header(h, "mcp-protocol-version");
        let modern = !meta[META_VERSION].is_null() || sent == Some(MODERN) || method == "server/discover";
        if modern {
            let Some(version) = meta[META_VERSION].as_str() else {
                return rpc_error(S::BAD_REQUEST, id, -32602, format!("_meta is missing {META_VERSION}"), None);
            };
            if sent != Some(version) {
                return rpc_error(S::BAD_REQUEST, id, -32020, "The MCP-Protocol-Version header doesn't match the request", None);
            }
            if version != MODERN {
                let supported: Vec<&str> = std::iter::once(MODERN).chain(LEGACY).collect();
                return rpc_error(S::BAD_REQUEST, id, -32022, "Unsupported protocol version", Some(json!({"supported": supported, "requested": version})));
            }
            if !meta[META_CAPABILITIES].is_object() {
                return rpc_error(S::BAD_REQUEST, id, -32602, format!("_meta is missing {META_CAPABILITIES}"), None);
            }
            if header(h, "mcp-method") != Some(method) {
                return rpc_error(S::BAD_REQUEST, id, -32020, "The Mcp-Method header doesn't match the request", None);
            }
            if method == "tools/call" && header(h, "mcp-name").and_then(decoded).as_deref() != params["name"].as_str() {
                return rpc_error(S::BAD_REQUEST, id, -32020, "The Mcp-Name header doesn't match the request", None);
            }
        } else if method != "initialize" && sent.is_some_and(|v| !LEGACY.contains(&v)) {
            return rpc_error(S::BAD_REQUEST, id, -32600, "Unsupported MCP-Protocol-Version", None);
        }

        let catalog = self.catalog.lock().unwrap().clone();
        let instructions = catalog.as_ref().map(|c| c.instructions.clone()).unwrap_or_default();
        let mut result = match method {
            "server/discover" => json!({
                "supportedVersions": std::iter::once(MODERN).chain(LEGACY).collect::<Vec<_>>(),
                "capabilities": {"tools": {}}, "instructions": instructions, "ttlMs": 0, "cacheScope": "private",
            }),
            "initialize" if !modern => {
                let asked = params["protocolVersion"].as_str().unwrap_or_default();
                let version = LEGACY.iter().find(|v| **v == asked).unwrap_or(&LEGACY[0]);
                json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": server_info(), "instructions": instructions})
            }
            "ping" if !modern => json!({}),
            "tools/list" => match catalog {
                Some(c) => {
                    let mut r = json!({"tools": c.tools});
                    if modern {
                        r["ttlMs"] = json!(0);
                        r["cacheScope"] = json!("private");
                    }
                    r
                }
                None => return rpc_error(S::OK, id, -32603, "LightDeck is still starting; try again in a moment", None),
            },
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or_default().to_string();
                if !catalog.is_some_and(|c| c.tools.iter().any(|t| t["name"] == name.as_str())) {
                    return rpc_error(S::OK, id, -32602, format!("There's no tool \"{name}\""), None);
                }
                let args = if params["arguments"].is_null() { json!({}) } else { params["arguments"].clone() };
                let reply = (self.call)(name, args).await;
                json!({"content": [{"type": "text", "text": reply.text}], "isError": reply.error})
            }
            _ => return rpc_error(if modern { S::NOT_FOUND } else { S::OK }, id, -32601, format!("Unknown method {method}"), None),
        };
        if modern {
            result["resultType"] = json!("complete");
            result["_meta"] = json!({META_SERVER: server_info()});
        }
        Answer { status: S::OK, body: Some(json!({"jsonrpc": "2.0", "id": id, "result": result})) }
    }

    async fn serve(&self, req: Request<Incoming>) -> Response<Full<Bytes>> {
        let (head, body) = req.into_parts();
        let answer = if let Some(status) = self.refuse(&head.headers) {
            plain(status)
        } else if head.uri.path() != "/mcp" {
            plain(StatusCode::NOT_FOUND)
        } else if head.method != Method::POST {
            plain(StatusCode::METHOD_NOT_ALLOWED)
        } else {
            match Limited::new(body, MAX_BODY).collect().await {
                Ok(b) => self.post(&head.headers, &b.to_bytes()).await,
                Err(_) => plain(StatusCode::PAYLOAD_TOO_LARGE),
            }
        };
        let mut res = Response::new(Full::new(answer.body.map(|b| Bytes::from(b.to_string())).unwrap_or_default()));
        *res.status_mut() = answer.status;
        let h = res.headers_mut();
        h.insert("content-type", HeaderValue::from_static("application/json"));
        h.insert("cache-control", HeaderValue::from_static("no-store"));
        match answer.status {
            StatusCode::UNAUTHORIZED => { h.insert("www-authenticate", HeaderValue::from_static("Bearer")); }
            StatusCode::METHOD_NOT_ALLOWED => { h.insert("allow", HeaderValue::from_static("POST")); }
            _ => {}
        }
        res
    }
}

/// Serve until the task is dropped, which closes every connection too.
async fn accept(listener: tokio::net::TcpListener, handler: Arc<Handler>) {
    let mut open = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            conn = listener.accept() => match conn {
                Ok((stream, _)) => {
                    let handler = handler.clone();
                    open.spawn(async move {
                        let service = hyper::service::service_fn(move |req| {
                            let handler = handler.clone();
                            async move { Ok::<_, std::convert::Infallible>(handler.serve(req).await) }
                        });
                        let _ = hyper::server::conn::http1::Builder::new()
                            .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                            .await;
                    });
                }
                Err(_) => tokio::time::sleep(Duration::from_millis(200)).await,
            },
            Some(_) = open.join_next() => {}
        }
    }
}

// ---------- in the app ----------

#[derive(Serialize, Clone)]
pub struct Status {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub token: String,
    pub url: String,
    pub error: Option<String>,
}

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Reply>>>>;

pub struct Mcp {
    app: AppHandle,
    path: PathBuf,
    settings: Mutex<Settings>,
    catalog: Mutex<Option<Catalog>>,
    waiting: Waiting,
    next: Arc<AtomicU64>,
    running: tokio::sync::Mutex<Option<(tauri::async_runtime::JoinHandle<()>, Arc<Handler>)>>,
    error: Mutex<Option<String>>,
}

fn new_token() -> Result<String, String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|e| e.to_string())?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Write the settings so that only this user can read them.
fn save(path: &std::path::Path, s: &Settings) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    let mut f = open.open(&tmp).map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut f, &serde_json::to_vec_pretty(s).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

impl Mcp {
    pub fn new(app: AppHandle, path: PathBuf) -> Arc<Self> {
        let settings = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Arc::new(Self {
            app,
            path,
            settings: Mutex::new(settings),
            catalog: Mutex::new(None),
            waiting: Default::default(),
            next: Default::default(),
            running: Default::default(),
            error: Mutex::new(None),
        })
    }

    /// Pass a call to the UI and wait for its answer.
    fn caller(&self) -> Box<dyn Fn(String, Value) -> Pending + Send + Sync> {
        let (app, waiting, next) = (self.app.clone(), self.waiting.clone(), self.next.clone());
        Box::new(move |tool, args| {
            let (app, waiting, id) = (app.clone(), waiting.clone(), next.fetch_add(1, Ordering::Relaxed));
            Box::pin(async move {
                let (tx, rx) = oneshot::channel();
                waiting.lock().unwrap().insert(id, tx);
                let failed = |text: &str| Reply { text: text.into(), error: true };
                if app.emit("mcp_call", json!({"id": id, "tool": tool, "args": args})).is_err() {
                    waiting.lock().unwrap().remove(&id);
                    return failed("LightDeck's window isn't open");
                }
                match tokio::time::timeout(CALL_TIMEOUT, rx).await {
                    Ok(Ok(reply)) => reply,
                    _ => {
                        waiting.lock().unwrap().remove(&id);
                        failed("LightDeck didn't answer in time. The change may still have been made: call get_show before trying again.")
                    }
                }
            })
        })
    }

    /// Stop, then start again if it's switched on.
    pub async fn restart(&self) {
        let mut running = self.running.lock().await;
        if let Some((task, _)) = running.take() {
            task.abort();
            let _ = task.await; // so the port is free again
        }
        *self.error.lock().unwrap() = None;
        let s = self.settings.lock().unwrap().clone();
        if !s.enabled {
            return;
        }
        match tokio::net::TcpListener::bind(("127.0.0.1", s.port)).await {
            Ok(listener) => {
                let handler = Arc::new(Handler { token: s.token, catalog: Mutex::new(self.catalog.lock().unwrap().clone()), call: self.caller() });
                *running = Some((tauri::async_runtime::spawn(accept(listener, handler.clone())), handler));
            }
            Err(e) => *self.error.lock().unwrap() = Some(format!("Couldn't use port {}: {e}", s.port)),
        }
    }

    /// The UI is up and can take calls.
    pub async fn ready(&self, tools: Vec<Value>, instructions: String) {
        let c = Catalog { tools, instructions };
        *self.catalog.lock().unwrap() = Some(c.clone());
        if let Some((_, h)) = &*self.running.lock().await {
            *h.catalog.lock().unwrap() = Some(c);
        }
    }

    pub fn reply(&self, id: u64, reply: Reply) {
        if let Some(tx) = self.waiting.lock().unwrap().remove(&id) {
            let _ = tx.send(reply);
        }
    }

    pub async fn set(&self, enabled: bool, port: u16, fresh_token: bool) -> Result<Status, String> {
        if port < 1024 {
            return Err("Pick a port from 1024 up".into());
        }
        let mut s = self.settings.lock().unwrap().clone();
        s.enabled = enabled;
        s.port = port;
        if fresh_token || s.token.is_empty() {
            s.token = new_token()?;
        }
        save(&self.path, &s)?;
        *self.settings.lock().unwrap() = s;
        self.restart().await;
        Ok(self.status().await)
    }

    pub async fn status(&self) -> Status {
        let running = self.running.lock().await.is_some();
        let s = self.settings.lock().unwrap().clone();
        Status { enabled: s.enabled, running, port: s.port, token: s.token, url: format!("http://127.0.0.1:{}/mcp", s.port), error: self.error.lock().unwrap().clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handler() -> Handler {
        Handler {
            token: "secret".into(),
            catalog: Mutex::new(Some(Catalog { tools: vec![json!({"name": "get_show", "inputSchema": {"type": "object"}})], instructions: "Start here".into() })),
            call: Box::new(|tool, args| Box::pin(async move { Reply { text: format!("{tool} {args}"), error: false } })),
        }
    }
    fn headers(h: &[(&'static str, &str)]) -> HeaderMap {
        h.iter().map(|(k, v)| (hyper::header::HeaderName::from_static(k), HeaderValue::from_str(v).unwrap())).collect()
    }
    fn ask(h: &[(&'static str, &str)], body: Value) -> (u16, Value) {
        let a = tauri::async_runtime::block_on(handler().post(&headers(h), body.to_string().as_bytes()));
        (a.status.as_u16(), a.body.unwrap_or(Value::Null))
    }
    fn modern(method: &str, mut params: Value) -> Value {
        params["_meta"] = json!({META_VERSION: MODERN, META_CAPABILITIES: {}});
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params})
    }

    #[test]
    fn only_local_clients_with_the_token_get_in() {
        let h = handler();
        let check = |x: &[(&'static str, &str)]| h.refuse(&headers(x)).map(|s| s.as_u16());
        let auth = ("authorization", "Bearer secret");
        assert_eq!(check(&[("host", "127.0.0.1:47810"), auth]), None);
        assert_eq!(check(&[("host", "localhost:47810"), auth, ("origin", "http://localhost:5173")]), None);
        assert_eq!(check(&[("host", "127.0.0.1:47810")]), Some(401));
        assert_eq!(check(&[("host", "127.0.0.1:47810"), ("authorization", "Bearer secrex")]), Some(401));
        assert_eq!(check(&[("host", "127.0.0.1:47810"), ("authorization", "Basic secret")]), Some(401));
        for origin in ["https://evil.example", "null", "http://localhost.evil.example", "http://127.0.0.1.evil.example:80"] {
            assert_eq!(check(&[("host", "127.0.0.1:47810"), auth, ("origin", origin)]), Some(403), "{origin}");
        }
        assert_eq!(check(&[("host", "evil.example:47810"), auth]), Some(403), "a name pointed at this computer");
        assert_eq!(check(&[auth]), Some(403));
        let open = Handler { token: String::new(), ..handler() };
        assert_eq!(open.refuse(&headers(&[("host", "localhost"), ("authorization", "Bearer ")])).map(|s| s.as_u16()), Some(401), "no token set lets nobody in");
    }

    #[test]
    fn older_clients_start_with_initialize() {
        let (s, r) = ask(&[], json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18", "capabilities": {}}}));
        assert_eq!((s, r["result"]["protocolVersion"].as_str()), (200, Some("2025-06-18")));
        assert_eq!(r["result"]["instructions"], "Start here");
        let (_, r) = ask(&[], json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "1999-01-01"}}));
        assert_eq!(r["result"]["protocolVersion"], LEGACY[0]);
        assert_eq!(ask(&[], json!({"jsonrpc": "2.0", "method": "notifications/initialized"})), (202, Value::Null));
        let v = ("mcp-protocol-version", "2025-06-18");
        let (s, r) = ask(&[v], json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
        assert_eq!((s, r["result"]["tools"][0]["name"].as_str()), (200, Some("get_show")));
        assert!(r["result"].get("resultType").is_none());
        let (_, r) = ask(&[v], json!({"jsonrpc": "2.0", "id": "x", "method": "tools/call", "params": {"name": "get_show", "arguments": {"a": 1}}}));
        assert_eq!((r["id"].as_str(), r["result"]["content"][0]["text"].as_str()), (Some("x"), Some("get_show {\"a\":1}")));
        assert_eq!(ask(&[v], json!({"jsonrpc": "2.0", "id": 3, "method": "resources/list"})).1["error"]["code"], -32601);
        assert_eq!(ask(&[("mcp-protocol-version", "1999-01-01")], json!({"jsonrpc": "2.0", "id": 3, "method": "ping"})).0, 400);
    }

    #[test]
    fn current_clients_describe_themselves_each_time() {
        let v = ("mcp-protocol-version", MODERN);
        let (s, r) = ask(&[v, ("mcp-method", "server/discover")], modern("server/discover", json!({})));
        assert_eq!((s, r["result"]["supportedVersions"][0].as_str(), r["result"]["resultType"].as_str()), (200, Some(MODERN), Some("complete")));
        let call = modern("tools/call", json!({"name": "get_show"}));
        let m = ("mcp-method", "tools/call");
        assert_eq!(ask(&[v, m, ("mcp-name", "get_show")], call.clone()).1["result"]["content"][0]["text"], "get_show {}");
        assert_eq!(ask(&[v, m, ("mcp-name", "=?base64?Z2V0X3Nob3c=?=")], call.clone()).0, 200);
        // Headers must say the same as the body.
        for h in [vec![v, m], vec![v, m, ("mcp-name", "undo")], vec![v, ("mcp-name", "get_show")], vec![m, ("mcp-name", "get_show")]] {
            let (s, r) = ask(&h, call.clone());
            assert_eq!((s, r["error"]["code"].as_i64()), (400, Some(-32020)), "{h:?}");
        }
        let mut other = modern("tools/list", json!({}));
        other["params"]["_meta"][META_VERSION] = json!("2030-01-01");
        let (s, r) = ask(&[("mcp-protocol-version", "2030-01-01"), ("mcp-method", "tools/list")], other);
        assert_eq!((s, r["error"]["code"].as_i64(), r["error"]["data"]["supported"][0].as_str()), (400, Some(-32022), Some(MODERN)));
        let (s, r) = ask(&[v, ("mcp-method", "tools/list")], json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
        assert_eq!((s, r["error"]["code"].as_i64()), (400, Some(-32602)));
        assert_eq!(ask(&[v, ("mcp-method", "nope")], modern("nope", json!({}))).0, 404);
    }

    #[test]
    fn the_key_is_random_and_private() {
        let a = new_token().unwrap();
        assert!(a.len() == 64 && a != new_token().unwrap());
        let path = std::env::temp_dir().join(format!("lightdeck-mcp-{}.json", std::process::id()));
        for port in [5000, 5001] {
            save(&path, &Settings { enabled: true, port, token: a.clone() }).unwrap();
            let back: Settings = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            assert_eq!((back.port, &back.token), (port, &a));
        }
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(&path).unwrap().permissions()) & 0o777, 0o600);
        std::fs::remove_file(path).ok();
    }

    #[test]
    fn nonsense_is_refused() {
        let h = handler();
        let a = tauri::async_runtime::block_on(h.post(&HeaderMap::new(), b"{"));
        assert_eq!(a.body.unwrap()["error"]["code"], -32700);
        assert_eq!(ask(&[], json!([])).0, 400);
        assert_eq!(ask(&[], json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "rm"}})).1["error"]["code"], -32602);
    }

    #[test]
    fn answers_over_a_socket() {
        tauri::async_runtime::block_on(async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let url = format!("http://{}/mcp", listener.local_addr().unwrap());
            let task = tauri::async_runtime::spawn(accept(listener, Arc::new(handler())));
            let http = reqwest::Client::builder().no_proxy().build().unwrap();
            let ping = json!({"jsonrpc": "2.0", "id": 1, "method": "ping"});
            assert_eq!(http.post(&url).json(&ping).send().await.unwrap().status(), 401);
            let r: Value = http.post(&url).bearer_auth("secret").json(&ping).send().await.unwrap().json().await.unwrap();
            assert_eq!(r, json!({"jsonrpc": "2.0", "id": 1, "result": {}}));
            assert_eq!(http.get(&url).bearer_auth("secret").send().await.unwrap().status(), 405);
            let big = http.post(&url).bearer_auth("secret").body(vec![b' '; MAX_BODY + 1]).send().await;
            assert!(big.map(|r| r.status() == 413).unwrap_or(true), "too big (or the connection closed early)");
            task.abort();
            let _ = task.await;
            assert!(http.post(&url).bearer_auth("secret").json(&ping).send().await.is_err(), "stopped");
        });
    }
}
