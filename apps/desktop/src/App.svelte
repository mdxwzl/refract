<script lang="ts">
  import { onMount } from "svelte";
  import { flip } from "svelte/animate";
  import { fly, slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { ChevronLeft, Command, FilePlus2, FolderPlus, Link, Settings, Sparkles, Upload, X } from "@lucide/svelte";
  import CommandPalette from "./lib/CommandPalette.svelte";
  import DownloadView from "./lib/DownloadView.svelte";
  import DropZone from "./lib/DropZone.svelte";
  import CompressView from "./lib/CompressView.svelte";
  import HistoryView from "./lib/HistoryView.svelte";
  import MetadataView from "./lib/MetadataView.svelte";
  import PdfView from "./lib/PdfView.svelte";
  import VideoView from "./lib/VideoView.svelte";
  import ImageEditView from "./lib/ImageEditView.svelte";
  import SitesView from "./lib/SitesView.svelte";
  import FormatPicker from "./lib/FormatPicker.svelte";
  import OptionsDrawer from "./lib/OptionsDrawer.svelte";
  import QueueRow from "./lib/QueueRow.svelte";
  import SettingsDialog from "./lib/SettingsDialog.svelte";
  import ContextMenu from "./lib/ContextMenu.svelte";
  import Toasts from "./lib/Toasts.svelte";
  import Toolbar from "./lib/Toolbar.svelte";
  import Welcome from "./lib/Welcome.svelte";
  import Logo from "./lib/Logo.svelte";
  import { api } from "./lib/api";
  import { app } from "./lib/store.svelte";
  import { basename } from "./lib/util";

  onMount(() => {
    app.init();
  });

  // Theme: follow the OS unless overridden (dark is the primary design).
  let systemDark = $state(matchMedia("(prefers-color-scheme: dark)").matches);
  onMount(() => {
    const mq = matchMedia("(prefers-color-scheme: dark)");
    const h = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq.addEventListener("change", h);
    return () => mq.removeEventListener("change", h);
  });
  let shown = $state(false);
  const dark = $derived(app.settings.theme === "dark" || (app.settings.theme === "system" && systemDark));
  $effect(() => {
    document.documentElement.classList.toggle("dark", dark);
  });
  $effect(() => {
    const palette = app.settings.palette ?? "aurora";
    document.documentElement.dataset.palette = palette;
    // only once the window exists and is shown; touching the icon earlier can stall startup
    if (shown) api.setAppIcon(palette).catch(() => {});
  });

  // ---- views: everything lives in the one small window; secondary screens replace the queue.
  type View = "main" | "picker" | "options" | "settings" | "palette" | "welcome" | "download" | "history" | "compress" | "sites" | "metadata" | "pdf" | "edit" | "video";
  const view = $derived<View>(
    !app.settings.onboarded
      ? "welcome"
      : app.paletteOpen
        ? "palette"
        : app.picker
          ? "picker"
          : app.optionsFor
            ? "options"
            : app.metaFor
              ? "metadata"
              : app.editFor
              ? "edit"
              : app.videoFor
              ? "video"
              : app.pdfFor
              ? "pdf"
              : app.compressFor
              ? "compress"
              : app.sitesOpen
              ? "sites"
              : app.downloadOpen
              ? "download"
              : app.historyOpen
              ? "history"
              : app.settingsOpen
              ? "settings"
              : "main",
  );
  // Slide direction: deeper views come in from the right, going back comes in from the left.
  const DEPTH: Record<View, number> = { welcome: 0, main: 0, palette: 1, settings: 1, download: 1, sites: 2, history: 2, compress: 2, metadata: 3, pdf: 3, video: 3, edit: 3, picker: 1, options: 2 };
  let prevView: View = "main";
  let dir = $state<"fwd" | "back">("fwd");
  $effect.pre(() => {
    const v = view;
    dir = DEPTH[v] >= DEPTH[prevView] && v !== prevView ? "fwd" : "back";
    prevView = v;
  });
  const pickerItem = $derived(app.picker?.kind === "row" ? app.items.find((i) => i.id === (app.picker as { itemId: string }).itemId) : undefined);
  const optionsItem = $derived(app.items.find((i) => i.id === app.optionsFor));
  const title = $derived(
    view === "picker"
      ? { t: "Convert to", s: pickerItem ? pickerItem.name : `${app.items.length} files` }
      : view === "options"
        ? { t: "Options", s: optionsItem ? `${optionsItem.name} → ${optionsItem.to?.toUpperCase()}` : "" }
        : view === "download"
          ? { t: "Download", s: "YouTube, TikTok, Instagram, X and 1000+ sites" }
          : view === "sites"
          ? { t: "Supported sites", s: "Where downloads work" }
          : view === "compress"
          ? { t: "Compress", s: app.items.find((i) => i.id === app.compressFor)?.name ?? "" }
          : view === "metadata"
          ? { t: "Metadata", s: app.metaFor ? basename(app.metaFor) : "" }
          : view === "edit"
          ? { t: "Edit image", s: app.editFor ? basename(app.editFor) : "" }
          : view === "pdf"
          ? { t: "PDF tools", s: app.pdfFor ? basename(app.pdfFor) : "" }
          : view === "video"
          ? { t: "Video tools", s: app.videoFor ? basename(app.videoFor) : "" }
          : view === "history"
          ? { t: "History", s: "" }
          : view === "settings"
          ? { t: "Settings", s: "" }
          : view === "palette"
            ? { t: "Commands", s: "" }
            : null,
  );
  function back() {
    if (!app.settings.onboarded) return;
    if (app.paletteOpen) app.paletteOpen = false;
    else if (app.picker) app.picker = null;
    else if (app.metaFor) app.metaFor = null;
    else if (app.editFor) app.editFor = null;
    else if (app.videoFor) app.videoFor = null;
    else if (app.pdfFor) app.pdfFor = null;
    else if (app.compressFor) app.compressFor = null;
    else if (app.optionsFor) app.optionsFor = null;
    else if (app.sitesOpen) app.sitesOpen = false;
    else if (app.downloadOpen) app.downloadOpen = false;
    else if (app.historyOpen) {
      app.historyOpen = false;
      app.settingsOpen = app.historyFromSettings;
      app.historyFromSettings = false;
    }
    else if (app.settingsOpen) app.settingsOpen = false;
  }

  // ---- window fitting: the window is exactly as tall as its content (capped; the body scrolls past that).
  let shell = $state<HTMLElement>();
  let contentH = $state(0);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let lastH = 0;
  let lastCorner = "";
  $effect(() => {
    const h = contentH;
    if (!h) return;
    const want = Math.ceil(h);
    const corner = app.settings.corner;
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (Math.abs(want - lastH) < 1 && corner === lastCorner) return;
      lastH = want;
      lastCorner = corner;
      api
        .fitWindow(want, corner)
        .then((max) => {
          app.maxH = max;
          shown = true;
        })
        .catch(() => {});
    }, 16);
  });
  $effect(() => {
    if (!shell) return;
    const ro = new ResizeObserver(() => {
      if (shell) contentH = shell.getBoundingClientRect().height;
    });
    ro.observe(shell);
    contentH = shell.getBoundingClientRect().height;
    return () => ro.disconnect();
  });

  // Pasting a link anywhere outside a text field opens the download view with it.
  function onpaste(e: ClipboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
    if (!app.settings.onboarded) return;
    const text = e.clipboardData?.getData("text")?.trim() ?? "";
    if (!/^https?:\/\/\S+$/i.test(text)) {
      // a screenshot or copied files: add them to the queue
      const files = Array.from(e.clipboardData?.files ?? []);
      if (files.length || e.clipboardData?.types.includes("Files")) {
        e.preventDefault();
        void app.pasteFiles(files);
      }
      return;
    }
    e.preventDefault();
    app.pendingUrl = text;
    app.paletteOpen = app.settingsOpen = false;
    app.picker = null;
    app.optionsFor = null;
    app.downloadOpen = true;
  }

  function onkeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      app.paletteOpen = !app.paletteOpen;
    } else if (mod && e.key === ",") {
      e.preventDefault();
      app.settingsOpen = true;
    } else if (mod && e.key.toLowerCase() === "o") {
      e.preventDefault();
      app.browseFiles();
    } else if (mod && e.key === "Enter") {
      e.preventDefault();
      app.start();
    } else if (e.key === "Escape") {
      back();
    }
  }
</script>

<svelte:window {onkeydown} {onpaste} />

<div class="ambient" aria-hidden="true"><i class="g1"></i><i class="g2"></i><i class="grain"></i></div>
<div class="frame" aria-hidden="true"></div>

<div bind:this={shell} class="relative flex flex-col" style="max-height:{app.maxH}px">
  <header class="flex h-12 shrink-0 items-center gap-0.5 pr-2 pl-3" data-tauri-drag-region>
    {#if title}
      <button class="ico-btn -ml-1 mr-1.5" onclick={back} title="Back (Esc)" aria-label="Back"><ChevronLeft size={17} /></button>
      <div data-tauri-drag-region class="title-in min-w-0 flex-1">
        <div data-tauri-drag-region class="text-[14.5px] leading-[1.2] font-semibold tracking-[-0.015em]">{title.t}</div>
        {#if title.s}<div data-tauri-drag-region class="mt-[3px] truncate text-[11.5px] leading-[1.2] text-muted">{title.s}</div>{/if}
      </div>
    {:else}
      <div data-tauri-drag-region class="flex flex-1 items-center gap-2">
        <Logo />
        <span data-tauri-drag-region class="wordmark">re<span>fract</span></span>
      </div>
      {#if view === "main"}
        <button class="ico-btn" onclick={() => app.browseFiles()} title="Add files (Ctrl+O)" aria-label="Add files"><FilePlus2 size={15} /></button>
        <button class="ico-btn" onclick={() => app.browseFolder()} title="Add folder" aria-label="Add folder"><FolderPlus size={15} /></button>
        <button class="ico-btn" onclick={() => (app.downloadOpen = true)} title="Download from URL" aria-label="Download from URL"><Link size={15} /></button>
        <button class="ico-btn" onclick={() => (app.paletteOpen = true)} title="Commands (Ctrl+K)" aria-label="Command palette"><Command size={15} /></button>
        <button class="ico-btn" onclick={() => (app.settingsOpen = true)} title="Settings (Ctrl+,)" aria-label="Settings"><Settings size={15} /></button>
      {/if}
    {/if}
    {#if view === "main"}<span class="mx-1 h-4 w-px bg-line"></span>{/if}
    <button class="ico-btn hover:!bg-danger/15 hover:!text-danger" onclick={() => api.hideWindow().catch(() => {})} title="Close to tray" aria-label="Close to tray"><X size={15} /></button>
  </header>

  {#if app.appUpdate && !app.updateBannerHidden && app.settings.onboarded}
    <div class="mx-3 mb-2 flex items-center gap-2 rounded-lg border border-line bg-surface-2/60 py-1.5 pr-1 pl-2.5 text-[12px]" transition:slide={{ duration: 180 }}>
      <Sparkles size={13} class="shrink-0 text-accent" />
      <span class="min-w-0 flex-1 truncate">Refract {app.appUpdate.version} is available</span>
      <button class="chip shrink-0" onclick={() => api.openPath(app.appUpdate!.url).catch(() => {})}>View release</button>
      <button class="ico-btn" onclick={() => (app.updateBannerHidden = true)} title="Dismiss" aria-label="Dismiss"><X size={13} /></button>
    </div>
  {/if}

  {#key view}
    <div class="view-{dir} flex min-h-0 flex-1 flex-col">
      {#if view === "welcome"}
        <Welcome />
      {:else if view === "picker"}
        <FormatPicker />
      {:else if view === "options"}
        <OptionsDrawer />
      {:else if view === "download"}
        <DownloadView />
      {:else if view === "metadata"}
        <MetadataView />
      {:else if view === "edit"}
        <ImageEditView />
      {:else if view === "pdf"}
        <PdfView />
      {:else if view === "video"}
        <VideoView />
      {:else if view === "compress"}
        <CompressView />
      {:else if view === "sites"}
        <SitesView />
      {:else if view === "history"}
        <HistoryView />
      {:else if view === "settings"}
        <SettingsDialog />
      {:else if view === "palette"}
        <CommandPalette />
      {:else}
        <main class="px-3 pb-3" in:fly={{ y: 6, duration: 220, easing: cubicOut }}>
          <DropZone>
            {#snippet queue()}
              <div class="queue-card">
                <div class="max-h-[264px] space-y-1.5 overflow-y-auto p-1.5">
                  {#each app.items as item (item.id)}
                    <div
                      animate:flip={{ duration: 220, easing: cubicOut }}
                      in:fly={{ y: 8, duration: 240, easing: cubicOut }}
                      out:slide={{ duration: 180 }}
                    >
                      <QueueRow {item} />
                    </div>
                  {/each}
                </div>
                <Toolbar />
              </div>
            {/snippet}
          </DropZone>
        </main>
      {/if}
    </div>
  {/key}
</div>

{#if app.dragging}
  <div class="fade-in drop-pulse pointer-events-none fixed inset-1.5 z-[70] flex items-center justify-center rounded-xl bg-[#05070c]/80 shadow-[inset_0_0_0_1.5px_var(--accent)] backdrop-blur-sm">
    <div class="flex items-center gap-2 text-[13px] font-medium"><Upload size={16} class="text-accent" />Drop to add</div>
  </div>
{/if}

<Toasts />
<ContextMenu />
