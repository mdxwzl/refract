<script lang="ts">
  import { app } from "./store.svelte";
  import { t, type TKey } from "./i18n.svelte";
  import type { ReleaseNotes } from "./types";

  /** What changed since the version that ran before, shown once after an update. */
  let { notes }: { notes: ReleaseNotes[] } = $props();
  const GROUPS: Record<string, TKey> = { Added: "news.added", Changed: "news.changed", Fixed: "news.fixed", Removed: "news.removed" };
  /** **bold** parts of an entry; every second piece is bold */
  const pieces = (entry: string) => entry.replaceAll("`", "").split("**");
  const close = () => (app.whatsNew = null);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && (e.stopPropagation(), close())} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="fade-in fixed inset-0 z-[80] flex items-center justify-center bg-black/45 px-4" onclick={close}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
  <div class="toast pop-in flex max-h-[80%] w-full max-w-[480px] flex-col rounded-xl" role="dialog" aria-modal="true" aria-label={t("news.title")} onclick={(e) => e.stopPropagation()}>
    <div class="px-5 pt-4 pb-1 text-[16px] font-semibold tracking-[-0.01em]">{t("news.title")}</div>
    <div class="min-h-0 flex-1 overflow-y-auto px-5 pb-3">
      {#each notes as r (r.version)}
        <div class="mt-2 text-[12px] text-muted">Refract {r.version}</div>
        {#each r.groups as g (g.title)}
          <div class="mt-3 text-[12px] font-semibold text-accent">{GROUPS[g.title] ? t(GROUPS[g.title]) : g.title}</div>
          <ul class="mt-1 list-disc space-y-1.5 pl-4 text-[12.5px] leading-snug marker:text-muted">
            {#each g.entries as entry (entry)}
              <li>{#each pieces(entry) as p, i}{#if i % 2}<b class="font-semibold">{p}</b>{:else}{p}{/if}{/each}</li>
            {/each}
          </ul>
        {/each}
      {/each}
    </div>
    <div class="flex justify-end px-5 pt-2 pb-4">
      <!-- svelte-ignore a11y_autofocus -->
      <button class="btn-primary !h-9 px-5" onclick={close} autofocus>{t("news.close")}</button>
    </div>
  </div>
</div>
