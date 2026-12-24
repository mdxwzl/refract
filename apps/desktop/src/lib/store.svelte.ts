import { listen } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { t, type TKey } from "./i18n.svelte";
import { basename, editableImage } from "./util";
import { friendlyError } from "./errors";
import type { AppUpdate, DownloadExtra, DownloadItem, FormatRef, HistoryEntry, Preset, ReleaseNotes, Settings, Status, TargetInfo } from "./types";

/** formats the compress feature handles */
export const compressible = (id: string) =>
  ["jpg", "png", "webp", "avif", "gif", "pdf", "mp4", "mov", "mkv", "webm", "mp3", "m4a", "ogg", "opus", "wav", "flac"].includes(id);

/** yt-dlp errors that a newer yt-dlp usually fixes */
export const isExtractorError = (msg: string | undefined) =>
  !!msg && /unable to extract|sign in to confirm|http error 403|nsig extraction failed|unsupported url|requested format is not available/i.test(msg);

const DAY = 24 * 3600 * 1000;

export type ItemStatus = "idle" | "queued" | "running" | "done" | "error";

let nextId = 1;

export class QueueItem {
  id = `job-${nextId++}`;
  path: string;
  name: string;
  size: number;
  format: FormatRef | null;
  detectError: string | null;
  to = $state<string | null>(null);
  status = $state<ItemStatus>("idle");
  progress = $state(0);
  outputs = $state<string[]>([]);
  message = $state("");
  errorCode = $state("");
  elapsedMs = $state(0);
  options = $state<Record<string, string>>({});
  thumb = $state<string | null>(null);
  /** set while/after a same-format compression job */
  compressing = $state(false);
  /** size of the output file, when known */
  outBytes = $state<number | null>(null);
  note = $state<string | null>(null);

  constructor(i: { path: string; name: string; size: number; format: FormatRef | null; error: string | null }) {
    this.path = i.path;
    this.name = i.name;
    this.size = i.size;
    this.format = i.format;
    this.detectError = i.error;
  }
  get busy() {
    return this.status === "queued" || this.status === "running";
  }
  get runnable() {
    return !!this.to && !!this.format && (this.status === "idle" || this.status === "error");
  }
}

export interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  text: string;
}

const DEFAULTS: Settings = { theme: "system", outputMode: "source", outputDir: "", overwrite: false, concurrency: 0, corner: "center" };

// Keys were "ts.*" before the rename to Refract; move old data over once.
for (const k of ["settings", "recent", "history"]) {
  const old = localStorage.getItem(`ts.${k}`);
  if (old !== null && localStorage.getItem(`refract.${k}`) === null) localStorage.setItem(`refract.${k}`, old);
  localStorage.removeItem(`ts.${k}`);
}

function load<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    return raw ? { ...fallback, ...JSON.parse(raw) } : fallback;
  } catch {
    return fallback;
  }
}

export type MenuItem =
  | { label: string; icon?: unknown; run: () => void; danger?: boolean; disabled?: boolean; submenu?: MenuItem[] }
  | { separator: true };
export type MenuState = { x: number; y: number; items: MenuItem[] } | null;

export type PickerState = { kind: "row"; itemId: string; rect?: DOMRect } | { kind: "all"; rect?: DOMRect } | null;

/** the pages of the sidebar */
export type ViewId = "files" | "download" | "convert" | "compress" | "image" | "video" | "audio" | "pdf" | "subtitles" | "metadata" | "history" | "settings";
/** the tools (a view that works on a chosen file) */
export type ToolId = "convert" | "compress" | "image" | "video" | "audio" | "pdf" | "subtitles" | "metadata";
export const TOOL_IDS: ToolId[] = ["convert", "compress", "image", "video", "audio", "pdf", "subtitles", "metadata"];

class AppStore {
  items = $state<QueueItem[]>([]);
  settings = $state<Settings>(load("refract.settings", DEFAULTS));
  recent = $state<string[]>(load("refract.recent", { v: [] as string[] }).v);
  history = $state<HistoryEntry[]>(load("refract.history", { v: [] as HistoryEntry[] }).v);
  /** the page shown in the content area */
  view = $state<ViewId>("files");
  toasts = $state<Toast[]>([]);
  dragging = $state(false);
  adding = $state(false);
  picker = $state.raw<PickerState>(null);
  menu = $state.raw<MenuState>(null);
  paletteOpen = $state(false);
  /** queue item the options sub-view (of Files) is open for */
  optionsFor = $state<string | null>(null);
  /** supported-sites sub-view (of Download) */
  sitesOpen = $state(false);
  /** queue items the Subtitles tool works on */
  subsFor = $state<string[]>([]);
  /** newer Refract release found on GitHub */
  appUpdate = $state<AppUpdate | null>(null);
  updateBannerHidden = $state(false);
  /** 0..1 while the new version is being downloaded, else null */
  updateProgress = $state<number | null>(null);
  updatingYtdlp = $state(false);
  checkingUpdate = $state(false);
  /** queue item the compress view is open for */
  compressFor = $state<string | null>(null);
  /** image path the Edit image view is open for */
  editFor = $state<string | null>(null);
  /** PDF path the PDF tools view is open for */
  pdfFor = $state<string | null>(null);
  /** video path the Video tools view is open for */
  videoFor = $state<string | null>(null);
  /** audio path the Audio tools view is open for */
  audioFor = $state<string | null>(null);
  /** a join of videos is running */
  joining = $state(false);
  /** a merge into one PDF is running */
  merging = $state(false);
  /** file path the metadata view is open for */
  metaFor = $state<string | null>(null);
  /** link pasted on the main view, picked up by the download view */
  pendingUrl = $state<string | null>(null);
  downloads = $state<DownloadItem[]>([]);
  status = $state.raw<Status | null>(null);
  installing = $state<string[]>([]);
  /** 0..1 progress of the running install (Whisper and its models report it) */
  installProgress = $state<Record<string, number>>({});
  /** bumped when tools change so cached targets are reloaded */
  toolsVersion = $state(0);

  private targetCache = new Map<string, Promise<TargetInfo[]>>();
  private targetsDone = new Map<string, TargetInfo[]>();
  private toastId = 1;
  private batchOk = 0;
  private batchFail = 0;
  private byId = new Map<string, QueueItem>();

  /** Switch page; sub-views and overlays are closed. */
  go(v: ViewId) {
    this.view = v;
    this.picker = null;
    this.optionsFor = null;
    this.sitesOpen = false;
    this.paletteOpen = false;
    this.menu = null;
  }
  /** Queue files a tool can work on. */
  toolItems(tool: ToolId): QueueItem[] {
    return this.items.filter((i) => {
      const f = i.format;
      if (!f || i.busy) return false;
      switch (tool) {
        case "convert":
        case "metadata":
          return true;
        case "compress":
          return compressible(f.id);
        case "image":
          return f.category === "image" && editableImage(f.id);
        case "video":
          return f.category === "video";
        case "audio":
          return f.category === "audio";
        case "pdf":
          return f.id === "pdf";
        case "subtitles":
          return f.category === "audio" || f.category === "video";
      }
    });
  }
  /** Path the tool currently works on (the queue file for compress, the chosen file otherwise). */
  toolPath(tool: ToolId): string | null {
    switch (tool) {
      case "compress":
        return this.items.find((i) => i.id === this.compressFor)?.path ?? null;
      case "image":
        return this.editFor;
      case "video":
        return this.videoFor;
      case "audio":
        return this.audioFor;
      case "pdf":
        return this.pdfFor;
      case "metadata":
        return this.metaFor;
      case "subtitles":
        return this.subItems[0]?.path ?? null;
      case "convert":
        return this.picker?.kind === "row" ? (this.items.find((i) => i.id === (this.picker as { itemId: string }).itemId)?.path ?? null) : null;
    }
  }
  get subItems(): QueueItem[] {
    return this.subsFor.map((id) => this.byId.get(id)).filter((i): i is QueueItem => !!i);
  }
  /** Work on a queue file in a tool (opens the tool's page). */
  openTool(tool: ToolId, item: QueueItem) {
    this.go(tool);
    switch (tool) {
      case "convert":
        this.picker = { kind: "row", itemId: item.id };
        break;
      case "compress":
        this.compressFor = item.id;
        break;
      case "image":
        this.editFor = item.path;
        break;
      case "video":
        this.videoFor = item.path;
        break;
      case "audio":
        this.audioFor = item.path;
        break;
      case "pdf":
        this.pdfFor = item.path;
        break;
      case "metadata":
        this.metaFor = item.path;
        break;
      case "subtitles":
        this.subsFor = [item.id];
        break;
    }
  }
  /** The convert page for every queued file ("All to…"). */
  openConvertAll() {
    this.go("convert");
    this.picker = { kind: "all" };
  }
  /** After files were added by the user: a tool page that was waiting for a file picks the first fitting one. */
  autoSelect(added: QueueItem[]) {
    const tool = this.view as ToolId;
    if (!TOOL_IDS.includes(tool) || tool === "convert") return;
    if (this.toolPath(tool) && tool !== "subtitles") return;
    const fit = added.filter((a) => this.toolItems(tool).includes(a));
    if (!fit.length) {
      if (added.length) this.toast("info", t("toast.none_fit"));
      return;
    }
    if (tool === "subtitles") this.subsFor = [...new Set([...this.subsFor, ...fit.map((f) => f.id)])];
    else this.openTool(tool, fit[0]);
  }
  async addAndSelect(paths: string[]) {
    this.autoSelect(await this.addPaths(paths));
  }
  /** Open the file dialog and select the result in a tool. */
  async browseFor(tool: ToolId, filters?: { name: string; extensions: string[] }[]) {
    const r = await openDialog({ multiple: tool === "subtitles", title: t("toast.dialog_file"), filters });
    if (!r) return;
    await this.addAndSelect(Array.isArray(r) ? r : [r]);
  }

  get runnableCount() {
    return this.items.filter((i) => i.runnable).length;
  }
  get activeCount() {
    return this.items.filter((i) => i.busy).length;
  }
  get finishedCount() {
    return this.items.filter((i) => i.status === "done").length;
  }

  persist() {
    localStorage.setItem("refract.settings", JSON.stringify(this.settings));
    localStorage.setItem("refract.recent", JSON.stringify({ v: this.recent }));
  }

  addHistory(e: Omit<HistoryEntry, "id" | "at">) {
    if (!e.outputs.length) return;
    this.history = [{ ...e, id: `h-${Date.now()}-${Math.random().toString(36).slice(2, 6)}`, at: Date.now() }, ...this.history].slice(0, 300);
    this.saveHistory();
  }
  openMenu(e: MouseEvent, items: MenuItem[]) {
    e.preventDefault();
    e.stopPropagation();
    this.menu = { x: e.clientX, y: e.clientY, items };
  }
  closeMenu() {
    this.menu = null;
  }
  removeHistory(id: string) {
    this.history = this.history.filter((h) => h.id !== id);
    this.saveHistory();
  }
  clearHistory() {
    this.history = [];
    this.saveHistory();
  }
  private saveHistory() {
    try {
      localStorage.setItem("refract.history", JSON.stringify({ v: this.history }));
    } catch {
      /* quota: history is best effort */
    }
  }

  toast(kind: Toast["kind"], text: string) {
    const id = this.toastId++;
    this.toasts.push({ id, kind, text: kind === "error" ? friendlyError(text) : text });
    setTimeout(() => this.dismissToast(id), kind === "error" ? 7000 : 4000);
  }
  dismissToast(id: number) {
    this.toasts = this.toasts.filter((t) => t.id !== id);
  }

  // ---- adding files
  async addPaths(paths: string[]): Promise<QueueItem[]> {
    const result: QueueItem[] = [];
    if (!paths.length) return result;
    this.adding = true;
    try {
      const found = await api.inspectFiles(paths);
      const have = new Set(this.items.map((i) => i.path));
      let added = 0;
      for (const f of found) {
        if (have.has(f.path)) {
          const ex = this.items.find((i) => i.path === f.path);
          if (ex) result.push(ex);
          continue;
        }
        const it = new QueueItem(f);
        result.push(it);
        this.items.push(it);
        this.byId.set(it.id, it);
        added++;
        if (f.format?.category === "image") {
          this.loadThumb(it);
        }
      }
      if (!added && found.length) this.toast("info", t("toast.already_queued"));
      const bad = found.filter((f) => !f.format).length;
      if (bad) this.toast("error", t("toast.unrecognised", { count: bad }));
      // If every file shares one format, preselect the last used target when possible.
    } catch (e) {
      this.toast("error", String(e));
    } finally {
      this.adding = false;
    }
    return result;
  }
  /** Thumbnails decode the whole picture, so only a few at a time: a folder of photos would fill the memory. */
  private thumbQueue: QueueItem[] = [];
  private thumbsRunning = 0;
  private loadThumb(it: QueueItem) {
    this.thumbQueue.push(it);
    if (this.thumbsRunning < 4) void this.thumbWorker();
  }
  private async thumbWorker() {
    this.thumbsRunning++;
    for (let it = this.thumbQueue.shift(); it; it = this.thumbQueue.shift()) {
      if (!this.byId.has(it.id)) continue; // removed from the queue meanwhile
      const png = await api.thumbnail(it.path).catch(() => null);
      it.thumb = png ? `data:image/png;base64,${png}` : null;
    }
    this.thumbsRunning--;
  }
  async browseFiles(opts: { compress?: boolean } = {}) {
    const r = await openDialog({ multiple: true, title: opts.compress ? t("compress.choose_files") : t("toast.dialog_add") });
    if (!r) return;
    const added = await this.addPaths(Array.isArray(r) ? r : [r]);
    if (!opts.compress) return;
    const first = added[0];
    if (first?.format && compressible(first.format.id)) this.openTool("compress", first);
    else if (first) this.toast("info", t("toast.cannot_compress"));
  }
  async browseFolder() {
    const r = await openDialog({ directory: true, title: t("toast.dialog_folder") });
    if (r) await this.addPaths([r as string]);
  }
  async chooseOutputDir() {
    const r = await openDialog({ directory: true, title: t("toast.dialog_output") });
    if (r) {
      this.settings.outputDir = r as string;
      this.settings.outputMode = "folder";
      this.persist();
    }
  }

  // ---- watch folders
  syncWatch() {
    api.setWatchRules($state.snapshot(this.settings.watchRules ?? [])).catch((e) => this.toast("error", String(e)));
  }
  async addWatchRule(to: string) {
    const r = await openDialog({ directory: true, title: t("settings.watch_pick") });
    if (!r || typeof r !== "string") return;
    this.settings.watchRules = [...(this.settings.watchRules ?? []), { folder: r, to, enabled: true }];
    this.persist();
    this.syncWatch();
  }
  removeWatchRule(i: number) {
    this.settings.watchRules = (this.settings.watchRules ?? []).filter((_, k) => k !== i);
    this.persist();
    this.syncWatch();
  }
  toggleWatchRule(i: number) {
    const r = this.settings.watchRules?.[i];
    if (!r) return;
    r.enabled = !r.enabled;
    this.persist();
    this.syncWatch();
  }
  private async watchedFile(path: string, to: string) {
    const added = await this.addPaths([path]);
    const it = added.find((a) => a.path === path);
    if (!it?.format || it.busy) return;
    const ts = await this.targetsFor(it.format.id);
    if (!ts.some((t) => t.format.id === to && t.ready)) {
      this.toast("info", t("toast.cannot_convert", { name: it.name, format: to.toUpperCase() }));
      return;
    }
    this.setTarget(it, to);
    this.start([it]);
  }

  // ---- targets
  targetsFor(formatId: string): Promise<TargetInfo[]> {
    let p = this.targetCache.get(formatId);
    if (!p) {
      p = api.targets(formatId);
      this.targetCache.set(formatId, p);
      p.then((t) => this.targetsDone.set(formatId, t)).catch(() => {});
    }
    return p;
  }

  // ---- presets
  get presets(): Preset[] {
    return this.settings.presets ?? [];
  }
  addPreset(p: Omit<Preset, "id">) {
    const name = p.name.trim();
    if (!name) return;
    this.settings.presets = [...this.presets, { ...p, name, id: `p-${Date.now()}-${Math.random().toString(36).slice(2, 6)}` }];
    this.persist();
    this.toast("success", t("toast.preset_saved", { name }));
  }
  renamePreset(id: string, name: string) {
    const n = name.trim();
    if (!n) return;
    this.settings.presets = this.presets.map((p) => (p.id === id ? { ...p, name: n } : p));
    this.persist();
  }
  deletePreset(id: string) {
    this.settings.presets = this.presets.filter((p) => p.id !== id);
    this.persist();
  }
  describePreset(p: Preset): string {
    if (p.kind === "compress") return t("preset.compress", { format: (p.formatId ?? "").toUpperCase(), level: p.level ?? 50 });
    const o = Object.entries(p.options ?? {}).map(([k, v]) => `${k.replace(/-/g, " ")} ${v}`);
    return [`${p.from ? p.from.toUpperCase() + " → " : "→ "}${(p.to ?? "").toUpperCase()}`, ...o].join(" · ");
  }
  /** Warms the target cache so presetFits can answer synchronously. */
  warmTargets(formatId: string) {
    void this.targetsFor(formatId);
  }
  /** Does the preset fit a file of this format? (convert presets need the targets loaded, see warmTargets) */
  presetFits(p: Preset, formatId: string | undefined): boolean {
    if (!formatId) return false;
    if (p.kind === "compress") return p.formatId === formatId && compressible(formatId);
    if (!p.to || (p.from && p.from !== formatId)) return false;
    return !!this.targetsDone.get(formatId)?.some((t) => t.format.id === p.to && t.ready);
  }
  applyPreset(p: Preset, item: QueueItem) {
    if (item.busy || !this.presetFits(p, item.format?.id)) return false;
    if (p.kind === "compress") {
      this.startCompress([item], p.level ?? 50, { ...(p.opts ?? {}) });
    } else {
      this.setTarget(item, p.to!);
      item.options = { ...(p.options ?? {}) };
      item.compressing = false;
    }
    return true;
  }
  /** Apply to every idle item it fits; convert presets only set the target. */
  async applyPresetToAll(p: Preset) {
    let n = 0;
    for (const it of this.items) {
      if (!it.format || it.busy) continue;
      await this.targetsFor(it.format.id);
      if (this.applyPreset(p, it)) n++;
    }
    this.toast(n ? "success" : "info", n ? t("toast.preset_applied", { name: p.name, count: n }) : t("toast.preset_none", { name: p.name }));
  }

  setTarget(item: QueueItem, to: string) {
    item.to = to;
    item.options = {};
    if (item.status === "done" || item.status === "error") item.status = "idle";
    this.useRecent(to);
  }
  /** Apply a target to every idle file that can reach it. */
  async setAllTarget(to: string) {
    for (const it of this.items) {
      if (!it.format || it.busy) continue;
      const ts = await this.targetsFor(it.format.id);
      if (ts.some((t) => t.format.id === to && t.ready)) this.setTarget(it, to);
    }
  }
  useRecent(id: string) {
    this.recent = [id, ...this.recent.filter((r) => r !== id)].slice(0, 6);
    this.persist();
  }

  // ---- running
  outDir() {
    return this.settings.outputMode === "folder" && this.settings.outputDir ? this.settings.outputDir : undefined;
  }
  start(list: QueueItem[] = this.items) {
    const run = list.filter((i) => i.runnable);
    if (!run.length) return;
    this.batchOk = this.batchFail = 0;
    for (const it of run) {
      it.status = "queued";
      it.progress = 0;
      it.message = "";
      it.compressing = false;
      it.outBytes = null;
      it.note = null;
    }
    api
      .convert(
        run.map((it, i) => ({
          id: it.id,
          input: it.path,
          from: it.format!.id,
          to: it.to!,
          options: { ...it.options },
          outputDir: this.outDir(),
          name: this.settings.namePattern?.trim() || undefined,
          n: i + 1,
        })),
        { overwrite: this.settings.overwrite, concurrency: this.settings.concurrency || undefined },
      )
      .catch((e) => {
        for (const it of run) this.fail(it, String(e), "other");
      });
  }
  /** Compress files in place of their format: `<name>-compressed.<ext>`. */
  startCompress(list: QueueItem[], level: number, opts?: Record<string, string>) {
    const run = list.filter((i) => i.format && compressible(i.format.id) && !i.busy);
    if (!run.length) return;
    this.batchOk = this.batchFail = 0;
    for (const it of run) {
      it.status = "queued";
      it.progress = 0;
      it.message = "";
      it.compressing = true;
      it.outBytes = null;
      it.note = null;
    }
    this.settings.compressLevel = level;
    this.persist();
    api
      .convert(
        run.map((it, i) => ({
          id: it.id,
          input: it.path,
          from: it.format!.id,
          to: it.format!.id,
          options: {},
          outputDir: this.outDir(),
          compress: { level, opts: opts ?? this.settings.compressOpts?.[it.format!.id] },
          name: this.settings.namePattern?.trim() || undefined,
          n: i + 1,
        })),
        { overwrite: this.settings.overwrite, concurrency: this.settings.concurrency || undefined },
      )
      .catch((e) => {
        for (const it of run) this.fail(it, String(e), "other");
      });
  }
  compressAll() {
    this.startCompress(this.items, this.settings.compressLevel ?? 50);
  }
  cancel(item: QueueItem) {
    api.cancelJob(item.id);
  }
  cancelAll() {
    api.cancelAll();
  }
  retry(item: QueueItem) {
    if (item.compressing) this.startCompress([item], this.settings.compressLevel ?? 50);
    else this.start([item]);
  }
  remove(item: QueueItem) {
    if (item.busy) api.cancelJob(item.id);
    this.items = this.items.filter((i) => i !== item);
    this.byId.delete(item.id);
    if (this.optionsFor === item.id) this.optionsFor = null;
    if (this.compressFor === item.id) this.compressFor = null;
    this.subsFor = this.subsFor.filter((id) => id !== item.id);
    if (this.picker?.kind === "row" && this.picker.itemId === item.id) this.picker = null;
    this.dropStale([item.path]);
  }
  /** Tools that work on a path (not a queue id) let go of files that are no longer in the queue. */
  private dropStale(removed: string[]) {
    const gone = (p: string | null) => !!p && removed.includes(p) && !this.items.some((i) => i.path === p);
    if (gone(this.editFor)) this.editFor = null;
    if (gone(this.pdfFor)) this.pdfFor = null;
    if (gone(this.videoFor)) this.videoFor = null;
    if (gone(this.audioFor)) this.audioFor = null;
    if (gone(this.metaFor)) this.metaFor = null;
  }
  /** Close the file a tool works on (the x on the header chip); the tool shows its drop zone again. */
  closeTool(tool: ToolId) {
    switch (tool) {
      case "compress":
        this.compressFor = null;
        break;
      case "image":
        this.editFor = null;
        break;
      case "video":
        this.videoFor = null;
        break;
      case "audio":
        this.audioFor = null;
        break;
      case "pdf":
        this.pdfFor = null;
        break;
      case "metadata":
        this.metaFor = null;
        break;
      case "subtitles":
        this.subsFor = [];
        break;
      case "convert":
        this.picker = null;
        break;
    }
  }
  clearFinished() {
    const done = this.items.filter((i) => i.status === "done");
    for (const it of done) this.byId.delete(it.id);
    this.items = this.items.filter((i) => i.status !== "done");
    if (!this.items.some((i) => i.id === this.compressFor)) this.compressFor = null;
    this.subsFor = this.subsFor.filter((id) => this.byId.has(id));
    this.dropStale(done.map((i) => i.path));
  }
  clearAll() {
    this.cancelAll();
    const all = this.items.map((i) => i.path);
    this.items = [];
    this.byId.clear();
    this.optionsFor = null;
    this.compressFor = null;
    this.subsFor = [];
    this.picker = null;
    this.dropStale(all);
  }

  private fail(it: QueueItem, message: string, code: string) {
    if (code === "cancelled") {
      it.status = "idle";
      it.progress = 0;
    } else {
      it.status = "error";
      it.message = message;
      it.errorCode = code;
      this.batchFail++;
    }
    this.afterJob();
  }
  private afterJob() {
    if (this.activeCount > 0) return;
    const ok = this.batchOk;
    const bad = this.batchFail;
    this.batchOk = this.batchFail = 0;
    if (ok && !bad) this.toast("success", t("toast.converted", { count: ok }));
    else if (ok || bad) this.toast(bad ? "error" : "success", t("toast.converted_failed", { ok, bad }));
  }

  // ---- downloads
  startDownload(d: { url: string; title: string; kind: DownloadItem["kind"]; quality: string; convertTo: string | null; whisper?: boolean; extra?: DownloadExtra }) {
    const { extra, ...rest } = d;
    const item: DownloadItem = { id: crypto.randomUUID(), ...rest, extra, progress: 0, status: "running", playlist: !!extra?.playlist };
    this.downloads.unshift(item);
    const outputDir = this.settings.outputMode === "folder" && this.settings.outputDir ? this.settings.outputDir : null;
    api.downloadUrl(item.id, d.url, d.kind, d.quality === "best" ? "best" : d.quality, outputDir, extra).catch((e) => {
      const it = this.downloads.find((x) => x.id === item.id);
      if (it && it.status === "running") {
        it.status = "error";
        it.message = String(e);
        this.toast("error", String(e));
      }
    });
  }
  cancelDownload(item: DownloadItem) {
    if (item.status !== "running") return;
    api.cancelDownload(item.id).catch(() => {});
  }
  removeDownload(item: DownloadItem) {
    if (item.status === "running") this.cancelDownload(item);
    this.downloads = this.downloads.filter((d) => d.id !== item.id);
  }
  /** One file of a download finished (the only one, or one item of a playlist). */
  private async downloadFinished(it: DownloadItem, path: string) {
    it.path = path;
    this.addHistory({ kind: "download", name: it.title, outputs: [path], to: path.split(".").pop()?.toLowerCase() ?? "" });
    const added = await this.addPaths([path]);
    const q = added.find((a) => a.path === path) ?? added[0];
    if (it.whisper && q && q.format && (q.format.category === "audio" || q.format.category === "video")) {
      this.setTarget(q, "srt");
      this.start([q]);
      this.toast("info", t("download.done_whisper", { title: it.title }));
    } else if (it.convertTo && q && q.format) {
      this.setTarget(q, it.convertTo);
      this.start([q]);
      this.toast("success", t("download.done_convert", { title: it.title, format: it.convertTo.toUpperCase() }));
    } else {
      if (!it.playlist) this.toast("success", t("download.done", { title: it.title }));
    }
  }

  /** yt-dlp goes stale quickly; update it, then optionally rerun a failed download. */
  async updateYtdlp(retry?: DownloadItem) {
    if (this.updatingYtdlp) return;
    this.updatingYtdlp = true;
    try {
      this.toast("info", t("download.updating_ytdlp"));
      const msg = await api.updateYtdlp();
      this.toast("success", msg);
      this.toolsVersion++;
      this.refreshStatus();
      if (retry) {
        const { url, title, kind, quality, convertTo, whisper, extra } = retry;
        this.removeDownload(retry);
        this.startDownload({ url, title, kind, quality, convertTo, whisper, extra });
      }
    } catch (e) {
      this.toast("error", String(e));
    } finally {
      this.updatingYtdlp = false;
    }
  }

  // ---- what changed
  whatsNew = $state<ReleaseNotes[] | null>(null);
  async showWhatsNew(since?: string) {
    const notes = await api.whatsNew(since).catch(() => []);
    if (notes.length) this.whatsNew = notes;
  }
  /** After an update: show once what changed. A fresh install has nothing to compare with. */
  private noteVersion(version: string) {
    const last = this.settings.lastVersion;
    if (last === version) return;
    this.settings.lastVersion = version;
    this.persist();
    if (this.settings.onboarded) void this.showWhatsNew(last);
  }

  // ---- app updates
  /** Look for a newer Refract release. Automatic checks are silent unless something newer exists. */
  async checkAppUpdate(manual = false) {
    if (this.checkingUpdate) return;
    this.checkingUpdate = true;
    try {
      const u = await api.checkAppUpdate();
      this.settings.lastUpdateCheck = Date.now();
      this.persist();
      this.appUpdate = u;
      if (u) this.updateBannerHidden = false;
      if (manual) this.toast(u ? "info" : "success", u ? t("toast.update_available", { version: u.version }) : t("toast.up_to_date"));
    } catch (e) {
      if (manual) this.toast("error", t("toast.update_failed", { error: String(e) }));
    } finally {
      this.checkingUpdate = false;
    }
  }
  /** Download the new version and restart into it. Running work would be lost, so that has to finish first. */
  async installAppUpdate() {
    if (this.updateProgress !== null) return;
    if (this.activeCount || this.joining || this.installing.length || this.downloads.some((d) => d.status === "running")) {
      this.toast("info", t("toast.update_busy"));
      return;
    }
    this.updateProgress = 0;
    try {
      await api.installAppUpdate();
    } catch (e) {
      this.toast("error", t("toast.update_install_failed", { error: String(e) }));
    } finally {
      this.updateProgress = null;
    }
  }
  private maybeCheckAppUpdate() {
    if (this.settings.checkUpdates === false) return;
    if (Date.now() - (this.settings.lastUpdateCheck ?? 0) < DAY) return;
    void this.checkAppUpdate(false);
  }

  // ---- clipboard
  /** Add what is on the clipboard: copied files, or an image (a screenshot) saved as PNG. */
  async pasteFiles(files: File[]) {
    try {
      const paths = await api.clipboardFiles();
      if (paths.length) {
        await this.addAndSelect(paths);
        return;
      }
      const img = files.find((f) => f.type.startsWith("image/"));
      if (!img) return;
      let blob: Blob = img;
      if (img.type !== "image/png") {
        const bmp = await createImageBitmap(img);
        const c = new OffscreenCanvas(bmp.width, bmp.height);
        c.getContext("2d")!.drawImage(bmp, 0, 0);
        blob = await c.convertToBlob({ type: "image/png" });
      }
      const d = new Date();
      const p = (n: number) => String(n).padStart(2, "0");
      const name = `clipboard-${d.getFullYear()}${p(d.getMonth() + 1)}${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}${p(d.getSeconds())}.png`;
      const path = await api.saveClipboardImage(new Uint8Array(await blob.arrayBuffer()), name);
      await this.addAndSelect([path]);
    } catch (e) {
      this.toast("error", t("toast.paste_failed", { error: String(e) }));
    }
  }

  /** Open the Edit image view for an image file. */
  openImageEdit(path: string) {
    this.go("image");
    this.editFor = path;
  }
  /** Swap a queue file for an edited copy (the edited file takes its place at the end of the queue). */
  async replaceInQueue(oldPath: string, newPath: string) {
    const old = this.items.find((i) => i.path === oldPath && !i.busy);
    if (old) this.remove(old);
    await this.addPaths([newPath]);
  }
  /** Open the Video tools view for a video. */
  openVideoTools(path: string) {
    this.go("video");
    this.videoFor = path;
  }
  /** Open the Audio tools view for an audio file. */
  openAudioTools(path: string) {
    this.go("audio");
    this.audioFor = path;
  }
  /** Queue audio files, in queue order (what Join combines). */
  get audioFiles(): QueueItem[] {
    return this.items.filter((i) => !i.busy && i.format?.category === "audio");
  }
  /** Queue videos, in queue order (what Join combines). */
  get joinable(): QueueItem[] {
    return this.items.filter((i) => !i.busy && i.format?.category === "video");
  }
  /** Join every video in the queue (queue order) into one file. */
  async joinQueue() {
    const list = this.joinable;
    if (list.length < 2 || this.joining) return;
    this.joining = true;
    try {
      const r = await api.videoRun({ id: `join-${Date.now()}`, op: "join", inputs: list.map((i) => i.path), outputDir: this.outDir(), overwrite: this.settings.overwrite });
      this.addHistory({ kind: "convert", name: t("common.video_count", { count: list.length }), outputs: r.outputs, to: r.format, bytes: r.outputBytes ?? undefined });
      this.toast("success", t("video.joined", { count: list.length, name: basename(r.outputs[0]) }));
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) this.toast("error", m);
    } finally {
      this.joining = false;
    }
  }
  /** One-click video action (mute, extract audio) with a toast and a history entry. */
  async videoQuick(label: TKey, name: string, req: import("./types").VideoOp) {
    try {
      const r = await api.videoRun({ ...req, id: `video-${Date.now()}`, outputDir: this.outDir(), overwrite: this.settings.overwrite });
      this.addHistory({ kind: "convert", name, outputs: r.outputs, to: r.format, bytes: r.outputBytes ?? undefined });
      this.toast("success", `${t(label)}: ${basename(r.outputs[0])}`);
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) this.toast("error", m);
    }
  }
  /** Open the PDF tools view for a PDF. */
  openPdfTools(path: string) {
    this.go("pdf");
    this.pdfFor = path;
  }
  /** Queue files that can become pages of a merged PDF (PDFs and images), in queue order. */
  get mergeable(): QueueItem[] {
    return this.items.filter((i) => !i.busy && !!i.format && (i.format.id === "pdf" || i.format.category === "image"));
  }
  /** Merge every PDF and image in the queue (queue order) into one `merged.pdf`. */
  async mergeQueue(a4 = false) {
    const list = this.mergeable;
    if (list.length < 2 || this.merging) return;
    this.merging = true;
    const id = `merge-${Date.now()}`;
    try {
      const r = await api.pdfRun({ id, op: "merge", inputs: list.map((i) => i.path), a4, outputDir: this.outDir(), overwrite: this.settings.overwrite });
      this.addHistory({ kind: "convert", name: t("common.file_count", { count: list.length }), outputs: r.outputs, to: "pdf", bytes: r.outputBytes ?? undefined });
      this.toast("success", t("pdf.merged", { count: list.length, name: basename(r.outputs[0]), summary: r.summary }));
    } catch (e) {
      this.toast("error", String(e));
    } finally {
      this.merging = false;
    }
  }

  /** Open the metadata view for a file (edited in place). */
  openMetadata(path: string) {
    this.go("metadata");
    this.metaFor = path;
  }
  /** Remove metadata (or only the location) from a file right away. Resolves to what was removed. */
  async stripMetadata(path: string, gpsOnly = false): Promise<string[] | null> {
    const name = basename(path);
    try {
      const [r] = await api.metaStrip([path], { gpsOnly });
      if (r.error) {
        this.toast("error", `${name}: ${r.error}`);
        return null;
      }
      if (r.removed.length) this.toast("success", t("meta.removed", { list: r.removed.join(", "), name }));
      else this.toast("info", gpsOnly ? t("meta.no_location", { name }) : t("meta.none", { name }));
      return r.removed;
    } catch (e) {
      this.toast("error", String(e));
      return null;
    }
  }

  /** Put files on the system clipboard so they can be pasted elsewhere. */
  async copyFiles(paths: string[]) {
    if (!paths.length) return;
    try {
      await api.copyFiles(paths);
      this.toast("success", t("toast.copied", { count: paths.length }));
    } catch (e) {
      this.toast("error", String(e));
    }
  }
  /** ShareX was found on this PC */
  sharexFound = $state(false);
  /** ShareX buttons are shown: installed and not switched off in settings */
  get sharex() {
    return this.sharexFound && this.settings.sharex !== false;
  }
  async uploadSharex(paths: string[]) {
    if (!paths.length) return;
    try {
      await api.sharexUpload(paths);
      this.toast("success", t("toast.sent_sharex"));
    } catch (e) {
      this.toast("error", String(e));
    }
  }
  uploadAllResults() {
    return this.uploadSharex(this.items.filter((i) => i.status === "done").flatMap((i) => i.outputs));
  }
  copyAllResults() {
    return this.copyFiles(this.items.filter((i) => i.status === "done").flatMap((i) => i.outputs));
  }

  // ---- tools
  async refreshStatus() {
    try {
      this.status = await api.backendStatus();
    } catch (e) {
      this.toast("error", String(e));
    }
  }
  /** Versions of the engines, for Settings. Asking starts every engine, so only once and again after a change. */
  toolVersions = $state<Record<string, string>>({});
  private versionsAt = -1;
  async loadToolVersions() {
    const at = this.toolsVersion;
    if (this.versionsAt === at) return;
    this.versionsAt = at;
    try {
      this.toolVersions = await api.toolVersions();
    } catch {
      this.versionsAt = -1;
    }
  }
  /** Queue an install; installs run one at a time (winget and Homebrew don't like parallel runs). */
  install(key: string) {
    if (this.installing.includes(key)) return;
    this.installing.push(key);
    if (this.installing.length === 1) this.runInstall(key);
  }
  private runInstall(key: string) {
    api.installTool(key).catch((e) => {
      this.toast("error", String(e));
      this.installDone(key);
    });
  }
  private installDone(key: string) {
    this.installing = this.installing.filter((k) => k !== key);
    delete this.installProgress[key];
    if (this.installing.length) this.runInstall(this.installing[0]);
  }

  // ---- bootstrap
  async init() {
    api.sharexAvailable().then((v) => (this.sharexFound = v)).catch(() => {});
    await listen<{ id: string; progress: number }>("job-progress", (e) => {
      const it = this.byId.get(e.payload.id);
      if (it) {
        it.status = "running";
        it.progress = e.payload.progress;
      }
    });
    await listen<{ id: string; outputs: string[]; elapsedMs: number; outputBytes: number | null; note?: string | null }>("job-done", (e) => {
      const it = this.byId.get(e.payload.id);
      if (!it) return;
      it.status = "done";
      it.progress = 1;
      it.outputs = e.payload.outputs;
      it.outBytes = e.payload.outputBytes;
      it.note = e.payload.note ?? null;
      if (it.note) this.toast("info", `${it.name}: ${it.note}`);
      it.elapsedMs = e.payload.elapsedMs;
      this.addHistory({ kind: "convert", name: it.name, outputs: it.outputs, to: it.to ?? it.format?.id ?? "", bytes: it.outBytes ?? undefined });
      this.batchOk++;
      this.afterJob();
    });
    await listen<{ id: string; message: string; code: string }>("job-error", (e) => {
      const it = this.byId.get(e.payload.id);
      if (it) this.fail(it, e.payload.message, e.payload.code);
    });
    await listen<{ id: string; progress: number }>("download-progress", (e) => {
      const it = this.downloads.find((d) => d.id === e.payload.id);
      if (it && it.status === "running") it.progress = e.payload.progress;
    });
    await listen<{ id: string; path: string }>("download-done", (e) => {
      const it = this.downloads.find((d) => d.id === e.payload.id);
      if (!it) return;
      it.status = "done";
      it.progress = 1;
      if (it.playlist) {
        it.path = e.payload.path;
        this.toast("success", t("download.playlist_done", { title: it.title }));
      } else this.downloadFinished(it, e.payload.path);
    });
    await listen<{ id: string; index: number; total: number }>("download-item", (e) => {
      const it = this.downloads.find((d) => d.id === e.payload.id);
      if (it) {
        it.itemIndex = e.payload.index;
        it.itemTotal = e.payload.total;
      }
    });
    await listen<{ id: string; path: string }>("download-file", (e) => {
      const it = this.downloads.find((d) => d.id === e.payload.id);
      if (it?.playlist) this.downloadFinished(it, e.payload.path);
    });
    await listen<{ id: string; message: string; cancelled: boolean }>("download-error", (e) => {
      const it = this.downloads.find((d) => d.id === e.payload.id);
      if (!it) return;
      it.status = e.payload.cancelled ? "cancelled" : "error";
      it.message = e.payload.message;
      if (!e.payload.cancelled) this.toast("error", e.payload.message);
    });
    await listen<{ key: string; progress: number }>("tool-install-progress", (e) => {
      this.installProgress[e.payload.key] = e.payload.progress;
    });
    await listen<number>("update-progress", (e) => {
      if (this.updateProgress !== null) this.updateProgress = e.payload;
    });
    await listen<{ key: string; ok: boolean; message: string }>("tool-installed", (e) => {
      this.installDone(e.payload.key);
      this.toast(e.payload.ok ? "success" : "error", e.payload.message);
      this.targetCache.clear();
      this.toolsVersion++;
      this.refreshStatus();
    });
    await getCurrentWebviewWindow().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === "enter" || p.type === "over") this.dragging = true;
      else if (p.type === "leave") this.dragging = false;
      else if (p.type === "drop") {
        this.dragging = false;
        void this.addAndSelect(p.paths);
      }
    });
    await listen<{ path: string; to: string }>("watch-file", (e) => this.watchedFile(e.payload.path, e.payload.to));
    if (this.settings.watchRules?.some((r) => r.enabled)) this.syncWatch();
    await listen<string[]>("open-files", (e) => this.addAndSelect(e.payload));
    if (this.settings.shortcut) api.setShortcut(this.settings.shortcut).catch((e) => this.toast("error", String(e)));
    api.setGpu(this.settings.gpu !== false).catch(() => {});
    void this.refreshStatus().then(() => this.status && this.noteVersion(this.status.version));
    setTimeout(() => this.maybeCheckAppUpdate(), 4000);
    api.initialFiles().then((f) => this.addPaths(f)).catch(() => {});
  }
}

export const app = new AppStore();
