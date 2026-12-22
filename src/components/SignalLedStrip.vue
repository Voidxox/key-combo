<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import AgentBrandIcon from "./AgentBrandIcon.vue";
import {
  formatSignalBadge,
  formatSignalDefaultSubtext,
  formatSignalElapsed,
  formatSignalSessionShort,
  formatSignalSourceName,
  formatSignalStateText,
  getPlatformBrand,
  signalLedColor,
  type AgentSignalChannel,
  type AgentSignalKind,
} from "../utils/agentSignal";

const props = defineProps<{
  channels: AgentSignalChannel[];
  light: boolean;
  variant: "stage" | "capsule" | "hud" | "pill" | "ghost";
}>();

const emit = defineEmits<{
  focus: [channel: AgentSignalChannel];
  dismiss: [channelId: string];
}>();

const primary = computed<AgentSignalChannel | null>(() => props.channels[0] ?? null);
const siblings = computed<AgentSignalChannel[]>(() => props.channels.slice(1, 3));
const overflowCount = computed(() => Math.max(0, props.channels.length - 3));
const sameSourceCount = computed(() => {
  if (!primary.value) return 0;
  return props.channels.filter((c) => c.source === primary.value!.source).length;
});

const nowMs = ref(Date.now());
let timerId: number | null = null;
const needsLiveClock = computed(() =>
  props.channels.some((c) => c.state === "working" || c.state === "attention")
);

watch(
  needsLiveClock,
  (active) => {
    if (timerId !== null) {
      window.clearInterval(timerId);
      timerId = null;
    }
    if (active) {
      nowMs.value = Date.now();
      timerId = window.setInterval(() => {
        nowMs.value = Date.now();
      }, 1000);
    }
  },
  { immediate: true }
);

onBeforeUnmount(() => {
  if (timerId !== null) {
    window.clearInterval(timerId);
    timerId = null;
  }
});

function elapsedText(ch: AgentSignalChannel): string {
  if (ch.state !== "working" && ch.state !== "attention") return "";
  return formatSignalElapsed(ch.startedAtMs || ch.updatedAtMs, nowMs.value);
}

function channelTooltip(ch: AgentSignalChannel): string {
  const name = formatSignalSourceName(ch.source);
  const sess = formatSignalSessionShort(ch.session);
  const state = ch.label?.trim() || formatSignalStateText(ch.state);
  const elapsed = elapsedText(ch);
  const head = sess && !state.includes(sess) ? `${name} (${sess})` : name;
  const clock = elapsed ? ` · ${elapsed}` : "";
  return `${head} · ${state}${clock}（左键切回窗口 · 右键消灯）`;
}

function stateBadgeStyle(ch: AgentSignalChannel) {
  if (ch.state === "working") {
    const b = getPlatformBrand(ch.source);
    return {
      color: b.brandHex,
      backgroundColor: props.light ? b.brandSoftLight : b.brandSoftDark,
      borderColor: b.brandBorder,
    };
  }
  const c = signalLedColor(ch.state);
  return {
    color: c,
    backgroundColor: `${c}22`,
    borderColor: `${c}55`,
  };
}

function stateGlyphColor(ch: AgentSignalChannel): string {
  if (ch.state === "working") return getPlatformBrand(ch.source).brandHex;
  return signalLedColor(ch.state);
}

function brandTileStyle(source: string) {
  const b = getPlatformBrand(source);
  return {
    backgroundColor: props.light ? b.brandSoftLight : b.brandSoftDark,
    borderColor: b.brandBorder,
  };
}

function stateBorderTone(state: AgentSignalKind, source: string): string {
  if (state === "working") return getPlatformBrand(source).brandBorder;
  return `${signalLedColor(state)}66`;
}
</script>

<template>
  <!-- 1. Codex 风格全舞台任务卡（标准台 40px 舞台 / 灵动胶囊接管态） -->
  <div
    v-if="(variant === 'stage' || variant === 'capsule') && primary"
    class="group/sig relative flex h-full w-full items-center justify-between gap-2 overflow-hidden transition-all"
    :class="
      variant === 'stage'
        ? light
          ? 'rounded-[8px] border bg-[#f7f5f0]/96 px-2 text-zinc-900 shadow-xs'
          : 'rounded-[8px] border bg-[#141720]/96 px-2 text-zinc-50 shadow-xs'
        : 'px-0.5'
    "
    :style="
      variant === 'stage'
        ? { borderColor: stateBorderTone(primary.state, primary.source) }
        : undefined
    "
    @dblclick.stop
  >
    <!-- 左侧主通道点击区域：左键直达窗口，右键消灯 -->
    <button
      type="button"
      class="flex min-w-0 flex-1 items-center gap-2 text-left"
      :title="channelTooltip(primary)"
      @click.stop="emit('focus', primary)"
      @contextmenu.prevent.stop="emit('dismiss', primary.id)"
    >
      <!-- 平台专属品牌徽标方片（绿=Codex / 紫=AGY / 蓝=T3 Code） -->
      <div
        class="relative flex shrink-0 items-center justify-center rounded-[7px] border transition-transform group-hover/sig:scale-[1.03]"
        :class="variant === 'capsule' ? 'h-[28px] w-[28px]' : 'h-[26px] w-[26px]'"
        :style="brandTileStyle(primary.source)"
      >
        <AgentBrandIcon
          :source="primary.source"
          :size="variant === 'capsule' ? 16 : 15"
        />
        <!-- 徽标右下角微状态点 -->
        <span
          class="absolute -right-[3px] -bottom-[3px] h-[7px] w-[7px] rounded-full border"
          :class="[
            light ? 'border-[#f7f5f0]' : 'border-[#141720]',
            primary.state === 'attention' ? 'signal-blink' : '',
          ]"
          :style="{ backgroundColor: stateGlyphColor(primary) }"
        />
      </div>

      <!-- 平台名称 + 并发数 + 语义状态胶囊 + 实时耗时 + 副标题 -->
      <div class="flex min-w-0 flex-1 flex-col justify-center">
        <div class="flex items-center gap-1.5">
          <span
            class="truncate text-[11.5px] leading-tight font-bold tracking-tight"
            :class="light ? 'text-zinc-950' : 'text-white'"
          >
            {{ formatSignalSourceName(primary.source) }}
          </span>
          <span
            v-if="sameSourceCount > 1"
            class="font-tech shrink-0 rounded-[4px] px-1 py-[1px] text-[8px] leading-none font-bold tabular-nums"
            :class="light ? 'bg-black/[0.08] text-zinc-700' : 'bg-white/[0.12] text-zinc-200'"
          >
            ×{{ sameSourceCount }}
          </span>
          <span
            class="font-tech shrink-0 rounded-[4px] border px-1.5 py-[1px] text-[8.5px] leading-none font-semibold"
            :style="stateBadgeStyle(primary)"
          >
            {{ formatSignalStateText(primary.state) }}
          </span>
          <span
            v-if="elapsedText(primary)"
            class="font-tech shrink-0 text-[9px] leading-none font-medium tabular-nums"
            :class="light ? 'text-zinc-500' : 'text-zinc-400'"
          >
            {{ elapsedText(primary) }}
          </span>
        </div>
        <div
          class="mt-[2px] truncate text-[9.5px] leading-tight"
          :class="light ? 'text-zinc-600' : 'text-zinc-400'"
        >
          {{ primary.label?.trim() || formatSignalDefaultSubtext(primary.state) }}
        </div>
      </div>
    </button>

    <!-- 右侧：并发多会话小徽标 + 主状态动画图元（点击直接消灯） -->
    <div class="flex shrink-0 items-center gap-1.5">
      <button
        v-for="sib in siblings"
        :key="sib.id"
        type="button"
        class="relative flex h-[22px] items-center gap-1 rounded-[6px] border px-1.5 transition-opacity hover:opacity-100"
        :style="brandTileStyle(sib.source)"
        :title="channelTooltip(sib)"
        @click.stop="emit('focus', sib)"
        @contextmenu.prevent.stop="emit('dismiss', sib.id)"
      >
        <AgentBrandIcon :source="sib.source" :size="11" />
        <span
          class="h-[5px] w-[5px] rounded-full"
          :class="
            sib.state === 'attention'
              ? 'signal-blink'
              : sib.state === 'working'
                ? 'signal-breath'
                : ''
          "
          :style="{ backgroundColor: stateGlyphColor(sib) }"
        />
      </button>
      <span
        v-if="overflowCount > 0"
        class="font-tech rounded-[5px] px-1 py-[2px] text-[8.5px] leading-none font-semibold tabular-nums"
        :class="light ? 'bg-black/[0.06] text-zinc-600' : 'bg-white/[0.08] text-zinc-300'"
        :title="`还有 ${overflowCount} 个并发 Agent 会话`"
      >
        +{{ overflowCount }}
      </span>

      <!-- Codex 风格主状态动态徽标（点击消灯） -->
      <button
        type="button"
        class="relative flex h-[22px] w-[22px] shrink-0 items-center justify-center rounded-full transition-transform hover:scale-105"
        :title="`点击消灯 · ${formatSignalSourceName(primary.source)}`"
        @click.stop="emit('dismiss', primary.id)"
      >
        <!-- Working: Codex 顺滑旋转弧环 -->
        <svg
          v-if="primary.state === 'working'"
          class="codex-spin h-[18px] w-[18px]"
          viewBox="0 0 20 20"
          fill="none"
        >
          <circle
            cx="10"
            cy="10"
            r="7.2"
            :stroke="stateGlyphColor(primary)"
            stroke-opacity="0.24"
            stroke-width="2"
          />
          <path
            d="M10 2.8A7.2 7.2 0 0 1 17.2 10"
            :stroke="stateGlyphColor(primary)"
            stroke-width="2.1"
            stroke-linecap="round"
          />
        </svg>

        <!-- Attention: 琥珀扩散波纹 + 叹号 -->
        <template v-else-if="primary.state === 'attention'">
          <span
            class="signal-ping absolute inset-0 rounded-full"
            style="background-color: rgba(245, 158, 11, 0.36)"
          />
          <span
            class="relative flex h-[18px] w-[18px] items-center justify-center rounded-full bg-amber-500 text-[10px] font-black text-zinc-950 shadow-[0_0_10px_rgba(245,158,11,0.75)]"
          >
            !
          </span>
        </template>

        <!-- Done: 翠绿完成对勾 -->
        <span
          v-else-if="primary.state === 'done'"
          class="flex h-[18px] w-[18px] items-center justify-center rounded-full bg-emerald-500 text-zinc-950 shadow-[0_0_10px_rgba(16,185,129,0.65)]"
        >
          <svg class="h-[11px] w-[11px]" viewBox="0 0 16 16" fill="none">
            <path
              d="M3.5 8.3 6.5 11.3 12.5 4.8"
              stroke="currentColor"
              stroke-width="2.2"
              stroke-linecap="round"
              stroke-linejoin="round"
            />
          </svg>
        </span>

        <!-- Error: 玫红警示叉 -->
        <span
          v-else
          class="flex h-[18px] w-[18px] items-center justify-center rounded-full bg-rose-500 text-white shadow-[0_0_10px_rgba(244,63,94,0.65)]"
        >
          <svg class="h-[10px] w-[10px]" viewBox="0 0 16 16" fill="none">
            <path
              d="M4.5 4.5 11.5 11.5M11.5 4.5 4.5 11.5"
              stroke="currentColor"
              stroke-width="2.2"
              stroke-linecap="round"
            />
          </svg>
        </span>
      </button>
    </div>
  </div>

  <!-- 2. 空气浮层态（Ghost Mode）：居中高对比悬浮 Codex 信号胶囊 -->
  <div
    v-else-if="variant === 'ghost' && primary"
    class="flex items-center justify-center gap-1.5"
    @dblclick.stop
  >
    <button
      v-for="ch in channels.slice(0, 2)"
      :key="ch.id"
      type="button"
      class="flex h-[28px] max-w-[296px] items-center gap-2 rounded-full border px-2.5 shadow-md backdrop-blur-md transition-transform hover:scale-[1.02]"
      :class="light ? 'bg-[#f7f5f0]/92 text-zinc-900' : 'bg-[#12151e]/92 text-zinc-50'"
      :style="{ borderColor: stateBorderTone(ch.state, ch.source) }"
      :title="channelTooltip(ch)"
      @click.stop="emit('focus', ch)"
      @contextmenu.prevent.stop="emit('dismiss', ch.id)"
    >
      <span
        class="flex h-[18px] w-[18px] shrink-0 items-center justify-center rounded-[5px] border"
        :style="brandTileStyle(ch.source)"
      >
        <AgentBrandIcon :source="ch.source" :size="11" />
      </span>
      <span class="font-tech shrink-0 text-[10.5px] font-bold">
        {{ formatSignalSourceName(ch.source) }}
      </span>
      <span
        class="truncate text-[10.5px] font-medium"
        :style="{ color: stateGlyphColor(ch) }"
      >
        {{ ch.label?.trim() || formatSignalStateText(ch.state) }}
      </span>
      <span
        v-if="elapsedText(ch)"
        class="font-tech shrink-0 text-[9px] tabular-nums opacity-70"
      >
        {{ elapsedText(ch) }}
      </span>
      <svg
        v-if="ch.state === 'working'"
        class="codex-spin h-[13px] w-[13px] shrink-0"
        viewBox="0 0 20 20"
        fill="none"
      >
        <circle
          cx="10"
          cy="10"
          r="7"
          :stroke="stateGlyphColor(ch)"
          stroke-opacity="0.25"
          stroke-width="2.2"
        />
        <path
          d="M10 3A7 7 0 0 1 17 10"
          :stroke="stateGlyphColor(ch)"
          stroke-width="2.3"
          stroke-linecap="round"
        />
      </svg>
      <span
        v-else
        class="h-[7px] w-[7px] shrink-0 rounded-full"
        :class="ch.state === 'attention' ? 'signal-blink' : ''"
        :style="{
          backgroundColor: stateGlyphColor(ch),
          boxShadow: `0 0 8px ${stateGlyphColor(ch)}`,
        }"
      />
    </button>
  </div>

  <!-- 3. 伴随歌词态紧凑品牌徽标条（hud / pill：放歌且后台执行中时不遮歌词，同时清晰分辨 Codex / AGY / T3） -->
  <div
    v-else-if="channels.length > 0"
    class="flex items-center gap-1"
    @dblclick.stop
  >
    <button
      v-for="ch in channels.slice(0, 3)"
      :key="ch.id"
      type="button"
      class="flex items-center gap-1 rounded-[6px] border backdrop-blur-sm transition-transform hover:scale-105"
      :class="
        variant === 'hud'
          ? light
            ? 'h-[19px] bg-[#f7f5f0]/92 px-1.5 text-[9.5px] font-semibold text-zinc-900 shadow-2xs'
            : 'h-[19px] bg-[#141720]/90 px-1.5 text-[9.5px] font-semibold text-zinc-100 shadow-2xs'
          : light
            ? 'h-[20px] bg-[#f7f5f0]/90 px-1 text-[9px] font-semibold text-zinc-900'
            : 'h-[20px] bg-[#181b25]/92 px-1 text-[9px] font-semibold text-zinc-100'
      "
      :style="{ borderColor: stateBorderTone(ch.state, ch.source) }"
      :title="channelTooltip(ch)"
      @click.stop="emit('focus', ch)"
      @contextmenu.prevent.stop="emit('dismiss', ch.id)"
    >
      <AgentBrandIcon :source="ch.source" :size="11" />
      <span v-if="variant === 'hud'" class="font-tech leading-none">
        {{ formatSignalBadge(ch.source) }}
      </span>
      <svg
        v-if="ch.state === 'working'"
        class="codex-spin h-[10px] w-[10px] shrink-0"
        viewBox="0 0 20 20"
        fill="none"
      >
        <circle
          cx="10"
          cy="10"
          r="7"
          :stroke="stateGlyphColor(ch)"
          stroke-opacity="0.28"
          stroke-width="2.6"
        />
        <path
          d="M10 3A7 7 0 0 1 17 10"
          :stroke="stateGlyphColor(ch)"
          stroke-width="2.8"
          stroke-linecap="round"
        />
      </svg>
      <span
        v-else
        class="h-[6px] w-[6px] shrink-0 rounded-full"
        :class="ch.state === 'attention' ? 'signal-blink' : ''"
        :style="{
          backgroundColor: stateGlyphColor(ch),
          boxShadow: `0 0 6px ${stateGlyphColor(ch)}`,
        }"
      />
    </button>
  </div>
</template>

<style scoped>
.codex-spin {
  animation: codex-rotate 0.95s linear infinite;
}

.signal-breath {
  animation: signal-breath-kf 1.6s ease-in-out infinite;
}

.signal-blink {
  animation: signal-blink-kf 0.85s ease-in-out infinite;
}

.signal-ping {
  animation: signal-ping-kf 1.25s cubic-bezier(0, 0, 0.2, 1) infinite;
}

@keyframes codex-rotate {
  from {
    transform: rotate(0deg);
  }
  to {
    transform: rotate(360deg);
  }
}

@keyframes signal-breath-kf {
  0%,
  100% {
    opacity: 0.45;
    transform: scale(0.86);
  }
  50% {
    opacity: 1;
    transform: scale(1.1);
  }
}

@keyframes signal-blink-kf {
  0%,
  100% {
    opacity: 1;
    transform: scale(1.12);
  }
  45% {
    opacity: 0.25;
    transform: scale(0.82);
  }
}

@keyframes signal-ping-kf {
  0% {
    transform: scale(0.85);
    opacity: 0.85;
  }
  80%,
  100% {
    transform: scale(1.55);
    opacity: 0;
  }
}
</style>
