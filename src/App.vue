<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import {
  BarChart3,
  Lock,
  Music2,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Unlock,
  Volume2,
  VolumeX,
  X,
} from "lucide-vue-next";
import {
  audioEngine,
  type AmbienceMode,
  type KeyKind,
  type SoundMode,
} from "./audio/synthEngine";
import PulseScope, { type VizMode } from "./components/PulseScope.vue";
import LyricLineView from "./components/LyricLineView.vue";
import StatsPanel, { type MediaInfo } from "./components/StatsPanel.vue";
import { extractAlbumAccent, type AlbumAccent } from "./utils/albumPalette";
import {
  fetchSyncedLyrics,
  getTrackLyricOffset,
  resolveLyricSnapshot,
  setTrackLyricOffset,
  type LyricLine,
  type LyricSnapshot,
} from "./utils/lyricsClient";
import {
  buildWeekSummaries,
  createEmptyRecord,
  dateKeyForOffset,
  formatFlowDuration,
  formatShortCount,
  loadDailyRecord,
  recordKeystroke,
  recordTrackKeystroke,
  recordTrackSecond,
  saveDailyRecord,
  type AppCategory,
  type DailyRecord,
  type DaySummary,
} from "./utils/statsStore";

interface KeyPulsePayload {
  kind: KeyKind;
  category: AppCategory;
}

interface InteractionStatusPayload {
  clickThrough: boolean;
  altOverride: boolean;
  codeOnly: boolean;
  autostart: boolean;
  fullscreenPaused: boolean;
}

interface AudioSpectrumPayload {
  bands: number[];
  active: boolean;
}

type ChassisTheme = "obsidian" | "field";

const STD_H = 98;
const COMPACT_H = 52;
const PANEL_H = 384;

const COMBO_WINDOW_MS = 2400;
const KPM_WINDOW_MS = 10000;
const IDLE_DIM_MS = 15000;
const FLOW_IDLE_BREAK_MS = 4 * 60 * 1000;
const FLOW_WARMUP_SECS = 60;
const REST_REMIND_SECS = 45 * 60;
const FLOW_GOAL_OPTIONS = [30, 60, 90, 120] as const;

const SOUND_ORDER: SoundMode[] = ["thock", "topre", "tap", "zen", "synth", "mute"];
const SOUND_META: Record<SoundMode, { short: string; full: string }> = {
  thock: { short: "麻将", full: "麻将轴 THOCK" },
  topre: { short: "电容", full: "静电容 TOPRE" },
  tap: { short: "打字", full: "复古打字机" },
  zen: { short: "木鱼", full: "禅意木鱼 ZEN" },
  synth: { short: "爵士", full: "Lo-Fi 爵士和弦" },
  mute: { short: "静音", full: "已静音 MUTE" },
};

const AMBIENCE_LABELS: Record<AmbienceMode, string> = {
  off: "",
  rain: "细雨伴音",
  vinyl: "黑胶底噪",
  lofi: "Lo-Fi 72BPM",
};

function isSoundMode(val: string | null): val is SoundMode {
  return val !== null && (SOUND_ORDER as string[]).includes(val);
}

function isVizMode(val: string | null): val is VizMode {
  return val === "bars" || val === "mirror" || val === "wave";
}

function loadPreferences() {
  const todayKey = dateKeyForOffset(0).key;
  const rec = loadDailyRecord(todayKey);
  let savedTheme: ChassisTheme = "obsidian";
  let savedSound: SoundMode = "thock";
  let savedVol = 0.45;
  let savedAutoDim = true;
  let savedGoal = 60;
  let savedGoalDone = 0;
  let savedAmbVol = 0.35;
  let savedAntiClash = true;
  let savedShowLyrics = true;
  let savedDynamicColor = true;
  let savedVizMode: VizMode = "bars";
  let savedTapeMins = 25;

  try {
    const t = localStorage.getItem("keycombo:theme");
    if (t === "obsidian" || t === "field") savedTheme = t;
    const s = localStorage.getItem("keycombo:sound");
    if (isSoundMode(s)) savedSound = s;
    const v = Number(localStorage.getItem("keycombo:volume"));
    if (Number.isFinite(v) && v >= 0 && v <= 1) savedVol = v;
    const dim = localStorage.getItem("keycombo:autoDim");
    if (dim === "0") savedAutoDim = false;
    const g = Number(localStorage.getItem("keycombo:flowGoalMins"));
    if ((FLOW_GOAL_OPTIONS as readonly number[]).includes(g)) savedGoal = g;
    const gd = Number(localStorage.getItem(`keycombo:goalDone:${todayKey}`));
    if (Number.isFinite(gd) && gd > 0) savedGoalDone = gd;
    const av = Number(localStorage.getItem("keycombo:ambienceVol"));
    if (Number.isFinite(av) && av >= 0.05 && av <= 1) savedAmbVol = av;
    if (localStorage.getItem("keycombo:antiClash") === "0") savedAntiClash = false;
    if (localStorage.getItem("keycombo:showLyrics") === "0") savedShowLyrics = false;
    if (localStorage.getItem("keycombo:dynamicColor") === "0") savedDynamicColor = false;
    const vm = localStorage.getItem("keycombo:vizMode");
    if (isVizMode(vm)) savedVizMode = vm;
    const tm = Number(localStorage.getItem("keycombo:tapeMins"));
    if (tm === 25 || tm === 45) savedTapeMins = tm;
  } catch {
    // ignore
  }

  return {
    todayKey,
    rec,
    theme: savedTheme,
    sound: savedSound,
    vol: savedVol,
    autoDim: savedAutoDim,
    flowGoalMins: savedGoal,
    goalDoneMins: savedGoalDone,
    ambienceVol: savedAmbVol,
    antiClash: savedAntiClash,
    showLyrics: savedShowLyrics,
    dynamicColor: savedDynamicColor,
    vizMode: savedVizMode,
    tapeMins: savedTapeMins,
  };
}

const initial = loadPreferences();
const theme = ref<ChassisTheme>(initial.theme);
const todayRecord = ref<DailyRecord>(initial.rec);
const weekStats = ref<DaySummary[]>(buildWeekSummaries(initial.rec));
let currentDayKey = initial.todayKey;
let celebratedGoalMins = initial.goalDoneMins;

const combo = ref(0);
const kpm = ref(0);
const decayProgress = ref(0);
const bump = ref(false);
const milestoneText = ref<string | null>(null);
const soundToastText = ref<string | null>(null);
const sessionFlowSecs = ref(0);
const onboardingHint = ref<string | null>(null);
const currentChord = ref(audioEngine.getCurrentChordName());

// 音乐、动态封面色、同步歌词与专注磁带状态
const mediaInfo = ref<MediaInfo>({
  title: "",
  artist: "",
  album: "",
  sourceApp: "",
  isPlaying: false,
  hasSession: false,
  positionMs: 0,
  durationMs: 0,
  anchorWallMs: 0,
  coverDataUrl: null,
});
const mediaDisplayPos = ref(0);
const albumAccent = ref<AlbumAccent | null>(null);
const lyricLines = ref<LyricLine[]>([]);
const lyricOffsetSecs = ref(0);
const spectrumActive = ref(false);
const ambienceMode = ref<AmbienceMode>("off");
const ambienceVolume = ref(initial.ambienceVol);
const smartAntiClash = ref(initial.antiClash);
const showLyrics = ref(initial.showLyrics);
const dynamicColor = ref(initial.dynamicColor);
const vizMode = ref<VizMode>(initial.vizMode);
const focusTapeMins = ref<number>(initial.tapeMins);
const focusTapeRunning = ref(false);
const focusTapeRemaining = ref<number>(initial.tapeMins * 60);

let lastReportedMediaKey = "";
let lastCoverKey = "";
let fallbackAnchorWallMs = Date.now();
let lyricsAbort: AbortController | null = null;

// 交互与偏好状态
const clickThrough = ref(false);
const altOverride = ref(false);
const codeOnly = ref(false);
const autostart = ref(false);
const autoDim = ref(initial.autoDim);
const flowGoalMins = ref(initial.flowGoalMins);
const compactMode = ref(false);
const showStats = ref(false);
const isHovered = ref(false);
const isIdleDimmed = ref(false);
const volumeHudVisible = ref(false);
const snapPulse = ref(false);

const soundMode = ref<SoundMode>(initial.sound);
const lastActiveSound = ref<SoundMode>(initial.sound === "mute" ? "thock" : initial.sound);
const volume = ref(initial.vol);
const scopeRef = ref<InstanceType<typeof PulseScope> | null>(null);

let lastHitAt = 0;
let lastActivityWallMs = Date.now();
let hasKeyActivity = false;
let restRemindedThisSession = false;
let recentTimestamps: number[] = [];
let rafId = 0;
let flowTimerId: number | null = null;
let lyricTickerId: number | null = null;
let onboardTimerId: number | null = null;
let bumpTimer: number | null = null;
let milestoneTimer: number | null = null;
let soundToastTimer: number | null = null;
let volTimer: number | null = null;
let snapTimer: number | null = null;
let resizeSyncTimer: number | null = null;
let lastSyncedKey = "";
const unlisteners: UnlistenFn[] = [];

const isLight = computed(() => theme.value === "field");

// 封面动态主色（开启封面取色且存在有效专辑色时平滑驱动整个仪表台）
const dynamicHex = computed<string | null>(() => {
  if (!dynamicColor.value || !albumAccent.value) return null;
  if (!mediaInfo.value.isPlaying && !spectrumActive.value) return null;
  return isLight.value ? albumAccent.value.lightHex : albumAccent.value.darkHex;
});

const panelAccent = computed(() => {
  if (dynamicHex.value) {
    return {
      hex: dynamicHex.value,
      cls: isLight.value ? "text-[#ff5500]" : "text-emerald-400",
      bg: isLight.value ? "bg-[#ff5500]" : "bg-emerald-400",
    };
  }
  return isLight.value
    ? { hex: "#ff5500", cls: "text-[#ff5500]", bg: "bg-[#ff5500]" }
    : { hex: "#34d399", cls: "text-emerald-400", bg: "bg-emerald-400" };
});

const accent = computed(() => {
  if (dynamicHex.value) {
    return { hex: dynamicHex.value, cls: panelAccent.value.cls, bg: panelAccent.value.bg };
  }
  if (isLight.value) {
    if (combo.value >= 200) return { hex: "#ef4444", cls: "text-red-500", bg: "bg-red-500" };
    if (combo.value > 0 || spectrumActive.value) {
      return { hex: "#ff5500", cls: "text-[#ff5500]", bg: "bg-[#ff5500]" };
    }
    return { hex: "#71717a", cls: "text-zinc-400", bg: "bg-zinc-400" };
  }
  if (combo.value >= 200) return { hex: "#fb7185", cls: "text-rose-400", bg: "bg-rose-400" };
  if (combo.value >= 80) return { hex: "#fbbf24", cls: "text-amber-400", bg: "bg-amber-400" };
  if (combo.value > 0 || spectrumActive.value) {
    return { hex: "#34d399", cls: "text-emerald-400", bg: "bg-emerald-400" };
  }
  return { hex: "#71717a", cls: "text-zinc-500", bg: "bg-zinc-600" };
});

const vuLitCount = computed(() => Math.min(8, Math.round((kpm.value / 400) * 8)));

const isAntiClashingNow = computed(
  () => smartAntiClash.value && soundMode.value === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
);

const soundLabel = computed(() =>
  isAntiClashingNow.value ? "避让" : SOUND_META[soundMode.value].short
);

const nowPlayingLine = computed(() => {
  if (!mediaInfo.value.title) return "";
  return mediaInfo.value.artist
    ? `${mediaInfo.value.title} · ${mediaInfo.value.artist}`
    : mediaInfo.value.title;
});

const EMPTY_LYRIC_SNAP: LyricSnapshot = {
  index: -1,
  current: "",
  subText: "",
  next: "",
  lineDuration: 4,
  isInterlude: false,
};

const lyricSnap = computed<LyricSnapshot>(() => {
  if (!showLyrics.value || !mediaInfo.value.isPlaying || lyricLines.value.length === 0) {
    return EMPTY_LYRIC_SNAP;
  }
  return resolveLyricSnapshot(lyricLines.value, mediaDisplayPos.value, lyricOffsetSecs.value);
});

const hasLiveLyricsView = computed(
  () => showLyrics.value && mediaInfo.value.isPlaying && lyricLines.value.length > 0
);

const bottomRailPct = computed(() => {
  if (volumeHudVisible.value) return volume.value * 100;
  if (combo.value > 0) return decayProgress.value;
  if (mediaInfo.value.durationMs > 0 && (mediaInfo.value.isPlaying || spectrumActive.value)) {
    return Math.min(100, ((mediaDisplayPos.value * 1000) / mediaInfo.value.durationMs) * 100);
  }
  return 0;
});

const transientOverlay = computed(() => {
  if (volumeHudVisible.value) {
    return soundMode.value === "mute" ? "敲键已静音" : `敲键音量 ${Math.round(volume.value * 100)}%`;
  }
  if (milestoneText.value) return milestoneText.value;
  if (soundToastText.value) return soundToastText.value;
  return null;
});

const effectiveDimmed = computed(
  () =>
    autoDim.value &&
    isIdleDimmed.value &&
    !isHovered.value &&
    !showStats.value &&
    !altOverride.value &&
    !volumeHudVisible.value &&
    !spectrumActive.value &&
    !focusTapeRunning.value &&
    combo.value === 0
);

function formatClock(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function computeLiveMediaPosSecs(info: MediaInfo): number {
  const baseSecs = info.positionMs / 1000;
  const durSecs = info.durationMs / 1000;
  if (!info.isPlaying) return baseSecs;
  const now = Date.now();
  // 直接使用 WinRT SMTC LastUpdatedTime 精确计算真实播放进度，中途切入/恢复/拖动零漂移
  const validAnchor =
    info.anchorWallMs > 1_600_000_000_000 && Math.abs(now - info.anchorWallMs) < 12 * 3600 * 1000;
  const anchorWall = validAnchor ? info.anchorWallMs : fallbackAnchorWallMs;
  const elapsed = Math.max(0, (now - anchorWall) / 1000);
  const pos = baseSecs + elapsed;
  return durSecs > 0 ? Math.min(durSecs, pos) : pos;
}

function triggerLyricsLookup(info: MediaInfo) {
  if (lyricsAbort) {
    lyricsAbort.abort();
    lyricsAbort = null;
  }
  lyricLines.value = [];
  lyricOffsetSecs.value = getTrackLyricOffset(info.title, info.artist);
  if (!showLyrics.value || !info.title.trim()) return;

  const ctrl = new AbortController();
  lyricsAbort = ctrl;
  void fetchSyncedLyrics(
    info.title,
    info.artist,
    info.album,
    Math.round(info.durationMs / 1000),
    ctrl.signal
  ).then((lines) => {
    if (!ctrl.signal.aborted) {
      lyricLines.value = lines;
    }
  });
}

function nudgeLyricOffset(delta: number) {
  const next = Math.round(Math.max(-15, Math.min(15, lyricOffsetSecs.value + delta)) * 10) / 10;
  lyricOffsetSecs.value = next;
  setTrackLyricOffset(mediaInfo.value.title, mediaInfo.value.artist, next);
  flashSoundToast(`歌词偏移 ${next > 0 ? "+" : ""}${next.toFixed(1)}s`);
}

function applyMediaUpdate(next: MediaInfo) {
  const prev = mediaInfo.value;
  mediaInfo.value = next;

  const trackKey = `${next.title}||${next.artist}`;
  if (
    trackKey !== lastReportedMediaKey ||
    next.positionMs !== prev.positionMs ||
    next.isPlaying !== prev.isPlaying
  ) {
    fallbackAnchorWallMs = Date.now();
  }

  mediaDisplayPos.value = computeLiveMediaPosSecs(next);

  if (trackKey !== lastReportedMediaKey) {
    lastReportedMediaKey = trackKey;
    triggerLyricsLookup(next);
  }

  // 专辑封面变化时异步提取动态主色调
  const coverSig = next.coverDataUrl ? `${next.coverDataUrl.length}:${next.coverDataUrl.slice(0, 64)}` : "";
  if (coverSig !== lastCoverKey) {
    lastCoverKey = coverSig;
    if (next.coverDataUrl) {
      void extractAlbumAccent(next.coverDataUrl).then((pal) => {
        if (lastCoverKey === coverSig) {
          albumAccent.value = pal;
        }
      });
    } else {
      albumAccent.value = null;
    }
  }

  if (next.isPlaying && ambienceMode.value === "lofi") {
    ambienceMode.value = "off";
    audioEngine.setAmbience("off", ambienceVolume.value);
  }
}

function expectedViewportHeight(): number {
  if (compactMode.value) return COMPACT_H;
  if (showStats.value) return PANEL_H;
  return STD_H;
}

async function syncHudWindowSize(force = false) {
  const dpr = window.devicePixelRatio || 1;
  const key = `${compactMode.value}-${showStats.value}-${dpr.toFixed(3)}`;
  if (!force && key === lastSyncedKey && Math.abs(window.innerHeight - expectedViewportHeight()) <= 2) {
    return;
  }
  lastSyncedKey = key;
  try {
    await invoke("set_hud_layout", {
      compact: compactMode.value,
      showStats: showStats.value,
      dpr,
    });
  } catch {
    // ignore
  }
}

function onWindowResize() {
  const diff = Math.abs(window.innerHeight - expectedViewportHeight());
  if (diff <= 2) return;
  if (resizeSyncTimer !== null) window.clearTimeout(resizeSyncTimer);
  resizeSyncTimer = window.setTimeout(() => {
    void syncHudWindowSize(true);
  }, 120);
}

function ensureTodayBucket() {
  const latestKey = dateKeyForOffset(0).key;
  if (latestKey !== currentDayKey) {
    currentDayKey = latestKey;
    todayRecord.value = loadDailyRecord(latestKey);
    weekStats.value = buildWeekSummaries(todayRecord.value);
    celebratedGoalMins = 0;
  }
}

function persistToday() {
  saveDailyRecord(currentDayKey, todayRecord.value);
  if (showStats.value) {
    weekStats.value = buildWeekSummaries(todayRecord.value);
  }
}

function persistPrefs() {
  try {
    localStorage.setItem("keycombo:theme", theme.value);
    localStorage.setItem("keycombo:sound", soundMode.value);
    localStorage.setItem("keycombo:volume", String(volume.value));
    localStorage.setItem("keycombo:autoDim", autoDim.value ? "1" : "0");
    localStorage.setItem("keycombo:flowGoalMins", String(flowGoalMins.value));
    localStorage.setItem("keycombo:ambienceVol", String(ambienceVolume.value));
    localStorage.setItem("keycombo:antiClash", smartAntiClash.value ? "1" : "0");
    localStorage.setItem("keycombo:showLyrics", showLyrics.value ? "1" : "0");
    localStorage.setItem("keycombo:dynamicColor", dynamicColor.value ? "1" : "0");
    localStorage.setItem("keycombo:vizMode", vizMode.value);
    localStorage.setItem("keycombo:tapeMins", String(focusTapeMins.value));
  } catch {
    // ignore
  }
}

function flashVolumeHud() {
  isIdleDimmed.value = false;
  lastActivityWallMs = Date.now();
  volumeHudVisible.value = true;
  if (volTimer !== null) window.clearTimeout(volTimer);
  volTimer = window.setTimeout(() => {
    volumeHudVisible.value = false;
  }, 1100);
}

function flashSoundToast(text: string) {
  soundToastText.value = text;
  if (soundToastTimer !== null) window.clearTimeout(soundToastTimer);
  soundToastTimer = window.setTimeout(() => {
    soundToastText.value = null;
  }, 1400);
}

function onWheelVolume(ev: WheelEvent) {
  const delta = ev.deltaY < 0 ? 0.05 : -0.05;
  const next = Math.round(Math.min(1, Math.max(0, volume.value + delta)) * 100) / 100;
  volume.value = next;

  if (next === 0 && soundMode.value !== "mute") {
    lastActiveSound.value = soundMode.value;
    soundMode.value = "mute";
  } else if (next > 0 && soundMode.value === "mute") {
    soundMode.value = lastActiveSound.value;
  }

  persistPrefs();
  flashVolumeHud();
  if (soundMode.value !== "mute") {
    const modeToPlay: SoundMode = isAntiClashingNow.value ? "topre" : soundMode.value;
    audioEngine.play("char", modeToPlay, volume.value, Math.max(1, combo.value));
  }
}

async function toggleCompactMode() {
  compactMode.value = !compactMode.value;
  if (compactMode.value) {
    showStats.value = false;
  }
  await syncHudWindowSize(true);
}

async function toggleStatsDrawer() {
  if (compactMode.value) {
    compactMode.value = false;
    showStats.value = true;
  } else {
    showStats.value = !showStats.value;
  }
  if (showStats.value) {
    isIdleDimmed.value = false;
    ensureTodayBucket();
    weekStats.value = buildWeekSummaries(todayRecord.value);
  }
  await syncHudWindowSize(true);
}

function resetTodayData() {
  combo.value = 0;
  kpm.value = 0;
  sessionFlowSecs.value = 0;
  restRemindedThisSession = false;
  celebratedGoalMins = 0;
  recentTimestamps = [];
  todayRecord.value = createEmptyRecord();
  saveDailyRecord(currentDayKey, todayRecord.value);
  try {
    localStorage.removeItem(`keycombo:goalDone:${currentDayKey}`);
  } catch {
    // ignore
  }
  weekStats.value = buildWeekSummaries(todayRecord.value);
}

function updateTheme(next: ChassisTheme) {
  theme.value = next;
  persistPrefs();
}

function updateAutoDim(next: boolean) {
  autoDim.value = next;
  if (!next) isIdleDimmed.value = false;
  persistPrefs();
}

async function updateCodeOnly(next: boolean) {
  codeOnly.value = next;
  try {
    await invoke("set_code_only", { enabled: next });
  } catch {
    // ignore
  }
}

async function updateAutostart(next: boolean) {
  try {
    const actual = await invoke<boolean>("set_autostart", { enabled: next });
    autostart.value = actual;
  } catch {
    // ignore
  }
}

function updateAmbienceMode(next: AmbienceMode) {
  ambienceMode.value = next;
  audioEngine.setAmbience(next, ambienceVolume.value);
  if (next !== "off") {
    flashSoundToast(AMBIENCE_LABELS[next]);
  }
}

function updateAmbienceVolume(next: number) {
  ambienceVolume.value = next;
  audioEngine.setAmbienceVolume(next);
  persistPrefs();
}

function updateSmartAntiClash(next: boolean) {
  smartAntiClash.value = next;
  persistPrefs();
}

function updateShowLyrics(next: boolean) {
  showLyrics.value = next;
  persistPrefs();
  if (next && mediaInfo.value.title) {
    triggerLyricsLookup(mediaInfo.value);
  }
}

function updateDynamicColor(next: boolean) {
  dynamicColor.value = next;
  persistPrefs();
}

function updateVizMode(next: VizMode) {
  vizMode.value = next;
  persistPrefs();
}

function cycleFocusTapeMins() {
  if (focusTapeRunning.value) return;
  focusTapeMins.value = focusTapeMins.value === 25 ? 45 : 25;
  focusTapeRemaining.value = focusTapeMins.value * 60;
  persistPrefs();
}

async function toggleFocusTape() {
  if (focusTapeRunning.value) {
    focusTapeRunning.value = false;
    focusTapeRemaining.value = focusTapeMins.value * 60;
    flashSoundToast("磁带已停止");
    return;
  }

  focusTapeRunning.value = true;
  focusTapeRemaining.value = focusTapeMins.value * 60;
  flashSoundToast(`专注磁带 · ${focusTapeMins.value}m REC`);

  // 智能联动：若系统媒体暂停则顺手唤醒播放；若未开音乐也没开底噪则自动铺上轻柔细雨
  if (mediaInfo.value.hasSession && !mediaInfo.value.isPlaying) {
    await handleMediaPlayPause();
  } else if (!mediaInfo.value.isPlaying && !spectrumActive.value && ambienceMode.value === "off") {
    updateAmbienceMode("rain");
  }
}

function selectJazzMode() {
  soundMode.value = "synth";
  lastActiveSound.value = "synth";
  if (volume.value === 0) volume.value = 0.45;
  persistPrefs();
  if (isAntiClashingNow.value) {
    flashSoundToast("放歌中 · 已防串调");
  } else {
    audioEngine.play("enter", "synth", volume.value, Math.max(1, combo.value));
    currentChord.value = audioEngine.getCurrentChordName();
    flashSoundToast(`爵士和弦 · ${currentChord.value}`);
  }
}

function cycleFlowGoal() {
  const idx = FLOW_GOAL_OPTIONS.indexOf(flowGoalMins.value as (typeof FLOW_GOAL_OPTIONS)[number]);
  flowGoalMins.value = FLOW_GOAL_OPTIONS[(idx + 1) % FLOW_GOAL_OPTIONS.length];
  persistPrefs();
}

async function handleMediaPrev() {
  try {
    await invoke("media_prev");
  } catch {
    // ignore
  }
}

async function handleMediaPlayPause() {
  try {
    await invoke("media_play_pause");
  } catch {
    // ignore
  }
}

async function handleMediaNext() {
  try {
    await invoke("media_next");
  } catch {
    // ignore
  }
}

function dismissOnboarding() {
  if (onboardingHint.value !== null) {
    onboardingHint.value = null;
    try {
      localStorage.setItem("keycombo:onboarded", "1");
    } catch {
      // ignore
    }
  }
  if (onboardTimerId !== null) {
    window.clearInterval(onboardTimerId);
    onboardTimerId = null;
  }
}

function startOnboardingIfNeeded() {
  try {
    if (localStorage.getItem("keycombo:onboarded") === "1") return;
  } catch {
    return;
  }
  const tips = ["Apple Music 封面取色与歌词", "悬停频谱槽盲操切歌", "双击折叠灵动音乐胶囊"];
  let step = 0;
  onboardingHint.value = tips[0];
  onboardTimerId = window.setInterval(() => {
    step += 1;
    if (step >= tips.length) {
      dismissOnboarding();
    } else {
      onboardingHint.value = tips[step];
    }
  }, 3000);
}

function showOledBanner(text: string, durationMs = 1500) {
  milestoneText.value = text;
  if (milestoneTimer !== null) window.clearTimeout(milestoneTimer);
  milestoneTimer = window.setTimeout(() => {
    milestoneText.value = null;
  }, durationMs);
}

function onKeyPulse(kind: KeyKind, category: AppCategory) {
  dismissOnboarding();
  ensureTodayBucket();
  const now = performance.now();
  lastActivityWallMs = Date.now();
  hasKeyActivity = true;
  if (isIdleDimmed.value) {
    isIdleDimmed.value = false;
  }

  const effectiveSound: SoundMode = isAntiClashingNow.value ? "topre" : soundMode.value;

  if (kind === "backspace") {
    if (combo.value > 0) {
      lastHitAt = now;
    }
    recordKeystroke(todayRecord.value, kind, category, combo.value, kpm.value);
    persistToday();
    scopeRef.value?.injectPulse(kind, false);
    audioEngine.play(kind, effectiveSound, volume.value, combo.value);
    return;
  }

  lastHitAt = now;
  combo.value += 1;

  recentTimestamps.push(now);
  const cutoff = now - KPM_WINDOW_MS;
  while (recentTimestamps.length > 0 && recentTimestamps[0] < cutoff) {
    recentTimestamps.shift();
  }
  kpm.value = Math.round((recentTimestamps.length * 60000) / KPM_WINDOW_MS);

  recordKeystroke(todayRecord.value, kind, category, combo.value, kpm.value);
  if (mediaInfo.value.isPlaying && mediaInfo.value.title) {
    recordTrackKeystroke(
      todayRecord.value,
      mediaInfo.value.title,
      mediaInfo.value.artist,
      kind,
      combo.value,
      kpm.value
    );
  }
  persistToday();

  const isMilestone = combo.value > 0 && combo.value % 50 === 0;
  if (isMilestone) {
    showOledBanner(`连击达成 · ×${combo.value}`, 1500);
  }

  bump.value = true;
  if (bumpTimer !== null) window.clearTimeout(bumpTimer);
  bumpTimer = window.setTimeout(() => {
    bump.value = false;
  }, 60);

  scopeRef.value?.injectPulse(kind, isMilestone);
  audioEngine.play(kind, effectiveSound, volume.value, combo.value);
  if (effectiveSound === "synth" && kind === "enter") {
    currentChord.value = audioEngine.getCurrentChordName();
  }
}

function tickFrame() {
  const now = performance.now();
  if (combo.value > 0 && lastHitAt > 0) {
    const elapsed = now - lastHitAt;
    if (elapsed >= COMBO_WINDOW_MS) {
      combo.value = 0;
      decayProgress.value = 0;
    } else {
      decayProgress.value = Math.max(0, ((COMBO_WINDOW_MS - elapsed) / COMBO_WINDOW_MS) * 100);
    }
  } else if (kpm.value > 0) {
    const cutoff = now - KPM_WINDOW_MS;
    while (recentTimestamps.length > 0 && recentTimestamps[0] < cutoff) {
      recentTimestamps.shift();
    }
    kpm.value = Math.round((recentTimestamps.length * 60000) / KPM_WINDOW_MS);
  }
  rafId = requestAnimationFrame(tickFrame);
}

function cycleSoundMode() {
  const next = SOUND_ORDER[(SOUND_ORDER.indexOf(soundMode.value) + 1) % SOUND_ORDER.length];
  soundMode.value = next;
  if (next !== "mute") {
    lastActiveSound.value = next;
    if (volume.value === 0) volume.value = 0.45;
    const playMode: SoundMode =
      smartAntiClash.value && next === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
        ? "topre"
        : next;
    const previewKind: KeyKind =
      playMode === "tap" || playMode === "zen" || playMode === "synth" ? "enter" : "char";
    audioEngine.play(previewKind, playMode, volume.value, Math.max(1, combo.value));
    if (playMode === "synth") {
      currentChord.value = audioEngine.getCurrentChordName();
    }
  }
  flashSoundToast(
    smartAntiClash.value && next === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
      ? "爵士(放歌自动避让)"
      : SOUND_META[next].full
  );
  persistPrefs();
}

function toggleMuteShortcut() {
  if (soundMode.value === "mute") {
    soundMode.value = lastActiveSound.value;
    if (volume.value === 0) volume.value = 0.45;
    audioEngine.play("char", soundMode.value, volume.value, Math.max(1, combo.value));
  } else {
    lastActiveSound.value = soundMode.value;
    soundMode.value = "mute";
  }
  persistPrefs();
  flashVolumeHud();
}

async function toggleClickThrough() {
  await invoke("set_click_through", { enabled: !clickThrough.value });
}

async function openContextMenu() {
  await invoke("show_context_menu", { compact: compactMode.value });
}

async function handleCloseButton(ev: MouseEvent) {
  if (ev.shiftKey) {
    await invoke("quit_app");
  } else {
    await invoke("hide_to_tray");
  }
}

function onLocalKeydown(ev: KeyboardEvent) {
  if (ev.key === "Escape" && showStats.value) {
    void toggleStatsDrawer();
  } else if (ev.ctrlKey && ev.key.toLowerCase() === "q") {
    ev.preventDefault();
    void invoke("quit_app");
  }
}

function onMouseEnterRoot() {
  isHovered.value = true;
  isIdleDimmed.value = false;
}

function onMouseLeaveRoot() {
  isHovered.value = false;
  lastActivityWallMs = Math.max(lastActivityWallMs, Date.now() - IDLE_DIM_MS + 4000);
}

onMounted(async () => {
  rafId = requestAnimationFrame(tickFrame);
  window.addEventListener("keydown", onLocalKeydown);
  window.addEventListener("resize", onWindowResize);
  startOnboardingIfNeeded();

  await syncHudWindowSize(true);

  // 100ms 基于 SMTC LastUpdatedTime 精确还原实时播放进度，同步歌词紧贴人声
  lyricTickerId = window.setInterval(() => {
    if (mediaInfo.value.isPlaying && mediaInfo.value.hasSession) {
      mediaDisplayPos.value = computeLiveMediaPosSecs(mediaInfo.value);
    }
  }, 100);

  // 1 秒心流、磁带倒计时、神曲陪伴时长与空闲淡隐判定
  flowTimerId = window.setInterval(() => {
    const idleMs = Date.now() - lastActivityWallMs;

    if (focusTapeRunning.value) {
      if (focusTapeRemaining.value > 1) {
        focusTapeRemaining.value -= 1;
      } else {
        focusTapeRunning.value = false;
        focusTapeRemaining.value = focusTapeMins.value * 60;
        showOledBanner(`磁带 ${focusTapeMins.value}m 完成 · 歇一会`, 5000);
        audioEngine.playGoalReached(Math.max(0.45, volume.value));
      }
    }

    if (
      autoDim.value &&
      !isHovered.value &&
      !showStats.value &&
      combo.value === 0 &&
      !spectrumActive.value &&
      !focusTapeRunning.value
    ) {
      if (idleMs >= IDLE_DIM_MS) {
        isIdleDimmed.value = true;
      }
    }

    if (!hasKeyActivity) return;

    if (idleMs <= FLOW_IDLE_BREAK_MS) {
      sessionFlowSecs.value += 1;
      if (mediaInfo.value.isPlaying && mediaInfo.value.title) {
        recordTrackSecond(todayRecord.value, mediaInfo.value.title, mediaInfo.value.artist);
      }

      if (sessionFlowSecs.value >= FLOW_WARMUP_SECS) {
        ensureTodayBucket();
        todayRecord.value.flowSeconds += 1;
        if (mediaInfo.value.isPlaying || spectrumActive.value || ambienceMode.value !== "off") {
          todayRecord.value.musicFlowSeconds += 1;
        }

        if (
          todayRecord.value.flowSeconds >= flowGoalMins.value * 60 &&
          flowGoalMins.value > celebratedGoalMins
        ) {
          celebratedGoalMins = flowGoalMins.value;
          try {
            localStorage.setItem(`keycombo:goalDone:${currentDayKey}`, String(celebratedGoalMins));
          } catch {
            // ignore
          }
          showOledBanner(`目标达成 · ${flowGoalMins.value}m 心流`, 3600);
          if (soundMode.value !== "mute") {
            audioEngine.playGoalReached(volume.value);
          }
          persistToday();
        } else if (sessionFlowSecs.value % 15 === 0) {
          persistToday();
        }
      }

      if (sessionFlowSecs.value >= REST_REMIND_SECS && !restRemindedThisSession) {
        restRemindedThisSession = true;
        showOledBanner("已专注 45m · 歇一会", 6000);
      }
    } else if (sessionFlowSecs.value > 0) {
      persistToday();
      sessionFlowSecs.value = 0;
      restRemindedThisSession = false;
    }
  }, 1000);

  try {
    const status = await invoke<InteractionStatusPayload>("get_interaction_status");
    clickThrough.value = status.clickThrough;
    altOverride.value = status.altOverride;
    codeOnly.value = status.codeOnly;
    autostart.value = status.autostart;
  } catch {
    // ignore
  }

  try {
    applyMediaUpdate(await invoke<MediaInfo>("get_media_info"));
  } catch {
    // ignore
  }

  unlisteners.push(
    await listen<KeyPulsePayload>("key-pulse", (ev) => {
      onKeyPulse(ev.payload.kind, ev.payload.category ?? "other");
    })
  );
  unlisteners.push(
    await listen<MediaInfo>("media-info", (ev) => {
      applyMediaUpdate(ev.payload);
    })
  );
  unlisteners.push(
    await listen<AudioSpectrumPayload>("audio-spectrum", (ev) => {
      spectrumActive.value = ev.payload.active;
      scopeRef.value?.setSpectrum(ev.payload.bands, ev.payload.active);
    })
  );
  unlisteners.push(
    await listen<InteractionStatusPayload>("interaction-status", (ev) => {
      clickThrough.value = ev.payload.clickThrough;
      altOverride.value = ev.payload.altOverride;
      codeOnly.value = ev.payload.codeOnly;
      autostart.value = ev.payload.autostart;
    })
  );
  unlisteners.push(
    await listen("ctx-toggle-stats", () => {
      void toggleStatsDrawer();
    })
  );
  unlisteners.push(
    await listen("ctx-toggle-compact", () => {
      void toggleCompactMode();
    })
  );
  unlisteners.push(
    await listen("ctx-cycle-sound", () => {
      cycleSoundMode();
    })
  );
  unlisteners.push(
    await listen("toggle-mute", () => {
      toggleMuteShortcut();
    })
  );
  unlisteners.push(
    await listen<string>("action-toast", (ev) => {
      isIdleDimmed.value = false;
      lastActivityWallMs = Date.now();
      snapPulse.value = true;
      if (snapTimer !== null) window.clearTimeout(snapTimer);
      snapTimer = window.setTimeout(() => {
        snapPulse.value = false;
      }, 360);
      soundToastText.value = ev.payload;
      if (soundToastTimer !== null) window.clearTimeout(soundToastTimer);
      soundToastTimer = window.setTimeout(() => {
        soundToastText.value = null;
      }, 2200);
    })
  );
  unlisteners.push(
    await listen<string[]>("snapped-edges", () => {
      snapPulse.value = true;
      if (snapTimer !== null) window.clearTimeout(snapTimer);
      snapTimer = window.setTimeout(() => {
        snapPulse.value = false;
      }, 240);
    })
  );
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onLocalKeydown);
  window.removeEventListener("resize", onWindowResize);
  cancelAnimationFrame(rafId);
  audioEngine.stopAmbienceNodes();
  if (lyricsAbort) lyricsAbort.abort();
  if (flowTimerId !== null) window.clearInterval(flowTimerId);
  if (lyricTickerId !== null) window.clearInterval(lyricTickerId);
  if (onboardTimerId !== null) window.clearInterval(onboardTimerId);
  if (bumpTimer !== null) window.clearTimeout(bumpTimer);
  if (milestoneTimer !== null) window.clearTimeout(milestoneTimer);
  if (soundToastTimer !== null) window.clearTimeout(soundToastTimer);
  if (volTimer !== null) window.clearTimeout(volTimer);
  if (snapTimer !== null) window.clearTimeout(snapTimer);
  if (resizeSyncTimer !== null) window.clearTimeout(resizeSyncTimer);
  for (const un of unlisteners) un();
});

function vuCellClass(index: number): string {
  if (index >= vuLitCount.value) {
    return isLight.value ? "bg-black/[0.10]" : "bg-white/[0.10]";
  }
  if (index >= 6) return "bg-rose-500";
  if (index >= 4) return isLight.value ? "bg-[#ff5500]" : "bg-amber-400";
  return isLight.value ? "bg-zinc-800" : "bg-emerald-400";
}
</script>

<template>
  <!-- 任意区域滚轮调节敲键音量 + 右键原生菜单 + 空闲 15s 自动淡隐 -->
  <div
    class="group h-full w-full p-[5px] select-none transition-opacity"
    :class="effectiveDimmed ? 'opacity-45 duration-500' : 'opacity-100 duration-100'"
    @mouseenter="onMouseEnterRoot"
    @mouseleave="onMouseLeaveRoot"
    @wheel.prevent="onWheelVolume"
    @contextmenu.prevent="openContextMenu"
  >
    <!-- 单一雕塑感一体化机身（曜石黑 / 暖白陶双材质统一视觉语言） -->
    <div
      data-tauri-drag-region
      class="relative flex h-full w-full cursor-grab flex-col overflow-hidden transition-all duration-200 active:cursor-grabbing"
      :class="[
        compactMode ? 'rounded-[14px]' : 'rounded-[16px]',
        isLight ? 'surface-field' : 'surface-obsidian',
        altOverride
          ? 'ring-2 ring-amber-400/90'
          : snapPulse
            ? isLight
              ? 'ring-1 ring-black/35'
              : 'ring-1 ring-white/55'
            : '',
      ]"
    >
      <!-- 1. 进化版双行 Apple Music 灵动歌词胶囊（324×52：微型封面 + 双行智能滚动歌词/频谱 + 连击 + 悬停切歌） -->
      <div
        v-if="compactMode"
        data-tauri-drag-region
        class="group/mini relative flex h-full w-full items-center gap-2.5 px-2.5"
        title="双击展开标准仪表 · 悬停可切歌 · 滚轮调敲键音量"
        @dblclick.stop="toggleCompactMode"
      >
        <!-- 左侧：放歌时显示真实微型圆角专辑封面；无歌时显示连击数 -->
        <div
          v-if="mediaInfo.coverDataUrl && (mediaInfo.isPlaying || spectrumActive)"
          data-tauri-drag-region
          class="h-[28px] w-[28px] shrink-0 overflow-hidden rounded-[7px] border"
          :class="isLight ? 'border-black/[0.10]' : 'border-white/[0.12]'"
        >
          <img :src="mediaInfo.coverDataUrl" alt="" class="h-full w-full object-cover" />
        </div>
        <div
          v-else
          data-tauri-drag-region
          class="flex shrink-0 items-baseline gap-0.5 transition-transform duration-75"
          :class="bump ? '-translate-y-[1px]' : 'translate-y-0'"
        >
          <span class="font-tech text-[10px] font-semibold" :style="{ color: accent.hex }">×</span>
          <span
            class="font-num text-[17px] leading-none font-bold"
            :class="isLight ? 'text-zinc-900' : 'text-white'"
          >
            {{ combo }}
          </span>
        </div>

        <!-- 中间：优先反馈提示 -> 双行智能滚动歌词（主句+译文/下句预告，间奏自动切呼吸态）-> 迷你频谱 -->
        <div data-tauri-drag-region class="relative flex h-[32px] min-w-0 flex-1 flex-col justify-center">
          <span
            v-if="soundToastText"
            data-tauri-drag-region
            class="truncate text-[10.5px] leading-none font-semibold"
            :style="{ color: panelAccent.hex }"
          >
            {{ soundToastText }}
          </span>

          <template v-else-if="hasLiveLyricsView">
            <!-- 前奏 / 长间奏呼吸态：展示歌名 + 呼吸点 + 下句预告 -->
            <template v-if="lyricSnap.isInterlude">
              <div data-tauri-drag-region class="flex items-center gap-1.5">
                <span class="flex shrink-0 items-center gap-[2.5px]" :style="{ color: panelAccent.hex }">
                  <span class="lyric-dot h-[3.5px] w-[3.5px] rounded-full bg-current" />
                  <span class="lyric-dot lyric-dot-2 h-[3.5px] w-[3.5px] rounded-full bg-current" />
                  <span class="lyric-dot lyric-dot-3 h-[3.5px] w-[3.5px] rounded-full bg-current" />
                </span>
                <span
                  data-tauri-drag-region
                  class="truncate text-[11px] leading-[1.2] font-semibold"
                  :class="isLight ? 'text-zinc-800' : 'text-zinc-100'"
                >
                  {{ nowPlayingLine }}
                </span>
              </div>
              <div
                v-if="lyricSnap.next"
                data-tauri-drag-region
                class="mt-[1px] truncate text-[9.5px] leading-tight text-zinc-500"
              >
                {{ lyricSnap.next }}
              </div>
            </template>

            <!-- 演唱中：主句上滑平滑滚动 + 副行双语译文或下一句预告 -->
            <template v-else>
              <div
                data-tauri-drag-region
                class="text-[11.5px] leading-[1.2] font-semibold"
                :class="isLight ? 'text-zinc-900' : 'text-zinc-50'"
              >
                <LyricLineView :text="lyricSnap.current" :line-duration="lyricSnap.lineDuration" />
              </div>
              <div
                v-if="lyricSnap.subText || lyricSnap.next"
                data-tauri-drag-region
                class="mt-[1px] truncate text-[9.5px] leading-tight"
                :class="isLight ? 'text-zinc-500' : 'text-zinc-400/80'"
              >
                {{ lyricSnap.subText || lyricSnap.next }}
              </div>
            </template>
          </template>

          <div v-else data-tauri-drag-region class="h-[22px] w-full">
            <PulseScope
              ref="scopeRef"
              :accent-hex="accent.hex"
              :active="combo > 0"
              :light="isLight"
              :viz-mode="vizMode"
            />
          </div>

          <!-- 悬停迷你胶囊直接浮现三键切歌（无需展开！） -->
          <div
            v-if="mediaInfo.hasSession"
            class="absolute inset-0 z-10 flex items-center justify-center gap-2 rounded-[7px] opacity-0 transition-opacity duration-150 group-hover/mini:opacity-100"
            :class="isLight ? 'bg-[#efede7]/92' : 'bg-[#12141a]/92'"
            @dblclick.stop
          >
            <button
              type="button"
              class="tactile-btn flex h-6 w-6 items-center justify-center rounded-full"
              :class="isLight ? 'text-zinc-800 hover:bg-black/10' : 'text-zinc-200 hover:bg-white/15'"
              title="上一首"
              @click.stop="handleMediaPrev"
            >
              <SkipBack class="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              class="tactile-btn flex h-6 w-6 items-center justify-center rounded-full"
              :class="isLight ? 'bg-zinc-900 text-white' : 'bg-white text-zinc-950'"
              :title="mediaInfo.isPlaying ? '暂停' : '播放'"
              @click.stop="handleMediaPlayPause"
            >
              <Pause v-if="mediaInfo.isPlaying" class="h-3.5 w-3.5" />
              <Play v-else class="h-3.5 w-3.5 translate-x-[0.5px]" />
            </button>
            <button
              type="button"
              class="tactile-btn flex h-6 w-6 items-center justify-center rounded-full"
              :class="isLight ? 'text-zinc-800 hover:bg-black/10' : 'text-zinc-200 hover:bg-white/15'"
              title="下一首"
              @click.stop="handleMediaNext"
            >
              <SkipForward class="h-3.5 w-3.5" />
            </button>
          </div>
        </div>

        <!-- 右侧：封面模式下补一个精巧连击数；滚轮时显示敲键音量 -->
        <span
          v-if="volumeHudVisible"
          class="font-tech shrink-0 text-[9.5px] font-semibold"
          :style="{ color: panelAccent.hex }"
        >
          {{ soundMode === "mute" ? "静音" : `${Math.round(volume * 100)}%` }}
        </span>
        <span
          v-else-if="mediaInfo.coverDataUrl && (mediaInfo.isPlaying || spectrumActive)"
          data-tauri-drag-region
          class="font-num shrink-0 text-[12px] leading-none font-bold"
          :style="{ color: combo > 0 ? accent.hex : undefined }"
          :class="combo > 0 ? '' : 'text-zinc-500'"
        >
          ×{{ combo }}
        </span>

        <button
          type="button"
          class="flex h-4 w-4 shrink-0 items-center justify-center rounded-full opacity-0 transition-opacity duration-150 group-hover:opacity-100"
          :class="
            isLight
              ? 'bg-black/[0.08] text-zinc-600 hover:bg-black/[0.15] hover:text-zinc-900'
              : 'bg-white/[0.10] text-zinc-400 hover:bg-white/[0.18] hover:text-white'
          "
          title="隐藏到托盘（Shift+点击退出）"
          @click.stop="handleCloseButton"
          @dblclick.stop
        >
          <X class="h-2.5 w-2.5" />
        </button>

        <div
          class="pointer-events-none absolute right-2.5 bottom-0 left-2.5 h-[2px] overflow-hidden rounded-full"
          :class="isLight ? 'bg-black/[0.08]' : 'bg-white/[0.08]'"
        >
          <div
            class="h-full rounded-full"
            :style="{
              width: `${bottomRailPct}%`,
              backgroundColor: volumeHudVisible ? panelAccent.hex : accent.hex,
            }"
          />
        </div>
      </div>

      <!-- 2. 标准音乐节律台（388×98 -> 86px 主行）+ 一体化 4-Tab 抽屉（388×356） -->
      <template v-else>
        <div
          data-tauri-drag-region
          class="relative flex h-[86px] shrink-0 items-stretch gap-3 px-3.5 pt-2.5 pb-3"
          title="双击折叠为灵动音乐胶囊 · 滚轮调敲键音量 · 右键打开菜单"
          @dblclick.stop="toggleCompactMode"
        >
          <!-- 左区：大号连击主指标 + 8 格速率电平 + KPM / 专注磁带倒计时 -->
          <div data-tauri-drag-region class="flex w-[76px] shrink-0 flex-col justify-between">
            <div
              data-tauri-drag-region
              class="flex items-baseline gap-0.5 transition-transform duration-75"
              :class="bump ? '-translate-y-[1.5px]' : 'translate-y-0'"
            >
              <span
                class="font-tech text-[12px] leading-none font-semibold"
                :style="{ color: accent.hex }"
              >
                ×
              </span>
              <span
                class="font-num text-[32px] leading-[0.88] font-bold tracking-[-0.03em] transition-colors duration-150"
                :class="
                  isLight
                    ? combo > 0
                      ? 'text-zinc-950'
                      : 'text-zinc-800'
                    : combo > 0
                      ? 'text-white'
                      : 'text-zinc-100'
                "
              >
                {{ combo }}
              </span>
            </div>

            <div data-tauri-drag-region class="space-y-[4px]">
              <div data-tauri-drag-region class="flex items-center gap-[2.5px]">
                <span
                  v-for="i in 8"
                  :key="i"
                  class="h-[3px] flex-1 rounded-full transition-colors duration-75"
                  :class="vuCellClass(i - 1)"
                />
              </div>
              <div
                data-tauri-drag-region
                class="font-tech flex items-center gap-1 text-[10px] leading-none"
                :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
              >
                <template v-if="focusTapeRunning && kpm === 0">
                  <span class="h-1.5 w-1.5 rounded-full bg-rose-500" />
                  <b class="font-semibold text-rose-500">{{ formatClock(focusTapeRemaining) }}</b>
                </template>
                <template v-else>
                  <b class="font-semibold" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
                    {{ kpm }}
                  </b>
                  <span class="text-[9px]">KPM</span>
                </template>
              </div>
            </div>
          </div>

          <!-- 中区：3 形态真音频频谱凹槽 + 悬停盲操切歌 + 同步歌词/歌名栏 -->
          <div data-tauri-drag-region class="flex min-w-0 flex-1 flex-col justify-between">
            <div
              data-tauri-drag-region
              class="group/scope relative h-[40px] w-full overflow-hidden rounded-[9px] px-1.5"
              :class="isLight ? 'scope-well-field' : 'scope-well-obsidian'"
            >
              <PulseScope
                ref="scopeRef"
                :accent-hex="accent.hex"
                :active="combo > 0"
                :light="isLight"
                :viz-mode="vizMode"
              />

              <div
                v-if="transientOverlay"
                class="pointer-events-none absolute top-1 left-1.5 rounded-[5px] px-1.5 py-[2px] text-[9.5px] leading-none font-medium"
                :class="isLight ? 'bg-zinc-900/88 text-white' : 'bg-white/14 text-zinc-50'"
              >
                {{ transientOverlay }}
              </div>

              <!-- 悬停频谱槽浮现三键盲操切歌 -->
              <div
                v-if="mediaInfo.hasSession"
                class="absolute inset-0 z-10 flex items-center justify-center gap-1.5 opacity-0 transition-opacity duration-150 group-hover/scope:opacity-100"
                :class="isLight ? 'bg-[#efede7]/78' : 'bg-[#0e1015]/75'"
                @dblclick.stop
              >
                <button
                  type="button"
                  class="tactile-btn flex h-6 w-6 items-center justify-center rounded-full"
                  :class="
                    isLight
                      ? 'text-zinc-800 hover:bg-black/[0.08]'
                      : 'text-zinc-200 hover:bg-white/[0.14]'
                  "
                  title="上一首"
                  @click.stop="handleMediaPrev"
                >
                  <SkipBack class="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  class="tactile-btn flex h-7 w-7 items-center justify-center rounded-full"
                  :class="
                    isLight
                      ? 'bg-zinc-900 text-white hover:bg-zinc-800'
                      : 'bg-white text-zinc-950 hover:bg-zinc-200'
                  "
                  :title="mediaInfo.isPlaying ? '暂停播放' : '继续播放'"
                  @click.stop="handleMediaPlayPause"
                >
                  <Pause v-if="mediaInfo.isPlaying" class="h-3.5 w-3.5" />
                  <Play v-else class="h-3.5 w-3.5 translate-x-[0.5px]" />
                </button>
                <button
                  type="button"
                  class="tactile-btn flex h-6 w-6 items-center justify-center rounded-full"
                  :class="
                    isLight
                      ? 'text-zinc-800 hover:bg-black/[0.08]'
                      : 'text-zinc-200 hover:bg-white/[0.14]'
                  "
                  title="下一首"
                  @click.stop="handleMediaNext"
                >
                  <SkipForward class="h-3.5 w-3.5" />
                </button>
              </div>

              <!-- 悬停浮现关闭微钮 -->
              <button
                type="button"
                class="absolute top-1 right-1 z-20 flex h-[17px] w-[17px] items-center justify-center rounded-full opacity-0 transition-all duration-150 group-hover:opacity-100"
                :class="
                  isLight
                    ? 'bg-black/[0.08] text-zinc-600 hover:bg-black/[0.16] hover:text-zinc-950'
                    : 'bg-white/[0.10] text-zinc-400 hover:bg-white/[0.20] hover:text-white'
                "
                title="隐藏到托盘（Shift+点击彻底退出）"
                @click.stop="handleCloseButton"
                @dblclick.stop
              >
                <X class="h-2.5 w-2.5" />
              </button>
            </div>

            <!-- 底部信息栏：同步歌词 / 真实封面+歌名 / 氛围 / 心流 + 右侧数据入口 -->
            <div class="flex h-[18px] items-center justify-between gap-1.5 text-[10px] leading-none">
              <span v-if="altOverride" class="truncate font-medium text-amber-500">
                ALT 接管 · 可拖动
              </span>
              <span v-else-if="clickThrough" class="truncate font-medium text-amber-500/90">
                长按 ALT 临时操控
              </span>
              <span
                v-else-if="onboardingHint"
                class="truncate"
                :class="isLight ? 'text-zinc-600' : 'text-zinc-300'"
              >
                {{ onboardingHint }}
              </span>
              <button
                v-else-if="nowPlayingLine"
                type="button"
                class="flex min-w-0 flex-1 items-center gap-1.5 text-left transition-colors"
                :class="
                  mediaInfo.isPlaying
                    ? isLight
                      ? 'text-zinc-800 hover:text-zinc-950'
                      : 'text-zinc-100 hover:text-white'
                    : 'text-zinc-500 hover:text-zinc-300'
                "
                :title="`${mediaInfo.sourceApp ? `[${mediaInfo.sourceApp}] ` : ''}${nowPlayingLine}${lyricSnap.current ? '\n' + lyricSnap.current : ''}（点击播放/暂停 · 双击折叠看双行歌词）`"
                @click.stop="handleMediaPlayPause"
                @dblclick.stop
              >
                <img
                  v-if="mediaInfo.coverDataUrl"
                  :src="mediaInfo.coverDataUrl"
                  alt=""
                  class="h-[13px] w-[13px] shrink-0 rounded-[3px] object-cover"
                />
                <Music2
                  v-else
                  class="h-2.5 w-2.5 shrink-0"
                  :style="{ color: mediaInfo.isPlaying ? panelAccent.hex : undefined }"
                  :class="mediaInfo.isPlaying ? '' : 'opacity-60'"
                />
                <!-- 标准态演唱中启用智能平滑滚动 + 切句上滑；间奏时自动切回歌名+呼吸点 -->
                <div
                  v-if="hasLiveLyricsView && !lyricSnap.isInterlude && lyricSnap.current"
                  class="min-w-0 flex-1 text-[10px] leading-tight font-medium"
                >
                  <LyricLineView :text="lyricSnap.current" :line-duration="lyricSnap.lineDuration" />
                </div>
                <span v-else class="flex min-w-0 flex-1 items-center gap-1.5">
                  <span class="truncate text-[9.5px] font-medium">{{ nowPlayingLine }}</span>
                  <span
                    v-if="hasLiveLyricsView && lyricSnap.isInterlude"
                    class="flex shrink-0 items-center gap-[2px]"
                    :style="{ color: panelAccent.hex }"
                  >
                    <span class="lyric-dot h-[3px] w-[3px] rounded-full bg-current" />
                    <span class="lyric-dot lyric-dot-2 h-[3px] w-[3px] rounded-full bg-current" />
                    <span class="lyric-dot lyric-dot-3 h-[3px] w-[3px] rounded-full bg-current" />
                  </span>
                </span>
              </button>
              <span
                v-else
                data-tauri-drag-region
                class="flex min-w-0 items-center gap-1.5 truncate"
                :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
              >
                <span
                  v-if="ambienceMode !== 'off'"
                  class="font-medium"
                  :style="{ color: panelAccent.hex }"
                >
                  {{ AMBIENCE_LABELS[ambienceMode] }}
                </span>
                <span
                  v-else-if="soundMode === 'synth'"
                  class="font-tech font-medium"
                  :style="{ color: panelAccent.hex }"
                >
                  {{ currentChord }}
                </span>
                <span
                  v-else-if="sessionFlowSecs >= FLOW_WARMUP_SECS"
                  class="font-tech font-semibold"
                  :style="{ color: panelAccent.hex }"
                >
                  心流 {{ formatFlowDuration(sessionFlowSecs) }}
                </span>
                <span
                  v-else
                  class="text-[9.5px]"
                  :class="isLight ? 'text-zinc-400' : 'text-zinc-500'"
                >
                  就绪
                </span>
                <span
                  v-if="codeOnly"
                  class="font-tech rounded px-1 py-[1px] text-[8.5px] font-semibold"
                  :class="
                    isLight
                      ? 'bg-emerald-500/12 text-emerald-700'
                      : 'bg-emerald-500/15 text-emerald-300'
                  "
                >
                  IDE
                </span>
              </span>

              <button
                type="button"
                class="font-tech shrink-0 rounded-[5px] px-1.5 py-[2px] text-[10px] transition-colors"
                :class="
                  isLight
                    ? 'text-zinc-600 hover:bg-black/[0.06] hover:text-zinc-950'
                    : 'text-zinc-400 hover:bg-white/[0.09] hover:text-zinc-100'
                "
                title="展开 / 收起音乐与数据抽屉"
                @click.stop="toggleStatsDrawer"
                @dblclick.stop
              >
                <b class="font-semibold" :class="isLight ? 'text-zinc-900' : 'text-zinc-100'">
                  {{ todayRecord.best }}
                </b>
                <span class="mx-0.5 opacity-40">/</span>
                <span>{{ formatShortCount(todayRecord.total) }}</span>
              </button>
            </div>
          </div>

          <!-- 右区：精简 3 控键区 -->
          <div class="flex w-[76px] shrink-0 flex-col justify-between" @dblclick.stop>
            <button
              type="button"
              class="tactile-btn flex h-[30px] w-full items-center justify-center gap-1.5 rounded-[9px] border text-[11px] font-semibold"
              :style="
                soundMode !== 'mute' && dynamicHex
                  ? {
                      backgroundColor: isLight ? dynamicHex : `${dynamicHex}28`,
                      borderColor: isLight ? dynamicHex : `${dynamicHex}55`,
                      color: isLight ? '#ffffff' : dynamicHex,
                    }
                  : undefined
              "
              :class="
                soundMode === 'mute'
                  ? isLight
                    ? 'border-black/[0.09] bg-black/[0.045] text-zinc-500 hover:bg-black/[0.08]'
                    : 'border-white/[0.08] bg-white/[0.04] text-zinc-400 hover:bg-white/[0.08]'
                  : dynamicHex
                    ? ''
                    : isLight
                      ? 'border-[#ff5500]/30 bg-[#ff5500] text-white shadow-xs hover:bg-[#f04f00]'
                      : 'border-emerald-400/25 bg-emerald-500/16 text-emerald-300 hover:bg-emerald-500/24'
              "
              :title="`当前敲键音色：${SOUND_META[soundMode].full}（点击切换 / 滚轮调敲键音量 ${Math.round(volume * 100)}%）`"
              @click.stop="cycleSoundMode"
            >
              <VolumeX v-if="soundMode === 'mute'" class="h-3.5 w-3.5 shrink-0 opacity-75" />
              <Volume2 v-else class="h-3.5 w-3.5 shrink-0" />
              <span class="leading-none">{{ soundLabel }}</span>
            </button>

            <div class="grid grid-cols-2 gap-1.5">
              <button
                type="button"
                class="tactile-btn flex h-[28px] items-center justify-center rounded-[8px] border"
                :style="
                  showStats && dynamicHex
                    ? {
                        backgroundColor: isLight ? dynamicHex : `${dynamicHex}28`,
                        borderColor: dynamicHex,
                        color: isLight ? '#ffffff' : dynamicHex,
                      }
                    : undefined
                "
                :class="
                  showStats
                    ? dynamicHex
                      ? ''
                      : isLight
                        ? 'border-zinc-900 bg-zinc-900 text-white'
                        : 'border-emerald-400/40 bg-emerald-500/20 text-emerald-300'
                    : isLight
                      ? 'border-black/[0.09] bg-white/85 text-zinc-700 hover:bg-white'
                      : 'border-white/[0.09] bg-white/[0.06] text-zinc-300 hover:bg-white/[0.11] hover:text-white'
                "
                title="音乐控台 · 节律 · 专注 · 设置"
                @click.stop="toggleStatsDrawer"
              >
                <BarChart3 class="h-3.5 w-3.5" />
              </button>

              <button
                type="button"
                class="tactile-btn flex h-[28px] items-center justify-center rounded-[8px] border"
                :class="
                  clickThrough
                    ? 'border-amber-500/60 bg-amber-500 text-zinc-950'
                    : isLight
                      ? 'border-black/[0.09] bg-white/85 text-zinc-700 hover:bg-white'
                      : 'border-white/[0.09] bg-white/[0.06] text-zinc-300 hover:bg-white/[0.11] hover:text-white'
                "
                :title="
                  clickThrough
                    ? '穿透已锁定：长按 Alt 临时操作，点击或按 Ctrl+Alt+L 解锁'
                    : '锁定鼠标穿透（锁定后长按 Alt 临时操控）'
                "
                @click.stop="toggleClickThrough"
              >
                <Lock v-if="clickThrough" class="h-3.5 w-3.5" />
                <Unlock v-else class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <!-- 底部贴边全宽衰减 / 敲键音量 / 歌曲播放进度细轨（支持动态封面色平滑过渡） -->
          <div
            class="pointer-events-none absolute right-3.5 bottom-[3px] left-3.5 h-[2.5px] overflow-hidden rounded-full"
            :class="isLight ? 'bg-black/[0.08]' : 'bg-white/[0.08]'"
          >
            <div
              class="h-full rounded-full transition-[width,background-color] duration-150"
              :style="{
                width: `${bottomRailPct}%`,
                backgroundColor: volumeHudVisible ? panelAccent.hex : accent.hex,
              }"
            />
          </div>
        </div>

        <!-- 一体化 4-Tab 音乐与数据抽屉 -->
        <StatsPanel
          v-if="showStats"
          :today="todayRecord"
          :week="weekStats"
          :theme="theme"
          :accent-hex="panelAccent.hex"
          :accent-bg="panelAccent.bg"
          :accent-text="panelAccent.cls"
          :auto-dim="autoDim"
          :code-only="codeOnly"
          :autostart="autostart"
          :flow-goal-mins="flowGoalMins"
          :media-info="mediaInfo"
          :media-display-pos="mediaDisplayPos"
          :has-synced-lyrics="lyricLines.length > 0"
          :lyric-snap="lyricSnap"
          :lyric-offset-secs="lyricOffsetSecs"
          :spectrum-active="spectrumActive"
          :ambience-mode="ambienceMode"
          :ambience-volume="ambienceVolume"
          :smart-anti-clash="smartAntiClash"
          :show-lyrics="showLyrics"
          :dynamic-color="dynamicColor"
          :viz-mode="vizMode"
          :focus-tape-mins="focusTapeMins"
          :focus-tape-running="focusTapeRunning"
          :focus-tape-remaining="focusTapeRemaining"
          :sound-mode="soundMode"
          :current-chord="currentChord"
          @close="toggleStatsDrawer"
          @reset-today="resetTodayData"
          @update:theme="updateTheme"
          @update:auto-dim="updateAutoDim"
          @update:code-only="updateCodeOnly"
          @update:autostart="updateAutostart"
          @update:ambience-mode="updateAmbienceMode"
          @update:ambience-volume="updateAmbienceVolume"
          @update:smart-anti-clash="updateSmartAntiClash"
          @update:show-lyrics="updateShowLyrics"
          @update:dynamic-color="updateDynamicColor"
          @update:viz-mode="updateVizMode"
          @nudge-lyric-offset="nudgeLyricOffset"
          @cycle-focus-tape-mins="cycleFocusTapeMins"
          @toggle-focus-tape="toggleFocusTape"
          @cycle-flow-goal="cycleFlowGoal"
          @select-jazz-mode="selectJazzMode"
          @media-prev="handleMediaPrev"
          @media-play-pause="handleMediaPlayPause"
          @media-next="handleMediaNext"
        />
      </template>
    </div>
  </div>
</template>
