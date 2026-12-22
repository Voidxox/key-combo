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
  backspaces?: number;
  flowSeconds?: number;
  bestCombo: number;
  peakKpm: number;
  seconds: number;
}

export interface AgentDailyStats {
  turns: number;
  workingSeconds: number;
  attentionCount: number;
  maxConcurrent: number;
  bySource: Record<string, number>;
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
  agent?: AgentDailyStats;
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
  smoothnessPct: number;
}

export interface LifetimeSummary {
  totalKeys: number;
  totalFlowSeconds: number;
  bestCombo: number;
  totalTapes: number;
  activeDays: number;
}

export function createEmptyAgentStats(): AgentDailyStats {
  return {
    turns: 0,
    workingSeconds: 0,
    attentionCount: 0,
    maxConcurrent: 0,
    bySource: {},
  };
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
    agent: createEmptyAgentStats(),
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
    const rawAgent = parsed.agent;
    const agent: AgentDailyStats = {
      turns: Number.isFinite(rawAgent?.turns) ? Number(rawAgent!.turns) : 0,
      workingSeconds: Number.isFinite(rawAgent?.workingSeconds)
        ? Number(rawAgent!.workingSeconds)
        : 0,
      attentionCount: Number.isFinite(rawAgent?.attentionCount)
        ? Number(rawAgent!.attentionCount)
        : 0,
      maxConcurrent: Number.isFinite(rawAgent?.maxConcurrent)
        ? Number(rawAgent!.maxConcurrent)
        : 0,
      bySource:
        rawAgent?.bySource && typeof rawAgent.bySource === "object" ? { ...rawAgent.bySource } : {},
    };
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
      agent,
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
  if (!t) return;
  const a = artist.trim();
  const key = `${t}||${a}`;
  const slot =
    rec.tracks[key] ??
    (rec.tracks[key] = {
      title: t,
      artist: a,
      keys: 0,
      backspaces: 0,
      flowSeconds: 0,
      bestCombo: 0,
      peakKpm: 0,
      seconds: 0,
    });
  if (kind === "backspace") {
    slot.backspaces = (slot.backspaces ?? 0) + 1;
    return;
  }
  slot.keys += 1;
  if (currentCombo > slot.bestCombo) slot.bestCombo = currentCombo;
  if (currentKpm > slot.peakKpm) slot.peakKpm = currentKpm;
}

export function recordTrackSecond(
  rec: DailyRecord,
  title: string,
  artist: string,
  inFlow = false
) {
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
      backspaces: 0,
      flowSeconds: 0,
      bestCombo: 0,
      peakKpm: 0,
      seconds: 0,
    });
  slot.seconds += 1;
  if (inFlow) {
    slot.flowSeconds = (slot.flowSeconds ?? 0) + 1;
  }
}

export function recordAgentTransition(
  rec: DailyRecord,
  source: string,
  state: "working" | "attention" | "done" | "error",
  activeCount: number
) {
  const agent = rec.agent ?? (rec.agent = createEmptyAgentStats());
  if (activeCount > agent.maxConcurrent) {
    agent.maxConcurrent = activeCount;
  }
  const srcKey = source.trim().toLowerCase() || "agent";
  if (state === "done") {
    agent.turns += 1;
    agent.bySource[srcKey] = (agent.bySource[srcKey] ?? 0) + 1;
  } else if (state === "attention") {
    agent.attentionCount += 1;
  }
}

export function recordAgentWorkingSecond(rec: DailyRecord, activeWorkingCount: number) {
  if (activeWorkingCount <= 0) return;
  const agent = rec.agent ?? (rec.agent = createEmptyAgentStats());
  agent.workingSeconds += 1;
  if (activeWorkingCount > agent.maxConcurrent) {
    agent.maxConcurrent = activeWorkingCount;
  }
}

export function getTopCodingTracks(rec: DailyRecord, limit = 3): RankedTrack[] {
  const scoreTrack = (t: TrackStat): number => {
    const bs = t.backspaces ?? 0;
    const smooth = t.keys / Math.max(1, t.keys + bs);
    const flowBonus = (t.flowSeconds ?? 0) * 2.5;
    return (t.keys + flowBonus) * (0.7 + 0.3 * smooth);
  };
  return Object.values(rec.tracks)
    .filter((t) => t.keys >= 5)
    .sort((a, b) => scoreTrack(b) - scoreTrack(a) || b.bestCombo - a.bestCombo)
    .slice(0, limit)
    .map((t) => {
      const bs = t.backspaces ?? 0;
      const smoothnessPct = Math.round((t.keys / Math.max(1, t.keys + bs)) * 100);
      return {
        ...t,
        avgKpm: t.seconds >= 10 ? Math.round((t.keys / t.seconds) * 60) : t.peakKpm,
        smoothnessPct,
      };
    });
}

/** 启动/跨日/导入备份时执行一次，聚合除今日外的历史生涯基准（避免展开抽屉 O(N) 重复扫描 localStorage） */
export function computePastLifetimeBase(todayKey: string): LifetimeSummary {
  let totalKeys = 0;
  let totalFlowSeconds = 0;
  let bestCombo = 0;
  let totalTapes = 0;
  let activeDays = 0;

  try {
    const dayKeyRe = /^keycombo:\d{4}-\d{1,2}-\d{1,2}$/;
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (!k || k === todayKey || !dayKeyRe.test(k)) continue;
      const rec = loadDailyRecord(k);
      if (
        rec.total > 0 ||
        rec.flowSeconds > 0 ||
        rec.completedTapes > 0 ||
        (rec.agent?.turns ?? 0) > 0
      ) {
        totalKeys += rec.total;
        totalFlowSeconds += rec.flowSeconds;
        if (rec.best > bestCombo) bestCombo = rec.best;
        totalTapes += rec.completedTapes;
        activeDays += 1;
      }
    }
  } catch {
    // ignore storage errors
  }

  return {
    totalKeys,
    totalFlowSeconds,
    bestCombo,
    totalTapes,
    activeDays,
  };
}

/** O(1) 实时合并历史基准与今日记录，零存储扫描 */
export function mergeLifetimeSummary(
  pastBase: LifetimeSummary,
  todayRec: DailyRecord
): LifetimeSummary {
  const todayActive =
    todayRec.total > 0 ||
    todayRec.flowSeconds > 0 ||
    todayRec.completedTapes > 0 ||
    (todayRec.agent?.turns ?? 0) > 0;
  return {
    totalKeys: pastBase.totalKeys + todayRec.total,
    totalFlowSeconds: pastBase.totalFlowSeconds + todayRec.flowSeconds,
    bestCombo: Math.max(pastBase.bestCombo, todayRec.best),
    totalTapes: pastBase.totalTapes + todayRec.completedTapes,
    activeDays: pastBase.activeDays + (todayActive ? 1 : 0),
  };
}

export function computeLifetimeSummary(todayKey: string, todayRec: DailyRecord): LifetimeSummary {
  return mergeLifetimeSummary(computePastLifetimeBase(todayKey), todayRec);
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
