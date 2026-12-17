<script lang="ts">
  import { t } from "./i18n.svelte";
  import { FolderOpen, Upload } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import { app, type ToolId } from "./store.svelte";
  import { toolDef } from "./tools";
  import { categoryColor, formatBytes } from "./util";

  /** Empty state of a tool: a drop zone of its own plus the matching files already in Files. */
  let { tool }: { tool: ToolId } = $props();
  const def = $derived(toolDef(tool));
  const Icon = $derived(def.icon as any);
  const cands = $derived(app.toolItems(tool));
</script>

<div class="mx-auto flex w-full max-w-[560px] flex-col gap-3 pt-1">
  <button style="min-height:min(300px,50vh)" class="stage relative flex w-full flex-col items-center justify-center px-4 pt-7 pb-6 text-center {app.dragging ? 'is-over' : ''}" onclick={() => app.browseFor(tool, def.filters)}>
    <span class="drop-icon !size-11 !rounded-[13px]"><Icon size={20} /></span>
    <span class="beam mt-4" aria-hidden="true"></span>
    <span class="mt-3.5 text-[16px] font-semibold tracking-[-0.02em]">{def.dropTitle}</span>
    <span class="mt-1 max-w-[380px] text-[12px] text-muted">{def.dropHint}</span>
    <span class="chip is-set mt-4 !gap-1.5"><Upload size={13} />{tool === "subtitles" ? t("tool.choose_files") : t("tool.choose_file")}</span>
  </button>

  {#if cands.length}
    <section>
      <h3 class="sect">{t("tool.pick_from_files")}</h3>
      <div class="card divide-y divide-line overflow-hidden">
        {#each cands.slice(0, 8) as it (it.id)}
          {@const c = it.format ? categoryColor[it.format.category] : "#888"}
          <button class="flex w-full items-center gap-2.5 px-3 py-2 text-left hover:bg-surface-2" onclick={() => (tool === "subtitles" ? (app.subsFor = [...new Set([...app.subsFor, it.id])]) : app.openTool(tool, it))}>
            <span class="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-lg" style="color:{c};background:color-mix(in srgb, {c} 14%, transparent)">
              {#if it.thumb}<img src={it.thumb} alt="" class="size-full object-cover" />{:else}<CategoryIcon category={it.format?.category} size={15} />{/if}
            </span>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[12.5px] font-medium">{it.name}</span>
              <span class="block text-[11px] text-muted">{formatBytes(it.size)}</span>
            </span>
            <FolderOpen size={13} class="shrink-0 text-muted" />
          </button>
        {/each}
      </div>
    </section>
  {:else if app.items.length}
    <p class="px-1 text-center text-[11.5px] text-muted">{t("tool.none_fit")}</p>
  {/if}
</div>
