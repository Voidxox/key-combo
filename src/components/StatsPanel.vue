<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from "vue";
import {
  Check,
  Copy,
  Disc3,
  Flame,
  Music2,
  Pause,
  Play,
  RotateCcw,
  ShieldCheck,
  SkipBack,
  SkipForward,
  Square,
  Volume2,
  X,
} from "lucide-vue-next";
import type { AmbienceMode, SoundMode } from "../audio/synthEngine";
import type { VizMode } from "./PulseScope.vue";
import LyricStage from "./LyricStage.vue";
import type { LyricLookupStatus, LyricMotionStyle, LyricSnapshot } from "../utils/lyricsClient";
import {
  computeCodingFocusPct,
  formatFlowDuration,
  formatShortCount,
  getTopCodingTracks,
  type AppCategory,
  type DailyRecord,
  type DaySummary,
} from "../utils/statsStore";
import { exportDailyShareCard } from "../utils/shareCard";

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
  coverDataUrl: string | null;
  coverUnchanged?: boolean;
}

type PanelTab = "music" | "rhythm" | "focus" | "settings";
type ChartView = "24h" | "7d";
type ChassisTheme = "obsidian" | "field";

const props = defineProps<{
  today: DailyRecord;
  week: DaySummary[];
  theme: ChassisTheme;
  accentHex: string;
  accentBg: string;
  accentText: string;
  autoDim: boolean;
  codeOnly: boolean;
  autostart: boolean;
  flowGoalMins: number;
  mediaInfo: MediaInfo;
  mediaDisplayPos: number;
  hasSyncedLyrics: boolean;
  lyricSnap: LyricSnapshot;
  lyricStatus: "idle" | "loading" | LyricLookupStatus;
  lyricSourceLabel: string;
  lyricHasWordSync: boolean;
  lyricCandidateIndex: number;
  lyricCandidateCount: number;
  lyricOffsetSecs: number;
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
  focusTapeRemaining: number;
  soundMode: SoundMode;
  currentChord: string;
}>();

const emit = defineEmits<{
  close: [];
  resetToday: [];
  "update:theme": [value: ChassisTheme];
  "update:autoDim": [value: boolean];
  "update:codeOnly": [value: boolean];
  "update:autostart": [value: boolean];
  "update:ambienceMode": [value: AmbienceMode];
  "update:ambienceVolume": [value: number];
  "update:smartAntiClash": [value: boolean];
  "update:showLyrics": [value: boolean];
  "update:lyricStyle": [value: LyricMotionStyle];
  "update:dynamicColor": [value: boolean];
  "update:vizMode": [value: VizMode];
  nudgeLyricOffset: [delta: number];
  cycleLyricCandidate: [];
  refreshLyrics: [];
  cycleFocusTapeMins: [];
  toggleFocusTape: [];
  cycleFlowGoal: [];
  selectJazzMode: [];
  mediaPrev: [];
  mediaPlayPause: [];
  mediaNext: [];
}>();

const activeTab = ref<PanelTab>("music");
const chartView = ref<ChartView>("24h");
const hoveredHour = ref<number | null>(null);
const hoveredDayIdx = ref<number | null>(null);

const shareState = ref<"idle" | "copied" | "downloaded">("idle");
const resetArmed = ref(false);
const resetDone = ref(false);

let shareTimer: number | null = null;
let resetArmTimer: number | null = null;
let resetDoneTimer: number | null = null;

const isLight = computed(() => props.theme === "field");
const currentHour = computed(() => new Date().getHours());
const hourMax = computed(() => Math.max(1, ...props.today.hourly));
const weekMax = computed(() => Math.max(1, ...props.week.map((d) => d.total)));
const weekSum = computed(() => props.week.reduce((acc, d) => acc + d.total, 0));
const activeDays = computed(() => props.week.filter((d) => d.total > 0).length);

const codingFocusPct = computed(() => computeCodingFocusPct(props.today));
const musicFlowPct = computed(() => {
  if (props.today.flowSeconds <= 0) return 0;
  return Math.min(100, Math.round((props.today.musicFlowSeconds / props.today.flowSeconds) * 100));
});
const topCodingTrack = computed(() => getTopCodingTracks(props.today, 1)[0] ?? null);

const flowGoalSecs = computed(() => Math.max(1, props.flowGoalMins * 60));
const flowGoalPct = computed(() =>
  Math.min(100, Math.round((props.today.flowSeconds / flowGoalSecs.value) * 100))
);

const mediaDurationSecs = computed(() => Math.floor(props.mediaInfo.durationMs / 1000));

const mediaProgressPct = computed(() => {
  if (props.mediaInfo.durationMs <= 0) return 0;
  return Math.min(100, Math.round(((props.mediaDisplayPos * 1000) / props.mediaInfo.durationMs) * 100));
});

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
      return `${name} · ${formatShortCount(day.total)} · 最高 ×${day.best}`;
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
      props.accentHex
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
  if (shareTimer !== null) window.clearTimeout(shareTimer);
  if (resetArmTimer !== null) window.clearTimeout(resetArmTimer);
  if (resetDoneTimer !== null) window.clearTimeout(resetDoneTimer);
});
</script>

<template>
  <!-- 一体化可展开精密 4-Tab 抽屉（匹配 388×356 机身，剩余 ~257px 充裕高度） -->
  <div
    class="relative z-10 flex min-h-0 flex-1 flex-col overflow-hidden border-t px-3.5 py-2.5"
    :class="isLight ? 'border-black/[0.08] bg-black/[0.02]' : 'border-white/[0.08] bg-black/[0.22]'"
    @dblclick.stop
  >
    <!-- 顶栏：4-Tab 分段导航 + 战报导出 + 收起 -->
    <div class="flex h-[24px] shrink-0 items-center justify-between">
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
          class="rounded-[5px] px-2 py-[3px] text-[10.5px] leading-none font-medium transition-all"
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
          {{ tab.label }}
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
          title="生成含今日提速神曲与专辑封面的心流战报图"
          @click.stop="handleShareCard"
        >
          <Check v-if="shareState !== 'idle'" class="h-3 w-3" />
          <Copy v-else class="h-3 w-3" />
          <span>{{
            shareState === "copied" ? "已复制" : shareState === "downloaded" ? "已保存" : "战报"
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
        class="flex shrink-0 flex-col justify-between rounded-[9px] border px-2.5 py-2"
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
                <span
                  v-if="mediaInfo.sourceApp"
                  class="shrink-0 rounded px-1 py-[1px] text-[8.5px] leading-none font-medium"
                  :class="
                    mediaInfo.sourceApp === 'Apple Music'
                      ? 'bg-rose-500/15 text-rose-500'
                      : isLight
                        ? 'bg-black/[0.06] text-zinc-600'
                        : 'bg-white/[0.09] text-zinc-300'
                  "
                >
                  {{ mediaInfo.sourceApp }}
                </span>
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

        <div v-if="mediaDurationSecs > 0" class="mt-2 flex items-center gap-2">
          <span class="font-tech text-[8.5px] leading-none text-zinc-500">
            {{ formatTrackTime(mediaDisplayPos) }}
          </span>
          <div
            class="h-[3px] flex-1 overflow-hidden rounded-full"
            :class="isLight ? 'bg-black/[0.08]' : 'bg-white/[0.09]'"
          >
            <div
              class="h-full rounded-full transition-[width] duration-150"
              :style="{ width: `${mediaProgressPct}%`, backgroundColor: accentHex }"
            />
          </div>
          <span class="font-tech text-[8.5px] leading-none text-zinc-500">
            {{ formatTrackTime(mediaDurationSecs) }}
          </span>

          <!-- 单曲歌词版本切换 + 时间轴微调（每首歌独立记忆） -->
          <div
            v-if="showLyrics && hasSyncedLyrics"
            class="flex shrink-0 items-center gap-0.5 pl-1"
            :title="`词源：${lyricSourceLabel || '同步歌词'} · 可切版本或微调同步偏移`"
          >
            <button
              v-if="lyricCandidateCount > 1"
              type="button"
              class="font-tech mr-0.5 rounded px-1 py-[1px] text-[8px] leading-none font-medium transition-colors"
              :style="{ color: accentHex, backgroundColor: isLight ? `${accentHex}14` : `${accentHex}22` }"
              :title="`当前词源：${lyricSourceLabel}（点击切换候选版本 ${lyricCandidateIndex + 1}/${lyricCandidateCount}）`"
              @click.stop="emit('cycleLyricCandidate')"
            >
              换词 {{ lyricCandidateIndex + 1 }}/{{ lyricCandidateCount }}
            </button>
            <span
              v-else-if="lyricHasWordSync"
              class="font-tech mr-0.5 rounded px-1 py-[1px] text-[8px] leading-none font-medium"
              :style="{ color: accentHex, backgroundColor: isLight ? `${accentHex}14` : `${accentHex}20` }"
              :title="`已启用毫秒级真逐字同步（${lyricSourceLabel}）`"
            >
              逐字
            </span>
            <button
              type="button"
              class="font-tech rounded px-1 py-[1px] text-[8.5px] leading-none transition-colors"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-600 hover:bg-black/[0.12]'
                  : 'bg-white/[0.08] text-zinc-400 hover:bg-white/[0.15] hover:text-white'
              "
              @click.stop="emit('nudgeLyricOffset', -0.5)"
            >
              -
            </button>
            <span class="font-tech min-w-[26px] text-center text-[8px] text-zinc-500">
              {{ lyricOffsetSecs > 0 ? `+${lyricOffsetSecs.toFixed(1)}` : lyricOffsetSecs.toFixed(1) }}s
            </span>
            <button
              type="button"
              class="font-tech rounded px-1 py-[1px] text-[8.5px] leading-none transition-colors"
              :class="
                isLight
                  ? 'bg-black/[0.06] text-zinc-600 hover:bg-black/[0.12]'
                  : 'bg-white/[0.08] text-zinc-400 hover:bg-white/[0.15] hover:text-white'
              "
              @click.stop="emit('nudgeLyricOffset', 0.5)"
            >
              +
            </button>
          </div>
        </div>

        <!-- 音乐抽屉内置动态歌词实时预览 + 4 套动效一键切换（所见即所得） -->
        <div
          v-if="showLyrics"
          class="mt-1.5 flex items-center gap-2 rounded-[6px] px-2 py-1"
          :class="isLight ? 'bg-black/[0.04]' : 'bg-black/[0.28]'"
        >
          <div class="h-[32px] min-w-0 flex-1">
            <LyricStage
              v-if="hasSyncedLyrics"
              :snap="lyricSnap"
              :style-mode="lyricStyle"
              :accent-hex="accentHex"
              :light="isLight"
              :is-playing="mediaInfo.isPlaying"
              size="panel"
            />
            <div
              v-else
              class="flex h-full items-center justify-between gap-1.5 text-[9.5px] text-zinc-500"
            >
              <span class="truncate">
                {{
                  lyricStatus === "loading"
                    ? "正在检索双源逐字歌词…"
                    : lyricStatus === "instrumental"
                      ? "纯音乐 · 畅享实时频谱"
                      : lyricStatus === "not_found"
                        ? "未匹配到同步歌词"
                        : "播放音乐即自动同步动态歌词"
                }}
              </span>
              <button
                v-if="mediaInfo.title && (lyricStatus === 'not_found' || lyricStatus === 'instrumental')"
                type="button"
                class="tactile-btn shrink-0 rounded px-1.5 py-[2px] text-[8.5px] font-medium transition-colors"
                :class="
                  isLight
                    ? 'bg-black/[0.07] text-zinc-700 hover:bg-black/[0.13]'
                    : 'bg-white/[0.09] text-zinc-300 hover:bg-white/[0.16] hover:text-white'
                "
                title="绕过缓存重新检索当前曲目歌词"
                @click.stop="emit('refreshLyrics')"
              >
                重查
              </button>
            </div>
          </div>

          <div
            class="grid shrink-0 grid-cols-2 gap-[3px] rounded-[5px] p-[2px]"
            :class="isLight ? 'bg-black/[0.05]' : 'bg-white/[0.05]'"
            title="切换歌词动态展示效果"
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
                  ? { backgroundColor: accentHex, color: '#ffffff' }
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
      </div>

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
                  ? { backgroundColor: accentHex, color: '#ffffff' }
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

      <!-- 3. 专注磁带（25m/45m REC）+ 3 种硬件频谱形态切换 -->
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
            :class="isLight ? 'text-zinc-700 hover:text-zinc-950' : 'text-zinc-300 hover:text-white'"
            title="点击切换专注磁带时长（25m / 45m）"
            @click.stop="emit('cycleFocusTapeMins')"
          >
            磁带 {{ focusTapeRunning ? formatTrackTime(focusTapeRemaining) : `${focusTapeMins}m` }}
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
                ? '停止本次专注磁带'
                : '按下 REC 开启专注磁带（自动联动音乐或细雨底噪，结束时颂钵轻提醒）'
            "
            @click.stop="emit('toggleFocusTape')"
          >
            <Square v-if="focusTapeRunning" class="h-2 w-2 fill-current" />
            <span v-else class="h-1.5 w-1.5 rounded-full bg-rose-500" />
            <span>{{ focusTapeRunning ? "停止" : "REC" }}</span>
          </button>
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
                  ? { backgroundColor: accentHex, color: '#ffffff' }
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
                ? { backgroundColor: accentHex, borderColor: accentHex, color: '#ffffff' }
                : undefined
            "
            :class="
              showLyrics
                ? ''
                : isLight
                  ? 'border-black/[0.07] bg-white/70 text-zinc-500 hover:text-zinc-900'
                  : 'border-white/[0.07] bg-white/[0.03] text-zinc-400 hover:text-zinc-200'
            "
            title="开启/关闭 Apple Music 桌面同步歌词（LRCLIB 本地缓存）"
            @click.stop="emit('update:showLyrics', !showLyrics)"
          >
            桌面歌词
          </button>

          <button
            type="button"
            class="tactile-btn h-full rounded-[7px] border px-2 text-[9.5px] font-medium transition-colors"
            :style="
              dynamicColor
                ? { backgroundColor: accentHex, borderColor: accentHex, color: '#ffffff' }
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
                ? { backgroundColor: accentHex, borderColor: accentHex, color: '#ffffff' }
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
            class="flex h-[78px] items-end gap-[2.5px] pt-1"
            @mouseleave="hoveredHour = null"
          >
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
            class="flex h-[78px] items-end justify-between gap-2 pt-1"
            @mouseleave="hoveredDayIdx = null"
          >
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
            <span :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
              目标 · 伴音 {{ musicFlowPct }}%
            </span>
            <span class="font-tech font-medium" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              {{ formatFlowDuration(today.flowSeconds) }} / {{ flowGoalMins }}m
            </span>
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

      <!-- 独家洞察：今日编程提速神曲 BGM -->
      <div
        class="mt-1.5 flex h-[30px] shrink-0 items-center justify-between gap-2 rounded-[8px] border px-2.5"
        :class="
          isLight
            ? 'border-black/[0.07] bg-white/80'
            : 'border-white/[0.07] bg-white/[0.035]'
        "
      >
        <div class="flex min-w-0 items-center gap-1.5">
          <Flame class="h-3.5 w-3.5 shrink-0" :style="{ color: accentHex }" />
          <span
            v-if="topCodingTrack"
            class="truncate text-[10px] font-medium"
            :class="isLight ? 'text-zinc-800' : 'text-zinc-200'"
            :title="`今日提速神曲：${topCodingTrack.title}${topCodingTrack.artist ? ' - ' + topCodingTrack.artist : ''}`"
          >
            提速神曲 · 《{{ topCodingTrack.title }}》
          </span>
          <span v-else class="truncate text-[9.5px] text-zinc-500">
            放歌写代码自动解锁今日「提速神曲榜」
          </span>
        </div>

        <span
          v-if="topCodingTrack"
          class="font-tech shrink-0 text-[9.5px] text-zinc-500"
        >
          <b class="font-semibold" :style="{ color: accentHex }">×{{ topCodingTrack.bestCombo }}</b>
          <span class="mx-1 opacity-40">·</span>
          <span>{{ formatShortCount(topCodingTrack.keys) }}</span>
        </span>
      </div>

      <!-- 5 类前台应用匿名输入分布 -->
      <div class="my-1.5 flex flex-1 flex-col justify-center gap-[5px]">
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
      </div>
    </div>

    <!-- TAB 3: 设置 -->
    <div v-else class="flex min-h-0 flex-1 flex-col justify-between pt-2">
      <div class="space-y-1.5">
        <div
          class="flex h-[28px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <span class="text-[10.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            外观材质
          </span>
          <div
            class="flex items-center rounded-[5px] p-[1.5px]"
            :class="isLight ? 'bg-black/[0.07]' : 'bg-black/45'"
          >
            <button
              type="button"
              class="rounded-[4px] px-2 py-[2px] text-[9.5px] leading-none transition-colors"
              :class="
                theme === 'obsidian'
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
              class="rounded-[4px] px-2 py-[2px] text-[9.5px] leading-none transition-colors"
              :class="
                theme === 'field'
                  ? 'bg-white font-medium text-zinc-900 shadow-xs'
                  : 'text-zinc-400 hover:text-zinc-200'
              "
              @click.stop="emit('update:theme', 'field')"
            >
              暖白陶
            </button>
          </div>
        </div>

        <div
          class="flex h-[28px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <div>
            <span class="text-[10.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              空闲 15s 自动淡隐
            </span>
            <span class="ml-1.5 text-[9px] text-zinc-500">悬停或敲键唤醒</span>
          </div>
          <button
            type="button"
            role="switch"
            :aria-checked="autoDim"
            class="relative h-[16px] w-[30px] shrink-0 rounded-full transition-colors"
            :style="autoDim ? { backgroundColor: accentHex } : undefined"
            :class="autoDim ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:autoDim', !autoDim)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[12px] w-[12px] rounded-full bg-white shadow-xs transition-transform"
              :class="autoDim ? 'translate-x-[14px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="flex h-[28px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <div>
            <span class="text-[10.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              仅在编程软件内生效
            </span>
            <span class="ml-1.5 text-[9px] text-zinc-500">IDE / 终端</span>
          </div>
          <button
            type="button"
            role="switch"
            :aria-checked="codeOnly"
            class="relative h-[16px] w-[30px] shrink-0 rounded-full transition-colors"
            :style="codeOnly ? { backgroundColor: accentHex } : undefined"
            :class="codeOnly ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:codeOnly', !codeOnly)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[12px] w-[12px] rounded-full bg-white shadow-xs transition-transform"
              :class="codeOnly ? 'translate-x-[14px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="flex h-[28px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <span class="text-[10.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
            开机自动启动
          </span>
          <button
            type="button"
            role="switch"
            :aria-checked="autostart"
            class="relative h-[16px] w-[30px] shrink-0 rounded-full transition-colors"
            :style="autostart ? { backgroundColor: accentHex } : undefined"
            :class="autostart ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
            @click.stop="emit('update:autostart', !autostart)"
          >
            <span
              class="absolute top-[2px] left-[2px] h-[12px] w-[12px] rounded-full bg-white shadow-xs transition-transform"
              :class="autostart ? 'translate-x-[14px]' : 'translate-x-0'"
            />
          </button>
        </div>

        <div
          class="flex h-[28px] items-center justify-between rounded-[7px] px-2.5"
          :class="isLight ? 'bg-white/75' : 'bg-white/[0.035]'"
        >
          <div>
            <span class="text-[10.5px]" :class="isLight ? 'text-zinc-800' : 'text-zinc-200'">
              每日心流目标
            </span>
            <span class="ml-1.5 text-[9px] text-zinc-500">达成温和提示音</span>
          </div>
          <button
            type="button"
            class="font-tech rounded-[5px] border px-2 py-[2px] text-[10px] font-semibold transition-colors"
            :class="
              isLight
                ? 'border-black/[0.10] bg-white text-zinc-800 hover:bg-zinc-50'
                : 'border-white/12 bg-white/[0.08] text-zinc-100 hover:bg-white/[0.16]'
            "
            @click.stop="emit('cycleFlowGoal')"
          >
            {{ flowGoalMins }}m
          </button>
        </div>
      </div>

      <!-- 底部隐私声明 + 行内二次确认重置 -->
      <div
        class="flex h-[24px] shrink-0 items-center justify-between border-t pt-1.5"
        :class="isLight ? 'border-black/[0.07]' : 'border-white/[0.07]'"
      >
        <div
          class="flex items-center gap-1 text-[9.5px] text-zinc-500"
          title="按键记录 100% 本地匿名存储绝不上传；仅开启桌面歌词时按歌名只读查询一次 LRCLIB"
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
