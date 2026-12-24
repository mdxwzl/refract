import { invoke } from "@tauri-apps/api/core";
import type { EditDone, EditPreview, EditRequest, PdfInfo, PdfRequest, PdfDone, VideoInfo, VideoRequest, VideoDone, AudioInfo, AudioPeaks, AudioRequest, AudioDone, Meta, MetaChanges, StripOptions, StripResult, CategoryGroup, CompressEstimate, CompressPlan, DownloadExtra, DownloadKind, UrlInfo, Site, UrlCheck, AppUpdate, WatchRule, Inspected, JobSpec, RouteInfo, Status, TargetInfo, EditStroke, ReleaseNotes } from "./types";

export interface EditsBeforeBg {
  /** Clockwise degrees: 0, 90, 180, 270. */
  rotate?: number;
  flipH?: boolean;
  flipV?: boolean;
  /** Crop in full-size pixels of the flipped/rotated image. */
  crop?: { x: number; y: number; w: number; h: number } | null;
}

export const api = {
  listFormats: () => invoke<CategoryGroup[]>("list_formats"),
  outputFormats: () => invoke<CategoryGroup[]>("output_formats"),
  inspectFiles: (paths: string[]) => invoke<Inspected[]>("inspect_files", { paths }),
  targets: (from: string) => invoke<TargetInfo[]>("targets", { from }),
  commonTargets: (froms: string[]) => invoke<TargetInfo[]>("common_targets", { froms }),
  routeOptions: (from: string, to: string) => invoke<RouteInfo>("route_options", { from, to }),
  convert: (jobs: JobSpec[], settings: { overwrite: boolean; concurrency?: number }) =>
    invoke<void>("convert", { jobs, settings }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  cancelAll: () => invoke<void>("cancel_all"),
  backendStatus: () => invoke<Status>("backend_status"),
  installTool: (key: string) => invoke<void>("install_tool", { key }),
  /** Let video conversions use the graphics card. */
  setGpu: (on: boolean) => invoke<void>("set_gpu", { on }),
  /** The hardware video encoder that works here; the first call tries it out. */
  gpuName: () => invoke<string | null>("gpu_name"),
  /** Changelog of the versions after `since`; without it only the running one. */
  whatsNew: (since?: string) => invoke<ReleaseNotes[]>("whats_new", { since }),
  /** Starts every engine once: takes a second or two. */
  toolVersions: () => invoke<Record<string, string>>("tool_versions"),
  toolDisk: () => invoke<{ key: string; size: number | null; removal: "managed" | "winget" | "brew" | "manual" }[]>("tool_disk"),
  uninstallTool: (key: string) => invoke<string>("uninstall_tool", { key }),
  openPath: (path: string) => invoke<void>("open_path", { path }),
  revealPath: (path: string) => invoke<void>("reveal_path", { path }),
  copyFiles: (paths: string[]) => invoke<void>("copy_files", { paths }),
  pathsExist: (paths: string[]) => invoke<boolean[]>("paths_exist", { paths }),
  explorerMenuEnabled: () => invoke<boolean>("explorer_menu_enabled"),
  setExplorerMenu: (enabled: boolean) => invoke<void>("set_explorer_menu", { enabled }),
  compressPlan: (format: string, level: number, opts?: Record<string, string>) => invoke<CompressPlan>("compress_plan", { format, level, opts }),
  compressEstimate: (path: string, format: string, level: number, opts?: Record<string, string>) =>
    invoke<CompressEstimate>("compress_estimate", { path, format, level, opts }),
  editPreview: (path: string) => invoke<EditPreview>("edit_preview", { path }),
  /** Frees the memory of the picture that was open in the editor. */
  editClose: () => invoke<void>("edit_close"),
  editRun: (req: EditRequest) => invoke<EditDone>("edit_run", { req }),
  pdfInfo: (path: string) => invoke<PdfInfo>("pdf_info", { path }),
  pdfLangs: () => invoke<string[]>("pdf_langs"),
  pdfRun: (req: PdfRequest) => invoke<PdfDone>("pdf_run", { req }),
  videoInfo: (path: string) => invoke<VideoInfo>("video_info", { path }),
  videoThumbs: (path: string, duration: number, count: number) => invoke<string[]>("video_thumbs", { path, duration, count }),
  videoRun: (req: VideoRequest) => invoke<VideoDone>("video_run", { req }),
  audioInfo: (path: string) => invoke<AudioInfo>("audio_info", { path }),
  audioRun: (req: AudioRequest) => invoke<AudioDone>("audio_run", { req }),
  audioPeaks: (id: string, path: string, buckets: number) => invoke<AudioPeaks>("audio_peaks", { id, path, buckets }),
  audioAllow: (path: string) => invoke<void>("audio_allow", { path }),
  audioPreview: (id: string, path: string) => invoke<string>("audio_preview", { id, path }),
  nameExample: (pattern: string, source: string, format: string) => invoke<string>("name_example", { pattern, source, format }),
  metaRead: (path: string) => invoke<Meta>("meta_read", { path }),
  metaWrite: (path: string, changes: MetaChanges) => invoke<void>("meta_write", { path, changes }),
  metaStrip: (paths: string[], options?: StripOptions) => invoke<StripResult[]>("meta_strip", { paths, options }),
  setWatchRules: (rules: WatchRule[]) => invoke<void>("set_watch_rules", { rules }),
  thumbnail: (path: string) => invoke<string | null>("thumbnail", { path }),
  /** Anchor the window at a corner with a size (logical px); the first call shows it. */
  placeWindow: (corner: string, width?: number, height?: number) => invoke<void>("place_window", { corner, width, height }),
  /** Window theme (null = system) and the translucent background; resolves to "mica", "acrylic" or "none". */
  setWindowLook: (translucent: boolean, theme: string | null) => invoke<string>("set_window_look", { translucent, theme }),
  initialFiles: () => invoke<string[]>("initial_files"),
  urlInfo: (url: string) => invoke<UrlInfo>("url_info", { url }),
  downloadUrl: (id: string, url: string, kind: DownloadKind, quality: string | null, outputDir: string | null, extra?: DownloadExtra) =>
    invoke<void>("download_url", { id, url, kind, quality, outputDir, extra }),
  cancelDownload: (id: string) => invoke<void>("cancel_download", { id }),
  /** Hide to the tray. */
  hideWindow: () => invoke<void>("hide_window"),
  /** Set (or clear with null) the global shortcut that opens the window. */
  sharexAvailable: () => invoke<boolean>("sharex_available"),
  sharexUpload: (paths: string[]) => invoke<void>("sharex_upload", { paths }),
  setAppIcon: (palette: string) => invoke<void>("set_app_icon", { palette }),
  supportedSites: () => invoke<Site[]>("supported_sites"),
  checkSiteUrl: (url: string) => invoke<UrlCheck>("check_site_url", { url }),
  /** Offline host match only. */
  matchSiteHost: (url: string) => invoke<Site | null>("match_site_host", { url }),
  /** Save PNG bytes from the clipboard; resolves to the file path. */
  saveClipboardImage: (png: Uint8Array, name: string) =>
    invoke<string>("save_clipboard_image", png, { headers: { "x-name": name } }),
  clipboardFiles: () => invoke<string[]>("clipboard_files"),
  updateYtdlp: () => invoke<string>("update_ytdlp"),
  checkAppUpdate: () => invoke<AppUpdate | null>("check_app_update"),
  /** Download and start the newest installer; the app closes. Only comes back when it failed. */
  installAppUpdate: () => invoke<void>("install_app_update"),
  setShortcut: (accelerator: string | null) => invoke<void>("set_shortcut", { accelerator }),
  /**
   * Background-removal preview (max 640 px, PNG data URL). Newer calls supersede older ones: a superseded call
   * rejects with "superseded", which callers should ignore.
   */
  edBgPreview: (path: string, editsBeforeBg?: EditsBeforeBg, color?: string | null, feather?: number, strokes?: EditStroke[]) =>
    invoke<string>("edit_bg_preview", { path, editsBeforeBg: editsBeforeBg ?? null, color: color ?? null, feather: feather ?? 0, strokes: strokes ?? null }),
  /** Put the picture with all pending edits on the clipboard; no file is written. */
  editCopy: (req: EditRequest) => invoke<void>("edit_copy", { req }),
  /** Text in the picture (oriented like the editor; `edits.crop` limits it to a part), via the system's OCR engine. */
  edOcr: (path: string, edits?: EditsBeforeBg) => invoke<string>("edit_ocr", { path, edits: edits ?? null }),
  /** Tells the backend (tray menu, Explorer entry) which language the UI uses. */
  setLocaleBackend: (locale: "en" | "de") => invoke<void>("set_locale", { locale }),
};
