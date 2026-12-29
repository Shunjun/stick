export const edges = { bottom: "底部", top: "顶部", left: "左侧", right: "右侧" };
export const categories = {
  settings: "通用",
  history: "存储与清理",
  devices: "设备与配对",
  keyboard: "快捷键",
};
export type Category = keyof typeof categories;
export type Preferences = {
  edge: keyof typeof edges;
  hours: number;
  limit: number;
  imageHours: number;
  syncImages: boolean;
};
export const defaults: Preferences = {
  edge: "bottom",
  hours: 0,
  limit: 1000,
  imageHours: 24,
  syncImages: true,
};
