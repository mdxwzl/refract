<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Download, FilePlus, FolderPlus, History, Inbox, Search, Settings, SunMoon } from "@lucide/svelte";
  import { api } from "./api";
  import { keys } from "./platform";
  import { app } from "./store.svelte";
  import type { TargetInfo } from "./types";
  import { fuzzy } from "./util";
  import { compressible } from "./store.svelte";
  import { TOOLS } from "./tools";

  let query = $state("");
  let active = $state(0);
  let common = $state<TargetInfo[]>([]);
  let inputEl = $state<HTMLInputElement>();

  interface Cmd { id: string; label: string; hint?: string; icon?: any; tool?: string; run: () => void }

  $effect(() => {
    if (!app.paletteOpen) return;
    query = "";
    active = 0;
    queueMicrotask(() => inputEl?.focus());
    const froms = [...new Set(app.items.filter((i) => i.format && !i.busy).map((i) => i.format!.id))];
    if (froms.length) api.commonTargets(froms).then((r) => (common = r));
    else common = [];
  });

  const base = $derived<Cmd[]>([
    { id: "add", icon: FilePlus, label: t("cmd.add_files"), hint: keys("Ctrl+O"), run: () => app.browseFiles() },
    { id: "folder", icon: FolderPlus, label: t("cmd.add_folder"), run: () => app.browseFolder() },
    { id: "files", icon: Inbox, label: t("cmd.go_files"), run: () => app.go("files") },
    { id: "download", icon: Download, tool: "download", label: t("cmd.download"), hint: t("nav.download"), run: () => app.go("download") },
    ...TOOLS.map((tool): Cmd => ({ id: "tool-" + tool.id, icon: tool.icon, tool: tool.id, label: tool.label, hint: tool.desc, run: () => app.go(tool.id) })),
    { id: "convert-all", label: t("cmd.convert_all"), hint: keys("Ctrl+Enter"), run: () => app.start() },
    { id: "clear", label: t("cmd.clear_finished"), run: () => app.clearFinished() },
    { id: "clear-all", label: t("cmd.clear_queue"), run: () => app.clearAll() },
    { id: "cancel", label: t("cmd.cancel_all"), run: () => app.cancelAll() },
    { id: "out", label: t("cmd.choose_output"), run: () => app.chooseOutputDir() },
    { id: "history", icon: History, label: t("cmd.open_history"), run: () => app.go("history") },
    { id: "settings", icon: Settings, label: t("cmd.open_settings"), hint: keys("Ctrl+,"), run: () => app.go("settings") },
    { id: "theme", icon: SunMoon, label: t("cmd.toggle_dark"), run: () => { app.settings.theme = document.documentElement.classList.contains("dark") ? "light" : "dark"; app.persist(); } },
  ]);
  const cmds = $derived.by(() => {
    const dyn: Cmd[] = common.map((tg) => ({
      id: "to-" + tg.format.id,
      label: t("cmd.convert_all_to", { format: tg.format.id.toUpperCase() }),
      hint: tg.format.name,
      run: () => app.setAllTarget(tg.format.id),
    }));
    const extra: Cmd[] = app.finishedCount ? [{ id: "copy-all", label: t("cmd.copy_all"), hint: t("cmd.copy_all_hint"), run: () => app.copyAllResults() }] : [];
    if (app.finishedCount && app.sharex) extra.push({ id: "sharex-all", label: t("cmd.sharex_all"), run: () => app.uploadAllResults() });
    if (app.items.some((i) => i.format && compressible(i.format.id) && !i.busy)) {
      extra.push({ id: "compress-all", label: t("compress.all"), hint: t("compress.all_hint"), run: () => app.compressAll() });
    }
    const pre: Cmd[] = app.presets.map((p) => ({
      id: "preset-" + p.id,
      label: t("cmd.apply_preset", { name: p.name }),
      hint: app.describePreset(p),
      run: () => app.applyPresetToAll(p),
    }));
    extra.push(...pre);
    const all = [...base, ...extra, ...dyn];
    const q = query.trim();
    if (!q) return [...base, ...extra, ...dyn.slice(0, 5)];
    return all
      .map((c) => ({ c, s: fuzzy(q, c.label, c.hint ?? "") }))
      .filter((x) => x.s >= 0)
      .sort((a, b) => b.s - a.s)
      .map((x) => x.c)
      .slice(0, 30);
  });
  $effect(() => {
    void query;
    active = 0;
  });
  function run(c: Cmd) {
    app.paletteOpen = false;
    c.run();
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === "Escape") app.paletteOpen = false;
    else if (e.key === "ArrowDown") { e.preventDefault(); active = Math.min(cmds.length - 1, active + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); active = Math.max(0, active - 1); }
    else if (e.key === "Enter" && cmds[active]) { e.preventDefault(); run(cmds[active]); }
  }
</script>

{#if app.paletteOpen}
  <div class="flex flex-col">
    <div class="search">
      <Search size={14} class="shrink-0 text-muted" />
      <input bind:this={inputEl} bind:value={query} onkeydown={onkey} placeholder={t("cmd.placeholder")} aria-label={t("cmd.aria")} class="w-full bg-transparent outline-none placeholder:text-muted" />
    </div>
    <div class="-mx-1 mt-1.5 max-h-[min(340px,calc(100vh-170px))] overflow-y-auto px-1" role="listbox" aria-label={t("app.commands")}>
      {#each cmds as c, i (c.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div role="option" tabindex="-1" aria-selected={i === active} onclick={() => run(c)} onmousemove={() => (active = i)} class="opt justify-between">
          {#if c.icon}{@const I = c.icon}<span class="cmd-ico" data-tool={c.tool}><I size={14} /></span>{:else}<span class="cmd-ico"></span>{/if}
          <span class="min-w-0 flex-1 truncate">{c.label}</span>
          {#if c.hint}<span class={/^(Ctrl|⌘)/.test(c.hint) ? "kbd" : "shrink-0 text-[11px] text-muted"}>{c.hint}</span>{/if}
        </div>
      {:else}
        <div class="py-8 text-center text-muted">{t("cmd.none")}</div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .cmd-ico {
    display: grid;
    flex-shrink: 0;
    place-items: center;
    width: 18px;
    color: var(--muted);
  }
  .cmd-ico[data-tool] {
    color: var(--tc-fg);
  }
</style>
