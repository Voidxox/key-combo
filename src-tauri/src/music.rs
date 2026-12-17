use serde::Serialize;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
#[cfg(windows)]
use windows::Media::Control::{
    CurrentSessionChangedEventArgs, GlobalSystemMediaTransportControlsSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus, MediaPropertiesChangedEventArgs,
    PlaybackInfoChangedEventArgs, SessionsChangedEventArgs, TimelinePropertiesChangedEventArgs,
};
#[cfg(windows)]
use windows::Storage::Streams::DataReader;
#[cfg(windows)]
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEXTENSIBLE,
};
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

const BAND_COUNT: usize = 20;
const FFT_WINDOW: usize = 512;
#[cfg(windows)]
const WINRT_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;
#[cfg(windows)]
const MAX_THUMBNAIL_BYTES: usize = 512 * 1024;
#[cfg(windows)]
const MAX_COVER_RETRIES: u8 = 2;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfoPayload {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub source_app: String,
    pub is_playing: bool,
    pub has_session: bool,
    /// SMTC 时间轴锚点位置（毫秒）
    pub position_ms: u64,
    /// 曲目总时长（毫秒）
    pub duration_ms: u64,
    /// SMTC LastUpdatedTime 对应的 Unix 毫秒时间戳（用于精确还原真实播放进度）
    pub anchor_wall_ms: u64,
    /// 播放倍速（百分比整数，100 表示 1.00x，兼容 0.25x..=4.00x）
    pub playback_rate_x100: u32,
    pub cover_data_url: Option<String>,
    /// 为 true 时表示封面与上一帧完全一致，前端复用本地已缓存封面，避免每次进度更新重复经 IPC 序列化数百 KB Base64
    pub cover_unchanged: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSessionSummary {
    pub app_id: String,
    pub label: String,
    pub is_playing: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSpectrumPayload {
    /// 20 段对数频率能量（0..=100，栈数组零堆分配）
    pub bands: [u8; BAND_COUNT],
    /// 持续音频流检测（过滤单次短促敲键声与自身底噪，仅真实外部音乐/视频触发频谱态）
    pub active: bool,
}

#[derive(Debug)]
enum SmtcSignal {
    SessionsChanged,
    MediaPropertiesChanged,
    PlaybackOrTimelineChanged,
    Control {
        action: &'static str,
        reply: Sender<bool>,
    },
    Seek {
        position_ms: u64,
        reply: Sender<bool>,
    },
    Shutdown,
}

pub struct MusicState {
    pub current_media: Mutex<MediaInfoPayload>,
    pub media_playing: Arc<AtomicBool>,
    /// 窗口可见且未被全屏游戏暂停时为 true；隐藏到托盘或全屏时为 false，自动休眠 WASAPI Loopback
    pub hud_visible: Arc<AtomicBool>,
    /// 当前视图是否需要音频频谱（空气浮层态等无频谱视图设为 false，自动停止 WASAPI 33Hz 捕获与推流）
    pub spectrum_needed: Arc<AtomicBool>,
    /// 本进程是否正播放细雨/黑胶等专注底噪，避免 WASAPI 环回自激误亮外部频谱
    pub self_ambience_active: Arc<AtomicBool>,
    /// 本进程是否开启敲键音效（非静音）
    pub key_sound_active: Arc<AtomicBool>,
    /// 最近一次本进程敲键发声的 Unix 毫秒时间戳
    pub last_key_audio_ms: Arc<AtomicU64>,
    /// 用户手动锁定的首选播放器 SMTC AppId（为空表示自动按权重选择）
    pub preferred_app_id: Mutex<Option<String>>,
    /// 当前系统所有活跃 SMTC 会话列表（供前端点击来源徽标切换）
    pub available_sessions: Mutex<Vec<MediaSessionSummary>>,
    smtc_tx: Mutex<Option<Sender<SmtcSignal>>>,
}

impl Default for MusicState {
    fn default() -> Self {
        Self {
            current_media: Mutex::new(MediaInfoPayload::default()),
            media_playing: Arc::new(AtomicBool::new(false)),
            hud_visible: Arc::new(AtomicBool::new(true)),
            spectrum_needed: Arc::new(AtomicBool::new(true)),
            self_ambience_active: Arc::new(AtomicBool::new(false)),
            key_sound_active: Arc::new(AtomicBool::new(true)),
            last_key_audio_ms: Arc::new(AtomicU64::new(0)),
            preferred_app_id: Mutex::new(None),
            available_sessions: Mutex::new(Vec::new()),
            smtc_tx: Mutex::new(None),
        }
    }
}

impl MusicState {
    pub fn list_sessions(&self) -> Vec<MediaSessionSummary> {
        self.available_sessions
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub fn set_preferred_session(&self, app_id: Option<String>) {
        let normalized = app_id
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty());
        if let Ok(mut guard) = self.preferred_app_id.lock() {
            *guard = normalized;
        }
        if let Ok(guard) = self.smtc_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(SmtcSignal::SessionsChanged);
            }
        }
    }
    pub fn send_control(&self, action: &'static str) -> bool {
        let tx = {
            let Ok(guard) = self.smtc_tx.lock() else {
                return false;
            };
            guard.clone()
        };
        let Some(tx) = tx else {
            return false;
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(SmtcSignal::Control {
                action,
                reply: reply_tx,
            })
            .is_err()
        {
            return false;
        }
        reply_rx
            .recv_timeout(Duration::from_millis(1200))
            .unwrap_or(false)
    }

    pub fn seek(&self, position_ms: u64) -> bool {
        let tx = {
            let Ok(guard) = self.smtc_tx.lock() else {
                return false;
            };
            guard.clone()
        };
        let Some(tx) = tx else {
            return false;
        };
        let (reply_tx, reply_rx) = mpsc::channel();
        if tx
            .send(SmtcSignal::Seek {
                position_ms,
                reply: reply_tx,
            })
            .is_err()
        {
            return false;
        }
        reply_rx
            .recv_timeout(Duration::from_millis(1200))
            .unwrap_or(false)
    }

    pub fn shutdown(&self) {
        if let Ok(guard) = self.smtc_tx.lock() {
            if let Some(tx) = guard.as_ref() {
                let _ = tx.send(SmtcSignal::Shutdown);
            }
        }
    }
}

/// RAII COM 初始化守卫，保证每个工作线程退出时严格配对 CoUninitialize，防止 COM 线程套间资源泄漏
#[cfg(windows)]
struct ComGuard(bool);

#[cfg(windows)]
impl ComGuard {
    fn init_mta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        Self(hr.is_ok())
    }
}

#[cfg(windows)]
impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// 纯 Rust 轻量 Base64 编码，零外部依赖用于专辑封面 Data URL
#[cfg(windows)]
fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(((input.len() + 2) / 3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 严格校验图片文件魔数，仅放行安全的 PNG / JPEG / WebP 缩略图
#[cfg(windows)]
fn detect_safe_image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        Some("image/png")
    } else if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        Some("image/jpeg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

#[cfg(windows)]
fn friendly_source_name(app_id_lower: &str) -> String {
    if app_id_lower.contains("applemusic") {
        "Apple Music".into()
    } else if app_id_lower.contains("spotify") {
        "Spotify".into()
    } else if app_id_lower.contains("cloudmusic") {
        "网易云音乐".into()
    } else if app_id_lower.contains("qqmusic") {
        "QQ音乐".into()
    } else if app_id_lower.contains("kugou") {
        "酷狗音乐".into()
    } else if app_id_lower.contains("kuwo") {
        "酷我音乐".into()
    } else if app_id_lower.contains("soda") || app_id_lower.contains("qishui") {
        "汽水音乐".into()
    } else if app_id_lower.contains("lx-music") || app_id_lower.contains("lxmusic") {
        "LX Music".into()
    } else if app_id_lower.contains("musicbee") {
        "MusicBee".into()
    } else if app_id_lower.contains("aimp") {
        "AIMP".into()
    } else if app_id_lower.contains("potplayer") {
        "PotPlayer".into()
    } else if app_id_lower.contains("cider") {
        "Cider".into()
    } else if app_id_lower.contains("foobar") {
        "foobar2000".into()
    } else if app_id_lower.contains("tidal") {
        "Tidal".into()
    } else if app_id_lower.contains("chrome")
        || app_id_lower.contains("msedge")
        || app_id_lower.contains("firefox")
        || app_id_lower.contains("brave")
        || app_id_lower.contains("arc")
    {
        "浏览器".into()
    } else {
        String::new()
    }
}

#[cfg(windows)]
fn parse_artist_and_album(raw_artist: &str, raw_album: &str) -> (String, String) {
    let a = raw_artist.trim();
    let alb = raw_album.trim();
    // 微软商店版 Apple Music 常将 Artist 拼成 "歌手 — 专辑名"，拆分清洗避免挤爆小挂件
    for sep in [" — ", " —", "— ", " – "] {
        if let Some((left, right)) = a.split_once(sep) {
            let clean_artist = left.trim().to_string();
            let final_album = if !alb.is_empty() {
                alb.to_string()
            } else {
                right.trim().to_string()
            };
            return (clean_artist, final_album);
        }
    }
    (a.to_string(), alb.to_string())
}

#[cfg(windows)]
fn score_session(
    session: &GlobalSystemMediaTransportControlsSession,
    preferred_app_id: Option<&str>,
) -> i32 {
    let app_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let status = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok());

    let mut score = 0;
    if let Some(pref) = preferred_app_id {
        if !pref.is_empty() && app_id == pref {
            score += 500;
        }
    }
    if status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing) {
        score += 100;
    } else if status == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused) {
        score += 15;
    }

    // 微软商店版 Apple Music 最高音乐会话权重，防止被浏览器视频页抢占焦点
    if app_id.contains("applemusic") {
        score += 60;
    } else if app_id.contains("spotify")
        || app_id.contains("cloudmusic")
        || app_id.contains("qqmusic")
        || app_id.contains("kugou")
        || app_id.contains("kuwo")
        || app_id.contains("soda")
        || app_id.contains("qishui")
        || app_id.contains("lx-music")
        || app_id.contains("musicbee")
        || app_id.contains("aimp")
        || app_id.contains("music")
        || app_id.contains("foobar")
        || app_id.contains("cider")
        || app_id.contains("tidal")
    {
        score += 30;
    }
    score
}

#[cfg(windows)]
fn session_display_label(app_id_lower: &str) -> String {
    let friendly = friendly_source_name(app_id_lower);
    if !friendly.is_empty() {
        return friendly;
    }
    app_id_lower
        .rsplit(['\\', '!', '.'])
        .find(|seg| !seg.is_empty() && *seg != "exe" && *seg != "app")
        .unwrap_or("媒体源")
        .to_string()
}

#[cfg(windows)]
fn pick_best_session_from_mgr(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
    preferred_app_id: Option<&str>,
) -> Result<(Option<GlobalSystemMediaTransportControlsSession>, Vec<MediaSessionSummary>), windows::core::Error>
{
    let sessions = mgr.GetSessions()?;
    let count = sessions.Size().unwrap_or(0);
    let mut best: Option<(i32, GlobalSystemMediaTransportControlsSession)> = None;
    let mut summaries: Vec<MediaSessionSummary> = Vec::new();
    for i in 0..count {
        if let Ok(s) = sessions.GetAt(i) {
            let app_id = s
                .SourceAppUserModelId()
                .map(|id| id.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let is_playing = s
                .GetPlaybackInfo()
                .ok()
                .and_then(|info| info.PlaybackStatus().ok())
                == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            if !app_id.is_empty() {
                if let Some(existing) = summaries.iter_mut().find(|item| item.app_id == app_id) {
                    existing.is_playing |= is_playing;
                } else {
                    summaries.push(MediaSessionSummary {
                        label: session_display_label(&app_id),
                        app_id,
                        is_playing,
                    });
                }
            }
            let sc = score_session(&s, preferred_app_id);
            if best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
                best = Some((sc, s));
            }
        }
    }
    if let Some((_, s)) = best {
        return Ok((Some(s), summaries));
    }
    Ok((mgr.GetCurrentSession().ok(), summaries))
}

#[cfg(windows)]
fn read_thumbnail_data_url(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<String> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 || loaded > MAX_THUMBNAIL_BYTES {
        return None;
    }
    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = detect_safe_image_mime(&bytes)?;
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

#[cfg(windows)]
fn read_timeline(session: &GlobalSystemMediaTransportControlsSession) -> (u64, u64, u64) {
    session
        .GetTimelineProperties()
        .ok()
        .map(|tl| {
            let start_ticks = tl.StartTime().map(|t| t.Duration.max(0)).unwrap_or(0);
            let pos_ticks = tl.Position().map(|t| t.Duration.max(0)).unwrap_or(0);
            let end_ticks = tl.EndTime().map(|t| t.Duration.max(0)).unwrap_or(0);

            let rel_pos_ms = ((pos_ticks - start_ticks).max(0) / 10_000) as u64;
            let rel_dur_ms = ((end_ticks - start_ticks).max(0) / 10_000) as u64;

            let raw_ut = tl.LastUpdatedTime().map(|dt| dt.UniversalTime).unwrap_or(0);
            let wall_ms = if raw_ut > WINRT_UNIX_EPOCH_TICKS {
                ((raw_ut - WINRT_UNIX_EPOCH_TICKS) / 10_000) as u64
            } else {
                0
            };

            (
                if rel_dur_ms > 0 {
                    rel_pos_ms.min(rel_dur_ms)
                } else {
                    rel_pos_ms
                },
                rel_dur_ms,
                wall_ms,
            )
        })
        .unwrap_or((0, 0, 0))
}

#[cfg(windows)]
fn read_playback_state(session: &GlobalSystemMediaTransportControlsSession) -> (bool, u32) {
    let Ok(info) = session.GetPlaybackInfo() else {
        return (false, 100);
    };
    let is_playing = info
        .PlaybackStatus()
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);
    let rate = info
        .PlaybackRate()
        .ok()
        .and_then(|r| r.Value().ok())
        .filter(|v| v.is_finite() && *v >= 0.25 && *v <= 4.0)
        .unwrap_or(1.0);
    let rate_x100 = (rate * 100.0).round().clamp(25.0, 400.0) as u32;
    (is_playing, rate_x100)
}

/// 持有已订阅事件的 SMTC Session 并在切换/退出时自动反注册事件 Token，杜绝 WinRT 回调与线程泄漏
#[cfg(windows)]
struct BoundSession {
    session: GlobalSystemMediaTransportControlsSession,
    app_id_lower: String,
    source_app: String,
    media_props_token: Option<EventRegistrationToken>,
    playback_token: Option<EventRegistrationToken>,
    timeline_token: Option<EventRegistrationToken>,
}

#[cfg(windows)]
impl BoundSession {
    fn bind(session: GlobalSystemMediaTransportControlsSession, tx: &Sender<SmtcSignal>) -> Self {
        let app_id_lower = session
            .SourceAppUserModelId()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        let source_app = friendly_source_name(&app_id_lower);

        let tx_props = tx.clone();
        let media_props_token = session
            .MediaPropertiesChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                MediaPropertiesChangedEventArgs,
            >::new(move |_, _| {
                let _ = tx_props.send(SmtcSignal::MediaPropertiesChanged);
                Ok(())
            }))
            .ok();

        let tx_play = tx.clone();
        let playback_token = session
            .PlaybackInfoChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                PlaybackInfoChangedEventArgs,
            >::new(move |_, _| {
                let _ = tx_play.send(SmtcSignal::PlaybackOrTimelineChanged);
                Ok(())
            }))
            .ok();

        let tx_tl = tx.clone();
        let timeline_token = session
            .TimelinePropertiesChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSession,
                TimelinePropertiesChangedEventArgs,
            >::new(move |_, _| {
                let _ = tx_tl.send(SmtcSignal::PlaybackOrTimelineChanged);
                Ok(())
            }))
            .ok();

        Self {
            session,
            app_id_lower,
            source_app,
            media_props_token,
            playback_token,
            timeline_token,
        }
    }
}

#[cfg(windows)]
impl Drop for BoundSession {
    fn drop(&mut self) {
        if let Some(tok) = self.media_props_token.take() {
            let _ = self.session.RemoveMediaPropertiesChanged(tok);
        }
        if let Some(tok) = self.playback_token.take() {
            let _ = self.session.RemovePlaybackInfoChanged(tok);
        }
        if let Some(tok) = self.timeline_token.take() {
            let _ = self.session.RemoveTimelinePropertiesChanged(tok);
        }
    }
}

#[cfg(windows)]
struct BoundManager {
    mgr: GlobalSystemMediaTransportControlsSessionManager,
    sessions_token: Option<EventRegistrationToken>,
    current_token: Option<EventRegistrationToken>,
}

#[cfg(windows)]
impl BoundManager {
    fn acquire(tx: &Sender<SmtcSignal>) -> Option<Self> {
        let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()?
            .get()
            .ok()?;

        let tx_s = tx.clone();
        let sessions_token = mgr
            .SessionsChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSessionManager,
                SessionsChangedEventArgs,
            >::new(move |_, _| {
                let _ = tx_s.send(SmtcSignal::SessionsChanged);
                Ok(())
            }))
            .ok();

        let tx_c = tx.clone();
        let current_token = mgr
            .CurrentSessionChanged(&TypedEventHandler::<
                GlobalSystemMediaTransportControlsSessionManager,
                CurrentSessionChangedEventArgs,
            >::new(move |_, _| {
                let _ = tx_c.send(SmtcSignal::SessionsChanged);
                Ok(())
            }))
            .ok();

        Some(Self {
            mgr,
            sessions_token,
            current_token,
        })
    }
}

#[cfg(windows)]
impl Drop for BoundManager {
    fn drop(&mut self) {
        if let Some(tok) = self.sessions_token.take() {
            let _ = self.mgr.RemoveSessionsChanged(tok);
        }
        if let Some(tok) = self.current_token.take() {
            let _ = self.mgr.RemoveCurrentSessionChanged(tok);
        }
    }
}

#[cfg(windows)]
#[derive(Default)]
struct CachedTrackProps {
    title: String,
    artist: String,
    album: String,
    track_key: String,
    cover_data_url: Option<String>,
    cover_retries: u8,
    next_cover_retry_at: Option<Instant>,
    track_changed_wall_ms: u64,
}

#[cfg(windows)]
fn current_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(windows)]
fn refresh_media_props(bound: &BoundSession, props_cache: &mut CachedTrackProps) {
    let props_opt = bound
        .session
        .TryGetMediaPropertiesAsync()
        .ok()
        .and_then(|op| op.get().ok());

    let (title, artist, album) = if let Some(ref props) = props_opt {
        let t = props
            .Title()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let raw_a = props
            .Artist()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let raw_alb = props
            .AlbumTitle()
            .map(|s| s.to_string_lossy().trim().to_string())
            .unwrap_or_default();
        let (clean_a, clean_alb) = parse_artist_and_album(&raw_a, &raw_alb);
        (t, clean_a, clean_alb)
    } else {
        (String::new(), String::new(), String::new())
    };

    let track_key = format!("{}|{title}|{artist}|{album}", bound.source_app);
    let track_changed = track_key != props_cache.track_key;
    if track_changed {
        props_cache.track_key = track_key;
        props_cache.cover_data_url = props_opt.as_ref().and_then(read_thumbnail_data_url);
        props_cache.cover_retries = 0;
        props_cache.track_changed_wall_ms = current_unix_ms();
        props_cache.next_cover_retry_at = if props_cache.cover_data_url.is_none() && !title.is_empty()
        {
            Some(Instant::now() + Duration::from_millis(900))
        } else {
            None
        };
    } else if props_cache.cover_data_url.is_none()
        && !title.is_empty()
        && props_cache.cover_retries < MAX_COVER_RETRIES
    {
        props_cache.cover_data_url = props_opt.as_ref().and_then(read_thumbnail_data_url);
        props_cache.cover_retries += 1;
        props_cache.next_cover_retry_at = if props_cache.cover_data_url.is_none()
            && props_cache.cover_retries < MAX_COVER_RETRIES
        {
            Some(Instant::now() + Duration::from_millis(1800))
        } else {
            None
        };
    } else {
        props_cache.next_cover_retry_at = None;
    }

    props_cache.title = title;
    props_cache.artist = artist;
    props_cache.album = album;
}

#[cfg(windows)]
fn emit_media_snapshot(
    app: &AppHandle,
    state: &Arc<MusicState>,
    last_full: &mut MediaInfoPayload,
    next_full: MediaInfoPayload,
) {
    state
        .media_playing
        .store(next_full.is_playing, Ordering::Relaxed);

    if next_full == *last_full {
        return;
    }

    let cover_same = next_full.cover_data_url == last_full.cover_data_url;

    if let Ok(mut guard) = state.current_media.lock() {
        *guard = next_full.clone();
    }

    let wire_payload = if cover_same && next_full.cover_data_url.is_some() {
        MediaInfoPayload {
            cover_data_url: None,
            cover_unchanged: true,
            ..next_full.clone()
        }
    } else {
        MediaInfoPayload {
            cover_unchanged: false,
            ..next_full.clone()
        }
    };

    let _ = app.emit("media-info", &wire_payload);
    *last_full = next_full;
}

/// 业界标准 SMTC 时间轴稳定器（对标 Lyricify Apple Music Timeline Stabilizer + BetterLyrics Sync Threshold）：
/// 1. 自动识别整数秒截断源（如 Apple Music for Windows 的 1025ms 周期 floor(t) 脉冲）；
/// 2. 通过区间交集 [epoch_min, epoch_max] 消除 -500ms 系统滞后，并随非整秒脉冲在首次跨秒后自动收敛至 ±15ms 精度；
/// 3. 内置 Sync Threshold 防抖死区，微小抖动绝不重复推 IPC 造成前端时钟倒退锯齿；
/// 4. 完整处理暂停冻结、恢复续接、切歌防污染、Seek 瞬时重置与倍速播放。
#[cfg(windows)]
#[derive(Default)]
struct PlaybackClock {
    track_key: String,
    track_changed_wall_ms: u64,
    is_playing: bool,
    rate_x100: u32,
    last_raw_pos_ms: u64,
    last_raw_ut_ms: u64,
    /// 对外发布的权威锚点位置（毫秒）与权威锚点 Unix 时间戳（毫秒）
    eff_pos_ms: u64,
    eff_anchor_ms: u64,
    initialized: bool,
    /// 整数秒量化检测与区间交集相位锁相状态
    quantized_mode: bool,
    int_sec_streak: u8,
    epoch_ref_wall_ms: i64,
    epoch_min_ms: i64,
    epoch_max_ms: i64,
    has_epoch_bounds: bool,
    phase_locked: bool,
}

#[cfg(windows)]
impl PlaybackClock {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn clear_epoch_bounds(&mut self) {
        self.has_epoch_bounds = false;
        self.phase_locked = false;
        self.epoch_ref_wall_ms = 0;
        self.epoch_min_ms = 0;
        self.epoch_max_ms = 0;
    }

    fn on_seek(&mut self, position_ms: u64, now_ms: u64) {
        if self.initialized {
            self.eff_pos_ms = position_ms;
            self.eff_anchor_ms = now_ms;
            self.clear_epoch_bounds();
        }
    }

    fn extrapolate_ms(&self, now_ms: u64, duration_ms: u64) -> u64 {
        let rate = if self.rate_x100 == 0 {
            1.0
        } else {
            self.rate_x100 as f64 / 100.0
        };
        let raw = if self.is_playing {
            let elapsed = now_ms.saturating_sub(self.eff_anchor_ms) as f64;
            self.eff_pos_ms
                .saturating_add((elapsed * rate).round() as u64)
        } else {
            self.eff_pos_ms
        };
        if duration_ms > 0 {
            raw.min(duration_ms)
        } else {
            raw
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn update(
        &mut self,
        source_app: &str,
        track_key: &str,
        track_changed_wall_ms: u64,
        is_playing: bool,
        rate_x100: u32,
        raw_pos_ms: u64,
        duration_ms: u64,
        raw_ut_ms: u64,
        now_ms: u64,
    ) -> (u64, u64) {
        let clamp_dur = |ms: u64| -> u64 {
            if duration_ms > 0 {
                ms.min(duration_ms)
            } else {
                ms
            }
        };

        let valid_ut =
            raw_ut_ms > 1_600_000_000_000 && now_ms.abs_diff(raw_ut_ms) < 12 * 3600 * 1000;
        let is_apple_music = source_app == "Apple Music";

        // 动态侦测播放源是否处于整数秒量化模式
        if raw_pos_ms % 1000 != 0 {
            self.quantized_mode = false;
            self.int_sec_streak = 0;
        } else if is_apple_music {
            self.quantized_mode = true;
        }

        // 1. 首次接管（可能正好处于某首歌播放中途）
        if !self.initialized {
            self.initialized = true;
            self.track_key = track_key.to_string();
            self.track_changed_wall_ms = track_changed_wall_ms;
            self.is_playing = is_playing;
            self.rate_x100 = rate_x100;
            self.last_raw_pos_ms = raw_pos_ms;
            self.last_raw_ut_ms = raw_ut_ms;
            self.quantized_mode = is_apple_music && raw_pos_ms % 1000 == 0;
            self.clear_epoch_bounds();

            let max_age = duration_ms.max(600_000);
            let anchor = if is_playing
                && valid_ut
                && now_ms >= raw_ut_ms
                && (now_ms - raw_ut_ms) <= max_age
            {
                raw_ut_ms
            } else {
                now_ms
            };

            // 整数秒量化源在中途接管时，rawPos = floor(realPos)，中值补偿 +500ms 立即消除半秒均值滞后
            let init_bias = if self.quantized_mode && is_playing && raw_pos_ms > 0 {
                500
            } else {
                0
            };
            self.eff_pos_ms = clamp_dur(raw_pos_ms.saturating_add(init_bias));
            self.eff_anchor_ms = anchor;

            if self.quantized_mode && is_playing && raw_pos_ms > 0 && valid_ut && now_ms.abs_diff(raw_ut_ms) <= 10_000 {
                self.epoch_ref_wall_ms = raw_ut_ms as i64;
                self.epoch_min_ms = raw_pos_ms as i64;
                self.epoch_max_ms = raw_pos_ms as i64 + 1000;
                self.has_epoch_bounds = true;
            }
            return (self.eff_pos_ms, self.eff_anchor_ms);
        }

        // 2. 切歌：严防上一首歌的旧 TimelineProperties（含旧 Position / 旧 LastUpdatedTime）污染新歌起播
        if track_key != self.track_key {
            self.track_key = track_key.to_string();
            self.track_changed_wall_ms = track_changed_wall_ms;
            self.is_playing = is_playing;
            self.rate_x100 = rate_x100;
            self.last_raw_pos_ms = raw_pos_ms;
            self.last_raw_ut_ms = raw_ut_ms;
            self.int_sec_streak = 0;
            self.quantized_mode = is_apple_music && raw_pos_ms % 1000 == 0;
            self.clear_epoch_bounds();

            let is_fresh_for_new_track =
                valid_ut && raw_ut_ms.saturating_add(450) >= track_changed_wall_ms;
            if is_fresh_for_new_track {
                let anchor = if is_playing {
                    raw_ut_ms.min(now_ms)
                } else {
                    now_ms
                };
                // 刚从 0 秒起播时不加 500ms 偏置；中途切入（>0s）加 500ms 中值补偿
                let bias = if self.quantized_mode && is_playing && raw_pos_ms >= 1000 {
                    500
                } else {
                    0
                };
                self.eff_pos_ms = clamp_dur(raw_pos_ms.saturating_add(bias));
                self.eff_anchor_ms = anchor;
                if self.quantized_mode && is_playing {
                    self.epoch_ref_wall_ms = anchor as i64;
                    self.epoch_min_ms = raw_pos_ms as i64;
                    self.epoch_max_ms = raw_pos_ms as i64 + 1000;
                    self.has_epoch_bounds = true;
                }
            } else {
                // 旧歌残留时间轴未刷新前强制归零，等待新歌首次真实 TimelineProperties 校准
                self.eff_pos_ms = 0;
                self.eff_anchor_ms = now_ms;
            }
            return (self.eff_pos_ms, self.eff_anchor_ms);
        }

        // 3. 同一首歌：先推算当前已发布时钟延续至今的精确预测位置
        let prev_est_ms = self.extrapolate_ms(now_ms, duration_ms);

        // 若倍速发生变化，立即在当前预测位置重锚
        if rate_x100 != self.rate_x100 {
            self.rate_x100 = rate_x100;
            self.is_playing = is_playing;
            self.eff_pos_ms = prev_est_ms;
            self.eff_anchor_ms = now_ms;
            self.last_raw_pos_ms = raw_pos_ms;
            self.last_raw_ut_ms = raw_ut_ms;
            self.clear_epoch_bounds();
            return (self.eff_pos_ms, self.eff_anchor_ms);
        }

        let raw_changed = raw_pos_ms != self.last_raw_pos_ms || raw_ut_ms != self.last_raw_ut_ms;
        let stale_before_switch =
            valid_ut && raw_ut_ms.saturating_add(450) < self.track_changed_wall_ms;

        // 暂停 <-> 播放状态切换
        if is_playing != self.is_playing {
            self.is_playing = is_playing;
            self.clear_epoch_bounds();
            if raw_changed && !stale_before_switch {
                self.last_raw_pos_ms = raw_pos_ms;
                self.last_raw_ut_ms = raw_ut_ms;
                let trusted_anchor = if valid_ut && now_ms.abs_diff(raw_ut_ms) <= 10_000 {
                    raw_ut_ms.min(now_ms)
                } else {
                    now_ms
                };
                let bias = if self.quantized_mode && is_playing && raw_pos_ms >= 1000 {
                    // 恢复播放若 rawPos 与暂停冻结值落入同一整秒，沿用冻结的亚秒小数部分，否则给中值 500ms
                    if prev_est_ms / 1000 == raw_pos_ms / 1000 {
                        prev_est_ms % 1000
                    } else {
                        500
                    }
                } else {
                    0
                };
                self.eff_pos_ms = clamp_dur(raw_pos_ms.saturating_add(bias));
                self.eff_anchor_ms = if is_playing { trusted_anchor } else { now_ms };
            } else {
                // 许多 Windows 播放器暂停/恢复时不刷新 LastUpdatedTime，直接精准冻结或无漂移续接
                self.eff_pos_ms = prev_est_ms;
                self.eff_anchor_ms = now_ms;
            }
            return (self.eff_pos_ms, self.eff_anchor_ms);
        }

        if raw_changed && !stale_before_switch {
            let prev_raw_pos = self.last_raw_pos_ms;
            self.last_raw_pos_ms = raw_pos_ms;
            self.last_raw_ut_ms = raw_ut_ms;

            if raw_pos_ms % 1000 == 0 && raw_pos_ms > prev_raw_pos && raw_pos_ms - prev_raw_pos <= 2000 {
                self.int_sec_streak = self.int_sec_streak.saturating_add(1);
                if self.int_sec_streak >= 2 {
                    self.quantized_mode = true;
                }
            }

            if !is_playing {
                // 暂停状态下用户手动拖进度条：立即同步显示位置
                self.eff_pos_ms = clamp_dur(raw_pos_ms);
                self.eff_anchor_ms = now_ms;
                self.clear_epoch_bounds();
                return (self.eff_pos_ms, self.eff_anchor_ms);
            }

            let sample_wall = if valid_ut && now_ms.abs_diff(raw_ut_ms) <= 10_000 {
                raw_ut_ms.min(now_ms)
            } else {
                now_ms
            };

            if self.quantized_mode && rate_x100 == 100 {
                // ===== 整数秒量化源：带宽容度锁定机制的区间交集相位锁相器 =====
                let mut is_true_seek = false;
                if !self.has_epoch_bounds {
                    self.epoch_ref_wall_ms = sample_wall as i64;
                    self.epoch_min_ms = raw_pos_ms as i64;
                    self.epoch_max_ms = raw_pos_ms as i64 + 1000;
                    self.has_epoch_bounds = true;
                    self.phase_locked = false;
                } else {
                    let t = (sample_wall as i64) - self.epoch_ref_wall_ms;
                    let cand_min = (raw_pos_ms as i64) - t;
                    let cand_max = (raw_pos_ms as i64 + 1000) - t;
                    let next_min = self.epoch_min_ms.max(cand_min);
                    let next_max = self.epoch_max_ms.min(cand_max);

                    if next_min <= next_max + 220 {
                        // 合法交集（放宽 220ms Windows 调度抖动容差，杜绝误判 Seek 导致锯齿重置）
                        if !self.phase_locked {
                            self.epoch_min_ms = next_min;
                            self.epoch_max_ms = next_max.max(next_min + 40);
                            if self.epoch_max_ms - self.epoch_min_ms <= 140 {
                                // 相位已收敛至 ±70ms 内，直接锁相冻结，本曲剩余播放期间零抖动！
                                self.phase_locked = true;
                            }
                        }
                    } else {
                        // 与可行区间严重偏离（>220ms）-> 明确的用户 Seek 或严重卡顿，重置锁相区间
                        is_true_seek = true;
                        self.epoch_ref_wall_ms = sample_wall as i64;
                        self.epoch_min_ms = raw_pos_ms as i64;
                        self.epoch_max_ms = raw_pos_ms as i64 + 1000;
                        self.phase_locked = false;
                    }
                }

                let epoch_est = (self.epoch_min_ms + self.epoch_max_ms) / 2;
                let t_now = (now_ms as i64) - self.epoch_ref_wall_ms;
                let est_now_ms = clamp_dur((t_now + epoch_est).max(0) as u64);

                // Sync Threshold：真 Seek 立即同步；常规收敛仅在误差 >= 200ms 时修正一次，彻底告别反复微调抖动
                if is_true_seek || est_now_ms.abs_diff(prev_est_ms) >= 200 {
                    self.eff_pos_ms = est_now_ms;
                    self.eff_anchor_ms = now_ms;
                }
            } else {
                // ===== 毫秒级高精度源（Spotify / 浏览器 / 专业播放器）：300ms Sync Threshold 防抖 =====
                let rate = rate_x100 as f64 / 100.0;
                let sample_elapsed = now_ms.saturating_sub(sample_wall) as f64;
                let sample_now_ms =
                    clamp_dur(raw_pos_ms.saturating_add((sample_elapsed * rate).round() as u64));

                if sample_now_ms.abs_diff(prev_est_ms) >= 300 {
                    self.eff_pos_ms = clamp_dur(raw_pos_ms);
                    self.eff_anchor_ms = sample_wall;
                }
            }
        }

        (self.eff_pos_ms, self.eff_anchor_ms)
    }
}

#[cfg(windows)]
fn run_smtc_event_loop(
    app: AppHandle,
    state: Arc<MusicState>,
    tx: Sender<SmtcSignal>,
    rx: Receiver<SmtcSignal>,
) {
    let _com = ComGuard::init_mta();

    let mut bound_mgr: Option<BoundManager> = None;
    let mut bound_session: Option<BoundSession> = None;
    let mut props_cache = CachedTrackProps::default();
    let mut clock = PlaybackClock::default();
    let mut last_emitted = MediaInfoPayload::default();

    let mut sessions_dirty = true;
    let mut props_dirty = true;
    let mut state_dirty = true;

    loop {
        // 1. 仅在未初始化或 RPC 断开时获取一次 SessionManager，严禁在循环内重复 RequestAsync()
        if bound_mgr.is_none() {
            bound_mgr = BoundManager::acquire(&tx);
            if bound_mgr.is_none() {
                match rx.recv_timeout(Duration::from_secs(3)) {
                    Ok(SmtcSignal::Shutdown) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Ok(SmtcSignal::Control { reply, .. }) | Ok(SmtcSignal::Seek { reply, .. }) => {
                        let _ = reply.send(false);
                    }
                    _ => {}
                }
                continue;
            }
            sessions_dirty = true;
        }

        // 2. 会话列表变化时重选最佳会话（支持用户手动锁定首选播放器，保持绑定同一会话避免重复订阅）
        if sessions_dirty {
            sessions_dirty = false;
            if let Some(ref mgr_wrap) = bound_mgr {
                let preferred = state
                    .preferred_app_id
                    .lock()
                    .ok()
                    .and_then(|g| g.clone());
                match pick_best_session_from_mgr(&mgr_wrap.mgr, preferred.as_deref()) {
                    Ok((Some(candidate), summaries)) => {
                        if let Ok(mut guard) = state.available_sessions.lock() {
                            *guard = summaries;
                        }
                        let cand_app_id = candidate
                            .SourceAppUserModelId()
                            .map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        let cand_score = score_session(&candidate, preferred.as_deref());
                        let same = bound_session.as_ref().map(|b| {
                            if b.session == candidate {
                                true
                            } else {
                                !cand_app_id.is_empty()
                                    && b.app_id_lower == cand_app_id
                                    && b.session.GetPlaybackInfo().is_ok()
                                    && score_session(&b.session, preferred.as_deref()) >= cand_score
                            }
                        }).unwrap_or(false);
                        if !same {
                            // 先释放旧会话事件订阅，再绑定新会话
                            drop(bound_session.take());
                            props_cache = CachedTrackProps::default();
                            clock.reset();
                            bound_session = Some(BoundSession::bind(candidate, &tx));
                            props_dirty = true;
                            state_dirty = true;
                        }
                    }
                    Ok((None, summaries)) => {
                        if let Ok(mut guard) = state.available_sessions.lock() {
                            *guard = summaries;
                        }
                        if bound_session.is_some() {
                            bound_session = None;
                            props_cache = CachedTrackProps::default();
                            clock.reset();
                        }
                        emit_media_snapshot(&app, &state, &mut last_emitted, MediaInfoPayload::default());
                        props_dirty = false;
                        state_dirty = false;
                    }
                    Err(_) => {
                        // NPSMSvc 重启等极罕见 RPC 失效时，安全释放并在下轮重建
                        bound_session = None;
                        bound_mgr = None;
                        props_cache = CachedTrackProps::default();
                        clock.reset();
                        emit_media_snapshot(&app, &state, &mut last_emitted, MediaInfoPayload::default());
                        continue;
                    }
                }
            }
        }

        // 3. 仅在切歌/绑定/MediaPropertiesChanged/有限封面重试时调用 TryGetMediaPropertiesAsync()
        if let Some(ref bs) = bound_session {
            if !props_dirty {
                if let Some(retry_at) = props_cache.next_cover_retry_at {
                    if Instant::now() >= retry_at {
                        props_dirty = true;
                    }
                }
            }

            if props_dirty {
                props_dirty = false;
                refresh_media_props(bs, &mut props_cache);
                state_dirty = true;
            }

            if state_dirty {
                state_dirty = false;
                let (is_playing, playback_rate_x100) = read_playback_state(&bs.session);
                let (raw_pos_ms, duration_ms, raw_ut_ms) = read_timeline(&bs.session);
                let now_wall = current_unix_ms();
                let (position_ms, anchor_wall_ms) = clock.update(
                    &bs.source_app,
                    &props_cache.track_key,
                    props_cache.track_changed_wall_ms,
                    is_playing,
                    playback_rate_x100,
                    raw_pos_ms,
                    duration_ms,
                    raw_ut_ms,
                    now_wall,
                );

                let next = MediaInfoPayload {
                    title: props_cache.title.clone(),
                    artist: props_cache.artist.clone(),
                    album: props_cache.album.clone(),
                    source_app: bs.source_app.clone(),
                    is_playing,
                    has_session: true,
                    position_ms,
                    duration_ms,
                    anchor_wall_ms,
                    playback_rate_x100,
                    cover_data_url: props_cache.cover_data_url.clone(),
                    cover_unchanged: false,
                };
                emit_media_snapshot(&app, &state, &mut last_emitted, next);
            }
        }

        // 4. 事件阻塞等待：播放中每 2.5s 做一次本地轻量时间轴校准（捕捉不主动触发 TimelinePropertiesChanged 的播放器拖进度/缓冲），静止时 8s 低频休眠
        let wait_dur = if let Some(retry_at) = props_cache.next_cover_retry_at {
            retry_at
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(80))
        } else if last_emitted.is_playing && bound_session.is_some() {
            Duration::from_millis(2500)
        } else {
            Duration::from_secs(8)
        };

        let first_signal = match rx.recv_timeout(wait_dur) {
            Ok(sig) => Some(sig),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                // 低频健康检查：仅做本地轻量会话权重/播放状态校验，绝不重复 RequestAsync 或 TryGetMediaPropertiesAsync
                sessions_dirty = true;
                if bound_session.is_some() {
                    state_dirty = true;
                }
                None
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };

        let mut handle_signal = |sig: SmtcSignal| -> bool {
            match sig {
                SmtcSignal::Shutdown => return true,
                SmtcSignal::SessionsChanged => {
                    sessions_dirty = true;
                }
                SmtcSignal::MediaPropertiesChanged => {
                    props_dirty = true;
                    state_dirty = true;
                }
                SmtcSignal::PlaybackOrTimelineChanged => {
                    // 部分播放器切歌/切源时先触发 PlaybackInfoChanged，顺带标记状态刷新
                    state_dirty = true;
                }
                SmtcSignal::Control { action, reply } => {
                    let ok = if let Some(ref bs) = bound_session {
                        let res = match action {
                            "play_pause" => bs
                                .session
                                .TryTogglePlayPauseAsync()
                                .and_then(|op| op.get()),
                            "next" => bs.session.TrySkipNextAsync().and_then(|op| op.get()),
                            "prev" => bs.session.TrySkipPreviousAsync().and_then(|op| op.get()),
                            _ => Ok(false),
                        };
                        res.unwrap_or(false)
                    } else {
                        false
                    };
                    let _ = reply.send(ok);
                    state_dirty = true;
                }
                SmtcSignal::Seek { position_ms, reply } => {
                    let ok = if let Some(ref bs) = bound_session {
                        let (start_ticks, end_ticks) = bs
                            .session
                            .GetTimelineProperties()
                            .ok()
                            .map(|tl| {
                                let s = tl.StartTime().map(|t| t.Duration.max(0)).unwrap_or(0);
                                let e = tl.EndTime().map(|t| t.Duration.max(0)).unwrap_or(0);
                                (s, e)
                            })
                            .unwrap_or((0, 0));
                        let req_ticks = start_ticks
                            .saturating_add((position_ms as i64).saturating_mul(10_000));
                        let clamped = if end_ticks > start_ticks {
                            req_ticks.clamp(start_ticks, end_ticks)
                        } else {
                            req_ticks.max(0)
                        };
                        let res = bs
                            .session
                            .TryChangePlaybackPositionAsync(clamped)
                            .and_then(|op| op.get())
                            .unwrap_or(false);
                        if res {
                            clock.on_seek(position_ms, current_unix_ms());
                        }
                        res
                    } else {
                        false
                    };
                    let _ = reply.send(ok);
                    state_dirty = true;
                }
            }
            false
        };

        if let Some(sig) = first_signal {
            if handle_signal(sig) {
                break;
            }
            // 短暂合并 45ms 内的切歌事件风暴（Apple Music 切一首歌会连发 3~5 次回调）
            let coalesce_until = Instant::now() + Duration::from_millis(45);
            loop {
                let rem = coalesce_until.saturating_duration_since(Instant::now());
                if rem.is_zero() {
                    break;
                }
                match rx.recv_timeout(rem) {
                    Ok(more) => {
                        if handle_signal(more) {
                            return;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => break,
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
            }
        }
    }
}

/// 启动事件驱动 Windows SMTC 媒体监听线程（单实例 SessionManager + 自动反注册事件，彻底杜绝 WinRT 线程与句柄泄漏）
pub fn spawn_media_poller(app: AppHandle, state: Arc<MusicState>) {
    let (tx, rx) = mpsc::channel::<SmtcSignal>();
    if let Ok(mut guard) = state.smtc_tx.lock() {
        *guard = Some(tx.clone());
    }

    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .name("key-combo-smtc".into())
            .spawn(move || {
                run_smtc_event_loop(app, state, tx, rx);
            })
            .ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (app, state, tx, rx);
    }
}

/// 20 段对数中心频率表（65 Hz 低频鼓点 -> 10.5 kHz 空气泛音）
const BAND_FREQS: [f32; BAND_COUNT] = [
    65.0, 92.0, 130.0, 180.0, 245.0, 330.0, 440.0, 580.0, 760.0, 990.0, 1290.0, 1680.0, 2180.0,
    2820.0, 3650.0, 4700.0, 6000.0, 7500.0, 9000.0, 10500.0,
];

#[cfg(windows)]
fn precompute_goertzel_coeffs(sample_rate: f32) -> ([f32; BAND_COUNT], [f32; BAND_COUNT]) {
    let mut coeffs = [0.0f32; BAND_COUNT];
    let mut tilts = [0.0f32; BAND_COUNT];
    for (b, &freq) in BAND_FREQS.iter().enumerate() {
        let clamped_freq = freq.min(sample_rate * 0.45);
        let omega = 2.0 * std::f32::consts::PI * clamped_freq / sample_rate;
        coeffs[b] = 2.0 * omega.cos();
        tilts[b] = 0.85 + (b as f32 / (BAND_COUNT as f32 - 1.0)) * 1.45;
    }
    (coeffs, tilts)
}

/// 对 512 采样 Hann 窗帧用预计算 Goertzel 系数提取 20 段对数频谱（零重复 cos 计算）
#[cfg(windows)]
fn compute_log_spectrum(
    samples: &[f32; FFT_WINDOW],
    hann: &[f32; FFT_WINDOW],
    coeffs: &[f32; BAND_COUNT],
    tilts: &[f32; BAND_COUNT],
) -> [f32; BAND_COUNT] {
    let mut out = [0.0f32; BAND_COUNT];
    let inv_norm = 1.0 / (FFT_WINDOW as f32 * 0.25);

    // 预先乘好窗函数，避免 20 个频段重复乘 hann[i]
    let mut windowed = [0.0f32; FFT_WINDOW];
    for i in 0..FFT_WINDOW {
        windowed[i] = samples[i] * hann[i];
    }

    for b in 0..BAND_COUNT {
        let coeff = coeffs[b];
        let mut s_prev = 0.0f32;
        let mut s_prev2 = 0.0f32;
        for &w in &windowed {
            let s = w + coeff * s_prev - s_prev2;
            s_prev2 = s_prev;
            s_prev = s;
        }
        let power = (s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2).max(0.0);
        let mag = power.sqrt() * inv_norm;
        out[b] = (mag * tilts[b]).powf(0.68);
    }
    out
}

#[cfg(windows)]
fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(windows)]
unsafe fn read_endpoint_id(device: &windows::Win32::Media::Audio::IMMDevice) -> Option<String> {
    let id_ptr = device.GetId().ok()?;
    let text = id_ptr.to_string().ok();
    CoTaskMemFree(Some(id_ptr.0 as *const c_void));
    text
}

#[cfg(windows)]
fn run_wasapi_loopback_session(
    app: &AppHandle,
    state: &Arc<MusicState>,
) -> Result<bool, String> {
    let media_playing = &state.media_playing;
    let hud_visible = &state.hud_visible;
    let spectrum_needed = &state.spectrum_needed;
    let self_ambience_active = &state.self_ambience_active;
    let last_key_audio_ms = &state.last_key_audio_ms;

    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
        let active_device_id = read_endpoint_id(&device);
        let audio_client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| e.to_string())?;

        let fmt_ptr = audio_client.GetMixFormat().map_err(|e| e.to_string())?;
        let fmt = *fmt_ptr;
        let channels = fmt.nChannels.max(1) as usize;
        let sample_rate = fmt.nSamplesPerSec.max(8000) as f32;
        let bits = fmt.wBitsPerSample;

        let is_float = if fmt.wFormatTag == 3 {
            true
        } else if fmt.wFormatTag == 0xFFFE {
            let ext = &*(fmt_ptr as *const WAVEFORMATEXTENSIBLE);
            let sub = ext.SubFormat;
            sub.data1 == 3
        } else {
            false
        };

        let init_res = audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            500_000,
            0,
            fmt_ptr,
            None,
        );
        CoTaskMemFree(Some(fmt_ptr as *const c_void));
        init_res.map_err(|e| e.to_string())?;

        let capture: IAudioCaptureClient =
            audio_client.GetService().map_err(|e| e.to_string())?;
        audio_client.Start().map_err(|e| e.to_string())?;

        let mut hann = [0.0f32; FFT_WINDOW];
        for (i, slot) in hann.iter_mut().enumerate() {
            let phase = (2.0 * std::f32::consts::PI * i as f32) / (FFT_WINDOW as f32 - 1.0);
            *slot = 0.5 * (1.0 - phase.cos());
        }
        let (coeffs, tilts) = precompute_goertzel_coeffs(sample_rate);

        let mut ring = [0.0f32; FFT_WINDOW];
        let mut ring_pos = 0usize;
        let mut smooth = [0.0f32; BAND_COUNT];
        let mut auto_gain = 0.18f32;
        let mut active_streak: u32 = 0;
        let mut silent_streak: u32 = 0;
        let mut was_streaming = false;
        let mut device_check_tick: u32 = 0;

        loop {
            // 窗口隐藏、全屏游戏暂停或处于无需频谱的空气浮层态时，彻底停止并释放 WASAPI 捕获会话，实现 0% 音频线程占用
            if !hud_visible.load(Ordering::Relaxed) || !spectrum_needed.load(Ordering::Relaxed) {
                if was_streaming {
                    let _ = app.emit(
                        "audio-spectrum",
                        AudioSpectrumPayload {
                            bands: [0; BAND_COUNT],
                            active: false,
                        },
                    );
                }
                let _ = audio_client.Stop();
                return Ok(false);
            }

            // 周期性比对系统默认音频输出设备 ID：切蓝牙耳机/拔插扬声器时自动热重连，杜绝频谱假死
            device_check_tick = device_check_tick.wrapping_add(1);
            if device_check_tick % 55 == 0 {
                if let Ok(cur_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                    let cur_id = read_endpoint_id(&cur_dev);
                    if cur_id != active_device_id {
                        let _ = audio_client.Stop();
                        return Ok(true);
                    }
                }
            }

            // 静默且未放歌时自动降频至 120ms 轮询，减少 CPU 唤醒；有声时恢复 30ms 流畅度
            let poll_ms = if !was_streaming && !media_playing.load(Ordering::Relaxed) && silent_streak >= 24 {
                120
            } else {
                30
            };
            std::thread::sleep(Duration::from_millis(poll_ms));

            let mut frame_rms_acc = 0.0f32;
            let mut frame_samples = 0u32;

            loop {
                let packet_len = capture.GetNextPacketSize().map_err(|e| e.to_string())?;
                if packet_len == 0 {
                    break;
                }

                let mut data_ptr = std::ptr::null_mut();
                let mut num_frames = 0u32;
                let mut flags = 0u32;
                capture
                    .GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
                    .map_err(|e| e.to_string())?;

                let silent =
                    (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 || data_ptr.is_null();
                if silent {
                    for _ in 0..num_frames {
                        ring[ring_pos] = 0.0;
                        ring_pos = (ring_pos + 1) % FFT_WINDOW;
                    }
                } else if is_float && bits == 32 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const f32,
                        num_frames as usize * channels,
                    );
                    for frame in slice.chunks_exact(channels) {
                        let mut mono = 0.0f32;
                        for &s in frame {
                            mono += s;
                        }
                        mono /= channels as f32;
                        frame_rms_acc += mono * mono;
                        frame_samples += 1;
                        ring[ring_pos] = mono;
                        ring_pos = (ring_pos + 1) % FFT_WINDOW;
                    }
                } else if bits == 16 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const i16,
                        num_frames as usize * channels,
                    );
                    for frame in slice.chunks_exact(channels) {
                        let mut mono = 0.0f32;
                        for &s in frame {
                            mono += s as f32 / 32768.0;
                        }
                        mono /= channels as f32;
                        frame_rms_acc += mono * mono;
                        frame_samples += 1;
                        ring[ring_pos] = mono;
                        ring_pos = (ring_pos + 1) % FFT_WINDOW;
                    }
                }

                capture
                    .ReleaseBuffer(num_frames)
                    .map_err(|e| e.to_string())?;
            }

            let rms = if frame_samples > 0 {
                (frame_rms_acc / frame_samples as f32).sqrt()
            } else {
                0.0
            };

            let smtc_playing = media_playing.load(Ordering::Relaxed);
            // 防自激保护：无外部 SMTC 播放时，屏蔽本进程自身细雨/黑胶底噪与连续高速敲键混响，避免误亮频谱和误触发爵士避让
            let own_ambience = self_ambience_active.load(Ordering::Relaxed);
            let recent_own_key = !smtc_playing
                && now_unix_ms().saturating_sub(last_key_audio_ms.load(Ordering::Relaxed)) < 480;

            if rms > 0.0022 {
                if smtc_playing || (!own_ambience && (!recent_own_key || was_streaming)) {
                    active_streak = active_streak.saturating_add(1);
                }
                silent_streak = 0;
            } else {
                silent_streak = silent_streak.saturating_add(1);
                if silent_streak >= 16 {
                    active_streak = 0;
                }
            }

            let stream_active =
                (smtc_playing && silent_streak < 18) || (!own_ambience && active_streak >= 12);

            if !stream_active {
                if was_streaming {
                    was_streaming = false;
                    smooth.fill(0.0);
                    let _ = app.emit(
                        "audio-spectrum",
                        AudioSpectrumPayload {
                            bands: [0; BAND_COUNT],
                            active: false,
                        },
                    );
                }
                continue;
            }

            was_streaming = true;

            let mut linear = [0.0f32; FFT_WINDOW];
            let first_len = FFT_WINDOW - ring_pos;
            linear[..first_len].copy_from_slice(&ring[ring_pos..]);
            linear[first_len..].copy_from_slice(&ring[..ring_pos]);

            let raw = compute_log_spectrum(&linear, &hann, &coeffs, &tilts);
            let frame_peak = raw.iter().copied().fold(0.001f32, f32::max);
            auto_gain = (auto_gain * 0.96 + frame_peak.max(0.08) * 0.04).clamp(0.08, 0.95);

            let mut bands = [0u8; BAND_COUNT];
            for i in 0..BAND_COUNT {
                let norm = (raw[i] / (auto_gain * 1.15)).clamp(0.0, 1.0);
                let prev = smooth[i];
                let next = if norm > prev {
                    prev * 0.42 + norm * 0.58
                } else {
                    prev * 0.74 + norm * 0.26
                };
                smooth[i] = next;
                bands[i] = (next * 100.0).round().clamp(0.0, 100.0) as u8;
            }

            let _ = app.emit(
                "audio-spectrum",
                AudioSpectrumPayload {
                    bands,
                    active: true,
                },
            );
        }
    }
}

/// 启动 WASAPI Loopback 实时频谱守护线程（支持切耳机热重连 + 自身音效防自激 + 隐藏/全屏休眠）
pub fn spawn_wasapi_spectrum(app: AppHandle, state: Arc<MusicState>) {
    #[cfg(windows)]
    {
        std::thread::Builder::new()
            .name("key-combo-wasapi".into())
            .spawn(move || {
                let _com = ComGuard::init_mta();
                loop {
                    if !state.hud_visible.load(Ordering::Relaxed)
                        || !state.spectrum_needed.load(Ordering::Relaxed)
                    {
                        std::thread::sleep(Duration::from_millis(250));
                        continue;
                    }
                    match run_wasapi_loopback_session(&app, &state) {
                        Ok(true) => {
                            // 检测到系统默认播放设备切换（如连接蓝牙耳机），立即热重连
                            std::thread::sleep(Duration::from_millis(120));
                        }
                        Ok(false) => {
                            // 因隐藏主动退出时短睡后检查可见性
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Err(_) => {
                            // 音频设备重置时退避 1.5 秒重连
                            std::thread::sleep(Duration::from_millis(1500));
                        }
                    }
                }
            })
            .ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (app, state);
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::{parse_artist_and_album, PlaybackClock};

    const NOW: u64 = 1_700_000_000_000;
    const DURATION: u64 = 240_000;

    fn update(
        clock: &mut PlaybackClock,
        track: &str,
        track_changed: u64,
        playing: bool,
        rate: u32,
        position: u64,
        updated: u64,
        now: u64,
    ) -> (u64, u64) {
        clock.update(
            "Apple Music",
            track,
            track_changed,
            playing,
            rate,
            position,
            DURATION,
            updated,
            now,
        )
    }

    #[test]
    fn parse_artist_and_album_handles_em_dash_and_explicit_album() {
        assert_eq!(parse_artist_and_album("Artist — Album", ""), ("Artist".into(), "Album".into()));
        assert_eq!(parse_artist_and_album("Artist — Embedded", "Explicit"), ("Artist".into(), "Explicit".into()));
        assert_eq!(parse_artist_and_album("Artist", "Album"), ("Artist".into(), "Album".into()));
    }

    #[test]
    fn apple_music_mid_track_takeover_applies_half_second_bias() {
        let mut clock = PlaybackClock::default();
        let (pos, _) = update(&mut clock, "one", NOW, true, 100, 12_000, 0, NOW);
        assert_eq!(pos, 12_500);
    }

    #[test]
    fn quantized_phase_lock_converges_and_small_error_does_not_reanchor() {
        let mut jitter_clock = PlaybackClock::default();
        update(&mut jitter_clock, "one", NOW, true, 100, 1_000, NOW, NOW);
        let original_anchor = jitter_clock.eff_anchor_ms;
        let original_base = jitter_clock.eff_pos_ms;
        update(&mut jitter_clock, "one", NOW, true, 100, 1_000, NOW + 100, NOW + 100);
        assert_eq!(jitter_clock.eff_anchor_ms, original_anchor);
        assert_eq!(jitter_clock.eff_pos_ms, original_base);

        let mut clock = PlaybackClock::default();
        update(&mut clock, "one", NOW, true, 100, 1_000, NOW, NOW);
        for offset in (100..=900).step_by(100) {
            let position = 1_000 + (offset / 1_000) * 1_000;
            update(&mut clock, "one", NOW, true, 100, position, NOW + offset, NOW + offset);
        }
        update(&mut clock, "one", NOW, true, 100, 2_000, NOW + 1_000, NOW + 1_000);
        assert!(clock.phase_locked);
        assert!((clock.epoch_max_ms - clock.epoch_min_ms) <= 140);

        let locked_anchor = clock.eff_anchor_ms;
        let mut previous = clock.extrapolate_ms(NOW + 1_000, DURATION);
        for offset in (1_100..=2_000).step_by(100) {
            let position = 1_000 + (offset / 1_000) * 1_000;
            update(&mut clock, "one", NOW, true, 100, position, NOW + offset, NOW + offset);
            let next = clock.extrapolate_ms(NOW + offset, DURATION);
            assert!(next >= previous);
            assert_eq!(clock.eff_anchor_ms, locked_anchor);
            previous = next;
        }
    }

    #[test]
    fn true_seek_jumps_and_track_switch_rejects_stale_timeline() {
        let mut clock = PlaybackClock::default();
        update(&mut clock, "one", NOW, true, 100, 1_000, NOW, NOW);
        let (seek_pos, _) = update(&mut clock, "one", NOW, true, 100, 8_000, NOW + 500, NOW + 500);
        assert!((8_000..=9_000).contains(&seek_pos));
        let (new_track_pos, _) = update(&mut clock, "two", NOW + 2_000, true, 100, 99_000, NOW + 500, NOW + 2_000);
        assert_eq!(new_track_pos, 0);
    }

    #[test]
    fn pause_freezes_resume_continues_and_rate_change_reanchors() {
        let mut clock = PlaybackClock::default();
        update(&mut clock, "one", NOW, true, 100, 5_000, NOW, NOW);
        let (paused_pos, paused_anchor) = update(&mut clock, "one", NOW, false, 100, 5_000, NOW, NOW + 1_000);
        let frozen = clock.extrapolate_ms(NOW + 8_000, DURATION);
        assert_eq!(frozen, paused_pos);
        update(&mut clock, "one", NOW, true, 100, 5_000, NOW + 1_000, NOW + 2_000);
        let resumed = clock.extrapolate_ms(NOW + 3_000, DURATION);
        assert!((resumed as i64 - paused_pos as i64 - 1_000).abs() < 30);
        assert!(paused_anchor <= clock.eff_anchor_ms);
        let before_rate = clock.extrapolate_ms(NOW + 3_000, DURATION);
        update(&mut clock, "one", NOW, true, 150, 5_000, NOW + 3_000, NOW + 3_000);
        let after_rate = clock.extrapolate_ms(NOW + 3_100, DURATION);
        assert!((after_rate as i64 - before_rate as i64 - 150).abs() < 30);
    }
}
