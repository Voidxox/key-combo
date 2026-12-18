import { invoke } from "@tauri-apps/api/core";
import type { SoundMode } from "../audio/synthEngine";
import type { VizMode } from "../components/PulseScope.vue";
import type { LyricQuoteStyle } from "./lyricQuoteCard";
import type { LyricMotionStyle, LyricSubMode } from "./lyricsClient";

export type ChassisTheme = "obsidian" | "field";
export type ThemePref = "auto" | ChassisTheme;
export type ScenePresetId = "deep_code" | "music_flow" | "silent_log";
export type ComboToleranceId = "tight" | "standard" | "think";
export type ClickThroughOpacity = 30 | 50 | 72;
export type RestRemindMins = 0 | 30 | 45 | 60;

export const COMBO_TOLERANCE_MS: Record<ComboToleranceId, number> = {
  tight: 2000,
  standard: 2400,
  think: 4500,
};

export const FLOW_GOAL_OPTIONS = [30, 60, 90, 120] as const;
export const TAPE_MIN_OPTIONS = [15, 25, 45, 60] as const;
export const SOUND_ORDER: SoundMode[] = [
  "thock",
  "topre",
  "panda",
  "creamy",
  "zen",
  "synth",
  "pack",
  "mute",
];
export const LYRIC_STYLE_ORDER: LyricMotionStyle[] = ["karaoke", "spring", "kinetic", "hardware"];

export interface SharedPrefs {
  theme: ThemePref;
  sound: SoundMode;
  vol: number;
  autoDim: boolean;
  flowGoalMins: number;
  ambienceVol: number;
  antiClash: boolean;
  showLyrics: boolean;
  lyricStyle: LyricMotionStyle;
  dynamicColor: boolean;
  vizMode: VizMode;
  tapeMins: number;
  compact: boolean;
  ghostMode: boolean;
  keyUpSound: boolean;
  spatialSound: boolean;
  musicDucking: boolean;
  fatigueGuard: boolean;
  breathingAmbience: boolean;
  clickThroughDim: boolean;
  clickThroughOpacity: ClickThroughOpacity;
  lyricSubMode: LyricSubMode;
  lyricQuoteStyle: LyricQuoteStyle;
  comboTolerance: ComboToleranceId;
  restRemindMins: RestRemindMins;
  allowBrowserLyrics: boolean;
  simplifyTraditionalLyrics: boolean;
  signalEnabled: boolean;
  signalSound: boolean;
}

export interface ScenePresetDef {
  id: ScenePresetId;
  title: string;
  subtitle: string;
  tags: string[];
}

export const SCENE_PRESETS: ScenePresetDef[] = [
  {
    id: "deep_code",
    title: "深度编码",
    subtitle: "仅 IDE/终端生效 · 穿透 + 光标靠近避让 · 沉思 4.5s 缓冲",
    tags: ["仅编码", "光标避让", "音乐柔退", "沉思缓冲"],
  },
  {
    id: "music_flow",
    title: "听歌伴写",
    subtitle: "灵动歌词胶囊 · 动态专辑取色 · 放歌自动柔退防串调",
    tags: ["歌词胶囊", "封面取色", "音乐柔退", "防串调"],
  },
  {
    id: "silent_log",
    title: "静默记录",
    subtitle: "空气浮层无框态 · 按键静音零打扰 · 后台记录心流与节律",
    tags: ["空气浮层", "完全静音", "仅记录心流"],
  },
];

function isSoundMode(val: string | null): val is SoundMode {
  return val !== null && (SOUND_ORDER as string[]).includes(val);
}

function isVizMode(val: string | null): val is VizMode {
  return val === "bars" || val === "mirror" || val === "wave";
}

function isLyricMotionStyle(val: string | null): val is LyricMotionStyle {
  return val !== null && (LYRIC_STYLE_ORDER as string[]).includes(val);
}

export function readSharedPrefs(): SharedPrefs {
  const prefs: SharedPrefs = {
    theme: "auto",
    sound: "thock",
    vol: 0.45,
    autoDim: true,
    flowGoalMins: 60,
    ambienceVol: 0.35,
    antiClash: true,
    showLyrics: true,
    lyricStyle: "karaoke",
    dynamicColor: true,
    vizMode: "bars",
    tapeMins: 25,
    compact: false,
    ghostMode: false,
    keyUpSound: true,
    spatialSound: true,
    musicDucking: true,
    fatigueGuard: true,
    breathingAmbience: true,
    clickThroughDim: true,
    clickThroughOpacity: 50,
    lyricSubMode: "trans",
    lyricQuoteStyle: "replay",
    comboTolerance: "standard",
    restRemindMins: 45,
    allowBrowserLyrics: false,
    simplifyTraditionalLyrics: true,
    signalEnabled: true,
    signalSound: true,
  };

  try {
    const t = localStorage.getItem("keycombo:theme");
    if (t === "auto" || t === "obsidian" || t === "field") prefs.theme = t;
    const s = localStorage.getItem("keycombo:sound");
    if (s === "tap") prefs.sound = "panda";
    else if (isSoundMode(s)) prefs.sound = s;
    const v = Number(localStorage.getItem("keycombo:volume"));
    if (Number.isFinite(v) && v >= 0 && v <= 1) prefs.vol = v;
    if (localStorage.getItem("keycombo:autoDim") === "0") prefs.autoDim = false;
    const g = Number(localStorage.getItem("keycombo:flowGoalMins"));
    if ((FLOW_GOAL_OPTIONS as readonly number[]).includes(g)) prefs.flowGoalMins = g;
    const av = Number(localStorage.getItem("keycombo:ambienceVol"));
    if (Number.isFinite(av) && av >= 0.05 && av <= 1) prefs.ambienceVol = av;
    if (localStorage.getItem("keycombo:antiClash") === "0") prefs.antiClash = false;
    if (localStorage.getItem("keycombo:showLyrics") === "0") prefs.showLyrics = false;
    const ls = localStorage.getItem("keycombo:lyricStyle");
    if (isLyricMotionStyle(ls)) prefs.lyricStyle = ls;
    if (localStorage.getItem("keycombo:dynamicColor") === "0") prefs.dynamicColor = false;
    const vm = localStorage.getItem("keycombo:vizMode");
    if (isVizMode(vm)) prefs.vizMode = vm;
    const tm = Number(localStorage.getItem("keycombo:tapeMins"));
    if ((TAPE_MIN_OPTIONS as readonly number[]).includes(tm)) prefs.tapeMins = tm;
    if (localStorage.getItem("keycombo:compact") === "1") prefs.compact = true;
    if (localStorage.getItem("keycombo:ghostMode") === "1") prefs.ghostMode = true;
    if (localStorage.getItem("keycombo:keyUpSound") === "0") prefs.keyUpSound = false;
    if (localStorage.getItem("keycombo:spatialSound") === "0") prefs.spatialSound = false;
    if (localStorage.getItem("keycombo:musicDucking") === "0") prefs.musicDucking = false;
    if (localStorage.getItem("keycombo:fatigueGuard") === "0") prefs.fatigueGuard = false;
    if (localStorage.getItem("keycombo:breathingAmbience") === "0") prefs.breathingAmbience = false;
    const ctd = localStorage.getItem("keycombo:clickThroughDim");
    if (ctd === "0") prefs.clickThroughDim = false;
    else if (ctd === "1") prefs.clickThroughDim = true;
    const cto = Number(localStorage.getItem("keycombo:clickThroughOpacity"));
    if (cto === 30 || cto === 50 || cto === 72) prefs.clickThroughOpacity = cto;
    const subMode = localStorage.getItem("keycombo:lyricSubMode");
    if (subMode === "trans" || subMode === "roma" || subMode === "off") prefs.lyricSubMode = subMode;
    const qs = localStorage.getItem("keycombo:lyricQuoteStyle");
    if (qs === "replay" || qs === "vinyl" || qs === "ticket") prefs.lyricQuoteStyle = qs;
    const ct = localStorage.getItem("keycombo:comboTolerance");
    if (ct === "tight" || ct === "standard" || ct === "think") prefs.comboTolerance = ct;
    const rr = Number(localStorage.getItem("keycombo:restRemindMins"));
    if (rr === 0 || rr === 30 || rr === 45 || rr === 60) prefs.restRemindMins = rr;
    if (localStorage.getItem("keycombo:allowBrowserLyrics") === "1") {
      prefs.allowBrowserLyrics = true;
    }
    if (localStorage.getItem("keycombo:simplifyTraditionalLyrics") === "0") {
      prefs.simplifyTraditionalLyrics = false;
    }
    if (localStorage.getItem("keycombo:signalEnabled") === "0") {
      prefs.signalEnabled = false;
    }
    if (localStorage.getItem("keycombo:signalSound") === "0") {
      prefs.signalSound = false;
    }
  } catch {
    // ignore storage errors
  }

  return prefs;
}

export interface PrefsChangedPayload {
  sender?: string;
  statsChanged?: boolean;
}

export function writeSharedPrefs(
  patch: Partial<SharedPrefs>,
  broadcast = true,
  sender: "main" | "settings" = "main",
  statsChanged = false
) {
  try {
    if (patch.theme !== undefined) localStorage.setItem("keycombo:theme", patch.theme);
    if (patch.sound !== undefined) localStorage.setItem("keycombo:sound", patch.sound);
    if (patch.vol !== undefined) localStorage.setItem("keycombo:volume", String(patch.vol));
    if (patch.autoDim !== undefined) localStorage.setItem("keycombo:autoDim", patch.autoDim ? "1" : "0");
    if (patch.flowGoalMins !== undefined) {
      localStorage.setItem("keycombo:flowGoalMins", String(patch.flowGoalMins));
    }
    if (patch.ambienceVol !== undefined) {
      localStorage.setItem("keycombo:ambienceVol", String(patch.ambienceVol));
    }
    if (patch.antiClash !== undefined) {
      localStorage.setItem("keycombo:antiClash", patch.antiClash ? "1" : "0");
    }
    if (patch.showLyrics !== undefined) {
      localStorage.setItem("keycombo:showLyrics", patch.showLyrics ? "1" : "0");
    }
    if (patch.lyricStyle !== undefined) localStorage.setItem("keycombo:lyricStyle", patch.lyricStyle);
    if (patch.dynamicColor !== undefined) {
      localStorage.setItem("keycombo:dynamicColor", patch.dynamicColor ? "1" : "0");
    }
    if (patch.vizMode !== undefined) localStorage.setItem("keycombo:vizMode", patch.vizMode);
    if (patch.tapeMins !== undefined) localStorage.setItem("keycombo:tapeMins", String(patch.tapeMins));
    if (patch.compact !== undefined) localStorage.setItem("keycombo:compact", patch.compact ? "1" : "0");
    if (patch.ghostMode !== undefined) {
      localStorage.setItem("keycombo:ghostMode", patch.ghostMode ? "1" : "0");
    }
    if (patch.keyUpSound !== undefined) {
      localStorage.setItem("keycombo:keyUpSound", patch.keyUpSound ? "1" : "0");
    }
    if (patch.spatialSound !== undefined) {
      localStorage.setItem("keycombo:spatialSound", patch.spatialSound ? "1" : "0");
    }
    if (patch.musicDucking !== undefined) {
      localStorage.setItem("keycombo:musicDucking", patch.musicDucking ? "1" : "0");
    }
    if (patch.fatigueGuard !== undefined) {
      localStorage.setItem("keycombo:fatigueGuard", patch.fatigueGuard ? "1" : "0");
    }
    if (patch.breathingAmbience !== undefined) {
      localStorage.setItem("keycombo:breathingAmbience", patch.breathingAmbience ? "1" : "0");
    }
    if (patch.clickThroughDim !== undefined) {
      localStorage.setItem("keycombo:clickThroughDim", patch.clickThroughDim ? "1" : "0");
    }
    if (patch.clickThroughOpacity !== undefined) {
      localStorage.setItem("keycombo:clickThroughOpacity", String(patch.clickThroughOpacity));
    }
    if (patch.lyricSubMode !== undefined) {
      localStorage.setItem("keycombo:lyricSubMode", patch.lyricSubMode);
    }
    if (patch.lyricQuoteStyle !== undefined) {
      localStorage.setItem("keycombo:lyricQuoteStyle", patch.lyricQuoteStyle);
    }
    if (patch.comboTolerance !== undefined) {
      localStorage.setItem("keycombo:comboTolerance", patch.comboTolerance);
    }
    if (patch.restRemindMins !== undefined) {
      localStorage.setItem("keycombo:restRemindMins", String(patch.restRemindMins));
    }
    if (patch.allowBrowserLyrics !== undefined) {
      localStorage.setItem("keycombo:allowBrowserLyrics", patch.allowBrowserLyrics ? "1" : "0");
    }
    if (patch.simplifyTraditionalLyrics !== undefined) {
      localStorage.setItem(
        "keycombo:simplifyTraditionalLyrics",
        patch.simplifyTraditionalLyrics ? "1" : "0"
      );
    }
    if (patch.signalEnabled !== undefined) {
      localStorage.setItem("keycombo:signalEnabled", patch.signalEnabled ? "1" : "0");
    }
    if (patch.signalSound !== undefined) {
      localStorage.setItem("keycombo:signalSound", patch.signalSound ? "1" : "0");
    }
  } catch {
    // ignore storage errors
  }

  if (broadcast) {
    void invoke("broadcast_prefs_changed", { sender, statsChanged }).catch(() => undefined);
  }
}

export async function applyScenePreset(
  id: ScenePresetId,
  sender: "main" | "settings" = "settings"
): Promise<void> {
  const cur = readSharedPrefs();
  if (id === "deep_code") {
    writeSharedPrefs(
      {
        compact: true,
        ghostMode: false,
        clickThroughDim: true,
        clickThroughOpacity: 50,
        musicDucking: true,
        fatigueGuard: true,
        breathingAmbience: true,
        comboTolerance: "think",
        sound: cur.sound === "mute" ? "thock" : cur.sound,
      },
      false
    );
    await Promise.allSettled([
      invoke("set_code_only", { enabled: true }),
      invoke("set_proximity_dodge", { enabled: true }),
      invoke("set_click_through", { enabled: true }),
    ]);
  } else if (id === "music_flow") {
    writeSharedPrefs(
      {
        compact: true,
        ghostMode: false,
        showLyrics: true,
        dynamicColor: true,
        antiClash: true,
        musicDucking: true,
        comboTolerance: "standard",
        sound: cur.sound === "mute" ? "topre" : cur.sound,
      },
      false
    );
    await Promise.allSettled([
      invoke("set_proximity_dodge", { enabled: true }),
      invoke("set_click_through", { enabled: false }),
    ]);
  } else if (id === "silent_log") {
    writeSharedPrefs(
      {
        compact: false,
        ghostMode: true,
        sound: "mute",
        clickThroughDim: true,
        clickThroughOpacity: 30,
        autoDim: true,
        comboTolerance: "think",
      },
      false
    );
    await Promise.allSettled([
      invoke("set_code_only", { enabled: true }),
      invoke("set_proximity_dodge", { enabled: true }),
      invoke("set_click_through", { enabled: true }),
    ]);
  }
  await invoke("broadcast_prefs_changed", { sender, statsChanged: false }).catch(() => undefined);
}

interface BackupPayload {
  app: "KeyCombo";
  schemaVersion: 1;
  exportedAt: string;
  storage: Record<string, string>;
  customIdeProcesses: string[];
}

export async function exportBackupJson(): Promise<string> {
  const storage: Record<string, string> = {};
  try {
    for (let i = 0; i < localStorage.length; i++) {
      const k = localStorage.key(i);
      if (k && k.startsWith("keycombo:")) {
        const v = localStorage.getItem(k);
        if (v !== null) storage[k] = v;
      }
    }
  } catch {
    // ignore
  }
  let customIdeProcesses: string[] = [];
  try {
    customIdeProcesses = await invoke<string[]>("get_custom_ide_processes");
  } catch {
    // ignore
  }
  const payload: BackupPayload = {
    app: "KeyCombo",
    schemaVersion: 1,
    exportedAt: new Date().toISOString(),
    storage,
    customIdeProcesses,
  };
  return JSON.stringify(payload, null, 2);
}

export async function importBackupJson(rawText: string): Promise<{ restoredKeys: number }> {
  const parsed = JSON.parse(rawText) as Partial<BackupPayload>;
  if (!parsed || parsed.app !== "KeyCombo" || typeof parsed.storage !== "object" || !parsed.storage) {
    throw new Error("不是有效的 KeyCombo 备份文件");
  }
  let restoredKeys = 0;
  for (const [k, v] of Object.entries(parsed.storage)) {
    if (k.startsWith("keycombo:") && typeof v === "string") {
      localStorage.setItem(k, v);
      restoredKeys += 1;
    }
  }
  if (Array.isArray(parsed.customIdeProcesses)) {
    const clean = parsed.customIdeProcesses.filter((x): x is string => typeof x === "string");
    await invoke("set_custom_ide_processes", { processes: clean }).catch(() => undefined);
  }
  await invoke("broadcast_prefs_changed", { sender: "settings", statsChanged: true }).catch(
    () => undefined
  );
  return { restoredKeys };
}
