<script lang="ts">
  import { ArrowRight, FilePlus2, FolderOpen, Link, Trash2 } from "@lucide/svelte";
  import { cubicOut } from "svelte/easing";
  import { flip } from "svelte/animate";
  import { fly, slide } from "svelte/transition";
  import Logo from "./Logo.svelte";
  import OptionsDrawer from "./OptionsDrawer.svelte";
  import QueueRow from "./QueueRow.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import Toolbar from "./Toolbar.svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import { historyMenu } from "./menus";
  import { TOOLS } from "./tools";
  import { formatColor } from "./util";

  const recent = $derived(app.history.slice(0, 3));
  const KINDS = ["Images", "Video", "Audio", "Documents", "Ebooks", "Data", "Archives"];

  function ago(t: number): string {
    const s = Math.max(1, Math.round((Date.now() - t) / 1000));
    if (s < 60) return "just now";
    const m = Math.round(s / 60);
    if (m < 60) return `${m} min ago`;
    const h = Math.round(m / 60);
    if (h < 24) return `${h} h ago`;
    return `${Math.round(h / 24)} d ago`;
  }

  let confirmClear = $state(false);
  let clearTimer: ReturnType<typeof setTimeout> | undefined;
  function clearClick() {
    if (!confirmClear) {
      confirmClear = true;
      clearTimer = setTimeout(() => (confirmClear = false), 3000);
      return;
    }
    clearTimeout(clearTimer);
    confirmClear = false;
    app.clearHistory();
  }
</script>

{#if app.optionsFor}
  <OptionsDrawer />
{:else if !app.items.length}
  <ToolLayout>
    <div class="mx-auto flex max-w-[860px] flex-col gap-4 pt-1">
      <div class="stage relative overflow-hidden {app.dragging ? 'is-over' : ''}">
        <button class="absolute inset-0 z-10 rounded-[14px]" onclick={() => app.browseFiles()} aria-label="Drop files or click to browse"></button>
        <div class="pointer-events-none flex flex-col items-center px-4 pt-5 pb-4">
          <div class="float"><Logo size={44} glow /></div>
          <div class="beam mt-3" aria-hidden="true"></div>
          <div class="mt-3 text-[17px] font-semibold tracking-[-0.02em]">Drop anything here</div>
          <div class="mt-1 text-center text-[12px] text-muted">or click to browse. Everything stays on your PC.</div>
          <div class="mt-2.5 flex flex-wrap justify-center gap-1">
            {#each KINDS as k}<span class="kind">{k}</span>{/each}
          </div>
        </div>
      </div>

      <section>
        <h3 class="sect">Tools</h3>
        <div class="tool-grid stagger">
          {#each TOOLS as t (t.id)}
            {@const Icon = t.icon as any}
            <button class="tool-tile" onclick={() => app.go(t.id)}>
              <span class="ti"><Icon size={16} /></span>
              <b>{t.label}</b>
              <small>{t.desc}</small>
            </button>
          {/each}
          <button class="tool-tile" onclick={() => app.go("download")}>
            <span class="ti"><Link size={16} /></span>
            <b>Download</b>
            <small>YouTube, TikTok and 1000+ sites</small>
          </button>
        </div>
      </section>

      {#if recent.length}
        <section>
          <div class="flex items-center justify-between">
            <h3 class="sect">Recent</h3>
            <div class="flex items-center gap-3">
              <button class="flex items-center gap-1 text-[11.5px] {confirmClear ? 'font-medium text-danger' : 'text-muted hover:text-fg'}" onclick={clearClick}>
                <Trash2 size={12} />{confirmClear ? "Clear history?" : "Clear"}
              </button>
              <button class="flex items-center gap-1 text-[11.5px] text-muted hover:text-fg" onclick={() => app.go("history")}>View all<ArrowRight size={12} /></button>
            </div>
          </div>
          <div class="recent mt-0.5">
            {#each recent as h (h.id)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="flex items-center gap-2.5 px-3 py-2" oncontextmenu={(e) => app.openMenu(e, historyMenu(h))}>
                <span class="kind w-12 shrink-0 text-center !py-0 font-mono uppercase" style="color:{formatColor(h.to)};background:color-mix(in srgb, {formatColor(h.to)} 14%, transparent);box-shadow:inset 0 0 0 1px color-mix(in srgb, {formatColor(h.to)} 30%, transparent)">{h.to}</span>
                <span class="min-w-0 flex-1 truncate text-[12.5px]" title={h.outputs[0]}>{h.name}</span>
                <span class="shrink-0 text-[11px] text-muted">{ago(h.at)}</span>
                {#if h.outputs[0]}
                  <button class="shrink-0 text-muted hover:text-fg" onclick={() => api.revealPath(h.outputs[0])} title="Show in folder" aria-label="Show in folder"><FolderOpen size={13} /></button>
                {/if}
              </div>
            {/each}
          </div>
        </section>
      {:else}
        <div class="text-center text-[11px] text-muted/80">Tip: paste a link with <span class="kbd">Ctrl</span> <span class="kbd">V</span> to download it</div>
      {/if}
    </div>
  </ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}<Toolbar />{/snippet}
    <button class="strip mb-2 {app.dragging ? 'is-over' : ''}" onclick={() => app.browseFiles()}>
      <FilePlus2 size={14} />Drop more files here, or click to add
    </button>
    <div class="queue-list space-y-1.5">
      {#each app.items as item (item.id)}
        <div animate:flip={{ duration: 220, easing: cubicOut }} in:fly={{ y: 8, duration: 240, easing: cubicOut }} out:slide={{ duration: 180 }}>
          <QueueRow {item} />
        </div>
      {/each}
    </div>
  </ToolLayout>
{/if}
