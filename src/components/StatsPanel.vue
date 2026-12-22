<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import {
  Check,
  ChevronLeft,
  Copy,
  Crosshair,
  Disc3,
  Flame,
  ListMusic,
  Music2,
  Pause,
  Play,
  Quote,
  RotateCcw,
  Search,
  ShieldCheck,
  SkipBack,
  SkipForward,
  Square,
  Upload,
  Volume2,
  X,
} from "lucide-vue-next";
import type { AmbienceMode, SoundMode, SoundPackSummary } from "../audio/synthEngine";
import { collectFilesFromDataTransfer } from "../audio/mechvibesPack";
import type { VizMode } from "./PulseScope.vue";
import type {
  LyricCandidate,
  LyricLine,
  LyricLookupStatus,
  LyricMotionStyle,
  LyricSubMode,
  LyricSnapshot,
} from "../utils/lyricsClient";
import {
  computeCodingFocusPct,
  formatFlowDuration,
  formatShortCount,
  getTopCodingTracks,
  type AppCategory,
  type DailyRecord,
  type DaySummary,
  type LifetimeSummary,
} from "../utils/statsStore";
import { exportDailyShareCard } from "../utils/shareCard";
import type { LyricQuoteStyle } from "../utils/lyricQuoteCard";

export interface MediaInfo {
  title: string;
  artist: string;
  album: string;
  sourceApp: string;
  isPlaying: boolean;
  hasSession: boolean;
  positionMs: number;
  durationMs: number;
  anchorWallMs: number;
  playbackRateX100?: number;
  coverDataUrl: string | null;
  coverUnchanged?: boolean;
}

type PanelTab = "music" | "rhythm" | "focus" | "settings";
type ChartView = "24h" | "7d";
type ChassisTheme = "obsidian" | "field";
type ThemePref = "auto" | ChassisTheme;
type HotkeyMode = "ctrl_alt" | "ctrl_shift_alt" | "off";

const props = defineProps<{
  today: DailyRecord;
  week: DaySummary[];
  lifetime: LifetimeSummary;
  theme: ChassisTheme;
  themePref: ThemePref;
  hotkeyMode: HotkeyMode;
  clickThroughDim: boolean;
  lyricSubMode: LyricSubMode;
  lyricQuoteStyle: LyricQuoteStyle;
  hasTranslation: boolean;
  hasRomaji: boolean;
  accentHex: string;
  accentInk: string;
  accentBg: string;
  accentText: string;
  autoDim: boolean;
  codeOnly: boolean;
  autostart: boolean;
  flowGoalMins: number;
  mediaInfo: MediaInfo;
  mediaDisplayPos: number;
  isDedicatedSource: boolean;
  hasSyncedLyrics: boolean;
  lyricLines: LyricLine[];
  lyricCandidates: LyricCandidate[];
  lyricCandidate: LyricCandidate | null;
  lyricSnap: LyricSnapshot;
  lyricStatus: "idle" | "loading" | LyricLookupStatus;
  lyricSourceLabel: string;
  lyricHasWordSync: boolean;
  lyricCandidateIndex: number;
  lyricCandidateCount: number;
  lyricOffsetSecs: number;
  playerOffsetSecs: number;
  totalLyricOffsetSecs: number;
  getLyricClock?: () => number;
  spectrumActive: boolean;
  ambienceMode: AmbienceMode;
  ambienceVolume: number;
  smartAntiClash: boolean;
  showLyrics: boolean;
  lyricStyle: LyricMotionStyle;
  dynamicColor: boolean;
  vizMode: VizMode;
  focusTapeMins: number;
  focusTapeRunning: boolean;
  focusTapePaused: boolean;
  focusTapeRemaining: number;
  focusTapeBreakOffer: boolean;
  focusBreakRunning: boolean;
  focusBreakRemaining: number;
  soundMode: SoundMode;
  currentChord: string;
  keyUpSound: boolean;
  spatialSound: boolean;
  musicDucking: boolean;
  customPack: SoundPackSummary | null;
}>();

const emit = defineEmits<{
  close: [];
  resetToday: [];
  "update:theme": [value: ThemePref];
  "update:themePref": [value: ThemePref];
  "update:hotkeyMode": [value: HotkeyMode];
  "update:clickThroughDim": [value: boolean];
  "update:lyricSubMode": [value: LyricSubMode];
  "update:lyricQuoteStyle": [value: LyricQuoteStyle];
  exportLyricQuote: [indices: number[], textOnly: boolean];
  "update:autoDim": [value: boolean];
  "update:codeOnly": [value: boolean];
  "update:autostart": [value: boolean];
  "update:ambienceMode": [value: AmbienceMode];
  "update:ambienceVolume": [value: number];
  "update:smartAntiClash": [value: boolean];
  "update:keyUpSound": [value: boolean];
  "update:spatialSound": [value: boolean];
  "update:musicDucking": [value: boolean];
  importSoundPack: [files: FileList | File[]];
  clearSoundPack: [];
  selectCustomPack: [];
  selectSoundMode: [mode: SoundMode];
  importLocalLrc: [rawText: string, fileName: string];
  "update:showLyrics": [value: boolean];
  "update:lyricStyle": [value: LyricMotionStyle];
  "update:dynamicColor": [value: boolean];
  "update:vizMode": [value: VizMode];
  nudgeLyricOffset: [delta: number];
  resetLyricOffset: [];
  nudgePlayerOffset: [delta: number];
  resetPlayerOffset: [];
  syncLyricToLine: [lineTimeSecs: number, scope: "track" | "player"];
  selectLyricCandidate: [index: number];
  cycleLyricCandidate: [];
  manualSearchLyrics: [query: string];
  refreshLyrics: [];
  cycleFocusTapeMins: [];
  toggleFocusTape: [];
  toggleFocusTapePause: [];
  toggleFocusBreak: [];
  cycleMediaSession: [];
  lyricSheetOpened: [];
  cycleFlowGoal: [];
  selectJazzMode: [];
  mediaPrev: [];
  mediaPlayPause: [];
  mediaNext: [];
  mediaSeek: [positionSecs: number];
  openSettingsWindow: [];
}>();

const activeTab = ref<PanelTab>("music");
const chartView = ref<ChartView>("24h");
const hoveredHour = ref<number | null>(null);
const hoveredDayIdx = ref<number | null>(null);
const showTrackBoard = ref(false);
const lyricSheetOpen = ref(false);
const candidatePickerOpen = ref(false);
const manualSearchOpen = ref(false);
const quotePickerOpen = ref(false);
const selectedQuoteIndices = ref<number[]>([]);
const quoteFeedback = ref<"idle" | "done">("idle");
const calibrationScope = ref<"track" | "player">("track");
const manualQuery = ref("");
const manualInputRef = ref<HTMLInputElement | null>(null);
const lrcInputRef = ref<HTMLInputElement | null>(null);
const packInputRef = ref<HTMLInputElement | null>(null);
const packDragOver = ref(false);
const lyricDragOver = ref(false);
const lyricListRef = ref<HTMLElement | null>(null);
const quickQuotedIdx = ref<number | null>(null);
const currentHour = ref(new Date().getHours());

function triggerPackImport() {
  if (!packInputRef.value) return;
  packInputRef.value.value = "";
  packInputRef.value.click();
}

function triggerLocalLrcImport() {
  if (!lrcInputRef.value) return;
  lrcInputRef.value.value = "";
  lrcInputRef.value.click();
}

async function onLocalLrcFileChange(ev: Event) {
  const input = ev.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file || !/\.(lrc|txt)$/i.test(file.name) || file.size > 256 * 1024) return;
  emit("importLocalLrc", await file.text(), file.name);
}

function onPackFilesChange(ev: Event) {
  const input = ev.target as HTMLInputElement;
  if (input.files && input.files.length > 0) {
    emit("importSoundPack", input.files);
  }
}

function onPackDragLeave(ev: DragEvent) {
  const host = ev.currentTarget as HTMLElement | null;
  if (host && ev.relatedTarget instanceof Node && host.contains(ev.relatedTarget)) return;
  packDragOver.value = false;
}

async function onPackDrop(ev: DragEvent) {
  packDragOver.value = false;
  if (!ev.dataTransfer) return;
  const files = await collectFilesFromDataTransfer(ev.dataTransfer);
  if (files.length > 0) {
    emit("importSoundPack", files);
  }
}

function onLocalLrcDragLeave(ev: DragEvent) {
  const host = ev.currentTarget as HTMLElement | null;
  if (host && ev.relatedTarget instanceof Node && host.contains(ev.relatedTarget)) return;
  lyricDragOver.value = false;
}

async function onLocalLrcDrop(ev: DragEvent) {
  lyricDragOver.value = false;
  const file = ev.dataTransfer?.files[0];
  if (!file || !/\.(lrc|txt)$/i.test(file.name) || file.size > 256 * 1024) return;
  emit("importLocalLrc", await file.text(), file.name);
}
const userBrowsingLyrics = ref(false);
const seekHoverRatio = ref<number | null>(null);
const seekDragging = ref(false);
const progressTrackRef = ref<HTMLElement | null>(null);

const activeScopeOffset = computed(() =>
  calibrationScope.value === "player" ? props.playerOffsetSecs : props.lyricOffsetSecs
);

let browseResumeTimer: number | null = null;
let quoteFeedbackTimer: number | null = null;
let quoteCloseTimer: number | null = null;
let quickQuoteTimer: number | null = null;
const hourRefreshTimer: number = window.setInterval(() => {
  const h = new Date().getHours();
  if (h !== currentHour.value) {
    currentHour.value = h;
  }
}, 30_000);

function handleEscape(): boolean {
  if (manualSearchOpen.value) {
    manualSearchOpen.value = false;
    return true;
  }
  if (candidatePickerOpen.value) {
    candidatePickerOpen.value = false;
    return true;
  }
  if (quotePickerOpen.value) {
    quotePickerOpen.value = false;
    selectedQuoteIndices.value = [];
    userBrowsingLyrics.value = false;
    return true;
  }
  if (lyricSheetOpen.value) {
    lyricSheetOpen.value = false;
    return true;
  }
  return false;
}

function handleSpaceSync(): boolean {
  if (!lyricSheetOpen.value || !props.hasSyncedLyrics || manualSearchOpen.value || quotePickerOpen.value) {
    return false;
  }
  const idx = props.lyricSnap.index >= 0 ? props.lyricSnap.index : 0;
  const line = props.lyricLines[idx];
  if (!line) return false;
  emit("syncLyricToLine", line.time, calibrationScope.value);
  return true;
}

defineExpose({ handleEscape, handleSpaceSync });

function openLyricSheet() {
  lyricSheetOpen.value = true;
  candidatePickerOpen.value = false;
  quotePickerOpen.value = false;
  selectedQuoteIndices.value = [];
  emit("lyricSheetOpened");
  void nextTick(() => scrollActiveLyricIntoView("auto"));
}

function toggleQuotePicker() {
  if (!props.hasSyncedLyrics) return;
  quotePickerOpen.value = !quotePickerOpen.value;
  if (quotePickerOpen.value) {
    candidatePickerOpen.value = false;
    manualSearchOpen.value = false;
    userBrowsingLyrics.value = true;
    if (browseResumeTimer !== null) {
      window.clearTimeout(browseResumeTimer);
      browseResumeTimer = null;
    }
    const defaultIdx =
      props.lyricSnap.index >= 0 && props.lyricSnap.index < props.lyricLines.length
        ? props.lyricSnap.index
        : 0;
    selectedQuoteIndices.value = [defaultIdx];
  } else {
    selectedQuoteIndices.value = [];
    userBrowsingLyrics.value = false;
  }
}

function toggleQuoteLineSelection(idx: number) {
  const cur = selectedQuoteIndices.value;
  const pos = cur.indexOf(idx);
  if (pos >= 0) {
    selectedQuoteIndices.value = cur.filter((v) => v !== idx);
  } else if (cur.length >= 4) {
    selectedQuoteIndices.value = [...cur.slice(1), idx].sort((a, b) => a - b);
  } else {
    selectedQuoteIndices.value = [...cur, idx].sort((a, b) => a - b);
  }
}

function handleQuickQuoteLine(idx: number, ev: MouseEvent) {
  emit("exportLyricQuote", [idx], ev.shiftKey);
  quickQuotedIdx.value = idx;
  if (quickQuoteTimer !== null) window.clearTimeout(quickQuoteTimer);
  quickQuoteTimer = window.setTimeout(() => {
    quickQuotedIdx.value = null;
  }, 1100);
}

function submitSelectedQuote(textOnly: boolean) {
  if (selectedQuoteIndices.value.length === 0) return;
  emit("exportLyricQuote", [...selectedQuoteIndices.value], textOnly);
  quoteFeedback.value = "done";
  if (quoteFeedbackTimer !== null) window.clearTimeout(quoteFeedbackTimer);
  quoteFeedbackTimer = window.setTimeout(() => {
    quoteFeedback.value = "idle";
  }, 1400);
  if (quoteCloseTimer !== null) window.clearTimeout(quoteCloseTimer);
  quoteCloseTimer = window.setTimeout(() => {
    quotePickerOpen.value = false;
    selectedQuoteIndices.value = [];
    userBrowsingLyrics.value = false;
  }, 420);
}

function toggleManualSearch() {
  manualSearchOpen.value = !manualSearchOpen.value;
  if (manualSearchOpen.value) {
    candidatePickerOpen.value = false;
    manualQuery.value = props.mediaInfo.artist
      ? `${props.mediaInfo.title} ${props.mediaInfo.artist}`
      : props.mediaInfo.title;
    void nextTick(() => {
      manualInputRef.value?.focus();
      manualInputRef.value?.select();
    });
  }
}

function submitManualSearch() {
  const q = manualQuery.value.trim();
  if (!q) return;
  emit("manualSearchLyrics", q);
  manualSearchOpen.value = false;
}

function handleNudgeOffset(sign: -1 | 1, ev: MouseEvent, forceScope?: "track" | "player") {
  const step = ev.shiftKey ? 0.5 : 0.1;
  const scope = forceScope ?? calibrationScope.value;
  if (scope === "player") {
    emit("nudgePlayerOffset", sign * step);
  } else {
    emit("nudgeLyricOffset", sign * step);
  }
}

function handleResetActiveOffset() {
  if (calibrationScope.value === "player") {
    emit("resetPlayerOffset");
  } else {
    emit("resetLyricOffset");
  }
}

function handleLyricLineClick(line: LyricLine) {
  if (!props.mediaInfo.hasSession) return;
  const targetSecs = Math.max(0, line.time - props.totalLyricOffsetSecs);
  userBrowsingLyrics.value = false;
  emit("mediaSeek", targetSecs);
}

function handleTapSyncLine(line: LyricLine) {
  if (!props.mediaInfo.hasSession) return;
  userBrowsingLyrics.value = false;
  emit("syncLyricToLine", line.time, calibrationScope.value);
}

function cycleLyricSubMode() {
  const options: LyricSubMode[] = [
    ...(props.hasTranslation ? ["trans" as const] : []),
    ...(props.hasRomaji ? ["roma" as const] : []),
    "off",
  ];
  const index = options.indexOf(props.lyricSubMode);
  emit("update:lyricSubMode", options[(index + 1 + options.length) % options.length]);
}

function onLyricListUserInteract() {
  userBrowsingLyrics.value = true;
  if (browseResumeTimer !== null) window.clearTimeout(browseResumeTimer);
  if (quotePickerOpen.value) return;
  browseResumeTimer = window.setTimeout(() => {
    userBrowsingLyrics.value = false;
  }, 3500);
}

function scrollActiveLyricIntoView(behavior: ScrollBehavior = "smooth") {
  if (!lyricSheetOpen.value || userBrowsingLyrics.value) return;
  const container = lyricListRef.value;
  const idx = props.lyricSnap.index;
  if (!container || idx < 0) return;
  const target = container.querySelector<HTMLElement>(`[data-lyric-idx="${idx}"]`);
  if (!target) return;
  const top = target.offsetTop - container.clientHeight * 0.36 + target.clientHeight * 0.5;
  container.scrollTo({ top: Math.max(0, top), behavior });
}

watch(
  () => [props.lyricSnap.index, lyricSheetOpen.value],
  ([, open]) => {
    if (open) {
      void nextTick(() => scrollActiveLyricIntoView("smooth"));
    }
  }
);

watch(
  () => `${props.mediaInfo.title}||${props.mediaInfo.artist}`,
  () => {
    candidatePickerOpen.value = false;
    manualSearchOpen.value = false;
    quotePickerOpen.value = false;
    selectedQuoteIndices.value = [];
    userBrowsingLyrics.value = false;
  }
);

const shareState = ref<"idle" | "copied" | "downloaded">("idle");
const resetArmed = ref(false);
const resetDone = ref(false);

let shareTimer: number | null = null;
let resetArmTimer: number | null = null;
let resetDoneTimer: number | null = null;

const isLight = computed(() => props.theme === "field");
const hotkeyPrefix = computed(() =>
  props.hotkeyMode === "ctrl_shift_alt" ? "Ctrl+Shift+Alt" : "Ctrl+Alt"
);
const directSoundModes: { id: SoundMode; label: string }[] = [
  { id: "thock", label: "麻将" },
  { id: "topre", label: "电容" },
  { id: "panda", label: "熊猫" },
  { id: "creamy", label: "奶油" },
  { id: "zen", label: "木鱼" },
  { id: "synth", label: "爵士" },
  { id: "mute", label: "静音" },
];
const hourMax = computed(() => Math.max(1, ...props.today.hourly));
const weekMax = computed(() => Math.max(1, ...props.week.map((d) => d.total)));
const weekSum = computed(() => props.week.reduce((acc, d) => acc + d.total, 0));
const activeDays = computed(() => props.week.filter((d) => d.total > 0).length);

const codingFocusPct = computed(() => computeCodingFocusPct(props.today));
const musicFlowPct = computed(() => {
  if (props.today.flowSeconds <= 0) return 0;
  return Math.min(100, Math.round((props.today.musicFlowSeconds / props.today.flowSeconds) * 100));
});
const topCodingTracks = computed(() => getTopCodingTracks(props.today, 3));
const topCodingTrack = computed(() => topCodingTracks.value[0] ?? null);

const flowGoalSecs = computed(() => Math.max(1, props.flowGoalMins * 60));
const flowGoalPct = computed(() =>
  Math.min(100, Math.round((props.today.flowSeconds / flowGoalSecs.value) * 100))
);

const mediaDurationSecs = computed(() => Math.floor(props.mediaInfo.durationMs / 1000));

const effectiveProgressPct = computed(() => {
  if (seekHoverRatio.value !== null && seekDragging.value) {
    return Math.round(seekHoverRatio.value * 100);
  }
  if (props.mediaInfo.durationMs <= 0) return 0;
  return Math.min(100, Math.round(((props.mediaDisplayPos * 1000) / props.mediaInfo.durationMs) * 100));
});

const displayedTimeSecs = computed(() => {
  if (seekHoverRatio.value !== null && mediaDurationSecs.value > 0) {
    return seekHoverRatio.value * mediaDurationSecs.value;
  }
  return props.mediaDisplayPos;
});

function ratioFromPointerEvent(ev: PointerEvent | MouseEvent): number | null {
  const el = progressTrackRef.value;
  if (!el) return null;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0) return null;
  return Math.min(1, Math.max(0, (ev.clientX - rect.left) / rect.width));
}

function onProgressPointerDown(ev: PointerEvent) {
  if (!props.mediaInfo.hasSession || mediaDurationSecs.value <= 0) return;
  const r = ratioFromPointerEvent(ev);
  if (r === null) return;
  seekDragging.value = true;
  seekHoverRatio.value = r;
  (ev.currentTarget as HTMLElement | null)?.setPointerCapture?.(ev.pointerId);
}

function onProgressPointerMove(ev: PointerEvent) {
  if (!props.mediaInfo.hasSession || mediaDurationSecs.value <= 0) return;
  const r = ratioFromPointerEvent(ev);
  if (r !== null) {
    seekHoverRatio.value = r;
  }
}

function onProgressPointerUp(ev: PointerEvent) {
  if (!seekDragging.value) return;
  seekDragging.value = false;
  const r = ratioFromPointerEvent(ev) ?? seekHoverRatio.value;
  if (r !== null && mediaDurationSecs.value > 0) {
    emit("mediaSeek", r * mediaDurationSecs.value);
  }
  (ev.currentTarget as HTMLElement | null)?.releasePointerCapture?.(ev.pointerId);
}

function onProgressPointerLeave() {
  if (!seekDragging.value) {
    seekHoverRatio.value = null;
  }
}

function formatTrackTime(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

const chartReadout = computed(() => {
  if (chartView.value === "24h") {
    if (hoveredHour.value !== null) {
      const h = hoveredHour.value;
      const val = props.today.hourly[h] ?? 0;
      return `${String(h).padStart(2, "0")}:00 · ${val.toLocaleString()} 击键`;
    }
    return `今日 24H · 当前 ${String(currentHour.value).padStart(2, "0")}:00`;
  }
  if (hoveredDayIdx.value !== null) {
    const day = props.week[hoveredDayIdx.value];
    if (day) {
      const name = day.isToday ? "今天" : `周${day.label}`;
      const flowPart = day.flowSeconds > 0 ? ` · 心流 ${formatFlowDuration(day.flowSeconds)}` : "";
      return `${name} · ${formatShortCount(day.total)}${flowPart} · ×${day.best}`;
    }
  }
  return `近 7 日 · ${formatShortCount(weekSum.value)} (${activeDays.value}/7天)`;
});

const categoryRows = computed(() => {
  const c = props.today.categories;
  const total = c.ide + c.terminal + c.browser + c.chat + c.other;
  const denom = Math.max(1, total);
  const defs: { key: AppCategory; label: string; colorClass: string }[] = [
    { key: "ide", label: "编码 IDE", colorClass: props.accentBg },
    { key: "terminal", label: "终端 CLI", colorClass: "bg-emerald-500" },
    { key: "browser", label: "浏览器", colorClass: "bg-sky-500" },
    { key: "chat", label: "沟通协作", colorClass: "bg-amber-500" },
    { key: "other", label: "其他应用", colorClass: isLight.value ? "bg-zinc-400" : "bg-zinc-500" },
  ];
  return defs.map((item) => {
    const count = c[item.key] ?? 0;
    const pct = total > 0 ? Math.round((count / denom) * 100) : 0;
    return { ...item, count, pct };
  });
});

const kindShare = computed(() => {
  const k = props.today.kinds;
  const sum = Math.max(1, k.char + k.space + k.enter + k.backspace);
  return {
    charPct: Math.round((k.char / sum) * 100),
    spacePct: Math.round((k.space / sum) * 100),
    enterPct: Math.round((k.enter / sum) * 100),
    backPct: Math.round((k.backspace / sum) * 100),
  };
});

async function handleShareCard() {
  try {
    const res = await exportDailyShareCard(
      props.today,
      props.week,
      props.mediaInfo.coverDataUrl,
      props.accentHex,
      props.mediaInfo.title
        ? { title: props.mediaInfo.title, artist: props.mediaInfo.artist }
        : null,
      props.theme
    );
    shareState.value = res;
    if (shareTimer !== null) window.clearTimeout(shareTimer);
    shareTimer = window.setTimeout(() => {
      shareState.value = "idle";
    }, 1800);
  } catch {
    // ignore
  }
}

function handleResetClick() {
  if (!resetArmed.value) {
    resetArmed.value = true;
    if (resetArmTimer !== null) window.clearTimeout(resetArmTimer);
    resetArmTimer = window.setTimeout(() => {
      resetArmed.value = false;
    }, 3000);
    return;
  }

  resetArmed.value = false;
  if (resetArmTimer !== null) window.clearTimeout(resetArmTimer);
  emit("resetToday");
  resetDone.value = true;
  if (resetDoneTimer !== null) window.clearTimeout(resetDoneTimer);
  resetDoneTimer = window.setTimeout(() => {
    resetDone.value = false;
  }, 1600);
}

function onAmbienceRangeInput(ev: Event) {
  const target = ev.target as HTMLInputElement;
  const val = Number(target.value);
  if (Number.isFinite(val)) {
    emit("update:ambienceVolume", Math.min(1, Math.max(0.05, val / 100)));
  }
}

onBeforeUnmount(() => {
  window.clearInterval(hourRefreshTimer);
  if (shareTimer !== null) window.clearTimeout(shareTimer);
  if (resetArmTimer !== null) window.clearTimeout(resetArmTimer);
  if (resetDoneTimer !== null) window.clearTimeout(resetDoneTimer);
  if (browseResumeTimer !== null) window.clearTimeout(browseResumeTimer);
  if (quoteFeedbackTimer !== null) window.clearTimeout(quoteFeedbackTimer);
  if (quoteCloseTimer !== null) window.clearTimeout(quoteCloseTimer);
  if (quickQuoteTimer !== null) window.clearTimeout(quickQuoteTimer);
});
</script>

<template>
  <!-- 一体化可展开精密 4-Tab 抽屉（匹配 388×384 机身，剩余 ~286px 充裕高度） -->
  <div
    data-no-drag
    class="relative z-10 flex min-h-0 flex-1 cursor-default flex-col overflow-hidden border-t px-3.5 py-2.5"
    :class="isLight ? 'border-black/[0.08] bg-black/[0.02]' : 'border-white/[0.08] bg-black/[0.22]'"
    @dblclick.stop
  >
    <!-- 顶栏：4-Tab 分段导航 + 节律卡导出 + 收起（空隙支持直接拖拽整个抽屉） -->
    <div data-drag-allow class="flex h-[24px] shrink-0 cursor-grab items-center justify-between active:cursor-grabbing">
      <div
        class="flex items-center rounded-[7px] p-[2px]"
        :class="isLight ? 'bg-black/[0.06]' : 'bg-white/[0.06]'"
      >
        <button
          v-for="tab in [
            { id: 'music', label: '音乐' },
            { id: 'rhythm', label: '节律' },
            { id: 'focus', label: '专注' },
            { id: 'settings', label: '设置' },
          ] as const"
          :key="tab.id"
          type="button"
          class="flex items-center gap-1 rounded-[5px] px-2 py-[3px] text-[10.5px] leading-none font-medium transition-all"
          :class="
            activeTab === tab.id
              ? isLight
                ? 'bg-white text-zinc-900 shadow-xs'
                : 'bg-white/[0.14] text-zinc-50'
              : isLight
                ? 'text-zinc-500 hover:text-zinc-800'
                : 'text-zinc-400 hover:text-zinc-200'
          "
          @click.stop="activeTab = tab.id"
        >
          <span>{{ tab.label }}</span>
          <span
            v-if="tab.id === 'music' && (mediaInfo.isPlaying || focusTapeRunning)"
            class="h-[4px] w-[4px] rounded-full"
            :style="{
              backgroundColor: focusTapeRunning && !focusTapePaused ? '#f43f5e' : accentHex,
            }"
          />
        </button>
      </div>

      <div class="flex items-center gap-1.5">
        <button
          type="button"
          class="tactile-btn font-tech flex h-[22px] items-center gap-1 rounded-[6px] px-2 text-[10px]"
          :class="
            shareState !== 'idle'
              ? 'bg-emerald-500/20 text-emerald-500'
              : isLight
                ? 'border border-black/[0.08] bg-white/80 text-zinc-700 hover:bg-white'
                : 'border border-white/[0.08] bg-white/[0.06] text-zinc-300 hover:bg-white/[0.12] hover:text-white'
          "
          title="生成今日编码节律卡（含 24 小时节律、近 7 日趋势与提速曲目）"
          @click.stop="handleShareCard"
        >
          <Check v-if="shareState !== 'idle'" class="h-3 w-3" />
          <Copy v-else class="h-3 w-3" />
          <span>{{
            shareState === "copied" ? "已复制" : shareState === "downloaded" ? "已保存" : "节律卡"
          }}</span>
        </button>

        <button
          type="button"
          class="flex h-[22px] w-[22px] items-center justify-center rounded-[6px] transition-colors"
          :class="
            isLight
              ? 'text-zinc-500 hover:bg-black/[0.07] hover:text-zinc-900'
              : 'text-zinc-500 hover:bg-white/[0.10] hover:text-zinc-100'
          "
          title="收起副屏 (Esc)"
          @click.stop="emit('close')"
        >
          <X class="h-3.5 w-3.5" />
        </button>
      </div>
    </div>

    <!-- TAB 0: 音乐 (Apple Music 专辑封面 + 进度条 + 氛围底噪 + 专注磁带/频谱形态 + 歌词/取色/防串调) -->
    <div v-if="activeTab === 'music'" class="flex min-h-0 flex-1 flex-col justify-between pt-2">
      <!-- 1. 正在播放卡片 -->
      <div
        class="flex shrink-0 flex-col justify-between rounded-[9px] border px-2.5 py-1.5"
        :class="
          isLight
            ? 'border-black/[0.07] bg-white/80'
            : 'border-white/[0.07] bg-white/[0.035]'
        "
      >
        <div class="flex items-center justify-between gap-2.5">
          <div class="flex min-w-0 flex-1 items-center gap-2.5">
            <div
              class="relative h-9 w-9 shrink-0 overflow-hidden rounded-[8px] border"
              :class="
                isLight
                  ? 'border-black/[0.08] bg-black/[0.04]'
                  : 'border-white/[0.10] bg-white/[0.05]'
              "
            >
              <img
                v-if="mediaInfo.coverDataUrl"
                :src="mediaInfo.coverDataUrl"
                alt=""
                class="h-full w-full object-cover"
              />
              <div
                v-else
                class="flex h-full w-full items-center justify-center"
                :style="{
                  color: mediaInfo.isPlaying || spectrumActive ? accentHex : undefined,
                }"
                :class="mediaInfo.isPlaying || spectrumActive ? '' : 'text-zinc-500'"
              >
                <Disc3
                  class="h-4 w-4"
                  :class="
                    mediaInfo.isPlaying || spectrumActive
                      ? 'animate-spin [animation-duration:6s]'
                      : ''
                  "
                />
              </div>
            </div>

            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span
                  class="truncate text-[11.5px] leading-tight font-semibold"
                  :class="isLight ? 'text-zinc-900' : 'text-zinc-100'"
                >
                  {{
                    mediaInfo.title ||
                    (spectrumActive ? "检测到系统音频播放" : "未检测到媒体播放")
                  }}
                </span>
                <button
                  v-if="mediaInfo.sourceApp"
                  type="button"
                  class="tactile-btn shrink-0 rounded px-1 py-[1px] text-[8.5px] leading-none font-medium transition-opacity hover:opacity-80"
                  :class="
                    mediaInfo.sourceApp === 'Apple Music'
                      ? 'bg-rose-500/15 text-rose-500'
                      : isLight
                        ? 'bg-black/[0.06] text-zinc-600'
                        : 'bg-white/[0.09] text-zinc-300'
                  "
                  title="点击切换活跃播放器会话（多播放器共存时可手动锁定）"
                  @click.stop="emit('cycleMediaSession')"
                >
                  {{ mediaInfo.sourceApp }} ⇄
                </button>
              </div>
              <div class="mt-0.5 truncate text-[9.5px] leading-tight text-zinc-500">
                {{
                  mediaInfo.artist
                    ? mediaInfo.album
                      ? `${mediaInfo.artist} · ${mediaInfo.album}`
                      : mediaInfo.artist
                    : mediaInfo.hasSession
                      ? mediaInfo.isPlaying
                        ? "系统媒体正在播放"
                        : "已暂停"
                      : "打开 Apple Music / 网易云 / Spotify 即自动锁定"
                }}
              </div>
            </div>
          </div>

          <div class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              class="tactile-btn flex h-7 w-7 items-center justify-center rounded-[7px]"
              :class="
                mediaInfo.hasSession
                  ? isLight
                    ? 'text-zinc-700 hover:bg-black/[0.06]'
                    : 'text-zinc-300 hover:bg-white/[0.10]'
                  : 'cursor-not-allowed text-zinc-500 opacity-35'
              "
              :disabled="!mediaInfo.hasSession"
              title="上一首"
              @click.stop="emit('mediaPrev')"
            >
              <SkipBack class="h-3.5 w-3.5" />
            </button>

            <button
              type="button"
              class="tactile-btn flex h-7 w-7 items-center justify-center rounded-[7px]"
              :class="
                mediaInfo.hasSession
                  ? isLight
                    ? 'bg-zinc-900 text-white hover:bg-zinc-800'
                    : 'bg-white text-zinc-950 hover:bg-zinc-200'
                  : 'cursor-not-allowed bg-zinc-500/20 text-zinc-500 opacity-35'
              "
              :disabled="!mediaInfo.hasSession"
              :title="mediaInfo.isPlaying ? '暂停' : '播放'"
              @click.stop="emit('mediaPlayPause')"
            >
              <Pause v-if="mediaInfo.isPlaying" class="h-3.5 w-3.5" />
              <Play v-else class="h-3.5 w-3.5 translate-x-[0.5px]" />
            </button>

            <button
              type="button"
              class="tactile-btn flex h-7 w-7 items-center justify-center rounded-[7px]"
              :class="
                mediaInfo.hasSession
                  ? isLight
                    ? 'text-zinc-700 hover:bg-black/[0.06]'
                    : 'text-zinc-300 hover:bg-white/[0.10]'
                  : 'cursor-not-allowed text-zinc-500 opacity-35'
              "
              :disabled="!mediaInfo.hasSession"
              title="下一首"
              @click.stop="emit('mediaNext')"
            >
              <SkipForward class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <div v-if="mediaDurationSecs > 0" class="mt-1.5 flex items-center gap-2">
          <span
            class="font-tech w-[28px] shrink-0 text-[8.5px] leading-none transition-colors"
            :style="seekHoverRatio !== null ? { color: accentHex } : undefined"
            :class="seekHoverRatio !== null ? 'font-semibold' : 'text-zinc-500'"
          >
            {{ formatTrackTime(displayedTimeSecs) }}
          </span>
          <!-- 独享整行宽敞轨道的可拖拽 Seek 进度条 -->
          <div
            ref="progressTrackRef"
            class="group/seek relative flex h-[11px] flex-1 cursor-pointer items-center"
            title="点击或拖拽进度条跳转播放位置"
            @pointerdown.stop="onProgressPointerDown"
            @pointermove.stop="onProgressPointerMove"
            @pointerup.stop="onProgressPointerUp"
            @pointerleave="onProgressPointerLeave"
            @click.stop
          >
            <div
              class="h-[3px] w-full overflow-hidden rounded-full transition-[height] duration-100 group-hover/seek:h-[4.5px]"
              :class="isLight ? 'bg-black/[0.08]' : 'bg-white/[0.09]'"
            >
              <div
                class="h-full rounded-full transition-[width] duration-100"
                :style="{ width: `${effectiveProgressPct}%`, backgroundColor: accentHex }"
              />
            </div>
            <span
              class="pointer-events-none absolute top-1/2 h-[8px] w-[8px] -translate-x-1/2 -translate-y-1/2 rounded-full shadow-xs transition-opacity duration-100"
              :class="seekHoverRatio !== null || seekDragging ? 'opacity-100' : 'opacity-0'"
              :style="{
                left: `${effectiveProgressPct}%`,
                backgroundColor: accentHex,
              }"
            />
          </div>
          <span class="font-tech w-[28px] shrink-0 text-right text-[8.5px] leading-none text-zinc-500">
            {{ formatTrackTime(mediaDurationSecs) }}
          </span>
        </div>

        <!-- 简洁单行歌词入口条（仅收起沉浸歌词台时显示：点开全曲跳唱 + 一键 ±0.2s 精细校准） -->
        <div
          v-if="showLyrics && !lyricSheetOpen"
          class="mt-1.5 flex h-[28px] items-center justify-between gap-1.5 rounded-[6px] px-2"
          :class="isLight ? 'bg-black/[0.04]' : 'bg-black/[0.28]'"
        >
          <button
            type="button"
            class="flex min-w-0 flex-1 items-center gap-1.5 text-left transition-opacity hover:opacity-85"
            title="打开沉浸歌词台（全曲滚动点句跳唱 · 换词源 · 自定义搜词）"
            @click.stop="openLyricSheet"
          >
            <ListMusic
              class="h-3 w-3 shrink-0"
              :style="hasSyncedLyrics ? { color: accentHex } : undefined"
              :class="hasSyncedLyrics ? '' : 'text-zinc-500'"
            />
            <span
              v-if="hasSyncedLyrics"
              class="font-lyric truncate text-[10.5px] font-medium"
              :class="isLight ? 'text-zinc-800' : 'text-zinc-100'"
            >
              {{ lyricSnap.current || lyricSnap.next || "间奏蓄力中…" }}
            </span>
            <span v-else class="truncate text-[9.5px] text-zinc-500">
              {{
                lyricStatus === "loading"
                  ? "正在检索双源逐字歌词…"
                  : lyricStatus === "instrumental"
                    ? "纯音乐 · 畅享实时频谱"
                    : lyricStatus === "not_found"
                      ? "未匹配到同步歌词 · 点击搜词"
                      : mediaInfo.title && !isDedicatedSource
                        ? "浏览器音频 · 点击手动查词"
                        : "播放音乐即自动同步动态歌词"
              }}
            </span>
          </button>

          <!-- 右侧：有歌词时给清晰的 ±0.1s 校准与「词台」入口；无歌词时给快捷手动查词/搜词 -->
          <div v-if="hasSyncedLyrics" class="flex shrink-0 items-center gap-1">
            <div
              class="flex items-center rounded-[5px] p-[1px]"
              :class="isLight ? 'bg-black/[0.05]' : 'bg-white/[0.06]'"
              title="精细校准同步（左延后 -0.1s / 右提前 +0.1s · Shift ±0.5s · 点中间归零）"
            >
              <button
                type="button"
                class="font-tech flex h-[18px] w-[18px] items-center justify-center rounded-[4px] text-[10px] leading-none transition-colors"
                :class="
                  isLight
                    ? 'text-zinc-600 hover:bg-black/[0.08] hover:text-zinc-950'
                    : 'text-zinc-300 hover:bg-white/[0.12] hover:text-white'
                "
                title="歌词快了？延后 0.1 秒（Shift 延后 0.5 秒）"
                @click.stop="handleNudgeOffset(-1, $event, 'track')"
              >
                -
              </button>
              <button
                type="button"
                class="font-tech min-w-[30px] px-0.5 text-center text-[8.5px] leading-none transition-colors"
                :style="Math.abs(totalLyricOffsetSecs) >= 0.05 ? { color: accentHex } : undefined"
                :class="
                  Math.abs(totalLyricOffsetSecs) >= 0.05
                    ? 'cursor-pointer font-semibold hover:underline'
                    : 'cursor-default text-zinc-500'
                "
                :title="`总偏移 ${totalLyricOffsetSecs > 0 ? '+' : ''}${totalLyricOffsetSecs.toFixed(1)}s（全局 ${playerOffsetSecs.toFixed(1)}s + 本曲 ${lyricOffsetSecs.toFixed(1)}s · 点击归零本曲）`"
                @click.stop="emit('resetLyricOffset')"
              >
                {{
                  totalLyricOffsetSecs > 0
                    ? `+${totalLyricOffsetSecs.toFixed(1)}`
                    : totalLyricOffsetSecs.toFixed(1)
                }}s
              </button>
              <button
                type="button"
                class="font-tech flex h-[18px] w-[18px] items-center justify-center rounded-[4px] text-[10px] leading-none transition-colors"
                :class="
                  isLight
                    ? 'text-zinc-600 hover:bg-black/[0.08] hover:text-zinc-950'
                    : 'text-zinc-300 hover:bg-white/[0.12] hover:text-white'
                "
                title="歌词慢了？提前 0.1 秒（Shift 提前 0.5 秒）"
                @click.stop="handleNudgeOffset(1, $event, 'track')"
              >
                +
              </button>
            </div>

            <button
              type="button"
              class="tactile-btn rounded-[5px] px-1.5 py-[3px] text-[9px] leading-none font-medium transition-colors"
              :style="{
                color: accentHex,
                backgroundColor: isLight ? `${accentHex}14` : `${accentHex}20`,
              }"
              title="展开全曲滚动歌词、换词源与动效设置"
              @click.stop="openLyricSheet"
            >
              词台
            </button>
          </div>

          <div v-else-if="mediaInfo.title" class="flex shrink-0 items-center gap-1">
            <button
              v-if="!isDedicatedSource && lyricStatus === 'idle'"
              type="button"
              class="tactile-btn rounded-[5px] px-1.5 py-[3px] text-[8.5px] leading-none font-medium transition-colors"
              :style="{ backgroundColor: accentHex, color: accentInk }"
              title="本次单曲手动授权检索歌词（绝不后台自动上传）"
              @click.stop="emit('refreshLyrics')"
            >
              手动查词
            </button>
            <button
              type="button"
              class="tactile-btn flex items-center gap-0.5 rounded-[5px] px-1.5 py-[3px] text-[8.5px] leading-none font-medium transition-colors"
              :class="
                isLight
                  ? 'bg-black/[0.07] text-zinc-700 hover:bg-black/[0.13]'
                  : 'bg-white/[0.09] text-zinc-300 hover:bg-white/[0.16] hover:text-white'
              "
              title="打开歌词台并手动输入关键词搜词"
              @click.stop="
                openLyricSheet();
                toggleManualSearch();
              "
            >
              <Search class="h-2.5 w-2.5" />
              <span>搜词</span>
            </button>
          </div>
        </div>
      </div>

      <!-- 沉浸全曲歌词台（点击词台展开：点句跳唱 + 多候选直选 + 自定义搜词 + ±0.2s 精细校准 + 动效切换） -->
      <div
        v-if="lyricSheetOpen"
        :style="lyricDragOver ? { borderColor: accentHex } : undefined"
        class="relative mt-1.5 flex min-h-0 flex-1 flex-col overflow-hidden rounded-[9px] border"
        :class="
          lyricDragOver
            ? isLight
              ? 'bg-white/95'
              : 'bg-black/[0.4]'
            : isLight
              ? 'border-black/[0.08] bg-white/85'
              : 'border-white/[0.08] bg-black/[0.28]'
        "
        @dragover.prevent="lyricDragOver = true"
        @dragleave="onLocalLrcDragLeave"
        @drop.prevent="onLocalLrcDrop"
      >
        <input
          ref="lrcInputRef"
          type="file"
          accept=".lrc,.txt"
          class="hidden"
          @change="onLocalLrcFileChange"
        />

        <!-- 拖拽本地 .lrc 文件悬浮引导层 -->
        <div
          v-if="lyricDragOver"
          class="pointer-events-none absolute inset-0 z-30 flex items-center justify-center backdrop-blur-[2px]"
          :class="isLight ? 'bg-white/85' : 'bg-[#101218]/85'"
        >
          <div
            class="flex items-center gap-1.5 rounded-full border border-dashed px-3 py-1.5 text-[10.5px] font-semibold"
            :style="{ borderColor: accentHex, color: accentHex }"
          >
            <Upload class="h-3.5 w-3.5" />
            <span>松开导入本地 .lrc 歌词</span>
          </div>
        </div>
        <!-- 顶工具栏：返回 + 词源直选 + 搜词 + 4套动效 -->
        <div
          class="flex h-[26px] shrink-0 items-center justify-between gap-1 border-b px-2"
          :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
        >
          <div class="flex min-w-0 items-center gap-1">
            <button
              type="button"
              class="tactile-btn flex h-[18px] items-center gap-0.5 rounded-[5px] px-1 text-[9px] font-medium transition-colors"
              :class="
                isLight
                  ? 'text-zinc-600 hover:bg-black/[0.06] hover:text-zinc-950'
                  : 'text-zinc-400 hover:bg-white/[0.09] hover:text-white'
              "
              title="返回音乐控台"
              @click.stop="lyricSheetOpen = false"
            >
              <ChevronLeft class="h-3 w-3" />
              <span>返回</span>
            </button>

            <button
              v-if="lyricCandidates.length > 0"
              type="button"
              class="tactile-btn font-tech max-w-[68px] truncate rounded-[5px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
              :style="
                candidatePickerOpen
                  ? { backgroundColor: accentHex, color: accentInk }
                  : {
                      color: accentHex,
                      backgroundColor: isLight ? `${accentHex}14` : `${accentHex}1e`,
                    }
              "
              :title="`当前词源：${lyricSourceLabel}（点击查看全部 ${lyricCandidates.length} 个候选版本）`"
              @click.stop="
                candidatePickerOpen = !candidatePickerOpen;
                manualSearchOpen = false;
                quotePickerOpen = false;
              "
            >
              {{ lyricSourceLabel || "已匹配"
              }}<template v-if="lyricCandidates.length > 1">
                ({{ lyricCandidateIndex + 1 }}/{{ lyricCandidates.length }})
              </template>
            </button>

            <button
              type="button"
              class="tactile-btn flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[5px] transition-colors"
              :style="manualSearchOpen ? { backgroundColor: accentHex, color: accentInk } : undefined"
              :class="
                manualSearchOpen
                  ? ''
                  : isLight
                    ? 'text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900'
                    : 'text-zinc-400 hover:bg-white/[0.10] hover:text-white'
              "
              title="自定义关键词精准搜词"
              @click.stop="
                quotePickerOpen = false;
                toggleManualSearch();
              "
            >
              <Search class="h-2.5 w-2.5" />
            </button>

            <button
              type="button"
              class="tactile-btn flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[5px] transition-colors"
              :class="
                isLight
                  ? 'text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900'
                  : 'text-zinc-400 hover:bg-white/[0.10] hover:text-white'
              "
              title="导入本地 .lrc 歌词文件（也支持直接拖入词台）"
              @click.stop="triggerLocalLrcImport"
            >
              <Upload class="h-2.5 w-2.5" />
            </button>

            <button
              v-if="hasSyncedLyrics"
              type="button"
              class="tactile-btn flex h-[18px] shrink-0 items-center gap-0.5 rounded-[5px] px-1.5 text-[8.5px] leading-none font-medium transition-colors"
              :style="
                quotePickerOpen
                  ? { backgroundColor: accentHex, color: accentInk }
                  : {
                      color: accentHex,
                      backgroundColor: isLight ? `${accentHex}12` : `${accentHex}1c`,
                    }
              "
              :title="quotePickerOpen ? '退出多句金句选择' : '多选 1~4 句歌词生成 Apple Music 年度报告风金句卡'"
              @click.stop="toggleQuotePicker"
            >
              <Quote class="h-2.5 w-2.5" />
              <span>{{ quotePickerOpen ? "取消" : "金句" }}</span>
            </button>
          </div>

          <button
            v-if="hasTranslation || hasRomaji"
            type="button"
            class="tactile-btn shrink-0 rounded-[4px] px-1.5 py-[2px] text-[8.5px] leading-none font-semibold"
            :style="{ color: accentHex, backgroundColor: isLight ? `${accentHex}12` : `${accentHex}20` }"
            title="切换歌词译文、罗马音或关闭副行"
            @click.stop="cycleLyricSubMode"
          >
            {{ lyricSubMode === 'trans' ? '译' : lyricSubMode === 'roma' ? '音' : '关' }}
          </button>

          <div
            class="flex shrink-0 items-center gap-[2px] rounded-[5px] p-[1.5px]"
            :class="isLight ? 'bg-black/[0.05]' : 'bg-white/[0.05]'"
            title="切换主屏歌词动效"
          >
            <button
              v-for="m in [
                { id: 'karaoke', label: '扫光' },
                { id: 'spring', label: '滚轮' },
                { id: 'kinetic', label: '波浪' },
                { id: 'hardware', label: '翻牌' },
              ] as const"
              :key="m.id"
              type="button"
              class="rounded-[3.5px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
              :style="
                lyricStyle === m.id
                  ? { backgroundColor: accentHex, color: accentInk }
                  : undefined
              "
              :class="
                lyricStyle === m.id
                  ? ''
                  : isLight
                    ? 'text-zinc-600 hover:bg-black/[0.06]'
                    : 'text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-200'
              "
              @click.stop="emit('update:lyricStyle', m.id)"
            >
              {{ m.label }}
            </button>
          </div>
        </div>

        <!-- 自定义关键词行内搜词条 -->
        <div
          v-if="manualSearchOpen"
          class="flex shrink-0 items-center gap-1.5 border-b px-2 py-1.5"
          :class="isLight ? 'border-black/[0.06] bg-black/[0.02]' : 'border-white/[0.06] bg-white/[0.02]'"
        >
          <input
            ref="manualInputRef"
            v-model="manualQuery"
            type="text"
            placeholder="输入歌名 歌手，回车立即搜词…"
            class="min-w-0 flex-1 rounded-[5px] border px-2 py-1 text-[10px] outline-none"
            :class="
              isLight
                ? 'border-black/[0.12] bg-white text-zinc-900 placeholder:text-zinc-400'
                : 'border-white/[0.12] bg-black/40 text-zinc-100 placeholder:text-zinc-500'
            "
            @keydown.enter.prevent.stop="submitManualSearch"
            @keydown.esc.stop="manualSearchOpen = false"
            @click.stop
          />
          <button
            type="button"
            class="tactile-btn shrink-0 rounded-[5px] px-2 py-1 text-[9.5px] leading-none font-semibold"
            :style="{ backgroundColor: accentHex, color: accentInk }"
            @click.stop="submitManualSearch"
          >
            搜词
          </button>
        </div>

        <!-- 候选词源直选列表（清晰展示来源、匹配曲名与时长误差） -->
        <div
          v-if="candidatePickerOpen && lyricCandidates.length > 0"
          class="lyric-scroll flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-2"
        >
          <button
            v-for="(cand, cIdx) in lyricCandidates"
            :key="cand.id"
            type="button"
            class="flex items-center justify-between gap-2 rounded-[7px] border px-2 py-1.5 text-left transition-colors"
            :style="
              cIdx === lyricCandidateIndex
                ? {
                    borderColor: `${accentHex}70`,
                    backgroundColor: isLight ? `${accentHex}12` : `${accentHex}1a`,
                  }
                : undefined
            "
            :class="
              cIdx === lyricCandidateIndex
                ? ''
                : isLight
                  ? 'border-black/[0.06] bg-black/[0.02] hover:bg-black/[0.05]'
                  : 'border-white/[0.06] bg-white/[0.02] hover:bg-white/[0.06]'
            "
            @click.stop="
              emit('selectLyricCandidate', cIdx);
              candidatePickerOpen = false;
            "
          >
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-1.5">
                <span
                  class="text-[9.5px] font-semibold"
                  :style="cIdx === lyricCandidateIndex ? { color: accentHex } : undefined"
                  :class="cIdx === lyricCandidateIndex ? '' : isLight ? 'text-zinc-800' : 'text-zinc-100'"
                >
                  {{ cand.label }}
                </span>
                <span class="font-tech text-[8.5px] text-zinc-500">{{ cand.lines.length }}句</span>
              </div>
              <div v-if="cand.detail" class="mt-0.5 truncate text-[8.5px] text-zinc-500">
                {{ cand.detail }}
              </div>
            </div>
            <Check
              v-if="cIdx === lyricCandidateIndex"
              class="h-3.5 w-3.5 shrink-0"
              :style="{ color: accentHex }"
            />
          </button>
        </div>

        <!-- 主区：全曲交互滚动歌词（点击歌词跳唱 · 悬停右侧准星「对拍」· 自由浏览时浮现一键回当前句） -->
        <div v-else-if="hasSyncedLyrics" class="relative flex min-h-0 flex-1 flex-col overflow-hidden">
          <div
            ref="lyricListRef"
            class="lyric-scroll flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto px-2 py-2"
            @wheel.stop="onLyricListUserInteract"
            @pointerdown.stop="onLyricListUserInteract"
          >
          <div
            v-for="(line, idx) in lyricLines"
            :key="`${idx}-${line.time}`"
            :data-lyric-idx="idx"
            class="group/line flex w-full items-center gap-1 rounded-[6px] border px-1.5 py-1 transition-all duration-150"
            :style="
              quotePickerOpen && selectedQuoteIndices.includes(idx)
                ? {
                    borderColor: `${accentHex}66`,
                    backgroundColor: isLight ? `${accentHex}14` : `${accentHex}22`,
                  }
                : !quotePickerOpen && idx === lyricSnap.index
                  ? {
                      borderColor: 'transparent',
                      backgroundColor: isLight ? `${accentHex}14` : `${accentHex}1c`,
                    }
                  : undefined
            "
            :class="
              quotePickerOpen && selectedQuoteIndices.includes(idx)
                ? ''
                : !quotePickerOpen && idx === lyricSnap.index
                  ? ''
                  : isLight
                    ? 'border-transparent hover:bg-black/[0.045]'
                    : 'border-transparent hover:bg-white/[0.05]'
            "
          >
            <button
              type="button"
              class="flex min-w-0 flex-1 items-start gap-1.5 text-left"
              :title="
                quotePickerOpen
                  ? selectedQuoteIndices.includes(idx)
                    ? '点击取消选中此句'
                    : '点击加入金句卡（最多选 4 句）'
                  : `点击跳转到 ${formatTrackTime(Math.max(0, line.time - totalLyricOffsetSecs))}`
              "
              @click.stop="quotePickerOpen ? toggleQuoteLineSelection(idx) : handleLyricLineClick(line)"
            >
              <span
                v-if="quotePickerOpen"
                class="font-tech mt-[2px] flex h-[14px] w-[14px] shrink-0 items-center justify-center rounded-full border text-[8px] font-bold transition-colors"
                :style="
                  selectedQuoteIndices.includes(idx)
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  selectedQuoteIndices.includes(idx)
                    ? ''
                    : isLight
                      ? 'border-black/20 text-transparent'
                      : 'border-white/20 text-transparent'
                "
              >
                {{ selectedQuoteIndices.includes(idx) ? selectedQuoteIndices.indexOf(idx) + 1 : "" }}
              </span>
              <span
                v-else
                class="font-tech mt-[2px] w-[28px] shrink-0 text-[8px] leading-tight transition-opacity"
                :style="idx === lyricSnap.index ? { color: accentHex } : undefined"
                :class="
                  idx === lyricSnap.index
                    ? 'font-semibold opacity-100'
                    : 'text-zinc-500 opacity-45 group-hover/line:opacity-90'
                "
              >
                {{ formatTrackTime(line.time) }}
              </span>
              <div class="min-w-0 flex-1">
                <div
                  class="font-lyric text-[11px] leading-[1.35] transition-colors"
                  :class="
                    quotePickerOpen
                      ? selectedQuoteIndices.includes(idx)
                        ? isLight
                          ? 'font-bold text-zinc-950'
                          : 'font-bold text-white'
                        : isLight
                          ? 'text-zinc-700'
                          : 'text-zinc-300'
                      : idx === lyricSnap.index
                        ? isLight
                          ? 'font-bold text-zinc-950'
                          : 'font-bold text-white'
                        : idx < lyricSnap.index
                          ? isLight
                            ? 'text-zinc-400'
                            : 'text-zinc-500'
                          : isLight
                            ? 'text-zinc-700'
                            : 'text-zinc-300'
                  "
                >
                  {{ line.text }}
                </div>
                <div
                  v-if="
                    lyricSubMode !== 'off' &&
                    (lyricSubMode === 'roma' ? Boolean(line.romaText) : Boolean(line.subText))
                  "
                  class="font-lyric mt-[1px] text-[9.5px] leading-[1.3]"
                  :class="
                    idx === lyricSnap.index
                      ? isLight
                        ? 'text-zinc-600'
                        : 'text-zinc-300'
                      : 'text-zinc-500/80'
                  "
                >
                  {{ lyricSubMode === 'roma' ? line.romaText : line.subText }}
                </div>
              </div>
            </button>

            <!-- 悬停操作：极速一键出金句图（Shift+点击复制文字）+ 一键跟唱对拍 -->
            <div v-if="!quotePickerOpen" class="flex shrink-0 items-center gap-0.5 opacity-0 transition-opacity group-hover/line:opacity-100">
              <button
                type="button"
                class="tactile-btn flex h-[18px] w-[18px] items-center justify-center rounded-[4px]"
                :style="{
                  color: quickQuotedIdx === idx ? '#10b981' : accentHex,
                  backgroundColor:
                    quickQuotedIdx === idx
                      ? 'rgba(16,185,129,0.18)'
                      : isLight
                        ? `${accentHex}16`
                        : `${accentHex}24`,
                }"
                title="一键生成金句卡图片写入剪贴板（Shift+点击复制纯文字）"
                @click.stop="handleQuickQuoteLine(idx, $event)"
              >
                <Check v-if="quickQuotedIdx === idx" class="h-2.5 w-2.5" />
                <Quote v-else class="h-2.5 w-2.5" />
              </button>
              <button
                type="button"
                class="tactile-btn flex h-[18px] items-center gap-0.5 rounded-[4px] px-1 text-[8px] leading-none font-medium"
                :style="{
                  color: accentHex,
                  backgroundColor: isLight ? `${accentHex}16` : `${accentHex}24`,
                }"
                :title="`跟唱对拍：歌手刚唱出这句第一个字时点击，自动校准${calibrationScope === 'player' ? '播放器全局' : '本曲'}偏移`"
                @click.stop="handleTapSyncLine(line)"
              >
                <Crosshair class="h-2.5 w-2.5" />
                <span>对拍</span>
              </button>
            </div>
          </div>
          </div>

          <!-- 手动滚动浏览时右下角浮现一键回到当前演唱句 -->
          <button
            v-if="userBrowsingLyrics && !quotePickerOpen && lyricSnap.index >= 0"
            type="button"
            class="tactile-btn absolute right-2 bottom-2 z-10 rounded-full border px-2 py-0.5 text-[8.5px] leading-tight font-semibold shadow-sm backdrop-blur-xs"
            :style="{
              backgroundColor: isLight ? 'rgba(255,255,255,0.92)' : 'rgba(22,25,33,0.92)',
              borderColor: `${accentHex}55`,
              color: accentHex,
            }"
            @click.stop="
              userBrowsingLyrics = false;
              scrollActiveLyricIntoView('smooth');
            "
          >
            回当前句
          </button>
        </div>

        <!-- 无歌词占位引导 -->
        <div
          v-else
          class="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 px-4 text-center"
        >
          <span class="text-[10px] text-zinc-500">
            {{
              lyricStatus === "loading"
                ? "正在双源检索逐字歌词…"
                : lyricStatus === "instrumental"
                  ? "当前识别为纯音乐"
                  : "暂未匹配到当前曲目歌词"
            }}
          </span>
          <div class="flex items-center gap-1.5">
            <button
              v-if="mediaInfo.title"
              type="button"
              class="tactile-btn rounded-[6px] px-2.5 py-1 text-[9.5px] font-medium"
              :style="{ backgroundColor: accentHex, color: accentInk }"
              @click.stop="emit('refreshLyrics')"
            >
              重新检索
            </button>
            <button
              type="button"
              class="tactile-btn rounded-[6px] border px-2.5 py-1 text-[9.5px] font-medium"
              :class="
                isLight
                  ? 'border-black/[0.10] text-zinc-700 hover:bg-black/[0.04]'
                  : 'border-white/[0.12] text-zinc-300 hover:bg-white/[0.08]'
              "
              @click.stop="toggleManualSearch"
            >
              改关键词搜词
            </button>
            <button
              type="button"
              class="tactile-btn flex items-center gap-1 rounded-[6px] border px-2 py-1 text-[9.5px] font-medium"
              :class="
                isLight
                  ? 'border-black/[0.10] text-zinc-700 hover:bg-black/[0.04]'
                  : 'border-white/[0.12] text-zinc-300 hover:bg-white/[0.08]'
              "
              title="从本地选择 .lrc 文件导入（也支持直接拖拽到此区域）"
              @click.stop="triggerLocalLrcImport"
            >
              <Upload class="h-2.5 w-2.5" />
              <span>导入 LRC</span>
            </button>
          </div>
        </div>

        <!-- 底部栏：多句金句精选导出条 / 双层精细同步校准条 -->
        <div
          v-if="quotePickerOpen"
          class="flex h-[26px] shrink-0 items-center justify-between gap-1 border-t px-2"
          :class="isLight ? 'border-black/[0.06] bg-black/[0.015]' : 'border-white/[0.06] bg-white/[0.02]'"
        >
          <div
            class="flex items-center rounded-[5px] p-[1.5px]"
            :class="isLight ? 'bg-black/[0.06]' : 'bg-white/[0.06]'"
            title="切换歌词金句卡视觉版式"
          >
            <button
              v-for="st in [
                { id: 'replay', label: '流光' },
                { id: 'vinyl', label: '黑胶' },
                { id: 'ticket', label: '票根' },
              ] as const"
              :key="st.id"
              type="button"
              class="rounded-[3.5px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
              :style="
                lyricQuoteStyle === st.id
                  ? { backgroundColor: accentHex, color: accentInk }
                  : undefined
              "
              :class="
                lyricQuoteStyle === st.id
                  ? ''
                  : isLight
                    ? 'text-zinc-600 hover:text-zinc-900'
                    : 'text-zinc-400 hover:text-zinc-200'
              "
              @click.stop="emit('update:lyricQuoteStyle', st.id)"
            >
              {{ st.label }}
            </button>
          </div>

          <div class="flex items-center gap-1">
            <span class="font-tech text-[8.5px] text-zinc-500">
              已选 {{ selectedQuoteIndices.length }}/4
            </span>
            <button
              type="button"
              :disabled="selectedQuoteIndices.length === 0"
              class="tactile-btn rounded-[5px] px-1.5 py-[2.5px] text-[8.5px] leading-none font-medium transition-colors disabled:opacity-40"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-700 hover:bg-black/[0.12]'
                  : 'bg-white/[0.08] text-zinc-300 hover:bg-white/[0.16] hover:text-white'
              "
              title="复制纯文字金句到剪贴板"
              @click.stop="submitSelectedQuote(true)"
            >
              文字
            </button>
            <button
              type="button"
              :disabled="selectedQuoteIndices.length === 0"
              class="tactile-btn flex items-center gap-0.5 rounded-[5px] px-2 py-[2.5px] text-[8.5px] leading-none font-semibold transition-colors disabled:opacity-40"
              :style="{ backgroundColor: accentHex, color: accentInk }"
              title="渲染 Apple Music 年度报告风高清 PNG 写入剪贴板"
              @click.stop="submitSelectedQuote(false)"
            >
              <Check v-if="quoteFeedback === 'done'" class="h-2.5 w-2.5" />
              <Copy v-else class="h-2.5 w-2.5" />
              <span>{{ quoteFeedback === "done" ? "已复制" : "复制金句卡" }}</span>
            </button>
          </div>
        </div>

        <div
          v-else
          class="flex h-[26px] shrink-0 items-center justify-between gap-1 border-t px-2"
          :class="isLight ? 'border-black/[0.06] bg-black/[0.015]' : 'border-white/[0.06] bg-white/[0.02]'"
        >
          <div class="flex items-center gap-1">
            <div
              class="flex items-center rounded-[5px] p-[1.5px]"
              :class="isLight ? 'bg-black/[0.06]' : 'bg-white/[0.06]'"
              title="切换校准范围：「本曲」仅记当前歌；「全局」适配蓝牙耳机或播放器整体延迟，对所有歌生效"
            >
              <button
                type="button"
                class="rounded-[3.5px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
                :style="
                  calibrationScope === 'track'
                    ? { backgroundColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  calibrationScope === 'track'
                    ? ''
                    : isLight
                      ? 'text-zinc-600 hover:text-zinc-900'
                      : 'text-zinc-400 hover:text-zinc-200'
                "
                @click.stop="calibrationScope = 'track'"
              >
                本曲
              </button>
              <button
                type="button"
                class="rounded-[3.5px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
                :style="
                  calibrationScope === 'player'
                    ? { backgroundColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  calibrationScope === 'player'
                    ? ''
                    : isLight
                      ? 'text-zinc-600 hover:text-zinc-900'
                      : 'text-zinc-400 hover:text-zinc-200'
                "
                @click.stop="calibrationScope = 'player'"
              >
                全局
              </button>
            </div>
            <span class="hidden text-[8px] text-zinc-500 sm:inline">
              {{ calibrationScope === "player" ? `${mediaInfo.sourceApp || "播放器"}通用` : "悬停句可对拍" }}
            </span>
          </div>

          <div class="flex items-center gap-1">
            <button
              type="button"
              class="tactile-btn font-tech rounded-[5px] px-1.5 py-[2.5px] text-[8.5px] leading-none font-medium transition-colors"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-700 hover:bg-black/[0.12]'
                  : 'bg-white/[0.08] text-zinc-300 hover:bg-white/[0.16] hover:text-white'
              "
              title="歌词快了？点此延后 0.1 秒（Shift+点击延后 0.5 秒）"
              @click.stop="handleNudgeOffset(-1, $event)"
            >
              延后 -0.1s
            </button>
            <button
              type="button"
              class="font-tech min-w-[32px] rounded-[5px] px-1 py-[2.5px] text-center text-[8.5px] leading-none transition-colors"
              :style="Math.abs(activeScopeOffset) >= 0.05 ? { color: accentHex } : undefined"
              :class="
                Math.abs(activeScopeOffset) >= 0.05
                  ? 'cursor-pointer font-semibold hover:underline'
                  : 'cursor-default text-zinc-500'
              "
              :title="
                Math.abs(activeScopeOffset) >= 0.05
                  ? `点击一键归零${calibrationScope === 'player' ? '全局' : '本曲'}偏移（总偏移 ${totalLyricOffsetSecs > 0 ? '+' : ''}${totalLyricOffsetSecs.toFixed(1)}s）`
                  : '当前零偏移'
              "
              @click.stop="handleResetActiveOffset"
            >
              {{ activeScopeOffset > 0 ? `+${activeScopeOffset.toFixed(1)}` : activeScopeOffset.toFixed(1) }}s
            </button>
            <button
              type="button"
              class="tactile-btn font-tech rounded-[5px] px-1.5 py-[2.5px] text-[8.5px] leading-none font-medium transition-colors"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-700 hover:bg-black/[0.12]'
                  : 'bg-white/[0.08] text-zinc-300 hover:bg-white/[0.16] hover:text-white'
              "
              title="歌词慢了？点此提前 0.1 秒（Shift+点击提前 0.5 秒）"
              @click.stop="handleNudgeOffset(1, $event)"
            >
              提前 +0.1s
            </button>
          </div>
        </div>
      </div>

      <template v-else>
      <!-- 2. 专注氛围底噪 -->
      <div
        class="mt-1.5 flex flex-col justify-between rounded-[9px] border px-2.5 py-1.5"
        :class="
          isLight
            ? 'border-black/[0.07] bg-white/75'
            : 'border-white/[0.07] bg-white/[0.03]'
        "
      >
        <div class="flex items-center justify-between">
          <span class="text-[10px] font-medium" :class="isLight ? 'text-zinc-700' : 'text-zinc-300'">
            氛围底噪
          </span>
          <div class="flex items-center gap-1">
            <button
              v-for="item in [
                { id: 'off', label: '关闭' },
                { id: 'rain', label: '细雨' },
                { id: 'vinyl', label: '黑胶' },
                { id: 'lofi', label: 'Lo-Fi 鼓' },
              ] as const"
              :key="item.id"
              type="button"
              class="rounded-[5px] px-2 py-[3px] text-[9.5px] leading-none font-medium transition-colors"
              :style="
                ambienceMode === item.id
                  ? { backgroundColor: accentHex, color: accentInk }
                  : undefined
              "
              :class="
                ambienceMode === item.id
                  ? ''
                  : isLight
                    ? 'bg-black/[0.05] text-zinc-600 hover:bg-black/[0.09]'
                    : 'bg-white/[0.06] text-zinc-400 hover:bg-white/[0.11] hover:text-zinc-200'
              "
              @click.stop="emit('update:ambienceMode', item.id)"
            >
              {{ item.label }}
            </button>
          </div>
        </div>

        <div class="mt-1.5 flex items-center gap-2">
          <Volume2 class="h-3 w-3 shrink-0 text-zinc-500" />
          <input
            type="range"
            min="5"
            max="100"
            :value="Math.round(ambienceVolume * 100)"
            :disabled="ambienceMode === 'off'"
            class="h-1 flex-1 cursor-pointer disabled:cursor-not-allowed disabled:opacity-35"
            :style="{ accentColor: accentHex }"
            @input="onAmbienceRangeInput"
            @click.stop
          />
          <span class="font-tech w-[28px] shrink-0 text-right text-[9.5px] text-zinc-500">
            {{ Math.round(ambienceVolume * 100) }}%
          </span>
        </div>
      </div>

      <!-- 3. 专注磁带（15/25/45/60m REC + 暂停/继续）+ 3 种硬件频谱形态切换 -->
      <div class="mt-1.5 grid h-[32px] shrink-0 grid-cols-12 gap-1.5">
        <div
          class="col-span-6 flex items-center justify-between rounded-[8px] border px-2"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.03]'
          "
        >
          <button
            type="button"
            class="font-tech text-[9.5px] font-medium transition-colors"
            :class="
              focusBreakRunning
                ? 'text-emerald-500'
                : focusTapeRunning
                  ? focusTapePaused
                    ? 'text-amber-500'
                    : 'text-rose-500'
                  : isLight
                    ? 'text-zinc-700 hover:text-zinc-950'
                    : 'text-zinc-300 hover:text-white'
            "
            :title="
              focusBreakRunning
                ? '5 分钟休整进行中'
                : '点击切换专注磁带时长（15 / 25 / 45 / 60m）'
            "
            @click.stop="emit('cycleFocusTapeMins')"
          >
            {{
              focusBreakRunning
                ? `休整 ${formatTrackTime(focusBreakRemaining)}`
                : `磁带 ${focusTapeRunning ? formatTrackTime(focusTapeRemaining) : `${focusTapeMins}m`}`
            }}
          </button>

          <div class="flex items-center gap-1">
            <button
              v-if="focusBreakRunning || focusTapeBreakOffer"
              type="button"
              class="tactile-btn font-tech flex items-center gap-0.5 rounded-[5px] px-1.5 py-[2.5px] text-[8.5px] font-semibold"
              :class="
                focusBreakRunning
                  ? 'bg-emerald-500/20 text-emerald-400'
                  : 'bg-emerald-500 text-zinc-950 hover:bg-emerald-400'
              "
              :title="focusBreakRunning ? '结束休整' : '开启 5 分钟 Side-B 休整倒计时'"
              @click.stop="emit('toggleFocusBreak')"
            >
              <span>{{ focusBreakRunning ? "结束" : "歇5m" }}</span>
            </button>

            <button
              v-if="focusTapeRunning"
              type="button"
              class="tactile-btn flex h-[19px] w-[19px] items-center justify-center rounded-[5px] transition-colors"
              :class="
                focusTapePaused
                  ? 'bg-amber-500/20 text-amber-500'
                  : isLight
                    ? 'bg-black/[0.06] text-zinc-700 hover:bg-black/[0.12]'
                    : 'bg-white/[0.10] text-zinc-200 hover:bg-white/[0.18]'
              "
              :title="focusTapePaused ? '继续倒计时' : '暂停倒计时'"
              @click.stop="emit('toggleFocusTapePause')"
            >
              <Play v-if="focusTapePaused" class="h-2.5 w-2.5 translate-x-[0.5px]" />
              <Pause v-else class="h-2.5 w-2.5" />
            </button>

            <button
              type="button"
              class="tactile-btn font-tech flex items-center gap-1 rounded-[5px] px-1.5 py-[2.5px] text-[9px] font-semibold"
              :class="
                focusTapeRunning
                  ? 'bg-rose-500 text-white'
                  : isLight
                    ? 'bg-zinc-900 text-white hover:bg-zinc-800'
                    : 'bg-white/[0.12] text-zinc-100 hover:bg-white/[0.20]'
              "
              :title="
                focusTapeRunning
                  ? '停止并重置本次专注磁带'
                  : '按下 REC 开启专注磁带（自动联动音乐或细雨底噪，结束时颂钵轻提醒）'
              "
              @click.stop="emit('toggleFocusTape')"
            >
              <Square v-if="focusTapeRunning" class="h-2 w-2 fill-current" />
              <span v-else class="h-1.5 w-1.5 rounded-full bg-rose-500" />
              <span>{{ focusTapeRunning ? "停" : "REC" }}</span>
            </button>
          </div>
        </div>

        <div
          class="col-span-6 flex items-center justify-between rounded-[8px] border px-1.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.03]'
          "
        >
          <span class="pl-0.5 text-[9.5px] text-zinc-500">频谱</span>
          <div class="flex items-center gap-0.5">
            <button
              v-for="v in [
                { id: 'bars', label: '柱状' },
                { id: 'mirror', label: '镜像' },
                { id: 'wave', label: '示波' },
              ] as const"
              :key="v.id"
              type="button"
              class="rounded-[4px] px-1.5 py-[2px] text-[9px] leading-none font-medium transition-colors"
              :style="
                vizMode === v.id
                  ? { backgroundColor: accentHex, color: accentInk }
                  : undefined
              "
              :class="
                vizMode === v.id
                  ? ''
                  : isLight
                    ? 'text-zinc-600 hover:bg-black/[0.06]'
                    : 'text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-200'
              "
              @click.stop="emit('update:vizMode', v.id)"
            >
              {{ v.label }}
            </button>
          </div>
        </div>
      </div>

      <!-- 4. 底排快捷功能芯片：爵士演奏 + 桌面歌词 + 封面取色 + 防串调 -->
      <div class="mt-1.5 flex h-[28px] shrink-0 items-center justify-between gap-1">
        <button
          type="button"
          class="tactile-btn flex h-full items-center gap-1 rounded-[7px] border px-2 text-[9.5px] font-medium"
          :style="
            soundMode === 'synth'
              ? { borderColor: accentHex, color: accentHex }
              : undefined
          "
          :class="
            soundMode === 'synth'
              ? isLight
                ? 'bg-white'
                : 'bg-white/[0.06]'
              : isLight
                ? 'border-black/[0.07] bg-white/70 text-zinc-600 hover:text-zinc-900'
                : 'border-white/[0.07] bg-white/[0.03] text-zinc-400 hover:text-zinc-100'
          "
          title="打字即弹 Lo-Fi 爵士和弦，回车切下一个和弦"
          @click.stop="emit('selectJazzMode')"
        >
          <Music2 class="h-3 w-3" />
          <span>{{ soundMode === "synth" ? currentChord : "爵士" }}</span>
        </button>

        <div class="flex h-full items-center gap-1">
          <button
            type="button"
            class="tactile-btn h-full rounded-[7px] border px-2 text-[9.5px] font-medium transition-colors"
            :style="
              showLyrics
                ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                : undefined
            "
            :class="
              showLyrics
                ? ''
                : isLight
                  ? 'border-black/[0.07] bg-white/70 text-zinc-500 hover:text-zinc-900'
                  : 'border-white/[0.07] bg-white/[0.03] text-zinc-400 hover:text-zinc-200'
            "
            title="开启/关闭桌面同步歌词（双源本地缓存）"
            @click.stop="emit('update:showLyrics', !showLyrics)"
          >
            桌面歌词
          </button>

          <button
            type="button"
            class="tactile-btn h-full rounded-[7px] border px-2 text-[9.5px] font-medium transition-colors"
            :style="
              dynamicColor
                ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                : undefined
            "
            :class="
              dynamicColor
                ? ''
                : isLight
                  ? 'border-black/[0.07] bg-white/70 text-zinc-500 hover:text-zinc-900'
                  : 'border-white/[0.07] bg-white/[0.03] text-zinc-400 hover:text-zinc-200'
            "
            title="从当前专辑封面自动提取主色调渲染频谱与进度轨"
            @click.stop="emit('update:dynamicColor', !dynamicColor)"
          >
            封面取色
          </button>

          <button
            type="button"
            class="tactile-btn h-full rounded-[7px] border px-2 text-[9.5px] font-medium transition-colors"
            :style="
              smartAntiClash
                ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                : undefined
            "
            :class="
              smartAntiClash
                ? ''
                : isLight
                  ? 'border-black/[0.07] bg-white/70 text-zinc-500 hover:text-zinc-900'
                  : 'border-white/[0.07] bg-white/[0.03] text-zinc-400 hover:text-zinc-200'
            "
            title="放歌时自动将爵士和弦切换为无调性静电容，绝不串调"
            @click.stop="emit('update:smartAntiClash', !smartAntiClash)"
          >
            防串调
          </button>
        </div>
      </div>
      </template>
    </div>

    <!-- TAB 1: 节律 -->
    <div v-else-if="activeTab === 'rhythm'" class="flex min-h-0 flex-1 flex-col justify-between pt-2.5">
      <div class="grid h-[48px] shrink-0 grid-cols-4 gap-1.5">
        <div
          class="flex flex-col justify-center rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <div class="text-[9.5px] leading-none" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            今日击键
          </div>
          <div
            class="font-num mt-1 text-[14px] leading-none font-bold"
            :class="isLight ? 'text-zinc-900' : 'text-zinc-50'"
          >
            {{ formatShortCount(today.total) }}
          </div>
        </div>

        <div
          class="flex flex-col justify-center rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <div class="text-[9.5px] leading-none" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            深度心流
          </div>
          <div
            class="font-num mt-1 text-[14px] leading-none font-bold"
            :style="{ color: accentHex }"
          >
            {{ formatFlowDuration(today.flowSeconds) }}
          </div>
        </div>

        <div
          class="flex flex-col justify-center rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <div class="text-[9.5px] leading-none" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            最高连击
          </div>
          <div
            class="font-num mt-1 text-[14px] leading-none font-bold"
            :class="isLight ? 'text-zinc-900' : 'text-zinc-50'"
          >
            ×{{ today.best }}
          </div>
        </div>

        <div
          class="flex flex-col justify-center rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <div class="text-[9.5px] leading-none" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            峰值速率
          </div>
          <div
            class="font-num mt-1 text-[14px] leading-none font-bold"
            :class="isLight ? 'text-zinc-900' : 'text-zinc-50'"
          >
            {{ today.peakKpm }}<span class="ml-0.5 text-[9px] font-normal text-zinc-500">kpm</span>
          </div>
        </div>
      </div>

      <!-- 全宽可切换图表卡片 -->
      <div
        class="mt-2 flex min-h-0 flex-1 flex-col justify-between rounded-[8px] border px-3 py-2"
        :class="
          isLight
            ? 'border-black/[0.07] bg-white/70'
            : 'border-white/[0.07] bg-white/[0.025]'
        "
      >
        <div class="flex h-[18px] shrink-0 items-center justify-between">
          <span
            class="font-tech truncate text-[10px] font-medium"
            :class="isLight ? 'text-zinc-700' : 'text-zinc-300'"
          >
            {{ chartReadout }}
          </span>
          <div
            class="flex shrink-0 items-center rounded-[5px] p-[1.5px]"
            :class="isLight ? 'bg-black/[0.06]' : 'bg-black/45'"
          >
            <button
              type="button"
              class="font-tech rounded-[4px] px-1.5 py-[1px] text-[9px] transition-colors"
              :class="
                chartView === '24h'
                  ? isLight
                    ? 'bg-white font-semibold text-zinc-900 shadow-xs'
                    : 'bg-white/[0.15] font-semibold text-white'
                  : 'text-zinc-500 hover:text-zinc-300'
              "
              @click.stop="
                chartView = '24h';
                hoveredDayIdx = null;
              "
            >
              24H
            </button>
            <button
              type="button"
              class="font-tech rounded-[4px] px-1.5 py-[1px] text-[9px] transition-colors"
              :class="
                chartView === '7d'
                  ? isLight
                    ? 'bg-white font-semibold text-zinc-900 shadow-xs'
                    : 'bg-white/[0.15] font-semibold text-white'
                  : 'text-zinc-500 hover:text-zinc-300'
              "
              @click.stop="
                chartView = '7d';
                hoveredHour = null;
              "
            >
              7D
            </button>
          </div>
        </div>

        <template v-if="chartView === '24h'">
          <div
            class="relative flex h-[78px] items-end gap-[2.5px] pt-1"
            @mouseleave="hoveredHour = null"
          >
            <div
              class="pointer-events-none absolute inset-x-0 top-1/2 border-t border-dashed"
              :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
            />
            <div
              v-for="(val, h) in today.hourly"
              :key="h"
              class="flex h-full flex-1 cursor-crosshair items-end"
              @mouseenter="hoveredHour = h"
            >
              <span
                class="w-full rounded-[2px] transition-colors duration-75"
                :style="
                  hoveredHour !== h && h === currentHour
                    ? {
                        height: `${val > 0 ? Math.max(14, Math.round((val / hourMax) * 100)) : 8}%`,
                        backgroundColor: accentHex,
                      }
                    : {
                        height: `${val > 0 ? Math.max(14, Math.round((val / hourMax) * 100)) : 8}%`,
                      }
                "
                :class="
                  hoveredHour === h
                    ? isLight
                      ? 'bg-zinc-900'
                      : 'bg-white'
                    : h === currentHour
                      ? ''
                      : val > 0
                        ? isLight
                          ? 'bg-zinc-400'
                          : 'bg-zinc-400/75'
                        : isLight
                          ? 'bg-zinc-200'
                          : 'bg-zinc-800/85'
                "
              />
            </div>
          </div>
          <div class="font-tech flex h-[12px] shrink-0 items-center justify-between text-[8.5px] text-zinc-500">
            <span>00:00</span>
            <span>06:00</span>
            <span>12:00</span>
            <span>18:00</span>
            <span>23:00</span>
          </div>
        </template>

        <template v-else>
          <div
            class="relative flex h-[78px] items-end justify-between gap-2 pt-1"
            @mouseleave="hoveredDayIdx = null"
          >
            <div
              class="pointer-events-none absolute inset-x-0 top-1/2 border-t border-dashed"
              :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
            />
            <div
              v-for="(day, idx) in week"
              :key="day.key"
              class="flex h-full flex-1 cursor-crosshair items-end justify-center"
              @mouseenter="hoveredDayIdx = idx"
            >
              <span
                class="w-full max-w-[28px] rounded-[2.5px] transition-colors duration-75"
                :style="
                  hoveredDayIdx !== idx && day.isToday
                    ? {
                        height: `${day.total > 0 ? Math.max(14, Math.round((day.total / weekMax) * 100)) : 8}%`,
                        backgroundColor: accentHex,
                      }
                    : {
                        height: `${day.total > 0 ? Math.max(14, Math.round((day.total / weekMax) * 100)) : 8}%`,
                      }
                "
                :class="
                  hoveredDayIdx === idx
                    ? isLight
                      ? 'bg-zinc-900'
                      : 'bg-white'
                    : day.isToday
                      ? ''
                      : day.total > 0
                        ? isLight
                          ? 'bg-zinc-400'
                          : 'bg-zinc-400/75'
                        : isLight
                          ? 'bg-zinc-200'
                          : 'bg-zinc-800/85'
                "
              />
            </div>
          </div>
          <div class="flex h-[12px] shrink-0 items-center justify-between gap-2 text-[9px] text-zinc-500">
            <span
              v-for="(day, idx) in week"
              :key="day.key + '-l'"
              class="flex-1 text-center"
              :class="
                hoveredDayIdx === idx || day.isToday
                  ? isLight
                    ? 'font-semibold text-zinc-900'
                    : 'font-semibold text-zinc-100'
                  : ''
              "
            >
              {{ day.label }}
            </span>
          </div>
        </template>
      </div>
    </div>

    <!-- TAB 2: 专注 (编码专注度 + 每日提速神曲 BGM + 5 类匿名分布 + 按键构成) -->
    <div v-else-if="activeTab === 'focus'" class="flex min-h-0 flex-1 flex-col justify-between pt-2">
      <div class="grid h-[40px] shrink-0 grid-cols-12 gap-2">
        <div
          class="col-span-5 flex items-center justify-between rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <span class="text-[10px]" :class="isLight ? 'text-zinc-600' : 'text-zinc-400'">编码专注</span>
          <span
            class="font-num text-[15px] font-bold"
            :style="{ color: codingFocusPct >= 70 ? accentHex : undefined }"
            :class="codingFocusPct >= 70 ? '' : isLight ? 'text-zinc-900' : 'text-zinc-100'"
          >
            {{ codingFocusPct }}%
          </span>
        </div>

        <div
          class="col-span-7 flex flex-col justify-center rounded-[8px] border px-2.5"
          :class="
            isLight
              ? 'border-black/[0.07] bg-white/75'
              : 'border-white/[0.07] bg-white/[0.035]'
          "
        >
          <div class="flex items-center justify-between text-[9.5px] leading-none">
            <span class="truncate" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
              伴音 {{ musicFlowPct }}%<template v-if="today.completedTapes > 0"> · 磁带 {{ today.completedTapes }}</template>
            </span>
            <button
              type="button"
              class="font-tech shrink-0 rounded px-1 py-[1px] font-medium transition-colors"
              :class="
                isLight
                  ? 'text-zinc-800 hover:bg-black/[0.06]'
                  : 'text-zinc-200 hover:bg-white/[0.08]'
              "
              title="点击切换每日心流目标时长（30 / 60 / 90 / 120m）"
              @click.stop="emit('cycleFlowGoal')"
            >
              {{ formatFlowDuration(today.flowSeconds) }} / {{ flowGoalMins }}m
            </button>
          </div>
          <div
            class="mt-1.5 h-[4px] w-full overflow-hidden rounded-full"
            :class="isLight ? 'bg-black/[0.08]' : 'bg-zinc-800'"
          >
            <div
              class="h-full rounded-full transition-all duration-300"
              :style="{
                width: `${flowGoalPct}%`,
                backgroundColor: flowGoalPct >= 100 ? '#10b981' : accentHex,
              }"
            />
          </div>
        </div>
      </div>

      <!-- 独家洞察：今日编程提速神曲 BGM（多首时可点击展开 Top 3 榜单） -->
      <div
        class="mt-1.5 flex shrink-0 flex-col rounded-[8px] border px-2.5"
        :class="[
          showTrackBoard && topCodingTracks.length > 1 ? 'py-1.5' : 'h-[30px] justify-center',
          topCodingTracks.length > 1 ? 'cursor-pointer' : '',
          isLight
            ? 'border-black/[0.07] bg-white/80'
            : 'border-white/[0.07] bg-white/[0.035]',
        ]"
        :title="topCodingTracks.length > 1 ? '点击展开 / 收起今日提速神曲 Top 3' : undefined"
        @click.stop="topCodingTracks.length > 1 ? (showTrackBoard = !showTrackBoard) : undefined"
      >
        <div class="flex items-center justify-between gap-2">
          <div class="flex min-w-0 items-center gap-1.5">
            <Flame class="h-3.5 w-3.5 shrink-0" :style="{ color: accentHex }" />
            <span
              v-if="topCodingTrack"
              class="truncate text-[10px] font-medium"
              :class="isLight ? 'text-zinc-800' : 'text-zinc-200'"
              :title="`今日心流神曲：${topCodingTrack.title}${topCodingTrack.artist ? ' - ' + topCodingTrack.artist : ''} · 顺滑度 ${topCodingTrack.smoothnessPct}%`"
            >
              心流神曲 · 《{{ topCodingTrack.title }}》
            </span>
            <span v-else class="truncate text-[9.5px] text-zinc-500">
              放歌写代码自动解锁今日「心流神曲榜」
            </span>
          </div>

          <div v-if="topCodingTrack" class="flex shrink-0 items-center gap-1.5">
            <span class="font-tech text-[9.5px] text-zinc-500">
              <b class="font-semibold" :style="{ color: accentHex }">顺{{ topCodingTrack.smoothnessPct }}%</b>
              <span class="mx-1 opacity-40">·</span>
              <span>{{ formatShortCount(topCodingTrack.keys) }}</span>
            </span>
            <span
              v-if="topCodingTracks.length > 1"
              class="font-tech rounded px-1 py-[1px] text-[8px] leading-none font-medium"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-600'
                  : 'bg-white/[0.08] text-zinc-400'
              "
            >
              {{ showTrackBoard ? "收起" : `Top${topCodingTracks.length}` }}
            </span>
          </div>
        </div>

        <!-- 展开态：完整 Top 3 编程神曲榜 -->
        <div
          v-if="showTrackBoard && topCodingTracks.length > 1"
          class="mt-1.5 space-y-1 border-t pt-1.5"
          :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
        >
          <div
            v-for="(trk, idx) in topCodingTracks"
            :key="`${trk.title}-${trk.artist}`"
            class="flex items-center justify-between gap-2 text-[9.5px] leading-tight"
          >
            <div class="flex min-w-0 items-center gap-1.5">
              <span
                class="font-tech w-[14px] shrink-0 text-[8.5px] font-bold"
                :style="idx === 0 ? { color: accentHex } : undefined"
                :class="idx === 0 ? '' : 'text-zinc-500'"
              >
                #{{ idx + 1 }}
              </span>
              <span
                class="truncate"
                :class="isLight ? 'text-zinc-700' : 'text-zinc-200'"
              >
                {{ trk.title }}
              </span>
            </div>
            <span class="font-tech shrink-0 text-[8.5px] text-zinc-500">
              顺{{ trk.smoothnessPct }}% · ×{{ trk.bestCombo }} · {{ formatShortCount(trk.keys) }}
            </span>
          </div>
        </div>
      </div>

      <!-- 5 类前台应用匿名输入分布（展开 Top3 榜单时自动让位避免拥挤） -->
      <div
        v-if="!showTrackBoard || topCodingTracks.length <= 1"
        class="my-1.5 flex flex-1 flex-col justify-center gap-[5px]"
      >
        <div
          v-for="row in categoryRows"
          :key="row.key"
          class="flex items-center gap-2 text-[10px] leading-none"
        >
          <span class="w-[50px] shrink-0" :class="isLight ? 'text-zinc-600' : 'text-zinc-400'">
            {{ row.label }}
          </span>
          <div
            class="h-[4px] flex-1 overflow-hidden rounded-full"
            :class="isLight ? 'bg-black/[0.08]' : 'bg-zinc-800/90'"
          >
            <div
              class="h-full rounded-full transition-all duration-200"
              :style="row.key === 'ide' ? { width: `${row.pct}%`, backgroundColor: accentHex } : { width: `${row.pct}%` }"
              :class="row.key === 'ide' ? '' : row.colorClass"
            />
          </div>
          <span class="font-tech w-[64px] shrink-0 text-right text-[9.5px] text-zinc-500">
            <b class="font-semibold" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              {{ row.pct }}%
            </b>
            <span class="ml-1">{{ formatShortCount(row.count) }}</span>
          </span>
        </div>
      </div>

      <!-- 匿名按键节奏构成 -->
      <div
        class="shrink-0 space-y-1 border-t pt-1.5"
        :class="isLight ? 'border-black/[0.07]' : 'border-white/[0.07]'"
      >
        <div
          class="flex h-[3.5px] w-full overflow-hidden rounded-full"
          :class="isLight ? 'bg-black/[0.08]' : 'bg-zinc-800'"
        >
          <span
            class="h-full"
            :class="isLight ? 'bg-zinc-700' : 'bg-zinc-200'"
            :style="{ width: `${kindShare.charPct}%` }"
          />
          <span class="h-full bg-sky-400" :style="{ width: `${kindShare.spacePct}%` }" />
          <span class="h-full" :style="{ width: `${kindShare.enterPct}%`, backgroundColor: accentHex }" />
          <span class="h-full bg-rose-400/85" :style="{ width: `${kindShare.backPct}%` }" />
        </div>
        <div class="font-tech flex items-center justify-between text-[9px] leading-none text-zinc-500">
          <span>字符 {{ kindShare.charPct }}%</span>
          <span>空格 {{ kindShare.spacePct }}%</span>
          <span>换行 {{ today.kinds.enter }}</span>
          <span>退格 {{ kindShare.backPct }}%</span>
        </div>
        <div
          v-if="today.agent && (today.agent.turns > 0 || today.agent.workingSeconds > 0)"
          class="font-tech flex items-center justify-between border-t pt-1 text-[8.5px] leading-none"
          :class="isLight ? 'border-black/[0.06] text-zinc-600' : 'border-white/[0.06] text-zinc-300'"
        >
          <span class="font-semibold" :style="{ color: accentHex }">AI 协奏</span>
          <span class="tabular-nums">
            {{ today.agent.turns }} 回合 · 算力 {{ formatFlowDuration(today.agent.workingSeconds) }}
            <template v-if="today.agent.maxConcurrent > 1"> · 并行 ×{{ today.agent.maxConcurrent }}</template>
            <template v-if="today.agent.attentionCount > 0"> · 拍板 {{ today.agent.attentionCount }}</template>
          </span>
        </div>
        <div
          class="font-tech flex items-center justify-between border-t pt-1 text-[8.5px] leading-none text-zinc-500"
          :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
        >
          <span>生涯累计 · {{ lifetime.activeDays }}天</span>
          <span>
            {{ formatShortCount(lifetime.totalKeys) }} 键 · 心流 {{ formatFlowDuration(lifetime.totalFlowSeconds) }} · 峰值 ×{{ lifetime.bestCombo }}
          </span>
        </div>
      </div>
    </div>

    <!-- TAB 3: 设置 -->
    <div v-else class="flex min-h-0 flex-1 flex-col gap-1.5 overflow-y-auto pt-1.5 pr-0.5">
      <!-- 隐藏文件夹选择器：支持一键导入 Mechvibes 音效包文件夹（config.json + .ogg/.wav/.mp3） -->
      <input
        ref="packInputRef"
        type="file"
        webkitdirectory
        multiple
        class="hidden"
        @change="onPackFilesChange"
      />

      <div class="grid grid-cols-2 gap-1">
        <div
          class="col-span-2 grid gap-1 rounded-[7px] border p-1"
          :class="[
            customPack ? 'grid-cols-8' : 'grid-cols-7',
            isLight ? 'border-black/[0.06] bg-black/[0.02]' : 'border-white/[0.06] bg-white/[0.02]',
          ]"
        >
          <button
            v-for="item in directSoundModes"
            :key="item.id"
            type="button"
            class="tactile-btn rounded-[4px] px-1 py-1 text-[8.5px] leading-none font-medium transition-colors"
            :style="soundMode === item.id ? { backgroundColor: accentHex, color: accentInk } : undefined"
            :class="
              soundMode === item.id
                ? ''
                : isLight
                  ? 'text-zinc-600 hover:bg-black/[0.06]'
                  : 'text-zinc-400 hover:bg-white/[0.08] hover:text-zinc-200'
            "
            @click.stop="emit('selectSoundMode', item.id)"
          >
            {{ item.label }}
          </button>
          <button
            v-if="customPack"
            type="button"
            class="tactile-btn truncate rounded-[4px] px-1 py-1 text-[8.5px] leading-none font-medium transition-colors"
            :style="soundMode === 'pack' ? { backgroundColor: accentHex, color: accentInk } : { color: accentHex }"
            :title="`切换到自定义采样包：${customPack.name}`"
            @click.stop="emit('selectCustomPack')"
          >
            采样
          </button>
        </div>
        <div
          class="col-span-2 flex h-[24px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <span class="text-[10px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            外观材质
          </span>
          <div
            class="flex items-center rounded-[5px] p-[1.5px]"
            :class="isLight ? 'bg-black/[0.07]' : 'bg-black/45'"
          >
            <button
              type="button"
              class="rounded-[4px] px-2 py-[2px] text-[9px] leading-none transition-colors"
              :class="
                themePref === 'auto'
                  ? isLight
                    ? 'bg-white font-medium text-zinc-900 shadow-xs'
                    : 'bg-white/[0.16] font-medium text-white'
                  : isLight
                    ? 'text-zinc-500 hover:text-zinc-900'
                    : 'text-zinc-400 hover:text-zinc-200'
              "
              title="自动跟随 Windows 系统深色/浅色主题"
              @click.stop="emit('update:theme', 'auto')"
            >
              自动
            </button>
            <button
              type="button"
              class="rounded-[4px] px-2 py-[2px] text-[9px] leading-none transition-colors"
              :class="
                themePref === 'obsidian'
                  ? 'bg-zinc-800 font-medium text-white'
                  : isLight
                    ? 'text-zinc-500 hover:text-zinc-900'
                    : 'text-zinc-400 hover:text-zinc-200'
              "
              @click.stop="emit('update:theme', 'obsidian')"
            >
              曜石黑
            </button>
            <button
              type="button"
              class="rounded-[4px] px-2 py-[2px] text-[9px] leading-none transition-colors"
              :class="
                themePref === 'field'
                  ? 'bg-white font-medium text-zinc-900 shadow-xs'
                  : isLight
                    ? 'text-zinc-500 hover:text-zinc-900'
                    : 'text-zinc-400 hover:text-zinc-200'
              "
              @click.stop="emit('update:theme', 'field')"
            >
              暖白陶
            </button>
          </div>
        </div>

        <div
          class="flex h-[23px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
          title="锁定鼠标穿透时自动降至 72% 透明，减少对下方代码的遮挡"
        >
          <span class="whitespace-nowrap text-[9.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            穿透半透
          </span>
          <button
            type="button"
            role="switch"
            :aria-checked="clickThroughDim"
            class="relative h-[15px] w-[28px] shrink-0 rounded-full transition-colors"
            :style="clickThroughDim ? { backgroundColor: accentHex } : undefined"
            :class="clickThroughDim ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:clickThroughDim', !clickThroughDim)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[11px] w-[11px] rounded-full bg-white shadow-xs transition-transform"
              :class="clickThroughDim ? 'translate-x-[13px]' : 'translate-x-0'"
            />
          </button>
        </div>
        <div
          class="flex h-[23px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
          title="空闲 15 秒后淡隐，悬停或敲键时恢复显示"
        >
          <span class="whitespace-nowrap text-[9.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            空闲 15s 淡隐
          </span>
          <button
            type="button"
            role="switch"
            :aria-checked="autoDim"
            class="relative h-[15px] w-[28px] shrink-0 rounded-full transition-colors"
            :style="autoDim ? { backgroundColor: accentHex } : undefined"
            :class="autoDim ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:autoDim', !autoDim)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[11px] w-[11px] rounded-full bg-white shadow-xs transition-transform"
              :class="autoDim ? 'translate-x-[13px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="col-span-2 flex h-[23px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <span class="text-[9.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">全局快捷键</span>
          <div class="flex items-center gap-0.5 rounded-[5px] p-[1px]" :class="isLight ? 'bg-black/[0.06]' : 'bg-black/45'">
            <button
              v-for="mode in [
                { id: 'ctrl_alt', label: 'Ctrl+Alt' },
                { id: 'ctrl_shift_alt', label: 'Ctrl+Shift+Alt' },
                { id: 'off', label: '关闭' },
              ] as const"
              :key="mode.id"
              type="button"
              class="font-tech rounded-[4px] px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
              :title="
                mode.id === 'ctrl_shift_alt'
                  ? '防 IDE 冲突方案：使用 Ctrl+Shift+Alt+L/M/P（避免占用 JetBrains Ctrl+Alt+L 格式化）'
                  : mode.id === 'ctrl_alt'
                    ? '默认方案：Ctrl+Alt+L/M/P'
                    : '关闭全部全局快捷键'
              "
              :style="hotkeyMode === mode.id ? { backgroundColor: accentHex, color: accentInk } : undefined"
              :class="
                hotkeyMode === mode.id
                  ? ''
                  : isLight
                    ? 'text-zinc-600 hover:text-zinc-900'
                    : 'text-zinc-400 hover:text-zinc-200'
              "
              @click.stop="emit('update:hotkeyMode', mode.id)"
            >
              {{ mode.label }}
            </button>
          </div>
        </div>

        <div
          class="flex h-[23px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
          title="仅在前台为编程 IDE 或终端软件时响应敲键计数与音效"
        >
          <span class="whitespace-nowrap text-[9.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            仅 IDE / 终端
          </span>
          <button
            type="button"
            role="switch"
            :aria-checked="codeOnly"
            class="relative h-[15px] w-[28px] shrink-0 rounded-full transition-colors"
            :style="codeOnly ? { backgroundColor: accentHex } : undefined"
            :class="codeOnly ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:codeOnly', !codeOnly)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[11px] w-[11px] rounded-full bg-white shadow-xs transition-transform"
              :class="codeOnly ? 'translate-x-[13px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="flex h-[23px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
          title="随 Windows 登录自动启动 KeyCombo"
        >
          <span class="whitespace-nowrap text-[9.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            开机自启
          </span>
          <button
            type="button"
            role="switch"
            :aria-checked="autostart"
            class="relative h-[15px] w-[28px] shrink-0 rounded-full transition-colors"
            :style="autostart ? { backgroundColor: accentHex } : undefined"
            :class="autostart ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:autostart', !autostart)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[11px] w-[11px] rounded-full bg-white shadow-xs transition-transform"
              :class="autostart ? 'translate-x-[13px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="col-span-2 flex h-[25px] items-center justify-between gap-2 rounded-[7px] border px-2.5"
          :style="{ borderColor: `${accentHex}38`, backgroundColor: isLight ? `${accentHex}0d` : `${accentHex}14` }"
        >
          <button
            type="button"
            class="font-tech shrink-0 rounded-[4px] border px-1.5 py-[2px] text-[8.5px] leading-none font-semibold transition-colors"
            :class="
              isLight
                ? 'border-black/[0.10] bg-white text-zinc-800 hover:bg-zinc-50'
                : 'border-white/12 bg-white/[0.08] text-zinc-100 hover:bg-white/[0.16]'
            "
            title="点击切换每日心流目标时长（30 / 60 / 90 / 120m）"
            @click.stop="emit('cycleFlowGoal')"
          >
            心流目标 {{ flowGoalMins }}m
          </button>
          <button
            type="button"
            class="tactile-btn flex flex-1 items-center justify-end gap-1 text-[9.5px] font-semibold transition-opacity hover:opacity-85"
            :style="{ color: accentHex }"
            title="打开独立完整设置窗：一键场景预设 / 空气浮层 / 光标避让 / 编程白名单 / JSON 备份"
            @click.stop="emit('openSettingsWindow')"
          >
            <span>完整设置 · 场景 / 白名单 / 备份 →</span>
          </button>
        </div>

        <!-- 拟真声学引擎（松手回弹 / 空间声像 / Mechvibes 真实采样包导入与拖放） -->
        <div
          class="col-span-2 flex h-[26px] items-center justify-between gap-1.5 rounded-[7px] border px-2.5 transition-colors"
          :style="packDragOver ? { borderColor: accentHex } : undefined"
          :class="
            packDragOver
              ? isLight
                ? 'bg-black/[0.06]'
                : 'bg-white/[0.09]'
              : isLight
                ? 'border-transparent bg-white/75'
                : 'border-transparent bg-white/[0.035]'
          "
          title="支持点击导入或直接拖入 Mechvibes 声包文件夹 / .wav / .ogg 录音文件"
          @dragover.prevent.stop="packDragOver = true"
          @dragleave.stop="onPackDragLeave"
          @drop.prevent.stop="onPackDrop"
        >
          <div class="flex items-center gap-1">
            <span class="text-[10px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              声学引擎
            </span>
            <button
              type="button"
              class="tactile-btn rounded-[4px] px-1.5 py-[1.5px] text-[8.5px] leading-none font-medium transition-colors"
              :style="keyUpSound ? { backgroundColor: accentHex, color: accentInk } : undefined"
              :class="
                keyUpSound
                  ? ''
                  : isLight
                    ? 'bg-black/[0.06] text-zinc-500 hover:text-zinc-800'
                    : 'bg-white/[0.07] text-zinc-400 hover:text-zinc-200'
              "
              title="Klack 同款松手顶壳回弹音（KeyUp Upstroke）"
              @click.stop="emit('update:keyUpSound', !keyUpSound)"
            >
              回弹
            </button>
            <button
              type="button"
              class="tactile-btn rounded-[4px] px-1.5 py-[1.5px] text-[8.5px] leading-none font-medium transition-colors"
              :style="spatialSound ? { backgroundColor: accentHex, color: accentInk } : undefined"
              :class="
                spatialSound
                  ? ''
                  : isLight
                    ? 'bg-black/[0.06] text-zinc-500 hover:text-zinc-800'
                    : 'bg-white/[0.07] text-zinc-400 hover:text-zinc-200'
              "
              title="按键盘横向 7 分区模拟真实左右声场定位（零键码隐私安全）"
              @click.stop="emit('update:spatialSound', !spatialSound)"
            >
              声像
            </button>
            <button
              type="button"
              class="tactile-btn rounded-[4px] px-1.5 py-[1.5px] text-[8.5px] leading-none font-medium transition-colors"
              :style="musicDucking ? { backgroundColor: accentHex, color: accentInk } : undefined"
              :class="
                musicDucking
                  ? ''
                  : isLight
                    ? 'bg-black/[0.06] text-zinc-500 hover:text-zinc-800'
                    : 'bg-white/[0.07] text-zinc-400 hover:text-zinc-200'
              "
              title="放歌时敲键音量自动柔和退让 -2.8dB，暂停后平滑恢复"
              @click.stop="emit('update:musicDucking', !musicDucking)"
            >
              柔退
            </button>
          </div>

          <div class="flex min-w-0 items-center gap-1">
            <template v-if="customPack">
              <button
                type="button"
                class="tactile-btn max-w-[92px] truncate rounded-[4px] border px-1.5 py-[1.5px] text-[8.5px] leading-none font-medium transition-colors"
                :style="
                  soundMode === 'pack'
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : { borderColor: `${accentHex}45`, color: accentHex }
                "
                :title="`真实录音包：${customPack.name}（${customPack.sampleCount} 采样 · 点击启用）`"
                @click.stop="emit('selectCustomPack')"
              >
                {{ customPack.name }}
              </button>
              <button
                type="button"
                class="tactile-btn flex h-[17px] w-[17px] shrink-0 items-center justify-center rounded-[4px] transition-colors"
                :class="
                  isLight
                    ? 'bg-black/[0.06] text-zinc-600 hover:bg-black/[0.12]'
                    : 'bg-white/[0.08] text-zinc-400 hover:bg-white/[0.16] hover:text-white'
                "
                title="更换 Mechvibes 真实采样包文件夹"
                @click.stop="triggerPackImport"
              >
                <Upload class="h-2.5 w-2.5" />
              </button>
              <button
                type="button"
                class="tactile-btn flex h-[17px] w-[17px] shrink-0 items-center justify-center rounded-[4px] transition-colors"
                :class="
                  isLight
                    ? 'bg-black/[0.06] text-zinc-500 hover:bg-rose-500/15 hover:text-rose-600'
                    : 'bg-white/[0.08] text-zinc-400 hover:bg-rose-500/20 hover:text-rose-400'
                "
                title="移除自定义采样包"
                @click.stop="emit('clearSoundPack')"
              >
                <X class="h-2.5 w-2.5" />
              </button>
            </template>
            <button
              v-else
              type="button"
              class="tactile-btn flex items-center gap-1 rounded-[5px] border px-1.5 py-[2px] text-[8.5px] leading-none font-medium transition-colors"
              :class="
                isLight
                  ? 'border-black/[0.10] bg-white text-zinc-700 hover:bg-zinc-50 hover:text-zinc-950'
                  : 'border-white/[0.12] bg-white/[0.06] text-zinc-200 hover:bg-white/[0.14] hover:text-white'
              "
              title="选择 Mechvibes 音效包文件夹（含 config.json 与 .ogg/.wav/.mp3）导入真实机械轴录音"
              @click.stop="triggerPackImport"
            >
              <Upload class="h-2.5 w-2.5" />
              <span>导入采样包</span>
            </button>
          </div>
        </div>
      </div>

      <!-- 雕刻键帽风快捷键与手势速查卡 -->
      <div
        class="mt-1 grid grid-cols-3 gap-1.5 rounded-[7px] border px-2 py-1 text-[8.5px] leading-tight"
        :class="
          isLight
            ? 'border-black/[0.06] bg-black/[0.02] text-zinc-600'
            : 'border-white/[0.06] bg-white/[0.02] text-zinc-400'
        "
      >
        <div class="flex flex-col items-start gap-0.5">
          <kbd
            class="font-tech rounded-[4px] px-1 py-[1px] text-[8px] font-semibold"
            :class="isLight ? 'kbd-chip-light text-zinc-800' : 'kbd-chip-dark text-zinc-100'"
          >
            {{ hotkeyMode === 'off' ? 'OFF' : `${hotkeyPrefix}+L` }}
          </kbd>
          <span class="text-zinc-500">穿透锁 · Alt操控</span>
        </div>
        <div class="flex flex-col items-start gap-0.5">
          <kbd
            class="font-tech rounded-[4px] px-1 py-[1px] text-[8px] font-semibold"
            :class="isLight ? 'kbd-chip-light text-zinc-800' : 'kbd-chip-dark text-zinc-100'"
          >
            {{ hotkeyMode === 'off' ? 'OFF' : `${hotkeyPrefix}+M/P` }}
          </kbd>
          <span class="text-zinc-500">静音 · 灵动胶囊</span>
        </div>
        <div class="flex flex-col items-start gap-0.5">
          <kbd
            class="font-tech rounded-[4px] px-1 py-[1px] text-[8px] font-semibold"
            :class="isLight ? 'kbd-chip-light text-zinc-800' : 'kbd-chip-dark text-zinc-100'"
          >
            双击 · 滚轮
          </kbd>
          <span class="text-zinc-500">折叠 · 调敲键音</span>
        </div>
      </div>

      <!-- 底部隐私声明 + 行内二次确认重置 -->
      <div
        class="flex h-[24px] shrink-0 items-center justify-between border-t pt-1.5"
        :class="isLight ? 'border-black/[0.07]' : 'border-white/[0.07]'"
      >
        <div
          class="flex items-center gap-1 text-[9.5px] text-zinc-500"
          title="按键记录 100% 本地匿名存储绝不上传；歌词仅对专业桌面音乐播放器只读查询网易云与 LRCLIB 并本地缓存，自动跳过浏览器标签页"
        >
          <ShieldCheck class="h-3 w-3 text-emerald-500" />
          <span>按键零上传 · 本地缓存歌词</span>
        </div>

        <button
          type="button"
          class="flex items-center gap-1 rounded px-2 py-0.5 text-[10px] transition-colors"
          :class="
            resetDone
              ? 'bg-emerald-500/15 text-emerald-500'
              : resetArmed
                ? 'border border-rose-500/50 bg-rose-500/15 font-medium text-rose-500'
                : isLight
                  ? 'text-zinc-500 hover:bg-black/[0.06] hover:text-zinc-900'
                  : 'text-zinc-400 hover:bg-white/10 hover:text-zinc-100'
          "
          @click.stop="handleResetClick"
        >
          <Check v-if="resetDone" class="h-2.5 w-2.5" />
          <RotateCcw v-else class="h-2.5 w-2.5" />
          <span>{{ resetDone ? "已重置" : resetArmed ? "确认重置?" : "重置今日数据" }}</span>
        </button>
      </div>
    </div>
  </div>
</template>
