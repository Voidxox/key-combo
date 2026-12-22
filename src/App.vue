<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import {
  BarChart3,
  Keyboard,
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
  isBuiltinSamplePreset,
  type AmbienceMode,
  type KeyKind,
  type SoundMode,
  type SoundPackSummary,
} from "./audio/synthEngine";
import PulseScope, { type VizMode } from "./components/PulseScope.vue";
import LyricStage from "./components/LyricStage.vue";
import GhostOverlay from "./components/GhostOverlay.vue";
import SignalLedStrip from "./components/SignalLedStrip.vue";
import StatsPanel, { type MediaInfo } from "./components/StatsPanel.vue";
import {
  formatSignalSourceName,
  formatSignalToast,
  getPlatformBrand,
  signalLedColor,
  signalRimShadow,
  type AgentSignalChannel,
  type AgentSignalsPayload,
  type SignalStatusPayload,
} from "./utils/agentSignal";
import {
  applyScenePreset,
  COMBO_TOLERANCE_MS,
  readSharedPrefs,
  SCENE_PRESETS,
  writeSharedPrefs,
  type ClickThroughOpacity,
  type ComboToleranceId,
  type PrefsChangedPayload,
  type RestRemindMins,
  type ScenePresetId,
} from "./utils/prefsBridge";
import {
  copyLyricQuoteText,
  exportLyricQuoteCard,
  type LyricQuoteLineInput,
  type LyricQuoteStyle,
} from "./utils/lyricQuoteCard";
import { extractAlbumAccent, getContrastInk, type AlbumAccent } from "./utils/albumPalette";
import {
  fetchLyricCandidates,
  getPlayerLyricOffset,
  getTrackLyricChoice,
  getTrackLyricOffset,
  isDedicatedMusicSource,
  pinTrackLyricCandidates,
  resolveLyricSnapshot,
  searchLyricCandidatesManual,
  setPlayerLyricOffset,
  setTrackLyricChoice,
  setTrackLyricOffset,
  type LyricCandidate,
  type LyricLookupStatus,
  type LyricMotionStyle,
  type LyricSubMode,
  type LyricSnapshot,
  importLocalLrcText,
} from "./utils/lyricsClient";
import {
  buildPastSixDaysSummaries,
  computePastLifetimeBase,
  createEmptyRecord,
  dateKeyForOffset,
  formatFlowDuration,
  formatShortCount,
  loadDailyRecord,
  mergeLifetimeSummary,
  mergeWeekSummaries,
  recordAgentTransition,
  recordAgentWorkingSecond,
  recordKeystroke,
  recordTrackKeystroke,
  recordTrackSecond,
  saveDailyRecord,
  type AppCategory,
  type DailyRecord,
  type DaySummary,
  type LifetimeSummary,
} from "./utils/statsStore";

interface KeyPulsePayload {
  kind: KeyKind;
  category: AppCategory;
  pan?: number;
}

interface KeyReleasePayload {
  kind: KeyKind;
  pan?: number;
}

interface InteractionStatusPayload {
  clickThrough: boolean;
  altOverride: boolean;
  codeOnly: boolean;
  autostart: boolean;
  fullscreenPaused: boolean;
  hotkeyMode: "ctrl_alt" | "ctrl_shift_alt" | "off";
  proximityDodge?: boolean;
  meetingAutoMute?: boolean;
  meetingAutoHide?: boolean;
  micMuted?: boolean;
  screenLocked?: boolean;
}

interface AudioSpectrumPayload {
  bands: number[];
  active: boolean;
}

interface MediaSessionSummary {
  appId: string;
  label: string;
  isPlaying: boolean;
}

type ChassisTheme = "obsidian" | "field";
type ThemePref = "auto" | ChassisTheme;

const STD_H = 98;
const COMPACT_H = 52;
const GHOST_H = 50;
const PANEL_H = 384;

const KPM_WINDOW_MS = 10000;
const WHEEL_HOVER_GUARD_MS = 250;
const IDLE_DIM_MS = 15000;
const FLOW_IDLE_BREAK_MS = 4 * 60 * 1000;
const FLOW_WARMUP_SECS = 60;
const FLOW_GOAL_OPTIONS = [30, 60, 90, 120] as const;
const TAPE_MIN_OPTIONS = [15, 25, 45, 60] as const;

const SOUND_ORDER: SoundMode[] = ["thock", "topre", "panda", "creamy", "zen", "synth", "pack", "mute"];
const SOUND_META: Record<SoundMode, { short: string; full: string }> = {
  thock: { short: "麻将", full: "LEOBOG Hi75 麻将轴" },
  topre: { short: "电容", full: "Topre PBT 静电容" },
  panda: { short: "熊猫", full: "Holy Panda 圣熊猫" },
  creamy: { short: "奶油", full: "Creamy 奶油轴" },
  zen: { short: "木鱼", full: "禅意木鱼 ZEN" },
  synth: { short: "爵士", full: "Lo-Fi 爵士和弦" },
  pack: { short: "采样", full: "自定义真实采样" },
  mute: { short: "静音", full: "已静音 MUTE" },
};

const AMBIENCE_LABELS: Record<AmbienceMode, string> = {
  off: "",
  rain: "细雨伴音",
  vinyl: "黑胶底噪",
  lofi: "Lo-Fi 72BPM",
};

const LYRIC_STYLE_ORDER: LyricMotionStyle[] = ["karaoke", "spring", "kinetic", "hardware"];
const LYRIC_STYLE_META: Record<LyricMotionStyle, { short: string; full: string }> = {
  karaoke: { short: "扫光", full: "流体扫光" },
  spring: { short: "滚轮", full: "弹簧滚轮" },
  kinetic: { short: "波浪", full: "逐字波浪" },
  hardware: { short: "翻牌", full: "机械翻牌" },
};

function loadPreferences() {
  const todayKey = dateKeyForOffset(0).key;
  const rec = loadDailyRecord(todayKey);
  const shared = readSharedPrefs();
  let savedGoalDone = 0;
  try {
    const gd = Number(localStorage.getItem(`keycombo:goalDone:${todayKey}`));
    if (Number.isFinite(gd) && gd > 0) savedGoalDone = gd;
  } catch {
    // ignore
  }
  return {
    todayKey,
    rec,
    goalDoneMins: savedGoalDone,
    ...shared,
  };
}

const initial = loadPreferences();
const themePref = ref<ThemePref>(initial.theme);
const systemPrefersLight = ref(false);
const theme = computed<ChassisTheme>(() =>
  themePref.value === "auto" ? (systemPrefersLight.value ? "field" : "obsidian") : themePref.value
);
const lyricSyncVersion = ref(0);
const lyricSubMode = ref<LyricSubMode>(initial.lyricSubMode);
const lyricQuoteStyle = ref<LyricQuoteStyle>(initial.lyricQuoteStyle);
const clickThroughDim = ref(initial.clickThroughDim);
const clickThroughOpacity = ref<ClickThroughOpacity>(initial.clickThroughOpacity);
const proximityDodge = ref(true);
const cursorNearWidget = ref(false);
const ghostMode = ref(initial.ghostMode);
const comboTolerance = ref<ComboToleranceId>(initial.comboTolerance);
const restRemindMins = ref<RestRemindMins>(initial.restRemindMins);
const allowBrowserLyrics = ref(initial.allowBrowserLyrics);
const fatigueGuard = ref(initial.fatigueGuard);
const breathingAmbience = ref(initial.breathingAmbience);
const signalEnabled = ref(initial.signalEnabled);
const signalSound = ref(initial.signalSound);
const agentChannels = ref<AgentSignalChannel[]>([]);
const signalToastText = ref<string | null>(null);
let signalToastTimer: number | null = null;
const remindedAttentionKeys = new Set<string>();
const AGENT_ATTENTION_REMIND_MS = 90_000;
const AGENT_RELAY_FLOW_WINDOW_MS = 180_000;
const visibleAgentChannels = computed(() => (signalEnabled.value ? agentChannels.value : []));
const primaryAgentChannel = computed<AgentSignalChannel | null>(
  () => visibleAgentChannels.value[0] ?? null
);
const hasUrgentAgentSignal = computed(
  () =>
    signalEnabled.value &&
    agentChannels.value.some((ch) => ch.state !== "working")
);
const hasAgentStageTakeover = computed(
  () =>
    visibleAgentChannels.value.length > 0 &&
    (hasUrgentAgentSignal.value || !hasLiveLyricsView.value)
);
const chassisSignalColor = computed(() => {
  const ch = primaryAgentChannel.value;
  if (!ch) return "";
  return ch.state === "working" ? getPlatformBrand(ch.source).brandHex : signalLedColor(ch.state);
});
const chassisSignalStyle = computed(() => {
  const shadow = signalRimShadow(visibleAgentChannels.value, isLight.value);
  return shadow ? { boxShadow: shadow } : undefined;
});
const comboWindowMs = computed(() => COMBO_TOLERANCE_MS[comboTolerance.value]);
const hotkeyMode = ref<InteractionStatusPayload["hotkeyMode"]>("ctrl_alt");
const todayRecord = ref<DailyRecord>(initial.rec);
let pastSixDays: DaySummary[] = buildPastSixDaysSummaries();
let pastLifetimeBase: LifetimeSummary = computePastLifetimeBase(initial.todayKey);
const weekStats = ref<DaySummary[]>(mergeWeekSummaries(pastSixDays, initial.rec));
const lifetimeSummary = ref<LifetimeSummary>(mergeLifetimeSummary(pastLifetimeBase, initial.rec));
let currentDayKey = initial.todayKey;
function computeNextMidnightWallMs(): number {
  const next = new Date();
  next.setHours(24, 0, 0, 0);
  return next.getTime();
}
let nextMidnightWallMs = computeNextMidnightWallMs();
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
  playbackRateX100: 100,
  coverDataUrl: null,
});
const mediaDisplayPos = ref(0);
const albumAccent = ref<AlbumAccent | null>(null);
const lyricCandidates = ref<LyricCandidate[]>([]);
const lyricCandidateIdx = ref(0);
const lyricStatus = ref<"idle" | "loading" | LyricLookupStatus>("idle");
const playerOffsetSecs = ref(0);
const lyricOffsetSecs = ref(0);
const totalLyricOffsetSecs = computed(
  () => Math.round((playerOffsetSecs.value + lyricOffsetSecs.value) * 100) / 100
);
const activeLyricCandidate = computed<LyricCandidate | null>(
  () => lyricCandidates.value[lyricCandidateIdx.value] ?? null
);
const lyricLines = computed(() => activeLyricCandidate.value?.lines ?? []);
const activeLyricHasWordSync = computed(() => Boolean(activeLyricCandidate.value?.hasWordSync));
const activeLyricHasTranslation = computed(() => lyricLines.value.some((line) => line.subText));
const activeLyricHasRomaji = computed(() => lyricLines.value.some((line) => line.romaText));
const effectiveLyricSubMode = computed<LyricSubMode>(() => {
  if (lyricSubMode.value === "off") return "off";
  if (lyricSubMode.value === "trans") {
    if (activeLyricHasTranslation.value) return "trans";
    if (activeLyricHasRomaji.value) return "roma";
    return "off";
  }
  if (activeLyricHasRomaji.value) return "roma";
  if (activeLyricHasTranslation.value) return "trans";
  return "off";
});
const spectrumActive = ref(false);
const ambienceMode = ref<AmbienceMode>("off");
const ambienceVolume = ref(initial.ambienceVol);
const smartAntiClash = ref(initial.antiClash);
const showLyrics = ref(initial.showLyrics);
const lyricStyle = ref<LyricMotionStyle>(initial.lyricStyle);
const lyricMilestoneFlash = ref(false);
const dynamicColor = ref(initial.dynamicColor);
const vizMode = ref<VizMode>(initial.vizMode);
const focusTapeMins = ref<number>(initial.tapeMins);
const focusTapeRunning = ref(false);
const focusTapePaused = ref(false);
const focusTapeRemaining = ref<number>(initial.tapeMins * 60);
const focusTapeBreakOffer = ref(false);
const focusBreakRunning = ref(false);
const focusBreakRemaining = ref(5 * 60);
const chassisRef = ref<HTMLElement | null>(null);

let smoothBeatEnergy = 0;
let smoothVocalEnergy = 0;
let lastWrittenBeat = -1;
let lastWrittenVocal = -1;
const lastWrittenEq = [-1, -1, -1, -1, -1];
let lyricMilestoneTimer: number | null = null;

let lastReportedMediaKey = "";
let lastCoverKey = "";
let lastSourceApp = "";
let fallbackAnchorWallMs = Date.now();
/** 严格单调前向速率 PLL 状态（绝不倒流时间，杜绝歌词来回跳动） */
let pllLastPerf = performance.now();
let pllCurrentSecs = 0;
let pllTargetBaseSecs = 0;
let pllTargetPerfAnchor = performance.now();
let lyricsAbort: AbortController | null = null;

// 交互与偏好状态
const clickThrough = ref(false);
const altOverride = ref(false);
const codeOnly = ref(false);
const autostart = ref(false);
const micMuted = ref(false);
const screenLocked = ref(false);
let ambienceBeforeQuiet: AmbienceMode | null = null;
let tapeAutoPausedByLock = false;
const autoDim = ref(initial.autoDim);
const flowGoalMins = ref(initial.flowGoalMins);
const compactMode = ref(initial.compact);
const showStats = ref(false);
const isHovered = ref(false);
const isHudDragging = ref(false);
const isIdleDimmed = ref(false);
const volumeHudVisible = ref(false);
const snapPulse = ref(false);

// 全区域 0 死区 + 3px 阈值原生拖拽控制器（替代 Tauri 原生逐节点 data-tauri-drag-region，彻底消灭双击冲突与死区）
let pendingDragPointerId: number | null = null;
let pendingDragStartX = 0;
let pendingDragStartY = 0;
let dragInvokeInFlight = false;

function canStartHudDrag(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) return true;
  if (target.closest("button, a, input, textarea, select, [role='button'], [role='slider']")) {
    return false;
  }
  const noDrag = target.closest("[data-no-drag]");
  if (noDrag) {
    const dragAllow = target.closest("[data-drag-allow]");
    return Boolean(dragAllow && noDrag.contains(dragAllow));
  }
  return true;
}

function clearPendingDrag() {
  pendingDragPointerId = null;
  window.removeEventListener("pointermove", onGlobalPointerMove);
  window.removeEventListener("pointerup", onGlobalPointerEnd);
  window.removeEventListener("pointercancel", onGlobalPointerEnd);
  window.removeEventListener("blur", onGlobalPointerEnd);
}

function onRootPointerDown(e: PointerEvent) {
  if (e.button !== 0 || !e.isPrimary) return;
  if (!canStartHudDrag(e.target)) return;
  clearPendingDrag();
  pendingDragPointerId = e.pointerId;
  pendingDragStartX = e.clientX;
  pendingDragStartY = e.clientY;
  window.addEventListener("pointermove", onGlobalPointerMove, { passive: true });
  window.addEventListener("pointerup", onGlobalPointerEnd, { passive: true });
  window.addEventListener("pointercancel", onGlobalPointerEnd, { passive: true });
  window.addEventListener("blur", onGlobalPointerEnd, { passive: true });
}

function onGlobalPointerMove(e: PointerEvent) {
  if (pendingDragPointerId === null || e.pointerId !== pendingDragPointerId) return;
  if ((e.buttons & 1) === 0) {
    clearPendingDrag();
    return;
  }
  const dxCss = e.clientX - pendingDragStartX;
  const dyCss = e.clientY - pendingDragStartY;
  // 3px 阈值区分点击/双击与真实拖拽，确保双击切形态 100% 灵敏且不抖偏窗口
  if (dxCss * dxCss + dyCss * dyCss < 9) return;

  clearPendingDrag();
  if (dragInvokeInFlight) return;
  dragInvokeInFlight = true;
  const dpr = Math.max(1, window.devicePixelRatio || 1);
  const offsetDx = Math.round(dxCss * dpr);
  const offsetDy = Math.round(dyCss * dpr);
  isHudDragging.value = true;
  void invoke<boolean>("begin_hud_drag", { offsetDx, offsetDy })
    .then((started) => {
      if (!started) {
        isHudDragging.value = false;
      }
    })
    .catch(() => {
      isHudDragging.value = false;
    })
    .finally(() => {
      dragInvokeInFlight = false;
    });
}

function onGlobalPointerEnd() {
  clearPendingDrag();
}

const soundMode = ref<SoundMode>(initial.sound);
const lastActiveSound = ref<SoundMode>(initial.sound === "mute" ? "thock" : initial.sound);
const volume = ref(initial.vol);
const keyUpSound = ref(initial.keyUpSound);
const spatialSound = ref(initial.spatialSound);
const musicDucking = ref(initial.musicDucking);
const quickSoundOpen = ref(false);
const customPack = ref<SoundPackSummary | null>(null);
const scopeRef = ref<InstanceType<typeof PulseScope> | null>(null);
const statsPanelRef = ref<InstanceType<typeof StatsPanel> | null>(null);

audioEngine.setKeyUpEnabled(initial.keyUpSound);
audioEngine.setSpatialEnabled(initial.spatialSound);
audioEngine.setMusicDuckEnabled(initial.musicDucking);
audioEngine.setFatigueGuardEnabled(initial.fatigueGuard);
audioEngine.setBreathingAmbienceEnabled(initial.breathingAmbience);

const availableSoundModes = computed<SoundMode[]>(() =>
  customPack.value ? SOUND_ORDER : SOUND_ORDER.filter((m) => m !== "pack")
);

let lastHitAt = 0;
let hoverEnteredAt = 0;
let lastActivityWallMs = Date.now();
let hasKeyActivity = false;
let restRemindedThisSession = false;
let recentTimestamps: number[] = [];
let rafId = 0;
let flowTimerId: number | null = null;
let lyricTickerId: number | null = null;
let lyricTickerIntervalMs = 0;
let lastActiveMediaSessionId = "";
let contextHintTimer: number | null = null;
let bumpTimer: number | null = null;
let milestoneTimer: number | null = null;
let soundToastTimer: number | null = null;
let volTimer: number | null = null;
let themeMediaQuery: MediaQueryList | null = null;
let themeMediaQueryListener: ((event: MediaQueryListEvent) => void) | null = null;
let snapTimer: number | null = null;
let resizeSyncTimer: number | null = null;
let persistTimer: number | null = null;
let persistDirty = false;
let lastSyncedKey = "";
const unlisteners: UnlistenFn[] = [];

const isLight = computed(() => theme.value === "field");

// 封面动态主色与双色弥散氛围光（开启封面取色且存在有效专辑色时平滑驱动整个仪表台）
const dynamicHex = computed<string | null>(() => {
  if (!dynamicColor.value || !albumAccent.value) return null;
  if (!mediaInfo.value.isPlaying && !spectrumActive.value) return null;
  return isLight.value ? albumAccent.value.lightHex : albumAccent.value.darkHex;
});

const ambientAuraColors = computed<{ primary: string; secondary: string } | null>(() => {
  if (!dynamicColor.value || !albumAccent.value) return null;
  if (!mediaInfo.value.isPlaying && !spectrumActive.value) return null;
  return isLight.value
    ? {
        primary: albumAccent.value.lightHex,
        secondary: albumAccent.value.lightSecondaryHex,
      }
    : {
        primary: albumAccent.value.darkHex,
        secondary: albumAccent.value.darkSecondaryHex,
      };
});

const panelAccent = computed(() => {
  if (dynamicHex.value) {
    return {
      hex: dynamicHex.value,
      ink: getContrastInk(dynamicHex.value),
      cls: isLight.value ? "text-[#ff5500]" : "text-emerald-400",
      bg: isLight.value ? "bg-[#ff5500]" : "bg-emerald-400",
    };
  }
  return isLight.value
    ? { hex: "#ff5500", ink: "#ffffff" as const, cls: "text-[#ff5500]", bg: "bg-[#ff5500]" }
    : { hex: "#34d399", ink: "#111216" as const, cls: "text-emerald-400", bg: "bg-emerald-400" };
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
const vuPeakIdx = ref(-1);
let vuPeakHoldTimer: number | null = null;
let vuPeakDecayTimer: number | null = null;

watch(vuLitCount, (lit) => {
  const topIdx = lit - 1;
  if (topIdx >= vuPeakIdx.value) {
    vuPeakIdx.value = topIdx;
    if (vuPeakHoldTimer !== null) {
      window.clearTimeout(vuPeakHoldTimer);
      vuPeakHoldTimer = null;
    }
    if (vuPeakDecayTimer !== null) {
      window.clearInterval(vuPeakDecayTimer);
      vuPeakDecayTimer = null;
    }
    if (topIdx >= 0) {
      vuPeakHoldTimer = window.setTimeout(() => {
        vuPeakHoldTimer = null;
        vuPeakDecayTimer = window.setInterval(() => {
          const floorIdx = vuLitCount.value - 1;
          if (vuPeakIdx.value > floorIdx) {
            vuPeakIdx.value -= 1;
          } else {
            if (vuPeakDecayTimer !== null) {
              window.clearInterval(vuPeakDecayTimer);
              vuPeakDecayTimer = null;
            }
          }
        }, 125);
      }, 650);
    }
  }
});

const isAntiClashingNow = computed(
  () => smartAntiClash.value && soundMode.value === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
);

const soundLabel = computed(() => {
  if (isAntiClashingNow.value) return "避让";
  if (soundMode.value === "pack" && customPack.value) {
    return customPack.value.name.slice(0, 4);
  }
  return SOUND_META[soundMode.value].short;
});

const soundFullLabel = computed(() =>
  soundMode.value === "pack" && customPack.value
    ? `自定义采样 · ${customPack.value.name}`
    : SOUND_META[soundMode.value].full
);

const hotkeyPrefixLabel = computed(() =>
  hotkeyMode.value === "ctrl_shift_alt"
    ? "Ctrl+Shift+Alt"
    : hotkeyMode.value === "off"
      ? ""
      : "Ctrl+Alt"
);

const nowPlayingLine = computed(() => {
  if (!mediaInfo.value.title) return "";
  return mediaInfo.value.artist
    ? `${mediaInfo.value.title} · ${mediaInfo.value.artist}`
    : mediaInfo.value.title;
});

const EMPTY_LYRIC_SNAP: LyricSnapshot = {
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

const isDedicatedSource = computed(() => isDedicatedMusicSource(mediaInfo.value.sourceApp));

/**
 * 零重渲染风暴歌词快照：
 * 40ms 内部时钟仅在「切行 / 进出间奏 / 间奏倒计时推进 / 偏移或拖动强制刷新」时才提交 Vue 响应式，
 * 演唱期间由 LyricStage 60fps 原生遮罩直驱，将 Vue 模板重渲染频率从 25Hz 降至 <1Hz。
 */
const lyricSnap = ref<LyricSnapshot>(EMPTY_LYRIC_SNAP);

function syncLyricSnapshot(posSecs: number, force = false) {
  if (!showLyrics.value || !mediaInfo.value.hasSession || lyricLines.value.length === 0) {
    if (lyricSnap.value !== EMPTY_LYRIC_SNAP) {
      lyricSnap.value = EMPTY_LYRIC_SNAP;
    }
    return;
  }
  const next = resolveLyricSnapshot(
    lyricLines.value,
    posSecs,
    totalLyricOffsetSecs.value,
    activeLyricHasWordSync.value,
    effectiveLyricSubMode.value
  );
  const cur = lyricSnap.value;
  if (
    force ||
    next.index !== cur.index ||
    next.isInterlude !== cur.isInterlude ||
    next.current !== cur.current ||
    next.subText !== cur.subText ||
    next.next !== cur.next ||
    (next.isInterlude &&
      (Math.abs(next.interludeProgress - cur.interludeProgress) >= 0.03 ||
        Math.ceil(next.interludeRemaining) !== Math.ceil(cur.interludeRemaining)))
  ) {
    lyricSnap.value = next;
  }
}

watch(
  [showLyrics, () => mediaInfo.value.hasSession, lyricLines, totalLyricOffsetSecs, effectiveLyricSubMode],
  () => {
    syncLyricSnapshot(getLivePosSecs(), true);
  }
);

const hasLiveLyricsView = computed(
  () => showLyrics.value && mediaInfo.value.hasSession && lyricLines.value.length > 0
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
  if (signalToastText.value && !hasAgentStageTakeover.value) return signalToastText.value;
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
    !hasUrgentAgentSignal.value &&
    combo.value === 0
);
const clickThroughDimmed = computed(
  () => clickThrough.value && !altOverride.value && !isHovered.value && clickThroughDim.value
);
const rootOpacityStyle = computed(() => {
  if (isHudDragging.value) {
    return { opacity: "1" };
  }
  if (cursorNearWidget.value && clickThrough.value && !altOverride.value) {
    return { opacity: "0.12" };
  }
  if (effectiveDimmed.value) {
    return { opacity: "0.45" };
  }
  if (clickThroughDimmed.value) {
    return { opacity: String(clickThroughOpacity.value / 100) };
  }
  return { opacity: "1" };
});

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
  const rate = (info.playbackRateX100 && info.playbackRateX100 > 0 ? info.playbackRateX100 : 100) / 100;
  // 直接使用 Rust PlaybackClock 稳定器输出的权威锚点计算真实播放进度
  const validAnchor =
    info.anchorWallMs > 1_600_000_000_000 && Math.abs(now - info.anchorWallMs) < 12 * 3600 * 1000;
  const anchorWall = validAnchor ? info.anchorWallMs : fallbackAnchorWallMs;
  const elapsed = Math.max(0, (now - anchorWall) / 1000) * rate;
  const pos = baseSecs + elapsed;
  return durSecs > 0 ? Math.min(durSecs, pos) : pos;
}

/** 硬重置前向单调时钟（仅用于切歌、手动 Seek、暂停恢复） */
function hardResetLiveClock(posSecs: number) {
  lyricSyncVersion.value++;
  const nowPerf = performance.now();
  const safePos = Math.max(0, posSecs);
  pllCurrentSecs = safePos;
  pllLastPerf = nowPerf;
  pllTargetBaseSecs = safePos;
  pllTargetPerfAnchor = nowPerf;
}

/** 严格单调前向高精度播放时钟（同曲播放时仅通过 0.88x~1.14x 柔和变速追齐相位，数学上绝不倒流！） */
function getLivePosSecs(): number {
  const info = mediaInfo.value;
  const durSecs = info.durationMs / 1000;
  if (!info.isPlaying) return pllCurrentSecs;

  const nowPerf = performance.now();
  const dt = Math.min(0.25, Math.max(0, (nowPerf - pllLastPerf) / 1000));
  pllLastPerf = nowPerf;

  const nominalRate =
    (info.playbackRateX100 && info.playbackRateX100 > 0 ? info.playbackRateX100 : 100) / 100;
  const targetNow =
    pllTargetBaseSecs + Math.max(0, (nowPerf - pllTargetPerfAnchor) / 1000) * nominalRate;

  // 计算当前显示时钟与权威目标的相位误差，采用柔和变速（0.88x ~ 1.14x）无感收敛，绝不回跳
  const err = targetNow - pllCurrentSecs;
  let rateMultiplier = 1.0;
  if (err > 0.015) {
    rateMultiplier = Math.min(1.14, 1.0 + err * 0.45);
  } else if (err < -0.015) {
    rateMultiplier = Math.max(0.88, 1.0 + err * 0.45);
  }

  pllCurrentSecs += dt * nominalRate * rateMultiplier;
  if (durSecs > 0 && pllCurrentSecs > durSecs) {
    pllCurrentSecs = durSecs;
  }
  return Math.max(0, pllCurrentSecs);
}

/** 供 LyricStage 直接读取的统一歌词时钟（O(1) 零遍历，已叠加 lookahead 与双层校准偏移） */
function getLyricClockSecs(): number {
  const lookahead = activeLyricHasWordSync.value ? 0.02 : 0.08;
  return getLivePosSecs() + lookahead + totalLyricOffsetSecs.value;
}

function triggerLyricsLookup(info: MediaInfo, forceRefresh = false, allowNonDedicated = false) {
  if (lyricsAbort) {
    lyricsAbort.abort();
    lyricsAbort = null;
  }
  lyricCandidates.value = [];
  lyricCandidateIdx.value = 0;
  lyricOffsetSecs.value = getTrackLyricOffset(info.title, info.artist);

  // 隐私保护：默认仅对专业桌面音乐播放器自动联网查词；浏览器等来源需在设置中显式授权或点击「手动查词」
  if (
    !showLyrics.value ||
    !info.title.trim() ||
    (!allowNonDedicated && !allowBrowserLyrics.value && !isDedicatedMusicSource(info.sourceApp))
  ) {
    lyricStatus.value = "idle";
    return;
  }

  lyricStatus.value = "loading";
  const ctrl = new AbortController();
  lyricsAbort = ctrl;
  void fetchLyricCandidates(
    info.title,
    info.artist,
    info.album,
    Math.round(info.durationMs / 1000),
    ctrl.signal,
    forceRefresh
  ).then((res) => {
    if (ctrl.signal.aborted) return;
    lyricStatus.value = res.status;
    lyricCandidates.value = res.candidates;
    if (res.candidates.length > 0) {
      const savedId = getTrackLyricChoice(info.title, info.artist);
      const savedIdx = savedId ? res.candidates.findIndex((c) => c.id === savedId) : -1;
      lyricCandidateIdx.value = savedIdx >= 0 ? savedIdx : 0;
    }
  });
}

function selectLyricCandidate(idx: number) {
  lyricSyncVersion.value++;
  const cand = lyricCandidates.value[idx];
  if (!cand) return;
  lyricCandidateIdx.value = idx;
  setTrackLyricChoice(mediaInfo.value.title, mediaInfo.value.artist, cand.id);
  pinTrackLyricCandidates(
    mediaInfo.value.title,
    mediaInfo.value.artist,
    lyricCandidates.value,
    cand.id
  );
  flashSoundToast(`已切换 · ${cand.label}`);
}

function cycleLyricCandidate() {
  const count = lyricCandidates.value.length;
  if (count <= 1) return;
  selectLyricCandidate((lyricCandidateIdx.value + 1) % count);
}

function handleManualSearchLyrics(customQuery: string) {
  const q = customQuery.trim();
  if (!q) return;
  if (lyricsAbort) {
    lyricsAbort.abort();
    lyricsAbort = null;
  }
  lyricStatus.value = "loading";
  const ctrl = new AbortController();
  lyricsAbort = ctrl;
  const targetTitle = mediaInfo.value.title;
  const targetArtist = mediaInfo.value.artist;
  const durSecs = Math.round(mediaInfo.value.durationMs / 1000);
  flashSoundToast(`搜索「${q}」…`);
  void searchLyricCandidatesManual(q, durSecs, ctrl.signal).then((res) => {
    if (ctrl.signal.aborted) return;
    lyricStatus.value = res.status;
    lyricCandidates.value = res.candidates;
    lyricCandidateIdx.value = 0;
    if (res.candidates.length > 0) {
      setTrackLyricChoice(targetTitle, targetArtist, res.candidates[0].id);
      pinTrackLyricCandidates(targetTitle, targetArtist, res.candidates, res.candidates[0].id);
      flashSoundToast(`找到 ${res.candidates.length} 版 · ${res.candidates[0].label}`);
    } else {
      flashSoundToast("未搜到匹配歌词");
    }
  });
}

function refreshLyrics() {
  if (!mediaInfo.value.title.trim()) return;
  const manualAllowed = !isDedicatedMusicSource(mediaInfo.value.sourceApp);
  triggerLyricsLookup(mediaInfo.value, true, manualAllowed);
  flashSoundToast(manualAllowed ? "正在手动检索歌词…" : "正在重新检索歌词…");
}

function formatOffsetLabel(val: number): string {
  if (Math.abs(val) < 0.01) return "0.0s";
  return val > 0 ? `提前 +${val.toFixed(1)}s` : `延后 ${val.toFixed(1)}s`;
}

function resetLyricOffset() {
  lyricSyncVersion.value++;
  if (Math.abs(lyricOffsetSecs.value) < 0.01) return;
  lyricOffsetSecs.value = 0;
  setTrackLyricOffset(mediaInfo.value.title, mediaInfo.value.artist, 0);
  flashSoundToast("本曲偏移已归零");
}

function nudgePlayerOffset(delta: number) {
  lyricSyncVersion.value++;
  const appName = mediaInfo.value.sourceApp || "当前播放器";
  const next = Math.round(Math.max(-8, Math.min(8, playerOffsetSecs.value + delta)) * 10) / 10;
  playerOffsetSecs.value = next;
  setPlayerLyricOffset(mediaInfo.value.sourceApp, next);
  flashSoundToast(`${appName} 全局 · ${formatOffsetLabel(next)}`);
}

function resetPlayerOffset() {
  lyricSyncVersion.value++;
  if (Math.abs(playerOffsetSecs.value) < 0.01) return;
  const appName = mediaInfo.value.sourceApp || "当前播放器";
  playerOffsetSecs.value = 0;
  setPlayerLyricOffset(mediaInfo.value.sourceApp, 0);
  flashSoundToast(`${appName} 全局偏移已归零`);
}

/** 业界标准跟唱对拍（Tap-to-Sync）：在歌手唱出该句第一个字的瞬间点一下，一步锁定精准偏移 */
function syncLyricToLine(lineTimeSecs: number, scope: "track" | "player" = "track") {
  lyricSyncVersion.value++;
  const lookahead = activeLyricHasWordSync.value ? 0.02 : 0.08;
  const livePos = getLivePosSecs();
  const neededTotal = lineTimeSecs - (livePos + lookahead);

  if (scope === "player") {
    const nextPlayer =
      Math.round(Math.max(-8, Math.min(8, neededTotal - lyricOffsetSecs.value)) * 10) / 10;
    playerOffsetSecs.value = nextPlayer;
    setPlayerLyricOffset(mediaInfo.value.sourceApp, nextPlayer);
    const appName = mediaInfo.value.sourceApp || "播放器";
    flashSoundToast(`对拍锁定 · ${appName} ${formatOffsetLabel(nextPlayer)}`);
  } else {
    const nextTrack =
      Math.round(Math.max(-15, Math.min(15, neededTotal - playerOffsetSecs.value)) * 10) / 10;
    lyricOffsetSecs.value = nextTrack;
    setTrackLyricOffset(mediaInfo.value.title, mediaInfo.value.artist, nextTrack);
    flashSoundToast(`对拍锁定 · 本曲 ${formatOffsetLabel(nextTrack)}`);
  }
  mediaDisplayPos.value = livePos;
  syncLyricSnapshot(livePos, true);
}

function syncLyricTicker() {
  const isPlayingSession = mediaInfo.value.isPlaying && mediaInfo.value.hasSession;
  // 按需三级降频：有同步歌词 40ms(25Hz) / 仅展开抽屉看进度条 250ms(4Hz) / 其余彻底 0Hz 休眠
  const desiredMs = !isPlayingSession
    ? 0
    : hasLiveLyricsView.value
      ? 40
      : showStats.value
        ? 250
        : 0;

  if (desiredMs === lyricTickerIntervalMs && (desiredMs === 0 ? lyricTickerId === null : lyricTickerId !== null)) {
    return;
  }
  if (lyricTickerId !== null) {
    window.clearInterval(lyricTickerId);
    lyricTickerId = null;
  }
  lyricTickerIntervalMs = desiredMs;
  if (desiredMs > 0) {
    lyricTickerId = window.setInterval(() => {
      if (mediaInfo.value.isPlaying && mediaInfo.value.hasSession) {
        const pos = getLivePosSecs();
        if (hasLiveLyricsView.value) {
          syncLyricSnapshot(pos, false);
        }
        if (showStats.value && Math.abs(pos - mediaDisplayPos.value) >= 0.25) {
          mediaDisplayPos.value = pos;
        }
      }
    }, desiredMs);
  }
}

watch([hasLiveLyricsView, showStats], () => {
  syncLyricTicker();
});

function nudgeLyricOffset(delta: number) {
  lyricSyncVersion.value++;
  const next = Math.round(Math.max(-15, Math.min(15, lyricOffsetSecs.value + delta)) * 10) / 10;
  lyricOffsetSecs.value = next;
  setTrackLyricOffset(mediaInfo.value.title, mediaInfo.value.artist, next);
  flashSoundToast(`本曲 · ${formatOffsetLabel(next)}`);
}

function applyMediaUpdate(incoming: MediaInfo) {
  const prev = mediaInfo.value;
  const prevLivePos = getLivePosSecs();
  // 后端在封面未变化时省略重复 Base64 传输，此处无缝复用本地已缓存封面
  const next: MediaInfo = incoming.coverUnchanged
    ? { ...incoming, coverDataUrl: prev.coverDataUrl }
    : incoming;
  mediaInfo.value = next;

  const trackKey = `${next.title}||${next.artist}`;
  const trackChanged = trackKey !== lastReportedMediaKey;
  if (
    trackChanged ||
    next.positionMs !== prev.positionMs ||
    next.isPlaying !== prev.isPlaying
  ) {
    fallbackAnchorWallMs = Date.now();
  }

  if (next.sourceApp !== lastSourceApp) {
    lastSourceApp = next.sourceApp;
    playerOffsetSecs.value = getPlayerLyricOffset(next.sourceApp);
  }

  const computedNow = computeLiveMediaPosSecs(next);
  const nowPerf = performance.now();
  const delta = computedNow - prevLivePos;

  // 同曲播放中遇到 <0.65s 的相位收敛，仅更新 PLL 目标锚点，让速率软锁相平滑追齐，绝不硬跳或倒退！
  if (!trackChanged && prev.isPlaying && next.isPlaying && Math.abs(delta) < 0.65) {
    pllTargetBaseSecs = computedNow;
    pllTargetPerfAnchor = nowPerf;
  } else {
    hardResetLiveClock(computedNow);
  }

  const liveNow = getLivePosSecs();
  mediaDisplayPos.value = liveNow;
  syncLyricSnapshot(liveNow, trackChanged || prev.isPlaying !== next.isPlaying || Math.abs(delta) >= 0.65);
  syncLyricTicker();

  if (trackChanged) {
    lastReportedMediaKey = trackKey;
    triggerLyricsLookup(next);
  }

  // 专辑封面变化时异步提取动态主色调
  const coverSig = next.coverDataUrl
    ? `${next.coverDataUrl.length}:${next.coverDataUrl.slice(0, 24)}:${next.coverDataUrl.slice(Math.floor(next.coverDataUrl.length / 2), Math.floor(next.coverDataUrl.length / 2) + 24)}:${next.coverDataUrl.slice(-24)}`
    : "";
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
  if (ghostMode.value) return GHOST_H;
  if (compactMode.value) return COMPACT_H;
  if (showStats.value) return PANEL_H;
  return STD_H;
}

async function syncHudWindowSize(force = false) {
  const dpr = window.devicePixelRatio || 1;
  const key = `${ghostMode.value}-${compactMode.value}-${showStats.value}-${dpr.toFixed(3)}`;
  if (!force && key === lastSyncedKey && Math.abs(window.innerHeight - expectedViewportHeight()) <= 2) {
    return;
  }
  lastSyncedKey = key;
  try {
    await invoke("set_hud_layout", {
      compact: compactMode.value,
      showStats: showStats.value,
      dpr,
      ghost: ghostMode.value,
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
  // 热路径整数比对午夜时间戳：绝大多数击键 O(1) 返回，零 new Date() 对象分配
  if (Date.now() < nextMidnightWallMs) {
    return;
  }
  nextMidnightWallMs = computeNextMidnightWallMs();
  const latestKey = dateKeyForOffset(0).key;
  if (latestKey !== currentDayKey) {
    flushPersistToday();
    currentDayKey = latestKey;
    todayRecord.value = loadDailyRecord(latestKey);
    pastSixDays = buildPastSixDaysSummaries();
    pastLifetimeBase = computePastLifetimeBase(latestKey);
    weekStats.value = mergeWeekSummaries(pastSixDays, todayRecord.value);
    lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
    celebratedGoalMins = 0;
  }
}

function flushPersistToday() {
  if (persistTimer !== null) {
    window.clearTimeout(persistTimer);
    persistTimer = null;
  }
  if (!persistDirty) return;
  persistDirty = false;
  saveDailyRecord(currentDayKey, todayRecord.value);
}

/** 2.5s 防抖落盘 + O(1) 刷新当日 7 日摘要，彻底消除每次敲键同步序列化与重复读取 6 天磁盘数据 */
function persistToday() {
  persistDirty = true;
  if (showStats.value) {
    weekStats.value = mergeWeekSummaries(pastSixDays, todayRecord.value);
    lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
  }
  if (persistTimer === null) {
    persistTimer = window.setTimeout(() => {
      persistTimer = null;
      if (persistDirty) {
        persistDirty = false;
        saveDailyRecord(currentDayKey, todayRecord.value);
      }
    }, 2500);
  }
}

function persistPrefs(broadcast = true) {
  writeSharedPrefs(
    {
      theme: themePref.value,
      sound: soundMode.value,
      vol: volume.value,
      autoDim: autoDim.value,
      flowGoalMins: flowGoalMins.value,
      ambienceVol: ambienceVolume.value,
      antiClash: smartAntiClash.value,
      showLyrics: showLyrics.value,
      lyricStyle: lyricStyle.value,
      dynamicColor: dynamicColor.value,
      vizMode: vizMode.value,
      tapeMins: focusTapeMins.value,
      compact: compactMode.value,
      ghostMode: ghostMode.value,
      keyUpSound: keyUpSound.value,
      spatialSound: spatialSound.value,
      musicDucking: musicDucking.value,
      fatigueGuard: fatigueGuard.value,
      breathingAmbience: breathingAmbience.value,
      clickThroughDim: clickThroughDim.value,
      clickThroughOpacity: clickThroughOpacity.value,
      lyricSubMode: lyricSubMode.value,
      lyricQuoteStyle: lyricQuoteStyle.value,
      comboTolerance: comboTolerance.value,
      restRemindMins: restRemindMins.value,
      allowBrowserLyrics: allowBrowserLyrics.value,
    },
    broadcast,
    "main"
  );
}

function reloadFromSharedPrefs(statsChanged = false) {
  const p = readSharedPrefs();
  const prevCompact = compactMode.value;
  const prevGhost = ghostMode.value;
  const prevBrowserLyrics = allowBrowserLyrics.value;
  const prevShowLyrics = showLyrics.value;

  themePref.value = p.theme;
  soundMode.value = p.sound;
  if (p.sound !== "mute") lastActiveSound.value = p.sound;
  volume.value = p.vol;
  autoDim.value = p.autoDim;
  if (!p.autoDim) isIdleDimmed.value = false;
  flowGoalMins.value = p.flowGoalMins;
  ambienceVolume.value = p.ambienceVol;
  audioEngine.setAmbienceVolume(p.ambienceVol);
  smartAntiClash.value = p.antiClash;
  showLyrics.value = p.showLyrics;
  lyricStyle.value = p.lyricStyle;
  dynamicColor.value = p.dynamicColor;
  vizMode.value = p.vizMode;
  if (!focusTapeRunning.value) {
    focusTapeMins.value = p.tapeMins;
    focusTapeRemaining.value = p.tapeMins * 60;
  }
  compactMode.value = p.compact;
  ghostMode.value = p.ghostMode;
  if (p.compact || p.ghostMode) {
    showStats.value = false;
  }
  keyUpSound.value = p.keyUpSound;
  spatialSound.value = p.spatialSound;
  musicDucking.value = p.musicDucking;
  fatigueGuard.value = p.fatigueGuard;
  breathingAmbience.value = p.breathingAmbience;
  audioEngine.setKeyUpEnabled(p.keyUpSound);
  audioEngine.setSpatialEnabled(p.spatialSound);
  audioEngine.setMusicDuckEnabled(p.musicDucking);
  audioEngine.setFatigueGuardEnabled(p.fatigueGuard);
  audioEngine.setBreathingAmbienceEnabled(p.breathingAmbience);
  clickThroughDim.value = p.clickThroughDim;
  clickThroughOpacity.value = p.clickThroughOpacity;
  lyricSubMode.value = p.lyricSubMode;
  lyricQuoteStyle.value = p.lyricQuoteStyle;
  comboTolerance.value = p.comboTolerance;
  restRemindMins.value = p.restRemindMins;
  allowBrowserLyrics.value = p.allowBrowserLyrics;
  signalEnabled.value = p.signalEnabled;
  signalSound.value = p.signalSound;
  if (!p.signalEnabled) {
    signalToastText.value = null;
  }

  if (prevCompact !== compactMode.value || prevGhost !== ghostMode.value) {
    void syncHudWindowSize(true);
  }
  if (
    (prevBrowserLyrics !== allowBrowserLyrics.value || prevShowLyrics !== showLyrics.value) &&
    showLyrics.value &&
    mediaInfo.value.title
  ) {
    triggerLyricsLookup(mediaInfo.value, true);
  }
  // 仅当导入 JSON 备份修改了统计数据时才重建 7 日与生涯缓存，彻底避免常规改偏好时重复读盘解析
  if (statsChanged) {
    todayRecord.value = loadDailyRecord(currentDayKey);
    pastSixDays = buildPastSixDaysSummaries();
    pastLifetimeBase = computePastLifetimeBase(currentDayKey);
    weekStats.value = mergeWeekSummaries(pastSixDays, todayRecord.value);
    lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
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
  // 滚轮防误触护盾：鼠标在 IDE / 网页滚屏扫过挂件时不接管滚轮；需悬停满 250ms 或按住 Shift 才调音
  if (!ev.shiftKey) {
    if (hoverEnteredAt === 0 || performance.now() - hoverEnteredAt < WHEEL_HOVER_GUARD_MS) {
      return;
    }
  }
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
  if (ghostMode.value) {
    ghostMode.value = false;
    compactMode.value = true;
    showStats.value = false;
  } else {
    compactMode.value = !compactMode.value;
    if (compactMode.value) {
      showStats.value = false;
    }
  }
  persistPrefs();
  await syncHudWindowSize(true);
}

async function toggleGhostMode() {
  ghostMode.value = !ghostMode.value;
  if (ghostMode.value) {
    showStats.value = false;
    compactMode.value = false;
    flashSoundToast("空气浮层态 · 双击切回胶囊");
  } else {
    compactMode.value = true;
  }
  if (soundMode.value !== "mute") {
    audioEngine.playEarcon("mode_switch", volume.value);
  }
  persistPrefs();
  await syncHudWindowSize(true);
}

async function openSettingsWindow() {
  try {
    await invoke("open_settings_window");
  } catch {
    flashSoundToast("无法打开偏好设置窗");
  }
}

async function toggleStatsDrawer() {
  if (ghostMode.value || compactMode.value) {
    ghostMode.value = false;
    compactMode.value = false;
    showStats.value = true;
    persistPrefs();
  } else {
    showStats.value = !showStats.value;
  }
  if (showStats.value) {
    isIdleDimmed.value = false;
    ensureTodayBucket();
    weekStats.value = mergeWeekSummaries(pastSixDays, todayRecord.value);
    lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
    triggerContextualHint("drawer", "右键音色钮直选轴体 · 悬停滚轮调音量", 3600);
  }
  await syncHudWindowSize(true);
}

function resetTodayData() {
  if (persistTimer !== null) {
    window.clearTimeout(persistTimer);
    persistTimer = null;
  }
  persistDirty = false;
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
  weekStats.value = mergeWeekSummaries(pastSixDays, todayRecord.value);
}

function updateTheme(next: ThemePref) {
  themePref.value = next;
  persistPrefs();
}

function updateClickThroughDim(next: boolean) {
  clickThroughDim.value = next;
  persistPrefs();
}

function updateLyricSubMode(next: LyricSubMode) {
  lyricSubMode.value = next;
  syncLyricSnapshot(getLivePosSecs(), true);
  persistPrefs();
}

const QUOTE_STYLE_LABELS: Record<LyricQuoteStyle, string> = {
  replay: "流光海报",
  vinyl: "焦点黑胶",
  ticket: "磁带票根",
};

function updateLyricQuoteStyle(next: LyricQuoteStyle) {
  lyricQuoteStyle.value = next;
  persistPrefs();
  flashSoundToast(`金句版式 · ${QUOTE_STYLE_LABELS[next]}`);
}

async function handleExportLyricQuote(indices: number[], textOnly: boolean) {
  const all = lyricLines.value;
  const uniqueSorted = Array.from(new Set(indices))
    .filter((i) => Number.isInteger(i) && i >= 0 && i < all.length)
    .sort((a, b) => a - b)
    .slice(0, 4);
  if (uniqueSorted.length === 0) return;

  const picked: LyricQuoteLineInput[] = uniqueSorted.map((i) => {
    const line = all[i];
    const subText =
      effectiveLyricSubMode.value === "off"
        ? undefined
        : effectiveLyricSubMode.value === "roma"
          ? line.romaText
          : line.subText;
    return {
      text: line.text,
      subText,
    };
  });

  if (textOnly) {
    const ok = await copyLyricQuoteText(picked, mediaInfo.value.title, mediaInfo.value.artist);
    flashSoundToast(ok ? "已复制歌词金句" : "复制失败");
    return;
  }

  try {
    const defaultPrimary = isLight.value ? "#ff5500" : "#34d399";
    const defaultSecondary = isLight.value ? "#f59e0b" : "#38bdf8";
    const primaryHex = albumAccent.value?.darkHex ?? defaultPrimary;
    const secondaryHex = albumAccent.value?.darkSecondaryHex ?? defaultSecondary;
    const lightPrimaryHex = albumAccent.value?.lightHex ?? "#ff5500";
    const res = await exportLyricQuoteCard({
      lines: picked,
      title: mediaInfo.value.title || "正在播放",
      artist: mediaInfo.value.artist,
      album: mediaInfo.value.album,
      sourceApp: mediaInfo.value.sourceApp,
      timestampSecs: all[uniqueSorted[0]].time,
      coverDataUrl: mediaInfo.value.coverDataUrl,
      primaryHex,
      secondaryHex,
      lightPrimaryHex,
      theme: theme.value,
      style: lyricQuoteStyle.value,
      combo: combo.value,
      bestCombo: todayRecord.value.best,
      flowSeconds: todayRecord.value.flowSeconds,
    });
    flashSoundToast(res === "copied" ? "已复制金句卡" : "已保存金句卡");
  } catch {
    flashSoundToast("金句卡生成失败");
  }
}

async function updateHotkeyMode(next: InteractionStatusPayload["hotkeyMode"]) {
  try {
    await invoke("set_hotkey_mode", { mode: next });
    hotkeyMode.value = next;
  } catch {
    flashSoundToast("快捷键设置暂不可用");
  }
}

async function handleImportLocalLrc(rawText: string, fileName: string) {
  const candidate = importLocalLrcText(rawText, fileName);
  if (!candidate) {
    flashSoundToast("LRC 文件为空或格式不受支持");
    return;
  }
  lyricStatus.value = "matched";
  lyricCandidates.value = [candidate, ...lyricCandidates.value];
  lyricCandidateIdx.value = 0;
  setTrackLyricChoice(mediaInfo.value.title, mediaInfo.value.artist, candidate.id);
  pinTrackLyricCandidates(mediaInfo.value.title, mediaInfo.value.artist, lyricCandidates.value, candidate.id);
  lyricSyncVersion.value += 1;
  syncLyricSnapshot(getLivePosSecs(), true);
  flashSoundToast("已导入本地歌词");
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

function updateKeyUpSound(next: boolean) {
  keyUpSound.value = next;
  audioEngine.setKeyUpEnabled(next);
  persistPrefs();
  flashSoundToast(next ? "松手回弹音 · 已开启" : "松手回弹音 · 已关闭");
}

function updateSpatialSound(next: boolean) {
  spatialSound.value = next;
  audioEngine.setSpatialEnabled(next);
  persistPrefs();
  flashSoundToast(next ? "左右空间声像 · 已开启" : "左右空间声像 · 已关闭");
}

function updateMusicDucking(next: boolean) {
  musicDucking.value = next;
  audioEngine.setMusicDuckEnabled(next);
  persistPrefs();
  flashSoundToast(next ? "放歌敲键自动柔退 · 已开启" : "放歌敲键自动柔退 · 已关闭");
}

function selectCustomPack() {
  if (!customPack.value) return;
  soundMode.value = "pack";
  lastActiveSound.value = "pack";
  if (volume.value === 0) volume.value = 0.45;
  persistPrefs();
  audioEngine.play("char", "pack", volume.value, Math.max(1, combo.value), 0);
  window.setTimeout(() => audioEngine.playRelease("char", "pack", volume.value, 0), 65);
  flashSoundToast(`真实采样 · ${customPack.value.name}`);
}

async function handleImportSoundPack(files: FileList | File[]) {
  try {
    const summary = await audioEngine.importSoundPack(files);
    customPack.value = summary;
    soundMode.value = "pack";
    lastActiveSound.value = "pack";
    if (volume.value === 0) volume.value = 0.45;
    persistPrefs();
    audioEngine.play("char", "pack", volume.value, Math.max(1, combo.value), 0);
    window.setTimeout(() => {
      audioEngine.playRelease("char", "pack", volume.value, 0);
    }, 65);
    flashSoundToast(`已导入 · ${summary.name} (${summary.sampleCount}采样)`);
  } catch (err) {
    const msg = err instanceof Error ? err.message : "音效包解析失败";
    flashSoundToast(msg.slice(0, 26));
  }
}

async function handleClearSoundPack() {
  await audioEngine.clearCustomPack();
  customPack.value = null;
  if (soundMode.value === "pack") {
    soundMode.value = "thock";
    lastActiveSound.value = "thock";
    persistPrefs();
  }
  flashSoundToast("已移除自定义音效包");
}

function updateShowLyrics(next: boolean) {
  showLyrics.value = next;
  persistPrefs();
  if (next && mediaInfo.value.title) {
    triggerLyricsLookup(mediaInfo.value);
  }
}

function updateLyricStyle(next: LyricMotionStyle) {
  lyricStyle.value = next;
  persistPrefs();
  flashSoundToast(`歌词动效 · ${LYRIC_STYLE_META[next].full}`);
}

function cycleLyricStyle() {
  const next =
    LYRIC_STYLE_ORDER[(LYRIC_STYLE_ORDER.indexOf(lyricStyle.value) + 1) % LYRIC_STYLE_ORDER.length];
  updateLyricStyle(next);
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
  const idx = TAPE_MIN_OPTIONS.indexOf(focusTapeMins.value as (typeof TAPE_MIN_OPTIONS)[number]);
  focusTapeMins.value = TAPE_MIN_OPTIONS[(idx + 1) % TAPE_MIN_OPTIONS.length];
  focusTapeRemaining.value = focusTapeMins.value * 60;
  persistPrefs();
}

function toggleFocusTapePause() {
  if (!focusTapeRunning.value) return;
  focusTapePaused.value = !focusTapePaused.value;
  flashSoundToast(focusTapePaused.value ? "磁带已暂停" : "磁带继续录制");
}

async function toggleFocusTape() {
  if (focusBreakRunning.value) {
    focusBreakRunning.value = false;
    focusBreakRemaining.value = 5 * 60;
  }
  focusTapeBreakOffer.value = false;
  if (focusTapeRunning.value) {
    focusTapeRunning.value = false;
    focusTapePaused.value = false;
    focusTapeRemaining.value = focusTapeMins.value * 60;
    flashSoundToast("磁带已停止");
    return;
  }

  focusTapeRunning.value = true;
  focusTapePaused.value = false;
  focusTapeRemaining.value = focusTapeMins.value * 60;
  flashSoundToast(`专注磁带 · ${focusTapeMins.value}m REC`);

  // 智能联动：若系统媒体暂停则顺手唤醒播放；若未开音乐也没开底噪则自动铺上轻柔细雨
  if (mediaInfo.value.hasSession && !mediaInfo.value.isPlaying) {
    await handleMediaPlayPause();
  } else if (!mediaInfo.value.isPlaying && !spectrumActive.value && ambienceMode.value === "off") {
    updateAmbienceMode("rain");
  }
}

function toggleFocusBreak() {
  focusTapeBreakOffer.value = false;
  if (focusBreakRunning.value) {
    focusBreakRunning.value = false;
    focusBreakRemaining.value = 5 * 60;
    flashSoundToast("休整已结束 · 随时开启下一卷");
    return;
  }
  focusBreakRunning.value = true;
  focusBreakRemaining.value = 5 * 60;
  flashSoundToast("Side B · 5 分钟休整倒计时");
}

async function cycleMediaSession() {
  try {
    const sessions = await invoke<MediaSessionSummary[]>("list_media_sessions");
    if (sessions.length <= 1) {
      flashSoundToast(
        sessions.length === 1 ? `当前唯一媒体源 · ${sessions[0].label}` : "暂无可切换的媒体源"
      );
      return;
    }
    const curIdx = sessions.findIndex(
      (s) => s.appId === lastActiveMediaSessionId || s.label === mediaInfo.value.sourceApp
    );
    const next = sessions[(curIdx + 1) % sessions.length];
    lastActiveMediaSessionId = next.appId;
    await invoke("set_preferred_media_session", { appId: next.appId });
    flashSoundToast(`已锁定媒体源 · ${next.label}`);
  } catch {
    flashSoundToast("媒体源切换暂不可用");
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

async function selectSoundMode(mode: SoundMode) {
  if (mode === "pack" && !customPack.value) return;
  soundMode.value = mode;
  flashSoundToast(
    mode === "pack" && customPack.value
      ? `真实采样 · ${customPack.value.name}`
      : smartAntiClash.value && mode === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
        ? "爵士(放歌自动避让)"
        : SOUND_META[mode].full
  );
  if (mode !== "mute") {
    lastActiveSound.value = mode;
    if (volume.value < 0.01) volume.value = 0.45;
  }
  persistPrefs();
  if (mode !== "mute") {
    const playMode: SoundMode =
      smartAntiClash.value && mode === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
        ? "topre"
        : mode;
    if (isBuiltinSamplePreset(playMode)) {
      await audioEngine.preloadBuiltinPreset(playMode);
    }
    const previewKind: KeyKind = playMode === "zen" || playMode === "synth" ? "enter" : "char";
    audioEngine.play(previewKind, playMode, volume.value, Math.max(1, combo.value), 0);
    if (keyUpSound.value && playMode !== "synth") {
      window.setTimeout(() => {
        audioEngine.playRelease(previewKind, playMode, volume.value, 0);
      }, 72);
    }
    if (playMode === "synth") {
      currentChord.value = audioEngine.getCurrentChordName();
    }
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

async function handleMediaSeek(positionSecs: number) {
  if (!mediaInfo.value.hasSession || mediaInfo.value.durationMs <= 0) return;
  const maxSecs = mediaInfo.value.durationMs / 1000;
  const clampedSecs = Math.min(maxSecs, Math.max(0, positionSecs));
  const posMs = Math.round(clampedSecs * 1000);
  // 乐观更新单调时钟锚点与显示进度，让进度条、切行与逐字扫光即时零延迟同步
  hardResetLiveClock(clampedSecs);
  mediaDisplayPos.value = clampedSecs;
  syncLyricSnapshot(clampedSecs, true);
  mediaInfo.value = {
    ...mediaInfo.value,
    positionMs: posMs,
    anchorWallMs: Date.now(),
  };
  fallbackAnchorWallMs = Date.now();
  try {
    const ok = await invoke<boolean>("media_seek", { positionMs: posMs });
    if (!ok) {
      flashSoundToast("当前播放器暂不支持拖动进度");
    }
  } catch {
    // ignore
  }
}

function triggerContextualHint(id: string, text: string, durationMs = 3800) {
  const storageKey = `keycombo:hint:${id}`;
  try {
    if (localStorage.getItem(storageKey) === "1") return;
    localStorage.setItem(storageKey, "1");
  } catch {
    return;
  }
  onboardingHint.value = text;
  if (contextHintTimer !== null) window.clearTimeout(contextHintTimer);
  contextHintTimer = window.setTimeout(() => {
    onboardingHint.value = null;
    contextHintTimer = null;
  }, durationMs);
}

function showOledBanner(text: string, durationMs = 1500) {
  milestoneText.value = text;
  if (milestoneTimer !== null) window.clearTimeout(milestoneTimer);
  milestoneTimer = window.setTimeout(() => {
    milestoneText.value = null;
  }, durationMs);
}

function onKeyPulse(kind: KeyKind, category: AppCategory, pan = 0) {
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
    scopeRef.value?.injectPulse(kind, false);
    if (!micMuted.value && !screenLocked.value) {
      audioEngine.play(kind, effectiveSound, volume.value, combo.value, pan);
    }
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
  audioEngine.updateTypingKpm(kpm.value);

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
    if (hasLiveLyricsView.value) {
      lyricMilestoneFlash.value = false;
      if (lyricMilestoneTimer !== null) window.clearTimeout(lyricMilestoneTimer);
      requestAnimationFrame(() => {
        lyricMilestoneFlash.value = true;
        lyricMilestoneTimer = window.setTimeout(() => {
          lyricMilestoneFlash.value = false;
        }, 600);
      });
    }
  }

  bump.value = true;
  if (bumpTimer !== null) window.clearTimeout(bumpTimer);
  bumpTimer = window.setTimeout(() => {
    bump.value = false;
  }, 60);

  scopeRef.value?.injectPulse(kind, isMilestone);
  if (!micMuted.value && !screenLocked.value) {
    audioEngine.play(kind, effectiveSound, volume.value, combo.value, pan);
  }
  if (effectiveSound === "synth" && kind === "enter") {
    currentChord.value = audioEngine.getCurrentChordName();
  }
  ensureTickFrame();
}

function onKeyRelease(kind: KeyKind, pan = 0) {
  if (!keyUpSound.value || soundMode.value === "mute" || micMuted.value || screenLocked.value) return;
  const effectiveSound: SoundMode = isAntiClashingNow.value ? "topre" : soundMode.value;
  audioEngine.playRelease(kind, effectiveSound, volume.value, pan);
}

function ensureTickFrame() {
  if (rafId !== 0) return;
  rafId = requestAnimationFrame(tickFrame);
}

function tickFrame() {
  rafId = 0;
  const now = performance.now();
  if (combo.value > 0 && lastHitAt > 0) {
    const elapsed = now - lastHitAt;
    const winMs = comboWindowMs.value;
    if (elapsed >= winMs) {
      combo.value = 0;
      decayProgress.value = 0;
    } else {
      decayProgress.value = Math.max(0, ((winMs - elapsed) / winMs) * 100);
    }
  }
  // 独立于连击窗口持续推进 KPM 滑动窗口，避免停敲前 2.4s 电平表与 KPM 冻结不回落
  if (kpm.value > 0 || recentTimestamps.length > 0) {
    const cutoff = now - KPM_WINDOW_MS;
    while (recentTimestamps.length > 0 && recentTimestamps[0] < cutoff) {
      recentTimestamps.shift();
    }
    const nextKpm = Math.round((recentTimestamps.length * 60000) / KPM_WINDOW_MS);
    if (nextKpm !== kpm.value) {
      kpm.value = nextKpm;
      audioEngine.updateTypingKpm(nextKpm);
    }
  }
  // 仅在存在活跃连击或 KPM 衰减时继续运行 RAF，静止后 0% CPU 休眠
  if (combo.value > 0 || kpm.value > 0) {
    rafId = requestAnimationFrame(tickFrame);
  }
}

function handleSoundButtonClick(ev: MouseEvent) {
  if (ev.shiftKey) {
    quickSoundOpen.value = false;
    toggleMuteShortcut();
    return;
  }
  if (quickSoundOpen.value) {
    quickSoundOpen.value = false;
    return;
  }
  void cycleSoundMode();
}

function handleSoundButtonAuxClick(ev: MouseEvent) {
  if (ev.button === 1) {
    quickSoundOpen.value = false;
    toggleMuteShortcut();
  }
}

function toggleQuickSoundMenu() {
  quickSoundOpen.value = !quickSoundOpen.value;
}

async function pickQuickSoundMode(mode: SoundMode) {
  quickSoundOpen.value = false;
  await selectSoundMode(mode);
}

async function cycleSoundMode() {
  const available = customPack.value
    ? SOUND_ORDER
    : SOUND_ORDER.filter((m) => m !== "pack");
  const curIdx = available.indexOf(soundMode.value);
  const next = available[(curIdx + 1) % available.length];
  soundMode.value = next;
  flashSoundToast(
    next === "pack" && customPack.value
      ? `真实采样 · ${customPack.value.name}`
      : smartAntiClash.value && next === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
        ? "爵士(放歌自动避让)"
        : SOUND_META[next].full
  );
  persistPrefs();
  if (next !== "mute") {
    lastActiveSound.value = next;
    if (volume.value === 0) volume.value = 0.45;
    const playMode: SoundMode =
      smartAntiClash.value && next === "synth" && (mediaInfo.value.isPlaying || spectrumActive.value)
        ? "topre"
        : next;
    if (isBuiltinSamplePreset(playMode)) {
      await audioEngine.preloadBuiltinPreset(playMode);
    }
    const previewKind: KeyKind = playMode === "zen" || playMode === "synth" ? "enter" : "char";
    audioEngine.play(previewKind, playMode, volume.value, Math.max(1, combo.value), 0);
    if (keyUpSound.value && playMode !== "synth") {
      window.setTimeout(() => {
        audioEngine.playRelease(previewKind, playMode, volume.value, 0);
      }, 72);
    }
    if (playMode === "synth") {
      currentChord.value = audioEngine.getCurrentChordName();
    }
  }
}

function toggleMuteShortcut() {
  if (soundMode.value === "mute") {
    soundMode.value = lastActiveSound.value;
    if (volume.value === 0) volume.value = 0.45;
    audioEngine.playEarcon("unmute", volume.value);
    const playMode: SoundMode = isAntiClashingNow.value ? "topre" : soundMode.value;
    audioEngine.play("char", playMode, volume.value, Math.max(1, combo.value), 0);
  } else {
    lastActiveSound.value = soundMode.value;
    soundMode.value = "mute";
    audioEngine.playEarcon("mute", Math.max(0.25, volume.value));
  }
  persistPrefs();
  flashVolumeHud();
}

async function toggleClickThrough() {
  await invoke("set_click_through", { enabled: !clickThrough.value });
}

async function openContextMenu() {
  await invoke("show_context_menu", { compact: compactMode.value, ghost: ghostMode.value });
}

async function handleCloseButton(ev: MouseEvent) {
  if (ev.shiftKey) {
    await invoke("quit_app");
  } else {
    await invoke("hide_to_tray");
  }
}

function onLocalKeydown(ev: KeyboardEvent) {
  if (ev.key === "Escape" && quickSoundOpen.value) {
    quickSoundOpen.value = false;
    return;
  }
  if (ev.code === "Space" && showStats.value) {
    const tag = (ev.target as HTMLElement | null)?.tagName;
    if (tag !== "INPUT" && tag !== "TEXTAREA") {
      if (statsPanelRef.value?.handleSpaceSync()) {
        ev.preventDefault();
        return;
      }
    }
  }
  if (ev.key === "Escape" && showStats.value) {
    if (statsPanelRef.value?.handleEscape()) {
      return;
    }
    void toggleStatsDrawer();
  } else if (ev.ctrlKey && ev.key.toLowerCase() === "q") {
    ev.preventDefault();
    void invoke("quit_app");
  }
}

function onMouseEnterRoot() {
  isHovered.value = true;
  hoverEnteredAt = performance.now();
  isIdleDimmed.value = false;
}

function onMouseLeaveRoot() {
  isHovered.value = false;
  hoverEnteredAt = 0;
  quickSoundOpen.value = false;
  lastActivityWallMs = Math.max(lastActivityWallMs, Date.now() - IDLE_DIM_MS + 4000);
}

function applySystemQuietAudio(nextMicMuted: boolean, nextScreenLocked: boolean) {
  const wasQuiet = micMuted.value || screenLocked.value;
  const wasLocked = screenLocked.value;
  micMuted.value = nextMicMuted;
  screenLocked.value = nextScreenLocked;
  const isQuiet = nextMicMuted || nextScreenLocked;

  if (isQuiet && !wasQuiet) {
    if (ambienceMode.value !== "off") {
      ambienceBeforeQuiet = ambienceMode.value;
      audioEngine.setAmbience("off", 0);
    }
  } else if (!isQuiet && wasQuiet) {
    if (ambienceBeforeQuiet && ambienceMode.value === ambienceBeforeQuiet) {
      audioEngine.setAmbience(ambienceMode.value, ambienceVolume.value);
    }
    ambienceBeforeQuiet = null;
  }

  if (nextScreenLocked && !wasLocked) {
    if (focusTapeRunning.value && !focusTapePaused.value) {
      focusTapePaused.value = true;
      tapeAutoPausedByLock = true;
    }
  } else if (!nextScreenLocked && wasLocked) {
    if (tapeAutoPausedByLock && focusTapeRunning.value && focusTapePaused.value) {
      tapeAutoPausedByLock = false;
      flashSoundToast("锁屏期间已自动暂停专注磁带");
    } else {
      tapeAutoPausedByLock = false;
    }
  }
}

async function applySceneFromMenu(id: ScenePresetId) {
  await applyScenePreset(id, "main");
  reloadFromSharedPrefs(false);
  const item = SCENE_PRESETS.find((p) => p.id === id);
  flashSoundToast(`场景已切至 · ${item?.title ?? id}`);
}

function syncAudioFeedbackState() {
  void invoke("set_audio_feedback_state", {
    ambienceActive: ambienceMode.value !== "off" && !micMuted.value && !screenLocked.value,
    keySoundActive: soundMode.value !== "mute" && volume.value > 0.01 && !micMuted.value,
    spectrumNeeded: !ghostMode.value,
    isMuted: soundMode.value === "mute",
    darkTheme: !isLight.value,
  }).catch(() => {
    // ignore
  });
}

watch(isLight, () => {
  syncAudioFeedbackState();
});

watch([ambienceMode, soundMode, () => volume.value > 0.01, ghostMode, micMuted, screenLocked], () => {
  syncAudioFeedbackState();
});

// 声学智能联动：音乐播放或系统音频频谱活跃时自动触发敲键 Ducking 柔退
watch(
  () => mediaInfo.value.isPlaying || spectrumActive.value,
  (active) => {
    audioEngine.setMusicActive(active);
  },
  { immediate: true }
);

onMounted(async () => {
  themeMediaQuery = window.matchMedia("(prefers-color-scheme: light)");
  systemPrefersLight.value = themeMediaQuery.matches;
  themeMediaQueryListener = (event) => {
    systemPrefersLight.value = event.matches;
  };
  themeMediaQuery.addEventListener("change", themeMediaQueryListener);
  syncAudioFeedbackState();
  window.addEventListener("keydown", onLocalKeydown);
  window.addEventListener("resize", onWindowResize);
  window.addEventListener("beforeunload", flushPersistToday);

  await syncHudWindowSize(true);

  // 歌词进度 ticker 改为按需启停（由 applyMediaUpdate -> syncLyricTicker 控制，暂停/无播放时零唤醒）
  syncLyricTicker();

  // 1 秒心流、磁带倒计时、Agent 算力统计与人机接力心流保活、礼貌二次提醒与空闲淡隐判定
  flowTimerId = window.setInterval(() => {
    const nowWall = Date.now();
    const idleMs = nowWall - lastActivityWallMs;
    const activeWorkingCount = visibleAgentChannels.value.filter(
      (c) => c.state === "working"
    ).length;

    if (activeWorkingCount > 0 && !screenLocked.value) {
      ensureTodayBucket();
      recordAgentWorkingSecond(todayRecord.value, activeWorkingCount);
      if ((todayRecord.value.agent?.workingSeconds ?? 0) % 15 === 0) {
        persistToday();
      }
    }

    // 礼貌二次提醒：等待确认超过 90 秒仍未处理时轻敲一次温和提示音（每条事件最多补提醒一次）
    if (signalEnabled.value && signalSound.value && !micMuted.value && !screenLocked.value) {
      for (const ch of visibleAgentChannels.value) {
        if (ch.state !== "attention") continue;
        const remindKey = `${ch.id}:${ch.updatedAtMs}`;
        if (
          !remindedAttentionKeys.has(remindKey) &&
          nowWall - (ch.startedAtMs || ch.updatedAtMs) >= AGENT_ATTENTION_REMIND_MS
        ) {
          remindedAttentionKeys.add(remindKey);
          if (remindedAttentionKeys.size > 32) {
            remindedAttentionKeys.clear();
            remindedAttentionKeys.add(remindKey);
          }
          isIdleDimmed.value = false;
          audioEngine.playSignalChime(
            "attention",
            Math.max(0.24, volume.value * 0.72),
            getPlatformBrand(ch.source).pitchRatio
          );
          break;
        }
      }
    }

    if (focusTapeRunning.value && !focusTapePaused.value) {
      if (focusTapeRemaining.value > 1) {
        focusTapeRemaining.value -= 1;
      } else {
        focusTapeRunning.value = false;
        focusTapePaused.value = false;
        focusTapeRemaining.value = focusTapeMins.value * 60;
        focusTapeBreakOffer.value = true;
        ensureTodayBucket();
        todayRecord.value.completedTapes += 1;
        lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
        persistToday();
        if (ambienceMode.value !== "off") {
          ambienceMode.value = "off";
          audioEngine.setAmbience("off", ambienceVolume.value);
        }
        showOledBanner(`磁带 ${focusTapeMins.value}m 完成 · 歇 5 分钟`, 6000);
        if (soundMode.value !== "mute") {
          audioEngine.playEarcon("tape_done", Math.max(0.38, volume.value));
        }
      }
    } else if (focusBreakRunning.value) {
      if (focusBreakRemaining.value > 1) {
        focusBreakRemaining.value -= 1;
      } else {
        focusBreakRunning.value = false;
        focusBreakRemaining.value = 5 * 60;
        showOledBanner("5m 休整完毕 · 准备下一卷", 4500);
        if (soundMode.value !== "mute" && !micMuted.value && !screenLocked.value) {
          audioEngine.playEarcon("unmute", Math.max(0.32, volume.value));
        }
      }
    }

    if (
      autoDim.value &&
      !isHovered.value &&
      !showStats.value &&
      combo.value === 0 &&
      !spectrumActive.value &&
      !focusTapeRunning.value &&
      visibleAgentChannels.value.length === 0
    ) {
      if (idleMs >= IDLE_DIM_MS) {
        isIdleDimmed.value = true;
      }
    }

    // 人机接力心流保活：等待 Agent 执行期间（3 分钟内有键鼠活动且未锁屏）不判定心流断档
    const relayFlowActive =
      activeWorkingCount > 0 && !screenLocked.value && idleMs <= AGENT_RELAY_FLOW_WINDOW_MS;

    if (!hasKeyActivity && !relayFlowActive) return;

    if (idleMs <= FLOW_IDLE_BREAK_MS || relayFlowActive) {
      sessionFlowSecs.value += 1;
      if (mediaInfo.value.isPlaying && mediaInfo.value.title) {
        recordTrackSecond(
          todayRecord.value,
          mediaInfo.value.title,
          mediaInfo.value.artist,
          sessionFlowSecs.value >= FLOW_WARMUP_SECS
        );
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
          if (soundMode.value !== "mute" && !micMuted.value && !screenLocked.value) {
            audioEngine.playGoalReached(volume.value);
          }
          persistToday();
        } else if (sessionFlowSecs.value % 15 === 0) {
          persistToday();
        }
      }

      if (
        restRemindMins.value > 0 &&
        sessionFlowSecs.value >= restRemindMins.value * 60 &&
        !restRemindedThisSession
      ) {
        restRemindedThisSession = true;
        showOledBanner(`已专注 ${restRemindMins.value}m · 歇一会`, 6000);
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
    hotkeyMode.value = status.hotkeyMode;
    if (typeof status.proximityDodge === "boolean") {
      proximityDodge.value = status.proximityDodge;
    }
    applySystemQuietAudio(Boolean(status.micMuted), Boolean(status.screenLocked));
    syncAudioFeedbackState();
  } catch {
    // ignore
  }

  try {
    applyMediaUpdate(await invoke<MediaInfo>("get_media_info"));
  } catch {
    // ignore
  }

  // 启动时按需静默预热当前选中的内置真实录音轴体，确保第一下敲键即刻 100% 真实录音
  if (isBuiltinSamplePreset(soundMode.value)) {
    void audioEngine.preloadBuiltinPreset(soundMode.value);
  } else if (soundMode.value === "synth" && smartAntiClash.value) {
    void audioEngine.preloadBuiltinPreset("topre");
  }

  void audioEngine.initSavedPack().then((summary) => {
    customPack.value = summary;
    if (!summary && soundMode.value === "pack") {
      soundMode.value = "thock";
      lastActiveSound.value = "thock";
      persistPrefs();
    }
  });

  unlisteners.push(
    await listen<KeyPulsePayload>("key-pulse", (ev) => {
      onKeyPulse(ev.payload.kind, ev.payload.category ?? "other", ev.payload.pan ?? 0);
    })
  );
  unlisteners.push(
    await listen<KeyReleasePayload>("key-release", (ev) => {
      onKeyRelease(ev.payload.kind, ev.payload.pan ?? 0);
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

      // 直接写 CSS 变量驱动歌词低音微脉冲与胶囊 5 柱实时均衡器，完全绕过 Vue 响应式零重渲染开销
      const el = chassisRef.value;
      if (!el) return;
      if (!ev.payload.active || ev.payload.bands.length === 0) {
        if (smoothBeatEnergy > 0 || smoothVocalEnergy > 0 || lastWrittenBeat !== 0) {
          smoothBeatEnergy = 0;
          smoothVocalEnergy = 0;
          lastWrittenBeat = 0;
          lastWrittenVocal = 0;
          el.style.setProperty("--beat-energy", "0");
          el.style.setProperty("--vocal-energy", "0");
          for (let k = 0; k < 5; k++) {
            lastWrittenEq[k] = 0;
            el.style.setProperty(`--eq${k}`, "0");
          }
        }
        return;
      }
      const b = ev.payload.bands;
      const bassRaw = ((b[0] ?? 0) + (b[1] ?? 0) + (b[2] ?? 0) + (b[3] ?? 0)) / 400;
      let vocalSum = 0;
      for (let i = 6; i <= 13; i++) vocalSum += b[i] ?? 0;
      const vocalRaw = vocalSum / 800;

      smoothBeatEnergy =
        bassRaw > smoothBeatEnergy
          ? smoothBeatEnergy * 0.35 + bassRaw * 0.65
          : smoothBeatEnergy * 0.78 + bassRaw * 0.22;
      smoothVocalEnergy =
        vocalRaw > smoothVocalEnergy
          ? smoothVocalEnergy * 0.4 + vocalRaw * 0.6
          : smoothVocalEnergy * 0.8 + vocalRaw * 0.2;

      // 变化阈值跳过（< 0.025 不写 CSS 变量），减少双径向渐变层与 5 柱 EQ 的无效重绘
      if (Math.abs(smoothBeatEnergy - lastWrittenBeat) >= 0.025) {
        lastWrittenBeat = smoothBeatEnergy;
        el.style.setProperty("--beat-energy", smoothBeatEnergy.toFixed(2));
      }
      if (Math.abs(smoothVocalEnergy - lastWrittenVocal) >= 0.025) {
        lastWrittenVocal = smoothVocalEnergy;
        el.style.setProperty("--vocal-energy", smoothVocalEnergy.toFixed(2));
      }

      // 5 柱迷你均衡器采样频段（仅在紧凑胶囊态可见时写入，标准态跳过 5 次无效 DOM 写操作）
      if (compactMode.value) {
        const eqPick = [1, 4, 8, 12, 16];
        for (let k = 0; k < 5; k++) {
          const v = Math.min(1, Math.max(0, (b[eqPick[k]] ?? 0) / 100));
          if (Math.abs(v - lastWrittenEq[k]) >= 0.03) {
            lastWrittenEq[k] = v;
            el.style.setProperty(`--eq${k}`, v.toFixed(2));
          }
        }
      }
    })
  );
  unlisteners.push(
    await listen<InteractionStatusPayload>("interaction-status", (ev) => {
      const prevLocked = clickThrough.value;
      clickThrough.value = ev.payload.clickThrough;
      altOverride.value = ev.payload.altOverride;
      codeOnly.value = ev.payload.codeOnly;
      autostart.value = ev.payload.autostart;
      hotkeyMode.value = ev.payload.hotkeyMode;
      if (typeof ev.payload.proximityDodge === "boolean") {
        proximityDodge.value = ev.payload.proximityDodge;
      }
      applySystemQuietAudio(Boolean(ev.payload.micMuted), Boolean(ev.payload.screenLocked));
      if (prevLocked !== ev.payload.clickThrough) {
        if (soundMode.value !== "mute" && !micMuted.value) {
          audioEngine.playEarcon(ev.payload.clickThrough ? "lock" : "unlock", volume.value);
        }
        if (ev.payload.clickThrough) {
          triggerContextualHint("clickthrough", "穿透已开 · 长按 Alt 可临时拖动", 4000);
        }
      }
    })
  );
  unlisteners.push(
    await listen<ScenePresetId>("ctx-apply-scene", (ev) => {
      if (ev.payload === "deep_code" || ev.payload === "music_flow" || ev.payload === "silent_log") {
        void applySceneFromMenu(ev.payload);
      }
    })
  );
  unlisteners.push(
    await listen<boolean>("cursor-proximity", (ev) => {
      cursorNearWidget.value = Boolean(ev.payload);
    })
  );
  unlisteners.push(
    await listen<AgentSignalsPayload>("agent-signals-updated", (ev) => {
      const payload = ev.payload;
      agentChannels.value = Array.isArray(payload?.channels) ? payload.channels : [];
      const nextState = payload?.transitionedTo;
      if (payload?.changedSource && nextState) {
        ensureTodayBucket();
        recordAgentTransition(
          todayRecord.value,
          payload.changedSource,
          nextState,
          agentChannels.value.length
        );
        lifetimeSummary.value = mergeLifetimeSummary(pastLifetimeBase, todayRecord.value);
        persistToday();
      }
      if (!signalEnabled.value) return;
      if (
        payload?.changedSource &&
        (nextState === "attention" || nextState === "done" || nextState === "error")
      ) {
        isIdleDimmed.value = false;
        lastActivityWallMs = Date.now();
        signalToastText.value = formatSignalToast(
          payload.changedSource,
          nextState,
          payload.changedLabel
        );
        if (signalToastTimer !== null) window.clearTimeout(signalToastTimer);
        signalToastTimer = window.setTimeout(() => {
          signalToastText.value = null;
        }, 4500);
        if (signalSound.value && !micMuted.value && !screenLocked.value) {
          audioEngine.playSignalChime(
            nextState,
            volume.value,
            getPlatformBrand(payload.changedSource).pitchRatio
          );
        }
      }
    })
  );
  void invoke<SignalStatusPayload>("get_signal_status")
    .then((st) => {
      if (Array.isArray(st?.channels)) {
        agentChannels.value = st.channels;
      }
    })
    .catch(() => undefined);
  unlisteners.push(
    await listen<PrefsChangedPayload>("prefs-changed", (ev) => {
      if (ev.payload?.sender === "main") return;
      reloadFromSharedPrefs(Boolean(ev.payload?.statsChanged));
    })
  );
  unlisteners.push(
    await listen("ctx-toggle-ghost", () => {
      void toggleGhostMode();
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
      void cycleSoundMode();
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
    await listen<boolean>("hud-drag-state", (ev) => {
      isHudDragging.value = Boolean(ev.payload);
      if (!ev.payload) {
        clearPendingDrag();
      }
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
  unlisteners.push(
    await listen("dpi-changed", () => {
      void syncHudWindowSize(true);
    })
  );
});

onBeforeUnmount(() => {
  clearPendingDrag();
  flushPersistToday();
  window.removeEventListener("keydown", onLocalKeydown);
  window.removeEventListener("resize", onWindowResize);
  window.removeEventListener("beforeunload", flushPersistToday);
  if (rafId !== 0) cancelAnimationFrame(rafId);
  audioEngine.dispose();
  if (lyricsAbort) lyricsAbort.abort();
  if (flowTimerId !== null) window.clearInterval(flowTimerId);
  if (lyricTickerId !== null) window.clearInterval(lyricTickerId);
  if (contextHintTimer !== null) window.clearTimeout(contextHintTimer);
  if (bumpTimer !== null) window.clearTimeout(bumpTimer);
  if (milestoneTimer !== null) window.clearTimeout(milestoneTimer);
  if (lyricMilestoneTimer !== null) window.clearTimeout(lyricMilestoneTimer);
  if (soundToastTimer !== null) window.clearTimeout(soundToastTimer);
  if (signalToastTimer !== null) window.clearTimeout(signalToastTimer);
  if (volTimer !== null) window.clearTimeout(volTimer);
  if (themeMediaQuery && themeMediaQueryListener) {
    themeMediaQuery.removeEventListener("change", themeMediaQueryListener);
  }
  if (snapTimer !== null) window.clearTimeout(snapTimer);
  if (resizeSyncTimer !== null) window.clearTimeout(resizeSyncTimer);
  if (vuPeakHoldTimer !== null) window.clearTimeout(vuPeakHoldTimer);
  if (vuPeakDecayTimer !== null) window.clearInterval(vuPeakDecayTimer);
  for (const un of unlisteners) un();
});

function dismissAgentSignal(channelId: string) {
  signalToastText.value = null;
  void invoke("dismiss_agent_signal", { source: channelId }).catch(() => undefined);
}

async function focusAgentSignal(ch: AgentSignalChannel) {
  signalToastText.value = null;
  try {
    const focused = await invoke<boolean>("focus_agent_signal", { channelId: ch.id });
    if (!focused && ch.state === "working") {
      flashSoundToast(`未找到 ${formatSignalSourceName(ch.source)} 窗口`);
    }
  } catch {
    dismissAgentSignal(ch.id);
  }
}

function vuCellClass(index: number): string {
  if (index < vuLitCount.value) {
    if (index >= 6) {
      return isLight.value
        ? "bg-rose-500"
        : "bg-rose-500 shadow-[0_0_5px_rgba(244,63,94,0.55)]";
    }
    if (index >= 4) {
      return isLight.value
        ? "bg-[#ff5500]"
        : "bg-amber-400 shadow-[0_0_5px_rgba(251,191,36,0.45)]";
    }
    return isLight.value
      ? "bg-zinc-800"
      : "bg-emerald-400 shadow-[0_0_5px_rgba(52,211,153,0.45)]";
  }
  if (index === vuPeakIdx.value && vuPeakIdx.value >= 0) {
    if (index >= 6) return "bg-rose-500/80";
    if (index >= 4) return isLight.value ? "bg-[#ff5500]/75" : "bg-amber-400/80";
    return isLight.value ? "bg-zinc-700/70" : "bg-emerald-400/75";
  }
  return isLight.value ? "bg-black/[0.10]" : "bg-white/[0.10]";
}
</script>

<template>
  <!-- 顶部主控区滚轮调节敲键音量（悬停 250ms 防误触） + 右键原生菜单 + 空闲/穿透/光标避让平滑透明度 -->
  <div
    class="group h-full w-full select-none transition-opacity"
    :class="[
      ghostMode ? 'p-0' : 'p-[5px]',
      isHudDragging ? '!cursor-grabbing' : '',
      cursorNearWidget && clickThrough && !altOverride
        ? 'duration-150'
        : effectiveDimmed
          ? 'duration-500'
          : 'duration-200',
    ]"
    :style="rootOpacityStyle"
    @pointerdown="onRootPointerDown"
    @dragstart.prevent
    @mouseenter="onMouseEnterRoot"
    @mouseleave="onMouseLeaveRoot"
    @contextmenu.prevent="openContextMenu"
  >
    <!-- 0. 空气浮层态（340×50 无底框纯词/微波形，极致空气化零遮挡） -->
    <GhostOverlay
      v-if="ghostMode"
      :has-live-lyrics="hasLiveLyricsView"
      :lyric-snap="lyricSnap"
      :lyric-style="lyricStyle"
      :accent-hex="panelAccent.hex"
      :light="isLight"
      :is-playing="mediaInfo.isPlaying"
      :now-playing-line="nowPlayingLine"
      :milestone-flash="lyricMilestoneFlash"
      :get-lyric-clock="getLyricClockSecs"
      :sync-version="lyricSyncVersion"
      :combo="combo"
      :kpm="kpm"
      :bottom-rail-pct="bottomRailPct"
      :toast-text="transientOverlay"
      :focus-tape-running="focusTapeRunning"
      :focus-tape-paused="focusTapePaused"
      :focus-tape-clock="formatClock(focusTapeRemaining)"
      :dragging="isHudDragging"
      :agent-signals="visibleAgentChannels"
      @wheel.prevent="onWheelVolume"
      @exit-ghost="toggleGhostMode"
      @focus-signal="focusAgentSignal"
      @dismiss-signal="dismissAgentSignal"
    />

    <!-- 单一雕塑感一体化机身（曜石黑 / 暖白陶双材质统一视觉语言 + 专辑双色弥散氛围光） -->
    <div
      v-else
      ref="chassisRef"
      class="relative flex h-full w-full flex-col overflow-hidden"
      :class="[
        compactMode ? 'rounded-[14px]' : 'rounded-[16px]',
        isLight ? 'surface-field' : 'surface-obsidian',
        isHudDragging
          ? 'cursor-grabbing transition-none'
          : 'cursor-grab transition-[box-shadow,border-color] duration-150 active:cursor-grabbing',
        altOverride
          ? 'ring-2 ring-amber-400/90'
          : snapPulse
            ? isLight
              ? 'ring-1 ring-black/35'
              : 'ring-1 ring-white/55'
            : '',
      ]"
      :style="chassisSignalStyle"
    >
      <!-- Codex 风格顶部 2px 流光扫描轨（区分各平台品牌色，余光一眼感知） -->
      <div
        v-if="primaryAgentChannel"
        class="signal-shimmer-track"
        :style="{ '--signal-color': chassisSignalColor }"
      >
        <span
          :class="
            primaryAgentChannel.state === 'working'
              ? 'signal-shimmer-beam'
              : primaryAgentChannel.state === 'attention' || primaryAgentChannel.state === 'error'
                ? 'signal-shimmer-pulse'
                : 'signal-shimmer-solid'
          "
        />
      </div>
      <!-- 专辑封面双色弥散流光底层（仅放歌且未淡隐时激活，纯 GPU 合成） -->
      <div
        v-if="ambientAuraColors && !effectiveDimmed"
        class="ambient-aura"
        :class="isLight ? 'ambient-aura-light' : 'ambient-aura-dark'"
        :style="{
          '--aura-primary': ambientAuraColors.primary,
          '--aura-secondary': ambientAuraColors.secondary,
        }"
      />

      <!-- 1. 进化版双行 Apple Music 灵动歌词胶囊（324×52：旋转黑胶封面 + 零裁切动态歌词 + 5 柱实时均衡器 + 连击） -->
      <div
        v-if="compactMode"
        class="group/mini relative z-10 flex h-full w-full items-center gap-2.5 px-3"
        :title="`任意处拖拽（按住 Shift 禁用磁吸）· 双击${hotkeyPrefixLabel ? `或 ${hotkeyPrefixLabel}+P ` : ''}展开标准仪表 · 滚轮调敲键音量`"
        @dblclick.stop="toggleCompactMode"
        @wheel.prevent="onWheelVolume"
      >
        <!-- Agent 信号接管态（等待确认 / 已完成 / 报错，或未放歌词时执行中）：整颗灵动胶囊直接变身 Codex 风格平台任务条 -->
        <div
          v-if="hasAgentStageTakeover && !volumeHudVisible"
          class="relative z-10 flex h-full w-full items-center pr-2"
        >
          <SignalLedStrip
            :channels="visibleAgentChannels"
            :light="isLight"
            variant="capsule"
            @focus="focusAgentSignal"
            @dismiss="dismissAgentSignal"
          />
        </div>

        <template v-else>
        <!-- 左侧：放歌时显示缓慢旋转的迷你黑胶唱片（带斜纹反光与专辑微光晕）；无歌时显示连击数 -->
        <div
          v-if="mediaInfo.coverDataUrl && (mediaInfo.isPlaying || spectrumActive)"
          class="pointer-events-none relative h-[32px] w-[32px] shrink-0 overflow-hidden rounded-full border transition-shadow duration-500"
          :style="
            mediaInfo.isPlaying
              ? { boxShadow: `0 0 11px -1px ${panelAccent.hex}55` }
              : undefined
          "
          :class="isLight ? 'border-black/[0.16]' : 'border-white/[0.20]'"
        >
          <img
            :src="mediaInfo.coverDataUrl"
            alt=""
            draggable="false"
            class="vinyl-spin h-full w-full scale-[1.16] object-cover"
            :class="mediaInfo.isPlaying ? '' : 'vinyl-paused'"
          />
          <span class="vinyl-sheen pointer-events-none absolute inset-0 rounded-full" />
          <span
            class="pointer-events-none absolute top-1/2 left-1/2 h-[6.5px] w-[6.5px] -translate-x-1/2 -translate-y-1/2 rounded-full border"
            :class="
              isLight
                ? 'border-black/25 bg-[#efede7]'
                : 'border-white/30 bg-[#12141a]'
            "
          />
        </div>
        <div
          v-else
          class="pointer-events-none flex shrink-0 items-baseline gap-0.5 transition-transform duration-75"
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

        <!-- 中间：优先提示 -> 零裁切动态双行歌词 -> 无歌词放歌时微频谱+歌名 -> 纯敲键频谱 -->
        <div class="relative flex h-[38px] min-w-0 flex-1 flex-col justify-center">
          <span
            v-if="soundToastText"
            class="pointer-events-none truncate text-[11px] leading-none font-semibold"
            :style="{ color: panelAccent.hex }"
          >
            {{ soundToastText }}
          </span>

          <div
            v-else-if="hasLiveLyricsView"
            class="pointer-events-none h-full w-full transition-opacity duration-200"
            :class="mediaInfo.isPlaying ? 'opacity-100' : 'opacity-65'"
          >
            <LyricStage
              :snap="lyricSnap"
              :style-mode="lyricStyle"
              :accent-hex="panelAccent.hex"
              :light="isLight"
              :is-playing="mediaInfo.isPlaying"
              :now-playing-line="nowPlayingLine"
              :milestone-flash="lyricMilestoneFlash"
              :get-lyric-clock="getLyricClockSecs"
              :sync-version="lyricSyncVersion"
              size="pill"
            />
          </div>

          <div
            v-else-if="nowPlayingLine && (mediaInfo.isPlaying || combo === 0)"
            class="pointer-events-none flex flex-col justify-center transition-opacity duration-200"
            :class="mediaInfo.isPlaying ? 'opacity-100' : 'opacity-65'"
          >
            <span
              class="font-lyric truncate text-[12px] leading-[18px] font-bold"
              :class="isLight ? 'text-zinc-900' : 'text-zinc-100'"
            >
              {{ mediaInfo.title }}
            </span>
            <span
              v-if="mediaInfo.artist"
              class="truncate text-[9.5px] leading-[14px] font-medium"
              :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
            >
              {{ mediaInfo.artist }}
            </span>
          </div>

          <div v-else class="pointer-events-none h-[22px] w-full">
            <PulseScope
              ref="scopeRef"
              :accent-hex="accent.hex"
              :active="combo > 0"
              :light="isLight"
              :viz-mode="vizMode"
            />
          </div>

          <!-- 悬停灵动胶囊：右侧优雅浮现半透明毛玻璃微控条（拖拽中自动退隐不挡视野，且空白渐变处仍可拖） -->
          <div
            v-if="mediaInfo.hasSession && !isHudDragging"
            class="pointer-events-none absolute inset-y-0 right-0 z-10 flex items-center pl-4 opacity-0 transition-all duration-150 group-hover/mini:pointer-events-auto group-hover/mini:opacity-100"
            :style="{
              background: isLight
                ? 'linear-gradient(90deg, transparent 0%, rgba(239,237,231,0.92) 22%, rgba(239,237,231,0.98) 100%)'
                : 'linear-gradient(90deg, transparent 0%, rgba(18,20,26,0.90) 22%, rgba(18,20,26,0.98) 100%)',
            }"
            @dblclick.stop
          >
            <div
              class="flex items-center gap-0.5 rounded-full border px-1 py-0.5 shadow-xs"
              :class="
                isLight
                  ? 'border-black/[0.08] bg-white/85'
                  : 'border-white/[0.10] bg-white/[0.07]'
              "
            >
              <button
                type="button"
                class="tactile-btn flex h-5 w-5 items-center justify-center rounded-full"
                :class="isLight ? 'text-zinc-800 hover:bg-black/10' : 'text-zinc-200 hover:bg-white/15'"
                title="上一首"
                @click.stop="handleMediaPrev"
              >
                <SkipBack class="h-3 w-3" />
              </button>
              <button
                type="button"
                class="tactile-btn flex h-5 w-5 items-center justify-center rounded-full"
                :class="isLight ? 'bg-zinc-900 text-white' : 'bg-white text-zinc-950'"
                :title="mediaInfo.isPlaying ? '暂停' : '播放'"
                @click.stop="handleMediaPlayPause"
              >
                <Pause v-if="mediaInfo.isPlaying" class="h-3 w-3" />
                <Play v-else class="h-3 w-3 translate-x-[0.5px]" />
              </button>
              <button
                type="button"
                class="tactile-btn flex h-5 w-5 items-center justify-center rounded-full"
                :class="isLight ? 'text-zinc-800 hover:bg-black/10' : 'text-zinc-200 hover:bg-white/15'"
                title="下一首"
                @click.stop="handleMediaNext"
              >
                <SkipForward class="h-3 w-3" />
              </button>
              <button
                type="button"
                class="tactile-btn flex h-5 w-5 items-center justify-center rounded-full"
                :class="isLight ? 'text-zinc-600 hover:bg-black/10 hover:text-zinc-950' : 'text-zinc-400 hover:bg-white/15 hover:text-white'"
                title="展开歌词与音乐控制台"
                @click.stop="toggleStatsDrawer"
              >
                <BarChart3 class="h-2.5 w-2.5" />
              </button>
            </div>
          </div>
        </div>

        <!-- 右侧：Agent 通道 LED + 5 柱实时迷你音频均衡器 + 专注磁带微点 + 精巧连击数 / 音量 -->
        <div class="mr-[6px] flex shrink-0 items-center gap-1.5">
          <SignalLedStrip
            v-if="visibleAgentChannels.length > 0 && !volumeHudVisible"
            :channels="visibleAgentChannels"
            :light="isLight"
            variant="pill"
            @focus="focusAgentSignal"
            @dismiss="dismissAgentSignal"
          />
          <button
            v-if="(mediaInfo.isPlaying || spectrumActive) && !volumeHudVisible"
            type="button"
            class="tactile-btn flex h-[22px] items-end gap-[2px] rounded-[6px] px-1 py-1 transition-colors"
            :class="isLight ? 'hover:bg-black/[0.06]' : 'hover:bg-white/[0.09]'"
            :title="
              hasLiveLyricsView
                ? `点击切换歌词动效（当前：${LYRIC_STYLE_META[lyricStyle].full}）`
                : '实时音频均衡器'
            "
            @click.stop="hasLiveLyricsView ? cycleLyricStyle() : undefined"
            @dblclick.stop
          >
            <span
              v-for="k in 5"
              :key="k"
              class="mini-eq-bar"
              :style="{
                backgroundColor: panelAccent.hex,
                '--eq': `var(--eq${k - 1}, 0)`,
              }"
            />
          </button>

          <span
            v-if="volumeHudVisible"
            class="font-tech flex shrink-0 items-center gap-1 text-[9.5px] font-semibold"
            :style="{ color: panelAccent.hex }"
          >
            <Keyboard class="h-2.5 w-2.5 shrink-0" />
            {{ soundMode === "mute" ? "静音" : `${Math.round(volume * 100)}%` }}
          </span>
          <span
            v-else-if="focusTapeRunning && !mediaInfo.isPlaying && !spectrumActive"
            class="font-tech pointer-events-none flex shrink-0 items-center gap-1 text-[10px] leading-none font-semibold"
            :class="focusTapePaused ? 'text-amber-500' : 'text-rose-500'"
            :title="focusTapePaused ? '专注磁带已暂停' : '专注磁带录制中'"
          >
            <span
              class="h-1.5 w-1.5 rounded-full"
              :class="focusTapePaused ? 'bg-amber-500' : 'animate-pulse bg-rose-500'"
            />
            {{ formatClock(focusTapeRemaining) }}
          </span>
          <span
            v-else-if="mediaInfo.coverDataUrl && (mediaInfo.isPlaying || spectrumActive)"
            class="font-num pointer-events-none flex shrink-0 items-center gap-1 text-[12.5px] leading-none font-bold"
            :style="{ color: combo > 0 ? accent.hex : undefined }"
            :class="combo > 0 ? '' : isLight ? 'text-zinc-400' : 'text-zinc-500'"
          >
            <span
              v-if="focusTapeRunning"
              class="h-1.5 w-1.5 rounded-full"
              :class="focusTapePaused ? 'bg-amber-500' : 'animate-pulse bg-rose-500'"
              :title="`专注磁带剩余 ${formatClock(focusTapeRemaining)}`"
            />
            ×{{ combo }}
          </span>
        </div>
        </template>

        <!-- 悬停浮现角标关闭微钮（贴最右上角且右侧预留净空，绝不压盖连击数字或均衡器） -->
        <button
          type="button"
          class="absolute top-[3px] right-[3px] z-20 flex h-[14px] w-[14px] items-center justify-center rounded-full opacity-0 transition-opacity duration-150 group-hover:opacity-100"
          :class="
            isLight
              ? 'bg-[#e6e4dc]/92 text-zinc-600 shadow-xs hover:bg-zinc-900 hover:text-white'
              : 'bg-[#1c1f27]/92 text-zinc-400 ring-1 ring-white/12 hover:bg-white/20 hover:text-white'
          "
          title="隐藏到托盘（Shift+点击退出）"
          @click.stop="handleCloseButton"
          @dblclick.stop
        >
          <X class="h-2 w-2" />
        </button>

        <div
          class="pointer-events-none absolute right-4 bottom-[2px] left-4 h-[2px] overflow-hidden rounded-full"
          :class="isLight ? 'bg-black/[0.06]' : 'bg-white/[0.08]'"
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

      <!-- 2. 标准音乐节律台（388×98 -> 86px 主行）+ 一体化 4-Tab 抽屉（388×384） -->
      <template v-else>
        <div
          class="relative z-10 flex h-[86px] shrink-0 items-stretch gap-2.5 px-3.5 pt-2.5 pb-3"
          :title="`任意处拖拽（按住 Shift 禁用磁吸）· 双击${hotkeyPrefixLabel ? `或 ${hotkeyPrefixLabel}+P ` : ''}折叠为灵动胶囊 · 滚轮调敲键音量`"
          @dblclick.stop="toggleCompactMode"
          @wheel.prevent="onWheelVolume"
        >
          <!-- 左区：大号连击主指标（带心流微暖光晕） + 8 格峰值保持速率电平 + KPM / 专注磁带 -->
          <div class="pointer-events-none relative flex w-[72px] shrink-0 flex-col justify-between">
            <div
              v-if="combo >= 15"
              class="pointer-events-none absolute -top-2 -left-2 h-11 w-16 rounded-full blur-md transition-opacity duration-300"
              :style="{
                backgroundColor: accent.hex,
                opacity: Math.min(isLight ? 0.16 : 0.22, combo / 380),
              }"
            />
            <div
              class="relative flex items-baseline gap-0.5 transition-transform duration-75"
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

            <div class="space-y-[4px]">
              <div class="flex items-center gap-[2.5px]">
                <span
                  v-for="i in 8"
                  :key="i"
                  class="h-[3px] flex-1 rounded-full transition-colors duration-75"
                  :class="vuCellClass(i - 1)"
                />
              </div>
              <div
                class="font-tech flex items-center justify-between gap-1 text-[10px] leading-none"
                :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
              >
                <template v-if="focusTapeRunning && kpm === 0">
                  <span class="flex items-center gap-1">
                    <span
                      class="h-1.5 w-1.5 rounded-full"
                      :class="focusTapePaused ? 'bg-amber-500' : 'animate-pulse bg-rose-500'"
                    />
                    <b
                      class="font-semibold"
                      :class="focusTapePaused ? 'text-amber-500' : 'text-rose-500'"
                    >
                      {{ formatClock(focusTapeRemaining) }}
                    </b>
                  </span>
                </template>
                <template v-else-if="focusTapeRunning">
                  <span class="flex items-baseline gap-0.5">
                    <b class="font-semibold" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
                      {{ kpm }}
                    </b>
                  </span>
                  <span
                    class="flex items-center gap-0.5 text-[8.5px] font-semibold"
                    :class="focusTapePaused ? 'text-amber-500' : 'text-rose-500'"
                    :title="`专注磁带剩余 ${formatClock(focusTapeRemaining)}`"
                  >
                    <span
                      class="h-1 w-1 rounded-full"
                      :class="focusTapePaused ? 'bg-amber-500' : 'animate-pulse bg-rose-500'"
                    />
                    {{ Math.ceil(focusTapeRemaining / 60) }}m
                  </span>
                </template>
                <template v-else>
                  <span class="flex items-center gap-1">
                    <b class="font-semibold" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
                      {{ kpm }}
                    </b>
                    <span class="text-[9px]">KPM</span>
                  </span>
                </template>
              </div>
            </div>
          </div>

          <!-- 硬件蚀刻微分隔线（左遥测 | 中舞台） -->
          <span
            class="pointer-events-none my-0.5 w-[1px] shrink-0"
            :class="isLight ? 'hw-divider-light' : 'hw-divider-dark'"
          />

          <!-- 中区：频谱叠景动态歌词舞台（40px）+ 悬停不挡词浮控 + 底部曲目/动效切换栏 -->
          <div class="flex min-w-0 flex-1 flex-col justify-between">
            <div
              class="group/scope relative h-[40px] w-full overflow-hidden rounded-[9px] px-2"
              :class="isLight ? 'scope-well-field' : 'scope-well-obsidian'"
            >
              <!-- 背景律动层：开启同步歌词时自动柔化退居幕后成为实时频谱氛围背景 -->
              <div
                class="pointer-events-none absolute inset-0 px-1.5 transition-opacity duration-300"
                :class="
                  hasLiveLyricsView
                    ? isLight
                      ? 'opacity-22'
                      : 'opacity-28'
                    : 'opacity-100'
                "
              >
                <PulseScope
                  ref="scopeRef"
                  :accent-hex="accent.hex"
                  :active="combo > 0"
                  :light="isLight"
                  :viz-mode="vizMode"
                />
              </div>

              <!-- 前景舞台层：40px 充裕高度零裁切呈现双行动态歌词（悬停时歌词不消失，保持清晰可读！） -->
              <div
                v-if="hasLiveLyricsView"
                class="pointer-events-none relative z-[5] flex h-full w-full items-center transition-opacity duration-200"
                :class="mediaInfo.isPlaying ? 'opacity-100' : 'opacity-65'"
              >
                <LyricStage
                  :snap="lyricSnap"
                  :style-mode="lyricStyle"
                  :accent-hex="panelAccent.hex"
                  :light="isLight"
                  :is-playing="mediaInfo.isPlaying"
                  :now-playing-line="nowPlayingLine"
                  :milestone-flash="lyricMilestoneFlash"
                  :get-lyric-clock="getLyricClockSecs"
                  :sync-version="lyricSyncVersion"
                  size="hud"
                />
              </div>

              <div
                v-if="transientOverlay"
                class="pointer-events-none absolute top-1 left-1.5 z-20 flex items-center gap-1 rounded-[5px] px-1.5 py-[2px] text-[9.5px] leading-none font-medium"
                :class="isLight ? 'bg-zinc-900/90 text-white' : 'bg-[#12141a]/90 text-zinc-50 ring-1 ring-white/15'"
              >
                <Keyboard v-if="volumeHudVisible" class="h-2.5 w-2.5 shrink-0 opacity-85" />
                <span>{{ transientOverlay }}</span>
              </div>

              <!-- Agent 信号灯舞台层：
                   - 紧急/完成/报错 或 未放歌词时：全宽 Codex 风格品牌任务卡（图标瓷砖 + 平台名 + 语义胶囊 + 动态弧环/脉冲/绿勾）
                   - 放歌词且后台执行中：右上角悬浮高辨识度品牌徽标条，不遮挡歌词 -->
              <div
                v-if="hasAgentStageTakeover"
                class="absolute inset-0 z-[19]"
              >
                <SignalLedStrip
                  :channels="visibleAgentChannels"
                  :light="isLight"
                  variant="stage"
                  @focus="focusAgentSignal"
                  @dismiss="dismissAgentSignal"
                />
              </div>
              <div
                v-else-if="visibleAgentChannels.length > 0 && !isHudDragging"
                class="absolute top-1 right-1.5 z-[18]"
              >
                <SignalLedStrip
                  :channels="visibleAgentChannels"
                  :light="isLight"
                  variant="hud"
                  @focus="focusAgentSignal"
                  @dismiss="dismissAgentSignal"
                />
              </div>

              <!-- 悬停频谱槽右侧柔和浮现半透切歌胶囊（拖拽中自动退隐不挡视野，空白渐变处仍可拖） -->
              <div
                v-if="mediaInfo.hasSession && !isHudDragging"
                class="pointer-events-none absolute inset-y-0 right-0 z-10 flex items-center pr-1.5 pl-6 opacity-0 transition-opacity duration-150 group-hover/scope:pointer-events-auto group-hover/scope:opacity-100"
                :style="{
                  background: isLight
                    ? 'linear-gradient(90deg, transparent 0%, rgba(235,233,226,0.88) 28%, rgba(235,233,226,0.98) 100%)'
                    : 'linear-gradient(90deg, transparent 0%, rgba(12,14,19,0.86) 28%, rgba(12,14,19,0.97) 100%)',
                }"
                @dblclick.stop
              >
                <div
                  class="flex items-center gap-0.5 rounded-full border px-1 py-0.5 shadow-xs"
                  :class="
                    isLight
                      ? 'border-black/[0.09] bg-white/88'
                      : 'border-white/[0.11] bg-[#181b22]/92'
                  "
                >
                  <button
                    type="button"
                    class="tactile-btn flex h-[22px] w-[22px] items-center justify-center rounded-full"
                    :class="
                      isLight
                        ? 'text-zinc-800 hover:bg-black/[0.08]'
                        : 'text-zinc-200 hover:bg-white/[0.14]'
                    "
                    title="上一首"
                    @click.stop="handleMediaPrev"
                  >
                    <SkipBack class="h-3 w-3" />
                  </button>
                  <button
                    type="button"
                    class="tactile-btn flex h-[24px] w-[24px] items-center justify-center rounded-full"
                    :class="
                      isLight
                        ? 'bg-zinc-900 text-white hover:bg-zinc-800'
                        : 'bg-white text-zinc-950 hover:bg-zinc-200'
                    "
                    :title="mediaInfo.isPlaying ? '暂停播放' : '继续播放'"
                    @click.stop="handleMediaPlayPause"
                  >
                    <Pause v-if="mediaInfo.isPlaying" class="h-3 w-3" />
                    <Play v-else class="h-3 w-3 translate-x-[0.5px]" />
                  </button>
                  <button
                    type="button"
                    class="tactile-btn flex h-[22px] w-[22px] items-center justify-center rounded-full"
                    :class="
                      isLight
                        ? 'text-zinc-800 hover:bg-black/[0.08]'
                        : 'text-zinc-200 hover:bg-white/[0.14]'
                    "
                    title="下一首"
                    @click.stop="handleMediaNext"
                  >
                    <SkipForward class="h-3 w-3" />
                  </button>
                </div>
              </div>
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
              <template v-else-if="nowPlayingLine">
                <button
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
                    draggable="false"
                    class="h-[13px] w-[13px] shrink-0 rounded-[3px] object-cover"
                  />
                  <Music2
                    v-else
                    class="h-2.5 w-2.5 shrink-0"
                    :style="{ color: mediaInfo.isPlaying ? panelAccent.hex : undefined }"
                    :class="mediaInfo.isPlaying ? '' : 'opacity-60'"
                  />
                  <!-- 底部栏解放为纯粹的封面 + 歌名·歌手；右侧附带一键切换歌词动效微芯片 -->
                  <span class="truncate text-[9.5px] font-medium">{{ nowPlayingLine }}</span>
                </button>
                <button
                  v-if="hasLiveLyricsView"
                  type="button"
                  class="tactile-btn shrink-0 rounded-[4px] border px-1 py-[1.5px] text-[8.5px] leading-none font-medium"
                  :style="{
                    borderColor: `${panelAccent.hex}44`,
                    color: panelAccent.hex,
                    backgroundColor: isLight ? `${panelAccent.hex}10` : `${panelAccent.hex}18`,
                  }"
                  :title="`当前歌词动效：${LYRIC_STYLE_META[lyricStyle].full}（点击一键切换：扫光 / 滚轮 / 波浪 / 翻牌）`"
                  @click.stop="cycleLyricStyle"
                  @dblclick.stop
                >
                  {{ LYRIC_STYLE_META[lyricStyle].short }}
                </button>
              </template>
              <span
                v-else
                class="pointer-events-none flex min-w-0 items-center gap-1.5 truncate"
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
              </span>

              <span
                v-if="codeOnly"
                class="font-tech shrink-0 rounded px-1 py-[1px] text-[8.5px] leading-none font-semibold"
                :class="
                  isLight
                    ? 'bg-emerald-500/12 text-emerald-700'
                    : 'bg-emerald-500/15 text-emerald-300'
                "
                title="仅在编程 IDE / 终端内响应敲键计数与音效"
              >
                IDE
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

          <!-- 硬件蚀刻微分隔线（中舞台 | 右控键） -->
          <span
            class="pointer-events-none my-0.5 w-[1px] shrink-0"
            :class="isLight ? 'hw-divider-light' : 'hw-divider-dark'"
          />

          <!-- 右区：精简 3 控键区 -->
          <div class="flex w-[72px] shrink-0 flex-col justify-between" @dblclick.stop>
            <button
              type="button"
              class="tactile-btn flex h-[30px] w-full items-center justify-center gap-1.5 rounded-[9px] border text-[11px] font-semibold"
              :style="
                soundMode !== 'mute' && dynamicHex
                  ? {
                      backgroundColor: isLight ? dynamicHex : `${dynamicHex}28`,
                      borderColor: isLight ? dynamicHex : `${dynamicHex}55`,
                      color: isLight ? panelAccent.ink : dynamicHex,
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
              :title="`当前敲键音色：${soundFullLabel}\n左键循环 · 右键直选轴体 · 中键/Shift一键静音 · 悬停滚轮调音量(${Math.round(volume * 100)}%)`"
              @click.stop="handleSoundButtonClick"
              @auxclick.stop="handleSoundButtonAuxClick"
              @contextmenu.stop.prevent="toggleQuickSoundMenu"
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
                        color: isLight ? panelAccent.ink : dynamicHex,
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
                    ? `穿透已锁定：长按 Alt 临时操作，点击${hotkeyPrefixLabel ? `或按 ${hotkeyPrefixLabel}+L ` : ''}解锁`
                    : `锁定鼠标穿透（锁定后长按 Alt 临时操控${hotkeyPrefixLabel ? ` · ${hotkeyPrefixLabel}+L` : ''}）`
                "
                @click.stop="toggleClickThrough"
              >
                <Lock v-if="clickThrough" class="h-3.5 w-3.5" />
                <Unlock v-else class="h-3.5 w-3.5" />
              </button>
            </div>
          </div>

          <!-- 悬停浮现机身右上角关闭微钮（不遮挡歌词与切歌浮控） -->
          <button
            type="button"
            class="absolute top-[4px] right-[4px] z-30 flex h-[16px] w-[16px] items-center justify-center rounded-full opacity-0 transition-all duration-150 group-hover:opacity-100"
            :class="
              isLight
                ? 'bg-[#e6e4dc]/92 text-zinc-600 shadow-xs hover:bg-zinc-900 hover:text-white'
                : 'bg-[#1c1f27]/92 text-zinc-400 ring-1 ring-white/12 hover:bg-white/20 hover:text-white'
            "
            title="隐藏到托盘（Shift+点击彻底退出）"
            @click.stop="handleCloseButton"
            @dblclick.stop
          >
            <X class="h-2.5 w-2.5" />
          </button>

          <!-- 右键音色钮唤出的极速直选层（不离开机身，单点即试音切换） -->
          <div
            v-if="quickSoundOpen"
            data-no-drag
            class="absolute inset-0 z-30 flex flex-col justify-center gap-1.5 px-3 backdrop-blur-md"
            :class="isLight ? 'bg-[#efede7]/95' : 'bg-[#13161d]/95'"
            @click.stop="quickSoundOpen = false"
            @dblclick.stop
            @contextmenu.stop.prevent="quickSoundOpen = false"
          >
            <div class="flex items-center justify-between text-[9.5px] leading-none">
              <span class="font-medium" :class="isLight ? 'text-zinc-600' : 'text-zinc-300'">
                快选轴体 · 中键或 Shift 一键静音
              </span>
              <button
                type="button"
                class="rounded px-1 py-0.5 text-[9px] transition-colors"
                :class="isLight ? 'text-zinc-500 hover:bg-black/10' : 'text-zinc-400 hover:bg-white/10'"
                @click.stop="quickSoundOpen = false"
              >
                关闭
              </button>
            </div>
            <div class="grid grid-cols-4 gap-1">
              <button
                v-for="m in availableSoundModes"
                :key="m"
                type="button"
                class="tactile-btn flex h-[22px] items-center justify-center rounded-[6px] border text-[10px] font-medium transition-colors"
                :style="
                  soundMode === m
                    ? {
                        backgroundColor: panelAccent.hex,
                        borderColor: panelAccent.hex,
                        color: panelAccent.ink,
                      }
                    : undefined
                "
                :class="
                  soundMode === m
                    ? ''
                    : isLight
                      ? 'border-black/[0.08] bg-white/85 text-zinc-700 hover:bg-white'
                      : 'border-white/[0.09] bg-white/[0.06] text-zinc-200 hover:bg-white/[0.12]'
                "
                :title="SOUND_META[m].full"
                @click.stop="pickQuickSoundMode(m)"
              >
                {{ SOUND_META[m].short }}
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
          ref="statsPanelRef"
          :today="todayRecord"
          :week="weekStats"
          :lifetime="lifetimeSummary"
          :theme="theme"
          :theme-pref="themePref"
          :click-through-dim="clickThroughDim"
          :hotkey-mode="hotkeyMode"
          :lyric-sub-mode="effectiveLyricSubMode"
          :lyric-quote-style="lyricQuoteStyle"
          :has-translation="activeLyricHasTranslation"
          :has-romaji="activeLyricHasRomaji"
          :lyric-candidate="activeLyricCandidate"
          :accent-hex="panelAccent.hex"
          :accent-ink="panelAccent.ink"
          :accent-bg="panelAccent.bg"
          :accent-text="panelAccent.cls"
          :auto-dim="autoDim"
          :code-only="codeOnly"
          :autostart="autostart"
          :flow-goal-mins="flowGoalMins"
          :media-info="mediaInfo"
          :media-display-pos="mediaDisplayPos"
          :is-dedicated-source="isDedicatedSource"
          :has-synced-lyrics="lyricLines.length > 0"
          :lyric-lines="lyricLines"
          :lyric-candidates="lyricCandidates"
          :lyric-snap="lyricSnap"
          :lyric-status="lyricStatus"
          :lyric-source-label="activeLyricCandidate?.label ?? ''"
          :lyric-has-word-sync="Boolean(activeLyricCandidate?.hasWordSync)"
          :lyric-candidate-index="lyricCandidateIdx"
          :lyric-candidate-count="lyricCandidates.length"
          :lyric-offset-secs="lyricOffsetSecs"
          :player-offset-secs="playerOffsetSecs"
          :total-lyric-offset-secs="totalLyricOffsetSecs"
          :get-lyric-clock="getLyricClockSecs"
          :spectrum-active="spectrumActive"
          :ambience-mode="ambienceMode"
          :ambience-volume="ambienceVolume"
          :smart-anti-clash="smartAntiClash"
          :show-lyrics="showLyrics"
          :lyric-style="lyricStyle"
          :dynamic-color="dynamicColor"
          :viz-mode="vizMode"
          :focus-tape-mins="focusTapeMins"
          :focus-tape-running="focusTapeRunning"
          :focus-tape-paused="focusTapePaused"
          :focus-tape-remaining="focusTapeRemaining"
          :focus-tape-break-offer="focusTapeBreakOffer"
          :focus-break-running="focusBreakRunning"
          :focus-break-remaining="focusBreakRemaining"
          :sound-mode="soundMode"
          :current-chord="currentChord"
          :key-up-sound="keyUpSound"
          :spatial-sound="spatialSound"
          :music-ducking="musicDucking"
          :custom-pack="customPack"
          @close="toggleStatsDrawer"
          @reset-today="resetTodayData"
          @update:theme="updateTheme"
          @update:click-through-dim="updateClickThroughDim"
          @update:hotkey-mode="updateHotkeyMode"
          @update:lyric-sub-mode="updateLyricSubMode"
          @update:lyric-quote-style="updateLyricQuoteStyle"
          @export-lyric-quote="handleExportLyricQuote"
          @update:auto-dim="updateAutoDim"
          @update:code-only="updateCodeOnly"
          @update:autostart="updateAutostart"
          @update:ambience-mode="updateAmbienceMode"
          @update:ambience-volume="updateAmbienceVolume"
          @update:smart-anti-clash="updateSmartAntiClash"
          @update:key-up-sound="updateKeyUpSound"
          @update:spatial-sound="updateSpatialSound"
          @update:music-ducking="updateMusicDucking"
          @import-sound-pack="handleImportSoundPack"
          @clear-sound-pack="handleClearSoundPack"
          @select-custom-pack="selectCustomPack"
          @update:show-lyrics="updateShowLyrics"
          @update:lyric-style="updateLyricStyle"
          @update:dynamic-color="updateDynamicColor"
          @update:viz-mode="updateVizMode"
          @nudge-lyric-offset="nudgeLyricOffset"
          @reset-lyric-offset="resetLyricOffset"
          @nudge-player-offset="nudgePlayerOffset"
          @reset-player-offset="resetPlayerOffset"
          @sync-lyric-to-line="syncLyricToLine"
          @select-lyric-candidate="selectLyricCandidate"
          @cycle-lyric-candidate="cycleLyricCandidate"
          @manual-search-lyrics="handleManualSearchLyrics"
          @refresh-lyrics="refreshLyrics"
          @import-local-lrc="handleImportLocalLrc"
          @select-sound-mode="selectSoundMode"
          @cycle-focus-tape-mins="cycleFocusTapeMins"
          @toggle-focus-tape="toggleFocusTape"
          @toggle-focus-tape-pause="toggleFocusTapePause"
          @toggle-focus-break="toggleFocusBreak"
          @cycle-media-session="cycleMediaSession"
          @lyric-sheet-opened="triggerContextualHint('lyricsheet', '点句跳唱 · 按空格键快速对拍当前句', 4000)"
          @cycle-flow-goal="cycleFlowGoal"
          @select-jazz-mode="selectJazzMode"
          @media-prev="handleMediaPrev"
          @media-play-pause="handleMediaPlayPause"
          @media-next="handleMediaNext"
          @media-seek="handleMediaSeek"
          @open-settings-window="openSettingsWindow"
        />
      </template>
    </div>
  </div>
</template>
