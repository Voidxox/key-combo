export type SoundMode = "thock" | "topre" | "tap" | "zen" | "synth" | "mute";
export type KeyKind = "char" | "enter" | "space" | "backspace";
export type AmbienceMode = "off" | "rain" | "vinyl" | "lofi";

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

class KeyAudioEngine {
  private ctx: AudioContext | null = null;
  private noiseBuffer: AudioBuffer | null = null;
  private pinkNoiseBuffer: AudioBuffer | null = null;
  private lastPlayMs = 0;

  // Lo-Fi 爵士和弦推进状态
  private chordIndex = 0;

  // 专注氛围底噪节点
  private ambienceMode: AmbienceMode = "off";
  private ambienceVol = 0.35;
  private ambienceMasterGain: GainNode | null = null;
  private ambienceSource: AudioBufferSourceNode | null = null;
  private ambienceTimer: number | null = null;
  private idleSuspendTimer: number | null = null;
  private lofiStep = 0;

  private scheduleIdleSuspend() {
    if (this.idleSuspendTimer !== null) {
      window.clearTimeout(this.idleSuspendTimer);
      this.idleSuspendTimer = null;
    }
    if (this.ambienceMode !== "off") return;
    this.idleSuspendTimer = window.setTimeout(() => {
      this.idleSuspendTimer = null;
      if (this.ambienceMode === "off" && this.ctx && this.ctx.state === "running") {
        void this.ctx.suspend();
      }
    }, 20000);
  }

  private ensureContext(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (!this.ctx) {
      const Ctor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor();
    }
    if (this.ctx.state === "suspended") {
      void this.ctx.resume();
    }
    if (!this.noiseBuffer && this.ctx) {
      const sr = this.ctx.sampleRate;
      const length = Math.floor(sr * 0.04);
      const buf = this.ctx.createBuffer(1, length, sr);
      const data = buf.getChannelData(0);
      for (let i = 0; i < length; i++) {
        const decay = Math.pow(1 - i / length, 2.6);
        data[i] = (Math.random() * 2 - 1) * decay;
      }
      this.noiseBuffer = buf;
    }
    if (!this.pinkNoiseBuffer && this.ctx) {
      // 生成 3 秒无缝粉红噪音循环缓冲，用于柔和细雨与模拟磁带底噪
      const sr = this.ctx.sampleRate;
      const length = sr * 3;
      const buf = this.ctx.createBuffer(1, length, sr);
      const out = buf.getChannelData(0);
      let b0 = 0,
        b1 = 0,
        b2 = 0,
        b3 = 0,
        b4 = 0,
        b5 = 0,
        b6 = 0;
      for (let i = 0; i < length; i++) {
        const white = Math.random() * 2 - 1;
        b0 = 0.99886 * b0 + white * 0.0555179;
        b1 = 0.99332 * b1 + white * 0.0750759;
        b2 = 0.969 * b2 + white * 0.153852;
        b3 = 0.8665 * b3 + white * 0.3104856;
        b4 = 0.55 * b4 + white * 0.5329522;
        b5 = -0.7616 * b5 - white * 0.016898;
        out[i] = (b0 + b1 + b2 + b3 + b4 + b5 + b6 + white * 0.5362) * 0.055;
        b6 = white * 0.115926;
      }
      this.pinkNoiseBuffer = buf;
    }
    return this.ctx;
  }

  public getCurrentChordName(): string {
    return JAZZ_PROGRESSION[this.chordIndex].name;
  }

  /** 动态力度感应 + 高速防听觉疲劳压缩 */
  private computeVelocityDynamics(): { bright: number; fatigueGain: number } {
    const nowMs = performance.now();
    const delta = this.lastPlayMs > 0 ? nowMs - this.lastPlayMs : 300;
    this.lastPlayMs = nowMs;

    const speed = Math.min(1, Math.max(0, (300 - delta) / 225));
    const bright = 0.9 + speed * 0.24;
    const fatigueGain = 1.0 - speed * 0.22;
    return { bright, fatigueGain };
  }

  public play(kind: KeyKind, mode: SoundMode, volume: number, combo: number) {
    if (mode === "mute" || volume <= 0.01) return;
    const ctx = this.ensureContext();
    if (!ctx) return;

    const now = ctx.currentTime;
    const { bright, fatigueGain } = this.computeVelocityDynamics();
    const gainScale = Math.min(1, Math.max(0.05, volume)) * fatigueGain;

    switch (mode) {
      case "thock":
        this.playThock(ctx, now, kind, gainScale, bright);
        break;
      case "topre":
        this.playTopre(ctx, now, kind, gainScale, bright);
        break;
      case "tap":
        this.playTypewriter(ctx, now, kind, gainScale, bright);
        break;
      case "zen":
        this.playZenWoodblock(ctx, now, kind, gainScale, bright);
        break;
      case "synth":
        this.playLoFiJazzRhodes(ctx, now, kind, gainScale, combo, bright);
        break;
    }

    if (combo > 0 && combo % 50 === 0 && kind !== "backspace") {
      this.playMilestoneChime(ctx, now + 0.018, gainScale * 0.46);
    }
    this.scheduleIdleSuspend();
  }

  /** 客制化 POM + 铝壳麻将轴 */
  private playThock(ctx: AudioContext, now: number, kind: KeyKind, vol: number, bright: number) {
    const jitter = (0.95 + Math.random() * 0.1) * bright;

    if (this.noiseBuffer) {
      const src = ctx.createBufferSource();
      src.buffer = this.noiseBuffer;
      const filter = ctx.createBiquadFilter();
      filter.type = "bandpass";
      filter.frequency.setValueAtTime(
        (kind === "space" ? 1050 : kind === "backspace" ? 860 : 1640) * jitter,
        now
      );
      filter.Q.setValueAtTime(2.1, now);
      const gain = ctx.createGain();
      gain.gain.setValueAtTime(vol * (kind === "enter" ? 0.56 : 0.43), now);
      gain.gain.exponentialRampToValueAtTime(0.001, now + 0.025);
      src.connect(filter);
      filter.connect(gain);
      gain.connect(ctx.destination);
      src.start(now);
    }

    const osc = ctx.createOscillator();
    osc.type = "sine";
    const baseFreq =
      kind === "space" ? 108 : kind === "enter" ? 120 : kind === "backspace" ? 88 : 144;
    osc.frequency.setValueAtTime(baseFreq * (0.96 + Math.random() * 0.08), now);
    osc.frequency.exponentialRampToValueAtTime(48, now + 0.048);

    const bodyGain = ctx.createGain();
    bodyGain.gain.setValueAtTime(vol * (kind === "space" || kind === "enter" ? 0.68 : 0.5), now);
    bodyGain.gain.exponentialRampToValueAtTime(0.001, now + 0.052);
    osc.connect(bodyGain);
    bodyGain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.058);

    if (kind === "enter") {
      const tick = ctx.createOscillator();
      tick.type = "triangle";
      tick.frequency.setValueAtTime(360, now + 0.024);
      tick.frequency.exponentialRampToValueAtTime(195, now + 0.052);
      const tg = ctx.createGain();
      tg.gain.setValueAtTime(vol * 0.24, now + 0.024);
      tg.gain.exponentialRampToValueAtTime(0.001, now + 0.056);
      tick.connect(tg);
      tg.connect(ctx.destination);
      tick.start(now + 0.024);
      tick.stop(now + 0.06);
    }
  }

  /** 静电容 Topre 软糯胶碗雨滴感（8 小时最护耳耐听） */
  private playTopre(ctx: AudioContext, now: number, kind: KeyKind, vol: number, bright: number) {
    const jitter = (0.96 + Math.random() * 0.08) * bright;

    if (this.noiseBuffer) {
      const src = ctx.createBufferSource();
      src.buffer = this.noiseBuffer;
      const lp = ctx.createBiquadFilter();
      lp.type = "lowpass";
      lp.frequency.setValueAtTime((kind === "space" ? 680 : 940) * jitter, now);
      const g = ctx.createGain();
      g.gain.setValueAtTime(vol * 0.34, now);
      g.gain.exponentialRampToValueAtTime(0.001, now + 0.032);
      src.connect(lp);
      lp.connect(g);
      g.connect(ctx.destination);
      src.start(now);
    }

    const osc = ctx.createOscillator();
    osc.type = "sine";
    const f0 = kind === "space" ? 132 : kind === "enter" ? 156 : kind === "backspace" ? 115 : 185;
    osc.frequency.setValueAtTime(f0 * jitter, now);
    osc.frequency.exponentialRampToValueAtTime(68, now + 0.055);
    const g = ctx.createGain();
    g.gain.setValueAtTime(vol * 0.44, now);
    g.gain.exponentialRampToValueAtTime(0.001, now + 0.06);
    osc.connect(g);
    g.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.065);
  }

  /** 老式机械打字机 + 回车清脆金属叮咚回位铃 */
  private playTypewriter(
    ctx: AudioContext,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const jitter = (0.94 + Math.random() * 0.12) * bright;

    if (this.noiseBuffer) {
      const src = ctx.createBufferSource();
      src.buffer = this.noiseBuffer;
      const hp = ctx.createBiquadFilter();
      hp.type = "bandpass";
      hp.frequency.setValueAtTime((kind === "space" ? 2050 : 3300) * jitter, now);
      hp.Q.setValueAtTime(3.1, now);
      const g = ctx.createGain();
      g.gain.setValueAtTime(vol * 0.5, now);
      g.gain.exponentialRampToValueAtTime(0.001, now + 0.018);
      src.connect(hp);
      hp.connect(g);
      g.connect(ctx.destination);
      src.start(now);
    }

    const strike = ctx.createOscillator();
    strike.type = "square";
    strike.frequency.setValueAtTime((kind === "backspace" ? 410 : 820) * jitter, now);
    strike.frequency.exponentialRampToValueAtTime(220, now + 0.016);
    const sg = ctx.createGain();
    sg.gain.setValueAtTime(vol * 0.13, now);
    sg.gain.exponentialRampToValueAtTime(0.001, now + 0.018);
    strike.connect(sg);
    sg.connect(ctx.destination);
    strike.start(now);
    strike.stop(now + 0.02);

    if (kind === "enter") {
      [2093.0, 4186.0].forEach((freq, i) => {
        const bell = ctx.createOscillator();
        bell.type = "sine";
        bell.frequency.setValueAtTime(freq, now + 0.012);
        const bg = ctx.createGain();
        bg.gain.setValueAtTime(vol * (i === 0 ? 0.24 : 0.08), now + 0.012);
        bg.gain.exponentialRampToValueAtTime(0.0008, now + (i === 0 ? 0.38 : 0.16));
        bell.connect(bg);
        bg.connect(ctx.destination);
        bell.start(now + 0.012);
        bell.stop(now + 0.4);
      });
    }
  }

  /** 极简禅意木鱼（回车带悠远空灵小钵泛音） */
  private playZenWoodblock(
    ctx: AudioContext,
    now: number,
    kind: KeyKind,
    vol: number,
    bright: number
  ) {
    const jitter = (0.97 + Math.random() * 0.06) * (0.94 + (bright - 0.9) * 0.4);
    const freq =
      kind === "space" ? 430 : kind === "backspace" ? 360 : kind === "enter" ? 540 : 515;

    const osc = ctx.createOscillator();
    osc.type = "sine";
    osc.frequency.setValueAtTime(freq * jitter, now);
    osc.frequency.exponentialRampToValueAtTime(freq * 0.74 * jitter, now + 0.065);

    const g = ctx.createGain();
    g.gain.setValueAtTime(vol * 0.42, now);
    g.gain.exponentialRampToValueAtTime(0.001, now + 0.085);
    osc.connect(g);
    g.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.09);

    const over = ctx.createOscillator();
    over.type = "triangle";
    over.frequency.setValueAtTime(freq * 2.1 * jitter, now);
    const og = ctx.createGain();
    og.gain.setValueAtTime(vol * 0.11, now);
    og.gain.exponentialRampToValueAtTime(0.001, now + 0.025);
    over.connect(og);
    og.connect(ctx.destination);
    over.start(now);
    over.stop(now + 0.03);

    if (kind === "enter") {
      const bowl = ctx.createOscillator();
      bowl.type = "sine";
      bowl.frequency.setValueAtTime(1046.5, now + 0.01);
      const bg = ctx.createGain();
      bg.gain.setValueAtTime(vol * 0.16, now + 0.01);
      bg.gain.exponentialRampToValueAtTime(0.0008, now + 0.46);
      bowl.connect(bg);
      bg.connect(ctx.destination);
      bowl.start(now + 0.01);
      bowl.stop(now + 0.48);
    }
  }

  /** 温暖 Rhodes 电钢琴音色基元 */
  private triggerRhodesTone(
    ctx: AudioContext,
    startTime: number,
    freq: number,
    vol: number,
    duration: number,
    bright: number
  ) {
    const lp = ctx.createBiquadFilter();
    lp.type = "lowpass";
    lp.frequency.setValueAtTime(1450 * bright, startTime);
    lp.frequency.exponentialRampToValueAtTime(360, startTime + duration);

    const g = ctx.createGain();
    g.gain.setValueAtTime(0.0008, startTime);
    g.gain.linearRampToValueAtTime(vol, startTime + 0.008);
    g.gain.exponentialRampToValueAtTime(0.0008, startTime + duration);

    // 基音正弦 + 极柔二次谐波三角波，模拟温暖电钢琴琴簧质感
    const fund = ctx.createOscillator();
    fund.type = "sine";
    fund.frequency.setValueAtTime(freq, startTime);

    const tine = ctx.createOscillator();
    tine.type = "triangle";
    tine.frequency.setValueAtTime(freq * 2, startTime);
    const tineGain = ctx.createGain();
    tineGain.gain.setValueAtTime(0.18, startTime);
    tineGain.gain.exponentialRampToValueAtTime(0.001, startTime + Math.min(0.07, duration * 0.4));

    fund.connect(lp);
    tine.connect(tineGain);
    tineGain.connect(lp);
    lp.connect(g);
    g.connect(ctx.destination);

    fund.start(startTime);
    tine.start(startTime);
    fund.stop(startTime + duration + 0.02);
    tine.stop(startTime + duration + 0.02);
  }

  /** 生成式 Lo-Fi 爵士电钢琴和弦引擎（怎么敲都不会走音） */
  private playLoFiJazzRhodes(
    ctx: AudioContext,
    now: number,
    kind: KeyKind,
    vol: number,
    combo: number,
    bright: number
  ) {
    if (kind === "backspace") {
      // 柔和黑胶回拉闷击
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.setValueAtTime(140, now);
      osc.frequency.exponentialRampToValueAtTime(86, now + 0.065);
      const g = ctx.createGain();
      g.gain.setValueAtTime(vol * 0.2, now);
      g.gain.exponentialRampToValueAtTime(0.001, now + 0.07);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(now);
      osc.stop(now + 0.075);
      return;
    }

    if (kind === "enter") {
      // 换行自动推进到下一个爵士和弦并扫拨 3 音温暖琶音
      this.chordIndex = (this.chordIndex + 1) % JAZZ_PROGRESSION.length;
      const chord = JAZZ_PROGRESSION[this.chordIndex];
      this.triggerRhodesTone(ctx, now, chord.bass, vol * 0.24, 0.34, bright);
      chord.arp.forEach((f, idx) => {
        this.triggerRhodesTone(ctx, now + idx * 0.026, f, vol * 0.16, 0.32, bright);
      });
      return;
    }

    const chord = JAZZ_PROGRESSION[this.chordIndex];

    if (kind === "space") {
      // 空格触发低音贝斯根音，形成词间律动托底
      this.triggerRhodesTone(ctx, now, chord.bass, vol * 0.28, 0.24, 0.85);
      return;
    }

    // 字符键：按波形步进在当前和弦和谐音内游走，保持旋律流动性
    const pool = chord.notes;
    const span = pool.length - 1;
    const step = combo % (span * 2);
    const idx = step <= span ? step : span * 2 - step;
    const freq = pool[idx];
    this.triggerRhodesTone(ctx, now, freq, vol * 0.21, 0.18, bright);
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
      // 极轻磁带暖底噪 + 随机有机黑胶细微爆豆声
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
        if (!this.ctx || !this.ambienceMasterGain || !this.noiseBuffer) return;
        if (Math.random() > 0.38) return;
        const now = this.ctx.currentTime;
        const pop = this.ctx.createBufferSource();
        pop.buffer = this.noiseBuffer;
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
      // 72 BPM 极简柔和 Lo-Fi 轻鼓（16分音符步进 ~208ms）+ 轻微暖底噪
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
      const stepMs = Math.round((60000 / 72) / 4); // 72 BPM 16th note
      this.ambienceTimer = window.setInterval(() => {
        if (!this.ctx || !this.ambienceMasterGain) return;
        const step = this.lofiStep % 16;
        this.lofiStep++;
        const now = this.ctx.currentTime;

        // 柔和低音底鼓（第 0、7、10 拍）
        if (step === 0 || step === 7 || step === 10) {
          const kick = this.ctx.createOscillator();
          kick.type = "sine";
          kick.frequency.setValueAtTime(102, now);
          kick.frequency.exponentialRampToValueAtTime(38, now + 0.11);
          const kg = this.ctx.createGain();
          kg.gain.setValueAtTime(step === 0 ? 0.32 : 0.22, now);
          kg.gain.exponentialRampToValueAtTime(0.001, now + 0.15);
          kick.connect(kg);
          kg.connect(this.ambienceMasterGain);
          kick.start(now);
          kick.stop(now + 0.16);
        }

        // 柔和刷子军鼓（第 4、12 拍）
        if ((step === 4 || step === 12) && this.noiseBuffer) {
          const sn = this.ctx.createBufferSource();
          sn.buffer = this.noiseBuffer;
          const bp = this.ctx.createBiquadFilter();
          bp.type = "bandpass";
          bp.frequency.setValueAtTime(1450, now);
          bp.Q.setValueAtTime(1.1, now);
          const sg = this.ctx.createGain();
          sg.gain.setValueAtTime(0.17, now);
          sg.gain.exponentialRampToValueAtTime(0.001, now + 0.085);
          sn.connect(bp);
          bp.connect(sg);
          sg.connect(this.ambienceMasterGain);
          sn.start(now);
        }

        // 轻柔闭镲（偶数拍带微弱摇摆强弱）
        if (step % 2 === 0 && this.noiseBuffer) {
          const hh = this.ctx.createBufferSource();
          hh.buffer = this.noiseBuffer;
          const hp = this.ctx.createBiquadFilter();
          hp.type = "highpass";
          hp.frequency.setValueAtTime(5800, now);
          const hg = this.ctx.createGain();
          hg.gain.setValueAtTime(step % 4 === 0 ? 0.055 : 0.032, now);
          hg.gain.exponentialRampToValueAtTime(0.0008, now + 0.025);
          hh.connect(hp);
          hp.connect(hg);
          hg.connect(this.ambienceMasterGain);
          hh.start(now);
        }
      }, stepMs);
    }
  }

  public setAmbienceVolume(volume: number) {
    this.ambienceVol = Math.min(1, Math.max(0.02, volume));
    if (this.ctx && this.ambienceMasterGain && this.ambienceMode !== "off") {
      this.ambienceMasterGain.gain.setTargetAtTime(this.ambienceVol, this.ctx.currentTime, 0.08);
    }
  }

  public stopAmbienceNodes() {
    if (this.idleSuspendTimer !== null) {
      window.clearTimeout(this.idleSuspendTimer);
      this.idleSuspendTimer = null;
    }
    if (this.ambienceTimer !== null) {
      window.clearInterval(this.ambienceTimer);
      this.ambienceTimer = null;
    }
    if (this.ambienceSource) {
      try {
        this.ambienceSource.stop();
        this.ambienceSource.disconnect();
      } catch {
        // ignore
      }
      this.ambienceSource = null;
    }
    if (this.ambienceMasterGain) {
      try {
        this.ambienceMasterGain.disconnect();
      } catch {
        // ignore
      }
      this.ambienceMasterGain = null;
    }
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
      g.gain.setValueAtTime(vol * 0.22, t);
      g.gain.exponentialRampToValueAtTime(0.0008, t + 0.35);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.38);
    });
  }

  private playMilestoneChime(ctx: AudioContext, start: number, vol: number) {
    [587.33, 880.0].forEach((freq, i) => {
      const t = start + i * 0.055;
      const osc = ctx.createOscillator();
      osc.type = "sine";
      osc.frequency.setValueAtTime(freq, t);
      const g = ctx.createGain();
      g.gain.setValueAtTime(vol * 0.26, t);
      g.gain.exponentialRampToValueAtTime(0.001, t + 0.24);
      osc.connect(g);
      g.connect(ctx.destination);
      osc.start(t);
      osc.stop(t + 0.25);
    });
  }
}

export const audioEngine = new KeyAudioEngine();
