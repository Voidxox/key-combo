import {
  clearSoundPackFromDb,
  computeAutoGainComp,
  decodeStoredSoundPack,
  loadSoundPackFromDb,
  parseImportedSoundPackFiles,
  saveSoundPackToDb,
  type DecodedSoundPack,
  type SampleSlice,
  type SoundPackSummary,
  type StoredSoundPack,
} from "./mechvibesPack";
import { BUILTIN_SAMPLE_MANIFESTS, type BuiltinSamplePresetId } from "./builtinPacks";

export type SoundMode =
  | "thock"
  | "topre"
  | "panda"
  | "creamy"
  | "zen"
  | "synth"
  | "pack"
  | "mute";
export type KeyKind = "char" | "enter" | "space" | "backspace";
export type AmbienceMode = "off" | "rain" | "vinyl" | "lofi";
export type HardwareEarcon = "lock" | "unlock" | "mute" | "unmute" | "tape_done" | "mode_switch";

export function isBuiltinSamplePreset(mode: SoundMode): mode is BuiltinSamplePresetId {
  return mode === "thock" || mode === "topre" || mode === "panda" || mode === "creamy";
}

/**
 * 经典深夜 Lo-Fi 爵士和弦进行（Dm9 -> G13 -> Cmaj9 -> Am9）
 * 任何字符按键均从当前和弦和谐音池中取音，保证乱敲代码也悦耳零走音
 */
interface JazzChord {
  name: string;
  bass: number;
  notes: number[];
  arp: [number, number, number];
}

const JAZZ_PROGRESSION: JazzChord[] = [
  {
    name: "Dm9",
    bass: 146.83, // D3
    notes: [293.66, 349.23, 440.0, 523.25, 659.25], // D4 F4 A4 C5 E5
    arp: [349.23, 440.0, 659.25],
  },
  {
    name: "G13",
    bass: 98.0, // G2
    notes: [293.66, 349.23, 493.88, 587.33, 659.25], // D4 F4 B4 D5 E5
    arp: [349.23, 493.88, 659.25],
  },
  {
    name: "Cmaj9",
    bass: 130.81, // C3
    notes: [261.63, 329.63, 392.0, 493.88, 587.33], // C4 E4 G4 B4 D5
    arp: [329.63, 493.88, 587.33],
  },
  {
    name: "Am9",
    bass: 110.0, // A2
    notes: [261.63, 329.63, 392.0, 493.88, 659.25], // C4 E4 G4 B4 E5
    arp: [329.63, 392.0, 587.33],
  },
];

const ROUND_ROBIN_SLOTS = 8;
/** 预建 7 通道固定声像母线池（零每键节点分配，400 KPM 零 WebAudio GC 抖动） */
const PAN_ZONES = [-0.4, -0.22, -0.08, 0.0, 0.1, 0.25, 0.4] as const;

class KeyAudioEngine {
  private ctx: AudioContext | null = null;
  /** 8 槽有机微观差异冲激样本池（非重复 Round-Robin，彻底消除机关枪重复感） */
  private impulsePool: AudioBuffer[] = [];
  private pinkNoiseBuffer: AudioBuffer | null = null;
  /** 共享工作室总线：音乐联动 Ducking + 自适应护耳高架 + 48ms 立体声近场桌面反射混响 + 柔压缩限幅 */
  private keyBusInput: GainNode | null = null;
  private musicDuckGain: GainNode | null = null;
  private deHarshFilter: BiquadFilterNode | null = null;
  private panBusPool: StereoPannerNode[] = [];
  private lastPlayMs = 0;
  private lastRrIdx = -1;
  private lastSampleDownIdx = -1;
  private lastSampleUpIdx = -1;

  // 拟真物理特性与声学智能开关
  private keyUpEnabled = true;
  private spatialEnabled = true;
  private musicDuckEnabled = true;
  private musicActive = false;
  private fatigueGuardEnabled = true;
  private highBurstSinceMs = 0;
  private fatigueActive = false;
  private breathingAmbienceEnabled = true;
  private typingActiveForAmbience = false;
  private ambienceBreathTimer: number | null = null;

  // 内置 4 套 MIT 开源真实机械键盘录音精灵（按需懒加载 + 零重复解码缓存）
  private builtinPacks = new Map<BuiltinSamplePresetId, DecodedSoundPack>();
  private builtinLoading = new Map<BuiltinSamplePresetId, Promise<DecodedSoundPack | null>>();

  // 用户导入的 Mechvibes 真实录音采样包
  private storedPack: StoredSoundPack | null = null;
  private decodedPack: DecodedSoundPack | null = null;
  private packDecodePromise: Promise<void> | null = null;

  // Lo-Fi 爵士和弦推进状态
  private chordIndex = 0;

  // 专注氛围底噪节点
  private ambienceMode: AmbienceMode = "off";
  private ambienceVol = 0.35;
  private ambienceMasterGain: GainNode | null = null;
  private ambienceSource: AudioBufferSourceNode | null = null;
  private ambienceTimer: number | null = null;
  private idleSuspendTimer: number | null = null;
  private lastSuspendScheduleMs = 0;
  private lofiStep = 0;
  private deviceChangeListener: (() => void) | null = null;

  public setKeyUpEnabled(enabled: boolean) {
    this.keyUpEnabled = enabled;
  }

  public setSpatialEnabled(enabled: boolean) {
    this.spatialEnabled = enabled;
  }

  public setMusicDuckEnabled(enabled: boolean) {
    this.musicDuckEnabled = enabled;
    this.syncMusicDuckGain();
  }

  public setMusicActive(active: boolean) {
    if (this.musicActive === active) return;
    this.musicActive = active;
    this.syncMusicDuckGain();
  }

  public setFatigueGuardEnabled(enabled: boolean) {
    this.fatigueGuardEnabled = enabled;
    if (!enabled) {
      this.highBurstSinceMs = 0;
      this.setFatigueSoftened(false);
    }
  }

  public setBreathingAmbienceEnabled(enabled: boolean) {
    this.breathingAmbienceEnabled = enabled;
    if (!enabled) {
      this.typingActiveForAmbience = false;
      if (this.ambienceBreathTimer !== null) {
        window.clearTimeout(this.ambienceBreathTimer);
        this.ambienceBreathTimer = null;
      }
    }
    this.syncAmbienceTargetGain(0.25);
  }

  /** 根据实时 KPM 动态柔化 6.2kHz 以上高频毛刺，保护长时间高速码字的听觉舒适度 */
  public updateTypingKpm(kpm: number) {
    if (!this.fatigueGuardEnabled) return;
    const now = performance.now();
    if (kpm >= 220) {
      if (this.highBurstSinceMs === 0) {
        this.highBurstSinceMs = now;
      } else if (!this.fatigueActive && now - this.highBurstSinceMs >= 2400) {
        this.setFatigueSoftened(true);
      }
    } else if (kpm < 165) {
      this.highBurstSinceMs = 0;
      if (this.fatigueActive) {
        this.setFatigueSoftened(false);
      }
    }
  }

  private syncMusicDuckGain() {
    if (!this.ctx || !this.musicDuckGain) return;
    const shouldDuck = this.musicDuckEnabled && this.musicActive;
    const target = shouldDuck ? 0.72 : 1.0;
    const tau = shouldDuck ? 0.08 : 0.2;
    this.musicDuckGain.gain.setTargetAtTime(target, this.ctx.currentTime, tau);
  }

  private setFatigueSoftened(active: boolean) {
    if (this.fatigueActive === active) return;
    this.fatigueActive = active;
    if (!this.ctx || !this.deHarshFilter) return;
    const targetDb = active ? -5.8 : -3.2;
    this.deHarshFilter.gain.setTargetAtTime(targetDb, this.ctx.currentTime, active ? 0.35 : 0.45);
  }

  private syncAmbienceTargetGain(tau = 0.22) {
    if (!this.ctx || !this.ambienceMasterGain || this.ambienceMode === "off") return;
    const shouldDuckForTyping =
      this.breathingAmbienceEnabled &&
      this.typingActiveForAmbience &&
      (this.ambienceMode === "rain" || this.ambienceMode === "vinyl");
    const target = shouldDuckForTyping ? this.ambienceVol * 0.7 : this.ambienceVol;
    this.ambienceMasterGain.gain.setTargetAtTime(target, this.ctx.currentTime, tau);
  }

  private notifyKeystrokeForAmbience() {
    if (
      !this.breathingAmbienceEnabled ||
      (this.ambienceMode !== "rain" && this.ambienceMode !== "vinyl")
    ) {
      return;
    }
    if (!this.typingActiveForAmbience) {
      this.typingActiveForAmbience = true;
      this.syncAmbienceTargetGain(0.18);
    }
    if (this.ambienceBreathTimer !== null) {
      window.clearTimeout(this.ambienceBreathTimer);
    }
    this.ambienceBreathTimer = window.setTimeout(() => {
      this.ambienceBreathTimer = null;
      this.typingActiveForAmbience = false;
      this.syncAmbienceTargetGain(0.65);
    }, 3500);
  }

  public getPackSummary(): SoundPackSummary | null {
    const p = this.decodedPack ?? this.storedPack;
    if (!p) return null;
    const hasNativeUp =
      p.up.chars.length > 0 ||
      p.up.space.length > 0 ||
      p.up.enter.length > 0 ||
      p.up.backspace.length > 0;
    return {
      id: p.id,
      name: p.name,
      sampleCount: p.sampleCount,
      hasNativeUp,
    };
  }

  public hasCustomPack(): boolean {
    return this.decodedPack !== null || this.storedPack !== null;
  }

  /** 按需预热指定内置真实录音轴体（首次仅 ~17~117 KB OGG 一次解码，常驻内存复用） */
  public async preloadBuiltinPreset(id: BuiltinSamplePresetId): Promise<boolean> {
    if (this.builtinPacks.has(id)) return true;
    const existing = this.builtinLoading.get(id);
    if (existing) {
      return (await existing) !== null;
    }
    const ctx = this.ensureContext();
    if (!ctx) return false;
    const manifest = BUILTIN_SAMPLE_MANIFESTS[id];
    const task = (async (): Promise<DecodedSoundPack | null> => {
      try {
        const res = await fetch(manifest.url);
        if (!res.ok) return null;
        const arr = await res.arrayBuffer();
        const audioBuf = await ctx.decodeAudioData(arr);
        const sampleCount =
          manifest.down.chars.length +
          manifest.down.space.length +
          manifest.down.enter.length +
          manifest.down.backspace.length;
        const decoded: DecodedSoundPack = {
          id: manifest.id,
          name: manifest.name,
          sampleCount,
          gainComp: computeAutoGainComp([audioBuf]) * manifest.gainBias,
          buffers: [audioBuf],
          down: manifest.down,
          up: manifest.up,
        };
        this.builtinPacks.set(id, decoded);
        return decoded;
      } catch {
        return null;
      } finally {
        this.builtinLoading.delete(id);
      }
    })();
    this.builtinLoading.set(id, task);
    return (await task) !== null;
  }

  public async preloadAllBuiltinPresets(): Promise<void> {
    for (const id of ["thock", "topre", "panda", "creamy"] as const) {
      await this.preloadBuiltinPreset(id);
    }
  }

  /** 启动时静默从 IndexedDB 恢复用户导入的真实录音音效包 */
  public async initSavedPack(): Promise<SoundPackSummary | null> {
    const stored = await loadSoundPackFromDb();
    if (!stored) return null;
    this.storedPack = stored;
    const ctx = this.ensureContext();
    if (ctx) {
      await this.ensurePackDecoded(ctx);
    }
    return this.getPackSummary();
  }

  /** 导入 Mechvibes 音效包文件夹或散装真实录音样本，校验解码并持久化至 IndexedDB */
  public async importSoundPack(files: FileList | File[]): Promise<SoundPackSummary> {
    const stored = await parseImportedSoundPackFiles(files);
    const ctx = this.ensureContext();
    if (!ctx) throw new Error("音频上下文不可用");
    const decoded = await decodeStoredSoundPack(ctx, stored);
    this.storedPack = stored;
    this.decodedPack = decoded;
    this.packDecodePromise = null;
    await saveSoundPackToDb(stored);
    return this.getPackSummary()!;
  }

  public async clearCustomPack(): Promise<void> {
    this.storedPack = null;
    this.decodedPack = null;
    this.packDecodePromise = null;
    await clearSoundPackFromDb();
  }

  private async ensurePackDecoded(ctx: AudioContext): Promise<void> {
    if (this.decodedPack || !this.storedPack) return;
    if (!this.packDecodePromise) {
      const target = this.storedPack;
      this.packDecodePromise = decodeStoredSoundPack(ctx, target)
        .then((dec) => {
          if (this.storedPack?.id === target.id) {
            this.decodedPack = dec;
          }
        })
        .catch(() => {
          // ignore decode error
        })
        .finally(() => {
          this.packDecodePromise = null;
        });
    }
    await this.packDecodePromise;
  }

  private scheduleIdleSuspend(force = false) {
    if (this.ambienceMode !== "off") return;
    const now = performance.now();
    // 高频打字节流：1.5s 内已有待执行休眠定时器时不重复 clearTimeout/setTimeout
    if (!force && this.idleSuspendTimer !== null && now - this.lastSuspendScheduleMs < 1500) {
      return;
    }
    this.lastSuspendScheduleMs = now;
    if (this.idleSuspendTimer !== null) {
      window.clearTimeout(this.idleSuspendTimer);
      this.idleSuspendTimer = null;
    }
    this.idleSuspendTimer = window.setTimeout(() => {
      this.idleSuspendTimer = null;
      this.lastSuspendScheduleMs = 0;
      if (this.ambienceMode === "off" && this.ctx && this.ctx.state === "running") {
        void this.ctx.suspend();
      }
    }, 20000);
  }

  /** 生成 48ms 立体声近场桌面早期反射脉冲响应（赋予干瘪耳机声音真实的物理木桌空间感） */
  private createNearFieldRoomIr(ctx: AudioContext): AudioBuffer {
    const sr = ctx.sampleRate;
    const len = Math.floor(sr * 0.048);
    const buf = ctx.createBuffer(2, len, sr);
    const taps = [
      { ms: 2.2, l: 0.42, r: 0.34 },
      { ms: 5.8, l: 0.28, r: 0.36 },
      { ms: 11.4, l: 0.22, r: 0.18 },
      { ms: 18.6, l: 0.14, r: 0.17 },
      { ms: 27.5, l: 0.08, r: 0.09 },
    ];
    for (let ch = 0; ch < 2; ch++) {
      const out = buf.getChannelData(ch);
      let lp = 0;
      for (let i = 0; i < len; i++) {
        const decay = Math.pow(1 - i / len, 3.4);
        const raw = (Math.random() * 2 - 1) * 0.14 * decay;
        lp = lp * 0.62 + raw * 0.38;
        out[i] = lp;
      }
      for (const tap of taps) {
        const idx = Math.min(len - 1, Math.floor((tap.ms / 1000) * sr));
        out[idx] += ch === 0 ? tap.l : tap.r;
      }
    }
    return buf;
  }

  /** 生成 8 槽有机差异冲激缓冲（不同微观谐波颗粒度，杜绝连续按键听出机械重复） */
  private buildImpulsePool(ctx: AudioContext): AudioBuffer[] {
    const sr = ctx.sampleRate;
    const length = Math.floor(sr * 0.036);
    const pool: AudioBuffer[] = [];
    for (let slot = 0; slot < ROUND_ROBIN_SLOTS; slot++) {
      const buf = ctx.createBuffer(1, length, sr);
      const data = buf.getChannelData(0);
      const exponent = 2.5 + (slot % 4) * 0.28;
      const smooth = 0.22 + (slot % 3) * 0.12;
      let prev = 0;
      for (let i = 0; i < length; i++) {
        const t = i / length;
        // 极短 0.6ms 微软起音避免数字爆音 + 有机衰减包络
        const attack = i < 24 ? i / 24 : 1;
        const decay = Math.pow(1 - t, exponent);
        const white = Math.random() * 2 - 1;
        prev = prev * smooth + white * (1 - smooth);
        data[i] = prev * attack * decay;
      }
      pool.push(buf);
    }
    return pool;
  }

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (!this.ctx) {
      const Ctor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor({ latencyHint: "interactive" });
      this.ctx.onstatechange = () => {
        if (this.ctx && this.ctx.state !== "running" && this.ambienceMode !== "off") {
          void this.ctx.resume().catch(() => undefined);
        }
      };
      try {
        if (navigator.mediaDevices?.addEventListener && !this.deviceChangeListener) {
          this.deviceChangeListener = () => {
            if (this.ctx && this.ambienceMode !== "off" && this.ctx.state !== "running") {
              void this.ctx.resume().catch(() => undefined);
            }
          };
          navigator.mediaDevices.addEventListener("devicechange", this.deviceChangeListener);
        }
      } catch {
        // Audio device events are optional on some WebView runtimes.
      }
    }
    if (this.ctx.state !== "running") {
      void this.ctx.resume().catch(() => undefined);
    }
    if (!this.keyBusInput && this.ctx) {
      const ctx = this.ctx;
      const input = ctx.createGain();

      // 0. 音乐联动 Ducking 增益节点（放歌时敲键柔退 ~2.8dB，暂停后平滑回归）
      const duckGain = ctx.createGain();
      duckGain.gain.setValueAtTime(this.musicDuckEnabled && this.musicActive ? 0.72 : 1.0, ctx.currentTime);

      // 1. 自适应护耳柔化高架均衡（基础微压 6.2kHz 以上尖刺毛刺；高速连敲时平滑加柔至 -5.8dB）
      const deHarsh = ctx.createBiquadFilter();
      deHarsh.type = "highshelf";
      deHarsh.frequency.setValueAtTime(6200, ctx.currentTime);
      deHarsh.gain.setValueAtTime(this.fatigueActive ? -5.8 : -3.2, ctx.currentTime);

      // 2. 工作室柔压缩限幅总线（400 KPM 连击叠音丝滑融合绝不削波炸耳）
      const comp = ctx.createDynamicsCompressor();
      comp.threshold.setValueAtTime(-14, ctx.currentTime);
      comp.knee.setValueAtTime(14, ctx.currentTime);
      comp.ratio.setValueAtTime(4, ctx.currentTime);
      comp.attack.setValueAtTime(0.002, ctx.currentTime);
      comp.release.setValueAtTime(0.075, ctx.currentTime);

      // 3. 干湿并行：86% 清晰近场干声 + 14% 立体声木桌早期反射
      const dryGain = ctx.createGain();
      dryGain.gain.setValueAtTime(0.86, ctx.currentTime);

      const convolver = ctx.createConvolver();
      convolver.buffer = this.createNearFieldRoomIr(ctx);
      const wetGain = ctx.createGain();
      wetGain.gain.setValueAtTime(0.16, ctx.currentTime);

      input.connect(duckGain);
      duckGain.connect(deHarsh);
      deHarsh.connect(dryGain);
      deHarsh.connect(convolver);
      convolver.connect(wetGain);

      dryGain.connect(comp);
      wetGain.connect(comp);
      comp.connect(ctx.destination);

      this.keyBusInput = input;
      this.musicDuckGain = duckGain;
      this.deHarshFilter = deHarsh;

      if (typeof ctx.createStereoPanner === "function") {
        this.panBusPool = PAN_ZONES.map((z) => {
          const p = ctx.createStereoPanner();
          p.pan.setValueAtTime(z, ctx.currentTime);
          p.connect(input);
          return p;
        });
      }
    }

    if (this.impulsePool.length === 0 && this.ctx) {
      this.impulsePool = this.buildImpulsePool(this.ctx);
    }

    if (!this.pinkNoiseBuffer && this.ctx) {
      // 生成 3 秒无缝粉红噪音循环缓冲，用于柔和细雨与模拟磁带底噪
      const sr = this.ctx.sampleRate;
      const length = sr * 3;
      const fadeLen = Math.floor(sr * 0.15);
      const raw = new Float32Array(length + fadeLen);
      let b0 = 0,
        b1 = 0,
        b2 = 0,
        b3 = 0,
        b4 = 0,
        b5 = 0,
        b6 = 0;
      for (let i = 0; i < raw.length; i++) {
        const white = Math.random() * 2 - 1;
        b0 = 0.99886 * b0 + white * 0.0555179;
        b1 = 0.99332 * b1 + white * 0.0750759;
        b2 = 0.969 * b2 + white * 0.153852;
        b3 = 0.8665 * b3 + white * 0.3104856;
        b4 = 0.55 * b4 + white * 0.5329522;
        b5 = -0.7616 * b5 - white * 0.016898;
        raw[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.055;
        b6 = white * 0.115926;
      }
      const buf = this.ctx.createBuffer(1, length, sr);
      const out = buf.getChannelData(0);
      for (let i = 0; i < fadeLen; i++) {
        const p = i / Math.max(1, fadeLen - 1);
        out[i] =
          raw[length + i] * Math.cos((p * Math.PI) / 2) +
          raw[i] * Math.sin((p * Math.PI) / 2);
      }
      out.set(raw.subarray(fadeLen, length), fadeLen);
      this.pinkNoiseBuffer = buf;
    }

    if (this.storedPack && !this.decodedPack && this.ctx) {
      void this.ensurePackDecoded(this.ctx);
    }

    return this.ctx;
  }

  private pickImpulse(): AudioBuffer | null {
    const n = this.impulsePool.length;
    if (n === 0) return null;
    let idx = Math.floor(Math.random() * n);
    if (idx === this.lastRrIdx && n > 1) {
      idx = (idx + 1 + Math.floor(Math.random() * (n - 1))) % n;
    }
    this.lastRrIdx = idx;
    return this.impulsePool[idx];
  }

  /** 零分配路由到预建 7 通道空间声像母线（连入工作室柔压缩+近场混响总线） */
  private createVoiceOut(ctx: AudioContext, pan: number): AudioNode {
    const dest = this.keyBusInput ?? ctx.destination;
    if (!this.spatialEnabled || this.panBusPool.length === 0) {
      return dest;
    }
    let bestIdx = 3;
    let bestDiff = Infinity;
    for (let i = 0; i < PAN_ZONES.length; i++) {
      const d = Math.abs(PAN_ZONES[i] - pan);
      if (d < bestDiff) {
        bestDiff = d;
        bestIdx = i;
      }
    }
    return this.panBusPool[bestIdx];
  }

  public getCurrentChordName(): string {
    return JAZZ_PROGRESSION[this.chordIndex].name;
  }

  /** 动态力度感应 + 高速防听觉疲劳压缩 */
  private computeVelocityDynamics(): { bright: number; fatigueGain: number } {
    const nowMs = performance.now();
    const delta = this.lastPlayMs > 0 ? nowMs - this.lastPlayMs : 300;
    this.lastPlayMs = nowMs;

    const speed = Math.min(1, Math.max(0, (280 - delta) / 210));
    const bright = 0.92 + speed * 0.18;
    const fatigueGain = 1.0 - speed * 0.2;
    return { bright, fatigueGain };
  }

  /** 按下触底音（Downstroke） */
  public play(kind: KeyKind, mode: SoundMode, volume: number, combo: number, pan = 0) {
    this.notifyKeystrokeForAmbience();
    if (mode === "mute" || volume <= 0.01) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    const now = ctx.currentTime;
    const { bright, fatigueGain } = this.computeVelocityDynamics();
    const gainScale = Math.min(1, Math.max(0.05, volume)) * fatigueGain;
    const out = this.createVoiceOut(ctx, pan);

    switch (mode) {
      case "pack":
        if (!this.playSliceFromPack(ctx, out, now, this.decodedPack, kind, "down", gainScale, 0.032)) {
          this.playModalThockDown(ctx, out, now, kind, gainScale, bright);
        }
        break;
      case "thock":
      case "topre":
      case "panda":
      case "creamy": {
        const pack = this.builtinPacks.get(mode);
        if (!pack) {
          void this.preloadBuiltinPreset(mode);
          if (mode === "topre") {
            this.playModalTopreDown(ctx, out, now, kind, gainScale, bright);
          } else if (mode === "panda") {
            this.playModalTypewriterDown(ctx, out, now, kind, gainScale, bright);
          } else {
            this.playModalThockDown(ctx, out, now, kind, gainScale, bright);
          }
        } else {
          this.playSliceFromPack(ctx, out, now, pack, kind, "down", gainScale, 0.024);
        }
        break;
      }
      case "zen":
        this.playZenWoodblockDown(ctx, out, now, kind, gainScale, bright);
        break;
      case "synth":
        this.playLoFiJazzRhodes(ctx, out, now, kind, gainScale, combo, bright);
        break;
    }

    if (combo > 0 && combo % 50 === 0 && kind !== "backspace") {
      this.playMilestoneChime(ctx, now + 0.018, gainScale * 0.36);
    }
    this.scheduleIdleSuspend();
  }

  /** 松手回弹音（Upstroke — 真实双程轴体顶壳回弹） */
  public playRelease(kind: KeyKind, mode: SoundMode, volume: number, pan = 0) {
    if (!this.keyUpEnabled || mode === "mute" || volume <= 0.01) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    const now = ctx.currentTime;
    const gainScale = Math.min(1, Math.max(0.04, volume));
    const out = this.createVoiceOut(ctx, pan);

    switch (mode) {
      case "pack":
        if (!this.playSliceFromPack(ctx, out, now, this.decodedPack, kind, "up", gainScale * 0.65, 0.032)) {
          this.playModalThockUp(ctx, out, now, kind, gainScale * 0.56);
        }
        break;
      case "thock":
      case "topre":
      case "panda":
      case "creamy": {
        const pack = this.builtinPacks.get(mode);
        const upVol = mode === "panda" ? gainScale * 0.72 : gainScale * 0.76;
        if (
          !pack ||
          !this.playSliceFromPack(ctx, out, now, pack, kind, "up", upVol, 0.024)
        ) {
          // Creamy 等单程录音自动补齐极轻匹配 PBT 顶壳回弹，保证全线双程触感一致
          if (mode === "topre") {
            this.playModalTopreUp(ctx, out, now, kind, gainScale * 0.7);
          } else {
            this.playModalThockUp(ctx, out, now, kind, gainScale * 0.5);
          }
        }
        break;
      }
      case "zen":
        this.playZenWoodblockUp(ctx, out, now, gainScale);
        break;
      case "synth":
        this.playRhodesDamperUp(ctx, out, now, gainScale);
        break;
    }
    this.scheduleIdleSuspend();
  }

  /** 播放真实录音采样切片（内置 4 套 MIT 轴体与用户自定义 Mechvibes 包共用：非重复 Round-Robin + 拟真微音高漂移 + 柔淡出防爆音） */
  private playSliceFromPack(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    pack: DecodedSoundPack | null,
    kind: KeyKind,
    phase: "down" | "up",
    vol: number,
    pitchSpread: number
  ): boolean {
    if (!pack || pack.buffers.length === 0) return false;

    const group = phase === "up" ? pack.up : pack.down;
    let pool: SampleSlice[] =
      kind === "space"
        ? group.space
        : kind === "enter"
          ? group.enter
          : kind === "backspace"
            ? group.backspace
            : group.chars;

    if (pool.length === 0) {
      pool = group.chars;
    }
    if (pool.length === 0) return false;

    const prevIdx = phase === "up" ? this.lastSampleUpIdx : this.lastSampleDownIdx;
    let pickIdx = Math.floor(Math.random() * pool.length);
    if (pool.length > 1 && pickIdx === prevIdx) {
      pickIdx = (pickIdx + 1) % pool.length;
    }
    if (phase === "up") {
      this.lastSampleUpIdx = pickIdx;
    } else {
      this.lastSampleDownIdx = pickIdx;
    }

    const slice = pool[pickIdx];
    const buf = pack.buffers[slice.bufferIdx];
    if (!buf || slice.offsetSec >= buf.duration - 0.005) return false;

    const src = ctx.createBufferSource();
    src.buffer = buf;
    // Klack 同款人性化微音高浮动，消除高频打字时的机械重复感
    const rate = 1 - pitchSpread + Math.random() * pitchSpread * 2;
    src.playbackRate.setValueAtTime(rate, now);

    const g = ctx.createGain();
    const microGain = 0.93 + Math.random() * 0.14;
    const peakGain = Math.min(1.65, vol * 1.05 * pack.gainComp * microGain);
    g.gain.setValueAtTime(0.001, now);
    g.gain.linearRampToValueAtTime(peakGain, now + 0.0015);

    const maxDur = Math.max(0.02, buf.duration - slice.offsetSec);
    const playDur = slice.durationSec ? Math.min(maxDur, slice.durationSec) : maxDur;
    const realDur = playDur / rate;
    const fadeDur = Math.min(0.01, realDur * 0.35);
    const fadeStart = Math.max(now + 0.002, now + realDur - fadeDur);
    g.gain.setValueAtTime(peakGain, fadeStart);
    g.gain.exponentialRampToValueAtTime(0.0008, now + Math.max(0.006, realDur));

    src.connect(g);
    g.connect(out);
    src.start(now, slice.offsetSec, playDur);
    return true;
  }

  /** 并联多峰腔体模态共振辅助器（模拟 PBT 键帽 + 铝定位板 + 空腔反射的真实声学结构） */
  private triggerModalCluster(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    impulse: AudioBuffer,
    modes: { freq: number; q: number; gain: number; decay: number }[],
    pitchScale: number
  ) {
    const src = ctx.createBufferSource();
    src.buffer = impulse;
    src.playbackRate.setValueAtTime(0.95 + Math.random() * 0.1, now);

    for (const m of modes) {
      const bp = ctx.createBiquadFilter();
      bp.type = "bandpass";
      bp.frequency.setValueAtTime(m.freq * pitchScale, now);
      bp.Q.setValueAtTime(m.q, now);

      const g = ctx.createGain();
      g.gain.setValueAtTime(m.gain, now);
      g.gain.exponentialRampToValueAtTime(0.0008, now + m.decay);

      src.connect(bp);
      bp.connect(g);
      g.connect(out);
    }

    src.start(now);
  }

  /**
   * 1. 客制化 POM 麻将轴（Creamy Marble Thock — 三峰腔体模态建模，告别电子底鼓感）
   */
  private playModalThockDown(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const impulse = this.pickImpulse();
    const jitter = (0.95 + Math.random() * 0.1) * bright;
    const isSpace = kind === "space";
    const isBig = kind === "enter" || kind === "backspace";
    const pitchBase = isSpace ? 0.72 : isBig ? 0.86 : 1.0;

    if (impulse) {
      // 3 组真实客制化模态峰：空腔低暖峰 + POM 麻将中频主峰 + 触底微脆瞬态
      this.triggerModalCluster(
        ctx,
        out,
        now,
        impulse,
        [
          { freq: 310 * pitchBase, q: 2.8, gain: vol * (isSpace ? 1.05 : 0.78), decay: 0.032 },
          { freq: 860 * pitchBase, q: 4.2, gain: vol * 0.92, decay: 0.022 },
          { freq: 2350 * pitchBase, q: 2.6, gain: vol * 0.42, decay: 0.011 },
        ],
        jitter
      );
    }

    // 极短极克制的木质/PBT 壳体共振微冲量（绝非电子低音炮正弦扫频）
    const body = ctx.createOscillator();
    body.type = "triangle";
    const f0 = (isSpace ? 148 : isBig ? 175 : 210) * jitter;
    body.frequency.setValueAtTime(f0, now);
    body.frequency.exponentialRampToValueAtTime(f0 * 0.62, now + 0.018);

    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.frequency.setValueAtTime(420, now);

    const bg = ctx.createGain();
    bg.gain.setValueAtTime(vol * (isSpace ? 0.34 : 0.22), now);
    bg.gain.exponentialRampToValueAtTime(0.0008, now + 0.024);

    body.connect(lp);
    lp.connect(bg);
    bg.connect(out);
    body.start(now);
    body.stop(now + 0.028);
  }

  private playModalThockUp(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number
  ) {
    const impulse = this.pickImpulse();
    if (!impulse) return;
    const jitter = 0.95 + Math.random() * 0.1;
    const pitchBase = kind === "space" ? 0.84 : kind === "enter" ? 0.92 : 1.0;

    // 顶壳回弹：更轻盈、频点上移 ~1.35x、干脆短促
    this.triggerModalCluster(
      ctx,
      out,
      now,
      impulse,
      [
        { freq: 520 * pitchBase, q: 3.0, gain: vol * 0.28, decay: 0.016 },
        { freq: 1480 * pitchBase, q: 3.8, gain: vol * 0.42, decay: 0.012 },
        { freq: 3100 * pitchBase, q: 2.4, gain: vol * 0.22, decay: 0.008 },
      ],
      jitter
    );
  }

  /**
   * 2. 静电容 Topre（丝滑胶碗雨滴感 — 8 小时护耳耐听）
   */
  private playModalTopreDown(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const impulse = this.pickImpulse();
    const jitter = (0.96 + Math.random() * 0.08) * bright;
    const pitchBase = kind === "space" ? 0.78 : kind === "backspace" ? 0.88 : 1.0;

    if (impulse) {
      this.triggerModalCluster(
        ctx,
        out,
        now,
        impulse,
        [
          { freq: 245 * pitchBase, q: 2.0, gain: vol * 0.82, decay: 0.034 },
          { freq: 590 * pitchBase, q: 2.6, gain: vol * 0.68, decay: 0.025 },
          { freq: 1280 * pitchBase, q: 1.9, gain: vol * 0.24, decay: 0.014 },
        ],
        jitter
      );
    }

    const dome = ctx.createOscillator();
    dome.type = "sine";
    const f0 = (kind === "space" ? 138 : 182) * jitter;
    dome.frequency.setValueAtTime(f0, now);
    dome.frequency.exponentialRampToValueAtTime(f0 * 0.54, now + 0.026);

    const g = ctx.createGain();
    g.gain.setValueAtTime(vol * 0.2, now);
    g.gain.exponentialRampToValueAtTime(0.0008, now + 0.03);
    dome.connect(g);
    g.connect(out);
    dome.start(now);
    dome.stop(now + 0.034);
  }

  private playModalTopreUp(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number
  ) {
    const impulse = this.pickImpulse();
    if (!impulse) return;
    const jitter = 0.96 + Math.random() * 0.08;
    const pitchBase = kind === "space" ? 0.85 : 1.0;

    // 胶碗柔和回弹噗声
    this.triggerModalCluster(
      ctx,
      out,
      now,
      impulse,
      [
        { freq: 420 * pitchBase, q: 2.2, gain: vol * 0.24, decay: 0.018 },
        { freq: 1020 * pitchBase, q: 2.6, gain: vol * 0.3, decay: 0.013 },
      ],
      jitter
    );
  }

  /**
   * 3. 复古机械打字机（金属撞针 + 铸铁机壳 + 温润回车回位铃）
   */
  private playModalTypewriterDown(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const impulse = this.pickImpulse();
    const jitter = (0.94 + Math.random() * 0.12) * bright;
    const pitchBase = kind === "space" ? 0.78 : 1.0;

    if (impulse) {
      this.triggerModalCluster(
        ctx,
        out,
        now,
        impulse,
        [
          { freq: 440 * pitchBase, q: 3.2, gain: vol * 0.52, decay: 0.024 },
          { freq: 1620 * pitchBase, q: 4.6, gain: vol * 0.72, decay: 0.016 },
          { freq: 3650 * pitchBase, q: 3.4, gain: vol * 0.56, decay: 0.01 },
        ],
        jitter
      );
    }

    if (kind === "enter") {
      // 经典温润双泛音金属铃（带轻柔起音避免数字刺耳）
      [2093.0, 4186.0].forEach((freq, i) => {
        const bell = ctx.createOscillator();
        bell.type = "sine";
        bell.frequency.setValueAtTime(freq, now + 0.014);
        const bg = ctx.createGain();
        bg.gain.setValueAtTime(0.0008, now + 0.014);
        bg.gain.linearRampToValueAtTime(vol * (i === 0 ? 0.18 : 0.055), now + 0.019);
        bg.gain.exponentialRampToValueAtTime(0.0008, now + (i === 0 ? 0.36 : 0.15));
        bell.connect(bg);
        bg.connect(out);
        bell.start(now + 0.014);
        bell.stop(now + 0.38);
      });
    }
  }

  /**
   * 4. 极简禅意木鱼（空腔樟木双模 + 绒槌柔软起音 + 回车空灵小钵）
   */
  private playZenWoodblockDown(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const jitter = (0.97 + Math.random() * 0.06) * (0.95 + (bright - 0.92) * 0.35);
    const freq =
      kind === "space" ? 415 : kind === "backspace" ? 350 : kind === "enter" ? 520 : 495;

    // 主木腔共鸣（3ms 绒槌起音，圆润绝不尖锐）
    const osc = ctx.createOscillator();
    osc.type = "sine";
    osc.frequency.setValueAtTime(freq * jitter, now);
    osc.frequency.exponentialRampToValueAtTime(freq * 0.78 * jitter, now + 0.062);

    const g = ctx.createGain();
    g.gain.setValueAtTime(0.001, now);
    g.gain.linearRampToValueAtTime(vol * 0.36, now + 0.003);
    g.gain.exponentialRampToValueAtTime(0.0008, now + 0.088);
    osc.connect(g);
    g.connect(out);
    osc.start(now);
    osc.stop(now + 0.095);

    const over = ctx.createOscillator();
    over.type = "triangle";
    over.frequency.setValueAtTime(freq * 1.98 * jitter, now);
    const og = ctx.createGain();
    og.gain.setValueAtTime(0.001, now);
    og.gain.linearRampToValueAtTime(vol * 0.09, now + 0.002);
    og.gain.exponentialRampToValueAtTime(0.0008, now + 0.028);
    over.connect(og);
    og.connect(out);
    over.start(now);
    over.stop(now + 0.034);

    if (kind === "enter") {
      const bowl = ctx.createOscillator();
      bowl.type = "sine";
      bowl.frequency.setValueAtTime(1046.5, now + 0.012);
      const bg = ctx.createGain();
      bg.gain.setValueAtTime(0.0008, now + 0.012);
      bg.gain.linearRampToValueAtTime(vol * 0.14, now + 0.025);
      bg.gain.exponentialRampToValueAtTime(0.0008, now + 0.48);
      bowl.connect(bg);
      bg.connect(out);
      bowl.start(now + 0.012);
      bowl.stop(now + 0.5);
    }
  }

  private playZenWoodblockUp(ctx: AudioContext, out: AudioNode, now: number, vol: number) {
    const impulse = this.pickImpulse();
    if (!impulse) return;
    this.triggerModalCluster(
      ctx,
      out,
      now,
      impulse,
      [{ freq: 640, q: 3.5, gain: vol * 0.12, decay: 0.014 }],
      0.96 + Math.random() * 0.08
    );
  }

  /** 温暖复古 Rhodes 电钢琴音色基元（微失谐双琴簧 + 轻微琴键毡垫触感） */
  private triggerRhodesTone(
    ctx: AudioContext,
    out: AudioNode,
    startTime: number,
    freq: number,
    vol: number,
    duration: number,
    bright: number
  ) {
    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.frequency.setValueAtTime(1550 * bright, startTime);
    lp.frequency.exponentialRampToValueAtTime(340, startTime + duration);

    const g = ctx.createGain();
    g.gain.setValueAtTime(0.0008, startTime);
    g.gain.linearRampToValueAtTime(vol, startTime + 0.007);
    g.gain.exponentialRampToValueAtTime(0.0008, startTime + duration);

    const fund = ctx.createOscillator();
    fund.type = "sine";
    fund.frequency.setValueAtTime(freq, startTime);

    const chorus = ctx.createOscillator();
    chorus.type = "sine";
    chorus.frequency.setValueAtTime(freq * 1.003, startTime);
    const chorusGain = ctx.createGain();
    chorusGain.gain.setValueAtTime(0.35, startTime);

    const tine = ctx.createOscillator();
    tine.type = "triangle";
    tine.frequency.setValueAtTime(freq * 2, startTime);
    const tineGain = ctx.createGain();
    tineGain.gain.setValueAtTime(0.16, startTime);
    tineGain.gain.exponentialRampToValueAtTime(0.001, startTime + Math.min(0.065, duration * 0.4));

    fund.connect(lp);
    chorus.connect(chorusGain);
    chorusGain.connect(lp);
    tine.connect(tineGain);
    tineGain.connect(lp);
    lp.connect(g);
    g.connect(out);

    fund.start(startTime);
    chorus.start(startTime);
    tine.start(startTime);
    fund.stop(startTime + duration + 0.02);
    chorus.stop(startTime + duration + 0.02);
    tine.stop(startTime + duration + 0.02);
  }

  /** 5. 生成式 Lo-Fi 爵士电钢琴和弦引擎 */
  private playLoFiJazzRhodes(
    ctx: AudioContext,
    out: AudioNode,
    now: number,
    kind: KeyKind,
    vol: number,
    combo: number,
    bright: number
  ) {
    if (kind === "backspace") {
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.setValueAtTime(140, now);
      osc.frequency.exponentialRampToValueAtTime(86, now + 0.06);
      const g = ctx.createGain();
      g.gain.setValueAtTime(vol * 0.18, now);
      g.gain.exponentialRampToValueAtTime(0.001, now + 0.065);
      osc.connect(g);
      g.connect(out);
      osc.start(now);
      osc.stop(now + 0.07);
      return;
    }

    if (kind === "enter") {
      this.chordIndex = (this.chordIndex + 1) % JAZZ_PROGRESSION.length;
      const chord = JAZZ_PROGRESSION[this.chordIndex];
      this.triggerRhodesTone(ctx, out, now, chord.bass, vol * 0.22, 0.36, bright);
      chord.arp.forEach((f, idx) => {
        this.triggerRhodesTone(ctx, out, now + idx * 0.028, f, vol * 0.15, 0.34, bright);
      });
      return;
    }

    const chord = JAZZ_PROGRESSION[this.chordIndex];

    if (kind === "space") {
      this.triggerRhodesTone(ctx, out, now, chord.bass, vol * 0.26, 0.25, 0.86);
      return;
    }

    const pool = chord.notes;
    const span = pool.length - 1;
    const step = combo % (span * 2);
    const idx = step <= span ? step : span * 2 - step;
    const freq = pool[idx];
    this.triggerRhodesTone(ctx, out, now, freq, vol * 0.2, 0.2, bright);
  }

  private playRhodesDamperUp(ctx: AudioContext, out: AudioNode, now: number, vol: number) {
    const impulse = this.pickImpulse();
    if (!impulse) return;
    this.triggerModalCluster(
      ctx,
      out,
      now,
      impulse,
      [{ freq: 380, q: 1.8, gain: vol * 0.11, decay: 0.015 }],
      0.95 + Math.random() * 0.1
    );
  }

  /**
   * 专注氛围底噪引擎（100% 本地 WebAudio 实时合成：细雨 / 黑胶 / 72 BPM Lo-Fi 轻鼓）
   */
  public setAmbience(mode: AmbienceMode, volume: number) {
    this.ambienceMode = mode;
    this.ambienceVol = Math.min(1, Math.max(0.02, volume));
    this.stopAmbienceNodes();

    if (mode === "off") {
      this.scheduleIdleSuspend();
      return;
    }
    if (this.idleSuspendTimer !== null) {
      window.clearTimeout(this.idleSuspendTimer);
      this.idleSuspendTimer = null;
    }
    const ctx = this.ensureContext();
    if (!ctx) return;

    const master = ctx.createGain();
    master.gain.setValueAtTime(0.0008, ctx.currentTime);
    master.gain.linearRampToValueAtTime(this.ambienceVol, ctx.currentTime + 0.35);
    master.connect(ctx.destination);
    this.ambienceMasterGain = master;

    if (mode === "rain" && this.pinkNoiseBuffer) {
      const src = ctx.createBufferSource();
      src.buffer = this.pinkNoiseBuffer;
      src.loop = true;

      const bp = ctx.createBiquadFilter();
      bp.type = "bandpass";
      bp.frequency.setValueAtTime(980, ctx.currentTime);
      bp.Q.setValueAtTime(0.55, ctx.currentTime);

      const rainGain = ctx.createGain();
      rainGain.gain.setValueAtTime(0.42, ctx.currentTime);

      src.connect(bp);
      bp.connect(rainGain);
      rainGain.connect(master);
      src.start();
      this.ambienceSource = src;
    } else if (mode === "vinyl" && this.pinkNoiseBuffer) {
      const src = ctx.createBufferSource();
      src.buffer = this.pinkNoiseBuffer;
      src.loop = true;

      const lp = ctx.createBiquadFilter();
      lp.type = "lowpass";
      lp.frequency.setValueAtTime(520, ctx.currentTime);

      const humGain = ctx.createGain();
      humGain.gain.setValueAtTime(0.18, ctx.currentTime);

      src.connect(lp);
      lp.connect(humGain);
      humGain.connect(master);
      src.start();
      this.ambienceSource = src;

      this.ambienceTimer = window.setInterval(() => {
        if (!this.ctx || !this.ambienceMasterGain) return;
        const imp = this.pickImpulse();
        if (!imp || Math.random() > 0.38) return;
        const now = this.ctx.currentTime;
        const pop = this.ctx.createBufferSource();
        pop.buffer = imp;
        const hp = this.ctx.createBiquadFilter();
        hp.type = "highpass";
        hp.frequency.setValueAtTime(2200 + Math.random() * 2400, now);
        const pg = this.ctx.createGain();
        pg.gain.setValueAtTime(0.06 + Math.random() * 0.12, now);
        pg.gain.exponentialRampToValueAtTime(0.0008, now + 0.008);
        pop.connect(hp);
        hp.connect(pg);
        pg.connect(this.ambienceMasterGain);
        pop.start(now);
      }, 240);
    } else if (mode === "lofi") {
      if (this.pinkNoiseBuffer) {
        const src = ctx.createBufferSource();
        src.buffer = this.pinkNoiseBuffer;
        src.loop = true;
        const lp = ctx.createBiquadFilter();
        lp.type = "lowpass";
        lp.frequency.setValueAtTime(480, ctx.currentTime);
        const bg = ctx.createGain();
        bg.gain.setValueAtTime(0.12, ctx.currentTime);
        src.connect(lp);
        lp.connect(bg);
        bg.connect(master);
        src.start();
        this.ambienceSource = src;
      }

      this.lofiStep = 0;
      const stepSec = 60 / 72 / 4;
      let nextNoteTime = ctx.currentTime + 0.04;
      this.ambienceTimer = window.setInterval(() => {
        if (!this.ctx || !this.ambienceMasterGain) return;
        const horizon = this.ctx.currentTime + 0.12;
        while (nextNoteTime < horizon) {
          const step = this.lofiStep % 16;
          const noteTime = nextNoteTime + (step % 2 === 1 ? 0.016 : 0);
          this.lofiStep++;
          nextNoteTime += stepSec;

          if (step === 0 || step === 7 || step === 10) {
            const kick = this.ctx.createOscillator();
            kick.type = "sine";
            kick.frequency.setValueAtTime(102, noteTime);
            kick.frequency.exponentialRampToValueAtTime(38, noteTime + 0.11);
            const kg = this.ctx.createGain();
            kg.gain.setValueAtTime(step === 0 ? 0.32 : 0.22, noteTime);
            kg.gain.exponentialRampToValueAtTime(0.001, noteTime + 0.15);
            kick.connect(kg);
            kg.connect(this.ambienceMasterGain);
            kick.start(noteTime);
            kick.stop(noteTime + 0.16);
          }

          const imp = this.pickImpulse();
          if ((step === 4 || step === 12) && imp) {
            const sn = this.ctx.createBufferSource();
            sn.buffer = imp;
            const bp = this.ctx.createBiquadFilter();
            bp.type = "bandpass";
            bp.frequency.setValueAtTime(1450, noteTime);
            bp.Q.setValueAtTime(1.1, noteTime);
            const sg = this.ctx.createGain();
            sg.gain.setValueAtTime(0.17 * (0.88 + Math.random() * 0.17), noteTime);
            sg.gain.exponentialRampToValueAtTime(0.001, noteTime + 0.085);
            sn.connect(bp);
            bp.connect(sg);
            sg.connect(this.ambienceMasterGain);
            sn.start(noteTime);
          }

          if (step % 2 === 0 && imp) {
            const hh = this.ctx.createBufferSource();
            hh.buffer = imp;
            const hp = this.ctx.createBiquadFilter();
            hp.type = "highpass";
            hp.frequency.setValueAtTime(5800, noteTime);
            const hg = this.ctx.createGain();
            hg.gain.setValueAtTime((step % 4 === 0 ? 0.055 : 0.032) * (0.88 + Math.random() * 0.17), noteTime);
            hg.gain.exponentialRampToValueAtTime(0.0008, noteTime + 0.025);
            hh.connect(hp);
            hp.connect(hg);
            hg.connect(this.ambienceMasterGain);
            hh.start(noteTime);
          }
        }
      }, 25);
    }
  }

  public setAmbienceVolume(volume: number) {
    this.ambienceVol = Math.min(1, Math.max(0.02, volume));
    this.syncAmbienceTargetGain(0.08);
  }

  public stopAmbienceNodes() {
    if (this.ambienceBreathTimer !== null) {
      window.clearTimeout(this.ambienceBreathTimer);
      this.ambienceBreathTimer = null;
    }
    this.typingActiveForAmbience = false;
    if (this.idleSuspendTimer !== null) {
      window.clearTimeout(this.idleSuspendTimer);
      this.idleSuspendTimer = null;
    }
    if (this.ambienceTimer !== null) {
      window.clearInterval(this.ambienceTimer);
      this.ambienceTimer = null;
    }
    const oldSource = this.ambienceSource;
    const oldMaster = this.ambienceMasterGain;
    this.ambienceSource = null;
    this.ambienceMasterGain = null;

    if (oldMaster && this.ctx && this.ctx.state === "running") {
      // 70ms 柔化淡出再断流，彻底消除切换或关闭氛围底噪时的瞬态爆音（digital pop）
      const now = this.ctx.currentTime;
      try {
        oldMaster.gain.cancelScheduledValues(now);
        oldMaster.gain.setValueAtTime(Math.max(0.0008, oldMaster.gain.value), now);
        oldMaster.gain.exponentialRampToValueAtTime(0.0008, now + 0.07);
      } catch {
        // ignore
      }
      if (oldSource) {
        try {
          oldSource.stop(now + 0.075);
        } catch {
          // ignore
        }
      }
      window.setTimeout(() => {
        try {
          oldSource?.disconnect();
          oldMaster.disconnect();
        } catch {
          // ignore
        }
      }, 95);
      return;
    }

    if (oldSource) {
      try {
        oldSource.stop();
        oldSource.disconnect();
      } catch {
        // ignore
      }
    }
    if (oldMaster) {
      try {
        oldMaster.disconnect();
      } catch {
        // ignore
      }
    }
  }

  public dispose() {
    this.ambienceMode = "off";
    this.stopAmbienceNodes();
    if (this.deviceChangeListener) {
      try {
        navigator.mediaDevices?.removeEventListener("devicechange", this.deviceChangeListener);
      } catch {
        // ignore
      }
      this.deviceChangeListener = null;
    }
    if (this.ctx) {
      const ctx = this.ctx;
      this.ctx = null;
      this.keyBusInput = null;
      this.musicDuckGain = null;
      this.deHarshFilter = null;
      this.panBusPool = [];
      void ctx.close().catch(() => undefined);
    }
  }

  /** 克制的精密硬件拟音（Earcons）：用耳朵感知锁穿透/静音/模式切换/磁带完成，无需盯屏读小字 */
  public playEarcon(kind: HardwareEarcon, volume: number) {
    if (volume <= 0.01) return;
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const vol = Math.min(0.45, volume * 0.6);

    const tone = (
      freqStart: number,
      freqEnd: number,
      offsetSec: number,
      durSec: number,
      gainScale: number,
      type: OscillatorType = "triangle"
    ) => {
      const t = now + offsetSec;
      const osc = ctx.createOscillator();
      osc.type = type;
      osc.frequency.setValueAtTime(freqStart, t);
      if (freqEnd !== freqStart) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd), t + durSec);
      }
      const g = ctx.createGain();
      g.gain.setValueAtTime(0.0008, t);
      g.gain.linearRampToValueAtTime(Math.max(0.001, vol * gainScale), t + 0.004);
      g.gain.exponentialRampToValueAtTime(0.0008, t + durSec);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + durSec + 0.015);
    };

    switch (kind) {
      case "lock":
        tone(960, 740, 0, 0.028, 0.24, "triangle");
        tone(640, 480, 0.03, 0.036, 0.2, "sine");
        break;
      case "unlock":
        tone(560, 780, 0, 0.026, 0.2, "triangle");
        tone(820, 1080, 0.032, 0.04, 0.22, "sine");
        break;
      case "mute":
        tone(420, 220, 0, 0.055, 0.22, "sine");
        break;
      case "unmute":
        tone(460, 680, 0, 0.05, 0.22, "sine");
        break;
      case "mode_switch":
        tone(720, 620, 0, 0.024, 0.18, "triangle");
        break;
      case "tape_done":
        // 温暖颂钵五度泛音衰减，结束专注时温柔提醒
        tone(392.0, 392.0, 0, 1.35, 0.24, "sine");
        tone(587.33, 587.33, 0.03, 1.15, 0.15, "sine");
        tone(783.99, 783.99, 0.07, 0.85, 0.08, "sine");
        break;
    }
    this.scheduleIdleSuspend(true);
  }

  /** Agent 信号灯轻量化硬件提示音（带平台音高辨识度，克制清脆，适合余耳感知） */
  public playSignalChime(
    kind: "done" | "attention" | "error",
    volume: number,
    pitchRatio = 1.0
  ) {
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const vol = Math.min(0.75, Math.max(0.28, volume * 1.15));
    const p = Math.min(1.4, Math.max(0.8, pitchRatio));

    const tone = (
      freqStart: number,
      freqEnd: number,
      offsetSec: number,
      durSec: number,
      gainScale: number,
      type: OscillatorType = "sine"
    ) => {
      const t = now + offsetSec;
      const osc = ctx.createOscillator();
      osc.type = type;
      osc.frequency.setValueAtTime(freqStart * p, t);
      if (freqEnd !== freqStart) {
        osc.frequency.exponentialRampToValueAtTime(Math.max(40, freqEnd * p), t + durSec);
      }
      const g = ctx.createGain();
      g.gain.setValueAtTime(0.0008, t);
      g.gain.linearRampToValueAtTime(Math.max(0.001, vol * gainScale), t + 0.004);
      g.gain.exponentialRampToValueAtTime(0.0008, t + durSec);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + durSec + 0.02);
    };

    if (kind === "done") {
      // 清润马林巴五度上扬收尾音
      tone(523.25, 523.25, 0, 0.28, 0.30, "sine");
      tone(783.99, 783.99, 0.068, 0.44, 0.34, "sine");
      tone(1567.98, 1567.98, 0.07, 0.16, 0.08, "triangle");
    } else if (kind === "attention") {
      // 清脆硬件双短滴（等待确认 / 提问）
      tone(880, 860, 0, 0.065, 0.32, "triangle");
      tone(1046.5, 1020, 0.098, 0.085, 0.36, "sine");
    } else {
      // 低沉机械双闷响（报错中断）
      tone(240, 195, 0, 0.10, 0.34, "triangle");
      tone(185, 145, 0.115, 0.16, 0.36, "triangle");
    }
    this.scheduleIdleSuspend(true);
  }

  public playGoalReached(volume: number) {
    if (volume <= 0.01) return;
    const ctx = this.ensureContext();
    if (!ctx) return;
    const now = ctx.currentTime;
    const vol = Math.min(0.6, volume);
    [523.25, 659.25, 783.99].forEach((freq, i) => {
      const t = now + i * 0.07;
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, t);
      const g = ctx.createGain();
      g.gain.setValueAtTime(0.0008, t);
      g.gain.linearRampToValueAtTime(vol * 0.22, t + 0.005);
      g.gain.exponentialRampToValueAtTime(0.0008, t + 0.35);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.38);
    });
    this.scheduleIdleSuspend(true);
  }

  private playMilestoneChime(ctx: AudioContext, start: number, vol: number) {
    [587.33, 880.0].forEach((freq, i) => {
      const t = start + i * 0.055;
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, t);
      const g = ctx.createGain();
      g.gain.setValueAtTime(0.0008, t);
      g.gain.linearRampToValueAtTime(vol * 0.24, t + 0.004);
      g.gain.exponentialRampToValueAtTime(0.001, t + 0.24);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.25);
    });
  }
}

export const audioEngine = new KeyAudioEngine();
export type { SoundPackSummary };
