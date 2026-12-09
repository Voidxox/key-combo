/**
 * KeyCombo 歌词金句卡渲染引擎（参考 Apple Music Replay 年度报告视觉语言）
 * 支持 3 套 2x 高清 4:5 竖版版式：
 * - replay : 流光海报（专辑双色流体弥散背景 + 超大海报排版 + 磨砂曲目底卡）
 * - vinyl  : 焦点黑胶（居中悬浮唱片与探出黑胶 + 居中诗集排版）
 * - ticket : 磁带票根（KeyCombo 暖白陶 / 曜石黑机身 + 流光 OLED 屏 + 编码连击印记）
 */

export type LyricQuoteStyle = "replay" | "vinyl" | "ticket";

export interface LyricQuoteLineInput {
  text: string;
  subText?: string;
  dimmed?: boolean;
}

export interface LyricQuoteOptions {
  lines: LyricQuoteLineInput[];
  title: string;
  artist: string;
  album?: string;
  sourceApp?: string;
  timestampSecs?: number;
  coverDataUrl?: string | null;
  primaryHex: string;
  secondaryHex: string;
  lightPrimaryHex?: string;
  theme: "obsidian" | "field";
  style: LyricQuoteStyle;
  combo?: number;
  bestCombo?: number;
  flowSeconds?: number;
}

const FONT_ZH = '"PingFang SC", "HarmonyOS Sans SC", "Microsoft YaHei UI", "Segoe UI", sans-serif';
const FONT_MONO = '"Cascadia Mono", "Consolas", "Microsoft YaHei UI", monospace';

let cachedGrainCanvas: HTMLCanvasElement | null = null;

function roundRect(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  r: number
) {
  ctx.beginPath();
  ctx.moveTo(x + r, y);
  ctx.arcTo(x + w, y, x + w, y + h, r);
  ctx.arcTo(x + w, y + h, x, y + h, r);
  ctx.arcTo(x, y + h, x, y, r);
  ctx.arcTo(x, y, x + w, y, r);
  ctx.closePath();
}

function loadImageSafe(src: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = src;
  });
}

function formatTimestamp(secs?: number): string {
  if (secs === undefined || !Number.isFinite(secs) || secs < 0) return "";
  const s = Math.floor(secs);
  const m = Math.floor(s / 60);
  const rem = s % 60;
  return `${String(m).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.replace(/^#/, "");
  if (clean.length !== 6) return `rgba(251, 113, 133, ${alpha})`;
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) {
    return `rgba(251, 113, 133, ${alpha})`;
  }
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function truncateTextToWidth(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
  if (maxWidth <= 0) return "";
  if (ctx.measureText(text).width <= maxWidth) return text;
  const chars = Array.from(text);
  let low = 0;
  let high = chars.length;
  while (low < high) {
    const mid = Math.ceil((low + high) / 2);
    if (ctx.measureText(`${chars.slice(0, mid).join("")}…`).width <= maxWidth) low = mid;
    else high = mid - 1;
  }
  return low > 0 ? `${chars.slice(0, low).join("")}…` : "…";
}

/** 中英混排智能断行（英文尽量按词换行，中文按字符自然折行） */
function wrapTextLines(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  maxLines: number
): string[] {
  const clean = text.trim();
  if (!clean) return [];
  if (ctx.measureText(clean).width <= maxWidth) return [clean];

  const tokens = clean.match(/[A-Za-z0-9''-]+|\s+|./gu) ?? Array.from(clean);
  const result: string[] = [];
  let current = "";

  for (const tok of tokens) {
    const candidate = current ? current + tok : tok.trimStart();
    if (!candidate) continue;
    if (ctx.measureText(candidate).width <= maxWidth) {
      current = candidate;
    } else if (!current) {
      // 单个超长英文词按字符硬折
      let chunk = "";
      for (const ch of Array.from(tok)) {
        if (ctx.measureText(chunk + ch).width <= maxWidth || !chunk) {
          chunk += ch;
        } else {
          result.push(chunk);
          chunk = ch;
          if (result.length >= maxLines) break;
        }
      }
      current = chunk;
    } else {
      result.push(current.trimEnd());
      current = tok.trimStart();
    }

    if (result.length >= maxLines) {
      result[maxLines - 1] = truncateTextToWidth(ctx, result[maxLines - 1], maxWidth);
      return result.slice(0, maxLines);
    }
  }

  if (current.trim()) {
    if (result.length + 1 > maxLines) {
      result[maxLines - 1] = truncateTextToWidth(ctx, result[maxLines - 1], maxWidth);
    } else {
      result.push(current.trimEnd());
    }
  }

  return result.slice(0, maxLines);
}

/** 细腻胶片颗粒层，消除大面积流体渐变色带，赋予海报印刷质感 */
function drawFilmGrain(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  alpha = 0.04
) {
  if (!cachedGrainCanvas) {
    const c = document.createElement("canvas");
    c.width = 72;
    c.height = 72;
    const gctx = c.getContext("2d");
    if (gctx) {
      const img = gctx.createImageData(72, 72);
      const data = img.data;
      let seed = 1337;
      for (let i = 0; i < data.length; i += 4) {
        seed = (seed * 16807) % 2147483647;
        const v = (seed & 0xff) > 128 ? 255 : 0;
        data[i] = v;
        data[i + 1] = v;
        data[i + 2] = v;
        data[i + 3] = 255;
      }
      gctx.putImageData(img, 0, 0);
    }
    cachedGrainCanvas = c;
  }
  const pat = ctx.createPattern(cachedGrainCanvas, "repeat");
  if (!pat) return;
  ctx.save();
  ctx.globalAlpha = alpha;
  ctx.fillStyle = pat;
  ctx.fillRect(x, y, w, h);
  ctx.restore();
}

function drawArtworkFallback(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  size: number,
  radius: number,
  primaryHex: string,
  secondaryHex: string
) {
  ctx.save();
  roundRect(ctx, x, y, size, size, radius);
  ctx.clip();

  const grad = ctx.createLinearGradient(x, y, x + size, y + size);
  grad.addColorStop(0, primaryHex);
  grad.addColorStop(0.6, secondaryHex);
  grad.addColorStop(1, "#181826");
  ctx.fillStyle = grad;
  ctx.fillRect(x, y, size, size);

  const cx = x + size / 2;
  const cy = y + size / 2;
  ctx.strokeStyle = "rgba(255,255,255,0.22)";
  ctx.lineWidth = 1;
  ctx.beginPath();
  ctx.arc(cx, cy, size * 0.32, 0, Math.PI * 2);
  ctx.stroke();

  ctx.fillStyle = "rgba(11,12,16,0.55)";
  ctx.beginPath();
  ctx.arc(cx, cy, size * 0.11, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
}

function drawArtwork(
  ctx: CanvasRenderingContext2D,
  img: HTMLImageElement | null,
  x: number,
  y: number,
  size: number,
  radius: number,
  primaryHex: string,
  secondaryHex: string
) {
  ctx.save();
  ctx.shadowColor = "rgba(0,0,0,0.45)";
  ctx.shadowBlur = 18;
  ctx.shadowOffsetY = 6;
  roundRect(ctx, x, y, size, size, radius);
  ctx.fillStyle = "#111216";
  ctx.fill();
  ctx.restore();

  if (img) {
    ctx.save();
    roundRect(ctx, x, y, size, size, radius);
    ctx.clip();
    // 居中裁剪为正方形防止非 1:1 封面变形
    const side = Math.min(img.width, img.height);
    const sx = (img.width - side) / 2;
    const sy = (img.height - side) / 2;
    ctx.drawImage(img, sx, sy, side, side, x, y, size, size);
    ctx.restore();
  } else {
    drawArtworkFallback(ctx, x, y, size, radius, primaryHex, secondaryHex);
  }

  ctx.save();
  roundRect(ctx, x, y, size, size, radius);
  ctx.strokeStyle = "rgba(255,255,255,0.22)";
  ctx.lineWidth = 1;
  ctx.stroke();
  ctx.restore();
}

function buildFlowMoodBadge(combo?: number, bestCombo?: number, flowSeconds?: number): string {
  const best = Math.max(combo ?? 0, bestCombo ?? 0);
  const hour = new Date().getHours();
  const timeWord = hour >= 22 || hour < 5 ? "深夜心流" : hour < 12 ? "晨间编码" : "专注节律";
  if (best >= 30) {
    return `×${best} 连击 · ${timeWord}`;
  }
  if ((flowSeconds ?? 0) >= 60) {
    const mins = Math.floor((flowSeconds ?? 0) / 60);
    return `已专注 ${mins} 分钟 · ${timeWord}`;
  }
  return `KeyCombo · ${timeWord}`;
}

export function formatLyricQuoteText(
  lines: LyricQuoteLineInput[],
  title: string,
  artist: string
): string {
  const mainBody = lines
    .map((l) => l.text.trim())
    .filter(Boolean)
    .join("\n");
  const subBody = lines
    .map((l) => l.subText?.trim() ?? "")
    .filter(Boolean)
    .join("\n");
  const sourcePart = artist.trim() ? `${title.trim()} · ${artist.trim()}` : title.trim();
  const parts = [`「${mainBody}」`];
  if (subBody) parts.push(subBody);
  if (sourcePart) parts.push(`—— ${sourcePart}`);
  return parts.join("\n");
}

export async function copyLyricQuoteText(
  lines: LyricQuoteLineInput[],
  title: string,
  artist: string
): Promise<boolean> {
  const text = formatLyricQuoteText(lines, title, artist);
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // fallback below
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.style.position = "fixed";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.select();
    const ok = document.execCommand("copy");
    document.body.removeChild(ta);
    return ok;
  } catch {
    return false;
  }
}

interface LayoutLyricBlock {
  mainLines: { text: string; dimmed: boolean }[];
  subLines: string[];
  mainFontSize: number;
  mainLineHeight: number;
  subFontSize: number;
  subLineHeight: number;
  totalHeight: number;
}

function measureLyricBlock(
  ctx: CanvasRenderingContext2D,
  lines: LyricQuoteLineInput[],
  maxWidth: number,
  maxBlockHeight: number,
  baseFontSize: number
): LayoutLyricBlock {
  const cleaned = lines.filter((l) => l.text.trim().length > 0).slice(0, 4);
  const totalChars = cleaned.reduce((acc, l) => acc + l.text.length, 0);
  let fontSize = baseFontSize;
  if (cleaned.length >= 4 || totalChars > 72) fontSize = Math.max(18, baseFontSize - 6);
  else if (cleaned.length === 3 || totalChars > 46) fontSize = Math.max(20, baseFontSize - 4);
  else if (cleaned.length === 2 || totalChars > 26) fontSize = Math.max(22, baseFontSize - 2);

  for (let attempt = 0; attempt < 5; attempt++) {
    const mainLineHeight = Math.round(fontSize * 1.44);
    const subFontSize = Math.max(12, Math.round(fontSize * 0.56));
    const subLineHeight = Math.round(subFontSize * 1.48);

    ctx.font = `800 ${fontSize}px ${FONT_ZH}`;
    const mainLines: { text: string; dimmed: boolean }[] = [];
    for (const item of cleaned) {
      const wrapped = wrapTextLines(ctx, item.text, maxWidth, cleaned.length === 1 ? 4 : 2);
      for (const w of wrapped) {
        mainLines.push({ text: w, dimmed: Boolean(item.dimmed) });
      }
    }

    ctx.font = `500 ${subFontSize}px ${FONT_ZH}`;
    const subTexts = cleaned.map((l) => l.subText?.trim() ?? "").filter(Boolean);
    const subLines: string[] = [];
    if (subTexts.length > 0) {
      const joinedSub = subTexts.join(" / ");
      const wrappedSub = wrapTextLines(ctx, joinedSub, maxWidth, cleaned.length <= 2 ? 3 : 2);
      subLines.push(...wrappedSub);
    }

    const totalHeight =
      mainLines.length * mainLineHeight +
      (subLines.length > 0 ? 14 + subLines.length * subLineHeight : 0);

    if (totalHeight <= maxBlockHeight || fontSize <= 16) {
      return {
        mainLines,
        subLines,
        mainFontSize: fontSize,
        mainLineHeight,
        subFontSize,
        subLineHeight,
        totalHeight,
      };
    }
    fontSize -= 2;
  }

  return {
    mainLines: cleaned.map((l) => ({ text: l.text, dimmed: Boolean(l.dimmed) })),
    subLines: [],
    mainFontSize: 18,
    mainLineHeight: 26,
    subFontSize: 12,
    subLineHeight: 18,
    totalHeight: cleaned.length * 26,
  };
}

/**
 * 渲染 2x 高清 4:5 竖版 Apple Music 年度报告风歌词金句卡（840×1050 PNG）并写入剪贴板
 */
export async function exportLyricQuoteCard(
  options: LyricQuoteOptions
): Promise<"copied" | "downloaded"> {
  const validLines = options.lines.filter((l) => l.text.trim().length > 0).slice(0, 4);
  if (validLines.length === 0) {
    throw new Error("没有可导出的歌词内容");
  }

  const scale = 2;
  const W = 420;
  const H = 525;
  const canvas = document.createElement("canvas");
  canvas.width = W * scale;
  canvas.height = H * scale;

  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas context unavailable");
  ctx.scale(scale, scale);

  const coverImg = options.coverDataUrl ? await loadImageSafe(options.coverDataUrl) : null;
  const primary = options.primaryHex || "#fb7185";
  const secondary = options.secondaryHex || "#a855f7";
  const tsText = formatTimestamp(options.timestampSecs);
  const now = new Date();
  const shortDate = `${String(now.getMonth() + 1).padStart(2, "0")}.${String(now.getDate()).padStart(2, "0")}`;
  const fullDate = `${now.getFullYear()}.${shortDate}`;

  if (options.style === "replay") {
    // ===== A · 流光海报（Apple Music Replay 经典风格）=====
    ctx.save();
    roundRect(ctx, 0, 0, W, H, 28);
    ctx.clip();

    const baseGrad = ctx.createLinearGradient(0, 0, W * 0.45, H);
    baseGrad.addColorStop(0, "#1c122e");
    baseGrad.addColorStop(0.55, "#110e1d");
    baseGrad.addColorStop(1, "#090b14");
    ctx.fillStyle = baseGrad;
    ctx.fillRect(0, 0, W, H);

    // 3 层液态专辑弥散流光
    const g1 = ctx.createRadialGradient(W * 0.14, H * 0.08, 12, W * 0.14, H * 0.08, W * 0.92);
    g1.addColorStop(0, hexToRgba(primary, 0.86));
    g1.addColorStop(0.55, hexToRgba(primary, 0.24));
    g1.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g1;
    ctx.fillRect(0, 0, W, H);

    const g2 = ctx.createRadialGradient(W * 0.92, H * 0.28, 10, W * 0.92, H * 0.28, W * 0.88);
    g2.addColorStop(0, hexToRgba(secondary, 0.78));
    g2.addColorStop(0.55, hexToRgba(secondary, 0.2));
    g2.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g2;
    ctx.fillRect(0, 0, W, H);

    const g3 = ctx.createRadialGradient(W * 0.58, H * 0.96, 10, W * 0.58, H * 0.96, W * 0.8);
    g3.addColorStop(0, hexToRgba(primary, 0.42));
    g3.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g3;
    ctx.fillRect(0, 0, W, H);

    drawFilmGrain(ctx, 0, 0, W, H, 0.042);

    // 顶栏胶囊 + 时间戳
    const pillText = "听歌金句";
    ctx.font = `600 12px ${FONT_ZH}`;
    const pillW = Math.ceil(ctx.measureText(pillText).width) + 34;
    roundRect(ctx, 28, 26, pillW, 26, 13);
    ctx.fillStyle = "rgba(255,255,255,0.14)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.20)";
    ctx.lineWidth = 1;
    ctx.stroke();

    ctx.fillStyle = "#ffffff";
    ctx.shadowColor = primary;
    ctx.shadowBlur = 8;
    ctx.beginPath();
    ctx.arc(42, 39, 3.8, 0, Math.PI * 2);
    ctx.fill();
    ctx.shadowBlur = 0;

    ctx.fillStyle = "rgba(255,255,255,0.95)";
    ctx.fillText(pillText, 52, 43.5);

    if (tsText) {
      ctx.textAlign = "right";
      ctx.fillStyle = "rgba(255,255,255,0.74)";
      ctx.font = `600 12px ${FONT_MONO}`;
      ctx.fillText(tsText, W - 28, 43);
      ctx.textAlign = "left";
    }

    // 中部超大海报排版歌词
    const block = measureLyricBlock(ctx, validLines, W - 56, 280, 29);
    const centerAreaTop = 82;
    const centerAreaH = 310;
    const startY = centerAreaTop + Math.max(16, (centerAreaH - block.totalHeight - 26) / 2);

    ctx.fillStyle = "rgba(255,255,255,0.34)";
    ctx.font = '700 44px Georgia, serif';
    ctx.fillText("“", 26, startY + 12);

    let y = startY + 26 + block.mainFontSize;
    for (const line of block.mainLines) {
      ctx.save();
      ctx.font = `${line.dimmed ? "700" : "800"} ${block.mainFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = line.dimmed ? "rgba(255,255,255,0.56)" : "#ffffff";
      if (!line.dimmed) {
        ctx.shadowColor = "rgba(0,0,0,0.26)";
        ctx.shadowBlur = 14;
        ctx.shadowOffsetY = 3;
      }
      ctx.fillText(line.text, 28, y);
      ctx.restore();
      y += block.mainLineHeight;
    }

    if (block.subLines.length > 0) {
      y += 10;
      ctx.font = `500 ${block.subFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = "rgba(255,255,255,0.72)";
      for (const sLine of block.subLines) {
        ctx.fillText(sLine, 28, y);
        y += block.subLineHeight;
      }
    }

    // 底部磨砂玻璃曲目条
    const footX = 24;
    const footY = H - 96;
    const footW = W - 48;
    const footH = 72;
    roundRect(ctx, footX, footY, footW, footH, 16);
    ctx.fillStyle = "rgba(10, 11, 18, 0.42)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.16)";
    ctx.lineWidth = 1;
    ctx.stroke();

    drawArtwork(ctx, coverImg, footX + 11, footY + 11, 50, 10, primary, secondary);

    const textX = footX + 73;
    const dateW = 46;
    const textMaxW = footX + footW - 16 - dateW - textX;

    ctx.fillStyle = "#ffffff";
    ctx.font = `700 15px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, options.title || "未知曲目", textMaxW), textX, footY + 33);

    const subMeta = options.album
      ? `${options.artist || "未知歌手"} · ${options.album}`
      : options.artist || options.sourceApp || "KeyCombo";
    ctx.fillStyle = "rgba(255,255,255,0.70)";
    ctx.font = `500 12px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, subMeta, textMaxW), textX, footY + 53);

    ctx.textAlign = "right";
    ctx.fillStyle = "rgba(255,255,255,0.58)";
    ctx.font = `500 11.5px ${FONT_MONO}`;
    ctx.fillText(shortDate, footX + footW - 14, footY + 41);
    ctx.textAlign = "left";

    // 顶部玻璃高光细边
    roundRect(ctx, 0.5, 0.5, W - 1, H - 1, 28);
    ctx.strokeStyle = "rgba(255,255,255,0.20)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.restore();
  } else if (options.style === "vinyl") {
    // ===== B · 焦点黑胶（居中黑胶唱片画报风）=====
    ctx.save();
    roundRect(ctx, 0, 0, W, H, 28);
    ctx.clip();

    const baseGrad = ctx.createLinearGradient(0, 0, 0, H);
    baseGrad.addColorStop(0, "#161320");
    baseGrad.addColorStop(1, "#0b0c12");
    ctx.fillStyle = baseGrad;
    ctx.fillRect(0, 0, W, H);

    const topAura = ctx.createRadialGradient(W * 0.5, 118, 12, W * 0.5, 118, 220);
    topAura.addColorStop(0, hexToRgba(primary, 0.54));
    topAura.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = topAura;
    ctx.fillRect(0, 0, W, H);

    const botAura = ctx.createRadialGradient(W * 0.5, H - 40, 12, W * 0.5, H - 40, 220);
    botAura.addColorStop(0, hexToRgba(secondary, 0.34));
    botAura.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = botAura;
    ctx.fillRect(0, 0, W, H);

    drawFilmGrain(ctx, 0, 0, W, H, 0.038);

    // 居中探出黑胶唱片 + 专辑封面
    const coverSize = 114;
    const coverX = W / 2 - 76;
    const coverY = 46;
    const discR = 52;
    const discCx = coverX + coverSize + 10;
    const discCy = coverY + coverSize / 2;

    ctx.save();
    ctx.shadowColor = "rgba(0,0,0,0.6)";
    ctx.shadowBlur = 20;
    ctx.shadowOffsetY = 8;
    ctx.beginPath();
    ctx.arc(discCx, discCy, discR, 0, Math.PI * 2);
    ctx.fillStyle = "#141418";
    ctx.fill();
    ctx.restore();

    ctx.strokeStyle = "rgba(255,255,255,0.12)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.arc(discCx, discCy, discR, 0, Math.PI * 2);
    ctx.stroke();
    for (const r of [42, 33, 25]) {
      ctx.strokeStyle = "rgba(255,255,255,0.06)";
      ctx.beginPath();
      ctx.arc(discCx, discCy, r, 0, Math.PI * 2);
      ctx.stroke();
    }
    ctx.fillStyle = primary;
    ctx.beginPath();
    ctx.arc(discCx, discCy, 16, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = "#0b0c12";
    ctx.beginPath();
    ctx.arc(discCx, discCy, 5, 0, Math.PI * 2);
    ctx.fill();

    drawArtwork(ctx, coverImg, coverX, coverY, coverSize, 14, primary, secondary);

    // 柔光短分隔条
    const divGrad = ctx.createLinearGradient(W / 2 - 22, 0, W / 2 + 22, 0);
    divGrad.addColorStop(0, "rgba(255,255,255,0)");
    divGrad.addColorStop(0.5, primary);
    divGrad.addColorStop(1, "rgba(255,255,255,0)");
    ctx.fillStyle = divGrad;
    roundRect(ctx, W / 2 - 22, 188, 44, 3, 1.5);
    ctx.fill();

    // 居中诗集排版
    const block = measureLyricBlock(ctx, validLines, W - 64, 210, 24);
    const startY = 206 + Math.max(10, (216 - block.totalHeight) / 2);
    ctx.textAlign = "center";
    let y = startY + block.mainFontSize;
    for (const line of block.mainLines) {
      ctx.font = `${line.dimmed ? "600" : "700"} ${block.mainFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = line.dimmed ? "rgba(255,255,255,0.55)" : "#ffffff";
      ctx.fillText(line.text, W / 2, y);
      y += block.mainLineHeight;
    }
    if (block.subLines.length > 0) {
      y += 10;
      ctx.font = `500 ${block.subFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = "rgba(255,255,255,0.62)";
      for (const sLine of block.subLines) {
        ctx.fillText(sLine, W / 2, y);
        y += block.subLineHeight;
      }
    }

    // 底部极简信息
    ctx.strokeStyle = "rgba(255,255,255,0.10)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(32, H - 82);
    ctx.lineTo(W - 32, H - 82);
    ctx.stroke();

    ctx.fillStyle = "rgba(255,255,255,0.95)";
    ctx.font = `700 15px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, options.title || "未知曲目", W - 64), W / 2, H - 54);

    const stampParts = [options.artist, tsText, "KeyCombo 编码伴音"].filter(Boolean);
    ctx.fillStyle = "rgba(255,255,255,0.56)";
    ctx.font = `500 11.5px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, stampParts.join(" · "), W - 64), W / 2, H - 32);
    ctx.textAlign = "left";

    roundRect(ctx, 0.5, 0.5, W - 1, H - 1, 28);
    ctx.strokeStyle = "rgba(255,255,255,0.16)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.restore();
  } else {
    // ===== C · 磁带票根（OP-1 / 曜石黑双材质机身 × Replay 流光屏）=====
    const isField = options.theme === "field";
    ctx.save();
    roundRect(ctx, 0, 0, W, H, 28);
    ctx.clip();

    const chassisGrad = ctx.createLinearGradient(0, 0, 0, H);
    if (isField) {
      chassisGrad.addColorStop(0, "#f7f5ef");
      chassisGrad.addColorStop(1, "#e5e2d8");
    } else {
      chassisGrad.addColorStop(0, "#262a35");
      chassisGrad.addColorStop(1, "#14161e");
    }
    ctx.fillStyle = chassisGrad;
    ctx.fillRect(0, 0, W, H);

    // 内嵌流光 OLED 屏
    const sx = 18;
    const sy = 18;
    const sw = W - 36;
    const sh = H - 64;
    ctx.save();
    roundRect(ctx, sx, sy, sw, sh, 18);
    ctx.clip();

    ctx.fillStyle = "#0b0c12";
    ctx.fillRect(sx, sy, sw, sh);

    const a1 = ctx.createRadialGradient(sx + sw * 0.88, sy + sh * 0.12, 10, sx + sw * 0.88, sy + sh * 0.12, sw * 0.85);
    a1.addColorStop(0, hexToRgba(primary, 0.54));
    a1.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = a1;
    ctx.fillRect(sx, sy, sw, sh);

    const a2 = ctx.createRadialGradient(sx + sw * 0.1, sy + sh * 0.88, 10, sx + sw * 0.1, sy + sh * 0.88, sw * 0.8);
    a2.addColorStop(0, hexToRgba(secondary, 0.38));
    a2.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = a2;
    ctx.fillRect(sx, sy, sw, sh);

    drawFilmGrain(ctx, sx, sy, sw, sh, 0.036);

    // 屏顶栏
    ctx.fillStyle = "rgba(255,255,255,0.68)";
    ctx.font = `600 11.5px ${FONT_ZH}`;
    ctx.fillText(tsText ? `听歌金句 · ${tsText}` : "听歌金句", sx + 22, sy + 34);

    ctx.textAlign = "right";
    ctx.fillStyle = "rgba(255,255,255,0.56)";
    ctx.font = `500 11px ${FONT_MONO}`;
    ctx.fillText(fullDate, sx + sw - 22, sy + 34);
    ctx.textAlign = "left";

    // 左侧渐变音轨竖条 + 歌词正文
    const block = measureLyricBlock(ctx, validLines, sw - 64, 248, 25);
    const bodyTop = sy + 62 + Math.max(12, (286 - block.totalHeight) / 2);

    const railGrad = ctx.createLinearGradient(0, bodyTop, 0, bodyTop + block.totalHeight);
    railGrad.addColorStop(0, primary);
    railGrad.addColorStop(1, secondary);
    ctx.fillStyle = railGrad;
    roundRect(ctx, sx + 22, bodyTop + 4, 4, Math.max(28, block.totalHeight - 8), 2);
    ctx.fill();

    let y = bodyTop + block.mainFontSize;
    for (const line of block.mainLines) {
      ctx.font = `${line.dimmed ? "600" : "700"} ${block.mainFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = line.dimmed ? "rgba(255,255,255,0.55)" : "#ffffff";
      ctx.fillText(line.text, sx + 38, y);
      y += block.mainLineHeight;
    }
    if (block.subLines.length > 0) {
      y += 10;
      ctx.font = `500 ${block.subFontSize}px ${FONT_ZH}`;
      ctx.fillStyle = "rgba(255,255,255,0.66)";
      for (const sLine of block.subLines) {
        ctx.fillText(sLine, sx + 38, y);
        y += block.subLineHeight;
      }
    }

    // 屏底虚线分隔 + 专辑封面信息
    const metaY = sy + sh - 74;
    ctx.save();
    ctx.setLineDash([4, 4]);
    ctx.strokeStyle = "rgba(255,255,255,0.16)";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(sx + 20, metaY);
    ctx.lineTo(sx + sw - 20, metaY);
    ctx.stroke();
    ctx.restore();

    drawArtwork(ctx, coverImg, sx + 20, metaY + 14, 44, 9, primary, secondary);
    const mx = sx + 76;
    const mMaxW = sx + sw - 20 - mx;
    ctx.fillStyle = "#ffffff";
    ctx.font = `700 14px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, options.title || "未知曲目", mMaxW), mx, metaY + 33);

    const metaSub = [options.artist, options.sourceApp].filter(Boolean).join(" · ") || "KeyCombo";
    ctx.fillStyle = "rgba(255,255,255,0.64)";
    ctx.font = `500 11.5px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, metaSub, mMaxW), mx, metaY + 52);

    ctx.restore();

    // OLED 内边框
    roundRect(ctx, sx, sy, sw, sh, 18);
    ctx.strokeStyle = isField ? "rgba(24,24,27,0.14)" : "rgba(255,255,255,0.10)";
    ctx.lineWidth = 1;
    ctx.stroke();

    // 机身底边签名与实时编码心流印记
    const footBaseline = H - 19;
    ctx.fillStyle = isField ? "#52525b" : "#a1a1aa";
    ctx.font = `700 11px ${FONT_ZH}`;
    ctx.fillText("KeyCombo 节律", 24, footBaseline);

    const mood = buildFlowMoodBadge(options.combo, options.bestCombo, options.flowSeconds);
    ctx.textAlign = "right";
    ctx.fillStyle = isField ? (options.lightPrimaryHex || "#ff5500") : primary;
    ctx.font = `700 11px ${FONT_ZH}`;
    ctx.fillText(mood, W - 24, footBaseline);
    ctx.textAlign = "left";

    // 外壳描边
    roundRect(ctx, 0.5, 0.5, W - 1, H - 1, 28);
    ctx.strokeStyle = isField ? "rgba(24,24,27,0.12)" : "rgba(255,255,255,0.12)";
    ctx.lineWidth = 1;
    ctx.stroke();
    ctx.restore();
  }

  const blob = await new Promise<Blob>((resolve, reject) => {
    canvas.toBlob((b) => (b ? resolve(b) : reject(new Error("toBlob failed"))), "image/png");
  });

  try {
    if (navigator.clipboard && typeof ClipboardItem !== "undefined") {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      return "copied";
    }
  } catch {
    // fallback to download
  }

  const safeName = (options.title || "lyric")
    .replace(/[\\/:*?"<>|]+/g, "")
    .trim()
    .slice(0, 24);
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `keycombo-金句-${safeName || shortDate}.png`;
  a.click();
  URL.revokeObjectURL(url);
  return "downloaded";
}
