/**
 * Mechvibes 真实键盘录音音效包解析器与 IndexedDB 本地持久化
 * - 完整兼容 Mechvibes 社区标准 `config.json`（`single` 单音频切片 & `multi` 多音频文件）
 * - 支持无 config.json 时直接导入一组 .wav/.ogg/.mp3 录音自动组建 Round-Robin 采样池
 * - 100% 本地浏览器 IndexedDB 持久化，零服务端上传、零额外插件依赖
 */

export interface SampleSlice {
  bufferIdx: number;
  offsetSec: number;
  durationSec?: number;
}

export interface StoredSoundPack {
  id: string;
  name: string;
  format: "single" | "multi" | "raw";
  sampleCount: number;
  buffers: ArrayBuffer[];
  down: {
    chars: SampleSlice[];
    space: SampleSlice[];
    enter: SampleSlice[];
    backspace: SampleSlice[];
  };
  up: {
    chars: SampleSlice[];
    space: SampleSlice[];
    enter: SampleSlice[];
    backspace: SampleSlice[];
  };
}

export interface DecodedSoundPack {
  id: string;
  name: string;
  sampleCount: number;
  /** 基于真实音频峰值自动计算的响度归一化补偿系数（0.35 ~ 3.2），统一社区包听感电平 */
  gainComp: number;
  buffers: AudioBuffer[];
  down: StoredSoundPack["down"];
  up: StoredSoundPack["up"];
}

export interface SoundPackSummary {
  id: string;
  name: string;
  sampleCount: number;
  hasNativeUp: boolean;
}

interface MechvibesConfig {
  id?: string;
  name?: string;
  config_version?: string | number;
  key_define_type?: "single" | "multi";
  definition_method?: "single" | "multi";
  sound?: string;
  audio_file?: string;
  soundup?: string;
  defines?: Record<string, [number, number] | string | null>;
  definitions?: Record<string, { timing?: ([number, number] | string)[] }>;
}

const DB_NAME = "keycombo-soundpacks";
const STORE_NAME = "packs";
const ACTIVE_KEY = "active";
const MAX_TOTAL_BYTES = 16 * 1024 * 1024;
const AUDIO_EXT_RE = /\.(ogg|wav|mp3|webm|m4a|flac)$/i;

function normalizeFileName(name: string): string {
  return name.replace(/\\/g, "/").split("/").pop()?.toLowerCase() ?? name.toLowerCase();
}

function openDb(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error ?? new Error("IndexedDB open failed"));
  });
}

export async function saveSoundPackToDb(pack: StoredSoundPack): Promise<void> {
  const db = await openDb();
  return new Promise((resolve, reject) => {
    const tx = db.transaction(STORE_NAME, "readwrite");
    tx.objectStore(STORE_NAME).put(pack, ACTIVE_KEY);
    tx.oncomplete = () => {
      db.close();
      resolve();
    };
    tx.onerror = () => {
      db.close();
      reject(tx.error ?? new Error("IndexedDB write failed"));
    };
  });
}

export async function loadSoundPackFromDb(): Promise<StoredSoundPack | null> {
  try {
    const db = await openDb();
    return await new Promise((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).get(ACTIVE_KEY);
      req.onsuccess = () => {
        db.close();
        resolve((req.result as StoredSoundPack | undefined) ?? null);
      };
      req.onerror = () => {
        db.close();
        reject(req.error ?? new Error("IndexedDB read failed"));
      };
    });
  } catch {
    return null;
  }
}

export async function clearSoundPackFromDb(): Promise<void> {
  try {
    const db = await openDb();
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).delete(ACTIVE_KEY);
      tx.oncomplete = () => {
        db.close();
        resolve();
      };
      tx.onerror = () => {
        db.close();
        reject(tx.error ?? new Error("IndexedDB delete failed"));
      };
    });
  } catch {
    // ignore
  }
}

export function computeAutoGainComp(buffers: AudioBuffer[]): number {
  let maxPeak = 0;
  for (const buf of buffers) {
    const chCount = Math.min(2, buf.numberOfChannels);
    const step = Math.max(1, Math.floor(buf.length / 48000));
    for (let ch = 0; ch < chCount; ch++) {
      const data = buf.getChannelData(ch);
      for (let i = 0; i < data.length; i += step) {
        const a = Math.abs(data[i]);
        if (a > maxPeak) maxPeak = a;
      }
    }
  }
  if (maxPeak < 0.005) return 1.0;
  return Math.min(3.2, Math.max(0.35, 0.76 / maxPeak));
}

export async function decodeStoredSoundPack(
  ctx: AudioContext,
  stored: StoredSoundPack
): Promise<DecodedSoundPack> {
  const decodedBuffers: AudioBuffer[] = [];
  for (const rawBuf of stored.buffers) {
    // decodeAudioData 会 detach 传入的 ArrayBuffer，必须 slice(0) 保护原始数据
    const copy = rawBuf.slice(0);
    const audioBuf = await ctx.decodeAudioData(copy);
    decodedBuffers.push(audioBuf);
  }
  return {
    id: stored.id,
    name: stored.name,
    sampleCount: stored.sampleCount,
    gainComp: computeAutoGainComp(decodedBuffers),
    buffers: decodedBuffers,
    down: stored.down,
    up: stored.up,
  };
}

/** 递归展开拖拽进来的文件夹或文件列表（兼容 Chromium WebView2 webkitGetAsEntry） */
export async function collectFilesFromDataTransfer(dt: DataTransfer): Promise<File[]> {
  type EntryLike = {
    isFile: boolean;
    isDirectory: boolean;
    name: string;
    fullPath?: string;
    file?: (cb: (f: File) => void, err?: () => void) => void;
    createReader?: () => { readEntries: (cb: (entries: EntryLike[]) => void, err?: () => void) => void };
  };

  const out: File[] = [];
  const items = Array.from(dt.items ?? []);
  const entries: EntryLike[] = [];
  for (const item of items) {
    const fn = (item as DataTransferItem & { webkitGetAsEntry?: () => EntryLike | null }).webkitGetAsEntry;
    const entry = typeof fn === "function" ? fn.call(item) : null;
    if (entry) entries.push(entry);
  }

  if (entries.length === 0) {
    return Array.from(dt.files ?? []);
  }

  const readEntry = async (entry: EntryLike, rootFolder: string): Promise<void> => {
    if (entry.isFile && entry.file) {
      await new Promise<void>((resolve) => {
        entry.file!(
          (file) => {
            if (rootFolder && !(file as File & { webkitRelativePath?: string }).webkitRelativePath) {
              try {
                Object.defineProperty(file, "webkitRelativePath", {
                  value: `${rootFolder}/${file.name}`,
                  configurable: true,
                });
              } catch {
                // ignore
              }
            }
            out.push(file);
            resolve();
          },
          () => resolve()
        );
      });
    } else if (entry.isDirectory && entry.createReader) {
      const reader = entry.createReader();
      const nextRoot = rootFolder || entry.name;
      while (true) {
        const batch = await new Promise<EntryLike[]>((resolve) => {
          reader.readEntries(
            (res) => resolve(res),
            () => resolve([])
          );
        });
        if (batch.length === 0) break;
        for (const child of batch) {
          await readEntry(child, nextRoot);
        }
      }
    }
  };

  for (const entry of entries) {
    await readEntry(entry, entry.isDirectory ? entry.name : "");
  }
  return out.length > 0 ? out : Array.from(dt.files ?? []);
}

/**
 * 解析用户通过文件夹选择或文件多选导入的 Mechvibes 音效包（或散装真实录音样本）
 */
export async function parseImportedSoundPackFiles(files: FileList | File[]): Promise<StoredSoundPack> {
  const list = Array.from(files);
  if (list.length === 0) {
    throw new Error("未选择任何音频文件");
  }

  const byName = new Map<string, File>();
  let configFile: File | null = null;
  let folderName = "";

  for (const f of list) {
    const base = normalizeFileName(f.name);
    byName.set(base, f);
    if (base === "config.json") {
      configFile = f;
    }
    if (!folderName) {
      const rel = (f as File & { webkitRelativePath?: string }).webkitRelativePath;
      if (rel && rel.includes("/")) {
        folderName = rel.split("/")[0].trim();
      }
    }
  }

  // 1. 标准 Mechvibes config.json 解析路径（兼容 v1 defines 与 v2 definitions 双版本规范）
  if (configFile) {
    const text = await configFile.text();
    const cfg = JSON.parse(text) as MechvibesConfig;
    const packName = (cfg.name || folderName || "自定义轴体").trim().slice(0, 22);
    const packId = cfg.id || `mv-${Date.now()}`;

    const down: StoredSoundPack["down"] = { chars: [], space: [], enter: [], backspace: [] };
    const up: StoredSoundPack["up"] = { chars: [], space: [], enter: [], backspace: [] };

    // 1A. Mechvibes v2 格式（config_version: "2" + definitions + audio_file + press/release timing）
    if (cfg.definitions && Object.keys(cfg.definitions).length > 0) {
      const audioName = cfg.audio_file
        ? normalizeFileName(cfg.audio_file)
        : cfg.sound
          ? normalizeFileName(cfg.sound)
          : "";
      const mainFile =
        (audioName ? byName.get(audioName) : undefined) ??
        list.find((f) => AUDIO_EXT_RE.test(f.name));
      if (!mainFile) {
        throw new Error(`找不到 v2 音效包音频文件（${cfg.audio_file || "sound.ogg"}）`);
      }
      if (mainFile.size > MAX_TOTAL_BYTES) {
        throw new Error("音效包音频文件超过 16MB 上限");
      }
      const buffers: ArrayBuffer[] = [await mainFile.arrayBuffer()];

      const parsePair = (raw: [number, number] | string): [number, number] | null => {
        if (Array.isArray(raw) && raw.length >= 2) {
          const a = Number(raw[0]);
          const b = Number(raw[1]);
          return Number.isFinite(a) && Number.isFinite(b) && b > a ? [a, b] : null;
        }
        if (typeof raw === "string") {
          const parts = raw.trim().split(/\s+/).map(Number);
          if (parts.length >= 2 && Number.isFinite(parts[0]) && Number.isFinite(parts[1]) && parts[1] > parts[0]) {
            return [parts[0], parts[1]];
          }
        }
        return null;
      };

      const seenDown = new Set<string>();
      const seenUp = new Set<string>();
      for (const [keyName, def] of Object.entries(cfg.definitions)) {
        const timings = def?.timing;
        if (!Array.isArray(timings) || timings.length === 0) continue;
        const bucket: "chars" | "space" | "enter" | "backspace" =
          keyName === "Space"
            ? "space"
            : keyName === "Enter" || keyName === "NumpadEnter"
              ? "enter"
              : keyName === "Backspace"
                ? "backspace"
                : "chars";

        const p0 = parsePair(timings[0]);
        if (p0) {
          const off = Math.max(0, p0[0] / 1000);
          const dur = Math.min(1.2, Math.max(0.02, (p0[1] - p0[0]) / 1000));
          const sig = `${Math.round(p0[0])}:${Math.round(p0[1])}`;
          if (bucket !== "chars" || (!seenDown.has(sig) && down.chars.length < 28)) {
            seenDown.add(sig);
            down[bucket].push({ bufferIdx: 0, offsetSec: off, durationSec: dur });
          }
        }
        if (timings.length >= 2) {
          const p1 = parsePair(timings[1]);
          if (p1) {
            const off = Math.max(0, p1[0] / 1000);
            const dur = Math.min(1.2, Math.max(0.02, (p1[1] - p1[0]) / 1000));
            const sig = `${Math.round(p1[0])}:${Math.round(p1[1])}`;
            if (bucket !== "chars" || (!seenUp.has(sig) && up.chars.length < 28)) {
              seenUp.add(sig);
              up[bucket].push({ bufferIdx: 0, offsetSec: off, durationSec: dur });
            }
          }
        }
      }

      if (down.chars.length === 0) {
        down.chars.push({ bufferIdx: 0, offsetSec: 0, durationSec: 0.2 });
      }
      const sampleCount =
        down.chars.length + down.space.length + down.enter.length + down.backspace.length;
      return { id: packId, name: packName, format: "single", sampleCount, buffers, down, up };
    }

    const defines = cfg.defines ?? {};
    const mode = cfg.key_define_type === "multi" ? "multi" : "single";

    if (mode === "single") {
      const soundName = cfg.sound ? normalizeFileName(cfg.sound) : "";
      const mainFile =
        (soundName ? byName.get(soundName) : undefined) ??
        list.find((f) => AUDIO_EXT_RE.test(f.name) && !/up\./i.test(f.name));
      if (!mainFile) {
        throw new Error(`找不到音效包主音频文件（${cfg.sound || "sound.ogg"}）`);
      }
      if (mainFile.size > MAX_TOTAL_BYTES) {
        throw new Error("音效包音频文件超过 16MB 上限");
      }

      const buffers: ArrayBuffer[] = [await mainFile.arrayBuffer()];
      let upBufIdx = -1;
      if (cfg.soundup) {
        const upFile = byName.get(normalizeFileName(cfg.soundup));
        if (upFile && mainFile.size + upFile.size <= MAX_TOTAL_BYTES) {
          upBufIdx = buffers.length;
          buffers.push(await upFile.arrayBuffer());
        }
      }

      const seenSlice = new Set<string>();
      for (const [rawCode, val] of Object.entries(defines)) {
        if (!Array.isArray(val) || val.length < 2) continue;
        const startMs = Number(val[0]);
        const durMs = Number(val[1]);
        if (!Number.isFinite(startMs) || !Number.isFinite(durMs) || durMs < 15) continue;

        const isUpKey = rawCode.toLowerCase().endsWith("-up");
        const codeNum = parseInt(rawCode, 10);
        const targetGroup = isUpKey ? up : down;
        const bufIdx = isUpKey && upBufIdx >= 0 ? upBufIdx : 0;
        const slice: SampleSlice = {
          bufferIdx: bufIdx,
          offsetSec: Math.max(0, startMs / 1000),
          durationSec: Math.min(1.5, durMs / 1000),
        };
        const sig = `${bufIdx}:${Math.round(startMs)}:${Math.round(durMs)}`;

        if (codeNum === 57) {
          targetGroup.space.push(slice);
        } else if (codeNum === 28 || codeNum === 3612) {
          targetGroup.enter.push(slice);
        } else if (codeNum === 14) {
          targetGroup.backspace.push(slice);
        } else if (!seenSlice.has(sig) && targetGroup.chars.length < 28) {
          seenSlice.add(sig);
          targetGroup.chars.push(slice);
        }
      }

      if (down.chars.length === 0) {
        // 若 defines 为空则整轨兜底
        down.chars.push({ bufferIdx: 0, offsetSec: 0, durationSec: 0.25 });
      }
      // 兼容仅配置了 soundup 主轨但 defines 未单写 -up 键名的社区包：自动镜像切片到 up 轨
      if (upBufIdx >= 0 && up.chars.length === 0 && up.space.length === 0) {
        const mirror = (list: SampleSlice[]) =>
          list.map((s) => ({ bufferIdx: upBufIdx, offsetSec: s.offsetSec, durationSec: s.durationSec }));
        up.chars.push(...mirror(down.chars));
        up.space.push(...mirror(down.space));
        up.enter.push(...mirror(down.enter));
        up.backspace.push(...mirror(down.backspace));
      }
      const sampleCount =
        down.chars.length + down.space.length + down.enter.length + down.backspace.length;

      return { id: packId, name: packName, format: "single", sampleCount, buffers, down, up };
    }

    // `multi` 多音频文件格式
    const buffers: ArrayBuffer[] = [];
    const fileToIdx = new Map<string, number>();
    let totalBytes = 0;

    const loadFileIdx = async (fileName: string): Promise<number | null> => {
      const norm = normalizeFileName(fileName);
      if (fileToIdx.has(norm)) return fileToIdx.get(norm)!;
      const file = byName.get(norm);
      if (!file) return null;
      if (totalBytes + file.size > MAX_TOTAL_BYTES) return null;
      totalBytes += file.size;
      const idx = buffers.length;
      buffers.push(await file.arrayBuffer());
      fileToIdx.set(norm, idx);
      return idx;
    };

    for (const [rawCode, val] of Object.entries(defines)) {
      if (typeof val !== "string" || !val.trim()) continue;
      const isUpKey = rawCode.toLowerCase().endsWith("-up") || /[-_]up\./i.test(val);
      const codeNum = parseInt(rawCode, 10);
      const targetGroup = isUpKey ? up : down;

      if (!isUpKey && codeNum !== 57 && codeNum !== 28 && codeNum !== 14 && targetGroup.chars.length >= 20) {
        continue;
      }

      const idx = await loadFileIdx(val);
      if (idx === null) continue;
      const slice: SampleSlice = { bufferIdx: idx, offsetSec: 0 };

      if (codeNum === 57) {
        targetGroup.space.push(slice);
      } else if (codeNum === 28 || codeNum === 3612) {
        targetGroup.enter.push(slice);
      } else if (codeNum === 14) {
        targetGroup.backspace.push(slice);
      } else {
        targetGroup.chars.push(slice);
      }
    }

    if (buffers.length === 0 && cfg.sound) {
      const fallbackIdx = await loadFileIdx(cfg.sound);
      if (fallbackIdx !== null) {
        down.chars.push({ bufferIdx: fallbackIdx, offsetSec: 0 });
      }
    }

    if (down.chars.length === 0) {
      throw new Error("未能从 config.json 匹配到有效音频样本");
    }

    const sampleCount =
      down.chars.length + down.space.length + down.enter.length + down.backspace.length;

    return { id: packId, name: packName, format: "multi", sampleCount, buffers, down, up };
  }

  // 2. 散装真实音频文件直接导入（自动按文件名归类 Space / Enter / Backspace / Up / Chars）
  const audioFiles = list.filter((f) => AUDIO_EXT_RE.test(f.name)).slice(0, 24);
  if (audioFiles.length === 0) {
    throw new Error("未检测到 config.json 或 .ogg/.wav/.mp3 音频文件");
  }

  const buffers: ArrayBuffer[] = [];
  const down: StoredSoundPack["down"] = { chars: [], space: [], enter: [], backspace: [] };
  const up: StoredSoundPack["up"] = { chars: [], space: [], enter: [], backspace: [] };
  let totalBytes = 0;

  for (const f of audioFiles) {
    if (totalBytes + f.size > MAX_TOTAL_BYTES) break;
    totalBytes += f.size;
    const idx = buffers.length;
    buffers.push(await f.arrayBuffer());
    const low = f.name.toLowerCase();
    const isUp = /(?:^|[-_\s])(up|release)(?:[-_\s.]|$)/.test(low);
    const target = isUp ? up : down;
    const slice: SampleSlice = { bufferIdx: idx, offsetSec: 0 };

    if (low.includes("space")) target.space.push(slice);
    else if (low.includes("enter") || low.includes("return")) target.enter.push(slice);
    else if (low.includes("back") || low.includes("del")) target.backspace.push(slice);
    else target.chars.push(slice);
  }

  if (down.chars.length === 0) {
    down.chars.push({ bufferIdx: 0, offsetSec: 0 });
  }

  const packName = (folderName || audioFiles[0].name.replace(AUDIO_EXT_RE, "") || "自定义采样")
    .trim()
    .slice(0, 22);

  return {
    id: `raw-${Date.now()}`,
    name: packName,
    format: "raw",
    sampleCount: buffers.length,
    buffers,
    down,
    up,
  };
}
