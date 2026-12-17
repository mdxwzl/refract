import { locale, t } from "./i18n.svelte";
import type { Category } from "./types";

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  const units = ["KB", "MB", "GB", "TB"];
  let v = n / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v >= 100 ? v.toFixed(0) : v.toFixed(1)} ${units[i]}`;
}

export function formatMs(ms: number): string {
  return ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(1)} s`;
}

export const categoryColor: Record<Category, string> = {
  image: "#7c5cff",
  vector: "#ec4899",
  audio: "#f59e0b",
  video: "#ef4444",
  document: "#2563eb",
  spreadsheet: "#22c55e",
  presentation: "#f97316",
  ebook: "#14b8a6",
  archive: "#a16207",
  data: "#06b6d4",
  subtitle: "#64748b",
  font: "#a855f7",
  model3d: "#84cc16",
};

const EXT_CATEGORY: [Category, string[]][] = [
  ["image", ["jpg", "jpeg", "png", "webp", "avif", "gif", "bmp", "tiff", "tif", "ico", "heic", "heif", "jxl", "qoi", "tga", "psd", "raw"]],
  ["vector", ["svg", "eps", "ai", "emf", "wmf"]],
  ["audio", ["mp3", "m4a", "aac", "ogg", "opus", "wav", "flac", "wma", "aiff", "alac"]],
  ["video", ["mp4", "mkv", "webm", "mov", "avi", "wmv", "flv", "m4v", "ts", "3gp", "mpg", "mpeg"]],
  ["document", ["pdf", "docx", "doc", "odt", "rtf", "txt", "md", "html", "tex"]],
  ["spreadsheet", ["xlsx", "xls", "ods", "csv", "tsv"]],
  ["presentation", ["pptx", "ppt", "odp", "key"]],
  ["ebook", ["epub", "mobi", "azw3", "fb2", "cbz", "cbr"]],
  ["archive", ["zip", "7z", "rar", "tar", "tar.gz", "gz", "tgz", "tar.xz", "xz", "bz2", "zst"]],
  ["data", ["json", "yaml", "yml", "toml", "xml", "ini"]],
  ["subtitle", ["srt", "vtt", "ass", "ssa", "sub"]],
  ["font", ["ttf", "otf", "woff", "woff2"]],
  ["model3d", ["obj", "stl", "gltf", "glb", "ply", "fbx"]],
];
/** Accent color for a format id (by its category); muted gray when unknown. */
export function formatColor(id: string): string {
  const x = id.toLowerCase();
  for (const [cat, ids] of EXT_CATEGORY) if (ids.includes(x)) return categoryColor[cat];
  return "var(--muted)";
}

/** Localised category name. */
export const categoryName = (c: Category): string => t(`category.${c}`);

/** Subsequence fuzzy score; higher is better, -1 = no match. */
export function fuzzy(query: string, ...fields: string[]): number {
  const q = query.trim().toLowerCase();
  if (!q) return 0;
  let best = -1;
  for (const [fi, raw] of fields.entries()) {
    const t = raw.toLowerCase();
    let s = -1;
    if (t === q) s = 1000;
    else if (t.startsWith(q)) s = 800 - t.length;
    else if (t.includes(q)) s = 500 - t.indexOf(q);
    else {
      let ti = 0, run = 0, score = 0;
      for (const ch of q) {
        const idx = t.indexOf(ch, ti);
        if (idx < 0) { score = -1; break; }
        run = idx === ti ? run + 1 : 0;
        score += 10 + run * 5 - (idx - ti);
        ti = idx + 1;
      }
      s = score < 0 ? -1 : Math.max(1, score);
    }
    if (s >= 0) best = Math.max(best, s - fi);
  }
  return best;
}

export function dirname(p: string): string {
  const i = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
  return i > 0 ? p.slice(0, i) : p;
}
/** Image types whose EXIF (and GPS) can be edited. */
export function isPhotoPath(p: string): boolean {
  return /\.(jpe?g|png|webp|tiff?|heic|heif|avif)$/i.test(p);
}

export function basename(p: string): string {
  return p.slice(Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/")) + 1);
}

export function relativeTime(at: number, now = Date.now()): string {
  const s = Math.max(0, Math.round((now - at) / 1000));
  if (s < 45) return t("time.just_now");
  const m = Math.round(s / 60);
  if (m < 60) return t("time.minutes_ago", { count: m });
  const h = Math.round(m / 60);
  if (h < 24) return t("time.hours_ago", { count: h });
  const d = Math.round(h / 24);
  if (d < 30) return t("time.days_ago", { count: d });
  return formatDate(at);
}

/** Date in the UI language. */
export function formatDate(at: number | Date): string {
  return new Intl.DateTimeFormat(locale.value, { dateStyle: "medium" }).format(at);
}

/** Formats the image editor can decode and write back (vector and exotic formats are left out). */
export const editableImage = (id: string) =>
  ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tiff", "tif", "avif", "heic", "qoi", "tga", "ico"].includes(id);
