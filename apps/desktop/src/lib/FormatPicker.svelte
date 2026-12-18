<script lang="ts">
  import { t } from "./i18n.svelte";
  import { Bookmark, Download, LoaderCircle, Search } from "@lucide/svelte";
  import { api } from "./api";
  import FormatBadge from "./FormatBadge.svelte";
  import { app } from "./store.svelte";
  import type { Category, Preset, TargetInfo } from "./types";
  import { categoryName, fuzzy } from "./util";

  /** no row chosen = all queued files */
  const picker = $derived(app.picker ?? ({ kind: "all" } as NonNullable<typeof app.picker>));
  let targets = $state<TargetInfo[]>([]);
  let loading = $state(true);
  let query = $state("");
  let active = $state(0);
  let listEl = $state<HTMLElement>();
  let inputEl = $state<HTMLInputElement>();

  $effect(() => {
    void app.toolsVersion;
    const p = picker;
    if (!p) return;
    loading = true;
    let cancelled = false;
    const job =
      p.kind === "row"
        ? app.targetsFor(app.items.find((i) => i.id === p.itemId)?.format?.id ?? "")
        : api.commonTargets([...new Set(app.items.filter((i) => i.format && !i.busy).map((i) => i.format!.id))]);
    job.then((t) => {
      if (!cancelled) {
        targets = t;
        loading = false;
      }
    });
    return () => (cancelled = true);
  });

  /** convert presets that fit the item (row) or at least one item (all) */
  const fitting = $derived.by(() => {
    void targets;
    const p = picker;
    if (!p) return [];
    const ids =
      p.kind === "row"
        ? [app.items.find((i) => i.id === p.itemId)?.format?.id]
        : app.items.filter((i) => i.format && !i.busy).map((i) => i.format!.id);
    return app.presets.filter((pr) => pr.kind === "convert" && ids.some((id) => app.presetFits(pr, id)));
  });
  $effect(() => {
    const p = picker;
    if (!p || !app.presets.length) return;
    const ids = p.kind === "row" ? [app.items.find((i) => i.id === p.itemId)?.format?.id] : app.items.map((i) => i.format?.id);
    for (const id of new Set(ids)) if (id) app.warmTargets(id);
  });
  function usePreset(pr: Preset) {
    const p = picker;
    close();
    if (p?.kind === "row") {
      const it = app.items.find((i) => i.id === p.itemId);
      if (it) app.applyPreset(pr, it);
    } else if (p) {
      app.applyPresetToAll(pr);
    }
  }

  interface Section { title: string; entries: TargetInfo[] }
  const POPULAR = ["pdf", "png", "jpg", "webp", "mp4", "mp3", "docx", "xlsx", "csv", "json", "txt", "gif", "wav", "html", "md", "zip", "epub", "svg", "avif", "webm", "flac", "pptx", "yaml"];
  const sections = $derived.by<Section[]>(() => {
    const q = query.trim();
    if (q) {
      const scored = targets
        .map((t) => ({ t, s: fuzzy(q, t.format.id, t.format.name, ...t.format.extensions) }))
        .filter((x) => x.s >= 0)
        .sort((a, b) => Number(b.t.ready) - Number(a.t.ready) || b.s - a.s);
      return scored.length ? [{ title: t("picker.results"), entries: scored.map((x) => x.t) }] : [];
    }
    const out: Section[] = [];
    // Popular targets, preferring the source's own category (docx → pdf before png).
    const srcCat = picker?.kind === "row" ? app.items.find((i) => i.id === picker.itemId)?.format?.category : undefined;
    // recent formats only when they fit this file: same kind of file, or a direct conversion (no JPG → WAV detours)
    const recent = app.recent
      .map((r) => targets.find((t) => t.format.id === r && t.ready && (!srcCat || t.format.category === srcCat || t.hops <= 1)))
      .filter((t): t is TargetInfo => !!t);
    if (recent.length) out.push({ title: t("picker.recent"), entries: recent });
    const ready = targets.filter((t) => t.ready && !recent.includes(t));
    const rank = (t: TargetInfo) => {
      const i = POPULAR.indexOf(t.format.id);
      return (i < 0 ? 100 : i) - (t.format.category === srcCat ? 50 : 0) + (t.hops - 1) * 5;
    };
    const suggested = ready
      .filter((t) => t.format.category === srcCat || (POPULAR.includes(t.format.id) && t.hops <= 2))
      .sort((a, b) => rank(a) - rank(b))
      .slice(0, 6);
    if (suggested.length) out.push({ title: t("picker.suggested"), entries: suggested });
    const cats = new Map<string, TargetInfo[]>();
    for (const t of targets) {
      const l = cats.get(t.format.category) ?? [];
      l.push(t);
      cats.set(t.format.category, l);
    }
    for (const [cat, list] of cats) {
      out.push({ title: categoryName(cat as Category), entries: [...list.filter((t) => t.ready), ...list.filter((t) => !t.ready)] });
    }
    return out;
  });
  const flat = $derived(sections.flatMap((s) => s.entries.map((e) => ({ e, key: `${s.title}:${e.format.id}` }))));

  $effect(() => {
    void query;
    active = 0;
  });
  $effect(() => {
    if (picker) inputEl?.focus();
  });
  $effect(() => {
    void active;
    listEl?.querySelector(`[data-idx="${active}"]`)?.scrollIntoView({ block: "nearest" });
  });

  function close() {
    query = "";
    app.go("files");
  }
  function choose(t: TargetInfo) {
    if (!t.ready) {
      const tool = t.missingTools.find((m) => m.canInstall);
      if (tool) app.install(tool.key);
      return;
    }
    const p = picker;
    close();
    if (p?.kind === "row") {
      const it = app.items.find((i) => i.id === p.itemId);
      if (it) app.setTarget(it, t.format.id);
    } else if (p) {
      app.setAllTarget(t.format.id);
    }
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === "Escape") { e.preventDefault(); close(); }
    else if (e.key === "ArrowDown") { e.preventDefault(); active = Math.min(flat.length - 1, active + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); active = Math.max(0, active - 1); }
    else if (e.key === "Enter") { e.preventDefault(); const f = flat[active]; if (f) choose(f.e); }
  }
</script>

{#if picker}
  <div class="flex min-h-0 flex-1 flex-col px-4 pb-3">
    <div class="search">
      <Search size={14} class="shrink-0 text-muted" />
      <input
        bind:this={inputEl}
        bind:value={query}
        onkeydown={onkey}
        placeholder={picker.kind === "all" ? t("files.convert_all_to") : t("picker.search")}
        class="w-full bg-transparent outline-none placeholder:text-muted"
        aria-label={t("picker.search_aria")}
      />
    </div>
    {#if fitting.length && !query}
      <div class="mt-2 flex flex-wrap items-center gap-1.5">
        <span class="sect !m-0 !p-0"><Bookmark size={11} class="mr-1 inline" />{t("picker.presets")}</span>
        {#each fitting as pr (pr.id)}
          <button onclick={() => usePreset(pr)} class="chip" title={app.describePreset(pr)}>{pr.name}</button>
        {/each}
      </div>
    {/if}
    <div bind:this={listEl} class="-mx-1 mt-1 min-h-0 flex-1 overflow-y-auto px-1" role="listbox" aria-label={t("picker.aria")}>
      {#if loading}
        <div class="flex items-center justify-center gap-2 py-10 text-muted"><LoaderCircle size={14} class="animate-spin" />{t("common.loading")}</div>
      {:else if !flat.length}
        <div class="py-10 text-center text-muted">{query ? t("picker.no_results") : t("picker.none")}</div>
      {:else}
        {#each sections as s (s.title)}
          <div class="sect" role="presentation">{s.title}</div>
          {#each s.entries as tg (tg.format.id)}
            {@const idx = flat.findIndex((f) => f.e === tg && f.key === `${s.title}:${tg.format.id}`)}
            {@const tool = tg.missingTools[0]}
            <div
              data-idx={idx}
              role="option"
              tabindex="-1"
              aria-selected={idx === active}
              aria-label={tg.format.name + (tg.ready ? '' : ` (${t('picker.needs', { tool: tool?.name ?? '…' })})`)}
              onclick={() => choose(tg)}
              onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); choose(tg); } }}
              onmousemove={() => (active = idx)}
              class="opt {tg.ready ? '' : 'opacity-50'}"
            >
              <span class="w-12 shrink-0"><FormatBadge id={tg.format.id} category={tg.format.category} /></span>
              <span class="flex-1 truncate">{tg.format.name}</span>
              {#if tg.ready}
                {#if tg.hops > 1}<span class="text-[11px] text-muted" title={tg.route}>{t("picker.steps", { count: tg.hops })}</span>{/if}
              {:else if tool}
                <span class="truncate text-[11px] text-muted">{t("picker.needs", { tool: tool.name })}</span>
                {#if tool.canInstall}
                  <button
                    onclick={(e) => { e.stopPropagation(); app.install(tool.key); }}
                    class="btn-primary !h-6 !gap-1 !rounded-md !px-2 !text-[11px]"
                  >
                    {#if app.installing.includes(tool.key)}<LoaderCircle size={11} class="animate-spin" />{t("picker.installing")}{:else}<Download size={11} />{t("picker.install")}{/if}
                  </button>
                {/if}
              {/if}
            </div>
          {/each}
        {/each}
      {/if}
    </div>
  </div>
{/if}
