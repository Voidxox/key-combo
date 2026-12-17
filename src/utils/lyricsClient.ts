import { invoke } from "@tauri-apps/api/core";

/**
 * 双源分级同步歌词引擎（网易云 YRC 真逐字 + 翻译 / LRCLIB 精准 LRC + 纯音乐识别）
 * - 严格隐私：仅对专业桌面音乐播放器联网查词，绝不外泄浏览器标签页标题；
 * - 严格防泄漏：内存 LRU 上限 40 首、localStorage 上限 30 首，失败结果不落盘；
 * - 支持真逐字时间戳（YRC / Enhanced LRC）、繁简双向查询、多候选版本切换与单曲记忆。
 */

export type LyricMotionStyle = "karaoke" | "spring" | "kinetic" | "hardware";

export interface LyricWord {
  start: number; // 秒（绝对曲目时间）
  end: number; // 秒（绝对曲目时间）
  text: string;
}

export interface LyricLine {
  time: number; // 秒
  endTime?: number; // 秒（YRC 精确结束时间）
  text: string;
  subText?: string; // 双语译文
  romaText?: string;
  words?: LyricWord[]; // 真逐字时间戳（YRC / Enhanced LRC）
}

export type LyricSourceKind = "netease-yrc" | "netease-lrc" | "lrclib-elrc" | "lrclib-lrc" | "local-lrc";
export type LyricSubMode = "trans" | "roma" | "off";

export interface LyricCandidate {
  id: string;
  source: LyricSourceKind;
  label: string; // 例如："网易云 · 逐字" / "LRCLIB · 精准"
  detail?: string; // 匹配曲名与时长误差信息，方便换词确认
  hasWordSync: boolean;
  lines: LyricLine[];
}

export type LyricLookupStatus = "matched" | "instrumental" | "not_found";

export interface LyricLookupResult {
  status: LyricLookupStatus;
  candidates: LyricCandidate[];
}

export interface LyricSnapshot {
  index: number;
  prev: string;
  current: string;
  subText: string;
  next: string;
  lineStart: number;
  lineDuration: number;
  singDuration: number;
  elapsedInLine: number;
  lineProgress: number;
  interludeProgress: number;
  interludeRemaining: number;
  isInterlude: boolean;
  hasWordSync: boolean;
  romaText: string;
  words?: LyricWord[];
}

const CACHE_KEY = "keycombo:lrcCache:v7";
const OFFSET_KEY = "keycombo:lrcOffset:v1";
const PLAYER_OFFSET_KEY = "keycombo:playerOffset:v1";
const CHOICE_KEY = "keycombo:lrcChoice:v1";
const MAX_MEM_ENTRIES = 40;
const MAX_STORAGE_ENTRIES = 30;
const NOT_FOUND_TTL_MS = 3 * 60 * 1000;
const FETCH_TIMEOUT_MS = 5500;
const MAX_RESPONSE_BYTES = 256 * 1024;

const DEDICATED_MUSIC_SOURCES = new Set([
  "Apple Music",
  "Spotify",
  "网易云音乐",
  "QQ音乐",
  "酷狗音乐",
  "酷我音乐",
  "汽水音乐",
  "LX Music",
  "MusicBee",
  "AIMP",
  "PotPlayer",
  "Cider",
  "foobar2000",
  "Tidal",
]);

/** 仅允许专业桌面音乐播放器自动联网查词，防止浏览器私密标签页/会议/视频标题外泄 */
export function isDedicatedMusicSource(sourceApp: string): boolean {
  return DEDICATED_MUSIC_SOURCES.has(sourceApp);
}

interface MemCacheEntry {
  result: LyricLookupResult;
  ts: number;
}

interface StorageCacheEntry {
  status: LyricLookupStatus;
  candidates: LyricCandidate[];
  ts: number;
}

const memoryCache = new Map<string, MemCacheEntry>();
let storageLoaded = false;

function setMemoryCache(key: string, result: LyricLookupResult) {
  if (memoryCache.has(key)) {
    memoryCache.delete(key);
  }
  memoryCache.set(key, { result, ts: Date.now() });
  while (memoryCache.size > MAX_MEM_ENTRIES) {
    const oldest = memoryCache.keys().next().value;
    if (oldest !== undefined) memoryCache.delete(oldest);
    else break;
  }
}

function getMemoryCache(key: string): LyricLookupResult | undefined {
  const entry = memoryCache.get(key);
  if (!entry) return undefined;
  if (entry.result.status === "not_found" && Date.now() - entry.ts > NOT_FOUND_TTL_MS) {
    memoryCache.delete(key);
    return undefined;
  }
  // LRU touch
  memoryCache.delete(key);
  memoryCache.set(key, entry);
  return entry.result;
}

function loadCacheFromStorage() {
  if (storageLoaded) return;
  storageLoaded = true;
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    if (!raw) return;
    const obj = JSON.parse(raw) as Record<string, StorageCacheEntry>;
    const entries = Object.entries(obj).sort((a, b) => (a[1]?.ts ?? 0) - (b[1]?.ts ?? 0));
    for (const [k, v] of entries) {
      if (!v) continue;
      if (v.status === "instrumental" || (v.status === "matched" && Array.isArray(v.candidates) && v.candidates.length > 0)) {
        setMemoryCache(k, { status: v.status, candidates: v.candidates ?? [] });
      }
    }
  } catch {
    // ignore
  }
}

function saveCacheToStorage(key: string, result: LyricLookupResult) {
  setMemoryCache(key, result);
  // 失败/未命中不写入 localStorage，防止临时断网被永久写死
  if (result.status === "not_found") return;
  try {
    const raw = localStorage.getItem(CACHE_KEY);
    const obj: Record<string, StorageCacheEntry> = raw ? (JSON.parse(raw) as Record<string, StorageCacheEntry>) : {};
    // 持久化每首歌最多保留前 2 个精选候选，严格控制本地存储体积
    obj[key] = {
      status: result.status,
      candidates: result.candidates.slice(0, 2),
      ts: Date.now(),
    };
    const entries = Object.entries(obj);
    if (entries.length > MAX_STORAGE_ENTRIES) {
      entries.sort((a, b) => b[1].ts - a[1].ts);
      const trimmed: Record<string, StorageCacheEntry> = {};
      for (const [k, v] of entries.slice(0, MAX_STORAGE_ENTRIES)) {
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

async function convertToSimplified(rawText: string): Promise<string> {
  if (!rawText || !/[\u4e00-\u9fff]/.test(rawText)) return rawText;
  try {
    if (localStorage.getItem("keycombo:simplifyTraditionalLyrics") === "0") {
      return rawText;
    }
  } catch {
    // ignore
  }
  try {
    return await invoke<string>("to_simplified_chinese", { text: rawText });
  } catch {
    return rawText;
  }
}

function trackCacheKey(title: string, artist: string): string {
  return `${title.trim().toLowerCase()}||${artist.trim().toLowerCase()}`;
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
    delete map[k];
    if (Math.abs(offsetSecs) >= 0.01) {
      map[k] = Math.round(offsetSecs * 100) / 100;
    }
    const entries = Object.entries(map);
    if (entries.length > 120) {
      localStorage.setItem(OFFSET_KEY, JSON.stringify(Object.fromEntries(entries.slice(-120))));
    } else {
      localStorage.setItem(OFFSET_KEY, JSON.stringify(map));
    }
  } catch {
    // ignore
  }
}

/** 按播放器记忆全局同步校准偏移（一次性补偿蓝牙耳机延迟或特定播放器管线延迟） */
export function getPlayerLyricOffset(sourceApp: string): number {
  const key = sourceApp.trim() || "default";
  try {
    const raw = localStorage.getItem(PLAYER_OFFSET_KEY);
    if (!raw) return 0;
    const map = JSON.parse(raw) as Record<string, number>;
    const v = map[key];
    return Number.isFinite(v) ? v : 0;
  } catch {
    return 0;
  }
}

export function setPlayerLyricOffset(sourceApp: string, offsetSecs: number) {
  const key = sourceApp.trim() || "default";
  try {
    const raw = localStorage.getItem(PLAYER_OFFSET_KEY);
    const map: Record<string, number> = raw ? (JSON.parse(raw) as Record<string, number>) : {};
    if (Math.abs(offsetSecs) < 0.01) {
      delete map[key];
    } else {
      map[key] = Math.round(offsetSecs * 100) / 100;
    }
    localStorage.setItem(PLAYER_OFFSET_KEY, JSON.stringify(map));
  } catch {
    // ignore
  }
}

export function getTrackLyricChoice(title: string, artist: string): string | null {
  if (!title.trim()) return null;
  try {
    const raw = localStorage.getItem(CHOICE_KEY);
    if (!raw) return null;
    const map = JSON.parse(raw) as Record<string, string>;
    return map[trackCacheKey(title, artist)] ?? null;
  } catch {
    return null;
  }
}

export function setTrackLyricChoice(title: string, artist: string, candidateId: string) {
  if (!title.trim()) return;
  try {
    const raw = localStorage.getItem(CHOICE_KEY);
    const map: Record<string, string> = raw ? (JSON.parse(raw) as Record<string, string>) : {};
    map[trackCacheKey(title, artist)] = candidateId;
    const entries = Object.entries(map);
    if (entries.length > 60) {
      localStorage.setItem(CHOICE_KEY, JSON.stringify(Object.fromEntries(entries.slice(-60))));
    } else {
      localStorage.setItem(CHOICE_KEY, JSON.stringify(map));
    }
  } catch {
    // ignore
  }
}

/** 将用户手动搜词或显式选定的候选列表永久回写绑定至原曲缓存，切歌回来无需重搜 */
export function pinTrackLyricCandidates(
  title: string,
  artist: string,
  candidates: LyricCandidate[],
  preferredId?: string
) {
  const t = title.trim();
  if (!t || candidates.length === 0) return;
  loadCacheFromStorage();
  const key = trackCacheKey(t, artist);
  let ordered = candidates;
  if (preferredId) {
    const idx = candidates.findIndex((c) => c.id === preferredId);
    if (idx > 0) {
      ordered = [candidates[idx], ...candidates.slice(0, idx), ...candidates.slice(idx + 1)];
    }
  }
  saveCacheToStorage(key, { status: "matched", candidates: ordered });
}

/** 识别片头制作人/版权声明行（避免前奏被 20 秒版权信息霸屏，保留干净前奏倒计时） */
const CREDIT_LINE_RE =
  /^(?:作词|作曲|编曲|制作人?|吉他|贝斯|鼓|钢琴|弦乐|和声|录音|混音|母带|监制|出品|联合出品|词版权|曲版权|录音作品|OP|SP|Lyricist|Composer|Arranger|Producer)\s*[:：]/i;

function isOpeningCreditLine(timeSecs: number, text: string): boolean {
  if (timeSecs > 26) return false;
  return CREDIT_LINE_RE.test(text.trim());
}

function mergeTranslationLines(lines: LyricLine[], tlyricRaw?: string) {
  if (!tlyricRaw || !tlyricRaw.trim() || lines.length === 0) return;
  const tLines = parsePlainLrcEntries(tlyricRaw);
  if (tLines.length === 0) return;

  let ti = 0;
  for (const line of lines) {
    if (line.subText) continue;
    while (ti < tLines.length && tLines[ti].time < line.time - 0.65) {
      ti++;
    }
    while (
      ti + 1 < tLines.length &&
      Math.abs(tLines[ti + 1].time - line.time) < Math.abs(tLines[ti].time - line.time)
    ) {
      ti++;
    }
    if (ti < tLines.length && Math.abs(tLines[ti].time - line.time) <= 0.65) {
      const sub = tLines[ti].text.trim();
      if (sub && sub !== line.text) {
        line.subText = sub;
      }
      ti++;
    }
  }
}

function mergeRomajiLines(lines: LyricLine[], romalrcRaw?: string) {
  if (!romalrcRaw || !romalrcRaw.trim() || lines.length === 0) return;
  const yrcEntries = /^\[\d+,\d+\]/m.test(romalrcRaw)
    ? romalrcRaw.split(/\r?\n/).flatMap((raw) => {
        const match = /^\[(\d+),\d+\](.*)$/.exec(raw.trim());
        if (!match) return [];
        const text = match[2].replace(/\(\d+,\d+,\d+\)/g, "").trim();
        return text ? [{ time: Number(match[1]) / 1000, text }] : [];
      })
    : parsePlainLrcEntries(romalrcRaw);
  yrcEntries.sort((a, b) => a.time - b.time);
  let ri = 0;
  for (const line of lines) {
    while (ri < yrcEntries.length && yrcEntries[ri].time < line.time - 0.65) ri++;
    while (
      ri + 1 < yrcEntries.length &&
      Math.abs(yrcEntries[ri + 1].time - line.time) < Math.abs(yrcEntries[ri].time - line.time)
    ) {
      ri++;
    }
    if (ri < yrcEntries.length && Math.abs(yrcEntries[ri].time - line.time) <= 0.65) {
      line.romaText = yrcEntries[ri].text;
      ri++;
    }
  }
}

export function importLocalLrcText(rawText: string, fileName: string): LyricCandidate | null {
  if (new TextEncoder().encode(rawText).byteLength > MAX_RESPONSE_BYTES) return null;
  const lines = parseLrc(rawText);
  if (lines.length === 0) return null;
  return {
    id: `local:${Date.now()}:${Math.random().toString(36).slice(2, 8)}`,
    source: "local-lrc",
    label: "本地 · LRC",
    detail: fileName,
    hasWordSync: lines.some((line) => Boolean(line.words?.length)),
    lines,
  };
}

function parsePlainLrcEntries(lrc: string): { time: number; text: string }[] {
  const out: { time: number; text: string }[] = [];
  const timeTagRegex = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;
  for (const rawLine of lrc.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("{")) continue;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    timeTagRegex.lastIndex = 0;
    while ((match = timeTagRegex.exec(trimmed)) !== null) {
      const mins = Number(match[1]);
      const secs = Number(match[2]);
      const fracStr = match[3] ?? "0";
      const frac = Number(fracStr) / Math.pow(10, fracStr.length);
      if (Number.isFinite(mins) && Number.isFinite(secs)) {
        times.push(Math.max(0, mins * 60 + secs + frac));
      }
    }
    const text = trimmed.replace(timeTagRegex, "").trim();
    if (times.length > 0 && text.length > 0) {
      for (const t of times) out.push({ time: t, text });
    }
  }
  out.sort((a, b) => a.time - b.time);
  return out;
}

/** 解析网易云 YRC 真逐字歌词：[lineStartMs,lineDurMs](wordStartMs,wordDurMs,0)字...（兼容歌词内普通圆括号） */
export function parseYrc(yrc: string, tlyric?: string, romalrc?: string): LyricLine[] {
  const lines: LyricLine[] = [];
  const lineHeadRe = /^\[(\d+),(\d+)\](.+)$/;
  const wordRe = /\((\d+),(\d+),\d+\)((?:(?!\(\d+,\d+,\d+\)).)*)/g;

  for (const rawLine of yrc.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("{")) continue;
    const head = lineHeadRe.exec(trimmed);
    if (!head) continue;

    const lineStartMs = Number(head[1]);
    const lineDurMs = Number(head[2]);
    if (!Number.isFinite(lineStartMs) || lineDurMs <= 0) continue;

    const body = head[3];
    const words: LyricWord[] = [];
    let fullText = "";
    wordRe.lastIndex = 0;
    let wm: RegExpExecArray | null;
    while ((wm = wordRe.exec(body)) !== null) {
      const ws = Number(wm[1]);
      const wd = Number(wm[2]);
      const token = wm[3];
      if (!token) continue;
      fullText += token;
      const startSec = ws / 1000;
      const endSec = Math.max(startSec + 0.04, (ws + Math.max(40, wd)) / 1000);
      words.push({ start: startSec, end: endSec, text: token });
    }

    const cleanText = fullText.trim();
    const startSec = lineStartMs / 1000;
    if (!cleanText || isOpeningCreditLine(startSec, cleanText)) continue;

    lines.push({
      time: startSec,
      endTime: (lineStartMs + lineDurMs) / 1000,
      text: cleanText,
      words: words.length > 0 ? words : undefined,
    });
  }

  lines.sort((a, b) => a.time - b.time);
  mergeTranslationLines(lines, tlyric);
  mergeRomajiLines(lines, romalrc);
  return lines;
}

/** 解析标准 LRC 与 Enhanced LRC (<mm:ss.xx>逐字标签) */
export function parseLrc(lrc: string, tlyric?: string, romalrc?: string): LyricLine[] {
  const rawList: { time: number; text: string; words?: LyricWord[] }[] = [];
  const timeTagRegex = /\[(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?\]/g;
  const wordTagRegex = /<(\d{1,2}):(\d{2})(?:\.(\d{1,3}))?>/g;

  let headerOffsetSecs = 0;
  const offsetMatch = lrc.match(/\[offset:\s*([+-]?\d+)\s*\]/i);
  if (offsetMatch) {
    const ms = Number(offsetMatch[1]);
    if (Number.isFinite(ms)) headerOffsetSecs = ms / 1000;
  }

  for (const rawLine of lrc.split(/\r?\n/)) {
    const trimmed = rawLine.trim();
    if (!trimmed || trimmed.startsWith("{")) continue;
    const times: number[] = [];
    let match: RegExpExecArray | null;
    timeTagRegex.lastIndex = 0;
    while ((match = timeTagRegex.exec(trimmed)) !== null) {
      const mins = Number(match[1]);
      const secs = Number(match[2]);
      const fracStr = match[3] ?? "0";
      const frac = Number(fracStr) / Math.pow(10, fracStr.length);
      if (Number.isFinite(mins) && Number.isFinite(secs)) {
        times.push(Math.max(0, mins * 60 + secs + frac - headerOffsetSecs));
      }
    }
    const content = trimmed.replace(timeTagRegex, "").trim();
    if (times.length === 0 || !content) continue;

    // 检测 Enhanced LRC 行内逐字标签 <mm:ss.xx>
    let parsedWords: LyricWord[] | undefined;
    let plainText = content;
    if (content.includes("<") && wordTagRegex.test(content)) {
      wordTagRegex.lastIndex = 0;
      const markers: { idx: number; endIdx: number; time: number }[] = [];
      let wm: RegExpExecArray | null;
      while ((wm = wordTagRegex.exec(content)) !== null) {
        const t =
          Number(wm[1]) * 60 +
          Number(wm[2]) +
          Number(wm[3] ?? "0") / Math.pow(10, (wm[3] ?? "0").length) -
          headerOffsetSecs;
        markers.push({ idx: wm.index, endIdx: wm.index + wm[0].length, time: Math.max(0, t) });
      }
      if (markers.length >= 2) {
        const wList: LyricWord[] = [];
        for (let i = 0; i < markers.length; i++) {
          const segEnd = i + 1 < markers.length ? markers[i + 1].idx : content.length;
          const token = content.slice(markers[i].endIdx, segEnd);
          if (!token) continue;
          const start = markers[i].time;
          const end =
            i + 1 < markers.length ? Math.max(start + 0.05, markers[i + 1].time) : start + 0.45;
          wList.push({ start, end, text: token });
        }
        if (wList.length >= 2) {
          parsedWords = wList;
          plainText = wList.map((w) => w.text).join("").trim();
        }
      }
    }

    if (!plainText) continue;
    for (const t of times) {
      if (isOpeningCreditLine(t, plainText)) continue;
      rawList.push({ time: t, text: plainText, words: parsedWords });
    }
  }

  rawList.sort((a, b) => a.time - b.time);

  // 合并同时间戳（差值 < 0.15s）双语原文与译文
  const merged: LyricLine[] = [];
  for (const item of rawList) {
    const prev = merged[merged.length - 1];
    if (prev && Math.abs(item.time - prev.time) < 0.15) {
      if (item.text !== prev.text && !prev.subText) {
        prev.subText = item.text;
      }
    } else {
      merged.push({
        time: item.time,
        text: item.text,
        words: item.words,
      });
    }
  }

  mergeTranslationLines(merged, tlyric);
  mergeRomajiLines(merged, romalrc);
  return merged;
}

function cleanQueryToken(str: string): string {
  return str
    .replace(/\s*-\s*(?:Single|EP|Live|Remaster(?:ed)?|Topic|Official\s*(?:Audio|Video|MV)|伴奏|纯音乐)$/i, "")
    .replace(
      /\s*[\(\[（【《][^)\]）】》]*(?:feat\.|ft\.|live|remaster|version|deluxe|bonus|remix|explicit|clean|official|audio|video|mv|lyric|apple music|dolby|现场|伴奏|纯音乐|主题曲|插曲|片尾曲|片头曲|电视剧|电影|原声|官方|完整版)[^)\]）】》]*[\)\]）】》]/gi,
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

async function fetchJsonBounded<T>(url: string, externalSignal?: AbortSignal): Promise<T | null> {
  const ctrl = new AbortController();
  const onExternalAbort = () => ctrl.abort();
  if (externalSignal) {
    if (externalSignal.aborted) return null;
    externalSignal.addEventListener("abort", onExternalAbort, { once: true });
  }
  const timer = window.setTimeout(() => ctrl.abort(), FETCH_TIMEOUT_MS);

  try {
    const res = await fetch(url, {
      signal: ctrl.signal,
      headers: { Accept: "application/json" },
    });
    if (!res.ok) return null;
    const lenHeader = Number(res.headers.get("content-length") ?? "0");
    if (Number.isFinite(lenHeader) && lenHeader > MAX_RESPONSE_BYTES) return null;
    const text = await res.text();
    if (text.length > MAX_RESPONSE_BYTES) return null;
    return JSON.parse(text) as T;
  } catch {
    return null;
  } finally {
    window.clearTimeout(timer);
    if (externalSignal) {
      externalSignal.removeEventListener("abort", onExternalAbort);
    }
  }
}

interface LrcLibCandidate {
  id?: number;
  trackName?: string;
  artistName?: string;
  albumName?: string;
  duration?: number;
  instrumental?: boolean;
  syncedLyrics?: string | null;
}

interface NeteaseRawCandidate {
  id: number;
  name: string;
  artist: string;
  durationSecs: number;
  matchScore: number;
  yrc: string;
  lrc: string;
  tlyric: string;
  romalrc?: string;
}

function formatCandidateDetail(name: string, artist: string, candDur: number, targetDur: number): string {
  const titlePart = artist ? `${name} - ${artist}` : name;
  if (targetDur > 10 && candDur > 10) {
    const diff = Math.round(Math.abs(candDur - targetDur));
    return `${titlePart} (差${diff}s)`;
  }
  return titlePart;
}

async function fetchFromLrcLib(
  cleanTitle: string,
  cleanArtist: string,
  cleanAlbum: string,
  durationSecs: number,
  signal?: AbortSignal
): Promise<{ instrumental: boolean; candidates: { score: number; candidate: LyricCandidate }[] }> {
  const out: { score: number; candidate: LyricCandidate }[] = [];

  // 1. 精确 /api/get 查询
  const params = new URLSearchParams({
    track_name: cleanTitle,
    artist_name: cleanArtist,
  });
  if (cleanAlbum) params.set("album_name", cleanAlbum);
  if (durationSecs > 10) params.set("duration", String(Math.round(durationSecs)));

  const exact = await fetchJsonBounded<LrcLibCandidate>(
    `https://lrclib.net/api/get?${params.toString()}`,
    signal
  );
  if (signal?.aborted) return { instrumental: false, candidates: [] };

  if (exact) {
    if (exact.instrumental && !exact.syncedLyrics) {
      return { instrumental: true, candidates: [] };
    }
    if (exact.syncedLyrics) {
      const simplified = await convertToSimplified(exact.syncedLyrics);
      const parsed = parseLrc(simplified);
      if (parsed.length > 0) {
        const hasWord = parsed.some((l) => Boolean(l.words && l.words.length > 0));
        out.push({
          score: 156 + (hasWord ? 26 : 0),
          candidate: {
            id: `lrclib:${exact.id ?? "exact"}`,
            source: hasWord ? "lrclib-elrc" : "lrclib-lrc",
            label: hasWord ? "LRCLIB · 逐字" : "LRCLIB · 精准",
            detail: formatCandidateDetail(
              exact.trackName || cleanTitle,
              exact.artistName || cleanArtist,
              Math.round(exact.duration ?? 0),
              durationSecs
            ),
            hasWordSync: hasWord,
            lines: parsed,
          },
        });
      }
    }
  }

  if (signal?.aborted || out.length > 0) {
    return { instrumental: false, candidates: out };
  }

  // 2. 模糊 /api/search（优先 曲名+歌手；若国区汉化歌手导致空结果且有精确时长，兜底纯曲名 + 严格 ±2.5s 时长匹配）
  const q = cleanArtist ? `${cleanTitle} ${cleanArtist}` : cleanTitle;
  let list = await fetchJsonBounded<LrcLibCandidate[]>(
    `https://lrclib.net/api/search?q=${encodeURIComponent(q)}`,
    signal
  );
  let titleOnlyFallback = false;
  if (!signal?.aborted && (!Array.isArray(list) || list.length === 0) && cleanArtist && durationSecs > 15) {
    list = await fetchJsonBounded<LrcLibCandidate[]>(
      `https://lrclib.net/api/search?q=${encodeURIComponent(cleanTitle)}`,
      signal
    );
    titleOnlyFallback = true;
  }
  if (signal?.aborted || !Array.isArray(list)) {
    return { instrumental: false, candidates: out };
  }

  const normTitle = normalizeForMatch(cleanTitle);
  const normArtist = normalizeForMatch(cleanArtist);

  // 检查是否高置信纯音乐
  const exactInst = list.find((item) => {
    if (!item.instrumental || item.syncedLyrics) return false;
    const cTitle = normalizeForMatch(cleanQueryToken(item.trackName ?? ""));
    const durDiff =
      durationSecs > 10 && typeof item.duration === "number"
        ? Math.abs(item.duration - durationSecs)
        : 0;
    return cTitle === normTitle && durDiff <= 4;
  });
  if (exactInst && !list.some((x) => Boolean(x.syncedLyrics))) {
    return { instrumental: true, candidates: [] };
  }

  const scored = list
    .filter((item) => Boolean(item.syncedLyrics))
    .map((item) => {
      const cTitle = normalizeForMatch(cleanQueryToken(item.trackName ?? ""));
      const cArtist = normalizeForMatch(cleanQueryToken(item.artistName ?? ""));
      const durDiff =
        durationSecs > 10 && typeof item.duration === "number"
          ? Math.abs(item.duration - durationSecs)
          : 0;

      if (titleOnlyFallback && durDiff > 2.5) {
        return { item, score: -100 };
      }

      let score = 0;
      if (cTitle === normTitle) score += 62;
      else if (cTitle.includes(normTitle) || normTitle.includes(cTitle)) score += 30;
      else score -= 45;

      if (!titleOnlyFallback && normArtist && cArtist) {
        if (cArtist === normArtist) score += 42;
        else if (cArtist.includes(normArtist) || normArtist.includes(cArtist)) score += 22;
        else score -= 18;
      }

      if (durDiff <= 1) score += 28;
      else if (durDiff <= 2) score += 20;
      else if (durDiff <= 4) score += 10;
      else if (durDiff > 12) score -= 85;
      else score -= durDiff * 4;

      return { item, score };
    })
    .filter((x) => x.score >= 22)
    .sort((a, b) => b.score - a.score)
    .slice(0, 2);

  for (const { item, score } of scored) {
    if (signal?.aborted) break;
    const simplified = await convertToSimplified(item.syncedLyrics!);
    const parsed = parseLrc(simplified);
    if (parsed.length > 0) {
      const hasWord = parsed.some((l) => Boolean(l.words && l.words.length > 0));
      out.push({
        score: score + (hasWord ? 26 : 0),
        candidate: {
          id: `lrclib:${item.id ?? score}`,
          source: hasWord ? "lrclib-elrc" : "lrclib-lrc",
          label: hasWord ? "LRCLIB · 逐字" : "LRCLIB · 标准",
          detail: formatCandidateDetail(
            item.trackName || cleanTitle,
            item.artistName || cleanArtist,
            Math.round(item.duration ?? 0),
            durationSecs
          ),
          hasWordSync: hasWord,
          lines: parsed,
        },
      });
    }
  }

  return { instrumental: false, candidates: out };
}

async function fetchFromNetease(
  cleanTitle: string,
  cleanArtist: string,
  durationSecs: number,
  signal?: AbortSignal,
  customQuery?: string
): Promise<{ score: number; candidate: LyricCandidate }[]> {
  if (signal?.aborted) return [];
  const q = customQuery?.trim() || (cleanArtist ? `${cleanTitle} ${cleanArtist}` : cleanTitle);
  let rawList: NeteaseRawCandidate[] = [];
  try {
    rawList = await invoke<NeteaseRawCandidate[]>("search_netease_lyrics", {
      query: q,
      title: cleanTitle,
      artist: cleanArtist,
      durationSecs: Math.max(0, Math.round(durationSecs)),
    });
  } catch {
    return [];
  }
  if (signal?.aborted || !Array.isArray(rawList)) return [];

  const out: { score: number; candidate: LyricCandidate }[] = [];
  for (const item of rawList) {
    if (signal?.aborted) break;
    const durDiff =
      durationSecs > 10 && item.durationSecs > 10
        ? Math.abs(item.durationSecs - durationSecs)
        : 0;
    // 自动匹配时淘汰时长偏差 > 10s 的错版；手动关键词搜词放宽以便用户自由挑版
    if (!customQuery && durDiff > 10) continue;

    // 真实采用后端严格匹配分（满分为 65+45+28 = 138），让错版 YRC 绝不会压过 LRCLIB 精准原版
    const baseScore = Number.isFinite(item.matchScore) ? item.matchScore : 80;
    const tlyricSimple = item.tlyric ? await convertToSimplified(item.tlyric) : "";
    const detail = formatCandidateDetail(item.name, item.artist, item.durationSecs, durationSecs);

    // 优先解析网易云真逐字 YRC
    if (item.yrc && item.yrc.trim().length > 10) {
      const yrcSimple = await convertToSimplified(item.yrc);
      const parsedYrc = parseYrc(yrcSimple, tlyricSimple, item.romalrc);
      if (parsedYrc.length >= 2) {
        const hasTrans = parsedYrc.some((l) => Boolean(l.subText));
        out.push({
          score: baseScore + 28 + (hasTrans ? 8 : 0),
          candidate: {
            id: `netease-yrc:${item.id}`,
            source: "netease-yrc",
            label: hasTrans ? "网易云 · 逐字双语" : "网易云 · 真逐字",
            detail,
            hasWordSync: true,
            lines: parsedYrc,
          },
        });
        continue;
      }
    }

    // 回退解析网易云标准 LRC + 翻译
    if (item.lrc && item.lrc.trim().length > 10) {
      const lrcSimple = await convertToSimplified(item.lrc);
      const parsedLrc = parseLrc(lrcSimple, tlyricSimple, item.romalrc);
      if (parsedLrc.length >= 2) {
        const hasTrans = parsedLrc.some((l) => Boolean(l.subText));
        out.push({
          score: baseScore + (hasTrans ? 8 : 0),
          candidate: {
            id: `netease-lrc:${item.id}`,
            source: "netease-lrc",
            label: hasTrans ? "网易云 · 双语" : "网易云 · 标准",
            detail,
            hasWordSync: false,
            lines: parsedLrc,
          },
        });
      }
    }
  }
  return out;
}

/**
 * 双源并发检索同步歌词候选（网易云 YRC 真逐字 + LRCLIB，自动繁简双查 + 纯音乐识别）
 */
export async function fetchLyricCandidates(
  title: string,
  artist: string,
  album: string,
  durationSecs: number,
  signal?: AbortSignal,
  forceRefresh = false
): Promise<LyricLookupResult> {
  const t = title.trim();
  if (!t) return { status: "not_found", candidates: [] };

  loadCacheFromStorage();
  const cacheKey = trackCacheKey(t, artist);
  if (!forceRefresh) {
    const cached = getMemoryCache(cacheKey);
    if (cached !== undefined) return cached;
  }

  const cleanTitle = cleanQueryToken(t);
  const cleanArtist = cleanQueryToken(artist);
  const cleanAlbum = cleanQueryToken(album);

  // 若歌名/歌手为繁体，预先生成简体版本用于双语检索兜底
  const simpTitle = await convertToSimplified(cleanTitle);
  const simpArtist = await convertToSimplified(cleanArtist);
  if (signal?.aborted) return { status: "not_found", candidates: [] };

  const queryTitle = simpTitle || cleanTitle;
  const queryArtist = simpArtist || cleanArtist;

  // 并发查网易云（真逐字优势）与 LRCLIB（欧美/日系与纯音乐识别优势）
  const [neteaseRes, lrcLibRes] = await Promise.all([
    fetchFromNetease(queryTitle, queryArtist, durationSecs, signal),
    fetchFromLrcLib(cleanTitle, cleanArtist, cleanAlbum, durationSecs, signal),
  ]);

  if (signal?.aborted) return { status: "not_found", candidates: [] };

  // 若原文繁体在 LRCLIB 没命中且简体不同，补查一次简体 LRCLIB
  let extraLrcLib: { score: number; candidate: LyricCandidate }[] = [];
  if (
    lrcLibRes.candidates.length === 0 &&
    !lrcLibRes.instrumental &&
    (simpTitle !== cleanTitle || simpArtist !== cleanArtist)
  ) {
    const retry = await fetchFromLrcLib(simpTitle, simpArtist, "", durationSecs, signal);
    if (signal?.aborted) return { status: "not_found", candidates: [] };
    extraLrcLib = retry.candidates;
  }

  const combined = [...neteaseRes, ...lrcLibRes.candidates, ...extraLrcLib];
  if (combined.length === 0) {
    const res: LyricLookupResult = {
      status: lrcLibRes.instrumental ? "instrumental" : "not_found",
      candidates: [],
    };
    saveCacheToStorage(cacheKey, res);
    return res;
  }

  combined.sort((a, b) => b.score - a.score);

  // 去重保留最多 5 个不同候选供用户挑选
  const deduped: LyricCandidate[] = [];
  const seenIds = new Set<string>();
  for (const { candidate } of combined) {
    if (seenIds.has(candidate.id)) continue;
    seenIds.add(candidate.id);
    deduped.push(candidate);
    if (deduped.length >= 5) break;
  }

  const result: LyricLookupResult = { status: "matched", candidates: deduped };
  saveCacheToStorage(cacheKey, result);
  return result;
}

/**
 * 用户手动输入关键词实时检索歌词候选（当原曲元数据带怪异后缀/外文译名导致自动匹配偏差时使用）
 */
export async function searchLyricCandidatesManual(
  customQuery: string,
  durationSecs: number,
  signal?: AbortSignal
): Promise<LyricLookupResult> {
  const q = customQuery.trim();
  if (!q) return { status: "not_found", candidates: [] };
  const simpQ = await convertToSimplified(q);
  if (signal?.aborted) return { status: "not_found", candidates: [] };

  const [neteaseRes, lrcLibList] = await Promise.all([
    fetchFromNetease(simpQ || q, "", durationSecs, signal, simpQ || q),
    fetchJsonBounded<LrcLibCandidate[]>(
      `https://lrclib.net/api/search?q=${encodeURIComponent(q)}`,
      signal
    ),
  ]);
  if (signal?.aborted) return { status: "not_found", candidates: [] };

  const lrcLibOut: { score: number; candidate: LyricCandidate }[] = [];
  if (Array.isArray(lrcLibList)) {
    const synced = lrcLibList.filter((x) => Boolean(x.syncedLyrics)).slice(0, 3);
    for (let i = 0; i < synced.length; i++) {
      if (signal?.aborted) break;
      const item = synced[i];
      const simplified = await convertToSimplified(item.syncedLyrics!);
      const parsed = parseLrc(simplified);
      if (parsed.length > 0) {
        const hasWord = parsed.some((l) => Boolean(l.words && l.words.length > 0));
        const durDiff =
          durationSecs > 10 && typeof item.duration === "number"
            ? Math.abs(item.duration - durationSecs)
            : 0;
        lrcLibOut.push({
          score: 115 - i * 10 - Math.min(40, durDiff * 2) + (hasWord ? 24 : 0),
          candidate: {
            id: `lrclib:${item.id ?? `m-${i}`}`,
            source: hasWord ? "lrclib-elrc" : "lrclib-lrc",
            label: hasWord ? "LRCLIB · 逐字" : "LRCLIB · 搜索",
            detail: formatCandidateDetail(
              item.trackName || q,
              item.artistName || "",
              Math.round(item.duration ?? 0),
              durationSecs
            ),
            hasWordSync: hasWord,
            lines: parsed,
          },
        });
      }
    }
  }

  const combined = [...neteaseRes, ...lrcLibOut].sort((a, b) => b.score - a.score);
  const deduped: LyricCandidate[] = [];
  const seen = new Set<string>();
  for (const { candidate } of combined) {
    if (seen.has(candidate.id)) continue;
    seen.add(candidate.id);
    deduped.push(candidate);
    if (deduped.length >= 6) break;
  }

  return {
    status: deduped.length > 0 ? "matched" : "not_found",
    candidates: deduped,
  };
}

/** 估算普通行级 LRC 的单句自然演唱时长（标点与停顿加权） */
function estimateVocalSingSecs(text: string, gapToNext: number): number {
  let units = 0;
  for (const ch of text) {
    if (/[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]/.test(ch)) {
      units += 1.0;
    } else if (/[a-zA-Z0-9]/.test(ch)) {
      units += 0.34;
    } else if (/[,，.。!！?？;；、]/.test(ch)) {
      units += 0.65;
    } else {
      units += 0.22;
    }
  }
  const est = Math.max(1.3, units * 0.27 + 0.3);
  return Math.min(Math.max(1.15, gapToNext * 0.9), Math.max(1.3, Math.min(est, gapToNext * 0.92)));
}

/** 二分查找当前时间命中的最后一行歌词（O(log N) 零线性扫描） */
function findLineIndexBinary(lines: LyricLine[], t: number): number {
  let lo = 0;
  let hi = lines.length - 1;
  let ans = 0;
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1;
    if (lines[mid].time <= t) {
      ans = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return ans;
}

/**
 * 解析当前播放秒对应的完整歌词快照（真逐字与行级估算双轨兼容）
 */
export function resolveLyricSnapshot(
  lines: LyricLine[],
  positionSecs: number,
  userOffsetSecs = 0,
  isWordSyncedHint?: boolean,
  subMode: LyricSubMode = "trans"
): LyricSnapshot {
  if (lines.length === 0) {
    return {
      index: -1,
      prev: "",
      current: "",
      subText: "",
      next: "",
      lineStart: 0,
      lineDuration: 4,
      singDuration: 3.2,
      elapsedInLine: 0,
      lineProgress: 0,
      interludeProgress: 0,
      interludeRemaining: 0,
      isInterlude: false,
      hasWordSync: false,
      romaText: "",
    };
  }

  // 配合统一高精度播放时钟：真逐字仅留 +0.02s 渲染管线补偿，行级 LRC 留 +0.08s 视觉起唱提前量
  const isWordSyncedTrack =
    isWordSyncedHint !== undefined
      ? isWordSyncedHint
      : lines.some((l) => Boolean(l.words && l.words.length > 0));
  const lookahead = isWordSyncedTrack ? 0.02 : 0.08;
  const t = positionSecs + lookahead + userOffsetSecs;

  // 1. 首句开唱前的前奏阶段
  if (t < lines[0].time) {
    const totalIntro = Math.max(1.5, lines[0].time);
    const remaining = Math.max(0, lines[0].time - t);
    const progress = Math.min(1, Math.max(0, 1 - remaining / totalIntro));
    return {
      index: -1,
      prev: "",
      current: "",
      subText: "",
      next: lines[0].text,
      lineStart: 0,
      lineDuration: Math.max(1.5, remaining),
      singDuration: Math.max(1.5, remaining),
      elapsedInLine: Math.max(0, t),
      lineProgress: 0,
      interludeProgress: progress,
      interludeRemaining: remaining,
      isInterlude: true,
      hasWordSync: isWordSyncedTrack,
      romaText: "",
    };
  }

  const idx = findLineIndexBinary(lines, t);
  const prevLine = idx > 0 ? lines[idx - 1] : null;
  const cur = lines[idx];
  const nxt = lines[idx + 1] ?? null;
  const gapToNext = nxt ? Math.max(1.1, nxt.time - cur.time) : 6.5;
  const elapsedInLine = Math.max(0, t - cur.time);

  // 若有 YRC 精确结束时间则直接采用，否则按文本估算
  const exactDur =
    cur.endTime && cur.endTime > cur.time ? cur.endTime - cur.time : undefined;
  const singDuration = exactDur ?? estimateVocalSingSecs(cur.text, gapToNext);

  // 2. 长间奏检测：有精确结束时间时唱完后留白 >= 4.5s 即切呼吸态；普通 LRC 间隔 >= 8.5s 切呼吸态
  const interludeThreshold = exactDur ? exactDur + 0.8 : Math.min(7.5, Math.max(3.6, cur.text.length * 0.34));
  const minGapForInterlude = exactDur ? exactDur + 4.5 : 8.5;
  if (nxt && gapToNext >= minGapForInterlude && elapsedInLine > interludeThreshold && nxt.time - t > 1.0) {
    const interludeTotal = Math.max(1.5, gapToNext - interludeThreshold);
    const remaining = Math.max(0, nxt.time - t);
    const progress = Math.min(1, Math.max(0, 1 - remaining / interludeTotal));
    return {
      index: idx,
      prev: cur.text,
      current: "",
      subText: "",
      next: nxt.text,
      lineStart: cur.time + interludeThreshold,
      lineDuration: Math.max(1.5, remaining),
      singDuration: Math.max(1.5, remaining),
      elapsedInLine: elapsedInLine - interludeThreshold,
      lineProgress: 1,
      interludeProgress: progress,
      interludeRemaining: remaining,
      isInterlude: true,
      hasWordSync: Boolean(cur.words && cur.words.length > 0),
      romaText: cur.romaText ?? "",
    };
  }

  const lineProgress = Math.min(1, Math.max(0, elapsedInLine / Math.max(0.5, singDuration)));

  return {
    index: idx,
    prev: prevLine?.text ?? "",
    current: cur.text,
    subText:
      subMode === "off"
        ? ""
        : subMode === "roma"
          ? cur.romaText ?? ""
          : cur.subText ?? "",
    next: nxt?.text ?? "",
    lineStart: cur.time,
    lineDuration: Math.max(1.2, Math.min(14, gapToNext)),
    singDuration,
    elapsedInLine,
    lineProgress,
    interludeProgress: 0,
    interludeRemaining: 0,
    isInterlude: false,
    hasWordSync: Boolean(cur.words && cur.words.length > 0),
    romaText: cur.romaText ?? "",
    words: cur.words,
  };
}
