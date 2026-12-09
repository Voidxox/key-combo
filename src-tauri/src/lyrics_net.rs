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
    pub match_score: i32,
    pub yrc: String,
    pub lrc: String,
    pub tlyric: String,
    pub romalrc: String,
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
        let ua = to_wide_null(concat!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) KeyCombo/",
            env!("CARGO_PKG_VERSION")
        ));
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
    alias: Vec<String>,
    #[serde(default, rename = "transNames")]
    trans_names: Vec<String>,
    #[serde(default)]
    duration: u64,
    #[serde(default)]
    artists: Vec<SearchArtist>,
}

#[derive(Deserialize)]
struct SearchArtist {
    #[serde(default)]
    name: String,
    #[serde(default)]
    alias: Vec<String>,
    #[serde(default)]
    trans: Option<String>,
}

#[derive(Deserialize)]
struct LyricRoot {
    lrc: Option<LyricField>,
    tlyric: Option<LyricField>,
    yrc: Option<LyricField>,
    romalrc: Option<LyricField>,
    yromalrc: Option<LyricField>,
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
        "/api/search/get?s={}&type=1&limit=10",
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

        // 汇总歌名及全部多语言别名/译名（兼容 Apple Music 国区罗马音/英文/中文译名）
        let mut title_forms: Vec<String> = Vec::with_capacity(1 + song.alias.len() + song.trans_names.len());
        let main_title_norm = normalize_token(&song.name);
        if !main_title_norm.is_empty() {
            title_forms.push(main_title_norm);
        }
        for al in song.alias.iter().chain(song.trans_names.iter()) {
            let n = normalize_token(al);
            if !n.is_empty() {
                title_forms.push(n);
            }
        }

        // 汇总歌手原名、别名与中文译名（例如 "青山テルマ" <-> "青山黛玛" / "Thelma Aoyama"）
        let mut artist_forms: Vec<String> = Vec::new();
        let joined_norm = normalize_token(&artist_joined);
        if !joined_norm.is_empty() {
            artist_forms.push(joined_norm);
        }
        for a in &song.artists {
            let n = normalize_token(&a.name);
            if !n.is_empty() {
                artist_forms.push(n);
            }
            for al in &a.alias {
                let an = normalize_token(al);
                if !an.is_empty() {
                    artist_forms.push(an);
                }
            }
            if let Some(ref tr) = a.trans {
                let tn = normalize_token(tr);
                if !tn.is_empty() {
                    artist_forms.push(tn);
                }
            }
        }

        let dur_s = (song.duration / 1000) as u32;
        let dur_diff = if duration_secs > 10 && dur_s > 10 {
            (dur_s as i32 - duration_secs as i32).abs()
        } else {
            0
        };

        let mut score: i32 = 0;
        if !norm_title.is_empty() {
            if title_forms.iter().any(|t| t == &norm_title) {
                score += 65;
            } else if title_forms
                .iter()
                .any(|t| t.contains(&norm_title) || norm_title.contains(t.as_str()))
            {
                score += 34;
            } else if dur_diff <= 1 {
                // 跨语种标题（如 "Nandomo" vs "何度も" 无别名时），若时长 1s 内吻合且网易云搜索返回靠前，仅轻罚不直接抹杀
                score -= 12;
            } else {
                score -= 48;
            }
        }

        if !norm_artist.is_empty() && !artist_forms.is_empty() {
            if artist_forms.iter().any(|a| a == &norm_artist) {
                score += 45;
            } else if artist_forms
                .iter()
                .any(|a| a.contains(&norm_artist) || norm_artist.contains(a.as_str()))
            {
                score += 26;
            } else if dur_diff <= 1 {
                score -= 6;
            } else {
                score -= 20;
            }
        }

        // 严控版本时长误差：1 秒内高奖，超过 6 秒重罚，超过 12 秒淘汰（杜绝 Live / Radio Edit / DJ 错版压过原版）
        if dur_diff <= 1 {
            score += 28;
        } else if dur_diff <= 2 {
            score += 20;
        } else if dur_diff <= 4 {
            score += 8;
        } else if dur_diff > 12 {
            score -= 95;
        } else {
            score -= (dur_diff - 3) * 8;
        }

        // 过滤明显翻唱/现场/伴奏/加速/DJ 噪声（除非原曲标题本身就含这些词）
        let name_lower = song.name.to_lowercase();
        let orig_lower = title.to_lowercase();
        for noisy in [
            "伴奏",
            "翻唱",
            "cover",
            "dj",
            "remix",
            "原唱",
            "live",
            "现场",
            "演唱会",
            "纯音乐",
            "sped up",
            "slowed",
            "吉他版",
            "钢琴版",
        ] {
            if name_lower.contains(noisy) && !orig_lower.contains(noisy) {
                score -= 34;
            }
        }

        if score >= 25 {
            scored.push((score, song, artist_joined));
        }
    }

    scored.sort_by(|a, b| b.0.cmp(&a.0));

    let mut results = Vec::new();
    for (match_score, song, artist_joined) in scored.into_iter().take(3) {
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
        let romalrc = lroot
            .romalrc
            .and_then(|f| f.lyric)
            .filter(|s| !s.trim().is_empty())
            .or_else(|| lroot.yromalrc.and_then(|f| f.lyric))
            .unwrap_or_default();

        if !yrc.trim().is_empty() || !lrc.trim().is_empty() {
            results.push(NeteaseLyricCandidate {
                id: song.id,
                name: song.name,
                artist: artist_joined,
                duration_secs: (song.duration / 1000) as u32,
                match_score,
                yrc,
                lrc,
                tlyric,
                romalrc,
            });
        }
    }

    results
}

#[cfg(test)]
mod tests {
    use super::{normalize_token, percent_encode_utf8};

    #[test]
    fn percent_encode_keeps_safe_ascii_and_encodes_utf8() {
        assert_eq!(percent_encode_utf8("AZaz09-_.~"), "AZaz09-_.~");
        assert_eq!(percent_encode_utf8("中文"), "%E4%B8%AD%E6%96%87");
    }

    #[test]
    fn normalize_token_keeps_only_lowercase_alphanumeric() {
        assert_eq!(normalize_token("Foo-中文! 42"), "foo中文42");
    }
}
