//! Chrome DevTools Protocol controller.
//!
//! One background task owns the websocket to the Discord renderer. The UI
//! talks to it through an unbounded command channel and receives log lines,
//! link changes and quest snapshots on an unbounded event channel.

use crate::discord;
use crate::payload::{self, LogLine, ProbeError, ProbeOutcome};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message;

pub const PROBE_INTERVAL: Duration = Duration::from_secs(4);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// No Discord client process found.
    NoDiscord,
    /// Discord is running but its DevTools endpoint is not reachable.
    NoPort,
    /// DevTools endpoint is reachable but exposes no Discord page.
    NoPage,
    /// Connected to the Discord renderer page.
    Connected { title: String, url: String },
}

#[derive(Clone, Debug)]
pub enum Event {
    Link(Link),
    Log(LogLine),
    Quests(ProbeOutcome),
    ProbeError(String),
    Notice(String),
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Start,
    StopRunner,
    StopProgram,
    Diagnose,
    Probe,
    Claim {
        id: String,
        traffic_sealed: Option<String>,
    },
    /// Close Discord and reopen it with `--remote-debugging-port=<port>`.
    RelaunchDiscord,
    /// Start Discord with `--remote-debugging-port=<port>` (it is not running).
    LaunchDiscord,
}

/// What the session loop should do after a command.
enum Flow {
    Stay,
    Reconnect,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub ws_url: String,
    pub title: String,
    pub url: String,
}

/// Ask the DevTools endpoint for its page targets and pick the Discord one.
/// `Err(())` means nothing answered on the port; `Ok(None)` means the endpoint
/// answered but hosts no Discord page.
pub async fn find_page_target(
    http: &reqwest::Client,
    port: u16,
    require_discord: bool,
) -> Result<Option<Target>, ()> {
    let url = format!("http://127.0.0.1:{port}/json/list");
    let resp = http.get(&url).send().await.map_err(|_| ())?;
    if !resp.status().is_success() {
        return Err(());
    }
    let list: Value = resp.json().await.map_err(|_| ())?;
    let mut fallback: Option<Target> = None;
    for item in list.as_array().into_iter().flatten() {
        if item.get("type").and_then(Value::as_str) != Some("page") {
            continue;
        }
        if item.get("url").and_then(Value::as_str) == Some("about:blank") {
            continue;
        }
        let Some(ws_url) = item.get("webSocketDebuggerUrl").and_then(Value::as_str) else {
            continue;
        };
        let page_url = item.get("url").and_then(Value::as_str).unwrap_or("").to_owned();
        if require_discord && !page_url.contains("discord.com") {
            continue;
        }
        let target = Target {
            ws_url: ws_url.to_owned(),
            title: item
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or("Discord")
                .to_owned(),
            url: page_url.clone(),
        };
        if page_url.contains("/channels") || (!require_discord && page_url.contains("discord_mock")) {
            return Ok(Some(target));
        }
        fallback.get_or_insert(target);
    }
    Ok(fallback)
}

#[derive(Clone, Debug)]
struct ContextInfo {
    id: i64,
    is_default: bool,
    kind: String,
    frame_id: String,
}

struct Conn {
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    next_id: u64,
    tx: UnboundedSender<Event>,
    /// Main frame of the page target; evaluations are pinned to its default
    /// world so hidden about:blank windows never receive them.
    main_frame: Option<String>,
    contexts: Vec<ContextInfo>,
    context_id: Option<i64>,
}

enum RequestError {
    Socket(String),
    Timeout,
    Cdp(String),
    Detached,
}

impl Conn {
    fn pick_context(&mut self) {
        if let Some(frame) = &self.main_frame {
            if let Some(c) = self
                .contexts
                .iter()
                .find(|c| c.is_default && c.kind == "default" && &c.frame_id == frame)
            {
                self.context_id = Some(c.id);
                return;
            }
        }
        if self.context_id.is_none() {
            if let Some(c) = self
                .contexts
                .iter()
                .rfind(|c| c.is_default && c.kind == "default")
            {
                self.context_id = Some(c.id);
            }
        }
    }

    async fn request(&mut self, method: &str, params: Value) -> Result<Value, RequestError> {
        let id = self.next_id;
        self.next_id += 1;
        let frame = json!({"id": id, "method": method, "params": params});
        self.ws
            .send(Message::Text(frame.to_string().into()))
            .await
            .map_err(|e| RequestError::Socket(e.to_string()))?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(25);
        loop {
            let msg = tokio::time::timeout_at(deadline, self.ws.next())
                .await
                .map_err(|_| RequestError::Timeout)?
                .ok_or_else(|| RequestError::Socket("CDP socket closed".into()))?
                .map_err(|e| RequestError::Socket(e.to_string()))?;
            match msg {
                Message::Text(text) => {
                    let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
                        continue;
                    };
                    if let Some(rid) = value.get("id").and_then(Value::as_u64) {
                        if rid != id {
                            continue;
                        }
                        if let Some(err) = value.get("error") {
                            return Err(RequestError::Cdp(err.to_string()));
                        }
                        return Ok(value.get("result").cloned().unwrap_or(Value::Null));
                    }
                    if let Some(method) = value.get("method").and_then(Value::as_str) {
                        let params = value.get("params").cloned().unwrap_or(Value::Null);
                        if self.dispatch_event(method, &params) {
                            return Err(RequestError::Detached);
                        }
                    }
                }
                Message::Ping(data) => {
                    let _ = self.ws.send(Message::Pong(data)).await;
                }
                Message::Close(_) => {
                    return Err(RequestError::Socket("CDP socket closed".into()));
                }
                _ => {}
            }
        }
    }

    /// Returns true when the renderer context is gone and the session must end.
    fn dispatch_event(&mut self, method: &str, params: &Value) -> bool {
        match method {
            "Runtime.executionContextCreated" => {
                let ctx = params.get("context").cloned().unwrap_or(Value::Null);
                let aux = ctx.get("auxData").cloned().unwrap_or(Value::Null);
                if let Some(id) = ctx.get("id").and_then(Value::as_i64) {
                    self.contexts.retain(|c| c.id != id);
                    self.contexts.push(ContextInfo {
                        id,
                        is_default: aux.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
                        kind: aux
                            .get("type")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                        frame_id: aux
                            .get("frameId")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_owned(),
                    });
                    self.pick_context();
                }
                false
            }
            "Runtime.executionContextDestroyed" => {
                let gone = params
                    .get("executionContextId")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1);
                self.contexts.retain(|c| c.id != gone);
                gone != -1 && self.context_id == Some(gone)
            }
            "Runtime.executionContextsCleared" => {
                self.contexts.clear();
                if self.context_id.is_some() {
                    self.context_id = None;
                    return true;
                }
                false
            }
            "Page.frameNavigated" | "Page.navigatedWithinDocument" => {
                let frame = params.get("frame").cloned().unwrap_or(Value::Null);
                let id = frame.get("id").and_then(Value::as_str).unwrap_or("");
                let parent = frame.get("parentId").and_then(Value::as_str);
                parent.is_none() && self.main_frame.as_deref() == Some(id) && method == "Page.frameNavigated"
            }
            "Runtime.consoleAPICalled" => {
                let level = params
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("log");
                let Some(args) = params.get("args").and_then(Value::as_array) else {
                    return false;
                };
                if let Some(line) = payload::parse_console_args(args, level, payload::now_ms()) {
                    let _ = self.tx.send(Event::Log(line));
                }
                false
            }
            "Runtime.exceptionThrown" => {
                let details = params.get("exceptionDetails").cloned().unwrap_or(Value::Null);
                let text = details
                    .get("exception")
                    .and_then(|e| e.get("description"))
                    .and_then(Value::as_str)
                    .or_else(|| details.get("text").and_then(Value::as_str))
                    .unwrap_or("uncaught exception in page");
                let line = LogLine {
                    at: payload::now_ms(),
                    level: "error".into(),
                    tag: "page".into(),
                    text: text.chars().take(400).collect(),
                };
                let _ = self.tx.send(Event::Log(line));
                false
            }
            "Inspector.detached" | "Inspector.targetCrashed" => true,
            _ => false,
        }
    }

    /// Read one socket message (if any arrives within `wait`) and dispatch it
    /// as an event. Responses to other requests are ignored here.
    async fn pump(&mut self, wait: Duration) -> Result<(), RequestError> {
        match tokio::time::timeout(wait, self.ws.next()).await {
            Err(_) => Ok(()),
            Ok(None) => Err(RequestError::Socket("CDP socket closed".into())),
            Ok(Some(Err(e))) => Err(RequestError::Socket(e.to_string())),
            Ok(Some(Ok(Message::Text(text)))) => {
                let Ok(value) = serde_json::from_str::<Value>(text.as_str()) else {
                    return Ok(());
                };
                if value.get("id").is_some() {
                    return Ok(());
                }
                if let Some(method) = value.get("method").and_then(Value::as_str) {
                    let params = value.get("params").cloned().unwrap_or(Value::Null);
                    if self.dispatch_event(method, &params) {
                        return Err(RequestError::Detached);
                    }
                }
                Ok(())
            }
            Ok(Some(Ok(Message::Ping(data)))) => {
                let _ = self.ws.send(Message::Pong(data)).await;
                Ok(())
            }
            Ok(Some(Ok(Message::Close(_)))) => Err(RequestError::Socket("CDP socket closed".into())),
            Ok(Some(Ok(_))) => Ok(()),
        }
    }

    async fn evaluate(&mut self, expression: &str, await_promise: bool) -> Result<Value, RequestError> {
        let mut params = json!({
            "expression": expression,
            "awaitPromise": await_promise,
            "returnByValue": true,
            "userGesture": false,
        });
        if let Some(context) = self.context_id {
            params["contextId"] = json!(context);
        }
        let res = match self.request("Runtime.evaluate", params).await {
            Ok(res) => res,
            Err(RequestError::Cdp(message)) if message.contains("Cannot find context") => {
                return Err(RequestError::Detached);
            }
            Err(e) => return Err(e),
        };
        if let Some(details) = res.get("exceptionDetails") {
            let text = details
                .get("exception")
                .and_then(|e| e.get("description"))
                .and_then(Value::as_str)
                .or_else(|| details.get("text").and_then(Value::as_str))
                .unwrap_or("evaluation threw in page")
                .to_owned();
            return Err(RequestError::Cdp(text));
        }
        Ok(res
            .get("result")
            .and_then(|r| r.get("value"))
            .cloned()
            .unwrap_or(Value::Null))
    }
}

fn notice(tx: &UnboundedSender<Event>, text: impl Into<String>) {
    let _ = tx.send(Event::Notice(text.into()));
}

fn farm_log(tx: &UnboundedSender<Event>, level: &str, text: impl Into<String>) {
    let _ = tx.send(Event::Log(LogLine {
        at: payload::now_ms(),
        level: level.into(),
        tag: "farm".into(),
        text: text.into(),
    }));
}

fn emit_link(tx: &UnboundedSender<Event>, last: &mut Option<Link>, link: Link) {
    if last.as_ref() != Some(&link) {
        *last = Some(link.clone());
        let _ = tx.send(Event::Link(link));
    }
}

/// Render the `__questRunnerDiagnose()` report as console lines.
pub fn format_diagnose(value: &Value) -> Vec<String> {
    let mut out = Vec::new();
    if value.get("ok").and_then(Value::as_bool) != Some(true) {
        out.push(format!(
            "diagnose: {}",
            value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("no report")
        ));
        return out;
    }
    let report = value.get("report").cloned().unwrap_or(Value::Null);
    match report.as_object() {
        Some(map) if !map.is_empty() => {
            for (name, entry) in map {
                if entry.get("ok").and_then(Value::as_bool) == Some(true) {
                    let via = entry.get("via").and_then(Value::as_str).unwrap_or("?");
                    let path = entry.get("path").and_then(Value::as_str).unwrap_or("?");
                    let methods: Vec<&str> = entry
                        .get("methods")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    if methods.is_empty() {
                        out.push(format!("{name}: via {via} ({path})"));
                    } else {
                        out.push(format!("{name}: via {via} at {path} [{}]", methods.join(", ")));
                    }
                } else {
                    out.push(format!(
                        "{name}: MISSING - {}",
                        entry.get("error").and_then(Value::as_str).unwrap_or("unknown")
                    ));
                }
            }
        }
        _ => out.push("diagnose: module report is empty".into()),
    }
    out
}

async fn probe_once(conn: &mut Conn) -> Result<Option<Duration>, RequestError> {
    // Re-arm the probe helper when the renderer dropped it (page reload).
    let armed = conn
        .evaluate(&payload::ensure_probe_expression(), false)
        .await?;
    if armed.as_bool() != Some(true) {
        let _ = conn.tx.send(Event::ProbeError("probe helper did not install".into()));
        return Ok(None);
    }
    let value = conn.evaluate(payload::PROBE_EXPR, true).await?;
    match payload::parse_probe(&value) {
        Ok(outcome) => {
            let _ = conn.tx.send(Event::Quests(outcome));
            Ok(None)
        }
        Err(ProbeError::RateLimited { retry_after_s }) => {
            let wait = payload::parse_retry_after_ms(Some(retry_after_s), 5_500.) as u64;
            let _ = conn.tx.send(Event::ProbeError(format!(
                "Quest fetch rate limited - pausing probes for {} ms",
                wait
            )));
            Ok(Some(Duration::from_millis(wait)))
        }
        Err(ProbeError::Message(message)) => {
            let _ = conn.tx.send(Event::ProbeError(message));
            Ok(None)
        }
    }
}

async fn lifecycle(action: Cmd, port: u16, tx: &UnboundedSender<Event>) {
    let outcome = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let relaunch = matches!(action, Cmd::RelaunchDiscord);
        let exe = discord::find_exe().ok_or_else(|| "Discord executable not found".to_string())?;
        if relaunch {
            discord::kill_discord()?;
        }
        discord::launch_with_port(&exe, port)?;
        Ok(format!(
            "{} {} with --remote-debugging-port={port}",
            if relaunch { "Relaunched" } else { "Launched" },
            exe.display()
        ))
    })
    .await;
    match outcome {
        Ok(Ok(message)) => notice(tx, message),
        Ok(Err(message)) => notice(tx, format!("Discord launch failed: {message}")),
        Err(e) => notice(tx, format!("Discord launch task failed: {e}")),
    }
}

async fn run_command(conn: &mut Conn, cmd: Cmd, port: u16) -> Result<Flow, RequestError> {
    if let Cmd::RelaunchDiscord | Cmd::LaunchDiscord = cmd {
        lifecycle(cmd, port, &conn.tx).await;
        return Ok(Flow::Reconnect);
    }
    run_page_command(conn, cmd).await?;
    Ok(Flow::Stay)
}

async fn run_page_command(conn: &mut Conn, cmd: Cmd) -> Result<(), RequestError> {
    match cmd {
        Cmd::RelaunchDiscord | Cmd::LaunchDiscord => {}
        Cmd::Start => match conn.evaluate(&payload::start_expression(), false).await {
            Ok(Value::String(s)) if s == "started" => {
                notice(&conn.tx, "Farm started - the upstream payload is enrolling quests");
            }
            Ok(Value::String(s)) if s == "already-running" => {
                notice(&conn.tx, "Farm is already running in this Discord window");
            }
            Ok(other) => notice(&conn.tx, format!("Start refused: {other}")),
            Err(e) => return Err(e),
        },
        Cmd::StopRunner => match conn.evaluate(payload::STOP_RUNNER_EXPR, false).await {
            Ok(Value::String(s)) if s == "stopping" => {
                notice(&conn.tx, "Stop requested - runner stops after the current loop");
            }
            Ok(Value::String(s)) if s == "no-runner" => {
                notice(&conn.tx, "Payload is not loaded in this Discord window");
            }
            Ok(other) => notice(&conn.tx, format!("Stop runner: {other}")),
            Err(e) => return Err(e),
        },
        Cmd::StopProgram => match conn.evaluate(payload::STOP_PROGRAM_EXPR, false).await {
            Ok(Value::String(s)) => {
                notice(&conn.tx, format!("Program stop requested ({s})"));
            }
            Ok(other) => notice(&conn.tx, format!("Stop program: {other}")),
            Err(e) => return Err(e),
        },
        Cmd::Diagnose => {
            let value = conn.evaluate(payload::DIAGNOSE_EXPR, true).await?;
            let lines = format_diagnose(&value);
            for line in &lines {
                farm_log(&conn.tx, if line.contains("MISSING") { "error" } else { "info" }, line.clone());
            }
            notice(&conn.tx, format!("Diagnose: {} module(s) reported", lines.len()));
        }
        Cmd::Probe => {
            probe_once(conn).await?;
        }
        Cmd::Claim { id, traffic_sealed } => {
            let value = conn
                .evaluate(&payload::claim_expression(&id, traffic_sealed.as_deref()), true)
                .await?;
            let ok = value.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let status = value.get("status").and_then(Value::as_i64).unwrap_or(0);
            if ok {
                notice(&conn.tx, format!("Claim accepted for quest {id} (HTTP {status})"));
            } else {
                let err = value
                    .get("error")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("HTTP {status}"));
                farm_log(
                    &conn.tx,
                    "warn",
                    format!("Claim refused for quest {id} ({err}) - claim it from Discord's Quests panel"),
                );
                notice(&conn.tx, format!("Claim refused: {err} - claim it in Discord's Quests panel"));
            }
        }
    }
    Ok(())
}

/// The controller task. Runs until the command channel closes.
pub async fn run(port: u16, tx: UnboundedSender<Event>, rx: UnboundedReceiver<Cmd>) {
    run_filtered(port, tx, rx, true).await
}

/// Same as [`run`], but `require_discord = false` accepts any page target.
/// The integration test uses that against a local mock page.
pub async fn run_filtered(
    port: u16,
    tx: UnboundedSender<Event>,
    mut rx: UnboundedReceiver<Cmd>,
    require_discord: bool,
) {
    let http = match reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_millis(1800))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            notice(&tx, format!("HTTP client failed: {e}"));
            return;
        }
    };
    let mut last_link: Option<Link> = None;

    loop {
        // ---- wait for a reachable Discord page ----
        let target = loop {
            match find_page_target(&http, port, require_discord).await {
                Ok(Some(t)) => break t,
                Ok(None) => emit_link(&tx, &mut last_link, Link::NoPage),
                Err(()) => {
                    let link = if require_discord && discord::discord_running() {
                        Link::NoPort
                    } else if require_discord {
                        Link::NoDiscord
                    } else {
                        Link::NoPort
                    };
                    emit_link(&tx, &mut last_link, link);
                }
            }
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    None => return,
                    Some(Cmd::RelaunchDiscord) | Some(Cmd::LaunchDiscord) => {
                        let action = if discord::discord_running() { Cmd::RelaunchDiscord } else { Cmd::LaunchDiscord };
                        lifecycle(action, port, &tx).await;
                    }
                    Some(_) => {
                        notice(&tx, "Discord is not reachable yet - start it with the farm port first");
                    }
                },
                _ = tokio::time::sleep(Duration::from_millis(1500)) => {}
            }
        };
        let target = target;

        // ---- connect ----
        let ws = match tokio_tungstenite::connect_async(&target.ws_url).await {
            Ok((ws, _)) => ws,
            Err(e) => {
                notice(&tx, format!("DevTools socket refused: {e}"));
                tokio::time::sleep(Duration::from_millis(1200)).await;
                continue;
            }
        };
        let mut conn = Conn {
            ws,
            next_id: 1,
            tx: tx.clone(),
            main_frame: None,
            contexts: Vec::new(),
            context_id: None,
        };
        if let Err(e) = conn.request("Runtime.enable", json!({})).await {
            notice(&tx, format!("Runtime.enable failed: {}", error_text(e)));
            tokio::time::sleep(Duration::from_millis(800)).await;
            continue;
        }
        // Pin evaluations to the default world of the page's main frame.
        let _ = conn.request("Page.enable", json!({})).await;
        if let Ok(tree) = conn.request("Page.getFrameTree", json!({})).await {
            conn.main_frame = tree
                .get("frameTree")
                .and_then(|t| t.get("frame"))
                .and_then(|f| f.get("id"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            conn.pick_context();
        }
        let context_deadline = tokio::time::Instant::now() + Duration::from_secs(2);
        while conn.context_id.is_none() && tokio::time::Instant::now() < context_deadline {
            if let Err(e) = conn.pump(Duration::from_millis(120)).await {
                notice(&tx, format!("context discovery failed: {}", error_text(e)));
                break;
            }
        }
        emit_link(
            &tx,
            &mut last_link,
            Link::Connected {
                title: target.title.clone(),
                url: target.url.clone(),
            },
        );
        farm_log(
            &tx,
            "info",
            format!("connected to {} - probe armed", target.title),
        );

        // The payload may already be running if this is a reconnect.
        match conn.evaluate(payload::RUNNING_EXPR, true).await {
            Ok(v) if v.get("running").and_then(Value::as_bool) == Some(true) => {
                farm_log(&tx, "info", "upstream payload is already running in this window");
            }
            Ok(_) => {}
            Err(_) => {
                emit_link(&tx, &mut last_link, Link::NoPort);
                continue;
            }
        }

        // ---- session ----
        let mut ticker = tokio::time::interval(PROBE_INTERVAL);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        ticker.tick().await;
        let mut backoff_until: Option<tokio::time::Instant> = None;

        loop {
            tokio::select! {
                cmd = rx.recv() => {
                    let Some(cmd) = cmd else { return };
                    match run_command(&mut conn, cmd, port).await {
                        Ok(Flow::Stay) => {}
                        Ok(Flow::Reconnect) => {
                            emit_link(&tx, &mut last_link, Link::NoPort);
                            break;
                        }
                        Err(e) => {
                            farm_log(&tx, "warn", format!("link lost: {}", error_text(e)));
                            emit_link(&tx, &mut last_link, Link::NoPort);
                            break;
                        }
                    }
                }
                _ = ticker.tick() => {
                    if backoff_until.is_some_and(|t| tokio::time::Instant::now() < t) {
                        continue;
                    }
                    match probe_once(&mut conn).await {
                        Ok(delay) => { backoff_until = delay.map(|d| tokio::time::Instant::now() + d); }
                        Err(e) => {
                            farm_log(&tx, "warn", format!("probe link lost: {}", error_text(e)));
                            emit_link(&tx, &mut last_link, Link::NoPort);
                            break;
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(600)).await;
    }
}

fn error_text(e: RequestError) -> String {
    match e {
        RequestError::Socket(s) => format!("socket: {s}"),
        RequestError::Timeout => "timed out".into(),
        RequestError::Cdp(s) => format!("page: {s}"),
        RequestError::Detached => "renderer detached".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagnose_report_is_rendered_per_module() {
        let value = json!({
            "ok": true,
            "report": {
                "api": {"ok": true, "via": "fingerprint", "path": "api", "methods": []},
                "QuestsStore": {"ok": true, "via": "scan", "path": "exports.A", "methods": ["getQuest", "getQuests"]},
                "RunningGameStore": {"ok": false, "error": "Could not find RunningGameStore"}
            }
        });
        let lines = format_diagnose(&value);
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().any(|l| l == "api: via fingerprint (api)"));
        assert!(lines.iter().any(|l| l.contains("QuestsStore: via scan at exports.A [getQuest, getQuests]")));
        assert!(lines.iter().any(|l| l.starts_with("RunningGameStore: MISSING")));

        let lines = format_diagnose(&json!({"ok": false, "error": "payload not loaded"}));
        assert_eq!(lines, vec!["diagnose: payload not loaded".to_string()]);
    }
}
