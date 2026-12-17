<script lang="ts">
  import { ChevronDown, Copy, FoldVertical, ExternalLink, FolderOpen, RotateCcw, SlidersHorizontal, X, Check, CircleAlert, Upload, Ellipsis, Wand2, Trash2, Bookmark, TriangleAlert, Captions, Tags, Eraser, MapPinOff, FileText, Combine, Crop, Clapperboard, VolumeX, AudioLines, Merge } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import FormatBadge from "./FormatBadge.svelte";
  import { app, compressible, type MenuItem, type QueueItem } from "./store.svelte";
  import { api } from "./api";
  import { dragOut } from "./dragout";
  import { categoryColor, formatBytes, formatMs, isPhotoPath } from "./util";

  let { item }: { item: QueueItem } = $props();
  /** Formats the editor can decode and write back (vector and exotic formats are left out). */
  const editableImage = (id: string) => ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tiff", "tif", "avif", "heic", "qoi", "tga", "ico"].includes(id);
  let toBtn = $state<HTMLButtonElement>();

  let rowEl = $state<HTMLDivElement>();
  function pick(rect?: DOMRect) {
    const r = rect ?? toBtn?.getBoundingClientRect();
    if (!r || item.busy || !item.format) return;
    app.picker = { kind: "row", itemId: item.id, rect: r };
  }
  function menuItems(anchor?: DOMRect): MenuItem[] {
    const out = item.outputs[0];
    const fail = (e: unknown) => app.toast("error", String(e));
    const r = anchor ?? rowEl?.getBoundingClientRect();
    const canCompress = !!item.format && compressible(item.format.id) && !item.busy;
    const list: MenuItem[] = [];
    if (item.status === "done" && out) {
      list.push(
        { label: "Open", icon: ExternalLink, run: () => api.openPath(out).catch(fail) },
        { label: "Show in folder", icon: FolderOpen, run: () => api.revealPath(out).catch(fail) },
        { label: "Copy file", icon: Copy, run: () => app.copyFiles(item.outputs) },
      );
      if (app.sharex) list.push({ label: "Upload with ShareX", icon: Upload, run: () => app.uploadSharex(item.outputs) });
      list.push({ separator: true });
    }
    if (item.format && !item.busy) {
      list.push({ label: item.status === "done" ? "Convert again to…" : "Convert to…", icon: Wand2, run: () => pick(r) });
      if (item.status !== "done") list.push({ label: "Options", icon: SlidersHorizontal, disabled: !item.to, run: () => (app.optionsFor = item.id) });
    }
    if (item.format && !item.busy && (item.format.category === "audio" || item.format.category === "video")) {
      list.push({
        label: "Generate subtitles (SRT)",
        icon: Captions,
        run: () => {
          app.setTarget(item, "srt");
          app.start([item]);
        },
      });
    }
    if (canCompress) list.push({ label: "Compress", icon: FoldVertical, run: () => (app.compressFor = item.id) });
    if (item.format?.id === "pdf" && !item.busy) {
      list.push({ label: "PDF tools…", icon: FileText, run: () => app.openPdfTools(item.status === "done" && out && out.toLowerCase().endsWith(".pdf") ? out : item.path) });
    }
    if (item.format?.category === "image" && !item.busy && editableImage(item.format.id)) {
      const target = item.status === "done" && out && editableImage(out.split(".").pop()?.toLowerCase() ?? "") ? out : item.path;
      list.push({ label: "Edit image…", icon: Crop, run: () => app.openImageEdit(target) });
    }
    if (item.format?.category === "video" && !item.busy) {
      list.push(
        { label: "Video tools…", icon: Clapperboard, run: () => app.openVideoTools(item.path) },
        { label: "Mute video", icon: VolumeX, run: () => void app.videoQuick("Muted", item.name, { op: "mute", input: item.path }) },
        { label: "Extract audio (MP3)", icon: AudioLines, run: () => void app.videoQuick("Audio saved", item.name, { op: "audio", input: item.path, to: "mp3" }) },
      );
      const join = app.joinable;
      if (join.length > 1) list.push({ label: `Join videos (${join.length})`, icon: Merge, disabled: app.joining, run: () => void app.joinQueue() });
    }
    const merge = app.mergeable;
    if (merge.length > 1 && !item.busy && (item.format?.id === "pdf" || item.format?.category === "image")) {
      list.push({ label: `Merge all PDFs & images (${merge.length})`, icon: Combine, disabled: app.merging, run: () => void app.mergeQueue() });
    }
    const fits = item.format && !item.busy ? app.presets.filter((p) => app.presetFits(p, item.format!.id)) : [];
    if (fits.length) {
      list.push({ separator: true });
      for (const p of fits.slice(0, 5)) list.push({ label: `Preset: ${p.name}`, icon: Bookmark, run: () => app.applyPreset(p, item) });
    }
    if (item.format && !item.busy) {
      // a finished row edits the file it produced, otherwise the file that was added
      const target = item.status === "done" && out ? out : item.path;
      list.push(
        { separator: true },
        { label: "Edit metadata…", icon: Tags, run: () => app.openMetadata(target) },
        { label: "Remove metadata", icon: Eraser, run: () => void app.stripMetadata(target) },
      );
      if (isPhotoPath(target)) list.push({ label: "Remove location", icon: MapPinOff, run: () => void app.stripMetadata(target, true) });
    }
    if (item.status === "error") list.push({ label: "Retry", icon: RotateCcw, run: () => app.retry(item) });
    list.push({ separator: true });
    list.push(
      item.busy
        ? { label: "Cancel", icon: X, danger: true, run: () => app.cancel(item) }
        : { label: "Remove from list", icon: Trash2, danger: true, run: () => app.remove(item) },
    );
    return list;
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

  {#if item.status === "done" && item.outputs[0]}
    <button onclick={() => api.openPath(item.outputs[0]).catch((e) => app.toast("error", String(e)))} class="chip shrink-0 !gap-1" title="Open" aria-label="Open output"><ExternalLink size={12} />Open</button>
    <button
      onclick={(e) => app.openMenu(e, menuItems((e.currentTarget as HTMLElement).getBoundingClientRect()))}
      class="ico-btn"
      title="More"
      aria-label="More actions"
      aria-haspopup="menu"><Ellipsis size={14} /></button
    >
  {/if}
  {#if item.format && item.status !== "done"}
    <button
      bind:this={toBtn}
      onclick={() => pick()}
      disabled={item.busy}
      class="chip shrink-0 !gap-1 !pr-1.5 !pl-2.5 {item.to ? 'is-set font-mono !text-[11.5px] !font-semibold uppercase' : 'text-muted'}"
      aria-label="Choose target format"
      aria-haspopup="listbox"
    >
      {#if item.to}{item.to}{:else}Convert to{/if}
      <ChevronDown size={12} class="text-muted" />
    </button>
    {#if compressible(item.format.id)}
      <button onclick={() => (app.compressFor = item.id)} disabled={item.busy} title="Compress" aria-label="Compress" class="ico-btn"><FoldVertical size={13} /></button>
    {/if}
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
