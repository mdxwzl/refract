<script lang="ts">
  import { Combine, Eraser, Folder, LoaderCircle, Play, Square, Wand2 } from "@lucide/svelte";
  import { app } from "./store.svelte";
  import { basename } from "./util";

  let allBtn = $state<HTMLButtonElement>();
  let outMenu = $state(false);

  function pickAll() {
    if (allBtn) app.picker = { kind: "all", rect: allBtn.getBoundingClientRect() };
  }
  const outLabel = $derived(
    app.settings.outputMode === "folder" && app.settings.outputDir ? basename(app.settings.outputDir) : "Same folder",
  );
</script>

<footer class="relative flex shrink-0 items-center gap-1.5 px-3 pt-2 pb-3">
  <button bind:this={allBtn} onclick={pickAll} class="chip shrink-0" title="Convert all files to…">
    <Wand2 size={13} class="text-accent" /> All to…
  </button>

  <div class="relative min-w-0 flex-1">
    <button
      onclick={() => (outMenu = !outMenu)}
      class="chip w-full !bg-transparent !px-2 text-muted hover:text-fg"
      title={app.settings.outputMode === "folder" && app.settings.outputDir ? app.settings.outputDir : "Output location"}
      aria-haspopup="menu"
      aria-expanded={outMenu}
    >
      <Folder size={13} class="shrink-0" /> <span class="truncate">{outLabel}</span>
    </button>
    {#if outMenu}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="fixed inset-0 z-30" onclick={() => (outMenu = false)}></div>
      <div class="toast pop-in absolute bottom-full left-0 z-40 mb-1.5 w-48 rounded-[10px] p-1" role="menu">
        <button
          role="menuitem"
          class="block w-full rounded-lg px-2.5 py-1.5 text-left hover:bg-surface-2 {app.settings.outputMode === 'source' ? 'text-accent' : ''}"
          onclick={() => { app.settings.outputMode = "source"; app.persist(); outMenu = false; }}>Same folder as source</button
        >
        <button
          role="menuitem"
          class="block w-full rounded-lg px-2.5 py-1.5 text-left hover:bg-surface-2 {app.settings.outputMode === 'folder' ? 'text-accent' : ''}"
          onclick={() => { outMenu = false; app.chooseOutputDir(); }}>Choose folder…</button
        >
      </div>
    {/if}
  </div>

  {#if app.mergeable.length > 1}
    <button onclick={() => app.mergeQueue()} disabled={app.merging} class="ico-btn" title="Merge {app.mergeable.length} PDFs and images into one PDF" aria-label="Merge into one PDF">
      {#if app.merging}<LoaderCircle size={14} class="animate-spin" />{:else}<Combine size={14} />{/if}
    </button>
  {/if}
  {#if app.finishedCount}
    <button onclick={() => app.clearFinished()} class="ico-btn" title="Clear finished" aria-label="Clear finished"><Eraser size={14} /></button>
  {/if}
  {#if app.activeCount}
    <button onclick={() => app.cancelAll()} class="ico-btn" title="Cancel all" aria-label="Cancel all"><Square size={13} /></button>
  {/if}
  <button onclick={() => app.start()} disabled={!app.runnableCount} class="btn-primary shrink-0" title="Convert (Ctrl+Enter)">
    <Play size={12} fill="currentColor" /> Convert{app.runnableCount > 1 ? ` ${app.runnableCount}` : ""}
  </button>
</footer>
