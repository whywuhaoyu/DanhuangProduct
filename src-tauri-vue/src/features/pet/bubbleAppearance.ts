export const bubbleStyles = [
  { id: "soft", label: "柔和气泡" }, { id: "rounded", label: "圆角气泡" },
  { id: "cloud", label: "小云朵" }, { id: "thought", label: "思考泡泡" },
  { id: "note", label: "便签" }, { id: "caption", label: "极简字幕" },
  { id: "comic", label: "漫画对白" }, { id: "minimal", label: "极简" },
  { id: "pixel", label: "像素" },
] as const;

export const bubblePalettes = [
  { id: "warm", label: "暖白", fill: "#fffaf0", outline: "#d8a760", text: "#3b3024" },
  { id: "milk", label: "奶油", fill: "#fff3d2", outline: "#cf9348", text: "#3a2c1d" },
  { id: "sage", label: "鼠尾草", fill: "#f4fbf4", outline: "#86a17f", text: "#233327" },
  { id: "mint", label: "薄荷", fill: "#f2fff8", outline: "#8bc8a6", text: "#20372b" },
  { id: "sky", label: "浅蓝", fill: "#f4fbff", outline: "#8bb8d9", text: "#1f3445" },
  { id: "pink", label: "淡粉", fill: "#fff5f8", outline: "#dda0b4", text: "#442631" },
  { id: "gray", label: "极简", fill: "#ffffff", outline: "#cfd4dc", text: "#22252a" },
] as const;
