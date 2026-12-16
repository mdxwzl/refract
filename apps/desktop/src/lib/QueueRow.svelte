<script lang="ts">
  import { ChevronDown, Copy, Minimize2, ExternalLink, FolderOpen, RotateCcw, SlidersHorizontal, X, Check, CircleAlert, Upload } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import FormatBadge from "./FormatBadge.svelte";
  import { app, compressible, type QueueItem } from "./store.svelte";
  import { api } from "./api";
  import { categoryColor, formatBytes, formatMs } from "./util";

  let { item }: { item: QueueItem } = $props();
  let toBtn = $state<HTMLButtonElement>();

  function pick() {
    if (!toBtn || item.busy || !item.format) return;
    app.picker = { kind: "row", itemId: item.id, rect: toBtn.getBoundingClientRect() };
  }
  const c = $derived(item.format ? categoryColor[item.format.category] : "#888");
  const saved = $derived(item.compressing && item.outBytes != null && item.size > 0 ? Math.round((1 - item.outBytes / item.size) * 100) : null);
  const pct = $derived(Math.round(item.progress * 100));
</script>

<div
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
        <button onclick={() => api.openPath(item.outputs[0])} class="flex shrink-0 items-center gap-0.5 whitespace-nowrap hover:text-fg" title="Open" aria-label="Open output"><ExternalLink size={11} />Open</button>
        <button onclick={() => api.revealPath(item.outputs[0])} class="hover:text-fg" title="Show in folder" aria-label="Show in folder"><FolderOpen size={12} /></button>
        <button onclick={() => app.copyFiles(item.outputs)} class="hover:text-fg" title="Copy file" aria-label="Copy file"><Copy size={12} /></button>
        {#if app.sharex}<button onclick={() => app.uploadSharex(item.outputs)} class="hover:text-fg" title="Upload with ShareX" aria-label="Upload with ShareX"><Upload size={12} /></button>{/if}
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
    {#if compressible(item.format.id)}
      <button onclick={() => (app.compressFor = item.id)} disabled={item.busy} title="Compress" aria-label="Compress" class="ico-btn"><Minimize2 size={13} /></button>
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
