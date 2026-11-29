use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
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
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

const BAND_COUNT: usize = 20;
const FFT_WINDOW: usize = 512;
#[cfg(windows)]
const WINRT_UNIX_EPOCH_TICKS: i64 = 116_444_736_000_000_000;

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
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioSpectrumPayload {
    /// 20 段对数频率能量（0..=100）
    pub bands: Vec<u8>,
    /// 持续音频流检测（过滤单次短促敲键声，仅真实音乐/视频触发频谱态）
    pub active: bool,
}

pub struct MusicState {
    pub current_media: Mutex<MediaInfoPayload>,
    pub media_playing: Arc<AtomicBool>,
}

impl Default for MusicState {
    fn default() -> Self {
        Self {
            current_media: Mutex::new(MediaInfoPayload::default()),
            media_playing: Arc::new(AtomicBool::new(false)),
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

#[cfg(windows)]
fn detect_image_mime(bytes: &[u8]) -> &'static str {
    if bytes.len() >= 8 && &bytes[0..8] == b"\x89PNG\r\n\x1a\n" {
        "image/png"
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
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
    } else if app_id_lower.contains("cider") {
        "Cider".into()
    } else if app_id_lower.contains("foobar") {
        "foobar2000".into()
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
        || app_id.contains("music")
        || app_id.contains("foobar")
        || app_id.contains("cider")
        || app_id.contains("tidal")
    {
        score += 30;
    }
    score
}

/// 遍历全部 SMTC 会话并按权重选出最佳音乐会话（优先锁定正在播放的 Apple Music）
#[cfg(windows)]
fn select_best_smtc_session() -> Option<GlobalSystemMediaTransportControlsSession> {
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .ok()?
        .get()
        .ok()?;

    if let Ok(sessions) = mgr.GetSessions() {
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
            return Some(s);
        }
    }

    mgr.GetCurrentSession().ok()
}

#[cfg(windows)]
fn read_thumbnail_data_url(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<String> {
    let thumb_ref = props.Thumbnail().ok()?;
    let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as usize;
    if size == 0 || size > 1_048_576 {
        return None;
    }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()? as usize;
    if loaded == 0 {
        return None;
    }
    let mut bytes = vec![0u8; loaded];
    reader.ReadBytes(&mut bytes).ok()?;
    let mime = detect_image_mime(&bytes);
    Some(format!("data:{mime};base64,{}", base64_encode(&bytes)))
}

#[cfg(windows)]
fn read_media_info_with_cover_cache(
    cached_track_key: &mut String,
    cached_cover: &mut Option<String>,
) -> MediaInfoPayload {
    let Some(session) = select_best_smtc_session() else {
        cached_track_key.clear();
        *cached_cover = None;
        return MediaInfoPayload::default();
    };

    let app_id_lower = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let source_app = friendly_source_name(&app_id_lower);

    let is_playing = session
        .GetPlaybackInfo()
        .ok()
        .and_then(|info| info.PlaybackStatus().ok())
        .map(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
        .unwrap_or(false);

    let (position_ms, duration_ms, anchor_wall_ms) = session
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
        .unwrap_or((0, 0, 0));

    let props_opt = session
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

    // 仅在切歌或封面缺失时读取一次 Thumbnail，避免每秒重复解码图片
    let track_key = format!("{source_app}|{title}|{artist}|{album}");
    if track_key != *cached_track_key || (cached_cover.is_none() && !title.is_empty()) {
        *cached_track_key = track_key;
        *cached_cover = props_opt.as_ref().and_then(read_thumbnail_data_url);
    }

    MediaInfoPayload {
        title,
        artist,
        album,
        source_app,
        is_playing,
        has_session: true,
        position_ms,
        duration_ms,
        anchor_wall_ms,
        cover_data_url: cached_cover.clone(),
    }
}

#[cfg(not(windows))]
fn read_media_info_with_cover_cache(
    _cached_track_key: &mut String,
    _cached_cover: &mut Option<String>,
) -> MediaInfoPayload {
    MediaInfoPayload::default()
}

#[cfg(windows)]
pub fn control_media_transport(action: &str) -> bool {
    let cmd = action.to_string();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Some(session) = select_best_smtc_session() else {
            return false;
        };
        let res = match cmd.as_str() {
            "play_pause" => session.TryTogglePlayPauseAsync().and_then(|op| op.get()),
            "next" => session.TrySkipNextAsync().and_then(|op| op.get()),
            "prev" => session.TrySkipPreviousAsync().and_then(|op| op.get()),
            _ => return false,
        };
        res.unwrap_or(false)
    })
    .join()
    .unwrap_or(false)
}

#[cfg(not(windows))]
pub fn control_media_transport(_action: &str) -> bool {
    false
}

/// 启动 Windows SMTC 正在播放媒体状态监听线程（优先锁定 Apple Music，带封面缓存）
pub fn spawn_media_poller(app: AppHandle, state: Arc<MusicState>) {
    std::thread::Builder::new()
        .name("key-combo-smtc".into())
        .spawn(move || {
            #[cfg(windows)]
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }

            let mut last = MediaInfoPayload::default();
            let mut cached_track_key = String::new();
            let mut cached_cover: Option<String> = None;

            loop {
                let next = read_media_info_with_cover_cache(&mut cached_track_key, &mut cached_cover);
                state.media_playing.store(next.is_playing, Ordering::Relaxed);
                if next != last {
                    if let Ok(mut guard) = state.current_media.lock() {
                        *guard = next.clone();
                    }
                    let _ = app.emit("media-info", &next);
                    last = next;
                }
                std::thread::sleep(Duration::from_millis(850));
            }
        })
        .ok();
}

/// 20 段对数中心频率表（65 Hz 低频鼓点 -> 10.5 kHz 空气泛音）
const BAND_FREQS: [f32; BAND_COUNT] = [
    65.0, 92.0, 130.0, 180.0, 245.0, 330.0, 440.0, 580.0, 760.0, 990.0, 1290.0, 1680.0, 2180.0,
    2820.0, 3650.0, 4700.0, 6000.0, 7500.0, 9000.0, 10500.0,
];

/// 对 512 采样 Hann 窗帧用 Goertzel 算法提取 20 段对数频谱（零外部 FFT 依赖，CPU 占用极低）
fn compute_log_spectrum(
    samples: &[f32; FFT_WINDOW],
    sample_rate: f32,
    hann: &[f32; FFT_WINDOW],
) -> [f32; BAND_COUNT] {
    let mut out = [0.0f32; BAND_COUNT];
    let n = FFT_WINDOW as f32;
    for (b, &freq) in BAND_FREQS.iter().enumerate() {
        let clamped_freq = freq.min(sample_rate * 0.45);
        let omega = 2.0 * std::f32::consts::PI * clamped_freq / sample_rate;
        let coeff = 2.0 * omega.cos();
        let mut s_prev = 0.0f32;
        let mut s_prev2 = 0.0f32;
        for i in 0..FFT_WINDOW {
            let s = samples[i] * hann[i] + coeff * s_prev - s_prev2;
            s_prev2 = s_prev;
            s_prev = s;
        }
        let power = (s_prev2 * s_prev2 + s_prev * s_prev - coeff * s_prev * s_prev2).max(0.0);
        let mag = power.sqrt() / (n * 0.25);
        let tilt = 0.85 + (b as f32 / (BAND_COUNT as f32 - 1.0)) * 1.45;
        out[b] = (mag * tilt).powf(0.68);
    }
    out
}

#[cfg(windows)]
fn run_wasapi_loopback_session(
    app: &AppHandle,
    media_playing: &Arc<AtomicBool>,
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

        let mut ring = [0.0f32; FFT_WINDOW];
        let mut ring_pos = 0usize;
        let mut smooth = [0.0f32; BAND_COUNT];
        let mut auto_gain = 0.18f32;
        let mut active_streak: u32 = 0;
        let mut silent_streak: u32 = 0;
        let mut was_streaming = false;

        loop {
            std::thread::sleep(Duration::from_millis(30));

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

            let raw = compute_log_spectrum(&linear, sample_rate, &hann);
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

/// 启动 WASAPI Loopback 实时频谱守护线程（支持拔插耳机/切换默认音频设备自动重连）
pub fn spawn_wasapi_spectrum(app: AppHandle, state: Arc<MusicState>) {
    #[cfg(windows)]
    {
        let media_playing = Arc::clone(&state.media_playing);
        std::thread::Builder::new()
            .name("key-combo-wasapi".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                loop {
                    let _ = run_wasapi_loopback_session(&app, &media_playing);
                    std::thread::sleep(Duration::from_secs(2));
                }
            })
            .ok();
    }
    #[cfg(not(windows))]
    {
        let _ = (app, state);
    }
}
