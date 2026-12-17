<script lang="ts">
  import { Combine, Eraser, LoaderCircle, Play, Square, Wand2 } from "@lucide/svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import { app } from "./store.svelte";
</script>

<!-- the footer of Files: bulk target, output folder, merge / clear / cancel, Convert -->
<button onclick={() => app.openConvertAll()} class="chip shrink-0" title="Convert all files to…">
  <Wand2 size={13} class="text-accent" /> All to…
</button>
<div class="min-w-0 flex-1"><OutputLoc /></div>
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
