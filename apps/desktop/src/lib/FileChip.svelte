<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Check, ChevronDown, FolderOpen, X } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import { app, type ToolId } from "./store.svelte";
  import { toolDef } from "./tools";
  import { basename, categoryColor, formatBytes } from "./util";

  /** The file a tool works on, as a chip in the header; click to switch to another matching queued file. */
  let { tool }: { tool: ToolId } = $props();
  let open = $state(false);
  const def = $derived(toolDef(tool));
  const multi = $derived(tool === "subtitles");
  const cands = $derived(app.toolItems(tool));
  const path = $derived(app.toolPath(tool));
  const label = $derived(
    multi && app.subsFor.length > 1
      ? t("common.file_count", { count: app.subsFor.length })
      : path
        ? basename(path)
        : tool === "convert" && app.items.length
          ? app.items.length > 1 ? t("tool.all_files_n", { count: app.items.length }) : t("tool.all_files")
          : "",
  );
  const selected = (id: string) =>
    multi ? app.subsFor.includes(id) : app.items.find((i) => i.id === id)?.path === path && !!path;
  function pickItem(id: string) {
    const it = app.items.find((i) => i.id === id);
    if (!it) return;
    if (multi) {
      app.subsFor = app.subsFor.includes(id) ? app.subsFor.filter((x) => x !== id) : [...app.subsFor, id];
      return;
    }
    open = false;
    app.openTool(tool, it);
  }
  function browse() {
    open = false;
    void app.browseFor(tool, def.filters);
  }
</script>

{#if label}
  <div class="relative flex min-w-0 items-center gap-0.5">
    <button class="file-chip" onclick={() => (open = !open)} aria-haspopup="menu" aria-expanded={open} title={path ?? ""}>
      <FolderOpen size={12} class="shrink-0 text-muted" />
      <span class="truncate" style="max-width:min(260px, 36vw)">{label}</span>
      <ChevronDown size={12} class="shrink-0 text-muted" />
    </button>
    {#if tool !== "convert" && (path || (multi && app.subsFor.length))}
      <button class="ico-btn shrink-0" onclick={() => app.closeTool(tool)} title={t("tool.close_file")} aria-label={t("tool.close_file")}><X size={13} /></button>
    {/if}
    {#if open}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="fixed inset-0 z-30" onclick={() => (open = false)}></div>
      <div class="toast pop-in absolute left-0 top-full z-40 mt-1.5 max-h-[300px] w-[280px] overflow-y-auto rounded-[10px] p-1" role="menu">
        {#if tool === "convert" && cands.length > 1}
          <button role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] hover:bg-surface-2" onclick={() => { open = false; app.openConvertAll(); }}>
            <span class="flex-1">{t("tool.all_files_n", { count: cands.length })}</span>
            {#if !path}<Check size={13} class="shrink-0 text-accent" />{/if}
          </button>
        {/if}
        {#each cands as it (it.id)}
          {@const c = it.format ? categoryColor[it.format.category] : "#888"}
          <button role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-left hover:bg-surface-2" onclick={() => pickItem(it.id)}>
            <span class="flex size-6 shrink-0 items-center justify-center overflow-hidden rounded-md" style="color:{c};background:color-mix(in srgb, {c} 14%, transparent)">
              {#if it.thumb}<img src={it.thumb} alt="" class="size-full object-cover" />{:else}<CategoryIcon category={it.format?.category} size={13} />{/if}
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[12px]">{it.name}</span>
              <span class="block text-[10.5px] text-muted">{formatBytes(it.size)}</span>
            </span>
            {#if selected(it.id)}<Check size={13} class="shrink-0 text-accent" />{/if}
          </button>
        {:else}
          <div class="px-3 py-2 text-[12px] text-muted">{t("tool.no_more")}</div>
        {/each}
        <div class="my-1 h-px bg-line"></div>
        <button role="menuitem" class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left text-[12px] hover:bg-surface-2" onclick={browse}>
          <FolderOpen size={13} class="text-muted" />{t("tool.browse")}
        </button>
      </div>
    {/if}
  </div>
{/if}
