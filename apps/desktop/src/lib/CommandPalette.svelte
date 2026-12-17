<script lang="ts">
  import { Search } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import type { TargetInfo } from "./types";
  import { fuzzy } from "./util";
  import { compressible } from "./store.svelte";
  import { TOOLS } from "./tools";

  let query = $state("");
  let active = $state(0);
  let common = $state<TargetInfo[]>([]);
  let inputEl = $state<HTMLInputElement>();

  interface Cmd { id: string; label: string; hint?: string; run: () => void }

  $effect(() => {
    if (!app.paletteOpen) return;
    query = "";
    active = 0;
    queueMicrotask(() => inputEl?.focus());
    const froms = [...new Set(app.items.filter((i) => i.format && !i.busy).map((i) => i.format!.id))];
    if (froms.length) api.commonTargets(froms).then((t) => (common = t));
    else common = [];
  });

  const base: Cmd[] = [
    { id: "add", label: "Add files…", hint: "Ctrl+O", run: () => app.browseFiles() },
    { id: "folder", label: "Add folder…", run: () => app.browseFolder() },
    { id: "files", label: "Go to Files", run: () => app.go("files") },
    { id: "download", label: "Download from URL…", hint: "Download", run: () => app.go("download") },
    ...TOOLS.map((t): Cmd => ({ id: "tool-" + t.id, label: t.label, hint: t.desc, run: () => app.go(t.id) })),
    { id: "convert-all", label: "Convert all files", hint: "Ctrl+Enter", run: () => app.start() },
    { id: "clear", label: "Clear finished", run: () => app.clearFinished() },
    { id: "clear-all", label: "Clear queue", run: () => app.clearAll() },
    { id: "cancel", label: "Cancel all conversions", run: () => app.cancelAll() },
    { id: "out", label: "Choose output folder…", run: () => app.chooseOutputDir() },
    { id: "history", label: "History", run: () => app.go("history") },
    { id: "settings", label: "Open settings", hint: "Ctrl+,", run: () => app.go("settings") },
    { id: "theme", label: "Toggle dark mode", run: () => { app.settings.theme = document.documentElement.classList.contains("dark") ? "light" : "dark"; app.persist(); } },
  ];
  const cmds = $derived.by(() => {
    const dyn: Cmd[] = common.map((t) => ({
      id: "to-" + t.format.id,
      label: `Convert all to ${t.format.id.toUpperCase()}`,
      hint: t.format.name,
      run: () => app.setAllTarget(t.format.id),
    }));
    const extra: Cmd[] = app.finishedCount ? [{ id: "copy-all", label: "Copy all results", hint: "Files to clipboard", run: () => app.copyAllResults() }] : [];
    if (app.finishedCount && app.sharex) extra.push({ id: "sharex-all", label: "Upload results with ShareX", run: () => app.uploadAllResults() });
    if (app.items.some((i) => i.format && compressible(i.format.id) && !i.busy)) {
      extra.push({ id: "compress-all", label: "Compress all", hint: "Smaller files, same format", run: () => app.compressAll() });
    }
    const pre: Cmd[] = app.presets.map((p) => ({
      id: "preset-" + p.id,
      label: `Apply preset: ${p.name}`,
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
      <input bind:this={inputEl} bind:value={query} onkeydown={onkey} placeholder="Type a command…" aria-label="Command" class="w-full bg-transparent outline-none placeholder:text-muted" />
    </div>
    <div class="-mx-1 mt-1.5 max-h-[min(340px,calc(100vh-170px))] overflow-y-auto px-1" role="listbox" aria-label="Commands">
      {#each cmds as c, i (c.id)}
        <!-- svelte-ignore a11y_click_events_have_key_events -->
        <div role="option" tabindex="-1" aria-selected={i === active} onclick={() => run(c)} onmousemove={() => (active = i)} class="opt justify-between">
          <span class="truncate">{c.label}</span>
          {#if c.hint}<span class={c.hint.startsWith("Ctrl") ? "kbd" : "shrink-0 text-[11px] text-muted"}>{c.hint}</span>{/if}
        </div>
      {:else}
        <div class="py-8 text-center text-muted">No matching commands</div>
      {/each}
    </div>
  </div>
{/if}
