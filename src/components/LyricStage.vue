<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { LyricMotionStyle, LyricSnapshot } from "../utils/lyricsClient";

const props = defineProps<{
  snap: LyricSnapshot;
  styleMode: LyricMotionStyle;
  accentHex: string;
  light?: boolean;
  isPlaying: boolean;
  nowPlayingLine?: string;
  size?: "hud" | "pill" | "panel";
  milestoneFlash?: boolean;
}>();

const trackRef = ref<HTMLElement | null>(null);
const activeLineRef = ref<HTMLElement | null>(null);
const isOverflowing = ref(false);
const activeTokenIdx = ref(-1);

let rafId = 0;
let overflowPx = 0;
let linePerfAnchor = 0;
let lineDurationMs = 3200;
let lastLineKey = "";
let lastPaintTs = 0;

const sizeKind = computed(() => props.size ?? "hud");
interface TimedToken {
  text: string;
  startSec: number; // 相对 lineStart 的起始秒
  endSec: number; // 相对 lineStart 的结束秒
  isPause: boolean;
}

const lineKey = computed(() => `${props.snap.index}:${props.snap.hasWordSync ? "w" : "l"}:${props.snap.current}`);
const subLineText = computed(() => props.snap.subText || props.snap.next);
const subLineKey = computed(() => `${props.snap.index}:sub:${subLineText.value}`);

/**
 * 双轨字词时间表：
 * 1) 有真逐字时间戳（YRC / Enhanced LRC）时直接使用精确起止毫秒；
 * 2) 无逐字时间戳时采用标点/空格加权分词，在逗号与换气处自然停顿。
 */
const timedTokens = computed<TimedToken[]>(() => {
  const text = props.snap.current;
  if (!text || (props.styleMode !== "karaoke" && props.styleMode !== "kinetic")) return [];

  const words = props.snap.words;
  if (words && words.length > 0) {
    const base = props.snap.lineStart;
    const raw: TimedToken[] = words.map((w) => ({
      text: w.text,
      startSec: Math.max(0, w.start - base),
      endSec: Math.max(0.04, w.end - base),
      isPause: /^[\s,，.。!！?？;；、]+$/.test(w.text),
    }));
    if (raw.length <= 44) return raw;
    const merged: TimedToken[] = [];
    const step = Math.ceil(raw.length / 36);
    for (let i = 0; i < raw.length; i += step) {
      const slice = raw.slice(i, i + step);
      merged.push({
        text: slice.map((s) => s.text).join(""),
        startSec: slice[0].startSec,
        endSec: slice[slice.length - 1].endSec,
        isPause: false,
      });
    }
    return merged;
  }

  const rawParts: string[] = [];
  const regex =
    /[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]|[^\s\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]+|\s+/g;
  let m: RegExpExecArray | null;
  while ((m = regex.exec(text)) !== null) {
    rawParts.push(m[0]);
  }
  const tokens =
    rawParts.length <= 34
      ? rawParts
      : (() => {
          const out: string[] = [];
          const step = Math.ceil(rawParts.length / 30);
          for (let i = 0; i < rawParts.length; i += step) {
            out.push(rawParts.slice(i, i + step).join(""));
          }
          return out;
        })();

  const weights = tokens.map((tok) => {
    if (/^[\s]+$/.test(tok)) return 0.35;
    if (/^[,，.。!！?？;；、]+$/.test(tok)) return 0.9;
    if (/^[\u4e00-\u9fff\u3040-\u30ff\uac00-\ud7af]+$/.test(tok)) return tok.length * 1.0;
    return Math.max(0.65, tok.length * 0.32);
  });
  const totalW = Math.max(0.1, weights.reduce((a, b) => a + b, 0));
  const dur = Math.max(0.9, props.snap.singDuration);

  let acc = 0;
  return tokens.map((tok, i) => {
    const startSec = (acc / totalW) * dur;
    acc += weights[i];
    const endSec = (acc / totalW) * dur;
    return {
      text: tok,
      startSec,
      endSec,
      isPause: /^[\s,，.。!！?？;；、]+$/.test(tok),
    };
  });
});

const kineticStaggerMs = computed(() => {
  const n = Math.max(1, timedTokens.value.length);
  return Math.min(26, Math.max(8, Math.round(230 / n)));
});

/** 间奏三点蓄力倒计时气泡（按真实剩余时长依次蓄满，开唱前 1.1s 聚拢提示） */
const interludeDots = computed(() => {
  const p = props.snap.interludeProgress;
  return [0, 1, 2].map((i) => {
    const start = i * 0.31;
    const fill = Math.min(1, Math.max(0, (p - start) / 0.31));
    return {
      opacity: 0.24 + fill * 0.76,
      scale: 0.78 + fill * 0.36,
    };
  });
});

const interludeImminent = computed(
  () =>
    props.snap.isInterlude &&
    props.snap.interludeRemaining > 0 &&
    props.snap.interludeRemaining <= 1.15
);

const transitionName = computed(() => {
  switch (props.styleMode) {
    case "spring":
      return "lyric-spring";
    case "kinetic":
      return "lyric-kinetic-line";
    case "hardware":
      return "lyric-flap";
    case "karaoke":
    default:
      return "lyric-fluid";
  }
});

// 充足行高与顶部抬升余量，彻底杜绝中文字形上下裁切
const trackHeightClass = computed(() => {
  if (sizeKind.value === "panel") return "h-[18px]";
  if (sizeKind.value === "pill") return "h-[22px]";
  return "h-[21px]";
});

const mainTextClass = computed(() => {
  if (sizeKind.value === "panel") return "text-[11px] leading-[18px] font-semibold";
  if (sizeKind.value === "pill") return "text-[12.5px] leading-[22px] font-bold tracking-[-0.01em]";
  return "text-[12px] leading-[21px] font-bold tracking-[-0.01em]";
});

const subTrackHeightClass = computed(() => {
  if (sizeKind.value === "panel") return "h-[13px]";
  return "h-[15px]";
});

const subTextClass = computed(() => {
  if (sizeKind.value === "panel") return "text-[9px] leading-[13px]";
  return "text-[10px] leading-[15px]";
});

function stopRaf() {
  if (rafId !== 0) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
}

function measureOverflow() {
  const track = trackRef.value;
  const el = activeLineRef.value;
  if (!track || !el) {
    overflowPx = 0;
    isOverflowing.value = false;
    return;
  }
  const diff = Math.ceil(el.scrollWidth - track.clientWidth);
  overflowPx = diff > 3 ? diff + 8 : 0;
  isOverflowing.value = overflowPx > 0;
}

function applyProgressToDom(elapsedSec: number, p: number) {
  const el = activeLineRef.value;
  if (!el) return;

  const pct = (p * 100).toFixed(2);
  el.style.setProperty("--lp", `${pct}%`);

  if (overflowPx > 0) {
    const panRatio = Math.min(1, Math.max(0, (p - 0.2) / 0.66));
    const eased = panRatio * panRatio * (3 - 2 * panRatio);
    el.style.transform = `translate3d(-${(eased * overflowPx).toFixed(1)}px, 0, 0)`;
  } else {
    el.style.transform = "translate3d(0, 0, 0)";
  }

  if (props.styleMode === "karaoke" || props.styleMode === "kinetic") {
    const list = timedTokens.value;
    const len = list.length;
    if (len > 0) {
      let idx = -1;
      if (elapsedSec >= list[len - 1].endSec) {
        idx = len;
      } else {
        for (let i = 0; i < len; i++) {
          if (elapsedSec >= list[i].startSec) {
            idx = i;
          } else {
            break;
          }
        }
      }
      if (idx !== activeTokenIdx.value) {
        activeTokenIdx.value = idx;
      }
    }
  }
}

function tickSmooth(nowTs: number) {
  rafId = 0;
  if (document.hidden || !props.isPlaying || props.snap.isInterlude || !props.snap.current) {
    return;
  }

  // ~30fps 更新兼顾真逐字精准度与极低透明窗体 GPU 合成开销
  if (nowTs - lastPaintTs >= 32) {
    lastPaintTs = nowTs;
    const elapsedSec = Math.max(0, (performance.now() - linePerfAnchor) / 1000);
    const p = Math.min(1, Math.max(0, (elapsedSec * 1000) / Math.max(800, lineDurationMs)));
    applyProgressToDom(elapsedSec, p);
    if (p >= 1) {
      return;
    }
  }

  rafId = requestAnimationFrame(tickSmooth);
}

function startOrSyncRaf() {
  stopRaf();
  if (document.hidden || !props.isPlaying || props.snap.isInterlude || !props.snap.current) {
    return;
  }
  const initialP = Math.min(1, Math.max(0, props.snap.lineProgress));
  applyProgressToDom(Math.max(0, props.snap.elapsedInLine), initialP);
  if (initialP < 1) {
    lastPaintTs = 0;
    rafId = requestAnimationFrame(tickSmooth);
  }
}

function resyncLine(forceReset = false) {
  const key = lineKey.value;
  const changed = forceReset || key !== lastLineKey;
  lineDurationMs = Math.max(900, props.snap.singDuration * 1000);

  if (changed) {
    lastLineKey = key;
    activeTokenIdx.value = -1;
    linePerfAnchor = performance.now() - props.snap.elapsedInLine * 1000;
    void nextTick(() => {
      measureOverflow();
      startOrSyncRaf();
    });
    return;
  }

  const predictedElapsed = (performance.now() - linePerfAnchor) / 1000;
  if (Math.abs(predictedElapsed - props.snap.elapsedInLine) > 0.35) {
    linePerfAnchor = performance.now() - props.snap.elapsedInLine * 1000;
    startOrSyncRaf();
  }
}

function onVisibilityChange() {
  if (document.hidden) {
    stopRaf();
  } else {
    resyncLine(true);
  }
}

function karaokeCharClass(idx: number): string {
  const cur = activeTokenIdx.value;
  if (cur < 0) return "lyric-c-wait";
  if (idx < cur) return "lyric-c-done";
  if (idx === cur) return "lyric-c-crest";
  if (idx === cur + 1) return "lyric-c-lead";
  return "lyric-c-wait";
}

watch(
  () => [props.snap.index, props.snap.current, props.snap.isInterlude],
  () => {
    if (props.snap.isInterlude || !props.snap.current) {
      stopRaf();
      lastLineKey = "";
      isOverflowing.value = false;
      return;
    }
    resyncLine(true);
  },
  { immediate: true }
);

watch(
  () => props.snap.elapsedInLine,
  () => {
    if (!props.snap.isInterlude && props.snap.current) {
      resyncLine(false);
    }
  }
);

watch(
  () => [props.isPlaying, props.styleMode],
  () => {
    if (!props.isPlaying) {
      stopRaf();
    } else {
      resyncLine(true);
    }
  }
);

onMounted(() => {
  document.addEventListener("visibilitychange", onVisibilityChange);
  resyncLine(true);
});

onBeforeUnmount(() => {
  stopRaf();
  document.removeEventListener("visibilitychange", onVisibilityChange);
});
</script>

<template>
  <div
    class="lyric-stage font-lyric relative flex h-full w-full flex-col justify-center overflow-hidden"
    :class="[
      `lyric-mode-${styleMode}`,
      light ? 'lyric-theme-light' : 'lyric-theme-dark',
      milestoneFlash ? 'lyric-milestone-shimmer' : '',
    ]"
    :style="{ '--lyric-accent': accentHex }"
  >
    <!-- 1. 前奏 / 长间奏蓄力倒计时呼吸态 -->
    <template v-if="snap.isInterlude">
      <div class="flex items-center gap-1.5" :class="trackHeightClass" data-tauri-drag-region>
        <span
          class="flex shrink-0 items-center transition-all duration-300"
          :class="interludeImminent ? 'gap-[1.5px] scale-110' : 'gap-[3px]'"
          :style="{ color: accentHex }"
        >
          <span
            v-for="(dot, i) in interludeDots"
            :key="i"
            class="h-[4.5px] w-[4.5px] rounded-full bg-current transition-transform duration-200"
            :style="{
              opacity: dot.opacity,
              transform: `scale(${dot.scale})`,
            }"
          />
        </span>
        <span
          data-tauri-drag-region
          class="truncate"
          :class="[
            sizeKind === 'panel' ? 'text-[10.5px] font-semibold' : 'text-[11.5px] font-semibold',
            light ? 'text-zinc-900' : 'text-zinc-100',
          ]"
        >
          {{ nowPlayingLine || "间奏蓄力" }}
        </span>
      </div>

      <div
        v-if="snap.next"
        data-tauri-drag-region
        class="truncate transition-opacity duration-300"
        :class="[
          subTrackHeightClass,
          subTextClass,
          interludeImminent
            ? light
              ? 'text-zinc-800 font-medium'
              : 'text-zinc-200 font-medium'
            : light
              ? 'text-zinc-500'
              : 'text-zinc-400',
        ]"
      >
        {{ snap.next }}
      </div>
    </template>

    <!-- 2. 演唱态：零裁切双槽并发主句 + 延迟跟进副句 -->
    <template v-else>
      <div
        ref="trackRef"
        data-tauri-drag-region
        class="relative w-full overflow-hidden whitespace-nowrap"
        :class="trackHeightClass"
        :style="
          isOverflowing
            ? {
                maskImage:
                  'linear-gradient(90deg, transparent 0%, #000 6px, #000 calc(100% - 12px), transparent 100%)',
                WebkitMaskImage:
                  'linear-gradient(90deg, transparent 0%, #000 6px, #000 calc(100% - 12px), transparent 100%)',
              }
            : undefined
        "
      >
        <Transition :name="transitionName" @enter="measureOverflow">
          <div
            :key="lineKey"
            data-tauri-drag-region
            class="lyric-slot absolute top-0 left-0 w-full whitespace-nowrap"
          >
            <div
              ref="activeLineRef"
              data-tauri-drag-region
              class="lyric-active-line inline-flex items-center whitespace-nowrap will-change-transform"
              :class="[
                mainTextClass,
                styleMode === 'spring' ? 'lyric-spring-beat' : '',
                styleMode === 'hardware' ? 'lyric-hardware-line font-tech' : '',
              ]"
            >
              <!-- 模式 1（默认）：Apple Music 逐字柔光浮起波浪（支持 YRC 真逐字与标点加权双轨） -->
              <template v-if="styleMode === 'karaoke'">
                <span
                  v-for="(tok, idx) in timedTokens"
                  :key="idx"
                  class="lyric-c-tok inline-block whitespace-pre"
                  :class="karaokeCharClass(idx)"
                >
                  {{ tok.text }}
                </span>
              </template>

              <!-- 模式 2：弹簧景深滚轮 + 左侧律动进度标尺 -->
              <template v-else-if="styleMode === 'spring'">
                <span class="lyric-spring-bar mr-1.5 inline-block shrink-0" aria-hidden="true">
                  <span class="lyric-spring-bar-fill" />
                </span>
                <span class="lyric-spring-text">{{ snap.current }}</span>
              </template>

              <!-- 模式 3：动态海报错峰弹入 + 跟随聚焦光轨 -->
              <template v-else-if="styleMode === 'kinetic'">
                <span class="relative inline-flex items-center">
                  <span
                    v-for="(tok, idx) in timedTokens"
                    :key="idx"
                    class="lyric-k-tok inline-block whitespace-pre"
                    :class="
                      idx === activeTokenIdx
                        ? 'lyric-k-hot'
                        : idx < activeTokenIdx
                          ? 'lyric-k-sung'
                          : 'lyric-k-wait'
                    "
                    :style="{ animationDelay: `${idx * kineticStaggerMs}ms` }"
                  >
                    {{ tok.text }}
                  </span>
                  <span class="lyric-k-rail" aria-hidden="true" />
                </span>
              </template>

              <!-- 模式 4：博朗/OP-1 机械翻牌 + 磁带游标光点 -->
              <template v-else>
                <span class="lyric-hw-text">{{ snap.current }}</span>
                <span class="lyric-hw-track" aria-hidden="true">
                  <span class="lyric-hw-head" />
                </span>
              </template>
            </div>
          </div>
        </Transition>
      </div>

      <!-- 副行：双语译文或下一句预告（清晰高可读度 + 65ms 延迟跟进上滑） -->
      <div
        v-if="subLineText"
        data-tauri-drag-region
        class="relative w-full overflow-hidden whitespace-nowrap"
        :class="subTrackHeightClass"
      >
        <Transition name="lyric-sub-rise">
          <div
            :key="subLineKey"
            data-tauri-drag-region
            class="absolute inset-x-0 top-0 truncate font-medium"
            :class="[
              subTextClass,
              snap.subText
                ? light
                  ? 'text-zinc-600'
                  : 'text-zinc-300/90'
                : light
                  ? 'text-zinc-500/85'
                  : 'text-zinc-400/80',
            ]"
          >
            {{ subLineText }}
          </div>
        </Transition>
      </div>
    </template>
  </div>
</template>
