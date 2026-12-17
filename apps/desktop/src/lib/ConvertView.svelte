<script lang="ts">
  import FilePick from "./FilePick.svelte";
  import FormatPicker from "./FormatPicker.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
</script>

{#if app.items.length}
  <FormatPicker />
{:else}
  <ToolLayout><FilePick tool="convert" /></ToolLayout>
{/if}
