//! Nookmoor exposes an ACP-provided stdio MCP server only to task and Bot chat sessions.
//! The subprocess only relays bytes. Scope, authorization and state stay in the desktop process.
use crate::{models::AcpTarget, store, AppState};
pub(crate) mod tools;
use crate::context::Manager;
use crate::AppHandle;
use serde_json::{json, Value};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown};
use std::sync::{atomic::Ordering, Arc, Weak};
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::{JoinHandle, JoinSet};
use tokio::time::timeout;
use tools as mcp_tools;
use uuid::Uuid;

const TOKEN_ENV: &str = "NOOKMOOR_MCP_TOKEN";
const PORT_ENV: &str = "NOOKMOOR_MCP_PORT";
pub(crate) const SKILL_PORT_ENV: &str = "NOOKMOOR_SKILL_PORT";
pub(crate) const SKILL_KEY_ENV: &str = "NOOKMOOR_SKILL_KEY";
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_CONNECTIONS: usize = 4;
const MAX_REQUEST: usize = 256 * 1024;
const MAX_RESPONSE: usize = 2 * 1024 * 1024;
const MODERN: &str = "2026-07-28";
const LEGACY: &str = "2025-11-25";
const SUPPORTED: &[&str] = &[MODERN, LEGACY, "2025-06-18", "2025-03-26", "2024-11-05"];
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";
const CAPABILITIES: &str = "io.modelcontextprotocol/clientCapabilities";
const CLIENT_INFO: &str = "io.modelcontextprotocol/clientInfo";
const SERVER_INFO: &str = "io.modelcontextprotocol/serverInfo";

/// The project opt-in is read-only and uses the conventional project-skill paths.
pub(crate) fn project_skill_available(project_dir: &std::path::Path) -> bool {
    let skill_dir = project_dir.join("skills").join("nookmoor");
    ["SKILL.md", "scripts/call.mjs"].iter().all(|relative| {
        std::fs::metadata(skill_dir.join(relative))
            .map(|meta| meta.is_file())
            .unwrap_or(false)
    })
}

fn new_secret() -> Arc<str> {
    Arc::<str>::from(Uuid::new_v4().simple().to_string())
}

/// Entry point before any UI setup. No configuration, data files or windows are opened.
/// Use blocking stdio: a Tokio stdin task could otherwise block shutdown after the app exits.
pub fn run_stdio() -> io::Result<()> {
    let token = std::env::var(TOKEN_ENV).unwrap_or_default();
    let port = std::env::var(PORT_ENV)
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(0);
    if port == 0 || token.len() != 32 || !token.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let mut socket =
        std::net::TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, port).into(), AUTH_TIMEOUT)?;
    socket.set_nodelay(true)?;
    socket.set_write_timeout(Some(AUTH_TIMEOUT))?;
    writeln!(socket, "{token}")?;
    let mut upstream = socket.try_clone()?;
    std::thread::Builder::new().spawn(move || {
        let _ = io::copy(&mut io::stdin().lock(), &mut upstream);
        let _ = upstream.shutdown(Shutdown::Write);
    })?;
    let mut output = io::stdout().lock();
    let mut buffer = [0; 8192];
    loop {
        let n = socket.read(&mut buffer)?;
        if n == 0 {
            return Ok(());
        }
        output.write_all(&buffer[..n])?;
        output.flush()?;
    }
}

/// The listener owns its connection tasks. Aborting it drops the JoinSet, including idle sockets.
/// Never derive Debug or Serialize for this type: its only wire representation is the ACP descriptor.
pub(crate) struct Server {
    token: Arc<str>,
    /// Optional independent credential for the project Skill connection. Never wire-serialized.
    skill_key: Option<Arc<str>>,
    port: u16,
    command: String,
    worker: JoinHandle<()>,
}

fn mcp_program() -> Result<String, String> {
    let current = std::env::current_exe()
        .ok()
        .filter(|path| path.is_absolute())
        .ok_or("无法定位 Nookmoor MCP 程序")?;
    let helper = current.with_file_name("nookmoor-mcp");
    let program = if helper.is_file() { helper } else { current };
    program
        .into_os_string()
        .into_string()
        .map_err(|_| "无法定位 Nookmoor MCP 程序".to_string())
}

impl Server {
    pub async fn start(
        app: &AppHandle,
        target: &AcpTarget,
        connection_id: &str,
        with_project_skill: bool,
        delegation_depth: usize,
    ) -> Result<Option<Self>, String> {
        if !matches!(target.kind.as_str(), "task" | "bot_chat") {
            return Ok(None);
        }
        let command = mcp_program()?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| "无法启动 Nookmoor MCP 本地通道")?;
        let port = listener
            .local_addr()
            .map_err(|_| "无法获取 Nookmoor MCP 本地端口")?
            .port();
        let token = new_secret();
        let skill_key = if with_project_skill {
            let mut key = new_secret();
            while key == token {
                key = new_secret();
            }
            Some(key)
        } else {
            None
        };
        let scope = Arc::new(Scope {
            app: Arc::downgrade(app),
            target: target.clone(),
            connection_id: connection_id.to_owned(),
            delegation_depth,
        });
        let worker = tokio::spawn(listen(listener, token.clone(), skill_key.clone(), scope));
        Ok(Some(Self {
            token,
            skill_key,
            port,
            command,
            worker,
        }))
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn skill_key(&self) -> Option<&str> {
        self.skill_key.as_deref()
    }

    pub fn descriptor(&self) -> Value {
        json!({
            "name": "nookmoor",
            "command": self.command,
            "args": ["--nookmoor-mcp"],
            "env": [
                {"name": PORT_ENV, "value": self.port.to_string()},
                {"name": TOKEN_ENV, "value": self.token.as_ref()}
            ]
        })
    }

    pub fn redact(&self, line: &mut String) {
        for secret in std::iter::once(self.token.as_ref()).chain(self.skill_key.as_deref()) {
            if line.contains(secret) {
                *line = line.replace(secret, "[redacted]");
            }
        }
    }

    pub fn close(&self) {
        self.worker.abort();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.close();
    }
}

// The stdout reader owns the strong AppHandle. The listener must not keep the app or live alive.
struct Scope {
    app: Weak<AppState>,
    target: AcpTarget,
    connection_id: String,
    delegation_depth: usize,
}

impl Scope {
    fn active_turn(&self, app: &AppHandle) -> Option<u64> {
        // Also checked under the app data lock. Never block there on an ACP mutex.
        let state = app.try_state()?;
        let session = state
            .acp
            .sessions
            .try_lock()
            .ok()?
            .get(&self.target.key())?
            .clone();
        let live = session.live.try_lock().ok()?.clone()?;
        if live.connection_id != self.connection_id
            || !live.alive.load(Ordering::SeqCst)
            || live.restoring.load(Ordering::SeqCst)
            || session.cancel_requested.load(Ordering::SeqCst)
            || live.active_turn.try_lock().ok()?.is_none()
        {
            return None;
        }
        let turn = *session.current_turn.try_lock().ok()?;
        turn
    }

    async fn call(self: &Arc<Self>, name: String, arguments: Value) -> Result<Value, String> {
        const INACTIVE: &str = "Nookmoor 会话未在执行中";
        let app = self.app.upgrade().ok_or(INACTIVE)?;
        let turn = self.active_turn(&app).ok_or(INACTIVE)?;
        let scope = self.clone();
        if name == "ask_bot" {
            return mcp_tools::collaboration::ask_bot(
                &app,
                &scope.target,
                arguments,
                scope.delegation_depth,
                || scope.active_turn(&app) == Some(turn),
            )
            .await;
        }
        tokio::task::spawn_blocking(move || {
            // Do not run stale calls if a queue, a cancellation or a reconnect crossed this boundary.
            mcp_tools::call_checked(&app, &scope.target, &name, arguments, || {
                scope.active_turn(&app) == Some(turn)
            })
        })
        .await
        .map_err(|_| "Nookmoor 工具执行异常".to_owned())?
    }
}

async fn listen(
    listener: TcpListener,
    token: Arc<str>,
    skill_key: Option<Arc<str>>,
    scope: Arc<Scope>,
) {
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            biased;
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            accepted = listener.accept() => {
                let Ok((stream, peer)) = accepted else { break; };
                if !peer.ip().is_loopback() || connections.len() >= MAX_CONNECTIONS {
                    continue;
                }
                connections.spawn(serve(stream, token.clone(), skill_key.clone(), scope.clone()));
            }
        }
    }
}

async fn read_frame(
    reader: &mut (impl AsyncBufRead + Unpin),
    limit: usize,
) -> io::Result<Option<Vec<u8>>> {
    let mut data = Vec::new();
    let bytes = reader
        .take(limit as u64 + 2)
        .read_until(b'\n', &mut data)
        .await?;
    if bytes == 0 {
        return Ok(None);
    }
    if data.pop() != Some(b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    if data.last() == Some(&b'\r') {
        data.pop();
    }
    if data.len() > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(data))
}

async fn serve(
    stream: TcpStream,
    token: Arc<str>,
    skill_key: Option<Arc<str>>,
    scope: Arc<Scope>,
) -> io::Result<()> {
    let (input, mut output) = stream.into_split();
    let mut reader = BufReader::new(input);
    let auth = timeout(AUTH_TIMEOUT, read_frame(&mut reader, token.len())).await??;
    let authorized = auth.as_deref().is_some_and(|value| {
        value == token.as_bytes()
            || skill_key
                .as_deref()
                .is_some_and(|key| value == key.as_bytes())
    });
    if !authorized {
        return Ok(());
    }
    let mut client = Client::default();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let next = read_frame(&mut reader, MAX_REQUEST);
        let message = if client.legacy_ready || client.modern_seen {
            next.await?
        } else {
            tokio::time::timeout_at(deadline, next).await??
        };
        let Some(line) = message else {
            return Ok(());
        };
        let response = match serde_json::from_slice::<Value>(&line) {
            Ok(request) => client.handle(request, &scope).await,
            Err(_) => Some(error(Value::Null, -32700, "Parse error")),
        };
        let Some(response) = response else {
            continue;
        };
        let mut bytes = serde_json::to_vec(&response)?;
        if bytes.len() > MAX_RESPONSE {
            bytes = serde_json::to_vec(&error(
                response["id"].clone(),
                -32603,
                "Tool response too large",
            ))?;
        }
        bytes.push(b'\n');
        timeout(Duration::from_secs(15), output.write_all(&bytes)).await??;
    }
}

#[derive(Default)]
struct Client {
    legacy_version: Option<&'static str>,
    legacy_ready: bool,
    // Only disables the initial read timeout. Modern metadata is validated on every request.
    modern_seen: bool,
}

fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0", "id":id, "error":{"code":code, "message":message}})
}

fn server_info() -> Value {
    json!({"name": "nookmoor", "version": store::APP_VERSION})
}

impl Client {
    async fn handle(&mut self, request: Value, scope: &Arc<Scope>) -> Option<Value> {
        let id = request.get("id").cloned();
        let method = request.get("method").and_then(Value::as_str);
        if request["jsonrpc"] != "2.0" || !request.is_object() {
            return Some(error(Value::Null, -32600, "Invalid request"));
        }
        // Never reply to or execute tools for notifications. Ignore responses to avoid loops.
        if method.is_none() && (request.get("result").is_some() || request.get("error").is_some()) {
            return None;
        }
        let Some(method) = method else {
            return Some(error(Value::Null, -32600, "Invalid request"));
        };
        let meta = request["params"].get("_meta");
        let modern = method == "server/discover"
            || meta.is_some_and(|m| {
                [VERSION, CAPABILITIES, CLIENT_INFO]
                    .iter()
                    .any(|key| m.get(*key).is_some())
            });
        let Some(id) = id else {
            if method == "notifications/initialized" && !modern && self.legacy_version.is_some() {
                self.legacy_ready = true;
            }
            return None;
        };
        if !id.is_string() && !id.is_i64() && !id.is_u64() {
            return Some(error(Value::Null, -32600, "Invalid request id"));
        }
        let params = request.get("params");
        if params.is_some_and(|v| !v.is_object()) || meta.is_some_and(|v| !v.is_object()) {
            return Some(error(id, -32602, "Invalid params"));
        }
        // Legacy clients negotiate via initialize. A request using modern metadata
        // is self-contained even on a connection that also saw a legacy handshake.
        if modern {
            let meta = &request["params"]["_meta"];
            let Some(requested) = meta[VERSION].as_str().filter(|v| !v.trim().is_empty()) else {
                return Some(error(id, -32602, "Missing protocol version"));
            };
            if !meta[CAPABILITIES].is_object()
                || meta
                    .get(CLIENT_INFO)
                    .is_some_and(|info| !info["name"].is_string() || !info["version"].is_string())
            {
                return Some(error(id, -32602, "Invalid client metadata"));
            }
            if requested != MODERN {
                if SUPPORTED.contains(&requested) {
                    return Some(error(id, -32602, "Legacy versions require initialize"));
                }
                let mut reply = error(id, -32022, "Unsupported protocol version");
                reply["error"]["data"] = json!({"supported": SUPPORTED, "requested": requested});
                return Some(reply);
            }
            self.modern_seen = true;
        }
        let mut result = match method {
            "server/discover" => json!({
                "supportedVersions": SUPPORTED,
                "capabilities": {"tools": {}},
                "instructions": "Nookmoor tools for models, cached usage, bots, task creation and tags. Tool calls only work during an active task or Bot chat turn."
            }),
            "ping" => json!({}),
            "initialize" if modern => return Some(error(id, -32601, "Method not found")),
            "initialize" if self.legacy_version.is_none() => {
                let Some(version) = request["params"]["protocolVersion"].as_str() else {
                    return Some(error(id, -32602, "Missing protocolVersion"));
                };
                let selected = SUPPORTED[1..]
                    .iter()
                    .copied()
                    .find(|v| *v == version)
                    .unwrap_or(LEGACY);
                self.legacy_version = Some(selected);
                json!({
                    "protocolVersion":selected,
                    "capabilities":{"tools":{"listChanged":false}},
                    "serverInfo":server_info()
                })
            }
            "initialize" => return Some(error(id, -32600, "Already initialized")),
            _ if !modern && !self.legacy_ready => {
                return Some(error(id, -32002, "Server not initialized"))
            }
            "tools/list" => json!({"tools":mcp_tools::definitions()}),
            "tools/call" => {
                let Some(name) = request["params"]["name"].as_str() else {
                    return Some(error(id, -32602, "Missing tool name"));
                };
                let arguments = request["params"]
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                if !arguments.is_object()
                    || !mcp_tools::definitions()
                        .as_array()
                        .is_some_and(|tools| tools.iter().any(|t| t["name"] == name))
                {
                    return Some(error(id, -32602, "Invalid tool or arguments"));
                }
                match scope.call(name.to_owned(), arguments).await {
                    Ok(data) => {
                        let mut result = json!({"content":[{"type":"text","text":data.to_string()}], "isError":false});
                        if data.is_object()
                            && (modern
                                || !matches!(
                                    self.legacy_version,
                                    Some("2024-11-05" | "2025-03-26")
                                ))
                        {
                            result["structuredContent"] = data;
                        }
                        result
                    }
                    Err(message) => {
                        json!({"content":[{"type":"text","text":message}], "isError":true})
                    }
                }
            }
            _ => return Some(error(id, -32601, "Method not found")),
        };
        if modern {
            // Cacheable modern results advertise the same private, immediately stale cache hint.
            // Keep these fields out of legacy and non-cacheable responses.
            if matches!(method, "server/discover" | "tools/list") {
                result["ttlMs"] = json!(0);
                result["cacheScope"] = json!("private");
            }
            result["resultType"] = json!("complete");
            result["_meta"] = json!({(SERVER_INFO):server_info()});
        }
        Some(json!({"jsonrpc":"2.0", "id":id, "result":result}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context;

    fn mock_app() -> (AppHandle, tempfile::TempDir) {
        let dir = tempfile::tempdir().expect("tempdir");
        let runtime = tokio::runtime::Handle::current();
        let data = crate::models::AppData::default();
        let state = context::new_state(
            data,
            dir.path().to_path_buf(),
            dir.path().join("workspace"),
            dir.path().join("adapter.mjs"),
            runtime,
            None,
            tokio::sync::broadcast::channel(16).0,
        );
        (state, dir)
    }

    fn target(kind: &str) -> AcpTarget {
        AcpTarget {
            kind: kind.into(),
            id: "synthetic".into(),
        }
    }

    #[tokio::test]
    async fn protocol_negotiates_and_never_invokes_notification_tools() {
        let scope = Arc::new(Scope {
            app: Weak::new(),
            target: target("task"),
            connection_id: "closed".into(),
            delegation_depth: 0,
        });
        for (requested, expected) in [("2025-06-18", "2025-06-18"), ("unknown", LEGACY)] {
            let mut client = Client::default();
            let request = |method, params| json!({"jsonrpc":"2.0","method":method,"id":"abc","params":params});
            let list = request("tools/list", json!({}));
            let not_ready = client.handle(list.clone(), &scope).await.unwrap();
            assert_eq!(not_ready["error"]["code"], -32002);
            let init = request(
                "initialize",
                json!({"protocolVersion": requested,"capabilities":{},"clientInfo":{"name":"test","version":"1"}}),
            );
            let reply = client.handle(init.clone(), &scope).await.unwrap();
            assert_eq!(reply["id"], "abc");
            assert_eq!(reply["result"]["protocolVersion"], expected);
            assert_eq!(
                reply["result"]["capabilities"]["tools"]["listChanged"],
                false
            );
            assert!(client
                .handle(init, &scope)
                .await
                .unwrap()
                .get("error")
                .is_some());
            assert!(client
                .handle(
                    json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                    &scope
                )
                .await
                .is_none());
            let reply = client.handle(list, &scope).await.unwrap();
            assert_eq!(reply["result"]["tools"], mcp_tools::definitions());
            assert!(reply["result"].get("ttlMs").is_none());
            assert!(reply["result"].get("cacheScope").is_none());
            assert!(reply["result"].get("resultType").is_none());
            let call = request("tools/call", json!({"name":"list_models"}));
            let mut notification = call.clone();
            notification.as_object_mut().unwrap().remove("id");
            assert!(client.handle(notification, &scope).await.is_none());
            let closed = client.handle(call, &scope).await.unwrap();
            assert_eq!(closed["result"]["isError"], true);
            for (bad, code) in [
                (request("unknown", json!({})), -32601),
                (
                    request(
                        "tools/call",
                        json!({"name":"list_models","arguments":false}),
                    ),
                    -32602,
                ),
                (request("tools/call", json!({"name":"unknown"})), -32602),
                (json!({"jsonrpc":"1.0", "method":"ping", "id":1}), -32600),
            ] {
                assert_eq!(
                    client.handle(bad, &scope).await.unwrap()["error"]["code"],
                    code
                );
            }
        }
    }

    #[tokio::test]
    async fn modern_requests_are_stateless_and_still_require_a_scoped_turn() {
        let scope = Arc::new(Scope {
            app: Weak::new(),
            target: target("bot_chat"),
            connection_id: "closed".into(),
            delegation_depth: 0,
        });
        let request = |method, meta| {
            json!({
                "jsonrpc":"2.0","id":7,"method":method,"params":{"_meta":meta}
            })
        };
        let meta = json!({(VERSION): MODERN, (CAPABILITIES): {}});
        let mut client = Client::default();
        // Discover is optional, and a successful modern request must not
        // grant handshake-free access to subsequent unversioned requests.
        for method in ["tools/list", "server/discover", "ping", "tools/call"] {
            let mut req = request(method, meta.clone());
            if method == "tools/call" {
                req["params"]["name"] = json!("list_models");
            }
            let reply = client.handle(req, &scope).await.unwrap();
            let result = &reply["result"];
            assert_eq!(result["resultType"], "complete");
            assert_eq!(result["_meta"][SERVER_INFO], server_info());
            match method {
                "tools/list" => {
                    assert_eq!(result["tools"], mcp_tools::definitions());
                    assert_eq!(result["ttlMs"], json!(0));
                    assert_eq!(result["cacheScope"], json!("private"));
                }
                "server/discover" => {
                    assert_eq!(result["supportedVersions"], json!(SUPPORTED));
                    assert_eq!(result["capabilities"]["tools"], json!({}));
                    assert!(result["instructions"]
                        .as_str()
                        .is_some_and(|text| !text.is_empty()));
                    assert_eq!(result["ttlMs"], json!(0));
                    assert_eq!(result["cacheScope"], json!("private"));
                }
                "tools/call" => {
                    assert_eq!(result["isError"], true);
                    assert!(result.get("ttlMs").is_none());
                    assert!(result.get("cacheScope").is_none());
                }
                _ => {
                    assert!(result.get("ttlMs").is_none());
                    assert!(result.get("cacheScope").is_none());
                }
            }
        }
        assert!(client.modern_seen && !client.legacy_ready);
        // Modern responses must carry every DiscoverResult field required by strict clients
        // (notably ttlMs/cacheScope), otherwise Codex parses the result as a CallToolResult.
        let legacy = json!({"jsonrpc":"2.0","id":8,"method":"tools/list"});
        assert_eq!(
            client.handle(legacy, &scope).await.unwrap()["error"]["code"],
            -32002
        );
        for bad in [
            json!({}),
            json!({(VERSION):MODERN}),
            json!({(VERSION):MODERN, (CAPABILITIES):false}),
        ] {
            let reply = client
                .handle(request("server/discover", bad), &scope)
                .await
                .unwrap();
            assert_eq!(reply["error"]["code"], -32602);
        }
        let future = json!({(VERSION):"2099-01-01", (CAPABILITIES):{}});
        let reply = client
            .handle(request("tools/list", future), &scope)
            .await
            .unwrap();
        assert_eq!(reply["error"]["code"], -32022);
        assert_eq!(
            reply["error"]["data"],
            json!({"supported":SUPPORTED, "requested":"2099-01-01"})
        );
    }

    #[tokio::test]
    async fn unprefixed_discover_probe_can_fall_back_to_legacy_initialize() {
        let scope = Arc::new(Scope {
            app: Weak::new(),
            target: target("task"),
            connection_id: "closed".into(),
            delegation_depth: 0,
        });
        let mut client = Client::default();
        let probe = json!({"jsonrpc":"2.0","id":"discover","method":"server/discover","params":{}});
        let reply = client.handle(probe, &scope).await.unwrap();
        assert_eq!(reply["error"]["code"], -32602);
        assert!(!client.modern_seen && !client.legacy_ready);
        let init = json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"legacy","version":"1"}}
        });
        assert_eq!(
            client.handle(init, &scope).await.unwrap()["result"]["protocolVersion"],
            "2025-06-18"
        );
        assert!(client
            .handle(
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                &scope
            )
            .await
            .is_none());
        let list = json!({"jsonrpc":"2.0","id":2,"method":"tools/list"});
        assert_eq!(
            client.handle(list, &scope).await.unwrap()["result"]["tools"],
            mcp_tools::definitions()
        );
    }

    #[test]
    fn project_skill_requires_both_conventional_files() {
        let base = std::env::temp_dir().join(format!("nookmoor-skill-detect-{}", Uuid::new_v4()));
        let dir = base.join("skills").join("nookmoor");
        std::fs::create_dir_all(dir.join("scripts")).unwrap();
        assert!(!project_skill_available(&base));
        std::fs::write(dir.join("SKILL.md"), "# skill").unwrap();
        assert!(!project_skill_available(&base));
        std::fs::write(dir.join("scripts/call.mjs"), "// script").unwrap();
        assert!(project_skill_available(&base));
        std::fs::remove_file(dir.join("scripts/call.mjs")).unwrap();
        assert!(!project_skill_available(&base));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn request_frames_are_bounded_and_newline_delimited() {
        assert_eq!(
            read_frame(&mut &b"123\r\n"[..], 3).await.unwrap().unwrap(),
            b"123"
        );
        let mut long = &b"1234567890\n"[..];
        assert!(read_frame(&mut long, 3).await.is_err());
        assert!(!long.is_empty());
        assert!(read_frame(&mut &b"123"[..], 3).await.is_err());
    }

    #[tokio::test]
    async fn only_bot_connections_are_registered_authenticated_and_revoked() {
        let (handle, _dir) = mock_app();
        assert!(
            Server::start(&handle, &target("conversation"), "plain", true, 0)
                .await
                .unwrap()
                .is_none()
        );
        let task = Server::start(&handle, &target("task"), "one", true, 0)
            .await
            .unwrap()
            .unwrap();
        let chat = Server::start(&handle, &target("bot_chat"), "two", false, 0)
            .await
            .unwrap()
            .unwrap();
        assert_ne!(task.port, chat.port);
        assert!(task.token != chat.token);
        let task_skill = task.skill_key().unwrap();
        assert_eq!(task_skill.len(), 32);
        assert!(task_skill
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert_ne!(task_skill, task.token.as_ref());
        assert!(chat.skill_key().is_none());
        let descriptor_text = task.descriptor().to_string();
        assert!(!descriptor_text.contains(task_skill));
        let mut both = format!("mcp={} skill={}", task.token.as_ref(), task_skill);
        task.redact(&mut both);
        assert_eq!(both, "mcp=[redacted] skill=[redacted]");
        let mut chat_text = format!("skill={}", chat.token.as_ref());
        chat.redact(&mut chat_text);
        assert!(!chat_text.contains(chat.token.as_ref()));
        let mut descriptor = task.descriptor();
        assert!(std::path::Path::new(descriptor["command"].as_str().unwrap()).is_absolute());
        assert_eq!(descriptor["args"], json!(["--nookmoor-mcp"]));
        assert!(descriptor["env"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v["name"] == TOKEN_ENV));
        descriptor.as_object_mut().unwrap().remove("env");
        assert!(!descriptor.to_string().contains(task.token.as_ref()));
        let mut echo = task.descriptor().to_string();
        task.redact(&mut echo);
        assert!(!echo.contains(task.token.as_ref()));

        let addr = (Ipv4Addr::LOCALHOST, task.port);
        let mut wrong = TcpStream::connect(addr).await.unwrap();
        wrong
            .write_all(format!("{}\n", chat.token).as_bytes())
            .await
            .unwrap();
        assert_eq!(
            timeout(Duration::from_secs(2), wrong.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );

        let mut socket = TcpStream::connect(addr).await.unwrap();
        socket
            .write_all(format!("{}\n", task.token).as_bytes())
            .await
            .unwrap();
        socket
            .write_all(b"not json\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
            .await
            .unwrap();
        let mut reader = BufReader::new(socket);
        for field in ["error", "result"] {
            let bytes = timeout(Duration::from_secs(2), read_frame(&mut reader, 512))
                .await
                .unwrap()
                .unwrap()
                .unwrap();
            let reply: Value = serde_json::from_slice(&bytes).unwrap();
            assert!(reply.get(field).is_some());
        }
        // The project-skill key uses the same listener, legacy line protocol and scope.
        let mut skill_socket = TcpStream::connect(addr).await.unwrap();
        skill_socket
            .write_all(format!("{task_skill}\n").as_bytes())
            .await
            .unwrap();
        let init = json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"skill","version":"1"}}
        });
        skill_socket
            .write_all(format!("{init}\n").as_bytes())
            .await
            .unwrap();
        skill_socket
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/list\"}\n")
            .await
            .unwrap();
        let mut skill_reader = BufReader::new(skill_socket);
        let init_reply: Value = serde_json::from_slice(
            &timeout(Duration::from_secs(2), read_frame(&mut skill_reader, 2048))
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(init_reply["result"]["protocolVersion"], "2025-06-18");
        let tools_reply: Value = serde_json::from_slice(
            &timeout(Duration::from_secs(2), read_frame(&mut skill_reader, 16384))
                .await
                .unwrap()
                .unwrap()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(tools_reply["result"]["tools"], mcp_tools::definitions());
        // A key from one connection must not authenticate another connection's listener.
        let chat_addr = (Ipv4Addr::LOCALHOST, chat.port);
        let mut cross = TcpStream::connect(chat_addr).await.unwrap();
        cross
            .write_all(format!("{task_skill}\n").as_bytes())
            .await
            .unwrap();
        assert_eq!(
            timeout(Duration::from_secs(2), cross.read(&mut [0]))
                .await
                .unwrap()
                .unwrap(),
            0
        );

        task.close();
        assert!(
            timeout(Duration::from_secs(2), read_frame(&mut reader, 512))
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert!(
            timeout(Duration::from_secs(2), read_frame(&mut skill_reader, 512))
                .await
                .unwrap()
                .unwrap()
                .is_none()
        );
        assert!(TcpStream::connect(addr).await.is_err());
        assert!(!chat.worker.is_finished());
    }
}
