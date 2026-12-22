import {
  computeCodingFocusPct,
  formatShortCount,
  getTopCodingTracks,
  type DailyRecord,
  type DaySummary,
} from "./statsStore";

const FONT_ZH = '"PingFang SC", "HarmonyOS Sans SC", "Microsoft YaHei UI", "Segoe UI", sans-serif';
const FONT_NUM = '"Segoe UI Variable Display", "Microsoft YaHei UI", "Segoe UI", sans-serif';
const FONT_MONO = '"Cascadia Mono", "Consolas", "Microsoft YaHei UI", monospace';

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

function hexToRgba(hex: string, alpha: number): string {
  const clean = hex.replace(/^#/, "");
  if (clean.length !== 6) return `rgba(255, 85, 0, ${alpha})`;
  const r = parseInt(clean.slice(0, 2), 16);
  const g = parseInt(clean.slice(2, 4), 16);
  const b = parseInt(clean.slice(4, 6), 16);
  if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) {
    return `rgba(255, 85, 0, ${alpha})`;
  }
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function loadImageSafe(src: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = src;
  });
}

function truncateTextToWidth(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string {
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

function formatFlowDurationZh(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  if (s < 60) return `${s}秒`;
  const mins = Math.floor(s / 60);
  if (mins < 60) return `${mins}分钟`;
  const h = Math.floor(mins / 60);
  const rem = mins % 60;
  return rem > 0 ? `${h}小时${rem}分` : `${h}小时`;
}

/**
 * 渲染 2x 高分 OP-1 / Obsidian 双材质中文「每日节律卡」（含双色氛围光、24H/7D 节律图、提速曲目与防错配封面）并写入剪贴板
 */
export async function exportDailyShareCard(
  today: DailyRecord,
  week: DaySummary[],
  coverDataUrl?: string | null,
  accentHex = "#ff5500",
  currentMediaTrack?: { title: string; artist: string } | null,
  theme: "obsidian" | "field" = "obsidian"
): Promise<"copied" | "downloaded"> {
  const topTrack = getTopCodingTracks(today, 1)[0] ?? null;
  const hasBgmBanner = Boolean(topTrack);

  const scale = 2;
  const W = 720;
  const H = hasBgmBanner ? 468 : 384;
  const canvas = document.createElement("canvas");
  canvas.width = W * scale;
  canvas.height = H * scale;

  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas context unavailable");
  ctx.scale(scale, scale);

  // 1. 跟随当前材质主题的外壳底板（曜石黑阳极氧化金属 / 暖白陶磨砂陶瓷）
  const bg = ctx.createLinearGradient(0, 0, 0, H);
  if (theme === "field") {
    bg.addColorStop(0, "#f6f5f0");
    bg.addColorStop(1, "#dddad2");
  } else {
    bg.addColorStop(0, "#252934");
    bg.addColorStop(1, "#14161e");
  }
  roundRect(ctx, 0, 0, W, H, 24);
  ctx.fillStyle = bg;
  ctx.fill();
  ctx.strokeStyle = theme === "field" ? "rgba(24,24,27,0.12)" : "rgba(255,255,255,0.12)";
  ctx.lineWidth = 1;
  ctx.stroke();

  // 2. 内嵌深黑 OLED 面板 + 双角氛围微流光
  roundRect(ctx, 18, 18, W - 36, H - 36, 16);
  ctx.fillStyle = "#0b0c10";
  ctx.fill();
  ctx.save();
  ctx.clip();
  const auraTop = ctx.createRadialGradient(130, 62, 10, 130, 62, 340);
  auraTop.addColorStop(0, hexToRgba(accentHex, 0.16));
  auraTop.addColorStop(1, "rgba(11,12,16,0)");
  ctx.fillStyle = auraTop;
  ctx.fillRect(18, 18, W - 36, H - 36);

  const auraBottom = ctx.createRadialGradient(W - 110, H - 60, 10, W - 110, H - 60, 280);
  auraBottom.addColorStop(0, hexToRgba(accentHex, 0.09));
  auraBottom.addColorStop(1, "rgba(11,12,16,0)");
  ctx.fillStyle = auraBottom;
  ctx.fillRect(18, 18, W - 36, H - 36);
  ctx.restore();

  roundRect(ctx, 18, 18, W - 36, H - 36, 16);
  ctx.strokeStyle = "rgba(255,255,255,0.09)";
  ctx.lineWidth = 1;
  ctx.stroke();

  const d = new Date();
  const weekdays = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
  const dateDisplay = `${d.getFullYear()}年${String(d.getMonth() + 1).padStart(2, "0")}月${String(
    d.getDate()
  ).padStart(2, "0")}日 ${weekdays[d.getDay()]}`;
  const fileDateStr = `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
    d.getDate()
  ).padStart(2, "0")}`;

  const focusPct = computeCodingFocusPct(today);
  const musicFlowPct =
    today.flowSeconds > 0
      ? Math.min(100, Math.round((today.musicFlowSeconds / today.flowSeconds) * 100))
      : 0;

  let peakHour = -1;
  let peakHourVal = 0;
  today.hourly.forEach((val, h) => {
    if (val > peakHourVal) {
      peakHourVal = val;
      peakHour = h;
    }
  });
  const peakHourLabel = peakHour >= 0 ? `${String(peakHour).padStart(2, "0")}:00` : "暂无";

  // 顶部标题栏
  ctx.fillStyle = accentHex;
  ctx.beginPath();
  ctx.arc(48, 51, 4.5, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#f4f4f5";
  ctx.font = `700 15.5px ${FONT_ZH}`;
  ctx.fillText("今日编码节律", 60, 56);

  const titleW = ctx.measureText("今日编码节律").width;
  const badgeText = "KeyCombo 节律卡";
  ctx.font = `500 9.5px ${FONT_ZH}`;
  const badgeW = Math.ceil(ctx.measureText(badgeText).width) + 18;
  const badgeX = 60 + titleW + 10;
  roundRect(ctx, badgeX, 41, badgeW, 19, 9.5);
  ctx.fillStyle = "rgba(255,255,255,0.06)";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.09)";
  ctx.stroke();
  ctx.fillStyle = "#a1a1aa";
  ctx.textAlign = "center";
  ctx.fillText(badgeText, badgeX + badgeW / 2, 54);
  ctx.textAlign = "left";

  ctx.fillStyle = "#a1a1aa";
  ctx.font = `500 11.5px ${FONT_ZH}`;
  ctx.textAlign = "right";
  ctx.fillText(dateDisplay, W - 42, 55);
  ctx.textAlign = "left";

  // 3. 四格核心指标卡（中文主标题 + 大号数据 + 底部微洞察）
  const agentTurns = today.agent?.turns ?? 0;
  const flowDisplay = formatFlowDurationZh(today.flowSeconds);
  const metrics = [
    {
      label: "今日击键",
      value: formatShortCount(today.total),
      unit: "",
      sub: agentTurns > 0 ? `AI 协奏 ${agentTurns} 回合` : `换行 ${today.kinds.enter} 次`,
      accent: false,
    },
    {
      label: "深度心流",
      value: flowDisplay,
      unit: "",
      sub: today.flowSeconds > 0 ? `伴音专注 ${musicFlowPct}%` : "持续输入 1 分钟开启",
      accent: true,
    },
    {
      label: "最高连击",
      value: `×${today.best}`,
      unit: "",
      sub: `编码专注度 ${focusPct}%`,
      accent: false,
    },
    {
      label: "峰值手速",
      value: String(today.peakKpm),
      unit: " 键/分",
      sub: peakHour >= 0 ? `最活跃 ${peakHourLabel}` : "等待输入节奏",
      accent: false,
    },
  ];
  const cardW = 148.5;
  const cardGap = 14;
  metrics.forEach((m, idx) => {
    const cx = 42 + idx * (cardW + cardGap);
    roundRect(ctx, cx, 76, cardW, 84, 10);
    ctx.fillStyle = "rgba(255,255,255,0.038)";
    ctx.fill();
    ctx.strokeStyle = m.accent ? hexToRgba(accentHex, 0.28) : "rgba(255,255,255,0.075)";
    ctx.stroke();

    ctx.fillStyle = "#a1a1aa";
    ctx.font = `600 10.5px ${FONT_ZH}`;
    ctx.fillText(m.label, cx + 13, 96);

    const valueFontSize = m.value.length >= 6 ? 19 : 22;
    ctx.fillStyle = m.accent ? accentHex : "#fafafa";
    ctx.font = `700 ${valueFontSize}px ${FONT_NUM}`;
    ctx.fillText(m.value, cx + 13, 127);

    if (m.unit) {
      const valW = ctx.measureText(m.value).width;
      ctx.fillStyle = "#71717a";
      ctx.font = `500 10.5px ${FONT_ZH}`;
      ctx.fillText(m.unit, cx + 13 + valW, 126);
    }

    ctx.fillStyle = "#71717a";
    ctx.font = `500 9.5px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, m.sub, cardW - 26), cx + 13, 148);
  });

  // 4. 今日 24 小时节律图
  const hBoxX = 42;
  const hBoxY = 176;
  const hBoxW = 396;
  const hBoxH = 152;
  roundRect(ctx, hBoxX, hBoxY, hBoxW, hBoxH, 10);
  ctx.fillStyle = "rgba(255,255,255,0.026)";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.065)";
  ctx.stroke();

  ctx.fillStyle = "#d4d4d8";
  ctx.font = `600 11px ${FONT_ZH}`;
  ctx.fillText("今日 24 小时节律", hBoxX + 14, hBoxY + 23);

  ctx.textAlign = "right";
  ctx.fillStyle = "#71717a";
  ctx.font = `500 10px ${FONT_ZH}`;
  ctx.fillText(
    peakHour >= 0 ? `峰值 ${peakHourLabel} · ${formatShortCount(peakHourVal)} 键` : "暂无击键记录",
    hBoxX + hBoxW - 14,
    hBoxY + 23
  );
  ctx.textAlign = "left";

  // 中位参考虚线
  ctx.save();
  ctx.setLineDash([3, 3]);
  ctx.strokeStyle = "rgba(255,255,255,0.06)";
  ctx.beginPath();
  ctx.moveTo(hBoxX + 14, hBoxY + 80);
  ctx.lineTo(hBoxX + hBoxW - 14, hBoxY + 80);
  ctx.stroke();
  ctx.restore();

  const hourMax = Math.max(1, ...today.hourly);
  const nowHour = d.getHours();
  const barAreaW = hBoxW - 28;
  const barStep = barAreaW / 24;
  today.hourly.forEach((val, h) => {
    const bh = val > 0 ? Math.max(6, Math.round((val / hourMax) * 82)) : 4;
    const bx = hBoxX + 14 + h * barStep + 1;
    const by = hBoxY + 122 - bh;
    ctx.fillStyle =
      h === nowHour
        ? accentHex
        : h === peakHour && val > 0
          ? "#e4e4e7"
          : val > 0
            ? "#8c8c96"
            : "#27272a";
    roundRect(ctx, bx, by, Math.max(4, barStep - 4), bh, 2);
    ctx.fill();
  });

  ctx.fillStyle = "#71717a";
  ctx.font = `500 9px ${FONT_MONO}`;
  ["00时", "06时", "12时", "18时", "23时"].forEach((lbl, idx) => {
    const lx = hBoxX + 14 + (idx * (barAreaW - 22)) / 4;
    ctx.fillText(lbl, lx, hBoxY + 139);
  });

  // 5. 近 7 日趋势图
  const wBoxX = 452;
  const wBoxY = 176;
  const wBoxW = 226;
  const wBoxH = 152;
  roundRect(ctx, wBoxX, wBoxY, wBoxW, wBoxH, 10);
  ctx.fillStyle = "rgba(255,255,255,0.026)";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.065)";
  ctx.stroke();

  const weekSum = week.reduce((acc, item) => acc + item.total, 0);
  const activeDays = week.filter((item) => item.total > 0).length;
  ctx.fillStyle = "#d4d4d8";
  ctx.font = `600 11px ${FONT_ZH}`;
  ctx.fillText("近 7 日趋势", wBoxX + 14, wBoxY + 23);

  ctx.textAlign = "right";
  ctx.fillStyle = "#71717a";
  ctx.font = `500 10px ${FONT_ZH}`;
  ctx.fillText(`共 ${formatShortCount(weekSum)} · ${activeDays}/7天`, wBoxX + wBoxW - 14, wBoxY + 23);
  ctx.textAlign = "left";

  ctx.save();
  ctx.setLineDash([3, 3]);
  ctx.strokeStyle = "rgba(255,255,255,0.06)";
  ctx.beginPath();
  ctx.moveTo(wBoxX + 14, wBoxY + 80);
  ctx.lineTo(wBoxX + wBoxW - 14, wBoxY + 80);
  ctx.stroke();
  ctx.restore();

  const weekMax = Math.max(1, ...week.map((item) => item.total));
  const wStep = (wBoxW - 28) / Math.max(1, week.length);
  const wBarW = Math.max(10, wStep - 10);
  week.forEach((item, idx) => {
    const bh = item.total > 0 ? Math.max(8, Math.round((item.total / weekMax) * 78)) : 4;
    const bx = wBoxX + 14 + idx * wStep + (wStep - wBarW) / 2;
    const by = wBoxY + 122 - bh;
    ctx.fillStyle = item.isToday ? accentHex : item.total > 0 ? "#8c8c96" : "#27272a";
    roundRect(ctx, bx, by, wBarW, bh, 3);
    ctx.fill();

    ctx.textAlign = "center";
    ctx.fillStyle = item.isToday ? "#f4f4f5" : "#71717a";
    ctx.font = `${item.isToday ? "600" : "500"} 10px ${FONT_ZH}`;
    ctx.fillText(item.label, bx + wBarW / 2, wBoxY + 139);
  });
  ctx.textAlign = "left";

  // 6. 今日编程提速曲目条（附真实专辑封面 / 防错配黑胶徽章）
  if (topTrack) {
    const tBoxX = 42;
    const tBoxY = 344;
    const tBoxW = W - 84;
    const tBoxH = 68;
    roundRect(ctx, tBoxX, tBoxY, tBoxW, tBoxH, 10);
    ctx.fillStyle = "rgba(255,255,255,0.038)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.08)";
    ctx.stroke();

    const coverMatchesTopTrack =
      Boolean(coverDataUrl) &&
      Boolean(currentMediaTrack) &&
      currentMediaTrack!.title.trim().toLowerCase() === topTrack.title.trim().toLowerCase() &&
      (!topTrack.artist ||
        !currentMediaTrack!.artist ||
        currentMediaTrack!.artist.trim().toLowerCase() === topTrack.artist.trim().toLowerCase());

    let drewCover = false;
    if (coverMatchesTopTrack && coverDataUrl) {
      const img = await loadImageSafe(coverDataUrl);
      if (img) {
        ctx.save();
        roundRect(ctx, tBoxX + 12, tBoxY + 12, 44, 44, 7);
        ctx.clip();
        // 居中裁切正方形，防止 16:9 缩略图拉伸变形
        const side = Math.min(img.width, img.height);
        const sx = (img.width - side) / 2;
        const sy = (img.height - side) / 2;
        ctx.drawImage(img, sx, sy, side, side, tBoxX + 12, tBoxY + 12, 44, 44);
        ctx.restore();
        ctx.save();
        roundRect(ctx, tBoxX + 12, tBoxY + 12, 44, 44, 7);
        ctx.strokeStyle = "rgba(255,255,255,0.16)";
        ctx.lineWidth = 1;
        ctx.stroke();
        ctx.restore();
        drewCover = true;
      }
    }

    if (!drewCover) {
      const vx = tBoxX + 34;
      const vy = tBoxY + 34;
      ctx.save();
      ctx.beginPath();
      ctx.arc(vx, vy, 20, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(255,255,255,0.06)";
      ctx.fill();
      ctx.strokeStyle = "rgba(255,255,255,0.12)";
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(vx, vy, 12.5, 0, Math.PI * 2);
      ctx.strokeStyle = "rgba(255,255,255,0.08)";
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(vx, vy, 6, 0, Math.PI * 2);
      ctx.fillStyle = accentHex;
      ctx.fill();

      ctx.beginPath();
      ctx.arc(vx, vy, 2, 0, Math.PI * 2);
      ctx.fillStyle = "#0b0c10";
      ctx.fill();
      ctx.restore();
    }

    const textStartX = tBoxX + 68;
    const rightTop = `最高连击 ×${topTrack.bestCombo}`;
    const rightBottom = `${formatShortCount(topTrack.keys)} 击键 · 均速 ${topTrack.avgKpm} 键/分`;

    ctx.font = `600 11px ${FONT_ZH}`;
    const rightTopW = ctx.measureText(rightTop).width;
    ctx.font = `500 10.5px ${FONT_ZH}`;
    const rightBottomW = ctx.measureText(rightBottom).width;
    const rightMaxW = Math.max(rightTopW, rightBottomW);
    const availableWidth = Math.max(80, tBoxX + tBoxW - 16 - rightMaxW - 18 - textStartX);

    ctx.fillStyle = accentHex;
    ctx.font = `600 10px ${FONT_ZH}`;
    ctx.fillText("今日提速曲目", textStartX, tBoxY + 25);

    const trackLabel = topTrack.artist
      ? `${topTrack.title} — ${topTrack.artist}`
      : topTrack.title;
    ctx.fillStyle = "#f4f4f5";
    ctx.font = `600 14px ${FONT_ZH}`;
    ctx.fillText(truncateTextToWidth(ctx, trackLabel, availableWidth), textStartX, tBoxY + 49);

    ctx.textAlign = "right";
    ctx.fillStyle = accentHex;
    ctx.font = `600 11px ${FONT_ZH}`;
    ctx.fillText(rightTop, tBoxX + tBoxW - 16, tBoxY + 26);

    ctx.fillStyle = "#a1a1aa";
    ctx.font = `500 10.5px ${FONT_ZH}`;
    ctx.fillText(rightBottom, tBoxX + tBoxW - 16, tBoxY + 48);
    ctx.textAlign = "left";
  }

  // 7. 底部中文摘要与隐私声明
  const footerParts = [`编码专注 ${focusPct}%`, `换行 ${today.kinds.enter} 次`];
  if (today.completedTapes > 0) {
    footerParts.push(`完成磁带 ${today.completedTapes} 卷`);
  }
  ctx.fillStyle = "#71717a";
  ctx.font = `500 10px ${FONT_ZH}`;
  ctx.fillText(footerParts.join("  ·  "), 42, H - 32);

  ctx.textAlign = "right";
  ctx.fillStyle = "#52525b";
  ctx.fillText("本地统计 · 零按键上传", W - 42, H - 32);
  ctx.textAlign = "left";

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

  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = `keycombo-节律卡-${fileDateStr}.png`;
  a.click();
  URL.revokeObjectURL(url);
  return "downloaded";
}
