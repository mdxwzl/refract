<script lang="ts">
  import type { Category } from "./types";
  import { categoryColor } from "./util";

  let { id, category }: { id: string; category: Category } = $props();
  const c = $derived(categoryColor[category]);
</script>

<span class="badge" style="color:{c};background:color-mix(in srgb, {c} 15%, transparent)">{id}</span>
