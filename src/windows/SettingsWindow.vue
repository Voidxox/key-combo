<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
  Check,
  Copy,
  Download,
  Eye,
  Keyboard,
  Music2,
  Plus,
  Radio,
  RefreshCw,
  Shield,
  Sparkles,
  Upload,
  Volume2,
  X,
} from "lucide-vue-next";
import AgentBrandIcon from "../components/AgentBrandIcon.vue";
import {
  formatSignalSourceName,
  formatSignalStateText,
  getPlatformBrand,
  signalLedColor,
  type AgentSignalsPayload,
  type AgentToolHookStatus,
  type SignalStatusPayload,
} from "../utils/agentSignal";
import type { SoundMode } from "../audio/synthEngine";
import {
  applyScenePreset,
  exportBackupJson,
  FLOW_GOAL_OPTIONS,
  importBackupJson,
  readSharedPrefs,
  SCENE_PRESETS,
  writeSharedPrefs,
  type ClickThroughOpacity,
  type ComboToleranceId,
  type PrefsChangedPayload,
  type RestRemindMins,
  type ScenePresetId,
  type SharedPrefs,
} from "../utils/prefsBridge";

type NavSection = "modes" | "signal" | "audio" | "display" | "lyrics" | "data";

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

const SOUND_CHOICES: { id: SoundMode; label: string; desc: string }[] = [
  { id: "thock", label: "麻将轴", desc: "LEOBOG Hi75" },
  { id: "topre", label: "静电容", desc: "Topre PBT" },
  { id: "panda", label: "圣熊猫", desc: "Holy Panda" },
  { id: "creamy", label: "奶油轴", desc: "Creamy" },
  { id: "zen", label: "木鱼", desc: "ZEN" },
  { id: "synth", label: "爵士", desc: "Lo-Fi 和弦" },
  { id: "mute", label: "静音", desc: "仅记录节律" },
];

const COMBO_TOLERANCE_CHOICES: { id: ComboToleranceId; label: string }[] = [
  { id: "tight", label: "紧凑 2.0s" },
  { id: "standard", label: "标准 2.4s" },
  { id: "think", label: "沉思 4.5s" },
];
const OPACITY_CHOICES: ClickThroughOpacity[] = [30, 50, 72];
const REST_REMIND_CHOICES: RestRemindMins[] = [30, 45, 60, 0];

const NAV_ITEMS: { id: NavSection; label: string }[] = [
  { id: "modes", label: "场景预设" },
  { id: "signal", label: "Agent 信号灯" },
  { id: "audio", label: "声学智能" },
  { id: "display", label: "形态与避让" },
  { id: "lyrics", label: "歌词与热键" },
  { id: "data", label: "白名单与数据" },
];

const activeNav = ref<NavSection>("modes");
const prefs = ref<SharedPrefs>(readSharedPrefs());
const systemPrefersLight = ref(false);
const codeOnly = ref(false);
const autostart = ref(false);
const proximityDodge = ref(true);
const meetingAutoMute = ref(true);
const meetingAutoHide = ref(false);
const micMuted = ref(false);
const hotkeyMode = ref<InteractionStatusPayload["hotkeyMode"]>("ctrl_alt");
const recentProcesses = ref<string[]>([]);
const customIdes = ref<string[]>([]);
const newProcessInput = ref("");
const toastText = ref<string | null>(null);
const backupInputRef = ref<HTMLInputElement | null>(null);
const signalStatus = ref<SignalStatusPayload | null>(null);
const signalBusyToolId = ref<string | null>(null);
const testSignalPlatform = ref<"codex" | "agy" | "t3code">("codex");

let toastTimer: number | null = null;
let themeMq: MediaQueryList | null = null;
let themeMqListener: ((ev: MediaQueryListEvent) => void) | null = null;
const unlisteners: UnlistenFn[] = [];

const isLight = computed(() =>
  prefs.value.theme === "auto" ? systemPrefersLight.value : prefs.value.theme === "field"
);

const accentHex = computed(() => (isLight.value ? "#ff5500" : "#34d399"));
const accentInk = computed(() => (isLight.value ? "#ffffff" : "#0b0d12"));

function showToast(text: string) {
  toastText.value = text;
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => {
    toastText.value = null;
  }, 2200);
}

function patchPrefs(patch: Partial<SharedPrefs>, toast?: string) {
  prefs.value = { ...prefs.value, ...patch };
  writeSharedPrefs(patch, true, "settings");
  if (toast) showToast(toast);
}

async function handleApplyPreset(id: ScenePresetId) {
  await applyScenePreset(id, "settings");
  prefs.value = readSharedPrefs();
  await refreshBackendStatus();
  const item = SCENE_PRESETS.find((p) => p.id === id);
  showToast(`已切换至「${item?.title ?? id}」场景`);
}

async function refreshBackendStatus() {
  try {
    const st = await invoke<InteractionStatusPayload>("get_interaction_status");
    codeOnly.value = st.codeOnly;
    autostart.value = st.autostart;
    hotkeyMode.value = st.hotkeyMode;
    if (typeof st.proximityDodge === "boolean") {
      proximityDodge.value = st.proximityDodge;
    }
    if (typeof st.meetingAutoMute === "boolean") {
      meetingAutoMute.value = st.meetingAutoMute;
    }
    if (typeof st.meetingAutoHide === "boolean") {
      meetingAutoHide.value = st.meetingAutoHide;
    }
    micMuted.value = Boolean(st.micMuted);
  } catch {
    // ignore
  }
  await refreshProcesses();
  await refreshSignalStatus();
}

async function refreshSignalStatus() {
  try {
    signalStatus.value = await invoke<SignalStatusPayload>("get_signal_status");
  } catch {
    // ignore
  }
}

async function toggleAgentHook(tool: AgentToolHookStatus) {
  if (signalBusyToolId.value) return;
  signalBusyToolId.value = tool.id;
  try {
    const shouldInstall = !tool.installed || tool.needsSync;
    const cmd = shouldInstall ? "install_agent_hook" : "uninstall_agent_hook";
    signalStatus.value = await invoke<SignalStatusPayload>(cmd, { toolId: tool.id });
    showToast(
      shouldInstall
        ? `已接入 ${tool.name} 信号灯 Hook`
        : `已断开 ${tool.name} 信号灯 Hook`
    );
  } catch (err) {
    showToast(typeof err === "string" ? err : `操作 ${tool.name} 失败`);
  } finally {
    signalBusyToolId.value = null;
  }
}

async function triggerTestSignal(state: "working" | "attention" | "done" | "error") {
  try {
    const labelMap: Record<typeof state, string> = {
      working: "正在思考与执行工具...",
      attention: "等待你的确认或输入",
      done: "本回合任务已完成",
      error: "构建或命令执行报错",
    };
    const source = testSignalPlatform.value;
    await invoke("emit_test_signal", {
      source,
      state,
      label: labelMap[state],
    });
    showToast(`已触发 ${formatSignalSourceName(source)} · ${formatSignalStateText(state)}`);
  } catch {
    showToast("发送测试信号失败");
  }
}

async function triggerMultiPlatformPreview() {
  try {
    await invoke("emit_test_signal", {
      source: "codex",
      session: "key-combo",
      state: "working",
      label: "key-combo · 编辑代码",
    });
    await invoke("emit_test_signal", {
      source: "agy",
      session: "csp-ui",
      state: "done",
      label: "csp-ui · 单测全部通过",
    });
    await invoke("emit_test_signal", {
      source: "t3code",
      session: "key-combo",
      state: "attention",
      label: "key-combo · 等待审批命令",
    });
    await invoke("emit_test_signal", {
      source: "t3code",
      session: "rjy-web",
      state: "working",
      label: "rjy-web · 执行命令",
    });
    showToast("已点亮多平台 & 同源多会话并发态");
  } catch {
    showToast("发送并发预览失败");
  }
}

async function clearAllSignals() {
  try {
    await invoke("emit_test_signal", { source: "all", state: "clear", label: null });
    showToast("已清空全部信号灯");
  } catch {
    // ignore
  }
}

async function copyWebhookSnippet() {
  const port = signalStatus.value?.port || 19847;
  const snippet = `curl.exe -s -m 1 -X POST "http://127.0.0.1:${port}/signal?source=build&state=done&label=BuildOK"`;
  try {
    await navigator.clipboard.writeText(snippet);
    showToast("已复制本地 Webhook 命令");
  } catch {
    showToast("复制失败，请手动复制");
  }
}

async function refreshProcesses() {
  try {
    const [recent, custom] = await Promise.all([
      invoke<string[]>("get_recent_processes"),
      invoke<string[]>("get_custom_ide_processes"),
    ]);
    recentProcesses.value = recent;
    customIdes.value = custom;
  } catch {
    // ignore
  }
}

async function toggleCodeOnly() {
  const next = !codeOnly.value;
  codeOnly.value = next;
  await invoke("set_code_only", { enabled: next }).catch(() => undefined);
  showToast(next ? "已开启仅 IDE / 终端生效" : "已恢复全应用生效");
}

async function toggleAutostart() {
  const actual = await invoke<boolean>("set_autostart", { enabled: !autostart.value }).catch(
    () => autostart.value
  );
  autostart.value = actual;
  showToast(actual ? "已开启开机自启" : "已关闭开机自启");
}

async function toggleProximityDodge() {
  const next = !proximityDodge.value;
  proximityDodge.value = next;
  await invoke("set_proximity_dodge", { enabled: next }).catch(() => undefined);
  showToast(next ? "穿透态光标靠近自动避让已开启" : "光标靠近避让已关闭");
}

async function toggleMeetingAutoMute() {
  const next = !meetingAutoMute.value;
  meetingAutoMute.value = next;
  await invoke("set_meeting_privacy", {
    autoMute: next,
    autoHide: meetingAutoHide.value,
  }).catch(() => undefined);
  showToast(next ? "通话/开麦自动静默已开启" : "通话/开麦自动静默已关闭");
}

async function toggleMeetingAutoHide() {
  const next = !meetingAutoHide.value;
  meetingAutoHide.value = next;
  await invoke("set_meeting_privacy", {
    autoMute: meetingAutoMute.value,
    autoHide: next,
  }).catch(() => undefined);
  showToast(next ? "通话/开麦时同步隐身已开启" : "通话/开麦时同步隐身已关闭");
}

function onSettingsKeydown(ev: KeyboardEvent) {
  if (ev.key === "Escape") {
    const tag = (ev.target as HTMLElement | null)?.tagName;
    if (tag === "INPUT" || tag === "TEXTAREA") return;
    ev.preventDefault();
    void invoke("close_settings_window").catch(() => undefined);
  }
}

watch(isLight, (light) => {
  void invoke("sync_settings_window_theme", { dark: !light }).catch(() => undefined);
});

async function updateHotkeyMode(mode: InteractionStatusPayload["hotkeyMode"]) {
  hotkeyMode.value = mode;
  await invoke("set_hotkey_mode", { mode }).catch(() => undefined);
  showToast("全局快捷键方案已更新");
}

async function toggleCustomIdeProcess(procName: string) {
  const lower = procName.trim().toLowerCase();
  if (!lower) return;
  const exists = customIdes.value.includes(lower);
  const next = exists
    ? customIdes.value.filter((p) => p !== lower)
    : [...customIdes.value, lower];
  try {
    customIdes.value = await invoke<string[]>("set_custom_ide_processes", { processes: next });
    showToast(exists ? `已移出白名单：${lower}` : `已加入编程白名单：${lower}`);
  } catch {
    showToast("更新白名单失败");
  }
}

async function addManualProcess() {
  let raw = newProcessInput.value.trim().toLowerCase();
  if (!raw) return;
  if (!raw.endsWith(".exe")) raw = `${raw}.exe`;
  newProcessInput.value = "";
  if (!customIdes.value.includes(raw)) {
    await toggleCustomIdeProcess(raw);
  }
}

async function handleExportBackup() {
  try {
    const json = await exportBackupJson();
    const blob = new Blob([json], { type: "application/json;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    const stamp = new Date().toISOString().slice(0, 10);
    a.href = url;
    a.download = `keycombo-backup-${stamp}.json`;
    a.click();
    URL.revokeObjectURL(url);
    showToast("备份文件已导出");
  } catch {
    showToast("导出失败");
  }
}

function triggerImportBackup() {
  backupInputRef.value?.click();
}

async function onBackupFilePicked(ev: Event) {
  const input = ev.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  try {
    const text = await file.text();
    const { restoredKeys } = await importBackupJson(text);
    prefs.value = readSharedPrefs();
    await refreshBackendStatus();
    showToast(`已恢复 ${restoredKeys} 项配置与历史记录`);
  } catch (err) {
    showToast(err instanceof Error ? err.message : "备份文件解析失败");
  }
}

onMounted(async () => {
  themeMq = window.matchMedia("(prefers-color-scheme: light)");
  systemPrefersLight.value = themeMq.matches;
  themeMqListener = (ev) => {
    systemPrefersLight.value = ev.matches;
  };
  themeMq.addEventListener("change", themeMqListener);
  window.addEventListener("keydown", onSettingsKeydown);

  await nextTick();
  await invoke("sync_settings_window_theme", { dark: !isLight.value }).catch(() => undefined);
  requestAnimationFrame(() => {
    void invoke("show_settings_window_ready").catch(() => undefined);
  });

  await refreshBackendStatus();

  unlisteners.push(
    await listen<PrefsChangedPayload>("prefs-changed", (ev) => {
      if (ev.payload?.sender === "settings") return;
      prefs.value = readSharedPrefs();
    })
  );
  unlisteners.push(
    await listen<InteractionStatusPayload>("interaction-status", (ev) => {
      codeOnly.value = ev.payload.codeOnly;
      autostart.value = ev.payload.autostart;
      hotkeyMode.value = ev.payload.hotkeyMode;
      if (typeof ev.payload.proximityDodge === "boolean") {
        proximityDodge.value = ev.payload.proximityDodge;
      }
      if (typeof ev.payload.meetingAutoMute === "boolean") {
        meetingAutoMute.value = ev.payload.meetingAutoMute;
      }
      if (typeof ev.payload.meetingAutoHide === "boolean") {
        meetingAutoHide.value = ev.payload.meetingAutoHide;
      }
      micMuted.value = Boolean(ev.payload.micMuted);
    })
  );
  unlisteners.push(
    await listen<AgentSignalsPayload>("agent-signals-updated", (ev) => {
      if (signalStatus.value && Array.isArray(ev.payload?.channels)) {
        signalStatus.value = {
          ...signalStatus.value,
          channels: ev.payload.channels,
        };
      }
    })
  );
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", onSettingsKeydown);
  if (toastTimer !== null) window.clearTimeout(toastTimer);
  if (themeMq && themeMqListener) {
    themeMq.removeEventListener("change", themeMqListener);
  }
  for (const fn of unlisteners) fn();
});
</script>

<template>
  <div
    class="flex h-screen w-screen overflow-hidden text-[12.5px] select-none"
    :class="isLight ? 'bg-[#f4f2ec] text-zinc-900' : 'bg-[#101218] text-zinc-100'"
  >
    <!-- 左侧极简导航栏 -->
    <aside
      class="flex w-[148px] shrink-0 flex-col border-r p-3"
      :class="isLight ? 'border-black/[0.08] bg-[#ebe8e0]' : 'border-white/[0.07] bg-[#141720]'"
    >
      <div class="mb-4 px-2 pt-1">
        <div class="flex items-center gap-1.5">
          <span
            class="h-2 w-2 rounded-full"
            :style="{ backgroundColor: accentHex }"
          />
          <span class="font-tech text-[13px] font-bold tracking-tight">KeyCombo</span>
        </div>
        <p class="mt-0.5 text-[10.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
          桌面乐器偏好设置
        </p>
      </div>

      <nav class="flex flex-1 flex-col gap-1">
        <button
          v-for="item in NAV_ITEMS"
          :key="item.id"
          type="button"
          class="flex items-center gap-2 rounded-[9px] px-2.5 py-2 text-left text-[12px] font-medium transition-colors"
          :style="
            activeNav === item.id
              ? { backgroundColor: `${accentHex}22`, color: accentHex }
              : undefined
          "
          :class="
            activeNav === item.id
              ? ''
              : isLight
                ? 'text-zinc-600 hover:bg-black/[0.05] hover:text-zinc-900'
                : 'text-zinc-400 hover:bg-white/[0.05] hover:text-zinc-100'
          "
          @click="activeNav = item.id"
        >
          <Sparkles v-if="item.id === 'modes'" class="h-3.5 w-3.5 shrink-0" />
          <Radio v-else-if="item.id === 'signal'" class="h-3.5 w-3.5 shrink-0" />
          <Volume2 v-else-if="item.id === 'audio'" class="h-3.5 w-3.5 shrink-0" />
          <Eye v-else-if="item.id === 'display'" class="h-3.5 w-3.5 shrink-0" />
          <Music2 v-else-if="item.id === 'lyrics'" class="h-3.5 w-3.5 shrink-0" />
          <Shield v-else class="h-3.5 w-3.5 shrink-0" />
          <span>{{ item.label }}</span>
        </button>
      </nav>

      <div
        class="mt-2 rounded-[8px] border px-2.5 py-2 text-[10.5px] leading-relaxed"
        :class="
          isLight
            ? 'border-black/[0.07] bg-white/60 text-zinc-500'
            : 'border-white/[0.07] bg-white/[0.03] text-zinc-400'
        "
      >
        所有设置实时生效并同步至桌面挂件，关闭本窗即释放内存。
      </div>
    </aside>

    <!-- 右侧内容区（舒适留白、自由滚动） -->
    <main class="relative flex-1 overflow-y-auto px-5 py-4">
      <!-- 顶部轻量 Toast -->
      <div
        v-if="toastText"
        class="fixed top-3 right-5 z-50 flex items-center gap-1.5 rounded-full px-3 py-1 text-[11.5px] font-medium shadow-md"
        :style="{ backgroundColor: accentHex, color: accentInk }"
      >
        <Check class="h-3.5 w-3.5" />
        <span>{{ toastText }}</span>
      </div>

      <!-- 1. 场景预设 -->
      <section v-if="activeNav === 'modes'" class="space-y-4">
        <div>
          <h2 class="text-[15px] font-bold">一键场景预设</h2>
          <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            无需逐项开关，一键将形态、穿透避让、声学混音与缓冲节奏切换到最顺手的组合。
          </p>
        </div>

        <div class="space-y-2.5">
          <button
            v-for="preset in SCENE_PRESETS"
            :key="preset.id"
            type="button"
            class="group flex w-full flex-col rounded-[12px] border p-3.5 text-left transition-all"
            :class="
              isLight
                ? 'border-black/[0.08] bg-white/85 hover:border-black/20 hover:bg-white'
                : 'border-white/[0.08] bg-white/[0.035] hover:border-white/20 hover:bg-white/[0.06]'
            "
            @click="handleApplyPreset(preset.id)"
          >
            <div class="flex items-center justify-between">
              <span class="text-[13.5px] font-bold">{{ preset.title }}</span>
              <span
                class="rounded-full px-2.5 py-0.5 text-[11px] font-semibold"
                :style="{ backgroundColor: `${accentHex}20`, color: accentHex }"
              >
                应用
              </span>
            </div>
            <p class="mt-1 text-[11.5px]" :class="isLight ? 'text-zinc-600' : 'text-zinc-400'">
              {{ preset.subtitle }}
            </p>
            <div class="mt-2 flex flex-wrap gap-1.5">
              <span
                v-for="tag in preset.tags"
                :key="tag"
                class="rounded-[5px] px-1.5 py-0.5 text-[10.5px]"
                :class="isLight ? 'bg-black/[0.05] text-zinc-600' : 'bg-white/[0.07] text-zinc-300'"
              >
                {{ tag }}
              </span>
            </div>
          </button>
        </div>
      </section>

      <!-- 1.5 Agent 信号灯 -->
      <section v-else-if="activeNav === 'signal'" class="space-y-4">
        <div class="flex items-start justify-between gap-2">
          <div>
            <h2 class="text-[15px] font-bold">Agent 信号灯（余光感知）</h2>
            <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
              平时完全隐身；Codex / AGY / T3 Code 执行、等待确认或完成时，机身亮起微型通道 LED 并轻响提示，切回窗口自动消灯。
            </p>
          </div>
          <button
            type="button"
            class="flex shrink-0 items-center gap-1 rounded-[7px] border px-2 py-1 text-[11px] font-medium transition-colors"
            :class="isLight ? 'border-black/10 hover:bg-black/5' : 'border-white/10 hover:bg-white/10'"
            title="重新扫描本机 Agent 工具配置"
            @click="refreshSignalStatus"
          >
            <RefreshCw class="h-3 w-3" />
            刷新
          </button>
        </div>

        <!-- 总开关与提示音 -->
        <div
          class="space-y-3 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between gap-3">
            <div>
              <div class="font-medium">开启桌面信号灯</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                在标准台、灵动胶囊与空气浮层态展示活跃 Agent 状态灯与 4.5s 短提示
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.signalEnabled"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.signalEnabled ? { backgroundColor: accentHex } : undefined"
              :class="prefs.signalEnabled ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="
                patchPrefs(
                  { signalEnabled: !prefs.signalEnabled },
                  !prefs.signalEnabled ? '已开启 Agent 信号灯' : '已关闭 Agent 信号灯'
                )
              "
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.signalEnabled ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div
            class="flex items-center justify-between gap-3 border-t pt-3"
            :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
          >
            <div>
              <div class="font-medium">信号硬件提示音</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                等待确认=双短滴 · 完成=清润马林巴 · 报错=低沉双响（开会占麦时自动静默）
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.signalSound"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.signalSound ? { backgroundColor: accentHex } : undefined"
              :class="prefs.signalSound ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="
                patchPrefs(
                  { signalSound: !prefs.signalSound },
                  !prefs.signalSound ? '已开启信号提示音' : '已静音信号提示音'
                )
              "
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.signalSound ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>
        </div>

        <!-- 一键接入本机 Agent Hook -->
        <div
          class="space-y-2.5 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between">
            <div class="font-medium">一键接入本机 Agent（无损合并，绝不覆盖原有 Hook）</div>
            <span
              class="font-tech text-[10.5px]"
              :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
            >
              127.0.0.1:{{ signalStatus?.port || 19847 }}
            </span>
          </div>

          <div class="space-y-2">
            <div
              v-for="tool in signalStatus?.tools ?? []"
              :key="tool.id"
              class="flex items-center justify-between gap-3 rounded-[9px] border px-3 py-2.5"
              :class="
                isLight
                  ? 'border-black/[0.07] bg-black/[0.02]'
                  : 'border-white/[0.07] bg-white/[0.025]'
              "
            >
              <div class="flex min-w-0 flex-1 items-center gap-2.5">
                <div
                  class="flex h-[28px] w-[28px] shrink-0 items-center justify-center rounded-[7px] border"
                  :style="{
                    backgroundColor: isLight
                      ? getPlatformBrand(tool.id).brandSoftLight
                      : getPlatformBrand(tool.id).brandSoftDark,
                    borderColor: getPlatformBrand(tool.id).brandBorder,
                  }"
                >
                  <AgentBrandIcon :source="tool.id" :size="15" />
                </div>
                <div class="min-w-0 flex-1">
                  <div class="flex flex-wrap items-center gap-1.5">
                    <span class="text-[12.5px] font-semibold">{{ tool.name }}</span>
                    <span
                      class="rounded px-1.5 py-[1px] text-[10px] font-medium"
                      :class="
                        tool.installed && !tool.needsSync
                          ? 'bg-emerald-500/15 text-emerald-500'
                          : tool.needsSync
                            ? 'bg-amber-500/15 text-amber-500'
                            : tool.detected
                              ? isLight
                                ? 'bg-black/[0.06] text-zinc-600'
                                : 'bg-white/[0.08] text-zinc-300'
                              : 'bg-zinc-500/15 text-zinc-500'
                      "
                    >
                      {{
                        tool.installed && !tool.needsSync
                          ? "已接入"
                          : tool.needsSync
                            ? "需同步路径"
                            : tool.detected
                              ? "已检测到"
                              : "未检测到"
                      }}
                    </span>
                    <span
                      v-if="tool.targetCount > 1"
                      class="font-tech text-[10px]"
                      :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
                    >
                      {{ tool.targetCount }} 个实例
                    </span>
                  </div>
                  <div
                    class="mt-0.5 text-[11px] leading-snug"
                    :class="isLight ? 'text-zinc-500' : 'text-zinc-400'"
                  >
                    {{ tool.detail }}
                  </div>
                </div>
              </div>

              <button
                type="button"
                :disabled="!tool.detected || signalBusyToolId === tool.id"
                class="shrink-0 rounded-[7px] px-2.5 py-1.5 text-[11px] font-semibold transition-colors disabled:opacity-40"
                :style="
                  !tool.installed || tool.needsSync
                    ? { backgroundColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  tool.installed && !tool.needsSync
                    ? isLight
                      ? 'border border-black/12 text-zinc-700 hover:bg-black/5'
                      : 'border border-white/12 text-zinc-300 hover:bg-white/10'
                    : ''
                "
                @click="toggleAgentHook(tool)"
              >
                {{
                  signalBusyToolId === tool.id
                    ? "处理中..."
                    : tool.needsSync
                      ? "同步路径"
                      : tool.installed
                        ? "断开"
                        : "一键接入"
                }}
              </button>
            </div>
          </div>

          <p class="text-[10.5px] leading-relaxed" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            提示：Hook 仅发送状态码（working / attention / done），绝不读取对话或代码内容；KeyCombo 关闭时 Hook 自动 0 报错静默放行。Codex 首次加载新 Hook 时可能提示信任确认。
          </p>
        </div>

        <!-- 实时频道与一键试灯 -->
        <div
          class="space-y-2.5 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between gap-2">
            <div class="flex items-center gap-1.5">
              <span class="font-medium">一键试灯 & 试听</span>
              <div
                class="flex items-center rounded-[7px] p-[2px]"
                :class="isLight ? 'bg-black/[0.06]' : 'bg-white/[0.06]'"
              >
                <button
                  v-for="plat in [
                    { id: 'codex', label: 'Codex' },
                    { id: 'agy', label: 'AGY' },
                    { id: 't3code', label: 'T3' },
                  ] as const"
                  :key="plat.id"
                  type="button"
                  class="flex items-center gap-1 rounded-[5px] px-2 py-0.5 text-[10.5px] font-semibold transition-all"
                  :style="
                    testSignalPlatform === plat.id
                      ? {
                          color: getPlatformBrand(plat.id).brandHex,
                          backgroundColor: isLight
                            ? 'rgba(255,255,255,0.95)'
                            : 'rgba(255,255,255,0.12)',
                        }
                      : undefined
                  "
                  :class="
                    testSignalPlatform === plat.id
                      ? 'shadow-2xs'
                      : isLight
                        ? 'text-zinc-500 hover:text-zinc-800'
                        : 'text-zinc-400 hover:text-zinc-200'
                  "
                  @click="testSignalPlatform = plat.id"
                >
                  <AgentBrandIcon :source="plat.id" :size="11" />
                  <span>{{ plat.label }}</span>
                </button>
              </div>
            </div>
            <button
              v-if="(signalStatus?.channels?.length ?? 0) > 0"
              type="button"
              class="text-[11px] underline-offset-2 hover:underline"
              :style="{ color: accentHex }"
              @click="clearAllSignals"
            >
              清空灯光 ({{ signalStatus?.channels.length }})
            </button>
          </div>

          <div class="flex flex-wrap gap-1.5">
            <button
              v-for="demo in [
                { state: 'working', label: '执行中（旋转弧）' },
                { state: 'attention', label: '等待确认（琥珀脉冲）' },
                { state: 'done', label: '已完成（绿勾光环）' },
                { state: 'error', label: '报错（红闪）' },
              ] as const"
              :key="demo.state"
              type="button"
              class="flex items-center gap-1.5 rounded-[7px] border px-2.5 py-1.5 text-[11px] font-medium transition-colors"
              :class="isLight ? 'border-black/10 hover:bg-black/5' : 'border-white/10 hover:bg-white/10'"
              @click="triggerTestSignal(demo.state)"
            >
              <span
                class="h-2 w-2 rounded-full"
                :style="{
                  backgroundColor:
                    demo.state === 'working'
                      ? getPlatformBrand(testSignalPlatform).brandHex
                      : signalLedColor(demo.state),
                }"
              />
              <span>{{ demo.label }}</span>
            </button>
            <button
              type="button"
              class="flex items-center gap-1.5 rounded-[7px] px-2.5 py-1.5 text-[11px] font-semibold transition-colors"
              :style="{ backgroundColor: `${accentHex}20`, color: accentHex }"
              @click="triggerMultiPlatformPreview"
            >
              三平台并发预览
            </button>
          </div>

          <div
            v-if="(signalStatus?.channels?.length ?? 0) > 0"
            class="flex flex-wrap gap-1.5 border-t pt-2.5"
            :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'"
          >
            <span
              v-for="ch in signalStatus?.channels ?? []"
              :key="ch.id"
              class="font-tech flex items-center gap-1.5 rounded-full border px-2 py-0.5 text-[10.5px]"
              :class="isLight ? 'border-black/10 bg-white' : 'border-white/10 bg-white/[0.05]'"
            >
              <span
                class="h-1.5 w-1.5 rounded-full"
                :style="{ backgroundColor: signalLedColor(ch.state) }"
              />
              <span>{{ formatSignalSourceName(ch.source) }}</span>
              <span class="opacity-65">{{ ch.label || formatSignalStateText(ch.state) }}</span>
            </span>
          </div>

          <div
            class="flex items-center justify-between gap-2 border-t pt-2.5 text-[11px]"
            :class="isLight ? 'border-black/[0.06] text-zinc-500' : 'border-white/[0.06] text-zinc-400'"
          >
            <span class="font-tech truncate">
              自定义构建接入：POST http://127.0.0.1:{{ signalStatus?.port || 19847 }}/signal
            </span>
            <button
              type="button"
              class="flex shrink-0 items-center gap-1 rounded-[6px] border px-2 py-1 text-[10.5px] font-medium"
              :class="isLight ? 'border-black/10 text-zinc-700 hover:bg-black/5' : 'border-white/10 text-zinc-200 hover:bg-white/10'"
              @click="copyWebhookSnippet"
            >
              <Copy class="h-3 w-3" />
              复制 curl
            </button>
          </div>
        </div>
      </section>

      <!-- 2. 声学智能 -->
      <section v-else-if="activeNav === 'audio'" class="space-y-4">
        <div>
          <h2 class="text-[15px] font-bold">声学与隐形调音</h2>
          <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            把交互从眼睛还给耳朵：放歌自动让位、高速连敲自动护耳、停手思考底噪柔和浮起。
          </p>
        </div>

        <div
          class="rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="mb-2.5 text-[12px] font-semibold">默认机械轴与音色</div>
          <div class="grid grid-cols-4 gap-2">
            <button
              v-for="s in SOUND_CHOICES"
              :key="s.id"
              type="button"
              class="rounded-[9px] border px-2 py-2 text-left transition-colors"
              :style="
                prefs.sound === s.id
                  ? { backgroundColor: `${accentHex}20`, borderColor: accentHex, color: accentHex }
                  : undefined
              "
              :class="
                prefs.sound === s.id
                  ? ''
                  : isLight
                    ? 'border-black/[0.08] bg-black/[0.02] hover:bg-black/[0.05]'
                    : 'border-white/[0.08] bg-white/[0.02] hover:bg-white/[0.06]'
              "
              @click="patchPrefs({ sound: s.id }, `音色已切换：${s.label}`)"
            >
              <div class="text-[12px] font-semibold">{{ s.label }}</div>
              <div class="mt-0.5 truncate text-[10px] opacity-70">{{ s.desc }}</div>
            </button>
          </div>
        </div>

        <div
          class="divide-y rounded-[12px] border"
          :class="
            isLight
              ? 'divide-black/[0.06] border-black/[0.08] bg-white/85'
              : 'divide-white/[0.06] border-white/[0.08] bg-white/[0.035]'
          "
        >
          <div
            v-for="row in [
              {
                key: 'musicDucking',
                title: '音乐联动自动柔退（Ducking）',
                desc: '放歌时敲键音量自动柔和退让 -2.8dB，暂停后平滑恢复',
                val: prefs.musicDucking,
              },
              {
                key: 'fatigueGuard',
                title: '高速连敲听觉护耳柔化',
                desc: '持续超过 220 KPM 时轻压 6.2kHz 高频毛刺，长时间码字不累耳',
                val: prefs.fatigueGuard,
              },
              {
                key: 'breathingAmbience',
                title: '呼吸式氛围底噪',
                desc: '敲键时细雨/黑胶微退让位，停手思考 3.5 秒后缓缓浮起托住空白',
                val: prefs.breathingAmbience,
              },
              {
                key: 'antiClash',
                title: '放歌自动防串调',
                desc: '使用爵士和弦模式且背景放歌时，自动暂切为温润静电容避免和声打架',
                val: prefs.antiClash,
              },
              {
                key: 'keyUpSound',
                title: '松手回弹音（Upstroke）',
                desc: '模拟真实轴体松手顶壳回弹层次',
                val: prefs.keyUpSound,
              },
              {
                key: 'spatialSound',
                title: '7 分区左右空间声像',
                desc: '随键盘左右位置自然定位声场（零字符记录）',
                val: prefs.spatialSound,
              },
            ] as const"
            :key="row.key"
            class="flex items-center justify-between gap-3 px-3.5 py-2.5"
          >
            <div>
              <div class="text-[12.5px] font-medium">{{ row.title }}</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                {{ row.desc }}
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="row.val"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="row.val ? { backgroundColor: accentHex } : undefined"
              :class="row.val ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ [row.key]: !row.val })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="row.val ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>
        </div>
        <!-- 通话防打扰与锁屏守护 -->
        <div
          class="divide-y rounded-[12px] border"
          :class="
            isLight
              ? 'divide-black/[0.06] border-black/[0.08] bg-white/85'
              : 'divide-white/[0.06] border-white/[0.08] bg-white/[0.035]'
          "
        >
          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="flex items-center gap-2 text-[12.5px] font-medium">
                <span>开会 / 语音通话自动静默</span>
                <span
                  v-if="micMuted"
                  class="rounded-full bg-amber-500/15 px-1.5 py-0.5 text-[10px] font-semibold text-amber-500"
                >
                  当前已静默
                </span>
              </div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                检测到腾讯会议、飞书、Teams、Zoom 等应用占用麦克风时自动静音敲键与底噪，锁屏自动暂停专注磁带
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="meetingAutoMute"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="meetingAutoMute ? { backgroundColor: accentHex } : undefined"
              :class="meetingAutoMute ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="toggleMeetingAutoMute"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="meetingAutoMute ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="text-[12.5px] font-medium">通话 / 开麦时同步隐身挂件</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                共享屏幕或视频会议期间自动隐藏桌面歌词与浮窗，通话结束自动恢复
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="meetingAutoHide"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="meetingAutoHide ? { backgroundColor: accentHex } : undefined"
              :class="meetingAutoHide ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="toggleMeetingAutoHide"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="meetingAutoHide ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>
        </div>
      </section>

      <!-- 3. 形态与避让 -->
      <section v-else-if="activeNav === 'display'" class="space-y-4">
        <div>
          <h2 class="text-[15px] font-bold">外观形态与零遮挡避让</h2>
          <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            让桌面乐器真正融入环境，绝不遮挡 IDE 状态栏与终端最后一行。
          </p>
        </div>

        <div
          class="space-y-3 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between">
            <div>
              <div class="font-medium">机身材质主题</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                支持自动跟随 Windows 系统深浅外观
              </div>
            </div>
            <div class="flex gap-1 rounded-[8px] p-1" :class="isLight ? 'bg-black/[0.06]' : 'bg-black/40'">
              <button
                v-for="t in [
                  { id: 'auto', label: '跟随系统' },
                  { id: 'obsidian', label: '曜石黑' },
                  { id: 'field', label: '暖白陶' },
                ] as const"
                :key="t.id"
                type="button"
                class="rounded-[6px] px-2.5 py-1 text-[11.5px] font-medium transition-colors"
                :style="prefs.theme === t.id ? { backgroundColor: accentHex, color: accentInk } : undefined"
                @click="patchPrefs({ theme: t.id })"
              >
                {{ t.label }}
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">空气浮层态（Ghost Mode）</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                去除全部机箱底框与阴影，仅悬浮纯文字歌词或极细脉动线（双击可切回胶囊）
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.ghostMode"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.ghostMode ? { backgroundColor: accentHex } : undefined"
              :class="prefs.ghostMode ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="
                patchPrefs(
                  { ghostMode: !prefs.ghostMode, compact: prefs.ghostMode ? true : false },
                  !prefs.ghostMode ? '已切换至空气浮层态' : '已切回灵动胶囊'
                )
              "
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.ghostMode ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">穿透态光标靠近自动避让</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                锁定穿透后鼠标靠近挂件 18px 范围时自动淡至 12%，看清下方代码与按钮
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="proximityDodge"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="proximityDodge ? { backgroundColor: accentHex } : undefined"
              :class="proximityDodge ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="toggleProximityDodge"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="proximityDodge ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">穿透态基础透明度</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                开启“穿透半透”时挂件的常驻不透明度
              </div>
            </div>
            <div class="flex items-center gap-1.5">
              <button
                v-for="op in OPACITY_CHOICES"
                :key="op"
                type="button"
                class="font-tech rounded-[6px] border px-2 py-1 text-[11px] font-semibold"
                :style="
                  prefs.clickThroughDim && prefs.clickThroughOpacity === op
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  prefs.clickThroughDim && prefs.clickThroughOpacity === op
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="patchPrefs({ clickThroughDim: true, clickThroughOpacity: op })"
              >
                {{ op }}%
              </button>
              <button
                type="button"
                class="rounded-[6px] border px-2 py-1 text-[11px]"
                :style="
                  !prefs.clickThroughDim
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  !prefs.clickThroughDim
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="patchPrefs({ clickThroughDim: false })"
              >
                100%
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">空闲 15 秒自动淡隐</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                无敲键且未放歌时柔和降至 45%
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.autoDim"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.autoDim ? { backgroundColor: accentHex } : undefined"
              :class="prefs.autoDim ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ autoDim: !prefs.autoDim })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.autoDim ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>
        </div>

        <div
          class="space-y-3 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between">
            <div>
              <div class="font-medium">连击思考缓冲（断档窗口）</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                写复杂逻辑或文档时推荐“沉思 4.5s”，停顿构思不易断连击
              </div>
            </div>
            <div class="flex gap-1">
              <button
                v-for="opt in COMBO_TOLERANCE_CHOICES"
                :key="opt.id"
                type="button"
                class="rounded-[6px] border px-2 py-1 text-[11px] font-medium"
                :style="
                  prefs.comboTolerance === opt.id
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  prefs.comboTolerance === opt.id
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="patchPrefs({ comboTolerance: opt.id })"
              >
                {{ opt.label }}
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">每日心流目标</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                达到目标后在主挂件内轻提示庆祝
              </div>
            </div>
            <div class="flex gap-1">
              <button
                v-for="mins in FLOW_GOAL_OPTIONS"
                :key="mins"
                type="button"
                class="font-tech rounded-[6px] border px-2 py-1 text-[11px] font-semibold"
                :style="
                  prefs.flowGoalMins === mins
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  prefs.flowGoalMins === mins
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="patchPrefs({ flowGoalMins: mins })"
              >
                {{ mins }}m
              </button>
            </div>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">连续专注久坐提醒</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                单次连续心流达标时温柔提醒起身歇息
              </div>
            </div>
            <div class="flex gap-1">
              <button
                v-for="r in REST_REMIND_CHOICES"
                :key="r"
                type="button"
                class="font-tech rounded-[6px] border px-2 py-1 text-[11px] font-semibold"
                :style="
                  prefs.restRemindMins === r
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  prefs.restRemindMins === r
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="patchPrefs({ restRemindMins: r })"
              >
                {{ r === 0 ? "关闭" : `${r}m` }}
              </button>
            </div>
          </div>
        </div>
      </section>

      <!-- 4. 歌词与热键 -->
      <section v-else-if="activeNav === 'lyrics'" class="space-y-4">
        <div>
          <h2 class="text-[15px] font-bold">歌词体验与全局热键</h2>
          <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            平衡隐私边界与听歌顺手度，兼容 JetBrains / VS Code 快捷键防冲突。
          </p>
        </div>

        <div
          class="divide-y rounded-[12px] border"
          :class="
            isLight
              ? 'divide-black/[0.06] border-black/[0.08] bg-white/85'
              : 'divide-white/[0.06] border-white/[0.08] bg-white/[0.035]'
          "
        >
          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="font-medium">桌面动态歌词</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                在胶囊、节律台与空气浮层上实时同步滚动歌词
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.showLyrics"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.showLyrics ? { backgroundColor: accentHex } : undefined"
              :class="prefs.showLyrics ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ showLyrics: !prefs.showLyrics })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.showLyrics ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="font-medium">允许浏览器媒体自动查词</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                开启后 B 站 / YouTube Music / 网页版云音乐将自动匹配歌词（仅用曲目标题查询，默认关闭）
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.allowBrowserLyrics"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.allowBrowserLyrics ? { backgroundColor: accentHex } : undefined"
              :class="prefs.allowBrowserLyrics ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ allowBrowserLyrics: !prefs.allowBrowserLyrics })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.allowBrowserLyrics ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="font-medium">繁体歌词自动转简体</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                关闭后保留粤语/港台原版繁体歌词（切歌或刷新歌词后生效）
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.simplifyTraditionalLyrics"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.simplifyTraditionalLyrics ? { backgroundColor: accentHex } : undefined"
              :class="prefs.simplifyTraditionalLyrics ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ simplifyTraditionalLyrics: !prefs.simplifyTraditionalLyrics })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.simplifyTraditionalLyrics ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div class="font-medium">专辑封面动态取色</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                提取当前封面双主色驱动机身氛围光与频谱主色调
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="prefs.dynamicColor"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="prefs.dynamicColor ? { backgroundColor: accentHex } : undefined"
              :class="prefs.dynamicColor ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="patchPrefs({ dynamicColor: !prefs.dynamicColor })"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="prefs.dynamicColor ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="flex items-center justify-between gap-3 px-3.5 py-3">
            <div>
              <div class="font-medium">全局快捷键方案</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                L 锁穿透 · M 静音 · P 折叠胶囊（JetBrains 用户可选三修饰键防格式化冲突）
              </div>
            </div>
            <div class="flex gap-1">
              <button
                v-for="m in [
                  { id: 'ctrl_alt', label: 'Ctrl+Alt' },
                  { id: 'ctrl_shift_alt', label: 'Ctrl+Shift+Alt' },
                  { id: 'off', label: '关闭' },
                ] as const"
                :key="m.id"
                type="button"
                class="font-tech rounded-[6px] border px-2 py-1 text-[11px] font-medium"
                :style="
                  hotkeyMode === m.id
                    ? { backgroundColor: accentHex, borderColor: accentHex, color: accentInk }
                    : undefined
                "
                :class="
                  hotkeyMode === m.id
                    ? ''
                    : isLight
                      ? 'border-black/10 text-zinc-600'
                      : 'border-white/10 text-zinc-300'
                "
                @click="updateHotkeyMode(m.id)"
              >
                {{ m.label }}
              </button>
            </div>
          </div>
        </div>
      </section>

      <!-- 5. 白名单与数据 -->
      <section v-else class="space-y-4">
        <div>
          <h2 class="text-[15px] font-bold">编程白名单、备份与速查</h2>
          <p class="mt-0.5 text-[11.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
            0ms 事件驱动前台识别，可扩展任意开发工具；支持完整 JSON 导出迁机。
          </p>
        </div>

        <div
          class="space-y-3 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="flex items-center justify-between">
            <div>
              <div class="font-medium">仅在编程 IDE / 终端内生效</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                已内置 40+ 常见编辑器与终端，下方可一键扩展其他工具
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="codeOnly"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="codeOnly ? { backgroundColor: accentHex } : undefined"
              :class="codeOnly ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="toggleCodeOnly"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="codeOnly ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>

          <div class="border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div class="mb-2 flex items-center justify-between">
              <span class="text-[11.5px] font-semibold">自定义编程白名单（.exe）</span>
              <button
                type="button"
                class="flex items-center gap-1 rounded px-1.5 py-0.5 text-[11px]"
                :class="isLight ? 'text-zinc-500 hover:bg-black/5' : 'text-zinc-400 hover:bg-white/5'"
                @click="refreshProcesses"
              >
                <RefreshCw class="h-3 w-3" />
                刷新最近应用
              </button>
            </div>

            <div v-if="customIdes.length > 0" class="mb-2 flex flex-wrap gap-1.5">
              <span
                v-for="proc in customIdes"
                :key="proc"
                class="font-tech inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium"
                :style="{ backgroundColor: `${accentHex}22`, color: accentHex }"
              >
                {{ proc }}
                <button type="button" class="opacity-75 hover:opacity-100" @click="toggleCustomIdeProcess(proc)">
                  <X class="h-3 w-3" />
                </button>
              </span>
            </div>

            <div class="flex gap-1.5">
              <input
                v-model="newProcessInput"
                type="text"
                placeholder="输入进程名如 unity.exe / deveco.exe"
                class="font-tech flex-1 rounded-[7px] border px-2.5 py-1.5 text-[11.5px] outline-none"
                :class="
                  isLight
                    ? 'border-black/12 bg-white text-zinc-900 placeholder:text-zinc-400'
                    : 'border-white/12 bg-black/30 text-zinc-100 placeholder:text-zinc-500'
                "
                @keydown.enter.prevent="addManualProcess"
              />
              <button
                type="button"
                class="flex items-center gap-1 rounded-[7px] px-3 py-1.5 text-[11.5px] font-semibold"
                :style="{ backgroundColor: accentHex, color: accentInk }"
                @click="addManualProcess"
              >
                <Plus class="h-3.5 w-3.5" />
                添加
              </button>
            </div>

            <div v-if="recentProcesses.length > 0" class="mt-2.5">
              <div class="mb-1 text-[10.5px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                最近切换过的应用（点击一键加入白名单，仅记录可执行文件名）：
              </div>
              <div class="flex flex-wrap gap-1.5">
                <button
                  v-for="proc in recentProcesses"
                  :key="proc"
                  type="button"
                  class="font-tech rounded-[6px] border px-2 py-0.5 text-[11px] transition-colors"
                  :style="
                    customIdes.includes(proc)
                      ? { borderColor: accentHex, color: accentHex, backgroundColor: `${accentHex}18` }
                      : undefined
                  "
                  :class="
                    customIdes.includes(proc)
                      ? ''
                      : isLight
                        ? 'border-black/10 text-zinc-600 hover:bg-black/5'
                        : 'border-white/10 text-zinc-300 hover:bg-white/10'
                  "
                  @click="toggleCustomIdeProcess(proc)"
                >
                  {{ customIdes.includes(proc) ? "✓ " : "+ " }}{{ proc }}
                </button>
              </div>
            </div>
          </div>

          <div class="flex items-center justify-between border-t pt-3" :class="isLight ? 'border-black/[0.06]' : 'border-white/[0.06]'">
            <div>
              <div class="font-medium">开机自动启动</div>
              <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
                随 Windows 登录静默就绪
              </div>
            </div>
            <button
              type="button"
              role="switch"
              :aria-checked="autostart"
              class="relative h-[20px] w-[36px] shrink-0 rounded-full transition-colors"
              :style="autostart ? { backgroundColor: accentHex } : undefined"
              :class="autostart ? '' : isLight ? 'bg-zinc-300' : 'bg-zinc-700'"
              @click="toggleAutostart"
            >
              <span
                class="absolute top-[2px] left-[2px] h-[16px] w-[16px] rounded-full bg-white shadow-xs transition-transform"
                :class="autostart ? 'translate-x-[16px]' : 'translate-x-0'"
              />
            </button>
          </div>
        </div>

        <!-- 数据备份导入导出 -->
        <div
          class="flex items-center justify-between gap-3 rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div>
            <div class="font-medium">配置与历史统计备份（JSON）</div>
            <div class="text-[11px]" :class="isLight ? 'text-zinc-500' : 'text-zinc-400'">
              包含全部偏好、自定义白名单、歌词时间轴偏移与每日心流记录
            </div>
          </div>
          <div class="flex shrink-0 gap-2">
            <button
              type="button"
              class="flex items-center gap-1 rounded-[7px] border px-2.5 py-1.5 text-[11.5px] font-medium"
              :class="isLight ? 'border-black/12 hover:bg-black/5' : 'border-white/12 hover:bg-white/10'"
              @click="handleExportBackup"
            >
              <Download class="h-3.5 w-3.5" />
              导出
            </button>
            <button
              type="button"
              class="flex items-center gap-1 rounded-[7px] px-2.5 py-1.5 text-[11.5px] font-semibold"
              :style="{ backgroundColor: accentHex, color: accentInk }"
              @click="triggerImportBackup"
            >
              <Upload class="h-3.5 w-3.5" />
              导入
            </button>
            <input
              ref="backupInputRef"
              type="file"
              accept=".json,application/json"
              class="hidden"
              @change="onBackupFilePicked"
            />
          </div>
        </div>

        <!-- 交互手势速查 -->
        <div
          class="rounded-[12px] border p-3.5"
          :class="isLight ? 'border-black/[0.08] bg-white/85' : 'border-white/[0.08] bg-white/[0.035]'"
        >
          <div class="mb-2 flex items-center gap-1.5 text-[12px] font-semibold">
            <Keyboard class="h-3.5 w-3.5" :style="{ color: accentHex }" />
            <span>隐藏手势与快捷键速查</span>
          </div>
          <div class="grid grid-cols-2 gap-x-4 gap-y-1.5 text-[11px]">
            <div><b>右键音色按钮</b>：呼出全部轴体直选层</div>
            <div><b>中键 / Shift+点音色</b>：一键静音 / 恢复</div>
            <div><b>悬停 0.25s + 滚轮</b>：调节敲键音量（防误触）</div>
            <div><b>穿透态长按 Alt</b>：临时接管拖动挂件</div>
            <div><b>Shift + 点击关闭 ×</b>：彻底退出程序</div>
            <div><b>双击机身</b>：标准台 ↔ 灵动胶囊快速切换</div>
            <div><b>点击胶囊 5 柱 EQ</b>：一键切换歌词动效</div>
            <div><b>Shift + 歌词 ±0.1s</b>：调校当前播放器全局偏移</div>
          </div>
        </div>
      </section>
    </main>
  </div>
</template>
