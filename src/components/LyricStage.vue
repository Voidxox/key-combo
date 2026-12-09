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
  syncVersion?: number;
  /** 统一权威歌词时钟（秒，已含 lookahead 与用户偏移），彻底消除组件内双时钟漂移 */
  getLyricClock?: () => number;
}>();

const trackRef = ref<HTMLElement | null>(null);
const activeLineRef = ref<HTMLElement | null>(null);
const karaokeMeasureRef = ref<HTMLElement | null>(null);
const isOverflowing = ref(false);
const activeTokenIdx = ref(-1);

interface TokenBound {
  left: number;
  right: number;
}

let rafId = 0;
let overflowPx = 0;
let trackClientW = 0;
let totalTextW = 0;
let tokenBounds: TokenBound[] = [];
let currentPanX = 0;
let linePerfAnchor = 0;
let lineDurationMs = 3200;
let lastLineKey = "";
let lastFrameTs = 0;
let trackResizeObserver: ResizeObserver | null = null;
let unmounted = false;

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
    props.snap.interludeRemaining <= 1.25
);

const interludeCountdownSecs = computed(() => {
  if (!props.snap.isInterlude) return 0;
  const rem = props.snap.interludeRemaining;
  if (rem <= 0.15 || rem > 3.5) return 0;
  return Math.ceil(rem);
});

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
    trackClientW = 0;
    totalTextW = 0;
    tokenBounds = [];
    isOverflowing.value = false;
    return;
  }
  trackClientW = track.clientWidth;
  totalTextW = el.scrollWidth;
  const diff = Math.ceil(totalTextW - trackClientW);
  overflowPx = diff > 3 ? diff + 10 : 0;
  isOverflowing.value = overflowPx > 0;

  // 一次性预测量所有字词精确像素区间，动画循环内 0 次 DOM 布局查询（彻底消除重排抖动）
  const measureEl = karaokeMeasureRef.value;
  if (measureEl && props.styleMode === "karaoke") {
    const baseRect = measureEl.getBoundingClientRect();
    const bounds: TokenBound[] = [];
    const children = measureEl.children;
    for (let i = 0; i < children.length; i++) {
      const r = (children[i] as HTMLElement).getBoundingClientRect();
      bounds.push({
        left: Math.max(0, r.left - baseRect.left),
        right: Math.max(0, r.right - baseRect.left),
      });
    }
    tokenBounds = bounds;
    if (baseRect.width > 0) {
      totalTextW = baseRect.width;
    }
  } else {
    tokenBounds = [];
  }
}

function readElapsedSec(): number {
  if (props.getLyricClock) {
    return Math.max(0, props.getLyricClock() - props.snap.lineStart);
  }
  return Math.max(0, (performance.now() - linePerfAnchor) / 1000);
}

/** 按真实逐字时间表计算毫秒级连续扫光像素位置（字间换气自然停顿，拉长音丝滑推进） */
function computeSweepPx(elapsedSec: number, p: number): number {
  const list = timedTokens.value;
  const len = list.length;
  if (props.styleMode === "karaoke" && len > 0 && tokenBounds.length === len) {
    if (elapsedSec <= list[0].startSec) return -6;
    const lastIdx = len - 1;
    if (elapsedSec >= list[lastIdx].endSec) {
      return totalTextW + 18;
    }
    for (let i = 0; i < len; i++) {
      const tok = list[i];
      if (elapsedSec < tok.startSec) {
        return i > 0 ? tokenBounds[i - 1].right : -6;
      }
      if (elapsedSec <= tok.endSec) {
        const dur = Math.max(0.04, tok.endSec - tok.startSec);
        const ratio = Math.min(1, Math.max(0, (elapsedSec - tok.startSec) / dur));
        const b = tokenBounds[i];
        const targetRight = i === lastIdx ? b.right + 18 : b.right;
        return b.left + (targetRight - b.left) * ratio;
      }
    }
    return totalTextW + 18;
  }
  return p <= 0 ? -6 : p * (totalTextW + 18);
}

function applyProgressToDom(elapsedSec: number, p: number, dtSec: number) {
  const el = activeLineRef.value;
  if (!el) return;

  const pct = (p * 100).toFixed(2);
  el.style.setProperty("--lp", `${pct}%`);

  const sweepPx = computeSweepPx(elapsedSec, p);
  if (props.styleMode === "karaoke") {
    el.style.setProperty("--sweep-px", `${sweepPx.toFixed(2)}px`);
  }

  if (props.styleMode === "kinetic") {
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

  // 帧率无关指数平滑跟焦（60Hz/120Hz/165Hz 同款丝滑液体推进，无离散跳动与句尾回弹）
  if (overflowPx > 0) {
    const focusPx = Math.min(totalTextW, Math.max(0, sweepPx));
    const targetPan =
      trackClientW > 0
        ? Math.min(overflowPx, Math.max(0, focusPx - trackClientW * 0.44))
        : Math.min(overflowPx, p * overflowPx);

    if (dtSec <= 0) {
      currentPanX = targetPan;
    } else {
      const alpha = 1 - Math.exp(-Math.min(0.1, dtSec) * 7.5);
      currentPanX =
        Math.abs(targetPan - currentPanX) < 0.15
          ? targetPan
          : currentPanX + (targetPan - currentPanX) * alpha;
    }
    el.style.transform = `translate3d(-${currentPanX.toFixed(2)}px, 0, 0)`;
  } else {
    currentPanX = 0;
    el.style.transform = "translate3d(0, 0, 0)";
  }
}

function tickSmooth(nowTs: number) {
  rafId = 0;
  if (document.hidden || !props.isPlaying || props.snap.isInterlude || !props.snap.current) {
    return;
  }

  // 满帧原生刷新率驱动（零人为 30fps 掉帧卡顿，对标 Apple Music 丝滑度）
  const dtSec = lastFrameTs > 0 ? Math.min(0.1, Math.max(0.001, (nowTs - lastFrameTs) / 1000)) : 0.016;
  lastFrameTs = nowTs;

  const elapsedSec = readElapsedSec();
  const p = Math.min(1, Math.max(0, (elapsedSec * 1000) / Math.max(500, lineDurationMs)));
  applyProgressToDom(elapsedSec, p, dtSec);

  const list = timedTokens.value;
  const tailSec = list.length > 0 ? list[list.length - 1].endSec : lineDurationMs / 1000;
  const panSettled = overflowPx <= 0 || Math.abs(currentPanX - overflowPx) < 0.35;
  if (p >= 1 && elapsedSec >= tailSec + 0.12 && panSettled) {
    return;
  }

  rafId = requestAnimationFrame(tickSmooth);
}

function startOrSyncRaf() {
  stopRaf();
  if (document.hidden || props.snap.isInterlude || !props.snap.current) {
    return;
  }
  const elapsedSec = readElapsedSec();
  const initialP = Math.min(1, Math.max(0, (elapsedSec * 1000) / Math.max(500, lineDurationMs)));
  applyProgressToDom(elapsedSec, initialP, 0);
  if (props.isPlaying) {
    lastFrameTs = 0;
    rafId = requestAnimationFrame(tickSmooth);
  }
}

function resyncLine(forceReset = false) {
  const key = lineKey.value;
  const changed = forceReset || key !== lastLineKey;
  const list = timedTokens.value;
  const wordEndMs = list.length > 0 ? list[list.length - 1].endSec * 1000 : 0;
  lineDurationMs = Math.max(500, props.snap.singDuration * 1000, wordEndMs);

  if (changed) {
    lastLineKey = key;
    activeTokenIdx.value = -1;
    currentPanX = 0;
    lastFrameTs = 0;
    linePerfAnchor = performance.now() - props.snap.elapsedInLine * 1000;
    void nextTick(() => {
      measureOverflow();
      startOrSyncRaf();
    });
    return;
  }

  if (!props.getLyricClock) {
    const predictedElapsed = (performance.now() - linePerfAnchor) / 1000;
    if (Math.abs(predictedElapsed - props.snap.elapsedInLine) > 0.12) {
      linePerfAnchor = performance.now() - props.snap.elapsedInLine * 1000;
      startOrSyncRaf();
    }
  }
}

function onVisibilityChange() {
  if (document.hidden) {
    stopRaf();
  } else {
    resyncLine(true);
  }
}

watch(
  () => props.syncVersion,
  () => {
    if (props.snap.isInterlude || !props.snap.current) return;
    const elapsedSec = readElapsedSec();
    const p = Math.min(1, Math.max(0, (elapsedSec * 1000) / Math.max(500, lineDurationMs)));
    applyProgressToDom(elapsedSec, p, 0);
    if (props.isPlaying) startOrSyncRaf();
  }
);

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
    // 拥有共享权威时钟时禁止外部 40ms 定时器反复打断/重启 RAF
    if (!props.getLyricClock && !props.snap.isInterlude && props.snap.current) {
      resyncLine(false);
    }
  }
);

watch(
  () => props.isPlaying,
  (playing) => {
    if (!playing) {
      stopRaf();
    } else {
      resyncLine(true);
    }
  }
);

watch(
  () => props.styleMode,
  () => {
    if (!props.snap.isInterlude && props.snap.current) {
      resyncLine(true);
    }
  }
);

onMounted(() => {
  document.addEventListener("visibilitychange", onVisibilityChange);
  if (typeof ResizeObserver !== "undefined") {
    trackResizeObserver = new ResizeObserver(() => {
      if (!unmounted && !props.snap.isInterlude && props.snap.current) {
        measureOverflow();
        startOrSyncRaf();
      }
    });
    if (trackRef.value) {
      trackResizeObserver.observe(trackRef.value);
    }
  }
  if (typeof document !== "undefined" && document.fonts?.ready) {
    void document.fonts.ready.then(() => {
      if (!unmounted && !props.snap.isInterlude && props.snap.current) {
        measureOverflow();
        startOrSyncRaf();
      }
    });
  }
  resyncLine(true);
});

watch(trackRef, (el, prev) => {
  if (!trackResizeObserver) return;
  if (prev) trackResizeObserver.unobserve(prev);
  if (el) trackResizeObserver.observe(el);
});

onBeforeUnmount(() => {
  unmounted = true;
  stopRaf();
  document.removeEventListener("visibilitychange", onVisibilityChange);
  if (trackResizeObserver) {
    trackResizeObserver.disconnect();
    trackResizeObserver = null;
  }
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
      <div class="flex items-center justify-between gap-1.5" :class="trackHeightClass" data-tauri-drag-region>
        <div class="flex min-w-0 flex-1 items-center gap-1.5" data-tauri-drag-region>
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
        <span
          v-if="interludeCountdownSecs > 0"
          data-tauri-drag-region
          class="font-tech shrink-0 rounded-[4px] px-1 py-[1px] text-[8.5px] leading-none font-semibold"
          :style="{
            color: accentHex,
            backgroundColor: light ? `${accentHex}14` : `${accentHex}20`,
          }"
        >
          {{ interludeCountdownSecs }}s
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
              <!-- 模式 1（默认）：Apple Music 同款 60fps 双层柔边光学扫光（零缩放抖动、零字体重绘） -->
              <template v-if="styleMode === 'karaoke'">
                <span class="relative inline-block whitespace-nowrap">
                  <span ref="karaokeMeasureRef" class="lyric-k-base inline whitespace-nowrap"
                    ><span
                      v-for="(tok, idx) in timedTokens"
                      :key="idx"
                      class="inline whitespace-pre"
                      >{{ tok.text }}</span
                    ></span
                  ><span
                    aria-hidden="true"
                    class="lyric-k-fill pointer-events-none absolute top-0 left-0 whitespace-pre"
                    ><span
                      v-for="(tok, idx) in timedTokens"
                      :key="idx"
                      class="inline whitespace-pre"
                      >{{ tok.text }}</span
                    ></span
                  >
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

      <!-- 副行：双语译文（高可读暖对比）与下句预告（轻盈微箭标）清晰区分视觉层级 -->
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
            class="absolute inset-x-0 top-0 flex items-center truncate"
            :class="[
              subTextClass,
              snap.subText
                ? light
                  ? 'font-medium text-zinc-700/90'
                  : 'font-medium text-zinc-200/88'
                : light
                  ? 'font-normal text-zinc-500/75'
                  : 'font-normal text-zinc-400/68',
            ]"
          >
            <span v-if="!snap.subText" class="mr-1 shrink-0 text-[8.5px] opacity-45">↳</span>
            <span class="truncate">{{ subLineText }}</span>
          </div>
        </Transition>
      </div>
    </template>
  </div>
</template>
