use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};

#[cfg(windows)]
use std::ffi::c_void;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
};

const MAX_LYRIC_HTTP_BYTES: usize = 256 * 1024;
const MAX_QUERY_LEN: usize = 160;

/// 请求代次计数：用户连续快速切歌时，旧代次检索在发出下一跳 HTTPS 请求前立即主动放弃，防止无效连接堆积
static SEARCH_GEN: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NeteaseLyricCandidate {
    pub id: u64,
    pub name: String,
    pub artist: String,
    pub duration_secs: u32,
    pub yrc: String,
    pub lrc: String,
    pub tlyric: String,
}

#[cfg(windows)]
struct WinHttpHandle(*mut c_void);

#[cfg(windows)]
impl WinHttpHandle {
    fn new(raw: *mut c_void) -> Option<Self> {
        if raw.is_null() {
            None
        } else {
            Some(Self(raw))
        }
    }
    fn raw(&self) -> *mut c_void {
        self.0
    }
}

#[cfg(windows)]
impl Drop for WinHttpHandle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
            self.0 = std::ptr::null_mut();
        }
    }
}

#[cfg(windows)]
fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn percent_encode_utf8(input: &str) -> String {
    let mut out = String::with_capacity(input.len() * 2);
    for &b in input.as_bytes() {
        let safe = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if safe {
            out.push(b as char);
        } else {
            use std::fmt::Write;
            let _ = write!(&mut out, "%{:02X}", b);
        }
    }
    out
}

/// 严格锁定只访问 https://music.163.com，禁止任意 URL 代理（零 SSRF 风险），并强制超时与 256KB 流式体积上限
#[cfg(windows)]
fn winhttp_get_netease_json(path_and_query: &str) -> Option<String> {
    unsafe {
        let ua = to_wide_null("Mozilla/5.0 (Windows NT 10.0; Win64; x64) KeyCombo/3.1");
        let session = WinHttpHandle::new(WinHttpOpen(
            PCWSTR(ua.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;

        let _ = WinHttpSetTimeouts(session.raw(), 3000, 3500, 3000, 4500);

        let host = to_wide_null("music.163.com");
        let connect = WinHttpHandle::new(WinHttpConnect(
            session.raw(),
            PCWSTR(host.as_ptr()),
            443,
            0,
        ))?;

        let verb = to_wide_null("GET");
        let path_w = to_wide_null(path_and_query);
        let request = WinHttpHandle::new(WinHttpOpenRequest(
            connect.raw(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(path_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;

        let headers: Vec<u16> = "Referer: https://music.163.com/\r\nAccept: application/json\r\n"
            .encode_utf16()
            .collect();

        WinHttpSendRequest(request.raw(), Some(&headers), None, 0, 0, 0).ok()?;
        WinHttpReceiveResponse(request.raw(), std::ptr::null_mut()).ok()?;

        let mut body: Vec<u8> = Vec::with_capacity(4096);
        let mut chunk = [0u8; 8192];

        loop {
            let mut avail: u32 = 0;
            WinHttpQueryDataAvailable(request.raw(), &mut avail).ok()?;
            if avail == 0 {
                break;
            }
            let remaining_cap = MAX_LYRIC_HTTP_BYTES.saturating_sub(body.len());
            if remaining_cap == 0 {
                return None;
            }
            let to_read = (avail as usize).min(chunk.len()).min(remaining_cap) as u32;
            let mut read: u32 = 0;
            WinHttpReadData(
                request.raw(),
                chunk.as_mut_ptr() as *mut c_void,
                to_read,
                &mut read,
            )
            .ok()?;
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read as usize]);
        }

        String::from_utf8(body).ok()
    }
}

#[cfg(not(windows))]
fn winhttp_get_netease_json(_path_and_query: &str) -> Option<String> {
    None
}

#[derive(Deserialize)]
struct SearchRoot {
    result: Option<SearchResult>,
}

#[derive(Deserialize)]
struct SearchResult {
    songs: Option<Vec<SearchSong>>,
}

#[derive(Deserialize)]
struct SearchSong {
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    artists: Vec<SearchArtist>,
}

#[derive(Deserialize)]
struct SearchArtist {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct LyricRoot {
    lrc: Option<LyricField>,
    tlyric: Option<LyricField>,
    yrc: Option<LyricField>,
}

#[derive(Deserialize)]
struct LyricField {
    lyric: Option<String>,
}

fn normalize_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn search_netease_candidates(
    query: &str,
    title: &str,
    artist: &str,
    duration_secs: u32,
) -> Vec<NeteaseLyricCandidate> {
    let q_trimmed = query.trim();
    if q_trimmed.is_empty() || q_trimmed.len() > MAX_QUERY_LEN {
        return Vec::new();
    }

    let my_gen = SEARCH_GEN.fetch_add(1, Ordering::SeqCst) + 1;

    let search_path = format!(
        "/api/search/get?s={}&type=1&limit=6",
        percent_encode_utf8(q_trimmed)
    );
    let Some(search_json) = winhttp_get_netease_json(&search_path) else {
        return Vec::new();
    };

    if SEARCH_GEN.load(Ordering::Relaxed) != my_gen {
        return Vec::new();
    }

    let Ok(root) = serde_json::from_str::<SearchRoot>(&search_json) else {
        return Vec::new();
    };
    let Some(songs) = root.result.and_then(|r| r.songs) else {
        return Vec::new();
    };

    let norm_title = normalize_token(title);
    let norm_artist = normalize_token(artist);

    let mut scored: Vec<(i32, SearchSong, String)> = Vec::new();
    for song in songs {
        let artist_joined = song
            .artists
            .iter()
            .map(|a| a.name.trim())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" / ");
        let c_title = normalize_token(&song.name);
        let c_artist = normalize_token(&artist_joined);
        let dur_s = (song.duration / 1000) as u32;
        let dur_diff = if duration_secs > 10 && dur_s > 10 {
            (dur_s as i32 - duration_secs as i32).abs()
        } else {
            0
        };

        let mut score: i32 = 0;
        if !norm_title.is_empty() {
            if c_title == norm_title {
                score += 65;
            } else if c_title.contains(&norm_title) || norm_title.contains(&c_title) {
                score += 32;
            } else {
                score -= 50;
            }
        }

        if !norm_artist.is_empty() && !c_artist.is_empty() {
            if c_artist == norm_artist {
                score += 45;
            } else if c_artist.contains(&norm_artist) || norm_artist.contains(&c_artist) {
                score += 24;
            } else {
                score -= 20;
            }
        }

        // 严控版本时长误差：3 秒内高奖，超过 14 秒直接重罚（防 Live / DJ / 错版）
        if dur_diff <= 2 {
            score += 20;
        } else if dur_diff <= 4 {
            score += 10;
        } else if dur_diff > 14 {
            score -= 80;
        } else {
            score -= dur_diff * 4;
        }

        // 过滤明显翻唱/伴奏/DJ 噪声（除非原曲标题本身就含这些词）
        let name_lower = song.name.to_lowercase();
        let orig_lower = title.to_lowercase();
        for noisy in ["伴奏", "翻唱", "dj", "remix", "原唱"] {
            if name_lower.contains(noisy) && !orig_lower.contains(noisy) {
                score -= 28;
            }
        }

        if score >= 15 {
            scored.push((score, song, artist_joined));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));

    let mut results = Vec::new();
    for (_, song, artist_joined) in scored.into_iter().take(2) {
        if SEARCH_GEN.load(Ordering::Relaxed) != my_gen {
            break;
        }
        let lyric_path = format!("/api/song/lyric?id={}&lv=1&tv=1&yv=1&rv=1", song.id);
        let Some(lyric_json) = winhttp_get_netease_json(&lyric_path) else {
            continue;
        };
        let Ok(lroot) = serde_json::from_str::<LyricRoot>(&lyric_json) else {
            continue;
        };

        let yrc = lroot.yrc.and_then(|f| f.lyric).unwrap_or_default();
        let lrc = lroot.lrc.and_then(|f| f.lyric).unwrap_or_default();
        let tlyric = lroot.tlyric.and_then(|f| f.lyric).unwrap_or_default();

        if !yrc.trim().is_empty() || !lrc.trim().is_empty() {
            results.push(NeteaseLyricCandidate {
                id: song.id,
                name: song.name,
                artist: artist_joined,
                duration_secs: (song.duration / 1000) as u32,
                yrc,
                lrc,
                tlyric,
            });
        }
    }

    results
}
