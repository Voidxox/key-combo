use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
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
    pub cover_data_url: Option<String>,
    /// 为 true 时表示封面与上一帧完全一致，前端复用本地已缓存封面，避免每次进度更新重复经 IPC 序列化数百 KB Base64
    pub cover_unchanged: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSpectrumPayload {
    /// 20 段对数频率能量（0..=100）
    pub bands: Vec<u8>,
    /// 持续音频流检测（过滤单次短促敲键声，仅真实音乐/视频触发频谱态）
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
    Shutdown,
}

pub struct MusicState {
    pub current_media: Mutex<MediaInfoPayload>,
    pub media_playing: Arc<AtomicBool>,
    /// 窗口可见且未被全屏游戏暂停时为 true；隐藏到托盘或全屏时为 false，自动休眠 WASAPI Loopback
    pub hud_visible: Arc<AtomicBool>,
    smtc_tx: Mutex<Option<Sender<SmtcSignal>>>,
}

impl Default for MusicState {
    fn default() -> Self {
        Self {
            current_media: Mutex::new(MediaInfoPayload::default()),
            media_playing: Arc::new(AtomicBool::new(false)),
            hud_visible: Arc::new(AtomicBool::new(true)),
            smtc_tx: Mutex::new(None),
        }
    }
}

impl MusicState {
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
fn score_session(session: &GlobalSystemMediaTransportControlsSession) -> i32 {
    let app_id = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let status = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|i| i.PlaybackStatus().ok());

    let mut score = 0;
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
fn pick_best_session_from_mgr(
    mgr: &GlobalSystemMediaTransportControlsSessionManager,
) -> Result<Option<GlobalSystemMediaTransportControlsSession>, windows::core::Error> {
    let sessions = mgr.GetSessions()?;
    let count = sessions.Size().unwrap_or(0);
    let mut best: Option<(i32, GlobalSystemMediaTransportControlsSession)> = None;
    for i in 0..count {
        if let Ok(s) = sessions.GetAt(i) {
            let sc = score_session(&s);
            if best.as_ref().map(|(b, _)| sc > *b).unwrap_or(true) {
                best = Some((sc, s));
            }
        }
    }
    if let Some((_, s)) = best {
        return Ok(Some(s));
    }
    Ok(mgr.GetCurrentSession().ok())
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
fn read_is_playing(session: &GlobalSystemMediaTransportControlsSession) -> bool {
    session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false)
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
    track_changed_at: Option<Instant>,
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
        props_cache.track_changed_at = Some(Instant::now());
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
                    Ok(SmtcSignal::Control { reply, .. }) => {
                        let _ = reply.send(false);
                    }
                    _ => {}
                }
                continue;
            }
            sessions_dirty = true;
        }

        // 2. 会话列表变化时重选最佳会话（保持绑定同一会话避免重复订阅）
        if sessions_dirty {
            sessions_dirty = false;
            if let Some(ref mgr_wrap) = bound_mgr {
                match pick_best_session_from_mgr(&mgr_wrap.mgr) {
                    Ok(Some(candidate)) => {
                        let cand_app_id = candidate
                            .SourceAppUserModelId()
                            .map(|s| s.to_string_lossy().to_lowercase())
                            .unwrap_or_default();
                        let same = bound_session.as_ref().map(|b| {
                            if b.session == candidate {
                                true
                            } else {
                                !cand_app_id.is_empty()
                                    && b.app_id_lower == cand_app_id
                                    && b.session.GetPlaybackInfo().is_ok()
                            }
                        }).unwrap_or(false);
                        if !same {
                            // 先释放旧会话事件订阅，再绑定新会话
                            drop(bound_session.take());
                            props_cache = CachedTrackProps::default();
                            bound_session = Some(BoundSession::bind(candidate, &tx));
                            props_dirty = true;
                            state_dirty = true;
                        }
                    }
                    Ok(None) => {
                        if bound_session.is_some() {
                            bound_session = None;
                            props_cache = CachedTrackProps::default();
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
                let is_playing = read_is_playing(&bs.session);
                let (mut position_ms, duration_ms, mut anchor_wall_ms) = read_timeline(&bs.session);

                // 切歌防跳帧护栏：切歌后 750ms 内若 SMTC 时间轴尚未刷新（仍携带上一首歌的旧进度 > 12s），暂归零防止闪现尾句
                if let Some(changed_at) = props_cache.track_changed_at {
                    if changed_at.elapsed() < Duration::from_millis(750)
                        && position_ms > 12_000
                        && anchor_wall_ms.saturating_add(1500) < props_cache.track_changed_wall_ms
                    {
                        position_ms = 0;
                        anchor_wall_ms = current_unix_ms();
                    }
                }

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
                    cover_data_url: props_cache.cover_data_url.clone(),
                    cover_unchanged: false,
                };
                emit_media_snapshot(&app, &state, &mut last_emitted, next);
            }
        }

        // 4. 完全事件阻塞等待：平时 0% CPU 休眠；仅在封面延迟补拉或 8 秒低频健康检查时唤醒
        let wait_dur = if let Some(retry_at) = props_cache.next_cover_retry_at {
            retry_at
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(80))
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
fn run_wasapi_loopback_session(
    app: &AppHandle,
    media_playing: &Arc<AtomicBool>,
    hud_visible: &Arc<AtomicBool>,
) -> Result<(), String> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(|e| e.to_string())?;
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| e.to_string())?;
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

        loop {
            // 窗口隐藏到托盘或全屏游戏时，彻底停止并释放 WASAPI 捕获会话，实现 0% 音频线程占用
            if !hud_visible.load(Ordering::Relaxed) {
                if was_streaming {
                    let _ = app.emit(
                        "audio-spectrum",
                        AudioSpectrumPayload {
                            bands: vec![0; BAND_COUNT],
                            active: false,
                        },
                    );
                }
                let _ = audio_client.Stop();
                return Ok(());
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

            if rms > 0.0022 {
                active_streak = active_streak.saturating_add(1);
                silent_streak = 0;
            } else {
                silent_streak = silent_streak.saturating_add(1);
                if silent_streak >= 16 {
                    active_streak = 0;
                }
            }

            let smtc_playing = media_playing.load(Ordering::Relaxed);
            let stream_active = (smtc_playing && silent_streak < 18) || active_streak >= 12;

            if !stream_active {
                if was_streaming {
                    was_streaming = false;
                    smooth.fill(0.0);
                    let _ = app.emit(
                        "audio-spectrum",
                        AudioSpectrumPayload {
                            bands: vec![0; BAND_COUNT],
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

            let mut bands = Vec::with_capacity(BAND_COUNT);
            for i in 0..BAND_COUNT {
                let norm = (raw[i] / (auto_gain * 1.15)).clamp(0.0, 1.0);
                let prev = smooth[i];
                let next = if norm > prev {
                    prev * 0.42 + norm * 0.58
                } else {
                    prev * 0.74 + norm * 0.26
                };
                smooth[i] = next;
                bands.push((next * 100.0).round().clamp(0.0, 100.0) as u8);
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

/// 启动 WASAPI Loopback 实时频谱守护线程（支持拔插耳机自动重连 + 隐藏/全屏时自动休眠释放句柄）
pub fn spawn_wasapi_spectrum(app: AppHandle, state: Arc<MusicState>) {
    #[cfg(windows)]
    {
        let media_playing = Arc::clone(&state.media_playing);
        let hud_visible = Arc::clone(&state.hud_visible);
        std::thread::Builder::new()
            .name("key-combo-wasapi".into())
            .spawn(move || {
                let _com = ComGuard::init_mta();
                loop {
                    if !hud_visible.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(250));
                        continue;
                    }
                    match run_wasapi_loopback_session(&app, &media_playing, &hud_visible) {
                        Ok(()) => {
                            // 因隐藏主动退出时短睡后检查可见性
                            std::thread::sleep(Duration::from_millis(250));
                        }
                        Err(_) => {
                            // 音频设备切换/拔插耳机时退避 2 秒重连
                            std::thread::sleep(Duration::from_secs(2));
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
