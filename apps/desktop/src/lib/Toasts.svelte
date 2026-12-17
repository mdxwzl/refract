<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Check, CircleAlert, Info, X } from "@lucide/svelte";
  import { fly, fade } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { app } from "./store.svelte";
</script>

<div class="pointer-events-none fixed inset-x-3 bottom-3 z-[60] flex flex-col items-center gap-1.5" aria-live="polite">
  {#each app.toasts as toast (toast.id)}
    <div in:fly={{ y: 12, duration: 260, easing: cubicOut }} out:fade={{ duration: 160 }} class="toast pointer-events-auto flex max-w-full items-center gap-2 rounded-[10px] py-1.5 pr-1.5 pl-2.5 text-[12px]">
      {#if toast.kind === "success"}<Check size={14} class="shrink-0 text-ok" />
      {:else if toast.kind === "error"}<CircleAlert size={14} class="shrink-0 text-danger" />
      {:else}<Info size={14} class="shrink-0 text-accent" />{/if}
      <span class="min-w-0 flex-1 break-words">{toast.text}</span>
      <button onclick={() => app.dismissToast(toast.id)} class="ico-btn !size-5" aria-label={t("common.dismiss")}><X size={12} /></button>
    </div>
  {/each}
</div>
