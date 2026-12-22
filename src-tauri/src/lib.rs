mod lyrics_net;
mod music;
pub mod signal;

use lyrics_net::NeteaseLyricCandidate;
use music::{MediaInfoPayload, MediaSessionSummary, MusicState};
use signal::{AgentSignalChannel, SignalState, SignalStatusPayload};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, AtomicU8, Ordering};
#[cfg(windows)]
use std::sync::atomic::{AtomicIsize, AtomicU32};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, Submenu};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindowBuilder, WindowEvent,
};

#[cfg(windows)]
use windows::core::{PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HANDLE,
    HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM,
};
#[cfg(windows)]
use windows::Win32::Globalization::{LCMapStringEx, LCMAP_SIMPLIFIED_CHINESE};
#[cfg(windows)]
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_READ, KEY_SET_VALUE, REG_QWORD, REG_SZ,
    REG_VALUE_TYPE,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, CreateWaitableTimerExW, GetCurrentThreadId, OpenEventW,
    OpenProcess, QueryFullProcessImageNameW, SetEvent, SetWaitableTimer, WaitForSingleObject,
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, EVENT_MODIFY_STATE, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_BACK, VK_LBUTTON, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RBUTTON,
    VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE,
};
#[cfg(windows)]
use windows::Win32::UI::Shell::{
    SHQueryUserNotificationState, QUNS_NOT_PRESENT, QUNS_RUNNING_D3D_FULL_SCREEN,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, FindWindowW, GetCursorPos, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId, PostThreadMessageW,
    SetForegroundWindow, SetWindowPos, SetWindowsHookExW, ShowWindow, TranslateMessage,
    UnhookWindowsHookEx, EVENT_SYSTEM_FOREGROUND, HHOOK, KBDLLHOOKSTRUCT, MSG, SM_SWAPBUTTON,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_SHOW, WH_KEYBOARD_LL,
    WINEVENT_OUTOFCONTEXT, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
const MAX_SIMPLIFY_BYTES: usize = 256 * 1024;

// 像素精确对齐的硬件窗口尺寸常量
const STD_W: f64 = 388.0;
const STD_H: f64 = 98.0;
const COMPACT_W: f64 = 324.0;
const COMPACT_H: f64 = 52.0;
const GHOST_W: f64 = 340.0;
const GHOST_H: f64 = 50.0;
const PANEL_H: f64 = 384.0;

// 匿名应用大类编码（仅用于统计编码专注度，绝不记录字符或窗口标题）
const CAT_IDE: u8 = 0;
const CAT_TERMINAL: u8 = 1;
const CAT_BROWSER: u8 = 2;
const CAT_CHAT: u8 = 3;
const CAT_OTHER: u8 = 4;

fn category_label(code: u8) -> &'static str {
    match code {
        CAT_IDE => "ide",
        CAT_TERMINAL => "terminal",
        CAT_BROWSER => "browser",
        CAT_CHAT => "chat",
        _ => "other",
    }
}

fn classify_process_name(proc_lower: &str) -> u8 {
    match proc_lower {
        "code.exe"
        | "antigravity.exe"
        | "cursor.exe"
        | "windsurf.exe"
        | "zed.exe"
        | "idea64.exe"
        | "webstorm64.exe"
        | "pycharm64.exe"
        | "clion64.exe"
        | "goland64.exe"
        | "rider64.exe"
        | "devenv.exe"
        | "hbuilderx.exe"
        | "wechatdevtools.exe"
        | "obsidian.exe"
        | "typora.exe"
        | "notepad++.exe"
        | "sublime_text.exe"
        | "trae.exe"
        | "kiro.exe"
        | "fleet.exe"
        | "rustrover64.exe"
        | "datagrip64.exe"
        | "phpstorm64.exe"
        | "rubymine64.exe"
        | "studio64.exe"
        | "neovide.exe"
        | "nvim-qt.exe"
        | "hx.exe"
        | "t3-code.exe"
        | "key-combo.exe" => CAT_IDE,
        "windowsterminal.exe"
        | "wt.exe"
        | "powershell.exe"
        | "pwsh.exe"
        | "cmd.exe"
        | "mintty.exe"
        | "alacritty.exe"
        | "wezterm-gui.exe"
        | "warp.exe"
        | "ghostty.exe"
        | "tabby.exe"
        | "hyper.exe" => CAT_TERMINAL,
        "chrome.exe" | "msedge.exe" | "firefox.exe" | "brave.exe" | "arc.exe" | "quark.exe" => {
            CAT_BROWSER
        }
        "weixin.exe"
        | "wechat.exe"
        | "qq.exe"
        | "telegram.exe"
        | "discord.exe"
        | "kook.exe"
        | "feishu.exe"
        | "dingtalk.exe"
        | "slack.exe"
        | "wemeetapp.exe" => CAT_CHAT,
        _ => CAT_OTHER,
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyPulsePayload {
    /// 严守隐私：仅发送匿名节奏类别、前台大类与粗粒度 7 分区水平声像（-0.4..+0.4），绝不记录或透传具体字符/键码
    pub kind: &'static str,
    pub category: &'static str,
    pub pan: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyReleasePayload {
    /// 仅用于拟真机械轴松手回弹音（Upstroke），不参与任何连击或统计计数
    pub kind: &'static str,
    pub pan: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InteractionStatusPayload {
    pub click_through: bool,
    pub alt_override: bool,
    pub code_only: bool,
    pub autostart: bool,
    pub fullscreen_paused: bool,
    pub hotkey_mode: String,
    pub proximity_dodge: bool,
    pub meeting_auto_mute: bool,
    pub meeting_auto_hide: bool,
    pub mic_muted: bool,
    pub screen_locked: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedLayout {
    x: Option<i32>,
    y: Option<i32>,
    code_only: Option<bool>,
    compact: Option<bool>,
    hotkey_mode: Option<String>,
    #[serde(default)]
    click_through: Option<bool>,
    #[serde(default)]
    custom_ide_processes: Option<Vec<String>>,
    #[serde(default)]
    proximity_dodge: Option<bool>,
    #[serde(default)]
    meeting_auto_mute: Option<bool>,
    #[serde(default)]
    meeting_auto_hide: Option<bool>,
}

struct TrayMenuHandles {
    show_item: CheckMenuItem<tauri::Wry>,
    mute_item: CheckMenuItem<tauri::Wry>,
    lock_item: CheckMenuItem<tauri::Wry>,
    code_only_item: CheckMenuItem<tauri::Wry>,
    autostart_item: CheckMenuItem<tauri::Wry>,
}

struct AppState {
    click_through: Arc<AtomicBool>,
    alt_override: Arc<AtomicBool>,
    /// 记录最近一次独立按下 Alt 的序号，用于防抖，避免 Alt+Tab 切窗闪烁
    alt_hold_seq: Arc<AtomicU64>,
    alt_chord_used: Arc<AtomicBool>,
    user_hidden: Arc<AtomicBool>,
    code_only: Arc<AtomicBool>,
    fullscreen_paused: Arc<AtomicBool>,
    screen_locked: Arc<AtomicBool>,
    meeting_auto_mute: Arc<AtomicBool>,
    meeting_auto_hide: Arc<AtomicBool>,
    mic_in_use: Arc<AtomicBool>,
    is_muted: Arc<AtomicBool>,
    settings_dark_theme: Arc<AtomicBool>,
    pulse_allowed: Arc<AtomicBool>,
    foreground_cat: Arc<AtomicU8>,
    snapping: Arc<AtomicBool>,
    is_dragging: Arc<AtomicBool>,
    drag_seq: Arc<AtomicU64>,
    pending_dpi_sync: Arc<AtomicBool>,
    last_move_ms: Arc<AtomicU64>,
    pending_x: Arc<AtomicI32>,
    pending_y: Arc<AtomicI32>,
    has_pending_move: Arc<AtomicBool>,
    drawer_open: Arc<AtomicBool>,
    drawer_anchor_bottom: Arc<AtomicBool>,
    drawer_anchor_right: Arc<AtomicBool>,
    hotkey_mode: Arc<AtomicU8>,
    proximity_dodge: Arc<AtomicBool>,
    cursor_near_widget: Arc<AtomicBool>,
    cached_win_x: Arc<AtomicI32>,
    cached_win_y: Arc<AtomicI32>,
    cached_win_w: Arc<AtomicI32>,
    cached_win_h: Arc<AtomicI32>,
    #[cfg(windows)]
    last_fg_hwnd: Arc<AtomicIsize>,
    custom_ide_processes: Mutex<Vec<String>>,
    recent_processes: Mutex<Vec<String>>,
    tray_menus: Mutex<Option<TrayMenuHandles>>,
}

fn normalize_process_list(list: Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for raw in list {
        let cleaned = raw.trim().to_ascii_lowercase();
        if cleaned.is_empty() || cleaned.len() > 80 {
            continue;
        }
        if !out.contains(&cleaned) {
            out.push(cleaned);
            if out.len() >= 32 {
                break;
            }
        }
    }
    out
}

fn classify_process_with_custom(proc_lower: &str, custom_ides: &[String]) -> u8 {
    if custom_ides.iter().any(|p| p == proc_lower) {
        return CAT_IDE;
    }
    classify_process_name(proc_lower)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RectI32 {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

fn compute_resized_window_position(
    old_pos: (i32, i32),
    old_size: (i32, i32),
    new_size: (i32, i32),
    work_area: RectI32,
    anchor_right: bool,
    anchor_bottom: bool,
) -> (i32, i32) {
    let mut nx = if anchor_right {
        old_pos.0 + old_size.0 - new_size.0
    } else {
        old_pos.0
    };
    let mut ny = if anchor_bottom {
        old_pos.1 + old_size.1 - new_size.1
    } else {
        old_pos.1
    };

    let max_x = work_area.x + work_area.w - new_size.0;
    let max_y = work_area.y + work_area.h - new_size.1;
    nx = nx.clamp(work_area.x, max_x.max(work_area.x));
    ny = ny.clamp(work_area.y, max_y.max(work_area.y));
    (nx, ny)
}

fn recompute_pulse_allowed(st: &AppState) {
    let fs_busy = st.fullscreen_paused.load(Ordering::Relaxed);
    let fg_cat = st.foreground_cat.load(Ordering::Relaxed);
    let allowed = if fs_busy {
        false
    } else if st.code_only.load(Ordering::Relaxed) {
        fg_cat == CAT_IDE || fg_cat == CAT_TERMINAL
    } else {
        true
    };
    st.pulse_allowed.store(allowed, Ordering::Relaxed);
}

fn hotkey_mode_name(mode: u8) -> &'static str {
    match mode {
        1 => "ctrl_shift_alt",
        2 => "off",
        _ => "ctrl_alt",
    }
}

fn parse_hotkey_mode(mode: &str) -> Option<u8> {
    match mode {
        "ctrl_alt" => Some(0),
        "ctrl_shift_alt" => Some(1),
        "off" => Some(2),
        _ => None,
    }
}

#[cfg(windows)]
enum HookEvent {
    KeyPulse {
        kind: &'static str,
        category: &'static str,
        pan: f32,
    },
    KeyRelease {
        kind: &'static str,
        pan: f32,
    },
    ToggleClickThrough,
    ToggleMute,
    ToggleCompact,
    AltPressed {
        seq: u64,
    },
    AltReleased,
    ForegroundChanged {
        hwnd: isize,
    },
}

static HOOK_APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
#[cfg(windows)]
static HOOK_EVENT_TX: OnceLock<SyncSender<HookEvent>> = OnceLock::new();
#[cfg(windows)]
static HOOK_THREAD_ID: AtomicU32 = AtomicU32::new(0);
#[cfg(windows)]
static WAKE_EVENT_HANDLE: AtomicIsize = AtomicIsize::new(0);

#[cfg(windows)]
static KEY_PRESSED: [AtomicBool; 256] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; 256]
};

#[cfg(windows)]
static SUPPRESS_RELEASE: [AtomicBool; 256] = {
    const INIT: AtomicBool = AtomicBool::new(false);
    [INIT; 256]
};

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn layout_file_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(base).join("KeyCombo").join("layout.json"))
}

fn load_layout() -> PersistedLayout {
    let Some(path) = layout_file_path() else {
        return PersistedLayout::default();
    };
    fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn write_layout_atomic(path: &PathBuf, layout: &PersistedLayout) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(layout) {
        let tmp_path = path.with_extension("json.tmp");
        if fs::write(&tmp_path, &json).is_ok() {
            if fs::rename(&tmp_path, path).is_err() {
                let _ = fs::write(path, &json);
                let _ = fs::remove_file(&tmp_path);
            }
        }
    }
}

fn save_layout(x: Option<i32>, y: Option<i32>, code_only: bool, compact: Option<bool>) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    if x.is_some() {
        current.x = x;
    }
    if y.is_some() {
        current.y = y;
    }
    if compact.is_some() {
        current.compact = compact;
    }
    current.code_only = Some(code_only);
    write_layout_atomic(&path, &current);
}

fn save_hotkey_mode(mode: &str) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    current.hotkey_mode = Some(mode.to_string());
    write_layout_atomic(&path, &current);
}

fn save_custom_ide_processes(list: &[String]) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    current.custom_ide_processes = Some(list.to_vec());
    write_layout_atomic(&path, &current);
}

fn save_proximity_dodge(enabled: bool) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    current.proximity_dodge = Some(enabled);
    write_layout_atomic(&path, &current);
}

fn save_click_through(enabled: bool) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    current.click_through = Some(enabled);
    write_layout_atomic(&path, &current);
}

fn save_meeting_privacy(auto_mute: bool, auto_hide: bool) {
    let Some(path) = layout_file_path() else {
        return;
    };
    let mut current = load_layout();
    current.meeting_auto_mute = Some(auto_mute);
    current.meeting_auto_hide = Some(auto_hide);
    write_layout_atomic(&path, &current);
}

#[cfg(windows)]
struct SingleInstanceGuard(HANDLE);

#[cfg(windows)]
impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
        let event = WAKE_EVENT_HANDLE.swap(0, Ordering::SeqCst);
        if event != 0 {
            unsafe { let _ = CloseHandle(HANDLE(event as *mut _)); }
        }
    }
}

/// Windows 单实例互斥守卫：若已有 KeyCombo 运行，唤醒已有挂件并静默退出，杜绝双钩子重影敲键声
#[cfg(windows)]
fn acquire_single_instance() -> Option<SingleInstanceGuard> {
    unsafe {
        let name = to_wide_null("Local\\KeyCombo_SingleInstance_Mutex_v1");
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else {
            return None;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            let event_name = to_wide_null("Local\\KeyCombo_WakeEvent_v1");
            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, PCWSTR(event_name.as_ptr())) {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            } else {
                let title = to_wide_null("KeyCombo");
                if let Ok(hwnd) = FindWindowW(PCWSTR::null(), PCWSTR(title.as_ptr())) {
                    if !hwnd.0.is_null() {
                        let _ = ShowWindow(hwnd, SW_SHOW);
                        let _ = SetForegroundWindow(hwnd);
                    }
                }
            }
            return None;
        }
        let event_name = to_wide_null("Local\\KeyCombo_WakeEvent_v1");
        if let Ok(event) = CreateEventW(None, false, false, PCWSTR(event_name.as_ptr())) {
            WAKE_EVENT_HANDLE.store(event.0 as isize, Ordering::SeqCst);
        }
        Some(SingleInstanceGuard(handle))
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(windows)]
fn is_autostart_enabled() -> bool {
    unsafe {
        let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let val_name = to_wide_null("KeyCombo");
        let rc = RegQueryValueExW(hkey, PCWSTR(val_name.as_ptr()), None, None, None, None);
        let _ = RegCloseKey(hkey);
        rc == ERROR_SUCCESS
    }
}

#[cfg(not(windows))]
fn is_autostart_enabled() -> bool {
    false
}

#[cfg(windows)]
fn set_autostart_enabled(enabled: bool) -> bool {
    unsafe {
        let subkey = to_wide_null(r"Software\Microsoft\Windows\CurrentVersion\Run");
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let val_name = to_wide_null("KeyCombo");
        let ok = if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let cmd = format!("\"{}\"", exe.to_string_lossy());
                let wide = to_wide_null(&cmd);
                let bytes = std::slice::from_raw_parts(
                    wide.as_ptr() as *const u8,
                    wide.len() * std::mem::size_of::<u16>(),
                );
                RegSetValueExW(hkey, PCWSTR(val_name.as_ptr()), 0, REG_SZ, Some(bytes))
                    == ERROR_SUCCESS
            } else {
                false
            }
        } else {
            let rc = RegDeleteValueW(hkey, PCWSTR(val_name.as_ptr()));
            rc == ERROR_SUCCESS || rc == ERROR_FILE_NOT_FOUND
        };
        let _ = RegCloseKey(hkey);
        ok
    }
}

#[cfg(not(windows))]
fn set_autostart_enabled(_enabled: bool) -> bool {
    false
}

fn should_main_window_be_hidden(st: &AppState) -> bool {
    st.user_hidden.load(Ordering::Relaxed)
        || st.fullscreen_paused.load(Ordering::Relaxed)
        || st.screen_locked.load(Ordering::Relaxed)
        || (st.mic_in_use.load(Ordering::Relaxed) && st.meeting_auto_hide.load(Ordering::Relaxed))
}

fn sync_hud_visibility(app: &AppHandle) {
    let st = app.state::<AppState>();
    let visible = !should_main_window_be_hidden(&st);
    app.state::<Arc<MusicState>>()
        .hud_visible
        .store(visible, Ordering::Relaxed);
}

fn sync_main_window_visibility(app: &AppHandle) {
    let st = app.state::<AppState>();
    let hidden = should_main_window_be_hidden(&st);
    if let Some(win) = app.get_webview_window("main") {
        if hidden {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.set_always_on_top(true);
        }
    }
    sync_hud_visibility(app);
}

fn graceful_exit(app: &AppHandle) {
    app.state::<Arc<MusicState>>().shutdown();
    #[cfg(windows)]
    {
        let tid = HOOK_THREAD_ID.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
    app.exit(0);
}

fn sync_tray_ui(app: &AppHandle) {
    sync_hud_visibility(app);
    let st = app.state::<AppState>();
    let visible = !st.user_hidden.load(Ordering::Relaxed);
    let muted = st.is_muted.load(Ordering::Relaxed);
    let mic_muted =
        st.mic_in_use.load(Ordering::Relaxed) && st.meeting_auto_mute.load(Ordering::Relaxed);
    let locked = st.click_through.load(Ordering::Relaxed);
    let code_only = st.code_only.load(Ordering::Relaxed);
    let autostart = is_autostart_enabled();
    let hotkey_mode = hotkey_mode_name(st.hotkey_mode.load(Ordering::Relaxed));
    let shortcut = match hotkey_mode {
        "ctrl_shift_alt" => "Ctrl+Shift+Alt",
        "off" => "快捷键已关闭",
        _ => "Ctrl+Alt",
    };

    if let Ok(guard) = st.tray_menus.lock() {
        if let Some(handles) = guard.as_ref() {
            let _ = handles.show_item.set_checked(visible);
            let _ = handles.mute_item.set_checked(muted);
            let mute_label = if hotkey_mode == "off" {
                "静音敲键声".to_string()
            } else {
                format!("静音敲键声 ({shortcut}+M)")
            };
            let _ = handles.mute_item.set_text(mute_label);
            let _ = handles.lock_item.set_checked(locked);
            let lock_label = if hotkey_mode == "off" {
                format!("鼠标穿透锁定 ({shortcut})")
            } else {
                format!("鼠标穿透锁定 ({shortcut}+L)")
            };
            let _ = handles.lock_item.set_text(lock_label);
            let _ = handles.code_only_item.set_checked(code_only);
            let _ = handles.autostart_item.set_checked(autostart);
        }
    }

    if let Some(tray) = app.tray_by_id("key-combo-tray") {
        let mut tags: Vec<&str> = Vec::new();
        if !visible {
            tags.push("已隐藏");
        }
        if mic_muted {
            tags.push("通话静默中");
        } else if muted {
            tags.push("已静音");
        }
        if locked {
            tags.push("穿透已锁");
        }
        if code_only {
            tags.push("仅IDE");
        }
        if hotkey_mode != "ctrl_alt" {
            tags.push(if hotkey_mode == "off" { "快捷键已关闭" } else { "快捷键 Ctrl+Shift+Alt" });
        }
        let tip = if tags.is_empty() {
            format!("KeyCombo v{APP_VERSION} · 正常显示")
        } else {
            format!("KeyCombo v{APP_VERSION} · {}", tags.join(" | "))
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}

fn emit_action_toast(app: &AppHandle, message: &str) {
    let _ = app.emit("action-toast", message);
}

fn emit_interaction_status(app: &AppHandle) {
    let st = app.state::<AppState>();
    let mic_muted =
        st.mic_in_use.load(Ordering::Relaxed) && st.meeting_auto_mute.load(Ordering::Relaxed);
    let payload = InteractionStatusPayload {
        click_through: st.click_through.load(Ordering::Relaxed),
        alt_override: st.alt_override.load(Ordering::Relaxed),
        code_only: st.code_only.load(Ordering::Relaxed),
        autostart: is_autostart_enabled(),
        fullscreen_paused: st.fullscreen_paused.load(Ordering::Relaxed),
        hotkey_mode: hotkey_mode_name(st.hotkey_mode.load(Ordering::Relaxed)).to_string(),
        proximity_dodge: st.proximity_dodge.load(Ordering::Relaxed),
        meeting_auto_mute: st.meeting_auto_mute.load(Ordering::Relaxed),
        meeting_auto_hide: st.meeting_auto_hide.load(Ordering::Relaxed),
        mic_muted,
        screen_locked: st.screen_locked.load(Ordering::Relaxed),
    };
    let _ = app.emit("interaction-status", payload);
    sync_tray_ui(app);
}

fn sync_window_ignore_cursor(app: &AppHandle) {
    let st = app.state::<AppState>();
    let locked = st.click_through.load(Ordering::SeqCst);
    let alt_held = st.alt_override.load(Ordering::SeqCst);
    let dragging = st.is_dragging.load(Ordering::SeqCst);
    let effective_ignore = locked && !alt_held && !dragging;
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.set_ignore_cursor_events(effective_ignore);
    }
    emit_interaction_status(app);
}

fn apply_click_through(app: &AppHandle, enabled: bool) {
    let st = app.state::<AppState>();
    st.click_through.store(enabled, Ordering::SeqCst);
    if !enabled {
        st.alt_override.store(false, Ordering::SeqCst);
    }
    save_click_through(enabled);
    sync_window_ignore_cursor(app);
}

fn toggle_click_through_state(app: &AppHandle) {
    let st = app.state::<AppState>();
    let next = !st.click_through.load(Ordering::SeqCst);
    apply_click_through(app, next);
    emit_action_toast(
        app,
        if next {
            "穿透已锁定 · 长按 Alt 操控"
        } else {
            "鼠标穿透已解锁"
        },
    );
}

#[cfg(windows)]
fn is_pure_modifier(vk: u32) -> bool {
    matches!(
        vk as u16,
        x if x == VK_LSHIFT.0
            || x == VK_RSHIFT.0
            || x == VK_LCONTROL.0
            || x == VK_RCONTROL.0
            || x == VK_LMENU.0
            || x == VK_RMENU.0
            || x == VK_LWIN.0
            || x == VK_RWIN.0
    )
}

#[cfg(windows)]
fn is_alt_vk(vk: u32) -> bool {
    let c = vk as u16;
    c == VK_LMENU.0 || c == VK_RMENU.0
}

#[cfg(windows)]
fn is_ctrl_down() -> bool {
    KEY_PRESSED[VK_LCONTROL.0 as usize].load(Ordering::Relaxed)
        || KEY_PRESSED[VK_RCONTROL.0 as usize].load(Ordering::Relaxed)
}

#[cfg(windows)]
fn is_alt_down() -> bool {
    KEY_PRESSED[VK_LMENU.0 as usize].load(Ordering::Relaxed)
        || KEY_PRESSED[VK_RMENU.0 as usize].load(Ordering::Relaxed)
}

#[cfg(windows)]
fn is_shift_down() -> bool {
    KEY_PRESSED[VK_LSHIFT.0 as usize].load(Ordering::Relaxed)
        || KEY_PRESSED[VK_RSHIFT.0 as usize].load(Ordering::Relaxed)
}

#[cfg(windows)]
fn classify_vk(vk: u32) -> &'static str {
    let code = vk as u16;
    if code == VK_RETURN.0 {
        "enter"
    } else if code == VK_SPACE.0 {
        "space"
    } else if code == VK_BACK.0 {
        "backspace"
    } else {
        "char"
    }
}

/// 匿名 7 分区横向空间声像映射（模拟真实键盘左右声场，多键共用同一粗分区，绝不泄露具体键码）
#[cfg(windows)]
fn classify_vk_pan(vk: u32) -> f32 {
    match vk {
        // 最左区：Esc, Tab, Caps, `, 1, 2, Q, A, Z
        0x1B | 0x09 | 0x14 | 0xC0 | 0x31 | 0x32 | 0x51 | 0x41 | 0x5A => -0.40,
        // 左中区：3, 4, W, E, S, D, X, C
        0x33 | 0x34 | 0x57 | 0x45 | 0x53 | 0x44 | 0x58 | 0x43 => -0.22,
        // 偏左中区：5, 6, R, T, F, G, V, B
        0x35 | 0x36 | 0x52 | 0x54 | 0x46 | 0x47 | 0x56 | 0x42 => -0.08,
        // 正中区：Space, 7, Y, H, N
        0x20 | 0x37 | 0x59 | 0x48 | 0x4E => 0.0,
        // 偏右中区：8, 9, U, I, J, K, M, ','
        0x38 | 0x39 | 0x55 | 0x49 | 0x4A | 0x4B | 0x4D | 0xBC => 0.10,
        // 右中区：0, -, O, P, L, ';', '.', '/'
        0x30 | 0xBD | 0x4F | 0x50 | 0x4C | 0xBA | 0xBE | 0xBF => 0.25,
        // 最右区：Enter, Backspace, =, [, ], \, ', Delete, 方向键与小键盘
        0x0D | 0x08 | 0xBB | 0xDB | 0xDD | 0xDC | 0xDE | 0x2E | 0x25..=0x28 | 0x60..=0x6F => 0.40,
        _ => 0.0,
    }
}

#[cfg(windows)]
unsafe extern "system" fn low_level_keyboard_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code >= 0 && lparam.0 != 0 {
        let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        // 忽略自动化脚本/输入法注入的虚拟按键（LLKHF_INJECTED = 0x10），防止假连击和回环
        if (kb.flags.0 & 0x10) != 0 {
            return CallNextHookEx(HHOOK::default(), code, wparam, lparam);
        }

        let vk = kb.vkCode;
        let msg = wparam.0 as u32;

        if (vk as usize) < 256 {
            if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
                let was_down = KEY_PRESSED[vk as usize].swap(true, Ordering::Relaxed);

                // Alt 按下防误触：零新建线程，仅通过无锁有界队列通知工作线程执行 180ms 延时校验
                if !was_down && is_alt_vk(vk) && !is_ctrl_down() {
                    if let (Some(app), Some(tx)) = (HOOK_APP_HANDLE.get(), HOOK_EVENT_TX.get()) {
                        let st = app.state::<AppState>();
                        if st.click_through.load(Ordering::Relaxed) {
                            st.alt_chord_used.store(false, Ordering::SeqCst);
                            let seq = st.alt_hold_seq.fetch_add(1, Ordering::SeqCst) + 1;
                            let _ = tx.try_send(HookEvent::AltPressed { seq });
                        }
                    }
                }

                if !was_down && !is_pure_modifier(vk) {
                    // 按下任何非修饰键即标记本次 Alt 为组合快捷键（例如 Alt+Tab / Alt+方向键），抑制误触发接管框
                    if is_alt_down() {
                        if let Some(app) = HOOK_APP_HANDLE.get() {
                            app.state::<AppState>()
                                .alt_chord_used
                                .store(true, Ordering::SeqCst);
                        }
                    }

                    if let (Some(tx), Some(app)) = (HOOK_EVENT_TX.get(), HOOK_APP_HANDLE.get()) {
                        let mode = app.state::<AppState>().hotkey_mode.load(Ordering::Relaxed);
                        let modifiers_match = match mode {
                            1 => is_ctrl_down() && is_alt_down() && is_shift_down(),
                            2 => false,
                            _ => is_ctrl_down() && is_alt_down() && !is_shift_down(),
                        };
                        let matched = modifiers_match && matches!(vk, 0x4C | 0x4D | 0x50);
                        if matched {
                            SUPPRESS_RELEASE[vk as usize].store(true, Ordering::Relaxed);
                            let event = match vk {
                                0x4C => HookEvent::ToggleClickThrough,
                                0x4D => HookEvent::ToggleMute,
                                _ => HookEvent::ToggleCompact,
                            };
                            let _ = tx.try_send(event);
                        } else if let Some(app) = HOOK_APP_HANDLE.get() {
                            let st = app.state::<AppState>();
                            if st.pulse_allowed.load(Ordering::Relaxed) {
                                let cat_code = st.foreground_cat.load(Ordering::Relaxed);
                                let _ = tx.try_send(HookEvent::KeyPulse {
                                    kind: classify_vk(vk),
                                    category: category_label(cat_code),
                                    pan: classify_vk_pan(vk),
                                });
                            }
                        }
                    }
                }
            } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
                let was_down = KEY_PRESSED[vk as usize].swap(false, Ordering::Relaxed);
                let suppress_release = SUPPRESS_RELEASE[vk as usize].swap(false, Ordering::Relaxed);
                if is_alt_vk(vk) && !is_alt_down() {
                    if let (Some(app), Some(tx)) = (HOOK_APP_HANDLE.get(), HOOK_EVENT_TX.get()) {
                        let st = app.state::<AppState>();
                        st.alt_hold_seq.fetch_add(1, Ordering::SeqCst);
                        // 正在拖拽过程中若提前松开 Alt，延迟到鼠标主键真正松开后再恢复穿透，彻底避免半路脱手
                        if !st.is_dragging.load(Ordering::Relaxed)
                            && st.alt_override.swap(false, Ordering::SeqCst)
                        {
                            let _ = tx.try_send(HookEvent::AltReleased);
                        }
                    }
                } else if was_down && !is_pure_modifier(vk) {
                    if let (Some(app), Some(tx)) = (HOOK_APP_HANDLE.get(), HOOK_EVENT_TX.get()) {
                        if !suppress_release && app.state::<AppState>().pulse_allowed.load(Ordering::Relaxed) {
                            let _ = tx.try_send(HookEvent::KeyRelease {
                                kind: classify_vk(vk),
                                pan: classify_vk_pan(vk),
                            });
                        }
                    }
                }
            }
        }
    }

    CallNextHookEx(HHOOK::default(), code, wparam, lparam)
}

#[cfg(windows)]
unsafe extern "system" fn foreground_win_event_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if event == EVENT_SYSTEM_FOREGROUND && !hwnd.0.is_null() {
        if let Some(tx) = HOOK_EVENT_TX.get() {
            let _ = tx.try_send(HookEvent::ForegroundChanged {
                hwnd: hwnd.0 as isize,
            });
        }
    }
}

#[cfg(windows)]
fn spawn_global_keyboard_hook(app: AppHandle) {
    let _ = HOOK_APP_HANDLE.set(app.clone());
    let (tx, rx) = mpsc::sync_channel::<HookEvent>(64);
    let _ = HOOK_EVENT_TX.set(tx);

    // 独立异步事件派发线程：承接全部 IPC emit 与 180ms Alt 长按判定，保证 LL 钩子回调微秒级返回永不卡顿系统输入
    std::thread::Builder::new()
        .name("key-combo-hook-worker".into())
        .spawn(move || {
            let mut pending_alt: Option<(u64, Instant)> = None;
            loop {
                let evt = if let Some((seq, deadline)) = pending_alt {
                    let rem = deadline.saturating_duration_since(Instant::now());
                    if rem.is_zero() {
                        pending_alt = None;
                        let st = app.state::<AppState>();
                        if st.click_through.load(Ordering::Relaxed)
                            && st.alt_hold_seq.load(Ordering::SeqCst) == seq
                            && !st.alt_chord_used.load(Ordering::SeqCst)
                            && is_alt_down()
                            && !is_ctrl_down()
                        {
                            if !st.alt_override.swap(true, Ordering::SeqCst) {
                                sync_window_ignore_cursor(&app);
                            }
                        }
                        continue;
                    }
                    match rx.recv_timeout(rem) {
                        Ok(e) => Some(e),
                        Err(mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    match rx.recv() {
                        Ok(e) => Some(e),
                        Err(_) => break,
                    }
                };

                if let Some(e) = evt {
                    match e {
                        HookEvent::KeyPulse {
                            kind,
                            category,
                            pan,
                        } => {
                            let ms = app.state::<Arc<MusicState>>();
                            if ms.key_sound_active.load(Ordering::Relaxed) {
                                ms.last_key_audio_ms.store(now_ms(), Ordering::Relaxed);
                            }
                            let _ = app.emit("key-pulse", KeyPulsePayload { kind, category, pan });
                        }
                        HookEvent::KeyRelease { kind, pan } => {
                            let _ = app.emit("key-release", KeyReleasePayload { kind, pan });
                        }
                        HookEvent::ToggleClickThrough => {
                            toggle_click_through_state(&app);
                        }
                        HookEvent::ToggleMute => {
                            let _ = app.emit("toggle-mute", ());
                        }
                        HookEvent::ToggleCompact => {
                            let _ = app.emit("ctx-toggle-compact", ());
                        }
                        HookEvent::AltPressed { seq } => {
                            // 若光标已位于挂件附近，缩短至 110ms 更快响应临时拖拽；否则保留 165ms 防 Alt+Tab 误闪
                            let delay_ms = {
                                let st = app.state::<AppState>();
                                if is_cursor_near_main_window(&st, 28) {
                                    110
                                } else {
                                    165
                                }
                            };
                            pending_alt = Some((seq, Instant::now() + Duration::from_millis(delay_ms)));
                        }
                        HookEvent::AltReleased => {
                            pending_alt = None;
                            sync_window_ignore_cursor(&app);
                        }
                        HookEvent::ForegroundChanged { hwnd } => {
                            refresh_foreground_process(&app, Some(hwnd), false);
                        }
                    }
                }
            }
        })
        .expect("failed to spawn keyboard hook worker thread");

    std::thread::Builder::new()
        .name("key-combo-ll-hook".into())
        .spawn(|| unsafe {
            HOOK_THREAD_ID.store(GetCurrentThreadId(), Ordering::SeqCst);
            let Ok(hook) = SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), None, 0)
            else {
                HOOK_THREAD_ID.store(0, Ordering::SeqCst);
                return;
            };
            // 同消息泵挂载 EVENT_SYSTEM_FOREGROUND 事件钩子，实现 0ms 切窗即时感应（不额外起线程，不阻塞 LL 钩子）
            let fg_hook = SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(foreground_win_event_proc),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if !fg_hook.is_invalid() {
                let _ = UnhookWinEvent(fg_hook);
            }
            let _ = UnhookWindowsHookEx(hook);
            HOOK_THREAD_ID.store(0, Ordering::SeqCst);
        })
        .expect("failed to spawn keyboard hook thread");
}

#[cfg(not(windows))]
fn spawn_global_keyboard_hook(_app: AppHandle) {}

#[cfg(windows)]
fn query_system_quiet_state() -> (bool, bool) {
    unsafe {
        // 1) 仅在真正的独占 Direct3D 全屏游戏（QUNS_RUNNING_D3D_FULL_SCREEN）时判定全屏暂停；
        // 2) QUNS_NOT_PRESENT 精准覆盖锁屏 / 屏保 / 快速切换用户离开工位场景（0 额外系统调用）
        match SHQueryUserNotificationState() {
            Ok(state) => (
                state == QUNS_RUNNING_D3D_FULL_SCREEN,
                state == QUNS_NOT_PRESENT,
            ),
            Err(_) => (false, false),
        }
    }
}

#[cfg(windows)]
struct RegKeyGuard(HKEY);

#[cfg(windows)]
impl Drop for RegKeyGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = RegCloseKey(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn read_reg_qword(hkey: HKEY, name: &str) -> Option<u64> {
    unsafe {
        let wide = to_wide_null(name);
        let mut val: u64 = 0;
        let mut val_type = REG_VALUE_TYPE(0);
        let mut size = std::mem::size_of::<u64>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            PCWSTR(wide.as_ptr()),
            None,
            Some(&mut val_type),
            Some(&mut val as *mut u64 as *mut u8),
            Some(&mut size),
        );
        if rc == ERROR_SUCCESS && val_type == REG_QWORD && size == 8 {
            Some(val)
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn key_has_active_mic_session(hkey: HKEY) -> bool {
    let start = read_reg_qword(hkey, "LastUsedTimeStart").unwrap_or(0);
    let stop = read_reg_qword(hkey, "LastUsedTimeStop").unwrap_or(1);
    start > 0 && stop == 0
}

#[cfg(windows)]
fn scan_mic_consent_subkeys(parent: HKEY, recurse_non_packaged: bool) -> bool {
    unsafe {
        let mut idx: u32 = 0;
        let mut name_buf = [0u16; 260];
        loop {
            let mut len = name_buf.len() as u32;
            let rc = RegEnumKeyExW(
                parent,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if rc != ERROR_SUCCESS {
                break;
            }
            idx += 1;
            let sub_name = String::from_utf16_lossy(&name_buf[..len as usize]);
            let sub_wide = to_wide_null(&sub_name);
            let mut child = HKEY::default();
            if RegOpenKeyExW(
                parent,
                PCWSTR(sub_wide.as_ptr()),
                0,
                KEY_READ | KEY_ENUMERATE_SUB_KEYS,
                &mut child,
            ) != ERROR_SUCCESS
            {
                continue;
            }
            let _guard = RegKeyGuard(child);
            if recurse_non_packaged && sub_name.eq_ignore_ascii_case("NonPackaged") {
                if scan_mic_consent_subkeys(child, false) {
                    return true;
                }
            } else if key_has_active_mic_session(child) {
                return true;
            }
        }
        false
    }
}

/// 读取 Windows 麦克风隐私访问活跃标记（LastUsedTimeStart > 0 && LastUsedTimeStop == 0），
/// 覆盖腾讯会议 / 飞书 / Teams / Zoom / Discord / 微信语音 / 浏览器开麦，零音频钩子开销
#[cfg(windows)]
fn is_microphone_in_use_windows() -> bool {
    unsafe {
        let path = to_wide_null(
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone",
        );
        let mut root = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            0,
            KEY_READ | KEY_ENUMERATE_SUB_KEYS,
            &mut root,
        ) != ERROR_SUCCESS
        {
            return false;
        }
        let _guard = RegKeyGuard(root);
        scan_mic_consent_subkeys(root, true)
    }
}

#[cfg(windows)]
fn get_process_name_for_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        if hwnd.0.is_null() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 {
            return None;
        }
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return None;
        };
        let mut buf = [0u16; 512];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_FORMAT(0),
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]);
        full.rsplit('\\')
            .next()
            .map(|name| name.to_ascii_lowercase())
    }
}

fn update_cached_window_rect(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    if let (Ok(pos), Ok(size)) = (win.outer_position(), win.outer_size()) {
        let st = app.state::<AppState>();
        st.cached_win_x.store(pos.x, Ordering::Relaxed);
        st.cached_win_y.store(pos.y, Ordering::Relaxed);
        st.cached_win_w.store(size.width as i32, Ordering::Relaxed);
        st.cached_win_h.store(size.height as i32, Ordering::Relaxed);
    }
}

#[cfg(windows)]
fn refresh_foreground_process(app: &AppHandle, hwnd_hint: Option<isize>, force: bool) {
    let target_hwnd = hwnd_hint
        .filter(|&raw| raw != 0)
        .map(|raw| HWND(raw as *mut _))
        .unwrap_or_else(|| unsafe { GetForegroundWindow() });
    let hwnd_val = target_hwnd.0 as isize;
    let st = app.state::<AppState>();
    // 窗口句柄未变化且非强制重算时，O(1) 跳过 OpenProcess / QueryFullProcessImageNameW 系统调用
    if !force && hwnd_val != 0 && hwnd_val == st.last_fg_hwnd.load(Ordering::Relaxed) {
        return;
    }
    st.last_fg_hwnd.store(hwnd_val, Ordering::Relaxed);

    let proc_name = get_process_name_for_hwnd(target_hwnd);
    let fg_cat = if let Some(ref name) = proc_name {
        if let Some(sig_state) = app.try_state::<Arc<SignalState>>() {
            signal::handle_foreground_process(app, &sig_state, name);
        }
        let builtin = classify_process_name(name);
        if builtin != CAT_IDE
            && builtin != CAT_TERMINAL
            && name != "explorer.exe"
            && name != "shellexperiencehost.exe"
            && name != "searchhost.exe"
        {
            if let Ok(mut recent) = st.recent_processes.lock() {
                recent.retain(|p| p != name);
                recent.insert(0, name.clone());
                if recent.len() > 8 {
                    recent.truncate(8);
                }
            }
        }
        // 在锁内原地匹配自定义白名单，避免每 600ms 或每次切窗堆分配克隆 Vec
        st.custom_ide_processes
            .lock()
            .map(|guard| classify_process_with_custom(name, &guard))
            .unwrap_or(builtin)
    } else {
        CAT_OTHER
    };

    st.foreground_cat.store(fg_cat, Ordering::Relaxed);
    recompute_pulse_allowed(&st);
}

#[cfg(not(windows))]
fn refresh_foreground_process(_app: &AppHandle, _hwnd_hint: Option<isize>, _force: bool) {}

#[cfg(windows)]
fn is_left_mouse_down() -> bool {
    unsafe {
        let vk = if GetSystemMetrics(SM_SWAPBUTTON) != 0 {
            VK_RBUTTON
        } else {
            VK_LBUTTON
        };
        (GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000) != 0
    }
}

#[cfg(windows)]
fn is_shift_physically_down() -> bool {
    unsafe {
        (GetAsyncKeyState(VK_LSHIFT.0 as i32) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(VK_RSHIFT.0 as i32) as u16 & 0x8000) != 0
    }
}

#[cfg(windows)]
fn is_alt_physically_down() -> bool {
    unsafe {
        (GetAsyncKeyState(VK_LMENU.0 as i32) as u16 & 0x8000) != 0
            || (GetAsyncKeyState(VK_RMENU.0 as i32) as u16 & 0x8000) != 0
    }
}

#[cfg(not(windows))]
fn is_left_mouse_down() -> bool {
    false
}

#[cfg(windows)]
fn is_cursor_near_main_window(st: &AppState, margin_px: i32) -> bool {
    let w = st.cached_win_w.load(Ordering::Relaxed);
    let h = st.cached_win_h.load(Ordering::Relaxed);
    if w <= 0 || h <= 0 {
        return false;
    }
    let x = st.cached_win_x.load(Ordering::Relaxed);
    let y = st.cached_win_y.load(Ordering::Relaxed);
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    pt.x >= x - margin_px
        && pt.x <= x + w + margin_px
        && pt.y >= y - margin_px
        && pt.y <= y + h + margin_px
}

#[cfg(not(windows))]
fn is_cursor_near_main_window(_st: &AppState, _margin_px: i32) -> bool {
    false
}

fn spawn_context_and_snap_watcher(app: AppHandle) {
    std::thread::Builder::new()
        .name("key-combo-watcher".into())
        .spawn(move || {
            let mut last_housekeep_ms = now_ms();
            let mut housekeep_ticks: u64 = 0;
            loop {
                let st = app.state::<AppState>();
                let dragging = st.is_dragging.load(Ordering::Relaxed);
                let should_check_proximity = st.click_through.load(Ordering::Relaxed)
                    && !st.alt_override.load(Ordering::Relaxed)
                    && !dragging
                    && !st.user_hidden.load(Ordering::Relaxed)
                    && !st.fullscreen_paused.load(Ordering::Relaxed)
                    && st.proximity_dodge.load(Ordering::Relaxed);
                let has_move = !dragging && st.has_pending_move.load(Ordering::Relaxed);

                // 自适应轮询节流：常驻非穿透空闲态 200ms 低频休眠（降 70% 唤醒）；穿透避让/拖拽中 75ms 丝滑响应
                let sleep_ms = if should_check_proximity {
                    75
                } else if has_move {
                    80
                } else {
                    200
                };
                std::thread::sleep(Duration::from_millis(sleep_ms));

                let next_near = if should_check_proximity {
                    is_cursor_near_main_window(&st, 18)
                } else {
                    false
                };
                if st.cursor_near_widget.swap(next_near, Ordering::Relaxed) != next_near {
                    let _ = app.emit_to("main", "cursor-proximity", next_near);
                }

                #[cfg(windows)]
                {
                    let event = WAKE_EVENT_HANDLE.load(Ordering::Relaxed);
                    if event != 0
                        && unsafe { WaitForSingleObject(HANDLE(event as *mut _), 0) } == WAIT_OBJECT_0
                    {
                        st.user_hidden.store(false, Ordering::SeqCst);
                        ensure_window_visible_on_screen(&app, true);
                        sync_tray_ui(&app);
                        emit_action_toast(&app, "桌面挂件已唤出");
                    }
                }

                // 仅当非原生拖拽（例如系统 Win+方向键移窗）且左键真正松开并停稳 >= 120ms 后执行兜底磁吸 + 持久化
                if !st.is_dragging.load(Ordering::Relaxed)
                    && st.has_pending_move.load(Ordering::Relaxed)
                    && !is_left_mouse_down()
                {
                    let elapsed = now_ms().saturating_sub(st.last_move_ms.load(Ordering::Relaxed));
                    if elapsed >= 120 && st.has_pending_move.swap(false, Ordering::SeqCst) {
                        let px = st.pending_x.load(Ordering::Relaxed);
                        let py = st.pending_y.load(Ordering::Relaxed);
                        let (sx, sy) = snap_window_to_edges(&app, px, py);
                        let mut saved_y = sy;
                        if st.drawer_open.load(Ordering::Relaxed) {
                            if let Some(win) = app.get_webview_window("main") {
                                let monitor = win
                                    .current_monitor()
                                    .ok()
                                    .flatten()
                                    .or_else(|| win.primary_monitor().ok().flatten());
                                if let (Ok(size), Some(monitor)) = (win.outer_size(), monitor) {
                                    let area = monitor.work_area();
                                    let scale = monitor.scale_factor();
                                    let area_mid_x = area.position.x + area.size.width as i32 / 2;
                                    let area_mid_y = area.position.y + area.size.height as i32 / 2;
                                    let anchor_right = sx + size.width as i32 / 2 > area_mid_x;
                                    let anchor_bottom = sy + size.height as i32 / 2 > area_mid_y;
                                    st.drawer_anchor_right.store(anchor_right, Ordering::Relaxed);
                                    st.drawer_anchor_bottom.store(anchor_bottom, Ordering::Relaxed);
                                    if anchor_bottom {
                                        let collapsed_h = (STD_H * scale).round() as i32;
                                        saved_y = (sy + ((PANEL_H - STD_H) * scale).round() as i32)
                                            .clamp(
                                                area.position.y,
                                                area.position.y + area.size.height as i32 - collapsed_h,
                                            );
                                    }
                                }
                            }
                        }
                        save_layout(
                            Some(sx),
                            Some(saved_y),
                            st.code_only.load(Ordering::Relaxed),
                            None,
                        );
                        update_cached_window_rect(&app);
                    }
                }

                // 每 >= 600ms 刷新全屏状态与前台应用兜底校验（HWND 未变时 O(1) 零系统调用跳过）
                let cur_ms = now_ms();
                if cur_ms.saturating_sub(last_housekeep_ms) >= 600 {
                    last_housekeep_ms = cur_ms;
                    #[cfg(windows)]
                    {
                        for vk in [VK_LMENU, VK_RMENU, VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT] {
                            let physically_down = unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
                            if !physically_down {
                                KEY_PRESSED[vk.0 as usize].store(false, Ordering::Relaxed);
                            }
                        }
                        if st.alt_override.load(Ordering::Relaxed)
                            && !st.is_dragging.load(Ordering::Relaxed)
                            && !is_left_mouse_down()
                            && unsafe { GetAsyncKeyState(VK_LMENU.0 as i32) } >= 0
                            && unsafe { GetAsyncKeyState(VK_RMENU.0 as i32) } >= 0
                        {
                            st.alt_override.store(false, Ordering::SeqCst);
                            sync_window_ignore_cursor(&app);
                        }

                        housekeep_ticks = housekeep_ticks.wrapping_add(1);
                        let (fs_busy, locked_screen) = query_system_quiet_state();
                        let prev_fs = st.fullscreen_paused.swap(fs_busy, Ordering::SeqCst);
                        let prev_lock = st.screen_locked.swap(locked_screen, Ordering::SeqCst);

                        let mut status_dirty = fs_busy != prev_fs || locked_screen != prev_lock;
                        let mut visibility_dirty = status_dirty;

                        // 每 ~1.2s 检测一次系统麦克风占用状态（仅在启用通话静默或隐身时执行）
                        if housekeep_ticks % 2 == 0 {
                            let check_mic = st.meeting_auto_mute.load(Ordering::Relaxed)
                                || st.meeting_auto_hide.load(Ordering::Relaxed);
                            let mic_active = if check_mic {
                                is_microphone_in_use_windows()
                            } else {
                                false
                            };
                            let prev_mic = st.mic_in_use.swap(mic_active, Ordering::SeqCst);
                            if mic_active != prev_mic {
                                status_dirty = true;
                                if st.meeting_auto_hide.load(Ordering::Relaxed) {
                                    visibility_dirty = true;
                                }
                                if st.meeting_auto_mute.load(Ordering::Relaxed) {
                                    emit_action_toast(
                                        &app,
                                        if mic_active {
                                            "检测到开麦通话 · 已自动静默"
                                        } else {
                                            "通话结束 · 敲键音效已恢复"
                                        },
                                    );
                                }
                            }
                        }

                        if visibility_dirty {
                            sync_main_window_visibility(&app);
                        }
                        if status_dirty {
                            emit_interaction_status(&app);
                        }

                        refresh_foreground_process(&app, None, false);
                    }
                }
            }
        })
        .expect("failed to spawn context watcher thread");
}

fn snap_window_to_edges(app: &AppHandle, raw_x: i32, raw_y: i32) -> (i32, i32) {
    let Some(win) = app.get_webview_window("main") else {
        return (raw_x, raw_y);
    };
    let Ok(outer_size) = win.outer_size() else {
        return (raw_x, raw_y);
    };
    let w = outer_size.width as i32;
    let h = outer_size.height as i32;
    let cx = raw_x + w / 2;
    let cy = raw_y + h / 2;

    let target_monitor = win.available_monitors().ok().and_then(|monitors| {
        monitors
            .iter()
            .find(|m| {
                let a = m.work_area();
                cx >= a.position.x
                    && cx < a.position.x + a.size.width as i32
                    && cy >= a.position.y
                    && cy < a.position.y + a.size.height as i32
            })
            .cloned()
            .or_else(|| {
                monitors.into_iter().max_by_key(|m| {
                    let a = m.work_area();
                    let ix1 = raw_x.max(a.position.x);
                    let iy1 = raw_y.max(a.position.y);
                    let ix2 = (raw_x + w).min(a.position.x + a.size.width as i32);
                    let iy2 = (raw_y + h).min(a.position.y + a.size.height as i32);
                    ((ix2 - ix1).max(0) as i64) * ((iy2 - iy1).max(0) as i64)
                })
            })
    });

    let Some(m) = target_monitor.or_else(|| win.primary_monitor().ok().flatten()) else {
        return (raw_x, raw_y);
    };

    let area = m.work_area();
    let scale = m.scale_factor();
    let snap_edge = (22.0 * scale) as i32;
    let snap_split = (16.0 * scale) as i32;

    let left = area.position.x;
    let top = area.position.y;
    let right = area.position.x + (area.size.width as i32) - w;
    let bottom = area.position.y + (area.size.height as i32) - h;

    let mid_x = area.position.x + (area.size.width as i32) / 2;
    let center_dock_x = mid_x - w / 2;
    let split_left_x = mid_x - w;
    let split_right_x = mid_x;

    let mut nx = raw_x.clamp(left, right.max(left));
    let mut ny = raw_y.clamp(top, bottom.max(top));
    let mut snapped_edges: Vec<&'static str> = Vec::new();

    if (nx - left).abs() <= snap_edge {
        nx = left;
        snapped_edges.push("left");
    } else if (nx - right).abs() <= snap_edge {
        nx = right;
        snapped_edges.push("right");
    } else if (nx - center_dock_x).abs() <= snap_split {
        nx = center_dock_x;
        snapped_edges.push("center");
    } else if (nx - split_left_x).abs() <= snap_split {
        nx = split_left_x;
        snapped_edges.push("split");
    } else if (nx - split_right_x).abs() <= snap_split {
        nx = split_right_x;
        snapped_edges.push("split");
    }

    if (ny - top).abs() <= snap_edge {
        ny = top;
        snapped_edges.push("top");
    } else if (ny - bottom).abs() <= snap_edge {
        ny = bottom;
        snapped_edges.push("bottom");
    }

    if nx != raw_x || ny != raw_y {
        let st = app.state::<AppState>();
        st.snapping.store(true, Ordering::SeqCst);
        let _ = win.set_position(PhysicalPosition::new(nx, ny));
        st.snapping.store(false, Ordering::SeqCst);
        if !snapped_edges.is_empty() {
            let _ = app.emit("snapped-edges", snapped_edges);
        }
    }

    (nx, ny)
}

fn is_point_inside_any_monitor(app: &AppHandle, x: i32, y: i32) -> bool {
    let Some(win) = app.get_webview_window("main") else {
        return false;
    };
    let Ok(monitors) = win.available_monitors() else {
        return false;
    };
    monitors.iter().any(|m| {
        let a = m.work_area();
        let scale = m.scale_factor().max(1.0);
        let pad_left = (40.0 * scale).round() as i32;
        let pad_right = (80.0 * scale).round() as i32;
        let pad_top = (20.0 * scale).round() as i32;
        let pad_bottom = (40.0 * scale).round() as i32;
        x >= a.position.x - pad_left
            && x <= a.position.x + (a.size.width as i32) - pad_right
            && y >= a.position.y - pad_top
            && y <= a.position.y + (a.size.height as i32) - pad_bottom
    })
}

fn ensure_window_visible_on_screen(app: &AppHandle, focus: bool) {
    let Some(win) = app.get_webview_window("main") else { return };
    if let Ok(pos) = win.outer_position() {
        if !is_point_inside_any_monitor(app, pos.x, pos.y) {
            dock_bottom_right(app);
        }
    }
    let _ = win.show();
    let _ = win.set_always_on_top(true);
    if focus {
        let _ = win.set_focus();
    }
}

fn dock_bottom_right(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    let monitor = win
        .primary_monitor()
        .ok()
        .flatten()
        .or_else(|| win.current_monitor().ok().flatten());
    if let Some(m) = monitor {
        let area = m.work_area();
        let scale = m.scale_factor();
        let outer = win.outer_size().ok();
        let win_w = outer.map(|s| s.width as i32).unwrap_or((STD_W * scale) as i32);
        let win_h = outer.map(|s| s.height as i32).unwrap_or((STD_H * scale) as i32);
        let margin = (20.0 * scale) as i32;
        let x = area.position.x + (area.size.width as i32) - win_w - margin;
        let y = area.position.y + (area.size.height as i32) - win_h - margin;
        let st = app.state::<AppState>();
        st.snapping.store(true, Ordering::SeqCst);
        let _ = win.set_position(PhysicalPosition::new(x, y));
        st.snapping.store(false, Ordering::SeqCst);
    }
    let _ = win.show();
    let _ = win.set_always_on_top(true);
}

fn restore_or_dock_initial_position(app: &AppHandle) {
    let saved = load_layout();
    if let Some(win) = app.get_webview_window("main") {
        // 启动前即按上次形态预置窗口尺寸，配合 visible: false 实现开机零闪跳
        if saved.compact == Some(true) {
            let st = app.state::<AppState>();
            st.snapping.store(true, Ordering::SeqCst);
            let _ = win.set_size(LogicalSize::new(COMPACT_W, COMPACT_H));
            st.snapping.store(false, Ordering::SeqCst);
        }
    }
    if let (Some(x), Some(y)) = (saved.x, saved.y) {
        if is_point_inside_any_monitor(app, x, y) {
            if let Some(win) = app.get_webview_window("main") {
                let st = app.state::<AppState>();
                st.snapping.store(true, Ordering::SeqCst);
                let _ = win.set_position(PhysicalPosition::new(x, y));
                st.snapping.store(false, Ordering::SeqCst);
                let _ = win.show();
                let _ = win.set_always_on_top(true);
                return;
            }
        }
    }
    dock_bottom_right(app);
}

fn center_on_primary(app: &AppHandle) {
    let Some(win) = app.get_webview_window("main") else {
        return;
    };
    if let Ok(Some(m)) = win.primary_monitor() {
        let area = m.work_area();
        let outer = win.outer_size().ok();
        let scale = m.scale_factor();
        let w = outer.map(|s| s.width as i32).unwrap_or((STD_W * scale) as i32);
        let h = outer.map(|s| s.height as i32).unwrap_or((STD_H * scale) as i32);
        let x = area.position.x + ((area.size.width as i32) - w) / 2;
        let y = area.position.y + ((area.size.height as i32) - h) / 2;
        let st = app.state::<AppState>();
        st.snapping.store(true, Ordering::SeqCst);
        let _ = win.set_position(PhysicalPosition::new(x, y));
        st.snapping.store(false, Ordering::SeqCst);
    }
    apply_click_through(app, false);
    app.state::<AppState>()
        .user_hidden
        .store(false, Ordering::SeqCst);
    let _ = win.show();
    let _ = win.set_focus();
}

#[tauri::command]
fn set_click_through(app: AppHandle, enabled: bool) -> Result<(), String> {
    apply_click_through(&app, enabled);
    Ok(())
}

#[tauri::command]
fn set_code_only(app: AppHandle, enabled: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.code_only.store(enabled, Ordering::SeqCst);
    recompute_pulse_allowed(&st);
    save_layout(None, None, enabled, None);
    emit_interaction_status(&app);
    Ok(())
}

#[tauri::command]
fn get_recent_processes(app: AppHandle) -> Vec<String> {
    app.state::<AppState>()
        .recent_processes
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn get_custom_ide_processes(app: AppHandle) -> Vec<String> {
    app.state::<AppState>()
        .custom_ide_processes
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn set_custom_ide_processes(app: AppHandle, processes: Vec<String>) -> Result<Vec<String>, String> {
    let normalized = normalize_process_list(processes);
    let st = app.state::<AppState>();
    if let Ok(mut guard) = st.custom_ide_processes.lock() {
        *guard = normalized.clone();
    }
    save_custom_ide_processes(&normalized);
    refresh_foreground_process(&app, None, true);
    Ok(normalized)
}

/// 同步本进程自身音频活跃态与频谱需求（空气浮层态/静音等按需关停 WASAPI 33Hz 捕获）
#[tauri::command]
fn set_audio_feedback_state(
    app: AppHandle,
    ambience_active: bool,
    key_sound_active: bool,
    spectrum_needed: Option<bool>,
    is_muted: Option<bool>,
    dark_theme: Option<bool>,
    music_state: tauri::State<'_, Arc<MusicState>>,
) -> Result<(), String> {
    music_state
        .self_ambience_active
        .store(ambience_active, Ordering::Relaxed);
    music_state
        .key_sound_active
        .store(key_sound_active, Ordering::Relaxed);
    if let Some(needed) = spectrum_needed {
        music_state
            .spectrum_needed
            .store(needed, Ordering::Relaxed);
    }
    let st = app.state::<AppState>();
    if let Some(dark) = dark_theme {
        st.settings_dark_theme.store(dark, Ordering::Relaxed);
    }
    if let Some(muted) = is_muted {
        if st.is_muted.swap(muted, Ordering::Relaxed) != muted {
            sync_tray_ui(&app);
        }
    }
    Ok(())
}

#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<bool, String> {
    let _ = set_autostart_enabled(enabled);
    let actual = is_autostart_enabled();
    emit_interaction_status(&app);
    Ok(actual)
}

#[tauri::command]
fn hide_to_tray(app: AppHandle) -> Result<(), String> {
    app.state::<AppState>()
        .user_hidden
        .store(true, Ordering::SeqCst);
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
    sync_tray_ui(&app);
    Ok(())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    graceful_exit(&app);
}

#[tauri::command]
fn get_media_info(music_state: tauri::State<'_, Arc<MusicState>>) -> MediaInfoPayload {
    music_state
        .current_media
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default()
}

#[tauri::command]
fn list_media_sessions(music_state: tauri::State<'_, Arc<MusicState>>) -> Vec<MediaSessionSummary> {
    music_state.list_sessions()
}

#[tauri::command]
fn set_preferred_media_session(
    app_id: Option<String>,
    music_state: tauri::State<'_, Arc<MusicState>>,
) -> Result<(), String> {
    music_state.set_preferred_session(app_id);
    Ok(())
}

#[tauri::command]
async fn media_play_pause(music_state: tauri::State<'_, Arc<MusicState>>) -> Result<bool, String> {
    let st = Arc::clone(music_state.inner());
    Ok(tauri::async_runtime::spawn_blocking(move || st.send_control("play_pause"))
        .await
        .unwrap_or(false))
}

#[tauri::command]
async fn media_next(music_state: tauri::State<'_, Arc<MusicState>>) -> Result<bool, String> {
    let st = Arc::clone(music_state.inner());
    Ok(tauri::async_runtime::spawn_blocking(move || st.send_control("next"))
        .await
        .unwrap_or(false))
}

#[tauri::command]
async fn media_prev(music_state: tauri::State<'_, Arc<MusicState>>) -> Result<bool, String> {
    let st = Arc::clone(music_state.inner());
    Ok(tauri::async_runtime::spawn_blocking(move || st.send_control("prev"))
        .await
        .unwrap_or(false))
}

#[tauri::command]
async fn media_seek(
    position_ms: u64,
    music_state: tauri::State<'_, Arc<MusicState>>,
) -> Result<bool, String> {
    let st = Arc::clone(music_state.inner());
    Ok(tauri::async_runtime::spawn_blocking(move || st.seek(position_ms))
        .await
        .unwrap_or(false))
}

#[tauri::command]
async fn search_netease_lyrics(
    query: String,
    title: String,
    artist: String,
    duration_secs: u32,
) -> Result<Vec<NeteaseLyricCandidate>, String> {
    Ok(tauri::async_runtime::spawn_blocking(move || {
        lyrics_net::search_netease_candidates(&query, &title, &artist, duration_secs)
    })
    .await
    .unwrap_or_default())
}

/// 调用 Windows 原生 LCMapStringEx(LCMAP_SIMPLIFIED_CHINESE) 将繁体歌词零依赖实时转为标准简体
#[tauri::command]
fn to_simplified_chinese(text: String) -> String {
    if text.len() > MAX_SIMPLIFY_BYTES {
        return text;
    }
    #[cfg(windows)]
    unsafe {
        let wide: Vec<u16> = text.encode_utf16().collect();
        if wide.is_empty() {
            return text;
        }
        let locale = to_wide_null("zh-CN");
        let needed = LCMapStringEx(
            PCWSTR(locale.as_ptr()),
            LCMAP_SIMPLIFIED_CHINESE,
            &wide,
            None,
            None,
            None,
            None,
        );
        if needed <= 0 {
            return text;
        }
        let mut out = vec![0u16; needed as usize];
        let written = LCMapStringEx(
            PCWSTR(locale.as_ptr()),
            LCMAP_SIMPLIFIED_CHINESE,
            &wide,
            Some(&mut out),
            None,
            None,
            None,
        );
        if written > 0 {
            return String::from_utf16_lossy(&out[..written as usize]);
        }
        text
    }
    #[cfg(not(windows))]
    {
        text
    }
}

#[cfg(windows)]
fn apply_native_titlebar_theme(win: &tauri::WebviewWindow, dark: bool) {
    if let Ok(raw) = win.hwnd() {
        let hwnd = HWND(raw.0 as *mut _);
        unsafe {
            let dark_val: i32 = if dark { 1 } else { 0 };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark_val as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );
            // Win11 Build 22000+ 精确贴合侧栏底色（COLORREF = 0x00BBGGRR）：曜石黑 #141720 / 暖白陶 #ebe8e0
            let caption_color: u32 = if dark { 0x0020_1714 } else { 0x00e0_e8eb };
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                &caption_color as *const u32 as *const _,
                std::mem::size_of::<u32>() as u32,
            );
        }
    }
}

#[cfg(not(windows))]
fn apply_native_titlebar_theme(_win: &tauri::WebviewWindow, _dark: bool) {}

fn open_or_focus_settings_window(app: &AppHandle) -> Result<(), String> {
    let dark = app
        .state::<AppState>()
        .settings_dark_theme
        .load(Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("settings") {
        apply_native_titlebar_theme(&win, dark);
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
        return Ok(());
    }
    // 先以隐藏态创建并同步 Win11 深色标题栏，待 Vue 首帧渲染完成后由 show_settings_window_ready 显窗，实现零白闪启动
    let builder = WebviewWindowBuilder::new(
        app,
        "settings",
        WebviewUrl::App("index.html#settings".into()),
    )
    .title("KeyCombo · 偏好设置")
    .inner_size(560.0, 560.0)
    .min_inner_size(500.0, 460.0)
    .resizable(true)
    .center()
    .decorations(true)
    .skip_taskbar(false)
    .visible(false);
    let win = builder.build().map_err(|e| e.to_string())?;
    apply_native_titlebar_theme(&win, dark);

    // 900ms 兜底显窗，防止极端情况下窗口停留在隐藏态
    let app_fallback = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(900));
        if let Some(w) = app_fallback.get_webview_window("settings") {
            if !w.is_visible().unwrap_or(true) {
                let _ = w.show();
                let _ = w.set_focus();
            }
        }
    });
    Ok(())
}

#[tauri::command]
fn open_settings_window(app: AppHandle) -> Result<(), String> {
    open_or_focus_settings_window(&app)
}

#[tauri::command]
fn sync_settings_window_theme(app: AppHandle, dark: bool) -> Result<(), String> {
    app.state::<AppState>()
        .settings_dark_theme
        .store(dark, Ordering::Relaxed);
    if let Some(win) = app.get_webview_window("settings") {
        apply_native_titlebar_theme(&win, dark);
    }
    Ok(())
}

#[tauri::command]
fn show_settings_window_ready(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        let dark = app
            .state::<AppState>()
            .settings_dark_theme
            .load(Ordering::Relaxed);
        apply_native_titlebar_theme(&win, dark);
        let _ = win.show();
        let _ = win.set_focus();
    }
    Ok(())
}

#[tauri::command]
fn close_settings_window(app: AppHandle) -> Result<(), String> {
    if let Some(win) = app.get_webview_window("settings") {
        let _ = win.close();
    }
    Ok(())
}

#[tauri::command]
fn set_meeting_privacy(app: AppHandle, auto_mute: bool, auto_hide: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.meeting_auto_mute.store(auto_mute, Ordering::SeqCst);
    st.meeting_auto_hide.store(auto_hide, Ordering::SeqCst);
    if !auto_mute && !auto_hide {
        st.mic_in_use.store(false, Ordering::SeqCst);
    }
    save_meeting_privacy(auto_mute, auto_hide);
    sync_main_window_visibility(&app);
    emit_interaction_status(&app);
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct PrefsChangedPayload {
    sender: String,
    stats_changed: bool,
}

#[tauri::command]
fn broadcast_prefs_changed(
    app: AppHandle,
    sender: Option<String>,
    stats_changed: Option<bool>,
) -> Result<(), String> {
    let src = sender.unwrap_or_else(|| "main".to_string());
    let target = if src == "settings" { "main" } else { "settings" };
    // 目标窗口未打开时零 IPC 跳过，彻底消除主窗滚轮调音时的自回环广播风暴
    if app.get_webview_window(target).is_none() {
        return Ok(());
    }
    app.emit_to(
        target,
        "prefs-changed",
        PrefsChangedPayload {
            sender: src,
            stats_changed: stats_changed.unwrap_or(false),
        },
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_proximity_dodge(app: AppHandle, enabled: bool) -> Result<(), String> {
    let st = app.state::<AppState>();
    st.proximity_dodge.store(enabled, Ordering::SeqCst);
    if !enabled && st.cursor_near_widget.swap(false, Ordering::SeqCst) {
        let _ = app.emit("cursor-proximity", false);
    }
    save_proximity_dodge(enabled);
    emit_interaction_status(&app);
    Ok(())
}

#[tauri::command]
fn get_interaction_status(state: tauri::State<'_, AppState>) -> InteractionStatusPayload {
    let mic_muted = state.mic_in_use.load(Ordering::Relaxed)
        && state.meeting_auto_mute.load(Ordering::Relaxed);
    InteractionStatusPayload {
        click_through: state.click_through.load(Ordering::Relaxed),
        alt_override: state.alt_override.load(Ordering::Relaxed),
        code_only: state.code_only.load(Ordering::Relaxed),
        autostart: is_autostart_enabled(),
        fullscreen_paused: state.fullscreen_paused.load(Ordering::Relaxed),
        hotkey_mode: hotkey_mode_name(state.hotkey_mode.load(Ordering::Relaxed)).to_string(),
        proximity_dodge: state.proximity_dodge.load(Ordering::Relaxed),
        meeting_auto_mute: state.meeting_auto_mute.load(Ordering::Relaxed),
        meeting_auto_hide: state.meeting_auto_hide.load(Ordering::Relaxed),
        mic_muted,
        screen_locked: state.screen_locked.load(Ordering::Relaxed),
    }
}

#[tauri::command]
fn set_hotkey_mode(app: AppHandle, mode: String) -> Result<(), String> {
    let value = parse_hotkey_mode(&mode).ok_or_else(|| "Invalid hotkey mode".to_string())?;
    app.state::<AppState>().hotkey_mode.store(value, Ordering::SeqCst);
    save_hotkey_mode(&mode);
    emit_interaction_status(&app);
    emit_action_toast(&app, "全局快捷键设置已更新");
    Ok(())
}

/// 精简收拢至 7 项核心高频动作的原生 Win11 右键菜单（低频偏好全部收进副屏「设置」Tab）
#[tauri::command]
fn show_context_menu(app: AppHandle, compact: bool, ghost: Option<bool>) -> Result<(), String> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(());
    };
    let is_ghost = ghost.unwrap_or(false);
    let st = app.state::<AppState>();
    let locked = st.click_through.load(Ordering::Relaxed);
    let muted = st.is_muted.load(Ordering::Relaxed);
    let mode = hotkey_mode_name(st.hotkey_mode.load(Ordering::Relaxed));
    let shortcut = match mode {
        "ctrl_shift_alt" => "Ctrl+Shift+Alt",
        "off" => "快捷键已关闭",
        _ => "Ctrl+Alt",
    };
    let compact_label = if mode == "off" {
        if compact { "展开标准仪表 (快捷键已关闭)" } else { "折叠灵动胶囊 (快捷键已关闭)" }
    } else if compact {
        "展开标准仪表"
    } else {
        "折叠灵动胶囊"
    };
    let m_panel = MenuItem::with_id(&app, "ctx-panel", "打开 / 收起音乐与数据面板", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_compact = MenuItem::with_id(&app, "ctx-compact", compact_label, true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_ghost = CheckMenuItem::with_id(
        &app,
        "ctx-ghost",
        "空气浮层态 (无底框纯词/微波形)",
        true,
        is_ghost,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let m_scene_deep = MenuItem::with_id(
        &app,
        "ctx-scene-deep_code",
        "深度编码（仅 IDE · 穿透避让）",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let m_scene_music = MenuItem::with_id(
        &app,
        "ctx-scene-music_flow",
        "听歌伴写（歌词胶囊 · 封面取色）",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let m_scene_silent = MenuItem::with_id(
        &app,
        "ctx-scene-silent_log",
        "静默记录（空气浮层 · 静音记录）",
        true,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    let m_scenes = Submenu::with_items(
        &app,
        "快速切换场景",
        true,
        &[&m_scene_deep, &m_scene_music, &m_scene_silent],
    )
    .map_err(|e| e.to_string())?;
    let m_sound = MenuItem::with_id(&app, "ctx-sound", "切换下一个敲键音色", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let mute_label = if mode == "off" {
        "静音敲键声".to_string()
    } else {
        format!("静音敲键声 ({shortcut}+M)")
    };
    let m_mute = CheckMenuItem::with_id(&app, "ctx-mute", mute_label, true, muted, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_lock = CheckMenuItem::with_id(
        &app,
        "ctx-lock",
        "锁定鼠标穿透 (Ctrl+Alt+L)",
        true,
        locked,
        None::<&str>,
    )
    .map_err(|e| e.to_string())?;
    if mode != "off" {
        let _ = m_compact.set_text(format!("{} ({shortcut}+P)", if compact { "展开标准仪表" } else { "折叠灵动胶囊" }));
    }
    let lock_label = if mode == "off" {
        format!("锁定鼠标穿透 ({shortcut})")
    } else {
        format!("锁定鼠标穿透 ({shortcut}+L)")
    };
    let _ = m_lock.set_text(lock_label);
    let m_settings = MenuItem::with_id(&app, "ctx-settings", "打开偏好设置…", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_dock = MenuItem::with_id(&app, "ctx-dock", "移回主屏右下角", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_hide = MenuItem::with_id(&app, "ctx-hide", "隐藏到系统托盘", true, None::<&str>)
        .map_err(|e| e.to_string())?;
    let m_quit = MenuItem::with_id(&app, "ctx-quit", "退出 KeyCombo", true, None::<&str>)
        .map_err(|e| e.to_string())?;

    let sep1 = tauri::menu::PredefinedMenuItem::separator(&app).map_err(|e| e.to_string())?;
    let sep2 = tauri::menu::PredefinedMenuItem::separator(&app).map_err(|e| e.to_string())?;

    let menu = Menu::with_items(
        &app,
        &[
            &m_panel,
            &m_compact,
            &m_ghost,
            &m_scenes,
            &sep1,
            &m_sound,
            &m_mute,
            &m_lock,
            &m_settings,
            &m_dock,
            &sep2,
            &m_hide,
            &m_quit,
        ],
    )
    .map_err(|e| e.to_string())?;

    win.popup_menu(&menu).map_err(|e| e.to_string())?;
    Ok(())
}

#[tauri::command]
fn set_hud_layout(
    app: AppHandle,
    compact: bool,
    show_stats: bool,
    dpr: Option<f64>,
    ghost: Option<bool>,
) -> Result<(), String> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(());
    };

    let is_ghost = ghost.unwrap_or(false);
    let (target_w, target_h) = if is_ghost {
        (GHOST_W, GHOST_H)
    } else if compact {
        (COMPACT_W, COMPACT_H)
    } else if show_stats {
        (STD_W, PANEL_H)
    } else {
        (STD_W, STD_H)
    };

    let old_pos = win.outer_position().ok();
    let old_size = win.outer_size().ok();
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| win.primary_monitor().ok().flatten());

    let st = app.state::<AppState>();
    let was_drawer_open = st.drawer_open.swap(show_stats, Ordering::SeqCst);
    st.snapping.store(true, Ordering::SeqCst);
    // 按 WebView2 真实 devicePixelRatio 计算物理尺寸，彻底解决 Windows 异构多屏 DPI / 文本缩放导致的底边裁切
    if let Some(scale) = dpr.filter(|s| s.is_finite() && *s >= 0.75 && *s <= 4.0) {
        let pw = (target_w * scale).ceil() as u32;
        let ph = (target_h * scale).ceil() as u32;
        win.set_size(PhysicalSize::new(pw, ph))
            .map_err(|e| e.to_string())?;
    } else {
        win.set_size(LogicalSize::new(target_w, target_h))
            .map_err(|e| e.to_string())?;
    }

    if let (Some(pos), Some(o_sz), Some(m), Ok(n_sz)) = (old_pos, old_size, monitor, win.outer_size())
    {
        let area = m.work_area();
        let center_x = pos.x + (o_sz.width as i32) / 2;
        let center_y = pos.y + (o_sz.height as i32) / 2;
        let area_mid_x = area.position.x + (area.size.width as i32) / 2;
        let area_mid_y = area.position.y + (area.size.height as i32) / 2;

        // 展开抽屉时锁定锚定边方向，收起时严格按同一锚定边复位，彻底消除小屏/高 DPI 下反复开关抽屉导致窗口上漂
        let (anchor_right, anchor_bottom) = if !was_drawer_open && show_stats {
            let right = center_x > area_mid_x;
            let bottom = center_y > area_mid_y;
            st.drawer_anchor_right.store(right, Ordering::Relaxed);
            st.drawer_anchor_bottom.store(bottom, Ordering::Relaxed);
            (right, bottom)
        } else if was_drawer_open && !show_stats {
            (
                st.drawer_anchor_right.load(Ordering::Relaxed),
                st.drawer_anchor_bottom.load(Ordering::Relaxed),
            )
        } else {
            (center_x > area_mid_x, center_y > area_mid_y)
        };

        let (nx, ny) = compute_resized_window_position(
            (pos.x, pos.y),
            (o_sz.width as i32, o_sz.height as i32),
            (n_sz.width as i32, n_sz.height as i32),
            RectI32 {
                x: area.position.x,
                y: area.position.y,
                w: area.size.width as i32,
                h: area.size.height as i32,
            },
            anchor_right,
            anchor_bottom,
        );

        let _ = win.set_position(PhysicalPosition::new(nx, ny));
        save_layout(
            if show_stats { None } else { Some(nx) },
            if show_stats { None } else { Some(ny) },
            st.code_only.load(Ordering::Relaxed),
            Some(compact),
        );
    } else {
        save_layout(None, None, st.code_only.load(Ordering::Relaxed), Some(compact));
    }
    st.snapping.store(false, Ordering::SeqCst);
    update_cached_window_rect(&app);
    Ok(())
}

#[derive(Clone, Copy, Debug)]
struct MonitorSnapBox {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    scale: f64,
}

#[derive(Default, Debug)]
struct LiveSnapState {
    snapped_x: Option<(i32, &'static str, i32)>,
    snapped_y: Option<(i32, &'static str, i32)>,
}

fn find_target_monitor_box(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    monitors: &[MonitorSnapBox],
) -> Option<MonitorSnapBox> {
    if monitors.is_empty() {
        return None;
    }
    let cx = x + w / 2;
    let cy = y + h / 2;
    monitors
        .iter()
        .copied()
        .find(|m| cx >= m.left && cx < m.right && cy >= m.top && cy < m.bottom)
        .or_else(|| {
            monitors.iter().copied().max_by_key(|m| {
                let ix1 = x.max(m.left);
                let iy1 = y.max(m.top);
                let ix2 = (x + w).min(m.right);
                let iy2 = (y + h).min(m.bottom);
                ((ix2 - ix1).max(0) as i64) * ((iy2 - iy1).max(0) as i64)
            })
        })
        .or_else(|| monitors.first().copied())
}

/// 拖拽中实时轻磁吸（带滞回防抖：靠近 14px 吸附、拉出 22px 顺滑挣脱；按住 Shift 临时禁用自由停放）
fn compute_live_drag_snap(
    raw_x: i32,
    raw_y: i32,
    w: i32,
    h: i32,
    monitors: &[MonitorSnapBox],
    disable_snap: bool,
    state: &mut LiveSnapState,
) -> (i32, i32, Vec<&'static str>) {
    if disable_snap || monitors.is_empty() {
        state.snapped_x = None;
        state.snapped_y = None;
        return (raw_x, raw_y, Vec::new());
    }
    let Some(m) = find_target_monitor_box(raw_x, raw_y, w, h, monitors) else {
        return (raw_x, raw_y, Vec::new());
    };

    let scale = m.scale.max(1.0);
    let edge_enter = (14.0 * scale).round() as i32;
    let edge_exit = (22.0 * scale).round() as i32;
    let guide_enter = (9.0 * scale).round() as i32;
    let guide_exit = (15.0 * scale).round() as i32;

    let left = m.left;
    let right = (m.right - w).max(m.left);
    let top = m.top;
    let bottom = (m.bottom - h).max(m.top);
    let mid_x = m.left + (m.right - m.left) / 2;
    let center_x = mid_x - w / 2;
    let split_left_x = mid_x - w;
    let split_right_x = mid_x;

    let mut newly_snapped: Vec<&'static str> = Vec::new();

    // X 轴磁吸滞回
    let nx = if let Some((sx, _edge, exit)) = state.snapped_x {
        if (raw_x - sx).abs() <= exit {
            sx
        } else {
            state.snapped_x = None;
            raw_x
        }
    } else {
        raw_x
    };
    let nx = if state.snapped_x.is_none() {
        let candidates_x = [
            (left, "left", edge_enter, edge_exit),
            (right, "right", edge_enter, edge_exit),
            (center_x, "center", guide_enter, guide_exit),
            (split_left_x, "split", guide_enter, guide_exit),
            (split_right_x, "split", guide_enter, guide_exit),
        ];
        if let Some((cand, edge, _enter, exit)) = candidates_x
            .into_iter()
            .filter(|(c, _, enter, _)| (raw_x - *c).abs() <= *enter)
            .min_by_key(|(c, _, _, _)| (raw_x - *c).abs())
        {
            state.snapped_x = Some((cand, edge, exit));
            newly_snapped.push(edge);
            cand
        } else {
            nx
        }
    } else {
        nx
    };

    // Y 轴磁吸滞回
    let ny = if let Some((sy, _edge, exit)) = state.snapped_y {
        if (raw_y - sy).abs() <= exit {
            sy
        } else {
            state.snapped_y = None;
            raw_y
        }
    } else {
        raw_y
    };
    let ny = if state.snapped_y.is_none() {
        let candidates_y = [
            (top, "top", edge_enter, edge_exit),
            (bottom, "bottom", edge_enter, edge_exit),
        ];
        if let Some((cand, edge, _enter, exit)) = candidates_y
            .into_iter()
            .filter(|(c, _, enter, _)| (raw_y - *c).abs() <= *enter)
            .min_by_key(|(c, _, _, _)| (raw_y - *c).abs())
        {
            state.snapped_y = Some((cand, edge, exit));
            newly_snapped.push(edge);
            cand
        } else {
            ny
        }
    } else {
        ny
    };

    (nx, ny, newly_snapped)
}

fn clamp_to_target_monitor(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    monitors: &[MonitorSnapBox],
) -> (i32, i32) {
    let Some(m) = find_target_monitor_box(x, y, w, h, monitors) else {
        return (x, y);
    };
    let max_x = (m.right - w).max(m.left);
    let max_y = (m.bottom - h).max(m.top);
    (x.clamp(m.left, max_x), y.clamp(m.top, max_y))
}

#[cfg(windows)]
struct HighResWaiter {
    timer: Option<HANDLE>,
}

#[cfg(windows)]
impl HighResWaiter {
    fn new() -> Self {
        // SYNCHRONIZE (0x00100000) | TIMER_MODIFY_STATE (0x0002)
        const ACCESS: u32 = 0x0010_0002;
        let timer = unsafe {
            CreateWaitableTimerExW(
                None,
                PCWSTR::null(),
                CREATE_WAITABLE_TIMER_HIGH_RESOLUTION,
                ACCESS,
            )
            .ok()
        };
        Self { timer }
    }

    fn wait_ms(&self, ms: u32) {
        if let Some(h) = self.timer {
            let due_time: i64 = -(ms as i64) * 10_000; // 100ns 单位相对时间
            let ok = unsafe { SetWaitableTimer(h, &due_time, 0, None, None, false).is_ok() };
            if ok {
                unsafe {
                    let _ = WaitForSingleObject(h, ms.saturating_add(12));
                }
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(ms as u64));
    }
}

#[cfg(windows)]
impl Drop for HighResWaiter {
    fn drop(&mut self) {
        if let Some(h) = self.timer.take() {
            unsafe {
                let _ = CloseHandle(h);
            }
        }
    }
}

#[tauri::command]
fn get_signal_status(signal_state: tauri::State<'_, Arc<SignalState>>) -> SignalStatusPayload {
    signal::get_signal_status_snapshot(&signal_state)
}

#[tauri::command]
fn install_agent_hook(
    signal_state: tauri::State<'_, Arc<SignalState>>,
    tool_id: String,
) -> Result<SignalStatusPayload, String> {
    signal::set_agent_hook_installed(&signal_state, &tool_id, true)
}

#[tauri::command]
fn uninstall_agent_hook(
    signal_state: tauri::State<'_, Arc<SignalState>>,
    tool_id: String,
) -> Result<SignalStatusPayload, String> {
    signal::set_agent_hook_installed(&signal_state, &tool_id, false)
}

#[tauri::command]
fn emit_test_signal(
    app: AppHandle,
    signal_state: tauri::State<'_, Arc<SignalState>>,
    source: String,
    state: String,
    label: Option<String>,
    session: Option<String>,
) -> Vec<AgentSignalChannel> {
    signal::apply_signal_with_session(
        &app,
        &signal_state,
        &source,
        session.as_deref(),
        &state,
        label.as_deref(),
    )
}

#[tauri::command]
fn dismiss_agent_signal(
    app: AppHandle,
    signal_state: tauri::State<'_, Arc<SignalState>>,
    source: Option<String>,
) -> Vec<AgentSignalChannel> {
    signal::dismiss_signal(&app, &signal_state, source.as_deref())
}

#[tauri::command]
fn focus_agent_signal(
    app: AppHandle,
    signal_state: tauri::State<'_, Arc<SignalState>>,
    channel_id: String,
) -> bool {
    let (focused, _) = signal::focus_agent_signal_channel(&app, &signal_state, &channel_id);
    focused
}

/// 原生高帧率无模态拖拽引擎：
/// - 彻底摆脱 Win32 WM_NCLBUTTONDOWN 模态循环与 IPC 起手卡顿
/// - 4ms 高精度定时器紧贴 120Hz/165Hz/240Hz 显示器刷新，0 死区跟手
/// - 拖动中实时磁吸阻尼（按住 Shift 临时关闭自由停放），松手即落位无 200ms 延迟跳变
/// - 穿透态 Alt 拖拽期间防半路脱手；跨 DPI 屏自动延迟尺寸校正至松手后
#[tauri::command]
fn begin_hud_drag(app: AppHandle, offset_dx: i32, offset_dy: i32) -> Result<bool, String> {
    let Some(win) = app.get_webview_window("main") else {
        return Ok(false);
    };

    #[cfg(not(windows))]
    {
        let _ = (offset_dx, offset_dy);
        win.start_dragging().map_err(|e| e.to_string())?;
        return Ok(true);
    }

    #[cfg(windows)]
    {
        if !is_left_mouse_down() {
            return Ok(false);
        }

        let raw_hwnd = win.hwnd().map_err(|e| e.to_string())?.0 as isize;
        let hwnd = HWND(raw_hwnd as *mut _);

        let mut cur = POINT::default();
        let mut rect = RECT::default();
        let ok = unsafe { GetCursorPos(&mut cur).is_ok() && GetWindowRect(hwnd, &mut rect).is_ok() };
        if !ok {
            return Ok(false);
        }

        let dx = offset_dx.clamp(-32, 32);
        let dy = offset_dy.clamp(-32, 32);
        // 回溯到 pointerdown 初始按压点，让 3px 起手阈值瞬间零跳变无缝衔接
        let anchor_x = (cur.x - dx) - rect.left;
        let anchor_y = (cur.y - dy) - rect.top;
        let init_w = (rect.right - rect.left).max(1);
        let init_h = (rect.bottom - rect.top).max(1);

        let monitors: Vec<MonitorSnapBox> = win
            .available_monitors()
            .unwrap_or_default()
            .into_iter()
            .map(|m| {
                let a = m.work_area();
                MonitorSnapBox {
                    left: a.position.x,
                    top: a.position.y,
                    right: a.position.x + a.size.width as i32,
                    bottom: a.position.y + a.size.height as i32,
                    scale: m.scale_factor(),
                }
            })
            .collect();

        let st = app.state::<AppState>();
        let my_seq = st.drag_seq.fetch_add(1, Ordering::SeqCst).wrapping_add(1);
        st.is_dragging.store(true, Ordering::SeqCst);
        st.snapping.store(true, Ordering::SeqCst);
        st.has_pending_move.store(false, Ordering::SeqCst);
        st.pending_dpi_sync.store(false, Ordering::SeqCst);
        st.cached_win_x.store(rect.left, Ordering::Relaxed);
        st.cached_win_y.store(rect.top, Ordering::Relaxed);
        st.cached_win_w.store(init_w, Ordering::Relaxed);
        st.cached_win_h.store(init_h, Ordering::Relaxed);

        let _ = app.emit_to("main", "hud-drag-state", true);

        let app_clone = app.clone();
        std::thread::Builder::new()
            .name("key-combo-drag".into())
            .spawn(move || {
                let hwnd = HWND(raw_hwnd as *mut _);
                let waiter = HighResWaiter::new();
                let mut snap_state = LiveSnapState::default();
                let mut last_x = rect.left;
                let mut last_y = rect.top;

                loop {
                    let st = app_clone.state::<AppState>();
                    if st.drag_seq.load(Ordering::Relaxed) != my_seq || !is_left_mouse_down() {
                        break;
                    }

                    let mut pt = POINT::default();
                    if unsafe { GetCursorPos(&mut pt).is_ok() } {
                        let w = st.cached_win_w.load(Ordering::Relaxed).max(1);
                        let h = st.cached_win_h.load(Ordering::Relaxed).max(1);
                        let raw_x = pt.x - anchor_x;
                        let raw_y = pt.y - anchor_y;
                        let shift_held = is_shift_physically_down();

                        let (nx, ny, newly_snapped) = compute_live_drag_snap(
                            raw_x,
                            raw_y,
                            w,
                            h,
                            &monitors,
                            shift_held,
                            &mut snap_state,
                        );

                        if nx != last_x || ny != last_y {
                            unsafe {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND(std::ptr::null_mut()),
                                    nx,
                                    ny,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                                );
                            }
                            last_x = nx;
                            last_y = ny;
                            st.cached_win_x.store(nx, Ordering::Relaxed);
                            st.cached_win_y.store(ny, Ordering::Relaxed);
                        }

                        if !newly_snapped.is_empty() {
                            let _ = app_clone.emit_to("main", "snapped-edges", newly_snapped);
                        }
                    }

                    waiter.wait_ms(4);
                }

                // 若已被新一轮拖拽接管，直接让出收尾权
                let st = app_clone.state::<AppState>();
                if st.drag_seq.load(Ordering::Relaxed) != my_seq {
                    return;
                }

                // 松手时仅在超出工作区边界时做 60ms 丝滑 ease-out 归位，屏内落位零跳变
                let w = st.cached_win_w.load(Ordering::Relaxed).max(1);
                let h = st.cached_win_h.load(Ordering::Relaxed).max(1);
                let (cx, cy) = clamp_to_target_monitor(last_x, last_y, w, h, &monitors);
                if cx != last_x || cy != last_y {
                    let dist = (cx - last_x).abs().max((cy - last_y).abs());
                    if dist > 2 {
                        let start_x = last_x;
                        let start_y = last_y;
                        let steps = 8;
                        for step in 1..=steps {
                            let t = step as f64 / steps as f64;
                            let ease = 1.0 - (1.0 - t).powi(3);
                            let ix = start_x + ((cx - start_x) as f64 * ease).round() as i32;
                            let iy = start_y + ((cy - start_y) as f64 * ease).round() as i32;
                            unsafe {
                                let _ = SetWindowPos(
                                    hwnd,
                                    HWND(std::ptr::null_mut()),
                                    ix,
                                    iy,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                                );
                            }
                            waiter.wait_ms(7);
                        }
                    } else {
                        unsafe {
                            let _ = SetWindowPos(
                                hwnd,
                                HWND(std::ptr::null_mut()),
                                cx,
                                cy,
                                0,
                                0,
                                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                            );
                        }
                    }
                    last_x = cx;
                    last_y = cy;
                }

                st.cached_win_x.store(last_x, Ordering::Relaxed);
                st.cached_win_y.store(last_y, Ordering::Relaxed);

                // 立即刷新抽屉锚定边并持久化位置（告别松手后 200ms 延迟）
                let mut saved_y = last_y;
                if st.drawer_open.load(Ordering::Relaxed) {
                    if let Some(m) = find_target_monitor_box(last_x, last_y, w, h, &monitors) {
                        let area_mid_x = m.left + (m.right - m.left) / 2;
                        let area_mid_y = m.top + (m.bottom - m.top) / 2;
                        let anchor_right = last_x + w / 2 > area_mid_x;
                        let anchor_bottom = last_y + h / 2 > area_mid_y;
                        st.drawer_anchor_right.store(anchor_right, Ordering::Relaxed);
                        st.drawer_anchor_bottom.store(anchor_bottom, Ordering::Relaxed);
                        if anchor_bottom {
                            let collapsed_h = (STD_H * m.scale).round() as i32;
                            saved_y = (last_y + ((PANEL_H - STD_H) * m.scale).round() as i32)
                                .clamp(m.top, (m.bottom - collapsed_h).max(m.top));
                        }
                    }
                }
                save_layout(
                    Some(last_x),
                    Some(saved_y),
                    st.code_only.load(Ordering::Relaxed),
                    None,
                );

                st.is_dragging.store(false, Ordering::SeqCst);
                st.snapping.store(false, Ordering::SeqCst);
                st.has_pending_move.store(false, Ordering::SeqCst);

                // 穿透态 Alt 防脱手收尾：若拖动中途已松开 Alt，此刻鼠标落定后再安全恢复穿透
                if st.click_through.load(Ordering::Relaxed)
                    && st.alt_override.load(Ordering::Relaxed)
                    && !is_alt_physically_down()
                {
                    st.alt_override.store(false, Ordering::SeqCst);
                    sync_window_ignore_cursor(&app_clone);
                }

                let _ = app_clone.emit_to("main", "hud-drag-state", false);

                if st.pending_dpi_sync.swap(false, Ordering::SeqCst) {
                    let _ = app_clone.emit_to("main", "dpi-changed", ());
                }
            })
            .map_err(|e| e.to_string())?;

        Ok(true)
    }
}

pub fn run() {
    #[cfg(windows)]
    let _single_instance = match acquire_single_instance() {
        Some(guard) => guard,
        None => return,
    };

    let saved = load_layout();
    let initial_code_only = saved.code_only.unwrap_or(false);
    let initial_click_through = saved.click_through.unwrap_or(false);
    let initial_hotkey_mode = saved.hotkey_mode.as_deref().and_then(parse_hotkey_mode).unwrap_or(0);
    let initial_proximity_dodge = saved.proximity_dodge.unwrap_or(true);
    let initial_meeting_auto_mute = saved.meeting_auto_mute.unwrap_or(true);
    let initial_meeting_auto_hide = saved.meeting_auto_hide.unwrap_or(false);
    let initial_custom_ides = normalize_process_list(saved.custom_ide_processes.unwrap_or_default());

    let app_state = AppState {
        click_through: Arc::new(AtomicBool::new(initial_click_through)),
        alt_override: Arc::new(AtomicBool::new(false)),
        alt_hold_seq: Arc::new(AtomicU64::new(0)),
        alt_chord_used: Arc::new(AtomicBool::new(false)),
        user_hidden: Arc::new(AtomicBool::new(false)),
        code_only: Arc::new(AtomicBool::new(initial_code_only)),
        fullscreen_paused: Arc::new(AtomicBool::new(false)),
        screen_locked: Arc::new(AtomicBool::new(false)),
        meeting_auto_mute: Arc::new(AtomicBool::new(initial_meeting_auto_mute)),
        meeting_auto_hide: Arc::new(AtomicBool::new(initial_meeting_auto_hide)),
        mic_in_use: Arc::new(AtomicBool::new(false)),
        is_muted: Arc::new(AtomicBool::new(false)),
        settings_dark_theme: Arc::new(AtomicBool::new(true)),
        pulse_allowed: Arc::new(AtomicBool::new(true)),
        foreground_cat: Arc::new(AtomicU8::new(CAT_OTHER)),
        snapping: Arc::new(AtomicBool::new(false)),
        is_dragging: Arc::new(AtomicBool::new(false)),
        drag_seq: Arc::new(AtomicU64::new(0)),
        pending_dpi_sync: Arc::new(AtomicBool::new(false)),
        last_move_ms: Arc::new(AtomicU64::new(0)),
        pending_x: Arc::new(AtomicI32::new(0)),
        pending_y: Arc::new(AtomicI32::new(0)),
        has_pending_move: Arc::new(AtomicBool::new(false)),
        drawer_open: Arc::new(AtomicBool::new(false)),
        drawer_anchor_bottom: Arc::new(AtomicBool::new(true)),
        drawer_anchor_right: Arc::new(AtomicBool::new(true)),
        hotkey_mode: Arc::new(AtomicU8::new(initial_hotkey_mode)),
        proximity_dodge: Arc::new(AtomicBool::new(initial_proximity_dodge)),
        cursor_near_widget: Arc::new(AtomicBool::new(false)),
        cached_win_x: Arc::new(AtomicI32::new(0)),
        cached_win_y: Arc::new(AtomicI32::new(0)),
        cached_win_w: Arc::new(AtomicI32::new(0)),
        cached_win_h: Arc::new(AtomicI32::new(0)),
        #[cfg(windows)]
        last_fg_hwnd: Arc::new(AtomicIsize::new(0)),
        custom_ide_processes: Mutex::new(initial_custom_ides),
        recent_processes: Mutex::new(Vec::new()),
        tray_menus: Mutex::new(None),
    };

    let music_state = Arc::new(MusicState::default());
    let music_for_setup = Arc::clone(&music_state);
    let signal_state = Arc::new(SignalState::default());
    let signal_for_setup = Arc::clone(&signal_state);

    tauri::Builder::default()
        .manage(app_state)
        .manage(music_state)
        .manage(signal_state)
        .invoke_handler(tauri::generate_handler![
            set_click_through,
            set_code_only,
            set_autostart,
            set_audio_feedback_state,
            get_interaction_status,
            set_hotkey_mode,
            set_proximity_dodge,
            set_meeting_privacy,
            open_settings_window,
            sync_settings_window_theme,
            show_settings_window_ready,
            close_settings_window,
            broadcast_prefs_changed,
            get_recent_processes,
            get_custom_ide_processes,
            set_custom_ide_processes,
            get_media_info,
            list_media_sessions,
            set_preferred_media_session,
            media_play_pause,
            media_next,
            media_prev,
            media_seek,
            search_netease_lyrics,
            to_simplified_chinese,
            get_signal_status,
            install_agent_hook,
            uninstall_agent_hook,
            emit_test_signal,
            dismiss_agent_signal,
            focus_agent_signal,
            set_hud_layout,
            begin_hud_drag,
            hide_to_tray,
            quit_app,
            show_context_menu
        ])
        .on_menu_event(|app, event| {
            let st = app.state::<AppState>();
            match event.id.as_ref() {
                "ctx-panel" => {
                    let _ = app.emit("ctx-toggle-stats", ());
                }
                "ctx-compact" => {
                    let _ = app.emit("ctx-toggle-compact", ());
                }
                "ctx-ghost" => {
                    let _ = app.emit("ctx-toggle-ghost", ());
                }
                "ctx-scene-deep_code" => {
                    let _ = app.emit_to("main", "ctx-apply-scene", "deep_code");
                }
                "ctx-scene-music_flow" => {
                    let _ = app.emit_to("main", "ctx-apply-scene", "music_flow");
                }
                "ctx-scene-silent_log" => {
                    let _ = app.emit_to("main", "ctx-apply-scene", "silent_log");
                }
                "ctx-sound" => {
                    let _ = app.emit("ctx-cycle-sound", ());
                }
                "ctx-mute" => {
                    let _ = app.emit("toggle-mute", ());
                }
                "ctx-settings" => {
                    let _ = open_or_focus_settings_window(app);
                }
                "ctx-lock" => toggle_click_through_state(app),
                "ctx-dock" => {
                    st.user_hidden.store(false, Ordering::SeqCst);
                    dock_bottom_right(app);
                    sync_tray_ui(app);
                    emit_action_toast(app, "已贴靠主屏右下角");
                }
                "ctx-hide" => {
                    st.user_hidden.store(true, Ordering::SeqCst);
                    if let Some(w) = app.get_webview_window("main") {
                        let _ = w.hide();
                    }
                    sync_tray_ui(app);
                }
                "ctx-quit" => {
                    graceful_exit(app);
                }
                _ => {}
            }
        })
        .setup(move |app| {
            restore_or_dock_initial_position(app.handle());
            if initial_click_through {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = win.set_ignore_cursor_events(true);
                }
            }
            update_cached_window_rect(app.handle());
            refresh_foreground_process(app.handle(), None, true);
            spawn_global_keyboard_hook(app.handle().clone());
            spawn_context_and_snap_watcher(app.handle().clone());
            music::spawn_media_poller(app.handle().clone(), Arc::clone(&music_for_setup));
            music::spawn_wasapi_spectrum(app.handle().clone(), Arc::clone(&music_for_setup));
            signal::spawn_signal_server(app.handle().clone(), Arc::clone(&signal_for_setup));

            // 全部开关项统一采用原生勾选 CheckMenuItem，并与主界面实时双向同步，打开菜单一眼可知当前选中状态
            let toggle_show = CheckMenuItem::with_id(
                app,
                "tray-show",
                "显示桌面挂件",
                true,
                true,
                None::<&str>,
            )?;
            let toggle_panel =
                MenuItem::with_id(app, "tray-panel", "打开 / 收起音乐与数据面板", true, None::<&str>)?;
            let tray_scene_deep = MenuItem::with_id(
                app,
                "tray-scene-deep_code",
                "深度编码（仅 IDE · 穿透避让）",
                true,
                None::<&str>,
            )?;
            let tray_scene_music = MenuItem::with_id(
                app,
                "tray-scene-music_flow",
                "听歌伴写（歌词胶囊 · 封面取色）",
                true,
                None::<&str>,
            )?;
            let tray_scene_silent = MenuItem::with_id(
                app,
                "tray-scene-silent_log",
                "静默记录（空气浮层 · 静音记录）",
                true,
                None::<&str>,
            )?;
            let tray_scenes = Submenu::with_items(
                app,
                "快速切换场景",
                true,
                &[&tray_scene_deep, &tray_scene_music, &tray_scene_silent],
            )?;
            let open_settings =
                MenuItem::with_id(app, "tray-settings", "打开偏好设置…", true, None::<&str>)?;
            let toggle_mute = CheckMenuItem::with_id(
                app,
                "tray-mute",
                "静音敲键声 (Ctrl+Alt+M)",
                true,
                false,
                None::<&str>,
            )?;
            let toggle_lock = CheckMenuItem::with_id(
                app,
                "tray-lock",
                "锁定鼠标穿透 (Ctrl+Alt+L)",
                true,
                initial_click_through,
                None::<&str>,
            )?;
            let code_only_item = CheckMenuItem::with_id(
                app,
                "tray-code-only",
                "仅在编程软件内生效",
                true,
                initial_code_only,
                None::<&str>,
            )?;
            let autostart_item = CheckMenuItem::with_id(
                app,
                "tray-autostart",
                "开机自动启动",
                true,
                is_autostart_enabled(),
                None::<&str>,
            )?;
            let center_pos =
                MenuItem::with_id(app, "tray-center", "移到屏幕正中并解锁", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "tray-quit", "退出 KeyCombo", true, None::<&str>)?;

            let sep1 = tauri::menu::PredefinedMenuItem::separator(app)?;
            let sep2 = tauri::menu::PredefinedMenuItem::separator(app)?;

            let menu = Menu::with_items(
                app,
                &[
                    &toggle_show,
                    &toggle_panel,
                    &tray_scenes,
                    &open_settings,
                    &sep1,
                    &toggle_mute,
                    &toggle_lock,
                    &code_only_item,
                    &autostart_item,
                    &sep2,
                    &center_pos,
                    &quit,
                ],
            )?;

            if let Ok(mut guard) = app.state::<AppState>().tray_menus.lock() {
                *guard = Some(TrayMenuHandles {
                    show_item: toggle_show.clone(),
                    mute_item: toggle_mute.clone(),
                    lock_item: toggle_lock.clone(),
                    code_only_item: code_only_item.clone(),
                    autostart_item: autostart_item.clone(),
                });
            }

            let mut tray = TrayIconBuilder::with_id("key-combo-tray")
                .tooltip(format!("KeyCombo v{APP_VERSION} · 正常显示"))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(move |app, event| match event.id.as_ref() {
                    "tray-show" => {
                        let st = app.state::<AppState>();
                        if let Some(w) = app.get_webview_window("main") {
                            if w.is_visible().unwrap_or(true) {
                                st.user_hidden.store(true, Ordering::SeqCst);
                                let _ = w.hide();
                                sync_tray_ui(app);
                            } else {
                                st.user_hidden.store(false, Ordering::SeqCst);
                                ensure_window_visible_on_screen(app, true);
                                sync_tray_ui(app);
                                emit_action_toast(app, "桌面挂件已显示");
                            }
                        }
                    }
                    "tray-panel" => {
                        // 从托盘显式展开控台面板时自动解锁穿透，确保面板内按钮立即可点
                        apply_click_through(app, false);
                        app.state::<AppState>()
                            .user_hidden
                            .store(false, Ordering::SeqCst);
                        ensure_window_visible_on_screen(app, true);
                        sync_tray_ui(app);
                        let _ = app.emit("ctx-toggle-stats", ());
                    }
                    "tray-scene-deep_code" => {
                        let _ = app.emit_to("main", "ctx-apply-scene", "deep_code");
                    }
                    "tray-scene-music_flow" => {
                        let _ = app.emit_to("main", "ctx-apply-scene", "music_flow");
                    }
                    "tray-scene-silent_log" => {
                        let _ = app.emit_to("main", "ctx-apply-scene", "silent_log");
                    }
                    "tray-settings" => {
                        let _ = open_or_focus_settings_window(app);
                    }
                    "tray-mute" => {
                        let _ = app.emit("toggle-mute", ());
                    }
                    "tray-lock" => toggle_click_through_state(app),
                    "tray-code-only" => {
                        let st = app.state::<AppState>();
                        let next = !st.code_only.load(Ordering::SeqCst);
                        st.code_only.store(next, Ordering::SeqCst);
                        recompute_pulse_allowed(&st);
                        save_layout(None, None, next, None);
                        emit_interaction_status(app);
                        emit_action_toast(
                            app,
                            if next {
                                "仅编程软件生效 · 已开启"
                            } else {
                                "仅编程软件生效 · 已关闭"
                            },
                        );
                    }
                    "tray-autostart" => {
                        let next = !is_autostart_enabled();
                        let _ = set_autostart_enabled(next);
                        let actual = is_autostart_enabled();
                        emit_interaction_status(app);
                        emit_action_toast(
                            app,
                            if actual {
                                "开机自动启动 · 已开启"
                            } else {
                                "开机自动启动 · 已关闭"
                            },
                        );
                    }
                    "tray-center" => {
                        center_on_primary(app);
                        sync_tray_ui(app);
                        emit_action_toast(app, "已移回屏幕正中并解锁");
                    }
                    "tray-quit" => {
                        graceful_exit(app);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::DoubleClick {
                        button: MouseButton::Left,
                        ..
                    } = event
                    {
                        apply_click_through(tray.app_handle(), false);
                        tray.app_handle()
                            .state::<AppState>()
                            .user_hidden
                            .store(false, Ordering::SeqCst);
                        ensure_window_visible_on_screen(tray.app_handle(), true);
                        sync_tray_ui(tray.app_handle());
                        emit_action_toast(tray.app_handle(), "已唤出并解锁穿透");
                    } else if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        tray.app_handle()
                            .state::<AppState>()
                            .user_hidden
                            .store(false, Ordering::SeqCst);
                        ensure_window_visible_on_screen(tray.app_handle(), false);
                        sync_tray_ui(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon().cloned() {
                tray = tray.icon(icon);
            }
            tray.build(app)?;
            sync_tray_ui(app.handle());

            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != "main" {
                return;
            }
            if let WindowEvent::Moved(pos) = event {
                let st = window.app_handle().state::<AppState>();
                st.cached_win_x.store(pos.x, Ordering::Relaxed);
                st.cached_win_y.store(pos.y, Ordering::Relaxed);
                if !st.snapping.load(Ordering::Relaxed) {
                    st.pending_x.store(pos.x, Ordering::Relaxed);
                    st.pending_y.store(pos.y, Ordering::Relaxed);
                    st.last_move_ms.store(now_ms(), Ordering::Relaxed);
                    st.has_pending_move.store(true, Ordering::Relaxed);
                }
            } else if let WindowEvent::Resized(sz) = event {
                let st = window.app_handle().state::<AppState>();
                st.cached_win_w.store(sz.width as i32, Ordering::Relaxed);
                st.cached_win_h.store(sz.height as i32, Ordering::Relaxed);
            } else if let WindowEvent::ScaleFactorChanged { .. } = event {
                let st = window.app_handle().state::<AppState>();
                if st.is_dragging.load(Ordering::Relaxed) {
                    st.pending_dpi_sync.store(true, Ordering::SeqCst);
                } else {
                    let _ = window.app_handle().emit_to("main", "dpi-changed", ());
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running KeyCombo");
}

#[cfg(test)]
mod tests {
    use super::{
        clamp_to_target_monitor, classify_process_with_custom, compute_live_drag_snap,
        compute_resized_window_position, normalize_process_list, LiveSnapState, MonitorSnapBox,
        RectI32, CAT_IDE, CAT_OTHER,
    };

    #[test]
    fn custom_ide_whitelist_classifies_extra_tools_as_ide() {
        let custom = normalize_process_list(vec![
            " Unity.exe ".into(),
            "deveco.exe".into(),
            "UNITY.EXE".into(),
            "".into(),
        ]);
        assert_eq!(custom, vec!["unity.exe", "deveco.exe"]);
        assert_eq!(classify_process_with_custom("unity.exe", &custom), CAT_IDE);
        assert_eq!(classify_process_with_custom("unknown.exe", &custom), CAT_OTHER);
    }

    #[test]
    fn drawer_expand_and_collapse_preserves_origin_without_upward_drift() {
        // 模拟高 DPI 笔记本屏幕：工作区高度 1000，标准挂件在 60% 处（底锚点），展开后 600px 高度中心落到中线以上
        let work_area = RectI32 {
            x: 0,
            y: 0,
            w: 1600,
            h: 1000,
        };
        let std_size = (582, 147);
        let drawer_size = (582, 576);
        let origin = (980, 560); // center_y = 633 > 500 -> anchor_bottom = true

        let expanded = compute_resized_window_position(
            origin,
            std_size,
            drawer_size,
            work_area,
            true,
            true,
        );
        // 展开后 y = 560 + 147 - 576 = 131，此时 center_y = 419 < 500
        assert_eq!(expanded, (980, 131));

        // 收起时沿用同一 anchor_bottom = true，必须精准回到 origin 而非上漂到 y=131
        let collapsed = compute_resized_window_position(
            expanded,
            drawer_size,
            std_size,
            work_area,
            true,
            true,
        );
        assert_eq!(collapsed, origin);
    }

    #[test]
    fn drawer_resize_clamps_within_work_area() {
        let work_area = RectI32 {
            x: 100,
            y: 50,
            w: 800,
            h: 600,
        };
        let pos = compute_resized_window_position(
            (120, 80),
            (388, 98),
            (388, 384),
            work_area,
            false,
            true,
        );
        // 80 + 98 - 384 = -206 -> 应安全钳制在工作区顶部 y = 50
        assert_eq!(pos, (120, 50));
    }

    #[test]
    fn live_drag_snap_uses_hysteresis_and_shift_override() {
        let monitors = [MonitorSnapBox {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1040,
            scale: 1.0,
        }];
        let mut st = LiveSnapState::default();

        // 靠近左边 12px (<= 14px) 触发轻磁吸并通知边缘提示
        let (x1, y1, edges1) = compute_live_drag_snap(12, 300, 388, 98, &monitors, false, &mut st);
        assert_eq!((x1, y1), (0, 300));
        assert_eq!(edges1, vec!["left"]);

        // 稍微往外拉到 18px (<= 22px 滞回退出阈值)，仍稳稳吸附不抖动、不重复触发事件
        let (x2, y2, edges2) = compute_live_drag_snap(18, 300, 388, 98, &monitors, false, &mut st);
        assert_eq!((x2, y2), (0, 300));
        assert!(edges2.is_empty());

        // 拉到 24px (> 22px) 顺滑挣脱磁吸
        let (x3, y3, _) = compute_live_drag_snap(24, 300, 388, 98, &monitors, false, &mut st);
        assert_eq!((x3, y3), (24, 300));

        // 按住 Shift 时即便距边缘 5px 也不吸附（自由精确定位）
        let (x4, y4, edges4) = compute_live_drag_snap(5, 5, 388, 98, &monitors, true, &mut st);
        assert_eq!((x4, y4), (5, 5));
        assert!(edges4.is_empty());

        // 松手钳制确保不掉出工作区
        assert_eq!(clamp_to_target_monitor(-40, 1010, 388, 98, &monitors), (0, 942));
    }
}
