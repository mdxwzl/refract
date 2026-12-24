<script lang="ts">
  import { onMount } from "svelte";
  import { slide } from "svelte/transition";
  import { listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { ChevronLeft, Command, FilePlus2, FolderPlus, Globe, Sparkles, Upload, X } from "@lucide/svelte";
  import CommandPalette from "./lib/CommandPalette.svelte";
  import CompressView from "./lib/CompressView.svelte";
  import ContextMenu from "./lib/ContextMenu.svelte";
  import ConvertView from "./lib/ConvertView.svelte";
  import DownloadView from "./lib/DownloadView.svelte";
  import FileChip from "./lib/FileChip.svelte";
  import FilesView from "./lib/FilesView.svelte";
  import HistoryView from "./lib/HistoryView.svelte";
  import ImageEditView from "./lib/ImageEditView.svelte";
  import Logo from "./lib/Logo.svelte";
  import MetadataView from "./lib/MetadataView.svelte";
  import PdfView from "./lib/PdfView.svelte";
  import SettingsDialog from "./lib/SettingsDialog.svelte";
  import Sidebar from "./lib/Sidebar.svelte";
  import SitesView from "./lib/SitesView.svelte";
  import SubtitlesView from "./lib/SubtitlesView.svelte";
  import Toasts from "./lib/Toasts.svelte";
  import UpdateButton from "./lib/UpdateButton.svelte";
  import VideoView from "./lib/VideoView.svelte";
  import AudioView from "./lib/AudioView.svelte";
  import Welcome from "./lib/Welcome.svelte";
  import WhatsNew from "./lib/WhatsNew.svelte";
  import { api } from "./lib/api";
  import { locale, setLanguage, t } from "./lib/i18n.svelte";
  import { isMac } from "./lib/platform";
  import { app, TOOL_IDS, type ToolId } from "./lib/store.svelte";
  import { toolDef } from "./lib/tools";
  import { basename } from "./lib/util";

  // Language: set before the first render, follow the setting afterwards (and tell the tray / Explorer entry)
  setLanguage(app.settings.language);
  $effect(() => {
    setLanguage(app.settings.language);
    api.setLocaleBackend(locale.value).catch(() => {});
  });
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

  // ---- window: translucent background (Mica / Acrylic / vibrancy) and the window theme
  $effect(() => {
    const want = app.settings.translucent !== false;
    const theme = app.settings.theme === "system" ? null : app.settings.theme;
    api
      .setWindowLook(want, theme)
      .then((kind) => document.documentElement.classList.toggle("translucent", want && kind !== "none"))
      .catch(() => document.documentElement.classList.remove("translucent"));
  });

  $effect(() => {
    document.documentElement.style.setProperty("--veil", `${app.settings.windowOpacity ?? 75}%`);
    document.documentElement.classList.toggle("see-through", (app.settings.windowOpacity ?? 75) < 25);
  });

  // ---- window: placement and the size saved in Settings
  let innerW = $state(innerWidth);
  const rail = $derived(innerW < 640);
  let placedCorner = "";
  $effect(() => {
    const corner = app.settings.corner;
    if (corner === placedCorner) return;
    const first = !placedCorner;
    placedCorner = corner;
    api
      .placeWindow(corner, first ? (app.settings.savedW ?? 920) : undefined, first ? (app.settings.savedH ?? 700) : undefined)
      .then(() => (shown = true))
      .catch(() => {});
  });
  // back from the tray: put the window at its spot again (the shell sends this when a hidden window gets focus)
  onMount(() => {
    const off = listen("window-shown", () => api.placeWindow(app.settings.corner).catch(() => {}));
    return () => void off.then((f) => f());
  });
  const EDGES = [
    ["n", "North"], ["s", "South"], ["e", "East"], ["w", "West"],
    ["ne", "NorthEast"], ["nw", "NorthWest"], ["se", "SouthEast"], ["sw", "SouthWest"],
  ] as const;
  function resizeFrom(dir: (typeof EDGES)[number][1]) {
    getCurrentWindow().startResizeDragging(dir).catch(() => {});
  }

  // ---- header
  const onboarded = $derived(!!app.settings.onboarded);
  const isTool = $derived(TOOL_IDS.includes(app.view as ToolId));
  const optionsItem = $derived(app.items.find((i) => i.id === app.optionsFor));
  const rowPicker = $derived(app.view === "convert" && app.picker?.kind === "row");
  const header = $derived.by((): { t: string; s: string; back: boolean } => {
    if (app.view === "files" && app.optionsFor) return { t: t("files.options"), s: optionsItem ? `${optionsItem.name} → ${optionsItem.to?.toUpperCase()}` : "", back: true };
    if (app.view === "download" && app.sitesOpen) return { t: t("app.sites_title"), s: t("app.sites_sub"), back: true };
    switch (app.view) {
      case "files":
        return { t: t("nav.files"), s: app.items.length ? t("common.file_count", { count: app.items.length }) : t("files.header_empty"), back: false };
      case "download":
        return { t: t("nav.download"), s: t("download.sub"), back: false };
      case "history":
        return { t: t("nav.history"), s: "", back: false };
      case "settings":
        return { t: t("nav.settings"), s: "", back: false };
      case "convert":
        return { t: t("nav.convert"), s: "", back: rowPicker };
      default:
        return { t: toolDef(app.view as ToolId).label, s: "", back: false };
    }
  });
  function back() {
    if (!onboarded) return;
    if (app.paletteOpen) app.paletteOpen = false;
    else if (app.sitesOpen) app.sitesOpen = false;
    else if (app.optionsFor) app.optionsFor = null;
    else if (app.picker || app.view !== "files") app.go("files");
  }

  // Pasting a link anywhere outside a text field opens the download view with it.
  function onpaste(e: ClipboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.isContentEditable)) return;
    if (!onboarded) return;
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
    app.go("download");
  }

  function onkeydown(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      app.paletteOpen = !app.paletteOpen;
    } else if (mod && e.key === ",") {
      e.preventDefault();
      app.go("settings");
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

<svelte:window {onkeydown} {onpaste} bind:innerWidth={innerW} />

<div class="ambient" aria-hidden="true"><i class="g1"></i><i class="g2"></i><i class="grain"></i></div>
{#if !isMac}
  <!-- the frameless window draws its own border and edges; macOS brings both -->
  <div class="frame" aria-hidden="true"></div>
  {#each EDGES as [k, dir] (k)}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div class="rz rz-{k}" onpointerdown={(e) => { e.preventDefault(); resizeFrom(dir); }}></div>
  {/each}
{/if}

<div class="app-shell">
  {#if onboarded}<Sidebar {rail} />{/if}

  <div class="relative flex min-w-0 flex-1 flex-col">
    <header class="content-header {onboarded ? '' : 'is-alone'}" data-tauri-drag-region>
      {#if !onboarded}
        <div data-tauri-drag-region class="flex flex-1 items-center gap-2">
          <Logo />
          <span data-tauri-drag-region class="wordmark">re<span>fract</span></span>
        </div>
      {:else}
        {#if header.back}
          <button class="ico-btn -ml-1.5 mr-1" onclick={back} title={t("common.back_esc")} aria-label={t("common.back")}><ChevronLeft size={17} /></button>
        {/if}
        {#key app.view + (app.optionsFor ? "o" : "") + (app.sitesOpen ? "s" : "")}
          <div data-tauri-drag-region class="title-in min-w-0 shrink {isTool ? '' : 'flex-1'}">
            <div data-tauri-drag-region class="truncate text-[14.5px] leading-[1.2] font-semibold tracking-[-0.015em]">{header.t}</div>
            {#if header.s}<div data-tauri-drag-region class="mt-[3px] truncate text-[11.5px] leading-[1.2] text-muted">{header.s}</div>{/if}
          </div>
        {/key}
        {#if isTool}
          <div class="ml-3 flex min-w-0 flex-1 items-center"><FileChip tool={app.view as ToolId} /></div>
        {/if}
        {#if app.view === "files" && !app.optionsFor}
          <button class="ico-btn" onclick={() => app.browseFiles()} title={t("app.add_files_hint")} aria-label={t("app.add_files")}><FilePlus2 size={15} /></button>
          <button class="ico-btn" onclick={() => app.browseFolder()} title={t("app.add_folder")} aria-label={t("app.add_folder")}><FolderPlus size={15} /></button>
        {:else if app.view === "download" && !app.sitesOpen}
          <button class="ico-btn" onclick={() => (app.sitesOpen = true)} title={t("app.sites_title")} aria-label={t("app.sites_title")}><Globe size={15} /></button>
        {/if}
        <button class="ico-btn" onclick={() => (app.paletteOpen = true)} title={t("app.commands_hint")} aria-label={t("app.command_palette")}><Command size={15} /></button>
        {#if !isMac}<span class="mx-1 h-4 w-px bg-line"></span>{/if}
      {/if}
      {#if !isMac}
        <button class="ico-btn hover:!bg-danger/15 hover:!text-danger" onclick={() => api.hideWindow().catch(() => {})} title={t("app.close_to_tray")} aria-label={t("app.close_to_tray")}><X size={15} /></button>
      {/if}
    </header>

    {#if app.appUpdate && !app.updateBannerHidden && onboarded}
      <div class="mx-4 mb-2 flex items-center gap-2 rounded-lg border border-line bg-surface-2/60 py-1.5 pr-1 pl-2.5 text-[12px]" transition:slide={{ duration: 180 }}>
        <Sparkles size={13} class="shrink-0 text-accent" />
        <span class="min-w-0 flex-1 truncate">{t("app.update_available", { version: app.appUpdate.version })}</span>
        <UpdateButton />
        <button class="ico-btn" onclick={() => (app.updateBannerHidden = true)} title={t("common.dismiss")} aria-label={t("common.dismiss")}><X size={13} /></button>
      </div>
    {/if}

    {#key onboarded ? app.view + (app.sitesOpen ? "-sites" : "") : "welcome"}
      <div class="view-in flex min-h-0 flex-1 flex-col" data-tool={app.view}>
        {#if !onboarded}
          <Welcome />
        {:else if app.view === "files"}
          <FilesView />
        {:else if app.view === "download"}
          {#if app.sitesOpen}<SitesView />{:else}<DownloadView />{/if}
        {:else if app.view === "convert"}
          <ConvertView />
        {:else if app.view === "compress"}
          <CompressView />
        {:else if app.view === "image"}
          <ImageEditView />
        {:else if app.view === "video"}
          <VideoView />
        {:else if app.view === "audio"}
          <AudioView />
        {:else if app.view === "pdf"}
          <PdfView />
        {:else if app.view === "subtitles"}
          <SubtitlesView />
        {:else if app.view === "metadata"}
          <MetadataView />
        {:else if app.view === "history"}
          <HistoryView />
        {:else if app.view === "settings"}
          <SettingsDialog />
        {/if}
      </div>
    {/key}
  </div>
</div>

{#if app.paletteOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[80] flex items-start justify-center bg-black/35 px-3 pt-12 backdrop-blur-[2px]" onclick={() => (app.paletteOpen = false)}>
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="toast pop-in w-full max-w-[540px] rounded-xl p-2.5" onclick={(e) => e.stopPropagation()}>
      <CommandPalette />
    </div>
  </div>
{/if}

{#if app.whatsNew}<WhatsNew notes={app.whatsNew} />{/if}

{#if app.dragging}
  <div class="fade-in drop-pulse pointer-events-none fixed inset-1.5 z-[70] flex items-center justify-center rounded-xl bg-[var(--bg)]/80 shadow-[inset_0_0_0_1.5px_var(--accent)] backdrop-blur-sm">
    <div class="flex items-center gap-2 text-[13px] font-medium"><Upload size={16} class="text-accent" />{t("app.drop_to_add")}</div>
  </div>
{/if}

<Toasts />
<ContextMenu />
