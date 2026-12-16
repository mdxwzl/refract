<script lang="ts">
  import {
    Archive, BookOpen, Box, Braces, Captions, FileText, FileImage, Film, Music, PenTool,
    Presentation, Table, Type, File,
  } from "@lucide/svelte";
  import type { Category } from "./types";

  let { category, size = 18 }: { category: Category | null | undefined; size?: number } = $props();
  const icons = {
    image: FileImage, vector: PenTool, audio: Music, video: Film, document: FileText,
    spreadsheet: Table, presentation: Presentation, ebook: BookOpen, archive: Archive,
    data: Braces, subtitle: Captions, font: Type, model3d: Box,
  };
  const Icon = $derived(category ? icons[category] : File);
</script>

<Icon {size} />
