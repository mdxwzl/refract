<script lang="ts">
  import { friendlyError } from "./errors";
  import { t } from "./i18n.svelte";
  import { ExternalLink, FolderOpen, LoaderCircle, Square } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import { basename } from "./util";

  /** Inline progress / last result for a footer. */
  let {
    busy = null,
    progress = 0,
    label = t("common.working"),
    last = [],
    oncancel,
  }: { busy?: string | null; progress?: number; label?: string; last?: string[]; oncancel?: () => void } = $props();
  const fail = (e: unknown) => app.toast("error", friendlyError(e));
</script>

{#if busy}
  <div class="flex min-w-0 flex-1 items-center gap-2 text-[12px]">
    <LoaderCircle size={13} class="shrink-0 animate-spin text-accent" />
    <span class="hidden min-w-0 truncate sm:inline">{label}</span>
    <div class="meter min-w-8 flex-1 {progress < 0 ? 'animate-pulse' : ''}" style="height:4px"><div style="width:{progress < 0 ? 60 : Math.max(3, progress * 100)}%"></div></div>
    {#if progress >= 0}<span class="badge-val shrink-0 tabular-nums">{Math.round(progress * 100)}%</span>{/if}
    {#if oncancel}<button onclick={oncancel} class="ico-btn shrink-0" title={t("common.cancel")} aria-label={t("common.cancel")}><Square size={12} /></button>{/if}
  </div>
{:else if last.length}
  <div class="flex min-w-0 flex-1 items-center gap-1.5 text-[12px]">
    <span class="min-w-0 flex-1 truncate text-ok" title={last[0]}>{last.length > 1 ? t("common.file_count", { count: last.length }) : basename(last[0])}</span>
    <button onclick={() => api.openPath(last[0]).catch(fail)} class="chip shrink-0 !px-2" title={t("common.open")} aria-label={t("common.open")}><ExternalLink size={12} /></button>
    <button onclick={() => api.revealPath(last[0]).catch(fail)} class="chip shrink-0 !px-2" title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")}><FolderOpen size={12} /></button>
  </div>
{:else}
  <div class="flex-1"></div>
{/if}
