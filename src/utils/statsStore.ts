import type { KeyKind } from "../audio/synthEngine";

export type AppCategory = "ide" | "terminal" | "browser" | "chat" | "other";

export interface KindCounts {
  char: number;
  space: number;
  enter: number;
  backspace: number;
}

export interface CategoryCounts {
  ide: number;
  terminal: number;
  browser: number;
  chat: number;
  other: number;
}

export interface TrackStat {
  title: string;
  artist: string;
  keys: number;
  bestCombo: number;
  peakKpm: number;
  seconds: number;
}

export interface DailyRecord {
  total: number;
  best: number;
  peakKpm: number;
  flowSeconds: number;
  musicFlowSeconds: number;
  completedTapes: number;
  hourly: number[];
  kinds: KindCounts;
  categories: CategoryCounts;
  tracks: Record<string, TrackStat>;
}

export interface DaySummary {
  key: string;
  label: string;
  total: number;
  best: number;
  peakKpm: number;
  flowSeconds: number;
  isToday: boolean;
}

export interface RankedTrack extends TrackStat {
  avgKpm: number;
}

export function createEmptyRecord(): DailyRecord {
  return {
    total: 0,
    best: 0,
    peakKpm: 0,
    flowSeconds: 0,
    musicFlowSeconds: 0,
    completedTapes: 0,
    hourly: Array.from({ length: 24 }, () => 0),
    kinds: { char: 0, space: 0, enter: 0, backspace: 0 },
    categories: { ide: 0, terminal: 0, browser: 0, chat: 0, other: 0 },
    tracks: {},
  };
}

export function dateKeyForOffset(daysAgo: number): { key: string; label: string } {
  const d = new Date();
  d.setDate(d.getDate() - daysAgo);
  const key = `keycombo:${d.getFullYear()}-${d.getMonth() + 1}-${d.getDate()}`;
  const weekdays = ["日", "一", "二", "三", "四", "五", "六"];
  const label = daysAgo === 0 ? "今" : weekdays[d.getDay()];
  return { key, label };
}

export function loadDailyRecord(key: string): DailyRecord {
  const empty = createEmptyRecord();
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return empty;
    const parsed = JSON.parse(raw) as Partial<DailyRecord>;
    const hourly =
      Array.isArray(parsed.hourly) && parsed.hourly.length === 24
        ? parsed.hourly.map((n) => (Number.isFinite(n) ? Number(n) : 0))
        : empty.hourly;
    const kinds: KindCounts = {
      char: parsed.kinds?.char ?? 0,
      space: parsed.kinds?.space ?? 0,
      enter: parsed.kinds?.enter ?? 0,
      backspace: parsed.kinds?.backspace ?? 0,
    };
    const categories: CategoryCounts = {
      ide: parsed.categories?.ide ?? 0,
      terminal: parsed.categories?.terminal ?? 0,
      browser: parsed.categories?.browser ?? 0,
      chat: parsed.categories?.chat ?? 0,
      other: parsed.categories?.other ?? 0,
    };
    const tracks: Record<string, TrackStat> =
      parsed.tracks && typeof parsed.tracks === "object" ? parsed.tracks : {};
    return {
      total: parsed.total ?? 0,
      best: parsed.best ?? 0,
      peakKpm: parsed.peakKpm ?? 0,
      flowSeconds: parsed.flowSeconds ?? 0,
      musicFlowSeconds: parsed.musicFlowSeconds ?? 0,
      completedTapes: parsed.completedTapes ?? 0,
      hourly,
      kinds,
      categories,
      tracks,
    };
  } catch {
    return empty;
  }
}

export function saveDailyRecord(key: string, rec: DailyRecord) {
  try {
    // 防止单日听歌过多撑大 localStorage，最多保留击键最高的 35 首曲目
    const entries = Object.entries(rec.tracks);
    if (entries.length > 35) {
      entries.sort((a, b) => b[1].keys - a[1].keys || b[1].seconds - a[1].seconds);
      rec.tracks = Object.fromEntries(entries.slice(0, 35));
    }
    localStorage.setItem(key, JSON.stringify(rec));
  } catch {
    // ignore storage errors
  }
}

export function recordKeystroke(
  rec: DailyRecord,
  kind: KeyKind,
  category: AppCategory,
  currentCombo: number,
  currentKpm: number
) {
  const hour = new Date().getHours();
  if (kind !== "backspace") {
    rec.total += 1;
    rec.hourly[hour] = (rec.hourly[hour] ?? 0) + 1;
    rec.categories[category] = (rec.categories[category] ?? 0) + 1;
    if (currentCombo > rec.best) rec.best = currentCombo;
    if (currentKpm > rec.peakKpm) rec.peakKpm = currentKpm;
  }
  rec.kinds[kind] = (rec.kinds[kind] ?? 0) + 1;
}

export function recordTrackKeystroke(
  rec: DailyRecord,
  title: string,
  artist: string,
  kind: KeyKind,
  currentCombo: number,
  currentKpm: number
) {
  const t = title.trim();
  if (!t || kind === "backspace") return;
  const a = artist.trim();
  const key = `${t}||${a}`;
  const slot =
    rec.tracks[key] ??
    (rec.tracks[key] = {
      title: t,
      artist: a,
      keys: 0,
      bestCombo: 0,
      peakKpm: 0,
      seconds: 0,
    });
  slot.keys += 1;
  if (currentCombo > slot.bestCombo) slot.bestCombo = currentCombo;
  if (currentKpm > slot.peakKpm) slot.peakKpm = currentKpm;
}

export function recordTrackSecond(rec: DailyRecord, title: string, artist: string) {
  const t = title.trim();
  if (!t) return;
  const a = artist.trim();
  const key = `${t}||${a}`;
  const slot =
    rec.tracks[key] ??
    (rec.tracks[key] = {
      title: t,
      artist: a,
      keys: 0,
      bestCombo: 0,
      peakKpm: 0,
      seconds: 0,
    });
  slot.seconds += 1;
}

export function getTopCodingTracks(rec: DailyRecord, limit = 3): RankedTrack[] {
  return Object.values(rec.tracks)
    .filter((t) => t.keys >= 5)
    .sort((a, b) => b.keys - a.keys || b.bestCombo - a.bestCombo)
    .slice(0, limit)
    .map((t) => ({
      ...t,
      avgKpm: t.seconds >= 10 ? Math.round((t.keys / t.seconds) * 60) : t.peakKpm,
    }));
}

export function computeCodingFocusPct(rec: DailyRecord): number {
  const c = rec.categories;
  const sum = c.ide + c.terminal + c.browser + c.chat + c.other;
  if (sum <= 0) return 0;
  return Math.round(((c.ide + c.terminal) / sum) * 100);
}

export function buildPastSixDaysSummaries(): DaySummary[] {
  const list: DaySummary[] = [];
  for (let offset = 6; offset >= 1; offset--) {
    const { key, label } = dateKeyForOffset(offset);
    const rec = loadDailyRecord(key);
    list.push({
      key,
      label,
      total: rec.total,
      best: rec.best,
      peakKpm: rec.peakKpm,
      flowSeconds: rec.flowSeconds,
      isToday: false,
    });
  }
  return list;
}

export function mergeWeekSummaries(pastSix: DaySummary[], todayRec: DailyRecord): DaySummary[] {
  const { key, label } = dateKeyForOffset(0);
  return [
    ...pastSix,
    {
      key,
      label,
      total: todayRec.total,
      best: todayRec.best,
      peakKpm: todayRec.peakKpm,
      flowSeconds: todayRec.flowSeconds,
      isToday: true,
    },
  ];
}

export function buildWeekSummaries(todayRec: DailyRecord): DaySummary[] {
  return mergeWeekSummaries(buildPastSixDaysSummaries(), todayRec);
}

export function formatShortCount(n: number): string {
  if (n >= 1000) return `${(n / 1000).toFixed(1)}k`;
  return String(n);
}

export function formatFlowDuration(seconds: number): string {
  if (seconds < 60) return `${seconds}s`;
  const mins = Math.floor(seconds / 60);
  if (mins < 60) return `${mins}m`;
  const h = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${h}h${rem}m` : `${h}h`;
}
