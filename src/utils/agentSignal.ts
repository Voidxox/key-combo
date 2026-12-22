export type AgentSignalKind = "working" | "attention" | "done" | "error";

export interface AgentSignalChannel {
  id: string;
  source: string;
  session?: string | null;
  state: AgentSignalKind;
  label?: string | null;
  startedAtMs: number;
  updatedAtMs: number;
}

export interface AgentSignalsPayload {
  channels: AgentSignalChannel[];
  changedId?: string | null;
  changedSource?: string | null;
  transitionedTo?: AgentSignalKind | null;
  changedLabel?: string | null;
}

export interface AgentToolHookStatus {
  id: string;
  name: string;
  detected: boolean;
  installed: boolean;
  needsSync: boolean;
  targetCount: number;
  configPaths: string[];
  detail: string;
}

export interface SignalStatusPayload {
  port: number;
  exePath: string;
  channels: AgentSignalChannel[];
  tools: AgentToolHookStatus[];
}

export interface PlatformBrandMeta {
  id: string;
  name: string;
  short: string;
  brandHex: string;
  brandSoftDark: string;
  brandSoftLight: string;
  brandBorder: string;
  pitchRatio: number;
}

const PLATFORM_BRANDS: Record<string, PlatformBrandMeta> = {
  codex: {
    id: "codex",
    name: "Codex",
    short: "Codex",
    brandHex: "#10a37f",
    brandSoftDark: "rgba(16, 163, 127, 0.22)",
    brandSoftLight: "rgba(16, 163, 127, 0.14)",
    brandBorder: "rgba(16, 163, 127, 0.50)",
    pitchRatio: 1.0,
  },
  agy: {
    id: "agy",
    name: "Antigravity",
    short: "AGY",
    brandHex: "#8b5cf6",
    brandSoftDark: "rgba(139, 92, 246, 0.24)",
    brandSoftLight: "rgba(139, 92, 246, 0.14)",
    brandBorder: "rgba(139, 92, 246, 0.52)",
    pitchRatio: 1.122, // +2 semitones
  },
  t3code: {
    id: "t3code",
    name: "T3 Code",
    short: "T3",
    brandHex: "#38bdf8",
    brandSoftDark: "rgba(56, 189, 248, 0.22)",
    brandSoftLight: "rgba(14, 165, 233, 0.14)",
    brandBorder: "rgba(56, 189, 248, 0.52)",
    pitchRatio: 1.26, // +4 semitones
  },
  claude: {
    id: "claude",
    name: "Claude",
    short: "Claude",
    brandHex: "#d97757",
    brandSoftDark: "rgba(217, 119, 87, 0.22)",
    brandSoftLight: "rgba(217, 119, 87, 0.14)",
    brandBorder: "rgba(217, 119, 87, 0.50)",
    pitchRatio: 0.944,
  },
  cursor: {
    id: "cursor",
    name: "Cursor",
    short: "Cursor",
    brandHex: "#94a3b8",
    brandSoftDark: "rgba(148, 163, 184, 0.20)",
    brandSoftLight: "rgba(100, 116, 139, 0.14)",
    brandBorder: "rgba(148, 163, 184, 0.45)",
    pitchRatio: 1.06,
  },
};

export function getPlatformBrand(source: string): PlatformBrandMeta {
  const key = source.trim().toLowerCase();
  const known = PLATFORM_BRANDS[key];
  if (known) return known;
  const display = source ? source.slice(0, 10) : "Agent";
  return {
    id: key || "agent",
    name: display.charAt(0).toUpperCase() + display.slice(1),
    short: display.slice(0, 4).toUpperCase(),
    brandHex: "#94a3b8",
    brandSoftDark: "rgba(148, 163, 184, 0.20)",
    brandSoftLight: "rgba(100, 116, 139, 0.14)",
    brandBorder: "rgba(148, 163, 184, 0.42)",
    pitchRatio: 1.0,
  };
}

export function formatSignalSourceName(source: string): string {
  return getPlatformBrand(source).name;
}

export function formatSignalBadge(source: string): string {
  return getPlatformBrand(source).short;
}

export function formatSignalStateText(state: AgentSignalKind): string {
  switch (state) {
    case "working":
      return "执行中";
    case "attention":
      return "等待确认";
    case "done":
      return "已完成";
    case "error":
      return "报错中断";
  }
}

export function formatSignalDefaultSubtext(state: AgentSignalKind): string {
  switch (state) {
    case "working":
      return "正在思考与执行工具 · 点击切窗";
    case "attention":
      return "需要你的确认或输入 · 左键切窗 / 右键消灯";
    case "done":
      return "回合已结束 · 左键切窗 / 右键消灯";
    case "error":
      return "任务异常中止 · 左键切窗 / 右键消灯";
  }
}

export function formatSignalElapsed(startedAtMs: number, nowMs: number): string {
  if (!Number.isFinite(startedAtMs) || startedAtMs <= 0) return "";
  const secs = Math.max(0, Math.floor((nowMs - startedAtMs) / 1000));
  if (secs < 60) return `${secs}s`;
  const mins = Math.floor(secs / 60);
  const rem = secs % 60;
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function formatSignalSessionShort(session?: string | null): string {
  if (!session) return "";
  const proj = session.split("#")[0]?.trim() || session.trim();
  return proj.slice(0, 14);
}

export function signalLedColor(state: AgentSignalKind): string {
  switch (state) {
    case "working":
      return "#38bdf8"; // sky-400
    case "attention":
      return "#f59e0b"; // amber-500
    case "done":
      return "#10b981"; // emerald-500
    case "error":
      return "#f43f5e"; // rose-500
  }
}

export function signalRimShadow(
  channels: AgentSignalChannel[],
  light: boolean
): string | undefined {
  if (!channels.length) return undefined;
  const primary = channels[0];
  if (primary.state === "attention") {
    return light
      ? "0 0 0 1.5px rgba(245,158,11,0.92), 0 0 18px -1px rgba(245,158,11,0.42)"
      : "0 0 0 1.5px rgba(245,158,11,0.90), 0 0 22px -1px rgba(245,158,11,0.45)";
  }
  if (primary.state === "error") {
    return light
      ? "0 0 0 1.5px rgba(244,63,94,0.90), 0 0 18px -1px rgba(244,63,94,0.38)"
      : "0 0 0 1.5px rgba(244,63,94,0.88), 0 0 22px -1px rgba(244,63,94,0.44)";
  }
  if (primary.state === "done") {
    return light
      ? "0 0 0 1.5px rgba(16,185,129,0.82), 0 0 16px -2px rgba(16,185,129,0.34)"
      : "0 0 0 1.5px rgba(16,185,129,0.82), 0 0 20px -2px rgba(16,185,129,0.40)";
  }
  const brand = getPlatformBrand(primary.source);
  return light
    ? `0 0 0 1px ${brand.brandBorder}`
    : `0 0 0 1px ${brand.brandBorder}, 0 0 14px -4px ${brand.brandHex}55`;
}

export function formatSignalToast(
  source: string,
  state: AgentSignalKind,
  label?: string | null
): string {
  const name = formatSignalSourceName(source);
  const desc = label?.trim() || formatSignalStateText(state);
  return `${name} · ${desc}`;
}
