<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Bookmark } from "@lucide/svelte";

  let { suggest, onsave }: { suggest: string; onsave: (name: string) => void } = $props();
  let open = $state(false);
  let name = $state("");
  let inputEl = $state<HTMLInputElement>();

  function show() {
    name = suggest;
    open = true;
    queueMicrotask(() => inputEl?.select());
  }
  function commit() {
    if (!name.trim()) return;
    onsave(name);
    open = false;
  }
</script>

{#if open}
  <div class="flex items-center gap-1.5">
    <input
      bind:this={inputEl}
      bind:value={name}
      onkeydown={(e) => {
        if (e.key === "Enter") { e.preventDefault(); commit(); }
        else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); open = false; }
      }}
      maxlength="40"
      aria-label={t("options.preset_name")}
      class="field min-w-0 flex-1"
    />
    <button onclick={commit} disabled={!name.trim()} class="btn-primary !h-7 shrink-0 !px-2.5 !text-[11.5px]">{t("common.save")}</button>
    <button onclick={() => (open = false)} class="chip shrink-0">{t("common.cancel")}</button>
  </div>
{:else}
  <button onclick={show} class="chip w-full justify-center !gap-1.5"><Bookmark size={12} />{t("options.save_as_preset")}</button>
{/if}
