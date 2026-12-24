<script lang="ts">
  // Installs the new version with one click, or opens its release page where the app cannot do that by itself.
  import { Download, LoaderCircle } from "@lucide/svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import { app } from "./store.svelte";
</script>

{#if app.appUpdate}
  {@const p = app.updateProgress}
  {#if app.appUpdate.installable}
    <button class="chip is-set shrink-0 !gap-1 tabular-nums" onclick={() => app.installAppUpdate()} disabled={p !== null}>
      {#if p !== null}<LoaderCircle size={12} class="animate-spin" />{Math.round(p * 100)}%{:else}<Download size={12} />{t("app.update_install")}{/if}
    </button>
  {/if}
  <button class="chip shrink-0" onclick={() => api.openPath(app.appUpdate!.url).catch(() => {})}>{t("common.view_release")}</button>
{/if}
