use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::{IsTerminal, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

pub const DEFAULT_SIGNAL_PORT: u16 = 19847;
const SIGNAL_PORT_MAX: u16 = 19855;
const WORKING_TTL_MS: u64 = 12 * 60 * 1000;
const DONE_TTL_MS: u64 = 45 * 1000;
const ATTENTION_TTL_MS: u64 = 10 * 60 * 1000;
const ERROR_TTL_MS: u64 = 5 * 60 * 1000;
const MAX_SESSIONS_PER_SOURCE: usize = 6;
const KEYCOMBO_HOOK_NAME: &str = "keycombo-signal";
const KEYCOMBO_SIGNAL_FLAG: &str = "--signal";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AgentSignalKind {
    Working,
    Attention,
    Done,
    Error,
}

impl AgentSignalKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "working" | "running" | "busy" | "start" | "thinking" => Some(Self::Working),
            "attention" | "waiting" | "ask" | "input" | "confirm" | "approval" => {
                Some(Self::Attention)
            }
            "done" | "ok" | "success" | "finished" | "complete" | "completed" | "stop" => {
                Some(Self::Done)
            }
            "error" | "fail" | "failed" | "err" => Some(Self::Error),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Attention => "attention",
            Self::Done => "done",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSignalChannel {
    pub id: String,
    pub source: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub state: AgentSignalKind,
    pub label: Option<String>,
    pub started_at_ms: u64,
    pub updated_at_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSignalsPayload {
    pub channels: Vec<AgentSignalChannel>,
    pub changed_id: Option<String>,
    pub changed_source: Option<String>,
    pub transitioned_to: Option<AgentSignalKind>,
    pub changed_label: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentToolHookStatus {
    pub id: String,
    pub name: String,
    pub detected: bool,
    pub installed: bool,
    pub needs_sync: bool,
    pub target_count: usize,
    pub config_paths: Vec<String>,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalStatusPayload {
    pub port: u16,
    pub exe_path: String,
    pub channels: Vec<AgentSignalChannel>,
    pub tools: Vec<AgentToolHookStatus>,
}

#[derive(Default)]
pub struct SignalState {
    pub port: AtomicU16,
    pub channels: Mutex<HashMap<String, AgentSignalChannel>>,
}

#[derive(Debug, Deserialize)]
struct IncomingSignalBody {
    source: Option<String>,
    session: Option<String>,
    state: Option<String>,
    label: Option<String>,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn sanitize_source(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(16)
        .collect();
    if cleaned.is_empty() {
        "agent".to_string()
    } else {
        cleaned
    }
}

fn sanitize_session(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let cleaned: String = text
        .chars()
        .filter(|c| {
            c.is_alphanumeric()
                || *c == '-'
                || *c == '_'
                || *c == '.'
                || *c == '/'
                || *c == '#'
                || *c == ' '
        })
        .take(24)
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn make_channel_id(source: &str, session: Option<&str>) -> String {
    match session {
        Some(s) if !s.is_empty() => format!("{}::{}", source, s.to_ascii_lowercase()),
        _ => source.to_string(),
    }
}

fn sanitize_label(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if text.is_empty() {
        return None;
    }
    let single_line: String = text
        .chars()
        .map(|c| if c == '\r' || c == '\n' || c == '\t' { ' ' } else { c })
        .take(36)
        .collect();
    let trimmed = single_line.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn path_basename(raw_path: &str) -> Option<String> {
    let trimmed = raw_path.trim().trim_end_matches(|c| c == '\\' || c == '/');
    if trimmed.is_empty() {
        return None;
    }
    Path::new(trimmed)
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| sanitize_session(Some(s)))
}

fn map_tool_name_to_hint(raw_tool: &str) -> Option<&'static str> {
    let lower = raw_tool.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if lower.contains("ask_question") || lower.contains("approval") || lower.contains("confirm") {
        Some("等待确认")
    } else if lower.contains("bash")
        || lower.contains("command")
        || lower.contains("shell")
        || lower.contains("exec")
        || lower.contains("terminal")
    {
        Some("执行命令")
    } else if lower.contains("edit")
        || lower.contains("write")
        || lower.contains("patch")
        || lower.contains("apply")
    {
        Some("编辑代码")
    } else if lower.contains("read")
        || lower.contains("grep")
        || lower.contains("search")
        || lower.contains("glob")
        || lower.contains("find")
    {
        Some("检索代码")
    } else if lower.contains("web") || lower.contains("fetch") || lower.contains("browser") {
        Some("检索资料")
    } else if lower.contains("subagent") || lower.contains("delegate") || lower.contains("agent") {
        Some("调度子代理")
    } else {
        Some("执行工具")
    }
}

/// 从 Hook stdin JSON 中提取匿名结构化上下文（仅保留目录 basename、短会话尾号与工具类别，绝不读取 prompt 或代码正文）
pub fn extract_hook_context_from_json(
    raw_json: &str,
    fallback_cwd: Option<&str>,
) -> (Option<String>, Option<String>) {
    let parsed = serde_json::from_str::<serde_json::Value>(raw_json).ok();
    let cwd_from_json = parsed.as_ref().and_then(|v| {
        v.get("cwd")
            .or_else(|| v.get("workingDirectory"))
            .or_else(|| v.get("workspace"))
            .and_then(|s| s.as_str())
    });
    let project_name = cwd_from_json
        .and_then(path_basename)
        .or_else(|| fallback_cwd.and_then(path_basename));

    let raw_session_id = parsed.as_ref().and_then(|v| {
        v.get("session_id")
            .or_else(|| v.get("sessionId"))
            .or_else(|| v.get("conversation_id"))
            .or_else(|| v.get("conversationId"))
            .or_else(|| v.get("thread_id"))
            .or_else(|| v.get("threadId"))
            .and_then(|s| s.as_str())
    });
    let short_sid = raw_session_id.and_then(|sid| {
        let alnum: String = sid.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
        if alnum.len() >= 4 {
            Some(alnum[alnum.len().saturating_sub(4)..].to_ascii_lowercase())
        } else {
            None
        }
    });

    let session = match (&project_name, &short_sid) {
        (Some(proj), Some(sid)) => sanitize_session(Some(&format!("{}#{}", proj, sid))),
        (Some(proj), None) => Some(proj.clone()),
        (None, Some(sid)) => sanitize_session(Some(sid)),
        (None, None) => None,
    };

    let tool_hint = parsed.as_ref().and_then(|v| {
        v.get("tool_name")
            .or_else(|| v.get("toolName"))
            .or_else(|| v.get("tool"))
            .and_then(|s| s.as_str())
            .and_then(map_tool_name_to_hint)
    });

    let auto_label = match (&project_name, tool_hint) {
        (Some(proj), Some(hint)) => sanitize_label(Some(&format!("{} · {}", proj, hint))),
        (Some(proj), None) => sanitize_label(Some(proj)),
        (None, Some(hint)) => sanitize_label(Some(hint)),
        (None, None) => None,
    };

    (session, auto_label)
}

fn read_stdin_nonblocking_snippet() -> Option<String> {
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        let mut buf = Vec::with_capacity(1024);
        let mut limited = std::io::stdin().take(4096);
        if limited.read_to_end(&mut buf).is_ok() && !buf.is_empty() {
            let text = String::from_utf8_lossy(&buf).into_owned();
            let _ = tx.send(text);
        }
    });
    rx.recv_timeout(Duration::from_millis(12)).ok()
}

fn local_app_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .or_else(|| home_dir().map(|h| h.join(".local").join("share")))
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
}

fn port_file_path() -> Option<PathBuf> {
    local_app_data_dir().map(|dir| dir.join("key-combo").join("signal.port"))
}

fn save_active_port(port: u16) {
    if let Some(path) = port_file_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, port.to_string());
    }
}

fn read_active_port() -> u16 {
    if let Some(path) = port_file_path() {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(port) = raw.trim().parse::<u16>() {
                if port > 0 {
                    return port;
                }
            }
        }
    }
    DEFAULT_SIGNAL_PORT
}

/// Fast-path CLI mode invoked by Agent hooks:
/// `key-combo.exe --signal <source> <state> [--session <id>] [--label <text>] [--json-ok] [--port <u16>]`
/// Runs in <15ms with zero GUI / WebView2 init and ALWAYS exits 0 so hooks never block agents.
pub fn try_handle_cli_signal() -> bool {
    let args: Vec<String> = std::env::args().collect();
    let Some(pos) = args.iter().position(|a| a == KEYCOMBO_SIGNAL_FLAG) else {
        return false;
    };

    let source = args.get(pos + 1).map(|s| s.as_str()).unwrap_or("agent");
    let state = args.get(pos + 2).map(|s| s.as_str()).unwrap_or("done");
    let mut explicit_session: Option<String> = None;
    let mut label: Option<String> = None;
    let mut json_ok = false;
    let mut explicit_port: Option<u16> = None;

    let mut i = pos + 3;
    while i < args.len() {
        match args[i].as_str() {
            "--session" => {
                if let Some(val) = args.get(i + 1) {
                    explicit_session = Some(val.clone());
                    i += 1;
                }
            }
            "--label" => {
                if let Some(val) = args.get(i + 1) {
                    label = Some(val.clone());
                    i += 1;
                }
            }
            "--json-ok" => {
                json_ok = true;
            }
            "--port" => {
                if let Some(val) = args.get(i + 1) {
                    explicit_port = val.parse::<u16>().ok();
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }

    let cwd_str = std::env::current_dir()
        .ok()
        .map(|p| p.to_string_lossy().into_owned());
    let stdin_json = read_stdin_nonblocking_snippet();
    let (hook_session, hook_label) = match stdin_json.as_deref() {
        Some(raw) => extract_hook_context_from_json(raw, cwd_str.as_deref()),
        None => (cwd_str.as_deref().and_then(path_basename), None),
    };

    let final_session = sanitize_session(explicit_session.as_deref()).or(hook_session);
    let final_label = match (sanitize_label(label.as_deref()), hook_label) {
        (Some(explicit), Some(ctx)) if !ctx.contains(&explicit) && !explicit.contains('·') => {
            // 将显式状态说明（如“等待确认”）与项目名组合，保留项目上下文
            let proj = ctx.split('·').next().map(|s| s.trim()).unwrap_or("");
            if !proj.is_empty() && proj != explicit {
                sanitize_label(Some(&format!("{} · {}", proj, explicit)))
            } else {
                Some(explicit)
            }
        }
        (Some(explicit), _) => Some(explicit),
        (None, Some(ctx)) => Some(ctx),
        (None, None) => None,
    };

    let port = explicit_port.unwrap_or_else(read_active_port);
    let payload = serde_json::json!({
        "source": sanitize_source(source),
        "session": final_session,
        "state": state.trim().to_ascii_lowercase(),
        "label": final_label,
    });
    let body = payload.to_string();
    let _ = send_local_signal_request(port, &body);

    if json_ok {
        let mut out = std::io::stdout().lock();
        let _ = out.write_all(b"{}\n");
        let _ = out.flush();
    }
    true
}

fn send_local_signal_request(port: u16, json_body: &str) -> std::io::Result<()> {
    let addr: SocketAddr = ([127, 0, 0, 1], port).into();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(120))?;
    let _ = stream.set_write_timeout(Some(Duration::from_millis(120)));
    let _ = stream.set_read_timeout(Some(Duration::from_millis(120)));
    let req = format!(
        "POST /signal HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        port,
        json_body.len(),
        json_body
    );
    stream.write_all(req.as_bytes())?;
    let _ = stream.flush();
    let mut buf = [0u8; 64];
    let _ = stream.read(&mut buf);
    Ok(())
}

fn sorted_channels(map: &HashMap<String, AgentSignalChannel>) -> Vec<AgentSignalChannel> {
    let mut list: Vec<AgentSignalChannel> = map.values().cloned().collect();
    list.sort_by(|a, b| {
        channel_priority(&a.state)
            .cmp(&channel_priority(&b.state))
            .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
            .then_with(|| a.source.cmp(&b.source))
            .then_with(|| a.id.cmp(&b.id))
    });
    list
}

fn channel_priority(state: &AgentSignalKind) -> u8 {
    match state {
        AgentSignalKind::Attention => 0,
        AgentSignalKind::Error => 1,
        AgentSignalKind::Done => 2,
        AgentSignalKind::Working => 3,
    }
}

fn prune_expired_locked(map: &mut HashMap<String, AgentSignalChannel>, now: u64) -> bool {
    let before = map.len();
    map.retain(|_, ch| {
        let age = now.saturating_sub(ch.updated_at_ms);
        let ttl = match ch.state {
            AgentSignalKind::Working => WORKING_TTL_MS,
            AgentSignalKind::Done => DONE_TTL_MS,
            AgentSignalKind::Attention => ATTENTION_TTL_MS,
            AgentSignalKind::Error => ERROR_TTL_MS,
        };
        age < ttl
    });
    map.len() != before
}

fn enforce_per_source_cap(map: &mut HashMap<String, AgentSignalChannel>, source: &str) {
    let mut same_source: Vec<(String, u8, u64)> = map
        .iter()
        .filter(|(_, ch)| ch.source == source)
        .map(|(k, ch)| (k.clone(), channel_priority(&ch.state), ch.updated_at_ms))
        .collect();
    if same_source.len() <= MAX_SESSIONS_PER_SOURCE {
        return;
    }
    // 优先保留高优先级（attention/error/done）及最近更新的槽位
    same_source.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.2.cmp(&a.2)));
    for (evict_key, _, _) in same_source.into_iter().skip(MAX_SESSIONS_PER_SOURCE) {
        map.remove(&evict_key);
    }
}

/// 纯状态机逻辑（供运行时与单元测试共用）
pub fn apply_signal_to_map(
    map: &mut HashMap<String, AgentSignalChannel>,
    raw_source: &str,
    raw_session: Option<&str>,
    raw_state: &str,
    raw_label: Option<&str>,
    now: u64,
) -> Option<(Vec<AgentSignalChannel>, Option<String>, Option<String>, Option<AgentSignalKind>, Option<String>)> {
    let source = sanitize_source(raw_source);
    let session = sanitize_session(raw_session);
    let id = make_channel_id(&source, session.as_deref());
    let state_lower = raw_state.trim().to_ascii_lowercase();
    let label = sanitize_label(raw_label);

    prune_expired_locked(map, now);

    if state_lower == "clear" || state_lower == "idle" || state_lower == "dismiss" {
        if source == "all" {
            map.clear();
        } else if session.is_some() {
            map.remove(&id);
        } else {
            map.retain(|k, ch| k != &source && ch.source != source);
        }
        return Some((sorted_channels(map), Some(id), Some(source), None, None));
    }

    let kind = AgentSignalKind::parse(&state_lower)?;
    let prev = map.get(&id).cloned();

    // 同会话正处于等待确认态（attention）时，普通 working 心跳不静默覆盖提醒
    if let Some(ref p) = prev {
        if p.state == AgentSignalKind::Attention && kind == AgentSignalKind::Working {
            return Some((sorted_channels(map), None, None, None, None));
        }
    }

    let transitioned = match prev.as_ref() {
        Some(p) if p.state == AgentSignalKind::Working && kind == AgentSignalKind::Working => None,
        _ => Some(kind.clone()),
    };

    // 连续 working 心跳保留最初开始时间；进入 attention 或重新开始任务时记录当前时间
    let started_at_ms = match prev.as_ref() {
        Some(p) if p.state == AgentSignalKind::Working && kind == AgentSignalKind::Working => {
            p.started_at_ms
        }
        Some(p) if p.state == AgentSignalKind::Attention && kind == AgentSignalKind::Attention => {
            p.started_at_ms
        }
        _ => now,
    };

    // 如果新心跳没有附带 label，但同会话此前在 working 中有上下文 label，则沿用避免信息闪烁丢失
    let effective_label = label.clone().or_else(|| {
        prev.as_ref().and_then(|p| {
            if kind == AgentSignalKind::Working && p.state == AgentSignalKind::Working {
                p.label.clone()
            } else if kind == AgentSignalKind::Done {
                p.session.as_ref().map(|s| {
                    let proj = s.split('#').next().unwrap_or(s);
                    format!("{} · 已完成", proj)
                })
            } else {
                None
            }
        })
    });

    let entry = AgentSignalChannel {
        id: id.clone(),
        source: source.clone(),
        session,
        state: kind,
        label: effective_label.clone(),
        started_at_ms,
        updated_at_ms: now,
    };
    map.insert(id.clone(), entry);
    enforce_per_source_cap(map, &source);

    Some((
        sorted_channels(map),
        Some(id),
        Some(source),
        transitioned,
        effective_label,
    ))
}

pub fn apply_signal_with_session(
    app: &AppHandle,
    state: &Arc<SignalState>,
    raw_source: &str,
    raw_session: Option<&str>,
    raw_state: &str,
    raw_label: Option<&str>,
) -> Vec<AgentSignalChannel> {
    let now = now_ms();
    let result = {
        let Ok(mut map) = state.channels.lock() else {
            return Vec::new();
        };
        apply_signal_to_map(&mut map, raw_source, raw_session, raw_state, raw_label, now)
    };

    let Some((channels, changed_id, changed_source, transitioned_to, changed_label)) = result else {
        return state
            .channels
            .lock()
            .map(|m| sorted_channels(&m))
            .unwrap_or_default();
    };

    let payload = AgentSignalsPayload {
        channels: channels.clone(),
        changed_id,
        changed_source,
        transitioned_to,
        changed_label,
    };
    let _ = app.emit("agent-signals-updated", payload);
    channels
}

pub fn apply_signal(
    app: &AppHandle,
    state: &Arc<SignalState>,
    raw_source: &str,
    raw_state: &str,
    raw_label: Option<&str>,
) -> Vec<AgentSignalChannel> {
    apply_signal_with_session(app, state, raw_source, None, raw_state, raw_label)
}

pub fn dismiss_signal(
    app: &AppHandle,
    state: &Arc<SignalState>,
    target: Option<&str>,
) -> Vec<AgentSignalChannel> {
    let now = now_ms();
    let channels = {
        let Ok(mut map) = state.channels.lock() else {
            return Vec::new();
        };
        prune_expired_locked(&mut map, now);
        match target {
            Some(raw) if !raw.trim().is_empty() => {
                let trimmed = raw.trim();
                let lower = trimmed.to_ascii_lowercase();
                if map.remove(&lower).is_none() && map.remove(trimmed).is_none() {
                    let src = sanitize_source(trimmed);
                    map.retain(|k, ch| k != &src && ch.source != src);
                }
            }
            _ => {
                // Clear all finished/attention/error signals; keep actively working ones
                map.retain(|_, ch| ch.state == AgentSignalKind::Working);
            }
        }
        sorted_channels(&map)
    };
    let _ = app.emit(
        "agent-signals-updated",
        AgentSignalsPayload {
            channels: channels.clone(),
            changed_id: None,
            changed_source: None,
            transitioned_to: None,
            changed_label: None,
        },
    );
    channels
}

/// Auto-dismiss completed/attention/error signals when user switches foreground focus back to that Agent's host app.
pub fn handle_foreground_process(app: &AppHandle, state: &Arc<SignalState>, proc_lower: &str) {
    let sources_to_clear: &[&str] = match proc_lower {
        "t3-code.exe" => &["t3code"],
        "antigravity.exe" => &["agy"],
        "cursor.exe" => &["cursor", "codex"],
        "windowsterminal.exe" | "wt.exe" | "powershell.exe" | "pwsh.exe" | "cmd.exe"
        | "wezterm-gui.exe" | "alacritty.exe" | "warp.exe" | "code.exe" => &["codex", "claude"],
        _ => &[],
    };
    if sources_to_clear.is_empty() {
        return;
    }

    let now = now_ms();
    let changed = {
        let Ok(mut map) = state.channels.lock() else {
            return;
        };
        let before = map.len();
        map.retain(|_, ch| {
            if !sources_to_clear.contains(&ch.source.as_str()) {
                return true;
            }
            // Never clear an actively running task; only clear notifications waiting for the user's eyes.
            if ch.state == AgentSignalKind::Working {
                return true;
            }
            // Preserve fresh notifications (<1.2s) so you still see completions even if already focused there.
            now.saturating_sub(ch.updated_at_ms) < 1200
        });
        if map.len() != before {
            Some(sorted_channels(&map))
        } else {
            None
        }
    };

    if let Some(channels) = changed {
        let _ = app.emit(
            "agent-signals-updated",
            AgentSignalsPayload {
                channels,
                changed_id: None,
                changed_source: None,
                transitioned_to: None,
                changed_label: None,
            },
        );
    }
}

#[cfg(windows)]
fn focus_host_window_for_source(source: &str, session_hint: Option<&str>) -> bool {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowTextW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
        SW_RESTORE,
    };

    let targets: &[&str] = match source {
        "t3code" => &["t3-code.exe"],
        "agy" => &["antigravity.exe"],
        "cursor" => &["cursor.exe"],
        "codex" | "claude" => &[
            "windowsterminal.exe",
            "wt.exe",
            "wezterm-gui.exe",
            "alacritty.exe",
            "warp.exe",
            "code.exe",
            "cursor.exe",
            "powershell.exe",
            "pwsh.exe",
            "t3-code.exe",
        ],
        _ => return false,
    };

    let project_hint = session_hint
        .and_then(|s| s.split('#').next())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 2);

    struct SearchCtx<'a> {
        targets: &'a [&'a str],
        project_hint: Option<String>,
        best_hwnd: isize,
        best_score: i32,
    }

    unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut SearchCtx);
        if !IsWindowVisible(hwnd).as_bool() {
            return BOOL(1);
        }
        let title_len = GetWindowTextLengthW(hwnd);
        if title_len <= 0 {
            return BOOL(1);
        }

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return BOOL(1);
        }

        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return BOOL(1);
        };
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = windows::Win32::Foundation::CloseHandle(handle);
        if !ok || size == 0 {
            return BOOL(1);
        }

        let full_path = String::from_utf16_lossy(&buf[..size as usize]);
        let Some(proc_name) = Path::new(&full_path)
            .file_name()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
        else {
            return BOOL(1);
        };

        let Some(pos) = ctx.targets.iter().position(|t| *t == proc_name) else {
            return BOOL(1);
        };

        let mut title_buf = vec![0u16; (title_len as usize + 1).min(256)];
        let copied = GetWindowTextW(hwnd, &mut title_buf);
        let title_lower = String::from_utf16_lossy(&title_buf[..copied as usize]).to_ascii_lowercase();

        let mut score = 100 - (pos as i32) * 5;
        if let Some(ref hint) = ctx.project_hint {
            if title_lower.contains(hint) {
                score += 60;
            }
        }
        if !IsIconic(hwnd).as_bool() {
            score += 10;
        }
        if score > ctx.best_score {
            ctx.best_score = score;
            ctx.best_hwnd = hwnd.0 as isize;
        }
        BOOL(1)
    }

    let mut ctx = SearchCtx {
        targets,
        project_hint,
        best_hwnd: 0,
        best_score: -1,
    };

    unsafe {
        let _ = EnumWindows(Some(enum_proc), LPARAM(&mut ctx as *mut SearchCtx as isize));
        if ctx.best_hwnd == 0 {
            return false;
        }
        let target = HWND(ctx.best_hwnd as *mut _);
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let _ = BringWindowToTop(target);
        let ok = SetForegroundWindow(target).as_bool();
        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
        ok || true
    }
}

#[cfg(not(windows))]
fn focus_host_window_for_source(_source: &str, _session_hint: Option<&str>) -> bool {
    false
}

/// 左键点击信号卡：优先唤起对应 Agent 宿主窗口；若该槽位是待确认/已完成/报错态则顺手消灯
pub fn focus_agent_signal_channel(
    app: &AppHandle,
    state: &Arc<SignalState>,
    channel_id: &str,
) -> (bool, Vec<AgentSignalChannel>) {
    let target_meta = {
        let Ok(map) = state.channels.lock() else {
            return (false, Vec::new());
        };
        map.get(channel_id)
            .or_else(|| map.get(&channel_id.to_ascii_lowercase()))
            .or_else(|| map.values().find(|ch| ch.source == channel_id))
            .cloned()
    };

    let Some(ch) = target_meta else {
        let channels = state
            .channels
            .lock()
            .map(|m| sorted_channels(&m))
            .unwrap_or_default();
        return (false, channels);
    };

    let focused = focus_host_window_for_source(&ch.source, ch.session.as_deref());
    let should_dismiss = ch.state != AgentSignalKind::Working;
    let channels = if should_dismiss {
        dismiss_signal(app, state, Some(&ch.id))
    } else {
        state
            .channels
            .lock()
            .map(|m| sorted_channels(&m))
            .unwrap_or_default()
    };
    (focused, channels)
}

pub fn spawn_signal_server(app: AppHandle, state: Arc<SignalState>) {
    // Expiry sweep thread (every 5s, zero busy work)
    let app_gc = app.clone();
    let state_gc = Arc::clone(&state);
    std::thread::spawn(move || loop {
        std::thread::sleep(Duration::from_secs(5));
        let changed = {
            let Ok(mut map) = state_gc.channels.lock() else {
                continue;
            };
            if prune_expired_locked(&mut map, now_ms()) {
                Some(sorted_channels(&map))
            } else {
                None
            }
        };
        if let Some(channels) = changed {
            let _ = app_gc.emit(
                "agent-signals-updated",
                AgentSignalsPayload {
                    channels,
                    changed_id: None,
                    changed_source: None,
                    transitioned_to: None,
                    changed_label: None,
                },
            );
        }
    });

    // Localhost HTTP server thread (127.0.0.1 only)
    std::thread::spawn(move || {
        let mut listener_opt = None;
        let mut bound_port = 0u16;
        for port in DEFAULT_SIGNAL_PORT..=SIGNAL_PORT_MAX {
            if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)) {
                listener_opt = Some(listener);
                bound_port = port;
                break;
            }
        }
        let Some(listener) = listener_opt else {
            return;
        };

        state.port.store(bound_port, Ordering::Relaxed);
        save_active_port(bound_port);

        for stream in listener.incoming().flatten() {
            let app_req = app.clone();
            let state_req = Arc::clone(&state);
            handle_http_client(stream, &app_req, &state_req, bound_port);
        }
    });
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String)> {
    const MAX_HEADER_BYTES: usize = 8192;
    const MAX_BODY_BYTES: usize = 4096;

    let mut raw = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    let mut header_end: Option<usize> = None;

    while header_end.is_none() && raw.len() < MAX_HEADER_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                raw.extend_from_slice(&chunk[..n]);
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                }
            }
            Err(_) => break,
        }
    }

    let hdr_end = header_end?;
    let headers_str = String::from_utf8_lossy(&raw[..hdr_end]).into_owned();

    let mut content_length: usize = 0;
    let mut expect_continue = false;
    for line in headers_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if key.eq_ignore_ascii_case("content-length") {
                if let Ok(len) = val.parse::<usize>() {
                    content_length = len.min(MAX_BODY_BYTES);
                }
            } else if key.eq_ignore_ascii_case("expect")
                && val.eq_ignore_ascii_case("100-continue")
            {
                expect_continue = true;
            }
        }
    }

    if expect_continue && raw.len() < hdr_end + content_length {
        let _ = stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n");
        let _ = stream.flush();
    }

    while raw.len() < hdr_end + content_length {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }

    let body_end = (hdr_end + content_length).min(raw.len());
    let body_str = String::from_utf8_lossy(&raw[hdr_end..body_end]).into_owned();
    Some((headers_str, body_str))
}

fn handle_http_client(
    mut stream: TcpStream,
    app: &AppHandle,
    state: &Arc<SignalState>,
    port: u16,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(500)));

    let Some((headers_str, raw_body)) = read_http_request(&mut stream) else {
        return;
    };
    let Some(first_line) = headers_str.lines().next() else {
        return;
    };
    let mut parts = first_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));

    if path == "/health" {
        let body = format!("{{\"ok\":true,\"port\":{}}}", port);
        write_http_json(&mut stream, "200 OK", &body);
        return;
    }

    if path == "/signal" && (method == "POST" || method == "GET") {
        let mut source = query_param(query, "source");
        let mut session = query_param(query, "session");
        let mut sig_state = query_param(query, "state");
        let mut label = query_param(query, "label");

        let trimmed = raw_body.trim();
        if !trimmed.is_empty() && trimmed.starts_with('{') {
            if let Ok(parsed) = serde_json::from_str::<IncomingSignalBody>(trimmed) {
                if source.is_none() {
                    source = parsed.source;
                }
                if session.is_none() {
                    session = parsed.session;
                }
                if sig_state.is_none() {
                    sig_state = parsed.state;
                }
                if label.is_none() {
                    label = parsed.label;
                }
            }
        }

        let src = source.as_deref().unwrap_or("build");
        let st = sig_state.as_deref().unwrap_or("done");
        apply_signal_with_session(app, state, src, session.as_deref(), st, label.as_deref());
        write_http_json(&mut stream, "200 OK", "{\"ok\":true}");
        return;
    }

    write_http_json(&mut stream, "404 Not Found", "{\"ok\":false}");
}

fn write_http_json(stream: &mut TcpStream, status: &str, body: &str) {
    let resp = format!(
        "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        status,
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}

fn query_param(query: &str, key: &str) -> Option<String> {
    for pair in query.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key {
                return Some(percent_decode(v));
            }
        }
    }
    None
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        } else if bytes[i] == b'+' {
            out.push(b' ');
            i += 1;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---------------------------------------------------------------------------
// Agent Hook Auto-Discovery & Non-Destructive Installer (Codex / AGY / T3 Code)
// ---------------------------------------------------------------------------

fn current_exe_command_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| "key-combo.exe".to_string())
}

fn build_signal_command(exe_path: &str, source: &str, state: &str, label: Option<&str>, json_ok: bool) -> String {
    let mut cmd = format!("\"{}\" {} {} {}", exe_path, KEYCOMBO_SIGNAL_FLAG, source, state);
    if let Some(lbl) = label {
        cmd.push_str(&format!(" --label \"{}\"", lbl));
    }
    if json_ok {
        cmd.push_str(" --json-ok");
    }
    cmd
}

fn codex_config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".codex"))
}

fn agy_config_dir() -> Option<PathBuf> {
    home_dir().map(|h| h.join(".gemini").join("config"))
}

fn t3_antigravity_config_dirs() -> Vec<PathBuf> {
    let Some(home) = home_dir() else {
        return Vec::new();
    };
    let root = home
        .join(".t3")
        .join("userdata")
        .join("providers")
        .join("antigravity");
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path().join("config"))
        .filter(|cfg| cfg.is_dir())
        .collect();
    dirs.sort();
    dirs
}

fn is_keycombo_codex_command(cmd: &str) -> bool {
    cmd.contains("--signal codex")
}

fn inspect_codex_hook(exe_path: &str) -> AgentToolHookStatus {
    let dir = codex_config_dir();
    let detected = dir.as_ref().map(|d| d.is_dir()).unwrap_or(false);
    let hooks_path = dir.map(|d| d.join("hooks.json"));
    let mut installed = false;
    let mut needs_sync = false;

    if let Some(ref path) = hooks_path {
        if let Ok(raw) = fs::read_to_string(path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let expected_stop = build_signal_command(exe_path, "codex", "done", None, false);
                let mut found_any = false;
                let mut exact_match = false;
                if let Some(hooks_obj) = val.get("hooks").and_then(|v| v.as_object()) {
                    for arr in hooks_obj.values().filter_map(|v| v.as_array()) {
                        for group in arr {
                            if let Some(handlers) = group.get("hooks").and_then(|v| v.as_array()) {
                                for h in handlers {
                                    if let Some(cmd) = h.get("command").and_then(|v| v.as_str()) {
                                        if is_keycombo_codex_command(cmd) {
                                            found_any = true;
                                            if cmd == expected_stop {
                                                exact_match = true;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                installed = found_any;
                needs_sync = found_any && !exact_match;
            }
        }
    }

    AgentToolHookStatus {
        id: "codex".to_string(),
        name: "Codex".to_string(),
        detected,
        installed,
        needs_sync,
        target_count: usize::from(detected),
        config_paths: hooks_path
            .map(|p| vec![p.to_string_lossy().into_owned()])
            .unwrap_or_default(),
        detail: "监听回合开始、工具执行与结束（T3 Code 内的 Codex 会话也会共用此配置）".to_string(),
    }
}

fn inspect_agy_style_hook(
    id: &str,
    name: &str,
    dirs: Vec<PathBuf>,
    exe_path: &str,
    source: &str,
    detail: &str,
) -> AgentToolHookStatus {
    let detected = !dirs.is_empty();
    let expected_stop = build_signal_command(exe_path, source, "done", None, true);
    let mut installed_count = 0usize;
    let mut synced_count = 0usize;
    let mut config_paths = Vec::new();

    for dir in &dirs {
        let path = dir.join("hooks.json");
        config_paths.push(path.to_string_lossy().into_owned());
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                if let Some(entry) = val.get(KEYCOMBO_HOOK_NAME) {
                    installed_count += 1;
                    let stop_cmd = entry
                        .get("Stop")
                        .and_then(|v| v.as_array())
                        .and_then(|a| a.first())
                        .and_then(|h| h.get("command"))
                        .and_then(|v| v.as_str());
                    if stop_cmd == Some(expected_stop.as_str()) {
                        synced_count += 1;
                    }
                }
            }
        }
    }

    let installed = detected && installed_count == dirs.len();
    let needs_sync =
        (installed_count > 0 && installed_count < dirs.len()) || (installed && synced_count < dirs.len());

    AgentToolHookStatus {
        id: id.to_string(),
        name: name.to_string(),
        detected,
        installed,
        needs_sync,
        target_count: dirs.len(),
        config_paths,
        detail: detail.to_string(),
    }
}

pub fn get_signal_status_snapshot(state: &Arc<SignalState>) -> SignalStatusPayload {
    let exe_path = current_exe_command_path();
    let channels = state
        .channels
        .lock()
        .map(|mut m| {
            prune_expired_locked(&mut m, now_ms());
            sorted_channels(&m)
        })
        .unwrap_or_default();

    let agy_dirs = agy_config_dir()
        .into_iter()
        .filter(|d| d.is_dir())
        .collect::<Vec<_>>();
    let t3_dirs = t3_antigravity_config_dirs();

    let tools = vec![
        inspect_codex_hook(&exe_path),
        inspect_agy_style_hook(
            "agy",
            "Antigravity (agy)",
            agy_dirs,
            &exe_path,
            "agy",
            "监听全局 ~/.gemini/config/hooks.json（独立 agy / Antigravity 客户端）",
        ),
        inspect_agy_style_hook(
            "t3code",
            "T3 Code",
            t3_dirs,
            &exe_path,
            "t3code",
            "自动同步 T3 Code 所有 Antigravity Provider 实例的 hooks.json（含等待确认信号）",
        ),
    ];

    SignalStatusPayload {
        port: state.port.load(Ordering::Relaxed),
        exe_path,
        channels,
        tools,
    }
}

pub fn merge_codex_hooks_json(existing: Option<&str>, exe_path: &str, install: bool) -> Result<String, String> {
    let mut root: serde_json::Value = match existing {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw).map_err(|e| format!("解析 Codex hooks.json 失败: {}", e))?
        }
        _ => serde_json::json!({ "hooks": {} }),
    };

    if !root.is_object() {
        root = serde_json::json!({ "hooks": {} });
    }
    let root_obj = root.as_object_mut().unwrap();
    if !root_obj.get("hooks").map(|v| v.is_object()).unwrap_or(false) {
        root_obj.insert("hooks".to_string(), serde_json::json!({}));
    }
    let hooks_obj = root_obj.get_mut("hooks").and_then(|v| v.as_object_mut()).unwrap();

    // Remove existing KeyCombo entries across all event arrays without touching any other tool's hooks
    for arr in hooks_obj.values_mut().filter_map(|v| v.as_array_mut()) {
        for group in arr.iter_mut() {
            if let Some(handlers) = group.get_mut("hooks").and_then(|v| v.as_array_mut()) {
                handlers.retain(|h| {
                    h.get("command")
                        .and_then(|v| v.as_str())
                        .map(|cmd| !is_keycombo_codex_command(cmd))
                        .unwrap_or(true)
                });
            }
        }
        arr.retain(|group| {
            group
                .get("hooks")
                .and_then(|v| v.as_array())
                .map(|h| !h.is_empty())
                .unwrap_or(true)
        });
    }

    if install {
        let events: [(&str, Option<&str>, &str); 3] = [
            ("UserPromptSubmit", None, "working"),
            ("PreToolUse", Some(""), "working"),
            ("Stop", None, "done"),
        ];
        for (event_name, matcher, sig_state) in events {
            let cmd = build_signal_command(exe_path, "codex", sig_state, None, false);
            let mut group = serde_json::Map::new();
            if let Some(m) = matcher {
                group.insert("matcher".to_string(), serde_json::Value::String(m.to_string()));
            }
            group.insert(
                "hooks".to_string(),
                serde_json::json!([
                    {
                        "type": "command",
                        "command": cmd,
                        "timeout": 5
                    }
                ]),
            );
            let entry = hooks_obj
                .entry(event_name.to_string())
                .or_insert_with(|| serde_json::json!([]));
            if let Some(arr) = entry.as_array_mut() {
                arr.push(serde_json::Value::Object(group));
            }
        }
    }

    serde_json::to_string_pretty(&root).map_err(|e| format!("序列化 Codex hooks.json 失败: {}", e))
}

pub fn merge_agy_hooks_json(
    existing: Option<&str>,
    exe_path: &str,
    source: &str,
    install: bool,
) -> Result<String, String> {
    let mut root: serde_json::Value = match existing {
        Some(raw) if !raw.trim().is_empty() => {
            serde_json::from_str(raw).map_err(|e| format!("解析 hooks.json 失败: {}", e))?
        }
        _ => serde_json::json!({}),
    };

    if !root.is_object() {
        root = serde_json::json!({});
    }
    let root_obj = root.as_object_mut().unwrap();

    if install {
        let working_cmd = build_signal_command(exe_path, source, "working", None, true);
        let attention_cmd = build_signal_command(
            exe_path,
            source,
            "attention",
            Some(if source == "t3code" { "等待确认" } else { "等待回答" }),
            true,
        );
        let done_cmd = build_signal_command(exe_path, source, "done", None, true);

        root_obj.insert(
            KEYCOMBO_HOOK_NAME.to_string(),
            serde_json::json!({
                "enabled": true,
                "PreInvocation": [
                    {
                        "type": "command",
                        "command": working_cmd,
                        "timeout": 5
                    }
                ],
                "PreToolUse": [
                    {
                        "matcher": "ask_question",
                        "hooks": [
                            {
                                "type": "command",
                                "command": attention_cmd,
                                "timeout": 5
                            }
                        ]
                    }
                ],
                "Stop": [
                    {
                        "type": "command",
                        "command": done_cmd,
                        "timeout": 5
                    }
                ]
            }),
        );
    } else {
        root_obj.remove(KEYCOMBO_HOOK_NAME);
    }

    serde_json::to_string_pretty(&root).map_err(|e| format!("序列化 hooks.json 失败: {}", e))
}

fn write_json_atomically(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败: {}", e))?;
    }
    let tmp = path.with_extension("json.keycombo.tmp");
    fs::write(&tmp, content).map_err(|e| format!("写入临时文件失败: {}", e))?;
    if path.exists() {
        // On Windows fs::rename fails if target exists in some cases; replace safely.
        let _ = fs::remove_file(path);
    }
    fs::rename(&tmp, path).map_err(|e| format!("替换配置文件失败: {}", e))
}

pub fn set_agent_hook_installed(
    state: &Arc<SignalState>,
    tool_id: &str,
    install: bool,
) -> Result<SignalStatusPayload, String> {
    let exe_path = current_exe_command_path();
    match tool_id {
        "codex" => {
            let dir = codex_config_dir().ok_or_else(|| "未找到用户目录".to_string())?;
            if install && !dir.is_dir() {
                return Err("未检测到 ~/.codex 目录，请先安装或运行一次 Codex".to_string());
            }
            let path = dir.join("hooks.json");
            let existing = fs::read_to_string(&path).ok();
            let updated = merge_codex_hooks_json(existing.as_deref(), &exe_path, install)?;
            write_json_atomically(&path, &updated)?;
        }
        "agy" => {
            let dir = agy_config_dir().ok_or_else(|| "未找到用户目录".to_string())?;
            if install && !dir.is_dir() {
                return Err("未检测到 ~/.gemini/config 目录".to_string());
            }
            let path = dir.join("hooks.json");
            let existing = fs::read_to_string(&path).ok();
            let updated = merge_agy_hooks_json(existing.as_deref(), &exe_path, "agy", install)?;
            write_json_atomically(&path, &updated)?;
        }
        "t3code" => {
            let dirs = t3_antigravity_config_dirs();
            if dirs.is_empty() {
                return Err("未检测到 T3 Code 的 Antigravity 配置目录".to_string());
            }
            for dir in dirs {
                let path = dir.join("hooks.json");
                let existing = fs::read_to_string(&path).ok();
                let updated =
                    merge_agy_hooks_json(existing.as_deref(), &exe_path, "t3code", install)?;
                write_json_atomically(&path, &updated)?;
            }
        }
        _ => return Err(format!("不支持的 Agent 工具: {}", tool_id)),
    }

    Ok(get_signal_status_snapshot(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_merge_preserves_existing_hooks_and_uninstalls_cleanly() {
        let initial = r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash|Write",
        "hooks": [
          { "type": "command", "command": "jev-axi hook pre-tool-use --agent codex", "timeout": 15 }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "jev-axi hook stop", "timeout": 20 }
        ]
      }
    ]
  }
}"#;
        let installed =
            merge_codex_hooks_json(Some(initial), "D:/apps/key-combo.exe", true).unwrap();
        assert!(installed.contains("jev-axi hook pre-tool-use --agent codex"));
        assert!(installed.contains("jev-axi hook stop"));
        assert!(installed.contains("--signal codex working"));
        assert!(installed.contains("--signal codex done"));

        // Re-installing should be idempotent (no duplicate entries)
        let reinstalled =
            merge_codex_hooks_json(Some(&installed), "D:/apps/key-combo.exe", true).unwrap();
        assert_eq!(reinstalled.matches("--signal codex done").count(), 1);

        // Uninstalling removes only KeyCombo entries
        let uninstalled =
            merge_codex_hooks_json(Some(&reinstalled), "D:/apps/key-combo.exe", false).unwrap();
        assert!(uninstalled.contains("jev-axi hook pre-tool-use --agent codex"));
        assert!(uninstalled.contains("jev-axi hook stop"));
        assert!(!uninstalled.contains("--signal codex"));
    }

    #[test]
    fn agy_merge_preserves_other_named_hooks_and_uninstalls_cleanly() {
        let initial = r#"{
  "custom-lint": {
    "Stop": [{ "type": "command", "command": "echo ok" }]
  }
}"#;
        let installed =
            merge_agy_hooks_json(Some(initial), "D:/apps/key-combo.exe", "t3code", true).unwrap();
        assert!(installed.contains("\"custom-lint\""));
        assert!(installed.contains("\"keycombo-signal\""));
        assert!(installed.contains("--signal t3code attention"));
        assert!(installed.contains("--json-ok"));

        let uninstalled =
            merge_agy_hooks_json(Some(&installed), "D:/apps/key-combo.exe", "t3code", false)
                .unwrap();
        assert!(uninstalled.contains("\"custom-lint\""));
        assert!(!uninstalled.contains("\"keycombo-signal\""));
    }

    #[test]
    fn multi_session_slots_keep_concurrent_tasks_and_protect_attention() {
        let mut map = HashMap::new();
        // 同平台两个项目并发运行互不覆盖
        let (chs, _, _, tr1, _) = apply_signal_to_map(
            &mut map,
            "t3code",
            Some("key-combo"),
            "working",
            Some("key-combo · 执行命令"),
            1_000,
        )
        .unwrap();
        assert_eq!(chs.len(), 1);
        assert_eq!(tr1, Some(AgentSignalKind::Working));

        let (chs, _, _, _, _) = apply_signal_to_map(
            &mut map,
            "t3code",
            Some("csp-ui"),
            "attention",
            Some("csp-ui · 等待确认"),
            2_000,
        )
        .unwrap();
        assert_eq!(chs.len(), 2);
        // attention 优先级高于 working，应排在首位
        assert_eq!(chs[0].id, "t3code::csp-ui");
        assert_eq!(chs[0].state, AgentSignalKind::Attention);
        assert_eq!(chs[1].id, "t3code::key-combo");

        // 连续 working 心跳应保持最初 started_at_ms
        let (chs, _, _, tr_hb, _) = apply_signal_to_map(
            &mut map,
            "t3code",
            Some("key-combo"),
            "working",
            None,
            8_000,
        )
        .unwrap();
        assert_eq!(tr_hb, None);
        let kc = chs.iter().find(|c| c.id == "t3code::key-combo").unwrap();
        assert_eq!(kc.started_at_ms, 1_000);
        assert_eq!(kc.updated_at_ms, 8_000);
        assert_eq!(kc.label.as_deref(), Some("key-combo · 执行命令"));

        // 同会话处于 attention 时，普通 working 心跳不可静默冲掉审批提醒
        let (chs, _, _, tr_guard, _) = apply_signal_to_map(
            &mut map,
            "t3code",
            Some("csp-ui"),
            "working",
            Some("csp-ui · 执行工具"),
            9_000,
        )
        .unwrap();
        assert_eq!(tr_guard, None);
        let csp = chs.iter().find(|c| c.id == "t3code::csp-ui").unwrap();
        assert_eq!(csp.state, AgentSignalKind::Attention);
    }

    #[test]
    fn extract_hook_context_reads_project_session_and_anonymous_tool_only() {
        let raw = r#"{
            "session_id": "abc123-def987",
            "cwd": "D:\\vibecoding\\key-combo",
            "tool_name": "run_command",
            "prompt": "secret user prompt must never appear"
        }"#;
        let (session, label) = extract_hook_context_from_json(raw, None);
        assert_eq!(session.as_deref(), Some("key-combo#f987"));
        assert_eq!(label.as_deref(), Some("key-combo · 执行命令"));
        assert!(!label.unwrap().contains("secret"));
    }
}
