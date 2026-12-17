<script lang="ts">
  import { t } from "./i18n.svelte";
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
        <input bind:value={query} placeholder={t("history.search")} aria-label={t("history.search_aria")} class="w-full bg-transparent outline-none placeholder:text-muted" />
      </div>
    </div>
  {/snippet}
  {#snippet footer()}
    <div class="min-w-0 flex-1 truncate text-[12px] text-muted">{t("history.count", { count: app.history.length })}{query.trim() ? ` · ${t("history.shown", { count: shown.length })}` : ""}</div>
    <button onclick={() => app.clearHistory()} disabled={!app.history.length} class="chip shrink-0 !gap-1"><Trash2 size={12} />{t("history.clear")}</button>
  {/snippet}
  <div class="mx-auto max-w-[760px]">
    {#each shown as h (h.id)}
      {@const out = h.outputs[0]}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div oncontextmenu={(e) => app.openMenu(e, historyMenu(h, missing(out)))} use:dragOut={() => (missing(out) ? [] : h.outputs)} class="opt !h-auto min-h-[40px] gap-2 !py-1.5 {missing(out) ? 'opacity-45' : ''}">
        <span class="shrink-0 text-muted">{#if h.kind === "download"}<Download size={13} />{:else}<RefreshCw size={13} />{/if}</span>
        <div class="min-w-0 flex-1">
          <div class="truncate text-[12.5px]" title={out}>{basename(out)}</div>
          <div class="truncate text-[11px] text-muted" title={h.name}>
            {h.name}{#if h.to}{" → "}<b class="font-semibold" style="color:{formatColor(h.to)}">{h.to.toUpperCase()}</b>{/if}{h.bytes ? ` · ${formatBytes(h.bytes)}` : ""} · {relativeTime(h.at)}{missing(out) ? ` · ${t("history.missing")}` : ""}
          </div>
        </div>
        <button onclick={() => api.revealPath(out).catch((e) => app.toast("error", String(e)))} disabled={missing(out)} class="ico-btn" title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")}><FolderOpen size={13} /></button>
        <button onclick={() => app.copyFiles(h.outputs)} disabled={missing(out)} class="ico-btn" title={t("common.copy_file")} aria-label={t("common.copy_file")}><Copy size={13} /></button>
        {#if app.sharex}<button onclick={() => app.uploadSharex(h.outputs)} disabled={missing(out)} class="ico-btn" title={t("menu.upload_sharex")} aria-label={t("menu.upload_sharex")}><Upload size={13} /></button>{/if}
      </div>
    {:else}
      <div class="py-8 text-center text-muted">{app.history.length ? t("common.no_matches") : t("history.empty")}</div>
    {/each}
  </div>
</ToolLayout>
