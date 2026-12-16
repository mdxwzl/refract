<script lang="ts">
  import { ArrowRight, FilePlus2, FoldVertical, FolderOpen, FolderPlus, Link, Trash2 } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import { historyMenu } from "./menus";
  import { formatColor } from "./util";
  import type { Snippet } from "svelte";

  /** shown in place of the drop stage while files are queued */
  let { queue }: { queue?: Snippet } = $props();

  const KINDS = ["Images", "Video", "Audio", "Documents", "Ebooks", "Data", "Archives"];
  const recent = $derived(app.history.slice(0, 3));

  function ago(t: number): string {
    const s = Math.max(1, Math.round((Date.now() - t) / 1000));
    if (s < 60) return "just now";
    const m = Math.round(s / 60);
    if (m < 60) return `${m} min ago`;
    const h = Math.round(m / 60);
    if (h < 24) return `${h} h ago`;
    return `${Math.round(h / 24)} d ago`;
  }

  let confirmClear = $state(false);
  let clearTimer: ReturnType<typeof setTimeout> | undefined;
  function clearClick() {
    if (!confirmClear) {
      confirmClear = true;
      clearTimer = setTimeout(() => (confirmClear = false), 3000);
      return;
    }
    clearTimeout(clearTimer);
    confirmClear = false;
    app.clearHistory();
  }

  function openHistory() {
    app.historyFromSettings = false;
    app.historyOpen = true;
  }
</script>

{#if queue && app.items.length}
  {@render queue()}
{:else}
<div class="stage relative overflow-hidden {app.dragging ? 'is-over' : ''}">
  <button class="absolute inset-0 z-10 rounded-[14px]" onclick={() => app.browseFiles()} aria-label="Drop files or click to browse"></button>
  <div class="pointer-events-none flex flex-col items-center px-4 pt-7 pb-5">
    <div class="float"><Logo size={64} glow /></div>
    <div class="beam mt-4" aria-hidden="true"></div>
    <div class="mt-4 text-[18px] font-semibold tracking-[-0.02em]">Drop anything here</div>
    <div class="mt-1 text-[12px] text-muted">Convert, compress or download. Everything stays on your PC.</div>
    <div class="mt-3.5 flex flex-wrap justify-center gap-1">
      {#each KINDS as k}<span class="kind">{k}</span>{/each}
    </div>
  </div>
</div>
{/if}

<div class="mt-2.5 grid grid-cols-3 gap-2">
  <div class="flex flex-col gap-1.5">
    <button class="tile tile-row flex-1" onclick={() => app.browseFiles()}><FilePlus2 size={16} /><span>Files</span></button>
    <button class="tile tile-row flex-1" onclick={() => app.browseFolder()}><FolderPlus size={16} /><span>Folder</span></button>
  </div>
  <button class="tile" onclick={() => app.browseFiles({ compress: true })}>
    <FoldVertical size={18} /><span>Compress</span><small>Make files smaller</small>
  </button>
  <button class="tile" onclick={() => (app.downloadOpen = true)}>
    <Link size={18} /><span>Download from link</span><small>YouTube, TikTok &amp; more</small>
  </button>
</div>

{#if recent.length}
  <div class="mt-3.5 flex items-center justify-between px-1">
    <span class="text-[11px] font-semibold tracking-wide text-muted uppercase">Recent</span>
    <div class="flex items-center gap-3">
      <button
        class="flex items-center gap-1 text-[11.5px] {confirmClear ? 'font-medium text-danger' : 'text-muted hover:text-fg'}"
        onclick={clearClick}
      ><Trash2 size={12} />{confirmClear ? "Clear history?" : "Clear"}</button>
      <button class="flex items-center gap-1 text-[11.5px] text-muted hover:text-fg" onclick={openHistory}>View all<ArrowRight size={12} /></button>
    </div>
  </div>
  <div class="recent mt-1.5">
    {#each recent as h (h.id)}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="flex items-center gap-2.5 px-3 py-2" oncontextmenu={(e) => app.openMenu(e, historyMenu(h))}>
        <span class="kind w-12 shrink-0 text-center !py-0 font-mono uppercase" style="color:{formatColor(h.to)};background:color-mix(in srgb, {formatColor(h.to)} 14%, transparent);box-shadow:inset 0 0 0 1px color-mix(in srgb, {formatColor(h.to)} 30%, transparent)">{h.to}</span>
        <span class="min-w-0 flex-1 truncate text-[12.5px]" title={h.outputs[0]}>{h.name}</span>
        <span class="shrink-0 text-[11px] text-muted">{ago(h.at)}</span>
        {#if h.outputs[0]}
          <button class="shrink-0 text-muted hover:text-fg" onclick={() => api.revealPath(h.outputs[0])} title="Show in folder" aria-label="Show in folder"><FolderOpen size={13} /></button>
        {/if}
      </div>
    {/each}
  </div>
{:else}
  <div class="mt-2.5 text-center text-[11px] text-muted/80">Tip: paste a link with <span class="kbd">Ctrl</span> <span class="kbd">V</span> to download it</div>
{/if}
