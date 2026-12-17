<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Combine, Eraser, LoaderCircle, Play, Square, Wand2 } from "@lucide/svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import { app } from "./store.svelte";
</script>

<!-- the footer of Files: bulk target, output folder, merge / clear / cancel, Convert -->
<button onclick={() => app.openConvertAll()} class="chip shrink-0" title={t("files.convert_all_to")} aria-label={t("files.convert_all_to")}>
  <Wand2 size={13} class="text-accent" /> <span class="tb-lbl">{t("files.all_to")}</span>
</button>
<div class="min-w-0 flex-1"><OutputLoc /></div>
{#if app.mergeable.length > 1}
  <button onclick={() => app.mergeQueue()} disabled={app.merging} class="ico-btn" title={t("files.merge_pdf_n", { count: app.mergeable.length })} aria-label={t("files.merge_pdf")}>
    {#if app.merging}<LoaderCircle size={14} class="animate-spin" />{:else}<Combine size={14} />{/if}
  </button>
{/if}
{#if app.finishedCount}
  <button onclick={() => app.clearFinished()} class="ico-btn" title={t("files.clear_finished")} aria-label={t("files.clear_finished")}><Eraser size={14} /></button>
{/if}
{#if app.activeCount}
  <button onclick={() => app.cancelAll()} class="ico-btn" title={t("files.cancel_all")} aria-label={t("files.cancel_all")}><Square size={13} /></button>
{/if}
<button onclick={() => app.start()} disabled={!app.runnableCount} class="btn-primary shrink-0" title={t("files.convert")}>
  <Play size={12} fill="currentColor" /> {t("files.chip.convert")}{app.runnableCount > 1 ? ` ${app.runnableCount}` : ""}
</button>
