<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

const props = defineProps<{
  text: string;
  lineDuration?: number;
}>();

const containerRef = ref<HTMLElement | null>(null);
const textRef = ref<HTMLElement | null>(null);

const shiftPx = ref(0);
const scrollSecs = ref(0);
const isOverflowing = ref(false);

let startTimer: number | null = null;

function clearTimers() {
  if (startTimer !== null) {
    window.clearTimeout(startTimer);
    startTimer = null;
  }
}

async function measureAndScheduleScroll() {
  clearTimers();
  shiftPx.value = 0;
  scrollSecs.value = 0;
  isOverflowing.value = false;

  await nextTick();
  // 等待 Transition 切句动画就位后精确测量宽度
  const container = containerRef.value;
  const textEl = textRef.value;
  if (!container || !textEl) return;

  const overflow = Math.ceil(textEl.scrollWidth - container.clientWidth);
  if (overflow <= 3) return;

  isOverflowing.value = true;
  const totalDur = Math.max(2.6, Math.min(10, props.lineDuration ?? 4.5));
  const runDur = Math.max(1.6, Math.min(7.5, totalDur - 1.1));

  // 起唱停顿 550ms 让人眼先读开头，再按本句剩余时长匀速滑完，绝不截断后半句
  startTimer = window.setTimeout(() => {
    scrollSecs.value = runDur;
    shiftPx.value = overflow + 6;
  }, 550);
}

watch(
  () => props.text,
  () => {
    void measureAndScheduleScroll();
  },
  { immediate: true }
);

onMounted(() => {
  void measureAndScheduleScroll();
});

onBeforeUnmount(() => {
  clearTimers();
});
</script>

<template>
  <div
    ref="containerRef"
    class="relative w-full overflow-hidden whitespace-nowrap"
    :style="
      isOverflowing
        ? {
            maskImage:
              'linear-gradient(90deg, transparent 0%, #000 5px, #000 calc(100% - 8px), transparent 100%)',
            WebkitMaskImage:
              'linear-gradient(90deg, transparent 0%, #000 5px, #000 calc(100% - 8px), transparent 100%)',
          }
        : undefined
    "
  >
    <Transition name="lyric-rise" mode="out-in" @after-enter="measureAndScheduleScroll">
      <span
        :key="text"
        ref="textRef"
        class="inline-block will-change-transform"
        :style="{
          transform: `translateX(-${shiftPx}px)`,
          transition: scrollSecs > 0 ? `transform ${scrollSecs}s linear` : 'none',
        }"
      >
        {{ text }}
      </span>
    </Transition>
  </div>
</template>
