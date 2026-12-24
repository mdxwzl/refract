<script lang="ts">
  import { near } from "./near";
  import QueueRow from "./QueueRow.svelte";
  import type { QueueItem } from "./store.svelte";

  /** A place in the queue. The row itself (about 60 elements) only exists while it is close to the visible part. */
  let { item, first }: { item: QueueItem; first: boolean } = $props();
  // svelte-ignore state_referenced_locally
  let shown = $state(first); // the rows on the first screen are there at once
  let height = $state(50);
</script>

<div use:near={(v) => (shown = v)} style:min-height={shown ? null : `${height}px`}>
  {#if shown}<div bind:offsetHeight={() => height, (h) => h && (height = h)}><QueueRow {item} /></div>{/if}
</div>
