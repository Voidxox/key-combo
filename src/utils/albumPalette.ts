/**
 * 从专辑封面 Data URL 瞬时提取高辨识度主色（纯本地 Canvas 采样，约 2ms，零依赖）
 * 自动针对「曜石黑」与「暖白陶」做亮度与饱和度对比度保底，防止黑底过暗或白底发白。
 */

function rgbToHsl(r: number, g: number, b: number): [number, number, number] {
  const rn = r / 255;
  const gn = g / 255;
  const bn = b / 255;
  const max = Math.max(rn, gn, bn);
  const min = Math.min(rn, gn, bn);
  const l = (max + min) / 2;
  if (max === min) return [0, 0, l];
  const d = max - min;
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
  let h = 0;
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0);
  else if (max === gn) h = (bn - rn) / d + 2;
  else h = (rn - gn) / d + 4;
  return [h * 60, s, l];
}

function hslToHex(h: number, s: number, l: number): string {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const x = c * (1 - Math.abs(((h / 60) % 2) - 1));
  const m = l - c / 2;
  let r = 0,
    g = 0,
    b = 0;
  if (h < 60) [r, g, b] = [c, x, 0];
  else if (h < 120) [r, g, b] = [x, c, 0];
  else if (h < 180) [r, g, b] = [0, c, x];
  else if (h < 240) [r, g, b] = [0, x, c];
  else if (h < 300) [r, g, b] = [x, 0, c];
  else [r, g, b] = [c, 0, x];

  const toHex = (n: number) =>
    Math.round(Math.min(255, Math.max(0, (n + m) * 255)))
      .toString(16)
      .padStart(2, "0");
  return `#${toHex(r)}${toHex(g)}${toHex(b)}`;
}

export interface AlbumAccent {
  darkHex: string; // 适配曜石黑的高亮清晰主色
  lightHex: string; // 适配暖白陶的深润高对比主色
  darkSecondaryHex: string; // 曜石黑弥散氛围辅色
  lightSecondaryHex: string; // 暖白陶弥散氛围辅色
}

/**
 * 基于 WCAG 相对亮度计算高对比度前景色，防止浅黄/嫩绿/亮青封面底色配白字发虚看不清
 */
export function getContrastInk(hex: string): "#111216" | "#ffffff" {
  const clean = hex.replace(/^#/, "");
  if (clean.length !== 6) return "#ffffff";
  const r = parseInt(clean.slice(0, 2), 16) / 255;
  const g = parseInt(clean.slice(2, 4), 16) / 255;
  const b = parseInt(clean.slice(4, 6), 16) / 255;
  if (!Number.isFinite(r) || !Number.isFinite(g) || !Number.isFinite(b)) return "#ffffff";
  const lin = (c: number) => (c <= 0.03928 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4));
  const lum = 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
  return lum > 0.36 ? "#111216" : "#ffffff";
}

export async function extractAlbumAccent(coverDataUrl: string): Promise<AlbumAccent | null> {
  if (!coverDataUrl) return null;

  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => {
      try {
        const size = 24;
        const canvas = document.createElement("canvas");
        canvas.width = size;
        canvas.height = size;
        const ctx = canvas.getContext("2d");
        if (!ctx) {
          resolve(null);
          return;
        }
        ctx.drawImage(img, 0, 0, size, size);
        const data = ctx.getImageData(0, 0, size, size).data;

        // 按 24 个色相桶统计饱和度加权得分，抓出唱片最鲜明的主色与和谐辅色
        const buckets = Array.from({ length: 24 }, (_, idx) => ({
          idx,
          weight: 0,
          hSum: 0,
          sSum: 0,
          lSum: 0,
        }));

        for (let i = 0; i < data.length; i += 4) {
          const r = data[i];
          const g = data[i + 1];
          const b = data[i + 2];
          const a = data[i + 3];
          if (a < 180) continue;

          const [h, s, l] = rgbToHsl(r, g, b);
          // 跳过近黑、近白与纯灰背景
          if (s < 0.22 || l < 0.14 || l > 0.88) continue;

          const idx = Math.floor(h / 15) % 24;
          const weight = s * s * (1 - Math.abs(l - 0.52) * 1.1);
          if (weight <= 0) continue;

          buckets[idx].weight += weight;
          buckets[idx].hSum += h * weight;
          buckets[idx].sSum += s * weight;
          buckets[idx].lSum += l * weight;
        }

        let best = buckets[0];
        for (const b of buckets) {
          if (b.weight > best.weight) best = b;
        }

        if (best.weight < 0.4) {
          resolve(null);
          return;
        }

        const avgH = (best.hSum / best.weight) % 360;
        const avgS = Math.min(0.88, Math.max(0.55, best.sSum / best.weight));

        // 寻找色相距离 >= 35° 的次优色桶作为流光辅色；单色封面则优雅偏移 +36° 合成邻近调和色
        let second: (typeof buckets)[number] | null = null;
        for (const b of buckets) {
          if (b.weight < 0.25) continue;
          const h = (b.hSum / b.weight) % 360;
          const diff = Math.min(Math.abs(h - avgH), 360 - Math.abs(h - avgH));
          if (diff >= 35 && (!second || b.weight > second.weight)) {
            second = b;
          }
        }

        const secH = second ? (second.hSum / second.weight) % 360 : (avgH + 36) % 360;
        const secS = second
          ? Math.min(0.84, Math.max(0.48, second.sSum / second.weight))
          : Math.max(0.48, avgS - 0.08);

        // 曜石黑底上提亮至 0.64 保证清透发光；暖白陶底上提高饱和度并控亮在 0.42 避免发泥发灰
        const darkHex = hslToHex(avgH, Math.min(0.92, avgS + 0.04), 0.64);
        const lightHex = hslToHex(avgH, Math.min(0.94, Math.max(0.68, avgS + 0.12)), 0.42);
        const darkSecondaryHex = hslToHex(secH, secS, 0.58);
        const lightSecondaryHex = hslToHex(secH, Math.min(0.88, Math.max(0.6, secS + 0.08)), 0.48);
        resolve({ darkHex, lightHex, darkSecondaryHex, lightSecondaryHex });
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = coverDataUrl;
  });
}
