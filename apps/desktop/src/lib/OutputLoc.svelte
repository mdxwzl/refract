<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Folder } from "@lucide/svelte";
  import { app } from "./store.svelte";
  import { basename } from "./util";

  /** where results go: the label of the output folder, a menu to change it */
  let { compact = false }: { compact?: boolean } = $props();
  let open = $state(false);
  const label = $derived(app.settings.outputMode === "folder" && app.settings.outputDir ? basename(app.settings.outputDir) : t("common.same_folder_short"));
</script>

<div class="relative min-w-0 {compact ? 'shrink-0' : ''}" style="max-width:190px">
  <button
    onclick={() => (open = !open)}
    class="chip max-w-full !bg-transparent !px-2 text-muted hover:text-fg"
    title={app.settings.outputMode === "folder" && app.settings.outputDir ? app.settings.outputDir : t("files.saved_next_to")}
    aria-haspopup="menu"
    aria-expanded={open}
  >
    <Folder size={13} class="shrink-0" /> <span class="truncate">{label}</span>
  </button>
  {#if open}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="fixed inset-0 z-30" onclick={() => (open = false)}></div>
    <div class="toast pop-in absolute bottom-full left-0 z-40 mb-1.5 w-52 rounded-[10px] p-1" role="menu">
      <button
        role="menuitem"
        class="block w-full rounded-lg px-2.5 py-1.5 text-left hover:bg-surface-2 {app.settings.outputMode === 'source' ? 'text-accent' : ''}"
        onclick={() => { app.settings.outputMode = "source"; app.persist(); open = false; }}>{t("common.same_folder")}</button
      >
      <button
        role="menuitem"
        class="block w-full rounded-lg px-2.5 py-1.5 text-left hover:bg-surface-2 {app.settings.outputMode === 'folder' ? 'text-accent' : ''}"
        onclick={() => { open = false; app.chooseOutputDir(); }}>{t("common.choose_folder")}</button
      >
    </div>
  {/if}
</div>
