<script lang="ts">
  import { Download, History, Inbox, Settings } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { app, type ViewId } from "./store.svelte";
  import { TOOLS } from "./tools";

  /** 196 px with labels, a 56 px icon rail when the window is narrow */
  let { rail = false }: { rail?: boolean } = $props();

  interface Entry { id: ViewId; label: string; icon: any }
  const top: Entry[] = [
    { id: "files", label: "Files", icon: Inbox },
    { id: "download", label: "Download", icon: Download },
  ];
  const tools: Entry[] = TOOLS.map((t) => ({ id: t.id, label: t.label, icon: t.icon as any }));
</script>

{#snippet item(e: Entry)}
  {@const Icon = e.icon}
  <button
    class="nav-item {app.view === e.id ? 'is-active' : ''}"
    onclick={() => app.go(e.id)}
    title={rail ? e.label : undefined}
    aria-label={e.label}
    aria-current={app.view === e.id ? "page" : undefined}
  >
    <Icon size={16} class="shrink-0" />
    {#if !rail}<span class="truncate">{e.label}</span>{/if}
    {#if e.id === "files" && app.items.length}<span class="count">{app.items.length}</span>{/if}
  </button>
{/snippet}

<nav class="sidebar {rail ? 'is-rail' : ''}" aria-label="Main">
  <div data-tauri-drag-region class="mb-2 flex h-[30px] items-center gap-2 {rail ? 'justify-center' : 'px-2'}">
    <Logo size={rail ? 24 : 20} />
    {#if !rail}<span data-tauri-drag-region class="wordmark">re<span>fract</span></span>{/if}
  </div>
  <div class="space-y-0.5">
    {#each top as e (e.id)}{@render item(e)}{/each}
  </div>
  <div class="nav-sep"></div>
  <div class="space-y-0.5">
    {#each tools as e (e.id)}{@render item(e)}{/each}
  </div>
  <div class="nav-sep"></div>
  {@render item({ id: "history", label: "History", icon: History })}
  <div class="flex-1"></div>
  {@render item({ id: "settings", label: "Settings", icon: Settings })}
</nav>
