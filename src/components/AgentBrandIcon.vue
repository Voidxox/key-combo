<script setup lang="ts">
import { computed } from "vue";
import { getPlatformBrand } from "../utils/agentSignal";

const props = withDefaults(
  defineProps<{
    source: string;
    size?: number;
    monochrome?: boolean;
  }>(),
  {
    size: 14,
    monochrome: false,
  }
);

const kind = computed(() => props.source.trim().toLowerCase());
const strokeColor = computed(() =>
  props.monochrome ? "currentColor" : getPlatformBrand(props.source).brandHex
);
</script>

<template>
  <!-- OpenAI Codex 官方几何六瓣/圆环结徽标 -->
  <svg
    v-if="kind === 'codex'"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="shrink-0"
  >
    <path
      d="M20.3 10.1a4.7 4.7 0 0 0-.4-3.9 4.8 4.8 0 0 0-5.2-2.3 4.7 4.7 0 0 0-3.5-1.6 4.8 4.8 0 0 0-4.6 3.3 4.7 4.7 0 0 0-3.2 2.3 4.8 4.8 0 0 0 .6 5.6 4.7 4.7 0 0 0 .4 3.9 4.8 4.8 0 0 0 5.2 2.3 4.7 4.7 0 0 0 3.5 1.6 4.8 4.8 0 0 0 4.6-3.3 4.7 4.7 0 0 0 3.2-2.3 4.8 4.8 0 0 0-.6-5.6Z"
      :stroke="strokeColor"
      stroke-width="1.85"
      stroke-linejoin="round"
    />
    <path
      d="M12 7.5v4.5l3.9 2.25M12 12l-3.9 2.25M12 12l3.9-2.25M12 12l-3.9-2.25M12 12v4.5"
      :stroke="strokeColor"
      stroke-width="1.65"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>

  <!-- Antigravity (AGY) 轨道星芒徽标 -->
  <svg
    v-else-if="kind === 'agy'"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="shrink-0"
  >
    <ellipse
      cx="12"
      cy="12"
      rx="9.2"
      ry="4.4"
      transform="rotate(-28 12 12)"
      :stroke="strokeColor"
      stroke-width="1.7"
      stroke-opacity="0.72"
    />
    <path
      d="M12 4.2 13.7 9.6 19.1 11.3 13.7 13 12 18.4 10.3 13 4.9 11.3 10.3 9.6 12 4.2Z"
      :fill="strokeColor"
    />
  </svg>

  <!-- T3 Code 终端指令框徽标 -->
  <svg
    v-else-if="kind === 't3code'"
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="shrink-0"
  >
    <rect
      x="3"
      y="4"
      width="18"
      height="16"
      rx="4"
      :stroke="strokeColor"
      stroke-width="1.85"
    />
    <path
      d="M7.5 9.5h4.2M9.6 9.5v5.5"
      :stroke="strokeColor"
      stroke-width="1.85"
      stroke-linecap="round"
    />
    <path
      d="M13.6 9.6h2.7c.75 0 1.25.45 1.25 1.1 0 .55-.35.95-.9 1.1.65.15 1.05.6 1.05 1.25 0 .75-.55 1.3-1.45 1.3h-2.65"
      :stroke="strokeColor"
      stroke-width="1.7"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>

  <!-- 通用构建/Agent 终端徽标 -->
  <svg
    v-else
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    xmlns="http://www.w3.org/2000/svg"
    class="shrink-0"
  >
    <rect
      x="3"
      y="4"
      width="18"
      height="16"
      rx="4"
      :stroke="strokeColor"
      stroke-width="1.85"
    />
    <path
      d="m8 9.5 3 2.5-3 2.5M12.5 14.5h3.5"
      :stroke="strokeColor"
      stroke-width="1.85"
      stroke-linecap="round"
      stroke-linejoin="round"
    />
  </svg>
</template>
