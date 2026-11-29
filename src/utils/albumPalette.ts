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
  darkHex: string; // 适配曜石黑的高亮清晰色
  lightHex: string; // 适配暖白陶的深润高对比色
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

        // 按 24 个色相桶统计饱和度加权得分，优先抓出唱片最鲜明的主视觉色
        const buckets = Array.from({ length: 24 }, () => ({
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

        // 曜石黑底上提亮至 0.62 保证通透可读；暖白陶底上压沉至 0.44 保证高对比
        const darkHex = hslToHex(avgH, avgS, 0.62);
        const lightHex = hslToHex(avgH, Math.min(0.9, avgS + 0.06), 0.44);
        resolve({ darkHex, lightHex });
      } catch {
        resolve(null);
      }
    };
    img.onerror = () => resolve(null);
    img.src = coverDataUrl;
  });
}
