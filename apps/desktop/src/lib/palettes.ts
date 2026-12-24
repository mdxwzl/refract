/** Accent palettes. The matching CSS variables live in app.css (`:root[data-palette]`). */
export type PaletteId = "aurora" | "onyx" | "sunset" | "ocean" | "ember" | "synthwave" | "lagoon" | "rose" | "glacier";

export const PALETTES: { id: PaletteId; name: string; colors: [string, string, string] }[] = [
  { id: "aurora", name: "Aurora", colors: ["#a78bfa", "#60a5fa", "#22d3ee"] },
  { id: "onyx", name: "Onyx", colors: ["#2e6fe4", "#0a0a0a", "#262626"] },
  { id: "sunset", name: "Sunset", colors: ["#fdba74", "#f472b6", "#e879f9"] },
  { id: "ocean", name: "Ocean", colors: ["#7dd3fc", "#38bdf8", "#2dd4bf"] },
  { id: "ember", name: "Ember", colors: ["#fde047", "#fb923c", "#f97316"] },
  { id: "synthwave", name: "Synthwave", colors: ["#f0abfc", "#c084fc", "#22d3ee"] },
  { id: "lagoon", name: "Lagoon", colors: ["#bef264", "#4ade80", "#2dd4bf"] },
  { id: "rose", name: "Rose", colors: ["#fda4af", "#f9a8d4", "#c4b5fd"] },
  { id: "glacier", name: "Glacier", colors: ["#e2e8f0", "#cbd5e1", "#94a3b8"] },
];
