<script lang="ts">
  import type { Snippet } from "svelte";

  /** One layout for every page: optional fixed header strip, a body that scrolls, a footer that never does. */
  let {
    header,
    footer,
    children,
    pad = true,
    scroll = true,
  }: { header?: Snippet; footer?: Snippet; children?: Snippet; pad?: boolean; scroll?: boolean } = $props();
</script>

<div class="flex min-h-0 flex-1 flex-col">
  {#if header}<div class="shrink-0 px-4 pb-2">{@render header()}</div>{/if}
  <div class="tl-body min-h-0 flex-1 {scroll ? 'overflow-y-auto' : 'flex flex-col overflow-hidden'} {pad ? 'px-4 pb-3' : ''}">
    {@render children?.()}
  </div>
  {#if footer}<footer class="tl-foot">{@render footer()}</footer>{/if}
</div>
