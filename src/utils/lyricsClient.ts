import { invoke } from "@tauri-apps/api/core";

/**
 * 轻量开源同步歌词客户端（LRCLIB 免 Key 只读接口 + 本地 LRU 缓存 + Windows 原生自动繁转简 + 双语合并 + 间奏感知）
 * 仅在检测到新歌名时联网查询一次 LRC 时间轴歌词，同一首歌命中本地缓存后零网络请求；绝不上传任何用户输入。
 */

export interface LyricLine {
  time: number; // 秒
  text: string;
  subText?: string; // 同时间戳双语译文（如外语原文 + 中文翻译）
}

export interface LyricSnapshot {
  index: number;
  current: string;
  subText: string;
  next: string;
  lineDuration: number;
  isInterlude: boolean;
}

const CACHE_KEY = "keycombo:lrcCache:v4";
const OFFSET_KEY = "keycombo:lrcOffset:v1";
const MAX_CACHE_ENTRIES = 50;

interface CacheEntry {
  lines: LyricLine[];
  ts: number;
}

const memoryCache = new Map<string, LyricLine[]>();
let storageLoaded = false;

async function convertLrcToSimplified(rawLrc: string): Promise<string> {
  try {
    return await invoke<string>("to_simplified_chinese", { text: rawLrc });
  } catch {
    return rawLrc;
  }
}

function trackCacheKey(title: string, artist: string): string {
  return `${title.trim().toLowerCase()}||${artist.trim().toLowerCase()}`;
}

function loadCacheFromStorage() {
  if (storageLoaded) return;
  storageLoaded = true;
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return;
    const obj = JSON.parse(raw) as Record<string, CacheEntry>;
    for (const [k, v] of Object.entries(obj)) {
      if (v && Array.isArray(v.lines)) {
        memoryCache.set(k, v.lines);
      }
    }
  } catch {
    // ignore
  }
}

function saveCacheToStorage(key: string, lines: LyricLine[]) {
  memoryCache.set(key, lines);
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    const obj: Record<string, CacheEntry> = raw ? (JSON.parse(raw) as Record<string, CacheEntry>) : {};
    obj[key] = { lines, ts: Date.now() };
    const entries = Object.entries(obj);
    if (entries.length > MAX_CACHE_ENTRIES) {
      entries.sort((a, b) => b[1].ts - a[1].ts);
      const trimmed: Record<string, CacheEntry> = {};
      for (const [k, v] of entries.slice(0, MAX_CACHE_ENTRIES)) {
        trimmed[k] = v;
      }
      localStorage.setItem(CACHE_KEY, JSON.stringify(trimmed));
    } else {
      localStorage.setItem(CACHE_KEY, JSON.stringify(obj));
    }
  } catch {
    // ignore
  }
}

export function getTrackLyricOffset(title: string, artist: string): number {
  if (!title.trim()) return 0;
  try {
    const raw = localStorage.getItem(OFFSET_KEY);
    if (!raw) return 0;
    const map = JSON.parse(raw) as Record<string, number>;
    const v = map[trackCacheKey(title, artist)];
    return Number.isFinite(v) ? v : 0;
  } catch {
    return 0;
  }
}

export function setTrackLyricOffset(title: string, artist: string, offsetSecs: number) {
  if (!title.trim()) return;
  try {
    const raw = localStorage.getItem(OFFSET_KEY);
    const map: Record<string, number> = raw ? (JSON.parse(raw) as Record<string, number>) : {};
    const k = trackCacheKey(title, artist);
    if (Math.abs(offsetSecs) < 0.01) {
      delete map[k];
    } else {
      map[k] = Math.round(offsetSecs * 10) / 10;
    }
    localStorage.setItem(OFFSET_KEY, JSON.stringify(map));
  } catch {
    // ignore
  }
}

export function parseLrc(lrc: string): LyricLine[] {
  const rawList: { time: number; text: string }[] = [];
  const timeTagRegex = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;

  let headerOffsetSecs = 0;
  const offsetMatch = lrc.match(/\[offset:\s*([+-]?\d+)\s*\]/i);
  if (offsetMatch) {
    const ms = Number(offsetMatch[1]);
    if (Number.isFinite(ms)) {
      headerOffsetSecs = ms / 1000;
    }
  }

  for (const rawLine of lrc.split(/\r?\n/)) {
    const times: number[] = [];
    let match: RegExpExecArray | null;
    timeTagRegex.lastIndex = 0;
    while ((match = timeTagRegex.exec(rawLine)) !== null) {
      const mins = Number(match[1]);
      const secs = Number(match[2]);
      const fracStr = match[3] ?? "0";
      const frac = Number(fracStr) / Math.pow(10, fracStr.length);
      if (Number.isFinite(mins) && Number.isFinite(secs)) {
        times.push(Math.max(0, mins * 60 + secs + frac - headerOffsetSecs));
      }
    }
    const text = rawLine.replace(timeTagRegex, "").trim();
    if (times.length > 0 && text.length > 0) {
      for (const t of times) {
        rawList.push({ time: t, text });
      }
    }
  }

  rawList.sort((a, b) => a.time - b.time);

  // 自动合并同时间戳（差值 < 0.15s）的双语原文与译文，避免后者覆盖前者
  const merged: LyricLine[] = [];
  for (const item of rawList) {
    const prev = merged[merged.length - 1];
    if (prev && Math.abs(item.time - prev.time) < 0.15) {
      if (item.text !== prev.text && !prev.subText) {
        prev.subText = item.text;
      }
    } else {
      merged.push({ time: item.time, text: item.text });
    }
  }
  return merged;
}

function cleanQueryToken(str: string): string {
  return str
    .replace(/\s*-\s*(?:Single|EP)$/i, "")
    .replace(
      /\s*[\(\[（【][^)\]）】]*(?:feat\.|ft\.|live|remaster|version|deluxe|bonus|remix|apple music|dolby)[^)\]）】]*[\)\]）】]/gi,
      ""
    )
    .trim();
}

function normalizeForMatch(s: string): string {
  return s
    .toLowerCase()
    .replace(/[\s\p{P}\p{S}]+/gu, "")
    .trim();
}

interface LrcLibCandidate {
  trackName?: string;
  artistName?: string;
  albumName?: string;
  duration?: number;
  syncedLyrics?: string | null;
}

export async function fetchSyncedLyrics(
  title: string,
  artist: string,
  album: string,
  durationSecs: number,
  signal?: AbortSignal
): Promise<LyricLine[]> {
  const t = title.trim();
  if (!t) return [];

  loadCacheFromStorage();
  const cacheKey = trackCacheKey(t, artist);
  const cached = memoryCache.get(cacheKey);
  if (cached !== undefined) {
    return cached;
  }

  const cleanTitle = cleanQueryToken(t);
  const cleanArtist = cleanQueryToken(artist);
  const cleanAlbum = cleanQueryToken(album);

  try {
    const params = new URLSearchParams({
      track_name: cleanTitle,
      artist_name: cleanArtist,
    });
    if (cleanAlbum) params.set("album_name", cleanAlbum);
    if (durationSecs > 10) params.set("duration", String(Math.round(durationSecs)));

    const res = await fetch(`https://lrclib.net/api/get?${params.toString()}`, {
      signal,
      headers: { Accept: "application/json" },
    });
    if (res.ok) {
      const json = (await res.json()) as LrcLibCandidate;
      if (json.syncedLyrics) {
        const simplified = await convertLrcToSimplified(json.syncedLyrics);
        const parsed = parseLrc(simplified);
        if (parsed.length > 0) {
          saveCacheToStorage(cacheKey, parsed);
          return parsed;
        }
      }
    }
  } catch {
    if (signal?.aborted) return [];
  }

  try {
    const q = cleanArtist ? `${cleanTitle} ${cleanArtist}` : cleanTitle;
    const res = await fetch(`https://lrclib.net/api/search?q=${encodeURIComponent(q)}`, {
      signal,
      headers: { Accept: "application/json" },
    });
    if (res.ok) {
      const list = (await res.json()) as LrcLibCandidate[];
      if (Array.isArray(list)) {
        const normTitle = normalizeForMatch(cleanTitle);
        const normArtist = normalizeForMatch(cleanArtist);

        const scored = list
          .filter((item) => Boolean(item.syncedLyrics))
          .map((item) => {
            const cTitle = normalizeForMatch(cleanQueryToken(item.trackName ?? ""));
            const cArtist = normalizeForMatch(cleanQueryToken(item.artistName ?? ""));
            const durDiff =
              durationSecs > 10 && typeof item.duration === "number"
                ? Math.abs(item.duration - durationSecs)
                : 0;

            let score = 0;
            if (cTitle === normTitle) score += 60;
            else if (cTitle.includes(normTitle) || normTitle.includes(cTitle)) score += 30;
            else score -= 40;

            if (normArtist && cArtist) {
              if (cArtist === normArtist) score += 40;
              else if (cArtist.includes(normArtist) || normArtist.includes(cArtist)) score += 22;
            }

            if (durDiff > 14) score -= 80;
            else score -= durDiff * 3;

            return { item, score };
          })
          .filter((x) => x.score > 10)
          .sort((a, b) => b.score - a.score);

        for (const { item } of scored) {
          const simplified = await convertLrcToSimplified(item.syncedLyrics!);
          const parsed = parseLrc(simplified);
          if (parsed.length > 0) {
            saveCacheToStorage(cacheKey, parsed);
            return parsed;
          }
        }
      }
    }
  } catch {
    if (signal?.aborted) return [];
  }

  saveCacheToStorage(cacheKey, []);
  return [];
}

/**
 * 解析当前播放秒对应的完整歌词快照（支持前奏/长间奏呼吸态、双语译文与下一句预告）
 */
export function resolveLyricSnapshot(
  lines: LyricLine[],
  positionSecs: number,
  userOffsetSecs = 0
): LyricSnapshot {
  if (lines.length === 0) {
    return {
      index: -1,
      current: "",
      subText: "",
      next: "",
      lineDuration: 4,
      isInterlude: false,
    };
  }

  const t = positionSecs + 0.25 + userOffsetSecs;

  // 1. 首句开唱前的前奏阶段
  if (t < lines[0].time) {
    return {
      index: -1,
      current: "",
      subText: "",
      next: lines[0].text,
      lineDuration: Math.max(2, lines[0].time - t),
      isInterlude: true,
    };
  }

  let idx = 0;
  for (let i = 0; i < lines.length; i++) {
    if (lines[i].time <= t) {
      idx = i;
    } else {
      break;
    }
  }

  const cur = lines[idx];
  const nxt = lines[idx + 1] ?? null;
  const gapToNext = nxt ? Math.max(1.5, nxt.time - cur.time) : 8;
  const elapsedInLine = t - cur.time;

  // 2. 长间奏检测：两句间隔 >= 9s 且已超过本句估算演唱时长、距下一句还剩 > 1.2s，切回呼吸态告别僵死
  const estSingSecs = Math.min(7.5, Math.max(3.8, cur.text.length * 0.34));
  if (nxt && gapToNext >= 9.0 && elapsedInLine > estSingSecs && nxt.time - t > 1.2) {
    return {
      index: idx,
      current: "",
      subText: "",
      next: nxt.text,
      lineDuration: Math.max(2, nxt.time - t),
      isInterlude: true,
    };
  }

  return {
    index: idx,
    current: cur.text,
    subText: cur.subText ?? "",
    next: nxt?.text ?? "",
    lineDuration: Math.max(2.2, Math.min(12, gapToNext)),
    isInterlude: false,
  };
}
