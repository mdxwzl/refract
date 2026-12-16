<script lang="ts">
  import { FilePlus2, FolderPlus, Link } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { app } from "./store.svelte";
</script>

<div class="stage strip relative mx-3 mb-1.5 flex h-[52px] shrink-0 items-center gap-2.5 overflow-hidden pr-2 pl-3 {app.dragging ? 'is-over' : ''}">
  <button class="absolute inset-0 z-0 rounded-[14px]" onclick={() => app.browseFiles()} aria-label="Drop more files or click to browse"></button>
  <div class="pointer-events-none z-10 flex min-w-0 flex-1 items-center gap-2.5">
    <Logo size={22} />
    <span class="truncate text-[12.5px] font-medium">Drop more files</span>
  </div>
  <div class="z-10 flex shrink-0 gap-1">
    <button class="chip !px-2" onclick={() => app.browseFiles()} title="Add files"><FilePlus2 size={13} />Files</button>
    <button class="chip !px-2" onclick={() => app.browseFolder()} title="Add folder"><FolderPlus size={13} />Folder</button>
    <button class="chip !px-2" onclick={() => (app.downloadOpen = true)} title="Download from URL"><Link size={13} />Link</button>
  </div>
  <i class="strip-beam" aria-hidden="true"></i>
</div>
