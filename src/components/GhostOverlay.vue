<script setup lang="ts">
import { computed } from "vue";
import LyricStage from "./LyricStage.vue";
import SignalLedStrip from "./SignalLedStrip.vue";
import type { AgentSignalChannel } from "../utils/agentSignal";
import type { LyricMotionStyle, LyricSnapshot } from "../utils/lyricsClient";

const props = defineProps<{
  hasLiveLyrics: boolean;
  lyricSnap: LyricSnapshot;
  lyricStyle: LyricMotionStyle;
  accentHex: string;
  light: boolean;
  isPlaying: boolean;
  nowPlayingLine: string;
  milestoneFlash: boolean;
  getLyricClock: () => number;
  syncVersion: number;
  combo: number;
  kpm: number;
  bottomRailPct: number;
  toastText: string | null;
  focusTapeRunning: boolean;
  focusTapePaused: boolean;
  focusTapeClock: string;
  dragging?: boolean;
  agentSignals?: AgentSignalChannel[];
}>();

const emit = defineEmits<{
  exitGhost: [];
  focusSignal: [channel: AgentSignalChannel];
  dismissSignal: [channelId: string];
}>();

const hasUrgentSignal = computed(() =>
  Boolean(props.agentSignals?.some((ch) => ch.state !== "working"))
);
const showGhostSignalTakeover = computed(
  () => Boolean(props.agentSignals && props.agentSignals.length > 0) && (hasUrgentSignal.value || !props.hasLiveLyrics)
);
</script>

<template>
  <!-- 空气浮层态：彻底移除机箱底框与阴影，仅保留高可读纯文字/双行歌词与 2px 极细律动线（整区零死区可拖） -->
  <div
    class="ghost-stage relative flex h-full w-full flex-col justify-center px-3"
    :class="[
      light ? 'ghost-text-light' : 'ghost-text-dark',
      dragging ? 'cursor-grabbing' : 'cursor-grab active:cursor-grabbing',
    ]"
    title="空气浮层态 · 任意处拖拽（按住 Shift 禁用磁吸） · 双击切回灵动胶囊 · 右键打开菜单"
    @dblclick.stop="emit('exitGhost')"
  >
    <div
      v-if="showGhostSignalTakeover && agentSignals"
      class="relative z-20 flex h-full w-full items-center justify-center"
    >
      <SignalLedStrip
        :channels="agentSignals"
        :light="light"
        variant="ghost"
        @focus="emit('focusSignal', $event)"
        @dismiss="emit('dismissSignal', $event)"
      />
    </div>

    <template v-else>
      <div
        v-if="agentSignals && agentSignals.length > 0"
        class="absolute top-0.5 right-2.5 z-20"
      >
        <SignalLedStrip
          :channels="agentSignals"
          :light="light"
          variant="hud"
          @focus="emit('focusSignal', $event)"
          @dismiss="emit('dismissSignal', $event)"
        />
      </div>

      <div
        v-if="toastText"
      class="pointer-events-none truncate text-center text-[11.5px] font-semibold tracking-tight"
      :style="{ color: accentHex }"
    >
      {{ toastText }}
    </div>

    <div
      v-else-if="hasLiveLyrics"
      class="pointer-events-none h-[36px] w-full transition-opacity duration-200"
      :class="isPlaying ? 'opacity-100' : 'opacity-65'"
    >
      <LyricStage
        :snap="lyricSnap"
        :style-mode="lyricStyle"
        :accent-hex="accentHex"
        :light="light"
        :is-playing="isPlaying"
        :now-playing-line="nowPlayingLine"
        :milestone-flash="milestoneFlash"
        :get-lyric-clock="getLyricClock"
        :sync-version="syncVersion"
        size="pill"
      />
    </div>

    <div
      v-else-if="nowPlayingLine"
      class="pointer-events-none flex items-center justify-between gap-2"
    >
      <span
        class="truncate text-[12px] font-semibold"
        :class="light ? 'text-zinc-900' : 'text-zinc-50'"
      >
        {{ nowPlayingLine }}
      </span>
      <span
        v-if="combo > 0"
        class="font-num shrink-0 text-[12px] font-bold"
        :style="{ color: accentHex }"
      >
        ×{{ combo }}
      </span>
    </div>

    <div
      v-else
      class="pointer-events-none flex items-center justify-between gap-2"
    >
      <div class="flex items-baseline gap-1.5">
        <span
          class="font-num text-[17px] leading-none font-bold"
          :style="{ color: combo > 0 ? accentHex : undefined }"
          :class="combo > 0 ? '' : light ? 'text-zinc-700/80' : 'text-zinc-300/80'"
        >
          ×{{ combo }}
        </span>
        <span
          v-if="kpm > 0"
          class="font-tech text-[10px] font-semibold"
          :class="light ? 'text-zinc-600' : 'text-zinc-300'"
        >
          {{ kpm }} KPM
        </span>
      </div>
      <span
        v-if="focusTapeRunning"
        class="font-tech flex items-center gap-1 text-[10px] font-semibold"
        :class="focusTapePaused ? 'text-amber-500' : 'text-rose-500'"
      >
        <span
          class="h-1.5 w-1.5 rounded-full"
          :class="focusTapePaused ? 'bg-amber-500' : 'animate-pulse bg-rose-500'"
        />
        {{ focusTapeClock }}
      </span>
    </div>
    </template>

    <!-- 极细 2px 呼吸律动底线 -->
    <div
      class="pointer-events-none absolute right-4 bottom-[3px] left-4 h-[2px] overflow-hidden rounded-full"
      :class="light ? 'bg-black/[0.08]' : 'bg-white/[0.10]'"
    >
      <div
        class="h-full rounded-full transition-[width,background-color] duration-150"
        :style="{
          width: `${bottomRailPct}%`,
          backgroundColor: accentHex,
        }"
      />
    </div>
  </div>
</template>

<style scoped>
.ghost-text-dark {
  text-shadow:
    0 1px 4px rgba(0, 0, 0, 0.78),
    0 0 12px rgba(0, 0, 0, 0.48);
}

.ghost-text-light {
  text-shadow:
    0 1px 4px rgba(255, 255, 255, 0.92),
    0 0 10px rgba(255, 255, 255, 0.75);
}
</style>
