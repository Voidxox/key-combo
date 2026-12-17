<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from "vue";
import type { KeyKind } from "../audio/synthEngine";

export type VizMode = "bars" | "mirror" | "wave";

const props = defineProps<{
  accentHex: string;
  active: boolean;
  light?: boolean;
  vizMode?: VizMode;
}>();

const canvasRef = ref<HTMLCanvasElement | null>(null);

const SAMPLES = 64;
const BANDS = 20;
const wave = new Float32Array(SAMPLES);
const targetBands = new Float32Array(BANDS);
const smoothBands = new Float32Array(BANDS);
const peakCaps = new Float32Array(BANDS);
const peakVel = new Float32Array(BANDS);
const peakHold = new Float32Array(BANDS);

let spectrumActive = false;
let targetImpulse = 0;
let velocity = 0;
let currentVal = 0;
let rafId = 0;
let frameCount = 0;
let waveShiftCount = 0;
let wavePhase = 0;
let springAccumulator = 0;
let lastDrawTs = 0;
let resizeObserver: ResizeObserver | null = null;
let cachedCtx: CanvasRenderingContext2D | null = null;
let cachedW = 0;
let cachedH = 0;
let cachedGradKey = "";
let cachedBarGrad: CanvasGradient | null = null;
let cachedMirrorGrad: CanvasGradient | null = null;

function syncCanvasMetrics() {
  const canvas = canvasRef.value;
  if (!canvas) return;
  cachedW = canvas.clientWidth;
  cachedH = canvas.clientHeight;
  if (!cachedCtx) {
    cachedCtx = canvas.getContext("2d");
  }
  const dpr = window.devicePixelRatio || 1;
  const bw = Math.round(cachedW * dpr);
  const bh = Math.round(cachedH * dpr);
  if (bw > 0 && bh > 0 && (canvas.width !== bw || canvas.height !== bh)) {
    canvas.width = bw;
    canvas.height = bh;
    cachedGradKey = "";
  }
}

interface Spark {
  x: number;
  y: number;
  vx: number;
  vy: number;
  life: number;
}
const sparks: Spark[] = [];

function scheduleFrame() {
  if (rafId !== 0 || document.hidden) return;
  rafId = requestAnimationFrame(draw);
}

function stopFrame() {
  if (rafId !== 0) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  lastDrawTs = 0;
}

function injectPulse(kind: KeyKind, milestone: boolean) {
  if (kind === "enter") {
    targetImpulse = 1.0;
    velocity += 0.55;
  } else if (kind === "space") {
    targetImpulse = 0.72;
    velocity += 0.35;
  } else if (kind === "backspace") {
    targetImpulse = -0.58;
    velocity -= 0.28;
  } else {
    targetImpulse = 0.58 + Math.random() * 0.32;
    velocity += 0.22;
  }

  if (milestone && canvasRef.value) {
    const w = canvasRef.value.clientWidth || 100;
    const h = canvasRef.value.clientHeight || 36;
    for (let i = 0; i < 10; i++) {
      sparks.push({
        x: w * 0.85,
        y: h * 0.5,
        vx: -(1.2 + Math.random() * 2.4),
        vy: (Math.random() - 0.5) * 2.4,
        life: 1.0,
      });
    }
  }

  scheduleFrame();
}

function setSpectrum(bands: number[], active: boolean) {
  spectrumActive = active;
  if (!active) {
    targetBands.fill(0);
  } else {
    for (let i = 0; i < BANDS; i++) {
      targetBands[i] = Math.min(1, Math.max(0, (bands[i] ?? 0) / 100));
    }
  }
  scheduleFrame();
}

defineExpose({ injectPulse, setSpectrum });

function draw(nowTs: number) {
  rafId = 0;
  if (document.hidden) return;

  // 高刷屏（120Hz/144Hz/165Hz）60fps 节能封顶：保持丝滑观感同时降低 60%+ GPU/Canvas 重绘功耗
  if (lastDrawTs > 0 && nowTs - lastDrawTs < 15.2) {
    scheduleFrame();
    return;
  }

  const canvas = canvasRef.value;
  if (!canvas) return;

  const dt = lastDrawTs > 0 ? Math.min(0.05, Math.max(0.001, (nowTs - lastDrawTs) / 1000)) : 1 / 60;
  lastDrawTs = nowTs;
  const dt60 = dt * 60;

  if (cachedW <= 0 || cachedH <= 0 || !cachedCtx) {
    syncCanvasMetrics();
  }
  const dpr = window.devicePixelRatio || 1;
  const w = cachedW;
  const h = cachedH;
  let needsNextFrame = false;

  if (w > 0 && h > 0) {
    const bw = Math.round(w * dpr);
    const bh = Math.round(h * dpr);
    if (canvas.width !== bw || canvas.height !== bh) {
      canvas.width = bw;
      canvas.height = bh;
      cachedGradKey = "";
    }

    springAccumulator += dt;
    let springSteps = 0;
    while (springAccumulator >= 1 / 60 && springSteps < 4) {
      const force = (targetImpulse - currentVal) * 0.34;
      velocity = (velocity + force) * 0.66;
      currentVal += velocity;
      targetImpulse *= 0.72;
      if (Math.abs(targetImpulse) < 0.001) targetImpulse = 0;
      if (Math.abs(velocity) < 0.001 && Math.abs(currentVal) < 0.001 && targetImpulse === 0) {
        velocity = 0;
        currentVal = 0;
      }
      frameCount++;
      waveShiftCount++;
      if (waveShiftCount % 2 === 0) {
        for (let i = 0; i < SAMPLES - 1; i++) wave[i] = wave[i + 1];
        wave[SAMPLES - 1] = currentVal;
      }
      springAccumulator -= 1 / 60;
      springSteps++;
    }
    if (springSteps === 4 && springAccumulator >= 1 / 60) springAccumulator = 0;
    wavePhase += dt * 8.4;

    let anyWaveEnergy = Math.abs(currentVal) > 0.002 || Math.abs(velocity) > 0.002;
    if (!anyWaveEnergy) {
      for (let i = 0; i < SAMPLES; i++) {
        if (Math.abs(wave[i]) > 0.003) {
          anyWaveEnergy = true;
          break;
        }
      }
    }

    let anyBandEnergy = false;
    let avgEnergy = 0;
    for (let i = 0; i < BANDS; i++) {
      const target = spectrumActive ? targetBands[i] : 0;
      const prev = smoothBands[i];
      const alpha = target > prev ? 1 - Math.exp(-dt * 32.7) : 1 - Math.exp(-dt * 10.5);
      smoothBands[i] = prev + (target - prev) * alpha;
      if (smoothBands[i] < 0.002 && !spectrumActive) smoothBands[i] = 0;
      if (smoothBands[i] >= peakCaps[i]) {
        peakCaps[i] = smoothBands[i];
        peakVel[i] = 0;
        peakHold[i] = 0.15;
      } else if (peakHold[i] > 0) {
        peakHold[i] = Math.max(0, peakHold[i] - dt);
      } else {
        peakVel[i] = Math.min(2.16, peakVel[i] + 5.04 * dt);
        peakCaps[i] = Math.max(0, peakCaps[i] - peakVel[i] * dt);
      }
      avgEnergy += smoothBands[i];
      if (smoothBands[i] > 0.015 || peakCaps[i] > 0.02) {
        anyBandEnergy = true;
      }
    }
    avgEnergy /= BANDS;

    const ctx = cachedCtx;
    if (ctx) {
      ctx.save();
      ctx.scale(dpr, dpr);
      ctx.clearRect(0, 0, w, h);

      const isLight = Boolean(props.light);
      const mode: VizMode = props.vizMode ?? "bars";
      const padX = 3;
      const innerW = Math.max(10, w - padX * 2);

      // 渐变对象仅在主色或画布高度变化时重建，消除 60fps 每帧新建 CanvasGradient
      const gradKey = `${props.accentHex}:${h}`;
      if (gradKey !== cachedGradKey) {
        cachedGradKey = gradKey;
        const bg = ctx.createLinearGradient(0, h - 3, 0, 3);
        bg.addColorStop(0, `${props.accentHex}44`);
        bg.addColorStop(0.55, `${props.accentHex}cc`);
        bg.addColorStop(1, props.accentHex);
        cachedBarGrad = bg;

        const midY = h * 0.5;
        const maxHalfH = h * 0.43;
        const mg = ctx.createLinearGradient(0, midY - maxHalfH, 0, midY + maxHalfH);
        mg.addColorStop(0, `${props.accentHex}66`);
        mg.addColorStop(0.5, props.accentHex);
        mg.addColorStop(1, `${props.accentHex}66`);
        cachedMirrorGrad = mg;
      }

      // 1. 音乐可视化层（3 种硬件形态：精密渐变柱状 / 镜像声学丝带 / 双层辉光示波）
      if (spectrumActive || anyBandEnergy) {
        if (mode === "bars") {
          const gap = 2;
          const barW = Math.max(2, (innerW - gap * (BANDS - 1)) / BANDS);
          const maxBarH = h - 6;
          const barGrad = cachedBarGrad ?? props.accentHex;

          for (let i = 0; i < BANDS; i++) {
            const val = smoothBands[i];
            const bh = Math.max(2, val * maxBarH);
            const bx = padX + i * (barW + gap);
            const by = h - 3 - bh;

            ctx.globalAlpha = 0.45 + val * 0.55;
            ctx.fillStyle = barGrad;
            ctx.beginPath();
            ctx.roundRect(bx, by, barW, bh, Math.min(2, barW / 2));
            ctx.fill();

            const capY = h - 3 - Math.max(2, peakCaps[i] * maxBarH) - 1.8;
            ctx.globalAlpha = peakCaps[i] > 0.04 ? 0.88 : 0.16;
            ctx.fillStyle = isLight ? "#18181b" : "#fafafa";
            ctx.beginPath();
            ctx.roundRect(bx, Math.max(2, capY), barW, 1.6, 0.8);
            ctx.fill();
          }
          ctx.globalAlpha = 1;
        } else if (mode === "mirror") {
          // 中心对称镜像声学丝带（OP-1 / Apple Music 磁带美学）
          const gap = 2.5;
          const barW = Math.max(2, (innerW - gap * (BANDS - 1)) / BANDS);
          const midY = h * 0.5;
          const maxHalfH = h * 0.43;

          ctx.strokeStyle = isLight ? "rgba(24,24,27,0.08)" : "rgba(255,255,255,0.08)";
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(padX, Math.round(midY) + 0.5);
          ctx.lineTo(w - padX, Math.round(midY) + 0.5);
          ctx.stroke();

          const mirrorGrad = cachedMirrorGrad ?? props.accentHex;

          for (let i = 0; i < BANDS; i++) {
            const mirrorIdx = Math.abs(i - (BANDS - 1) / 2) * 1.9;
            const bandIdx = Math.min(BANDS - 1, Math.floor(mirrorIdx));
            const val = smoothBands[bandIdx];
            const halfH = Math.max(1.5, val * maxHalfH);
            const bx = padX + i * (barW + gap);

            ctx.globalAlpha = 0.42 + val * 0.58;
            ctx.fillStyle = mirrorGrad;
            ctx.beginPath();
            ctx.roundRect(bx, midY - halfH, barW, halfH * 2, Math.min(2, barW / 2));
            ctx.fill();
          }
          ctx.globalAlpha = 1;
        } else {
          // 双层辉光复古示波器：底层柔光扩散 + 顶层利落主波
          const midY = h * 0.5;
          const phaseBase = wavePhase;
          const buildWavePath = () => {
            ctx.beginPath();
            for (let i = 0; i < SAMPLES; i++) {
              const t = i / (SAMPLES - 1);
              const x = padX + t * innerW;
              const bIdx = Math.min(BANDS - 1, Math.floor(t * BANDS));
              const env = Math.sin(t * Math.PI);
              const musicAmp =
                (smoothBands[bIdx] * 0.72 + avgEnergy * 0.28) *
                Math.sin(t * Math.PI * 6 + phaseBase) *
                env;
              const totalAmp = Math.max(-1, Math.min(1, musicAmp + wave[i] * 0.65));
              const y = midY - totalAmp * (h * 0.42);
              if (i === 0) ctx.moveTo(x, y);
              else ctx.lineTo(x, y);
            }
          };

          ctx.lineJoin = "round";
          ctx.lineCap = "round";
          ctx.globalAlpha = isLight ? 0.22 : 0.3;
          ctx.strokeStyle = props.accentHex;
          ctx.lineWidth = 4.2;
          buildWavePath();
          ctx.stroke();

          ctx.globalAlpha = 1;
          ctx.lineWidth = 1.75;
          buildWavePath();
          ctx.stroke();
        }
      }

      // 2. 敲键示波线层（无音乐时为主视觉；柱状/镜像放歌时仅在活跃敲键时叠显）
      const showWave =
        (!spectrumActive && !anyBandEnergy) ||
        (mode !== "wave" && (props.active || Math.abs(currentVal) > 0.04));

      if (showWave) {
        const midY = h * 0.55;

        if (!spectrumActive && !anyBandEnergy) {
          ctx.strokeStyle = isLight ? "rgba(24, 24, 27, 0.10)" : "rgba(255, 255, 255, 0.08)";
          ctx.lineWidth = 1;
          ctx.beginPath();
          ctx.moveTo(0, Math.round(midY) + 0.5);
          ctx.lineTo(w, Math.round(midY) + 0.5);
          ctx.stroke();

          ctx.fillStyle = isLight ? "rgba(24, 24, 27, 0.16)" : "rgba(255, 255, 255, 0.14)";
          for (let gx = 16; gx < w; gx += 20) {
            ctx.fillRect(gx, Math.round(midY) - 1, 1, 3);
          }
        }

        ctx.strokeStyle = props.active
          ? spectrumActive
            ? isLight
              ? "rgba(24, 24, 27, 0.82)"
              : "rgba(255, 255, 255, 0.90)"
            : props.accentHex
          : isLight
            ? "rgba(82, 82, 91, 0.42)"
            : "rgba(161, 161, 170, 0.42)";
        ctx.lineWidth = spectrumActive ? 1.35 : 1.75;
        ctx.lineJoin = "round";
        ctx.lineCap = "round";
        ctx.beginPath();
        for (let i = 0; i < SAMPLES; i++) {
          const x = (i / (SAMPLES - 1)) * (w - 6) + 3;
          const amp = Math.max(-1, Math.min(1, wave[i]));
          const y = midY - amp * (h * 0.38);
          if (i === 0) ctx.moveTo(x, y);
          else ctx.lineTo(x, y);
        }
        ctx.stroke();

        if (!spectrumActive && !anyBandEnergy) {
          const headX = w - 3;
          const headY = midY - Math.max(-1, Math.min(1, wave[SAMPLES - 1])) * (h * 0.38);
          if (props.active) {
            ctx.globalAlpha = isLight ? 0.25 : 0.34;
            ctx.fillStyle = props.accentHex;
            ctx.beginPath();
            ctx.arc(headX, headY, 5.2, 0, Math.PI * 2);
            ctx.fill();
            ctx.globalAlpha = 1;
          }
          ctx.fillStyle = props.active
            ? isLight
              ? props.accentHex
              : "#ffffff"
            : isLight
              ? "rgba(82, 82, 91, 0.55)"
              : "rgba(161, 161, 170, 0.55)";
          ctx.beginPath();
          ctx.arc(headX, headY, 2.2, 0, Math.PI * 2);
          ctx.fill();
        }
      }

      // 3. 里程碑极克制几何微火花
      for (let i = sparks.length - 1; i >= 0; i--) {
        const s = sparks[i];
        s.x += s.vx * dt60;
        s.y += s.vy * dt60;
        const drag = Math.pow(0.94, dt60);
        s.vx *= drag;
        s.vy *= drag;
        s.life -= dt * 2.4;
        if (s.life <= 0) {
          sparks.splice(i, 1);
          continue;
        }
        ctx.globalAlpha = s.life;
        ctx.fillStyle = props.accentHex;
        ctx.fillRect(s.x, s.y, 2, 2);
      }

      ctx.restore();
    }

    // 仅在存在活跃频谱、波形残余、连击态或火花时继续申请下一帧；彻底静止后 0% GPU/CPU 休眠
    needsNextFrame = spectrumActive || anyBandEnergy || anyWaveEnergy || sparks.length > 0;
  }

  if (needsNextFrame) {
    scheduleFrame();
  }
}

function onVisibilityChange() {
  if (document.hidden) {
    stopFrame();
  } else {
    scheduleFrame();
  }
}

watch(
  () => [props.accentHex, props.light, props.vizMode, props.active],
  () => {
    scheduleFrame();
  }
);

onMounted(() => {
  document.addEventListener("visibilitychange", onVisibilityChange);
  syncCanvasMetrics();
  if (canvasRef.value && typeof ResizeObserver !== "undefined") {
    resizeObserver = new ResizeObserver(() => {
      syncCanvasMetrics();
      scheduleFrame();
    });
    resizeObserver.observe(canvasRef.value);
  }
  scheduleFrame();
});

onBeforeUnmount(() => {
  stopFrame();
  document.removeEventListener("visibilitychange", onVisibilityChange);
  if (resizeObserver) {
    resizeObserver.disconnect();
    resizeObserver = null;
  }
  cachedCtx = null;
  cachedBarGrad = null;
  cachedMirrorGrad = null;
});
</script>

<template>
  <canvas ref="canvasRef" class="pointer-events-none block h-full w-full" />
</template>
