<script lang="ts">
  import { ChevronDown, Copy, FoldVertical, ExternalLink, FolderOpen, RotateCcw, SlidersHorizontal, X, Check, CircleAlert, Upload, Ellipsis, Wand2, Trash2, Bookmark, TriangleAlert, Captions, Tags, Eraser, MapPinOff, FileText, Combine, Crop, Clapperboard, VolumeX, AudioLines, Merge } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import FormatBadge from "./FormatBadge.svelte";
  import { app, compressible, type MenuItem, type QueueItem } from "./store.svelte";
  import { api } from "./api";
  import { dragOut } from "./dragout";
  import { categoryColor, editableImage, formatBytes, formatMs, isPhotoPath } from "./util";

  let { item }: { item: QueueItem } = $props();
  let toBtn = $state<HTMLButtonElement>();

  let rowEl = $state<HTMLDivElement>();
  function pick() {
    if (item.busy || !item.format) return;
    app.openTool("convert", item);
  }
  /** a finished row works on the file it produced, otherwise on the file that was added */
  const workPath = $derived(item.status === "done" && item.outputs[0] ? item.outputs[0] : item.path);

  /** the top actions for this type (icons on hover, with labels when the list is wide) */
  const chips = $derived.by(() => {
    const f = item.format;
    if (!f || item.busy) return [];
    const list: { label: string; icon: any; run: () => void }[] = [{ label: "Convert", icon: Wand2, run: pick }];
    if (compressible(f.id)) list.push({ label: "Compress", icon: FoldVertical, run: () => app.openTool("compress", item) });
    const cat = f.category;
    if (cat === "image" && editableImage(f.id)) {
      const t = item.status === "done" && editableImage(workPath.split(".").pop()?.toLowerCase() ?? "") ? workPath : item.path;
      list.push({ label: "Edit", icon: Crop, run: () => app.openImageEdit(t) });
    }
    if (cat === "video") list.push({ label: "Clip", icon: Clapperboard, run: () => app.openVideoTools(item.path) });
    if (f.id === "pdf") list.push({ label: "PDF tools", icon: FileText, run: () => app.openPdfTools(workPath.toLowerCase().endsWith(".pdf") ? workPath : item.path) });
    if (cat === "video" || cat === "audio") list.push({ label: "Subtitles", icon: Captions, run: () => app.openTool("subtitles", item) });
    if (list.length < 4) list.push({ label: "Metadata", icon: Tags, run: () => app.openMetadata(workPath) });
    return list.slice(0, 4);
  });

  function menuItems(): MenuItem[] {
    const out = item.outputs[0];
    const fail = (e: unknown) => app.toast("error", String(e));
    const f = item.format;
    const idle = !!f && !item.busy;
    const src = item.status === "done" && out ? out : item.path;
    const sep: MenuItem = { separator: true };
    const groups: MenuItem[][] = [];

    // 1. open
    groups.push([
      { label: "Open", icon: ExternalLink, run: () => api.openPath(src).catch(fail) },
      { label: "Show in folder", icon: FolderOpen, run: () => api.revealPath(src).catch(fail) },
    ]);

    // 2. tools for this file
    const tools: MenuItem[] = [];
    if (idle) {
      tools.push({ label: item.status === "done" ? "Convert again to…" : "Convert to…", icon: Wand2, run: pick });
      if (item.status !== "done" && item.to) tools.push({ label: "Options", icon: SlidersHorizontal, run: () => (app.optionsFor = item.id) });
      if (compressible(f.id)) tools.push({ label: "Compress…", icon: FoldVertical, run: () => app.openTool("compress", item) });
      if (f.id === "pdf") tools.push({ label: "PDF tools…", icon: FileText, run: () => app.openPdfTools(workPath.toLowerCase().endsWith(".pdf") ? workPath : item.path) });
      if (f.category === "image" && editableImage(f.id)) {
        const t = item.status === "done" && editableImage(out?.split(".").pop()?.toLowerCase() ?? "") ? out! : item.path;
        tools.push({ label: "Edit image…", icon: Crop, run: () => app.openImageEdit(t) });
      }
      if (f.category === "video") {
        tools.push(
          { label: "Video tools…", icon: Clapperboard, run: () => app.openVideoTools(item.path) },
          { label: "Mute video", icon: VolumeX, run: () => void app.videoQuick("Muted", item.name, { op: "mute", input: item.path }) },
          { label: "Extract audio (MP3)", icon: AudioLines, run: () => void app.videoQuick("Audio saved", item.name, { op: "audio", input: item.path, to: "mp3" }) },
        );
        const join = app.joinable;
        if (join.length > 1) tools.push({ label: `Join videos (${join.length})`, icon: Merge, disabled: app.joining, run: () => void app.joinQueue() });
      }
      if (f.category === "audio" || f.category === "video") tools.push({ label: "Generate subtitles…", icon: Captions, run: () => app.openTool("subtitles", item) });
      tools.push({ label: "Edit metadata…", icon: Tags, run: () => app.openMetadata(workPath) });
      const merge = app.mergeable;
      if (merge.length > 1 && (f.id === "pdf" || f.category === "image")) {
        tools.push({ label: `Merge all PDFs & images (${merge.length})`, icon: Combine, disabled: app.merging, run: () => void app.mergeQueue() });
      }
    }
    groups.push(tools);

    // 3. presets
    const fits = idle ? app.presets.filter((p) => app.presetFits(p, f.id)) : [];
    groups.push(
      fits.length
        ? [{ label: "Presets", icon: Bookmark, run: () => {}, submenu: fits.map((p) => ({ label: p.name, icon: Bookmark, run: () => app.applyPreset(p, item) })) }]
        : [],
    );

    // 4. copy and upload
    const files = item.status === "done" && item.outputs.length ? item.outputs : [item.path];
    const share: MenuItem[] = [{ label: "Copy file", icon: Copy, run: () => app.copyFiles(files) }];
    if (app.sharex) share.push({ label: "Upload with ShareX", icon: Upload, run: () => app.uploadSharex(files) });
    groups.push(share);

    // 5. metadata clean-up
    const clean: MenuItem[] = [];
    if (idle) {
      clean.push({ label: "Remove metadata", icon: Eraser, run: () => void app.stripMetadata(workPath) });
      if (isPhotoPath(workPath)) clean.push({ label: "Remove location", icon: MapPinOff, run: () => void app.stripMetadata(workPath, true) });
    }
    groups.push(clean);

    // 6. remove
    const last: MenuItem[] = [];
    if (item.status === "error") last.push({ label: "Retry", icon: RotateCcw, run: () => app.retry(item) });
    last.push(
      item.busy
        ? { label: "Cancel", icon: X, danger: true, run: () => app.cancel(item) }
        : { label: "Remove from list", icon: Trash2, danger: true, run: () => app.remove(item) },
    );
    groups.push(last);

    return groups.filter((g) => g.length).flatMap((g, i) => (i ? [sep, ...g] : g));
  }
  $effect(() => {
    if (item.format && app.presets.length) app.warmTargets(item.format.id);
  });
  function onMenu(e: MouseEvent) {
    app.openMenu(e, menuItems());
  }
  const c = $derived(item.format ? categoryColor[item.format.category] : "#888");
  const saved = $derived(item.compressing && item.outBytes != null && item.size > 0 ? Math.round((1 - item.outBytes / item.size) * 100) : null);
  const pct = $derived(Math.round(item.progress * 100));
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  bind:this={rowEl}
  oncontextmenu={onMenu}
  use:dragOut={() => (item.status === "done" ? item.outputs : [])}
  class="item group relative flex min-h-[50px] items-center gap-2.5 py-2 pr-1.5 pl-2 {item.status === 'error' ? 'is-error' : ''} {item.status === 'done' ? 'is-done' : ''}"
>
  <div
    class="flex size-[34px] shrink-0 items-center justify-center overflow-hidden rounded-[9px]"
    style="color:{c};background:color-mix(in srgb, {c} 14%, transparent)"
  >
    {#if item.thumb}
      <img src={item.thumb} alt="" class="size-full object-cover" />
    {:else}
      <CategoryIcon category={item.format?.category} size={16} />
    {/if}
  </div>

  <div class="row-main">
  <div class="min-w-0 flex-1">
    <div class="truncate text-[13px] font-medium" title={item.path}>{item.name}</div>
    <div class="mt-px flex h-4 items-center gap-1.5 text-[11.5px] text-muted">
      {#if item.status === "queued"}
        <span>Queued…</span>
      {:else if item.status === "running"}
        <span class="tabular-nums">{pct}%</span>
      {:else if item.status === "done"}
        <span class="pop-check flex items-center gap-0.5 text-ok" title={formatMs(item.elapsedMs)}><Check size={12} />Done</span>
        {#if saved !== null && item.outBytes != null}<span class="shrink-0 whitespace-nowrap tabular-nums" title="Original → compressed">{formatBytes(item.size)} → {formatBytes(item.outBytes)} <b class="font-semibold {saved > 0 ? 'text-ok' : 'text-danger'}">{saved > 0 ? `-${saved}` : `+${-saved}`}%</b></span>{/if}
        {#if item.note}<span class="flex min-w-0 items-center gap-0.5 truncate text-warn" title={item.note}><TriangleAlert size={11} class="shrink-0" /><span class="truncate">{item.note.match(/smallest was (.+)$/i)?.[1] ? `Smallest ${item.note.match(/smallest was (.+)$/i)?.[1]}` : item.note}</span></span>{/if}
      {:else if item.status === "error"}
        <CircleAlert size={12} class="shrink-0 text-danger" />
        <span class="min-w-0 truncate text-danger" title={item.message}>{item.message}</span>
        <button onclick={() => app.retry(item)} class="shrink-0 hover:text-fg" title="Retry" aria-label="Retry"><RotateCcw size={11} /></button>
      {:else if !item.format}
        <span class="truncate text-danger" title={item.detectError ?? ""}>{item.detectError ?? "Unrecognised format"}</span>
      {:else}
        <FormatBadge id={item.format.id} category={item.format.category} />
        <span>{formatBytes(item.size)}</span>
      {/if}
    </div>
  </div>

  {#if chips.length}
    <div class="row-actions">
      {#each chips as c (c.label)}
        <button class="row-act" onclick={c.run} title={c.label} aria-label={c.label}><c.icon size={12} /><span class="lbl">{c.label}</span></button>
      {/each}
    </div>
  {/if}
  </div>

  {#if item.status === "done" && item.outputs[0]}
    <button onclick={() => api.openPath(item.outputs[0]).catch((e) => app.toast("error", String(e)))} class="chip shrink-0 !gap-1" title="Open" aria-label="Open output"><ExternalLink size={12} />Open</button>
    <button
      onclick={(e) => app.openMenu(e, menuItems())}
      class="ico-btn"
      title="More"
      aria-label="More actions"
      aria-haspopup="menu"><Ellipsis size={14} /></button
    >
  {/if}
  {#if item.format && item.status !== "done"}
    <button
      bind:this={toBtn}
      onclick={pick}
      disabled={item.busy}
      class="chip shrink-0 !gap-1 !pr-1.5 !pl-2.5 {item.to ? 'is-set font-mono !text-[11.5px] !font-semibold uppercase' : 'text-muted'}"
      aria-label="Choose target format"
      aria-haspopup="listbox"
    >
      {#if item.to}{item.to}{:else}Convert to{/if}
      <ChevronDown size={12} class="text-muted" />
    </button>
    <button
      onclick={() => (app.optionsFor = item.id)}
      disabled={!item.to || item.busy}
      title="Options"
      aria-label="Options"
      class="ico-btn"
    >
      <SlidersHorizontal size={13} />
    </button>
  {/if}
  {#if item.busy}
    <button onclick={() => app.cancel(item)} class="ico-btn" title="Cancel" aria-label="Cancel"><X size={13} /></button>
  {:else}
    <button onclick={() => app.remove(item)} class="ico-btn" title="Remove" aria-label="Remove"><X size={13} /></button>
  {/if}

  {#if item.status === "running" || item.status === "queued"}
    <div class="meter absolute inset-x-2.5 bottom-[3px]">
      <div style="width:{item.status === 'queued' ? 4 : Math.max(3, pct)}%"></div>
    </div>
  {/if}
</div>
