<script lang="ts">
  import { t } from "./i18n.svelte";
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
  import { formatColor, relativeTime } from "./util";

  const recent = $derived(app.history.slice(0, 3));
  const KINDS = ["images", "video", "audio", "documents", "ebooks", "data", "archives"] as const;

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
        <button class="absolute inset-0 z-10 rounded-[14px]" onclick={() => app.browseFiles()} aria-label={t("files.drop_aria")}></button>
        <div class="pointer-events-none flex flex-col items-center px-4 pt-5 pb-4">
          <div class="float"><Logo size={44} glow /></div>
          <div class="beam mt-3" aria-hidden="true"></div>
          <div class="mt-3 text-[17px] font-semibold tracking-[-0.02em]">{t("files.drop_title")}</div>
          <div class="mt-1 text-center text-[12px] text-muted">{t("files.drop_sub")}</div>
          <div class="mt-2.5 flex flex-wrap justify-center gap-1">
            {#each KINDS as k (k)}<span class="kind">{t(`files.kind.${k}`)}</span>{/each}
          </div>
        </div>
      </div>

      <section>
        <h3 class="sect">{t("files.tools")}</h3>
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
            <b>{t("nav.download")}</b>
            <small>{t("tool.download.desc")}</small>
          </button>
        </div>
      </section>

      {#if recent.length}
        <section>
          <div class="flex items-center justify-between">
            <h3 class="sect">{t("files.recent")}</h3>
            <div class="flex items-center gap-3">
              <button class="flex items-center gap-1 text-[11.5px] {confirmClear ? 'font-medium text-danger' : 'text-muted hover:text-fg'}" onclick={clearClick}>
                <Trash2 size={12} />{confirmClear ? t("history.clear_confirm") : t("common.clear")}
              </button>
              <button class="flex items-center gap-1 text-[11.5px] text-muted hover:text-fg" onclick={() => app.go("history")}>{t("common.view_all")}<ArrowRight size={12} /></button>
            </div>
          </div>
          <div class="recent mt-0.5">
            {#each recent as h (h.id)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <div class="flex items-center gap-2.5 px-3 py-2" oncontextmenu={(e) => app.openMenu(e, historyMenu(h))}>
                <span class="kind w-12 shrink-0 text-center !py-0 font-mono uppercase" style="color:{formatColor(h.to)};background:color-mix(in srgb, {formatColor(h.to)} 14%, transparent);box-shadow:inset 0 0 0 1px color-mix(in srgb, {formatColor(h.to)} 30%, transparent)">{h.to}</span>
                <span class="min-w-0 flex-1 truncate text-[12.5px]" title={h.outputs[0]}>{h.name}</span>
                <span class="shrink-0 text-[11px] text-muted">{relativeTime(h.at)}</span>
                {#if h.outputs[0]}
                  <button class="shrink-0 text-muted hover:text-fg" onclick={() => api.revealPath(h.outputs[0])} title={t("common.show_in_folder")} aria-label={t("common.show_in_folder")}><FolderOpen size={13} /></button>
                {/if}
              </div>
            {/each}
          </div>
        </section>
      {:else}
        <div class="text-center text-[11px] text-muted/80">{t("files.tip_paste_pre")} <span class="kbd">{t("common.key_ctrl")}</span> <span class="kbd">V</span> {t("files.tip_paste_post")}</div>
      {/if}
    </div>
  </ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}<Toolbar />{/snippet}
    <button class="strip mb-2 {app.dragging ? 'is-over' : ''}" onclick={() => app.browseFiles()}>
      <FilePlus2 size={14} />{t("files.drop_more")}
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
