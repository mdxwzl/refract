<script lang="ts">
  import { Copy, FolderOpen, Search, Trash2, Download, RefreshCw, Upload } from "@lucide/svelte";
  import { api } from "./api";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import { historyMenu } from "./menus";
  import { dragOut } from "./dragout";
  import { basename, formatBytes, formatColor, fuzzy, relativeTime } from "./util";

  let query = $state("");
  let exists = $state<Record<string, boolean>>({});

  // Check which first outputs are still on disk.
  $effect(() => {
    const paths = app.history.map((h) => h.outputs[0]);
    api
      .pathsExist(paths)
      .then((r) => {
        const m: Record<string, boolean> = {};
        paths.forEach((p, i) => (m[p] = r[i]));
        exists = m;
      })
      .catch(() => {});
  });

  const shown = $derived.by(() => {
    const q = query.trim();
    if (!q) return app.history;
    return app.history.filter((h) => fuzzy(q, h.name, h.to, basename(h.outputs[0])) >= 0);
  });
  const missing = (p: string) => exists[p] === false;
</script>

<ToolLayout>
  {#snippet header()}
    <div class="mx-auto max-w-[760px]">
      <div class="search">
        <Search size={14} class="shrink-0 text-muted" />
        <input bind:value={query} placeholder="Search history…" aria-label="Search history" class="w-full bg-transparent outline-none placeholder:text-muted" />
      </div>
    </div>
  {/snippet}
  {#snippet footer()}
    <div class="min-w-0 flex-1 truncate text-[12px] text-muted">{app.history.length} finished {app.history.length === 1 ? "file" : "files"}{query.trim() ? ` · ${shown.length} shown` : ""}</div>
    <button onclick={() => app.clearHistory()} disabled={!app.history.length} class="chip shrink-0 !gap-1"><Trash2 size={12} />Clear history</button>
  {/snippet}
  <div class="mx-auto max-w-[760px]">
    {#each shown as h (h.id)}
      {@const out = h.outputs[0]}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div oncontextmenu={(e) => app.openMenu(e, historyMenu(h, missing(out)))} use:dragOut={() => (missing(out) ? [] : h.outputs)} class="opt !h-auto min-h-[40px] gap-2 !py-1.5 {missing(out) ? 'opacity-45' : ''}">
        <span class="shrink-0 text-muted">{#if h.kind === "download"}<Download size={13} />{:else}<RefreshCw size={13} />{/if}</span>
        <div class="min-w-0 flex-1">
          <div class="truncate text-[12.5px]" title={out}>{basename(out)}</div>
          <div class="truncate text-[11px] text-muted">
            {h.name}{#if h.to} → <b class="font-semibold" style="color:{formatColor(h.to)}">{h.to.toUpperCase()}</b>{/if}{h.bytes ? ` · ${formatBytes(h.bytes)}` : ""} · {relativeTime(h.at)}{missing(out) ? " · missing" : ""}
          </div>
        </div>
        <button onclick={() => api.revealPath(out).catch((e) => app.toast("error", String(e)))} disabled={missing(out)} class="ico-btn" title="Show in folder" aria-label="Show in folder"><FolderOpen size={13} /></button>
        <button onclick={() => app.copyFiles(h.outputs)} disabled={missing(out)} class="ico-btn" title="Copy file" aria-label="Copy file"><Copy size={13} /></button>
        {#if app.sharex}<button onclick={() => app.uploadSharex(h.outputs)} disabled={missing(out)} class="ico-btn" title="Upload with ShareX" aria-label="Upload with ShareX"><Upload size={13} /></button>{/if}
      </div>
    {:else}
      <div class="py-8 text-center text-muted">{app.history.length ? "No matches" : "Nothing here yet"}</div>
    {/each}
  </div>
</ToolLayout>
