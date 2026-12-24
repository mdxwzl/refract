export type Category =
  | "image" | "vector" | "audio" | "video" | "document" | "spreadsheet" | "presentation"
  | "ebook" | "archive" | "data" | "subtitle" | "font" | "model3d";

export interface FormatInfo {
  id: string;
  name: string;
  category: Category;
  extensions: string[];
  mime: string;
}
export interface FormatRef {
  id: string;
  name: string;
  category: Category;
}
export interface CategoryGroup {
  id: Category;
  label: string;
  formats: FormatInfo[];
}
export interface Inspected {
  path: string;
  name: string;
  size: number;
  format: FormatRef | null;
  error: string | null;
}
export interface MissingTool {
  key: string;
  name: string;
  canInstall: boolean;
}
export interface TargetInfo {
  format: FormatInfo;
  ready: boolean;
  missingTools: MissingTool[];
  route: string | null;
  hops: number;
}
export type OptionKind =
  | { type: "int"; min: number; max: number; default: number }
  | { type: "float"; min: number; max: number; default: number }
  | { type: "bool"; default: boolean }
  | { type: "choice"; values: [string, string][]; default: string }
  | { type: "text"; default: string; placeholder: string };
export interface OptionSpec {
  key: string;
  label: string;
  help: string;
  kind: OptionKind;
  advanced: boolean;
}
export interface ToolStatus {
  key: string;
  name: string;
  unlocks: string;
  homepage: string;
  path: string | null;
  canInstall: boolean;
}
export interface BackendStatus {
  id: string;
  name: string;
  availability: { status: "ready" } | { status: "missing"; tool: string; hint: string };
  edges: number;
}
export interface Status {
  backends: BackendStatus[];
  tools: ToolStatus[];
  /** winget or Homebrew is there: engines can be installed with one click */
  packageManager: boolean;
  cpus: number;
  whisperModels: string[];
  version: string;
}
export interface JobSpec {
  id: string;
  input: string;
  from?: string;
  to: string;
  options: Record<string, string>;
  outputDir?: string;
  compress?: { level: number; opts?: Record<string, string> };
  /** output file name pattern, e.g. {date}_{name} */
  name?: string;
  /** 1-based position in the batch, for {n} */
  n?: number;
}
export interface CompressPlan {
  detail: string;
  specs: OptionSpec[];
  /** effective value of every option */
  values: Record<string, string>;
  outputFormat: string;
}
export interface CompressEstimate {
  bytes: number;
  detail: string;
}
import type { PaletteId } from "./palettes";
export interface WatchRule {
  folder: string;
  /** target format id */
  to: string;
  enabled: boolean;
}
export interface Preset {
  id: string;
  name: string;
  kind: "convert" | "compress";
  /** convert: source format id, empty = any */
  from?: string;
  /** convert: target format id */
  to?: string;
  /** convert options from the Options view */
  options?: Record<string, string>;
  /** compress: format the preset belongs to */
  formatId?: string;
  level?: number;
  /** compress: advanced overrides */
  opts?: Record<string, string>;
}
export interface ReleaseNotes {
  version: string;
  date: string;
  groups: { title: string; entries: string[] }[];
}
export interface Settings {
  /** version that ran last; a newer one shows what changed */
  lastVersion?: string;
  /** convert videos on the graphics card when it can (default on) */
  gpu?: boolean;
  presets?: Preset[];
  watchRules?: WatchRule[];
  theme: "system" | "light" | "dark";
  /** advanced section of the Compress view is open */
  compressAdvOpen?: boolean;
  ocrLang?: string;
  /** last used advanced values per format id */
  compressOpts?: Record<string, Record<string, string>>;
  /** values saved with "Save as default", per format id */
  compressSaved?: Record<string, Record<string, string>>;
  /** last used compression level (0-100) */
  compressLevel?: number;
  /** accent palette, default aurora */
  palette?: PaletteId;
  outputMode: "source" | "folder";
  outputDir: string;
  /** output file name pattern for convert and compress; empty keeps the default name */
  namePattern?: string;
  overwrite: boolean;
  /** 0 = automatic */
  concurrency: number;
  /** spot of the screen the window is anchored to */
  corner: Corner;
  /** global shortcut that opens the window, e.g. "Ctrl+Alt+K" */
  shortcut?: string;
  /** the first-run engine picker was shown */
  onboarded?: boolean;
  /** show ShareX upload buttons when ShareX is installed (default on) */
  sharex?: boolean;
  /** look for a newer Refract on GitHub at most once a day (default on) */
  checkUpdates?: boolean;
  /** epoch ms of the last update check */
  lastUpdateCheck?: number;
  /** UI language; auto follows the system */
  language?: "auto" | "en" | "de";
  /** Mica / Acrylic window background (default on) */
  translucent?: boolean;
  /** how opaque the translucent window is, 0–100 (default 60) */
  windowOpacity?: number;
  /** window size saved by the user in Settings (logical px); unset = 820x560 */
  savedW?: number;
  savedH?: number;
}
export type Corner =
  | "top-left"
  | "top-center"
  | "top-right"
  | "middle-left"
  | "center"
  | "middle-right"
  | "bottom-left"
  | "bottom-center"
  | "bottom-right";
export interface RouteInfo {
  options: OptionSpec[];
  engines: { id: string; name: string }[];
}
export interface UrlInfo {
  title: string;
  uploader: string | null;
  durationSec: number | null;
  thumbnail: string | null;
  playlist: { title: string; count: number } | null;
  maxHeight: number | null;
  maxAbr: number | null;
}
export interface DownloadExtra {
  start?: string;
  end?: string;
  playlist?: boolean;
  subtitles?: boolean;
}
export type DownloadKind = "video" | "audio";
export interface DownloadItem {
  id: string;
  url: string;
  title: string;
  kind: DownloadKind;
  quality: string;
  convertTo: string | null;
  /** generate an SRT with Whisper once the download is done */
  whisper?: boolean;
  progress: number;
  status: "running" | "done" | "error" | "cancelled";
  path?: string;
  message?: string;
  playlist?: boolean;
  /** playlist progress: item k of N */
  itemIndex?: number;
  itemTotal?: number;
  extra?: DownloadExtra;
}
export interface Site {
  id: string;
  name: string;
}
export interface UrlCheck {
  supported: boolean;
  site: string | null;
  via: string;
  detail: string | null;
}
export interface AppUpdate {
  version: string;
  url: string;
  /** the app can install it by itself; otherwise only the release page is offered */
  installable: boolean;
}

export interface MetaField {
  key: string;
  label: string;
  value: string | null;
  editable: boolean;
  kind: "text" | "datetime" | "number";
}
export interface MetaGroup {
  id: string;
  label: string;
  fields: MetaField[];
}
export interface Meta {
  path: string;
  kind: "photo" | "audio" | "video" | "document" | "other";
  groups: MetaGroup[];
}
/** `null` removes the value. */
export interface MetaChanges {
  set: Record<string, string | null>;
}
export interface StripOptions {
  gpsOnly?: boolean;
  keepOrientation?: boolean;
  keepCover?: boolean;
}
export interface StripResult {
  path: string;
  removed: string[];
  error: string | null;
}

export interface HistoryEntry {
  id: string;
  kind: "convert" | "download";
  /** input file name, or the download title */
  name: string;
  /** every file written; the first one is the main output */
  outputs: string[];
  /** target format id */
  to: string;
  bytes?: number;
  /** epoch ms */
  at: number;
}

export interface PdfInfo {
  pages: number;
  widthPt: number;
  heightPt: number;
  version: string;
  encrypted: boolean;
  hasText: boolean;
  title: string | null;
  sizeBytes: number;
}
export type PdfOp =
  | { op: "merge"; inputs: string[]; a4: boolean }
  | { op: "split"; input: string; ranges?: string }
  | { op: "extract" | "delete"; input: string; pages: string }
  | { op: "rotate"; input: string; angle: number; pages?: string }
  | { op: "ocr"; input: string; lang: string };
export type PdfRequest = { id: string; outputDir?: string; overwrite?: boolean } & PdfOp;
export interface PdfDone {
  outputs: string[];
  outputBytes: number | null;
  elapsedMs: number;
  summary: string;
}

export interface VideoInfo {
  duration: number;
  width: number;
  height: number;
  hasAudio: boolean;
  sizeBytes: number;
}
export type VideoOp =
  | { op: "clip"; input: string; start?: string; end?: string; to: "gif" | "mp4" | "webm"; fps?: number; width?: number; fast: boolean; looping: boolean }
  | { op: "mute"; input: string }
  | { op: "audio"; input: string; to: string }
  | { op: "join"; inputs: string[] }
  | { op: "subs"; input: string; srt?: string; whisper: boolean; model?: string; language?: string; fontSize: number; margin: number }
  | { op: "speed"; input: string; factor: number }
  | { op: "rotate"; input: string; angle: number };
export type VideoRequest = { id: string; outputDir?: string; overwrite?: boolean } & VideoOp;
export interface VideoDone {
  outputs: string[];
  outputBytes: number | null;
  elapsedMs: number;
  format: string;
  summary: string;
}

export interface AudioInfo {
  duration: number | null;
  sampleRate: number;
  channels: number;
  sizeBytes: number;
}
export interface AudioPeaks {
  duration: number;
  /** min0, max0, min1, max1, ... in -1..1 */
  peaks: number[];
}
export type AudioOp =
  | { op: "normalize"; input: string; target: string }
  | { op: "trim"; input: string; start?: string; end?: string }
  | { op: "fade"; input: string; fadeIn: number; fadeOut: number }
  | { op: "silence"; input: string; thresholdDb: number; minDuration: number; edgesOnly: boolean }
  | { op: "volume"; input: string; db: number }
  | { op: "speed"; input: string; factor: number }
  | { op: "pitch"; input: string; semitones: number }
  | { op: "channels"; input: string; channels: 1 | 2 }
  | { op: "join"; inputs: string[] }
  | { op: "split"; input: string; every: string };
export type AudioRequest = { id: string; to?: string; outputDir?: string; overwrite?: boolean } & AudioOp;
export interface AudioDone {
  outputs: string[];
  outputBytes: number | null;
  elapsedMs: number;
  format: string;
  summary: string;
  loudness: { target: number; input: number; output: number; inputTruePeak: number; outputTruePeak: number } | null;
}

export interface EditPreview {
  dataUrl: string;
  width: number;
  height: number;
  bytes: number;
}
export type EditResize =
  | { mode: "width"; w: number }
  | { mode: "height"; h: number }
  | { mode: "percent"; percent: number }
  | { mode: "fit" | "exact"; w: number; h: number };
/** a brush stroke correcting the cut-out, in pixels of the full, unrotated picture */
export interface EditStroke {
  erase: boolean;
  /** stop at edges: only what belongs to the picture under the centre of the brush */
  smart: boolean;
  radius: number;
  points: [number, number][];
}
export interface EditRequest {
  input: string;
  rotate: number;
  flipH: boolean;
  flipV: boolean;
  crop?: { x: number; y: number; w: number; h: number };
  resize?: EditResize;
  removeBg?: { color?: string; feather: number; strokes?: EditStroke[] };
  outputDir?: string;
  overwrite?: boolean;
  /** write exactly here, replacing what is there (Save / Save as) */
  output?: string;
}
export interface EditDone {
  output: string;
  width: number;
  height: number;
  bytes: number;
  elapsedMs: number;
}
