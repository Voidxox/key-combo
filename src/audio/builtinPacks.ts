/**
 * KeyCombo 内置 4 套 MIT 开源真实机械键盘声学采样精灵清单（前置静音已全部裁齐至 <=1.5ms）
 * - thock : LEOBOG Hi75 Reaper (Josh Comeau 48kHz Zoom H4 声学室立体声录音 · 双程压抬 · MIT)
 * - topre : Topre Purple Hybrid PBT (hainguyents13/mechvibes 官方录音 · 双程压抬 · MIT)
 * - panda : Holy Panda 圣熊猫 (Thomas Lai 录音 · 双程压抬 · MIT)
 * - creamy: Creamy Generic 奶油轴 (MechSim 48kHz 立体声录音 · MIT)
 */
import type { SampleSlice } from "./mechvibesPack";

export type BuiltinSamplePresetId = "thock" | "topre" | "panda" | "creamy";

export interface BuiltinPackManifest {
  id: BuiltinSamplePresetId;
  name: string;
  url: string;
  /** 与录音棚总线协同的微调响度权重（已叠加自动峰值归一化） */
  gainBias: number;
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

const s = (offsetSec: number, durationSec: number): SampleSlice => ({
  bufferIdx: 0,
  offsetSec,
  durationSec,
});

export const BUILTIN_SAMPLE_MANIFESTS: Record<BuiltinSamplePresetId, BuiltinPackManifest> = {
  thock: {
    id: "thock",
    name: "LEOBOG Hi75 麻将轴",
    url: "/sounds/leobog-reaper.ogg",
    gainBias: 1.0,
    down: {
      chars: [s(1.2723, 0.0806), s(1.4594, 0.0457), s(1.1087, 0.0588), s(1.6134, 0.0568), s(1.9278, 0.049), s(1.767, 0.0584), s(2.0825, 0.056), s(0.3141, 0.0509), s(2.2465, 0.059), s(0.0, 0.0472), s(0.148, 0.0483), s(0.5018, 0.0563), s(0.6534, 0.0424), s(0.9396, 0.0673), s(0.7913, 0.0456)],
      space: [s(3.455, 0.0564)],
      enter: [s(3.1367, 0.0344)],
      backspace: [s(2.4098, 0.0494)],
    },
    up: {
      chars: [s(1.378, 0.0514), s(1.5301, 0.0583), s(1.1924, 0.0543), s(1.6952, 0.0468), s(2.0018, 0.0558), s(1.8559, 0.0469), s(2.1635, 0.058), s(0.39, 0.0647), s(2.3348, 0.05), s(0.0722, 0.0508), s(0.2213, 0.0582), s(0.5831, 0.0453), s(0.7208, 0.0374), s(1.0319, 0.0517), s(0.8619, 0.0448)],
      space: [s(3.5364, 0.0464)],
      enter: [s(3.1961, 0.0569)],
      backspace: [s(2.4842, 0.0635)],
    },
  },
  topre: {
    id: "topre",
    name: "Topre PBT 静电容",
    url: "/sounds/topre-pbt.ogg",
    gainBias: 1.04,
    down: {
      chars: [s(0.6981, 0.0853), s(0.9263, 0.0946), s(1.1723, 0.0885), s(1.4039, 0.0889), s(1.6378, 0.0875), s(1.8675, 0.0848), s(2.0898, 0.088), s(2.3206, 0.0811), s(2.5407, 0.0805), s(2.7598, 0.0969), s(3.0087, 0.093), s(3.2504, 0.0923)],
      space: [s(0.0026, 0.0879)],
      enter: [s(0.2341, 0.0839)],
      backspace: [s(0.4577, 0.0922)],
    },
    up: {
      chars: [s(0.8373, 0.0596), s(1.0459, 0.099), s(1.291, 0.0858), s(1.5296, 0.0792), s(1.7614, 0.0804), s(1.9854, 0.0774), s(2.2168, 0.0759), s(2.448, 0.0627), s(2.6691, 0.0626), s(2.8884, 0.0932), s(3.1268, 0.0949), s(3.3868, 0.0769)],
      space: [s(0.1271, 0.0789)],
      enter: [s(0.3519, 0.078)],
      backspace: [s(0.5944, 0.0755)],
    },
  },
  panda: {
    id: "panda",
    name: "Holy Panda 圣熊猫",
    url: "/sounds/holy-panda.ogg",
    gainBias: 0.96,
    down: {
      chars: [s(0.0031, 0.0652), s(0.0965, 0.0651), s(0.1898, 0.0651), s(0.2832, 0.065), s(0.3766, 0.0649)],
      space: [s(0.4858, 0.2741)],
      enter: [s(0.785, 0.066)],
      backspace: [s(0.8768, 0.0675)],
    },
    up: {
      chars: [s(0.9704, 0.0514)],
      space: [s(1.0468, 0.025)],
      enter: [s(1.086, 0.025)],
      backspace: [s(1.1307, 0.0492)],
    },
  },
  creamy: {
    id: "creamy",
    name: "Creamy 奶油轴",
    url: "/sounds/creamy-thock.ogg",
    gainBias: 1.02,
    down: {
      chars: [s(0.6529, 0.0471), s(0.0939, 0.0482), s(0.9757, 0.0401), s(0.5226, 0.0563), s(0.2783, 0.0638), s(1.0778, 0.0538), s(3.1472, 0.0265), s(1.4128, 0.0345), s(1.8858, 0.0405), s(2.446, 0.0382), s(1.9941, 0.0427), s(2.0591, 0.0408), s(2.8348, 0.0598), s(3.1891, 0.0371), s(1.6098, 0.0481), s(1.7231, 0.04)],
      space: [s(4.9548, 0.0504)],
      enter: [s(0.8058, 0.0889)],
      backspace: [s(0.7092, 0.075)],
    },
    up: {
      chars: [],
      space: [],
      enter: [],
      backspace: [],
    },
  },
};
