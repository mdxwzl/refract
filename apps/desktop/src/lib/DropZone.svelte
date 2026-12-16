<script lang="ts">
  import { FilePlus2, FolderPlus, Link } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { app } from "./store.svelte";
</script>

<div class="stage relative overflow-hidden {app.dragging ? 'is-over' : ''}">
  <button class="absolute inset-0 z-10 rounded-[14px]" onclick={() => app.browseFiles()} aria-label="Drop files or click to browse"></button>
  <div class="pointer-events-none flex flex-col items-center pt-5 pb-4">
    <div class="float"><Logo size={46} glow /></div>
    <div class="beam mt-3" aria-hidden="true"></div>
    <div class="mt-3 text-[15px] font-semibold tracking-[-0.015em]">Drop anything here</div>
    <div class="mt-1 text-[11.5px] text-muted">Files, folders or a link. Converted on your PC.</div>
  </div>
</div>

<div class="mt-2 grid grid-cols-3 gap-2">
  <button class="tile" onclick={() => app.browseFiles()}><FilePlus2 size={16} /><span>Files</span></button>
  <button class="tile" onclick={() => app.browseFolder()}><FolderPlus size={16} /><span>Folder</span></button>
  <button class="tile" onclick={() => (app.downloadOpen = true)}><Link size={16} /><span>Link</span></button>
</div>
<div class="mt-2 text-center text-[10.5px] text-muted/80">Tip: paste a link with <span class="kbd">Ctrl</span> <span class="kbd">V</span> to download it</div>
