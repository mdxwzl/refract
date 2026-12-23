<script lang="ts">
  import { onMount } from "svelte";
  import { getVersion } from "@tauri-apps/api/app";
  import { t } from "./i18n.svelte";
  import { Download, History, Inbox, Settings } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { isMac } from "./platform";
  import { app, type ViewId } from "./store.svelte";
  import { TOOLS } from "./tools";

  /** 196 px with labels, a 56 px icon rail when the window is narrow */
  let { rail = false }: { rail?: boolean } = $props();

  let version = $state("");
  onMount(() => {
    getVersion().then((v) => (version = v.split(".").slice(0, 2).join("."))).catch(() => {});
  });

  interface Entry { id: ViewId; icon: any }
  const top: Entry[] = [
    { id: "files", icon: Inbox },
    { id: "download", icon: Download },
  ];
  const tools: Entry[] = TOOLS.map((tool) => ({ id: tool.id, icon: tool.icon as any }));
</script>

{#snippet item(e: Entry)}
  {@const Icon = e.icon}
  {@const label = t(`nav.${e.id}`)}
  <button
    class="nav-item {app.view === e.id ? 'is-active' : ''}"
    data-tool={e.id}
    onclick={() => app.go(e.id)}
    title={rail ? label : undefined}
    aria-label={label}
    aria-current={app.view === e.id ? "page" : undefined}
  >
    <Icon size={16} class="shrink-0" />
    {#if !rail}<span class="truncate">{label}</span>{/if}
    {#if e.id === "files" && app.items.length}<span class="count">{app.items.length}</span>{/if}
  </button>
{/snippet}

<nav class="sidebar {rail ? 'is-rail' : ''}" aria-label={t("app.main_nav")}>
  {#if isMac}<div data-tauri-drag-region class="traffic-lights"></div>{/if}
  <div data-tauri-drag-region class="brand {rail ? 'justify-center' : 'px-2'}">
    <Logo size={rail ? 24 : 22} shimmer />
    {#if !rail}
      <div data-tauri-drag-region class="min-w-0">
        <span data-tauri-drag-region class="wordmark block">re<span>fract</span></span>
        {#if version}<span data-tauri-drag-region class="ver">v{version}</span>{/if}
      </div>
    {/if}
  </div>
  <div class="brand-line" aria-hidden="true"></div>
  <div class="space-y-0.5">
    {#each top as e (e.id)}{@render item(e)}{/each}
  </div>
  <div class="nav-sep"></div>
  <div class="space-y-0.5">
    {#each tools as e (e.id)}{@render item(e)}{/each}
  </div>
  <div class="nav-sep"></div>
  {@render item({ id: "history", icon: History })}
  <div class="flex-1"></div>
  {@render item({ id: "settings", icon: Settings })}
</nav>
