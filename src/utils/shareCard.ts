import {
  computeCodingFocusPct,
  formatFlowDuration,
  formatShortCount,
  getTopCodingTracks,
  type DailyRecord,
  type DaySummary,
} from "./statsStore";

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

/**
 * 渲染 2x 高分 OP-1 / Obsidian 双材质今日心流战报卡片（含双色微流光、提速神曲与防错配封面）并写入剪贴板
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
  const H = hasBgmBanner ? 464 : 410;
  const canvas = document.createElement("canvas");
  canvas.width = W * scale;
  canvas.height = H * scale;

  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("Canvas context unavailable");
  ctx.scale(scale, scale);

  // 1. 跟随当前材质主题的外壳底板（曜石黑阳极氧化金属 / 暖白陶磨砂陶瓷）
  const bg = ctx.createLinearGradient(0, 0, 0, H);
  if (theme === "field") {
    bg.addColorStop(0, "#f5f4ef");
    bg.addColorStop(1, "#dcdad2");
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

  // 2. 内嵌深黑 OLED 数据面板 + 极柔专辑主色氛围流光
  roundRect(ctx, 18, 18, W - 36, H - 36, 16);
  ctx.fillStyle = "#0b0c10";
  ctx.fill();
  ctx.save();
  ctx.clip();
  const aura = ctx.createRadialGradient(140, 68, 10, 140, 68, 340);
  aura.addColorStop(0, `${accentHex}28`);
  aura.addColorStop(1, "rgba(11,12,16,0)");
  ctx.fillStyle = aura;
  ctx.fillRect(18, 18, W - 36, H - 36);
  ctx.restore();
  roundRect(ctx, 18, 18, W - 36, H - 36, 16);
  ctx.strokeStyle = "rgba(255,255,255,0.09)";
  ctx.lineWidth = 1;
  ctx.stroke();

  const d = new Date();
  const dateStr = `${d.getFullYear()}.${String(d.getMonth() + 1).padStart(2, "0")}.${String(
    d.getDate()
  ).padStart(2, "0")}`;

  // 顶部标题栏
  ctx.fillStyle = accentHex;
  ctx.beginPath();
  ctx.arc(46, 50, 5, 0, Math.PI * 2);
  ctx.fill();

  ctx.fillStyle = "#f4f4f5";
  ctx.font = '700 14px "Cascadia Mono", Consolas, monospace';
  ctx.fillText("KEYCOMBO · DAILY FLOW REPORT", 60, 55);

  ctx.fillStyle = "#71717a";
  ctx.font = '500 13px "Cascadia Mono", Consolas, monospace';
  ctx.textAlign = "right";
  ctx.fillText(dateStr, W - 44, 55);
  ctx.textAlign = "left";

  // 3. 四格核心指标
  const metrics = [
    { label: "TODAY KEYS", value: formatShortCount(today.total), accent: false },
    { label: "FLOW TIME", value: formatFlowDuration(today.flowSeconds), accent: true },
    { label: "BEST COMBO", value: `×${today.best}`, accent: false },
    { label: "PEAK SPEED", value: `${today.peakKpm} KPM`, accent: false },
  ];
  const cardW = 148;
  metrics.forEach((m, idx) => {
    const cx = 42 + idx * (cardW + 14);
    roundRect(ctx, cx, 78, cardW, 74, 10);
    ctx.fillStyle = "rgba(255,255,255,0.035)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.07)";
    ctx.stroke();

    ctx.fillStyle = "#71717a";
    ctx.font = '600 10px "Cascadia Mono", Consolas, monospace';
    ctx.fillText(m.label, cx + 14, 100);

    ctx.fillStyle = m.accent ? accentHex : "#fafafa";
    ctx.font = '700 24px "Segoe UI Variable Display", "Segoe UI", sans-serif';
    ctx.fillText(m.value, cx + 14, 134);
  });

  // 4. 24 小时节律图
  const hBoxX = 42;
  const hBoxY = 170;
  const hBoxW = 396;
  const hBoxH = 148;
  roundRect(ctx, hBoxX, hBoxY, hBoxW, hBoxH, 10);
  ctx.fillStyle = "rgba(255,255,255,0.025)";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.06)";
  ctx.stroke();

  ctx.fillStyle = "#71717a";
  ctx.font = '600 10px "Cascadia Mono", Consolas, monospace';
  ctx.fillText("24H TYPING RHYTHM", hBoxX + 14, hBoxY + 22);

  const hourMax = Math.max(1, ...today.hourly);
  const nowHour = d.getHours();
  const barAreaW = hBoxW - 28;
  const barStep = barAreaW / 24;
  today.hourly.forEach((val, h) => {
    const bh = val > 0 ? Math.max(6, Math.round((val / hourMax) * 82)) : 4;
    const bx = hBoxX + 14 + h * barStep + 1;
    const by = hBoxY + 120 - bh;
    ctx.fillStyle = h === nowHour ? accentHex : val > 0 ? "#a1a1aa" : "#27272a";
    roundRect(ctx, bx, by, Math.max(4, barStep - 4), bh, 2);
    ctx.fill();
  });

  ctx.fillStyle = "#52525b";
  ctx.font = '500 9px "Cascadia Mono", Consolas, monospace';
  ["00", "06", "12", "18", "23"].forEach((lbl, idx) => {
    const lx = hBoxX + 14 + (idx * (barAreaW - 14)) / 4;
    ctx.fillText(lbl, lx, hBoxY + 136);
  });

  // 5. 近 7 天趋势图
  const wBoxX = 454;
  const wBoxY = 170;
  const wBoxW = 224;
  const wBoxH = 148;
  roundRect(ctx, wBoxX, wBoxY, wBoxW, wBoxH, 10);
  ctx.fillStyle = "rgba(255,255,255,0.025)";
  ctx.fill();
  ctx.strokeStyle = "rgba(255,255,255,0.06)";
  ctx.stroke();

  const weekSum = week.reduce((acc, item) => acc + item.total, 0);
  ctx.fillStyle = "#71717a";
  ctx.font = '600 10px "Cascadia Mono", Consolas, monospace';
  ctx.fillText(`7 DAYS · ${formatShortCount(weekSum)}`, wBoxX + 14, wBoxY + 22);

  const weekMax = Math.max(1, ...week.map((item) => item.total));
  const wStep = (wBoxW - 28) / Math.max(1, week.length);
  week.forEach((item, idx) => {
    const bh = item.total > 0 ? Math.max(8, Math.round((item.total / weekMax) * 80)) : 4;
    const bx = wBoxX + 14 + idx * wStep + 4;
    const by = wBoxY + 120 - bh;
    ctx.fillStyle = item.isToday ? accentHex : item.total > 0 ? "#71717a" : "#27272a";
    roundRect(ctx, bx, by, Math.max(8, wStep - 10), bh, 3);
    ctx.fill();

    ctx.fillStyle = item.isToday ? "#f4f4f5" : "#71717a";
    ctx.font = '500 10px "Segoe UI", sans-serif';
    ctx.fillText(item.label, bx + 2, wBoxY + 136);
  });

  // 6. 今日编程提速神曲条（附真实专辑封面）
  if (topTrack) {
    const tBoxX = 42;
    const tBoxY = 334;
    const tBoxW = W - 84;
    const tBoxH = 62;
    roundRect(ctx, tBoxX, tBoxY, tBoxW, tBoxH, 10);
    ctx.fillStyle = "rgba(255,255,255,0.035)";
    ctx.fill();
    ctx.strokeStyle = "rgba(255,255,255,0.08)";
    ctx.stroke();

    let textStartX = tBoxX + 16;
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
        roundRect(ctx, tBoxX + 12, tBoxY + 11, 40, 40, 6);
        ctx.clip();
        ctx.drawImage(img, tBoxX + 12, tBoxY + 11, 40, 40);
        ctx.restore();
        drewCover = true;
      }
    }

    if (!drewCover) {
      // 切歌后未匹配到神曲封面时绘制极简黑胶唱片占位徽章，防止封面与曲名张冠李戴
      const vx = tBoxX + 32;
      const vy = tBoxY + 31;
      ctx.save();
      ctx.beginPath();
      ctx.arc(vx, vy, 19, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(255,255,255,0.06)";
      ctx.fill();
      ctx.strokeStyle = "rgba(255,255,255,0.12)";
      ctx.lineWidth = 1;
      ctx.stroke();

      ctx.beginPath();
      ctx.arc(vx, vy, 12, 0, Math.PI * 2);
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
    textStartX = tBoxX + 64;

    ctx.fillStyle = accentHex;
    ctx.font = '600 9.5px "Cascadia Mono", Consolas, monospace';
    ctx.fillText("TOP CODING SOUNDTRACK", textStartX, tBoxY + 24);

    ctx.fillStyle = "#f4f4f5";
    ctx.font = '600 14px "Segoe UI", "Microsoft YaHei UI", sans-serif';
    const trackLabel = topTrack.artist
      ? `${topTrack.title} — ${topTrack.artist}`
      : topTrack.title;
    const trimmed = trackLabel.length > 32 ? `${trackLabel.slice(0, 31)}…` : trackLabel;
    ctx.fillText(trimmed, textStartX, tBoxY + 46);

    ctx.textAlign = "right";
    ctx.fillStyle = "#a1a1aa";
    ctx.font = '600 11px "Cascadia Mono", Consolas, monospace';
    ctx.fillText(
      `BEST ×${topTrack.bestCombo}  ·  ${formatShortCount(topTrack.keys)} KEYS  ·  ${topTrack.avgKpm} KPM`,
      tBoxX + tBoxW - 16,
      tBoxY + 37
    );
    ctx.textAlign = "left";
  }

  // 7. 底部签名与编码专注度
  const focusPct = computeCodingFocusPct(today);
  const tapeSuffix = today.completedTapes > 0 ? `   ·   TAPES: ${today.completedTapes}` : "";
  ctx.fillStyle = "#71717a";
  ctx.font = '600 10px "Cascadia Mono", Consolas, monospace';
  ctx.fillText(
    `CODE FOCUS: ${focusPct}%   ·   LINES: ${today.kinds.enter}${tapeSuffix}   ·   100% LOCAL ZERO-KEYLOG`,
    42,
    H - 36
  );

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
  a.download = `keycombo-${dateStr}.png`;
  a.click();
  URL.revokeObjectURL(url);
  return "downloaded";
}
