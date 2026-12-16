<script lang="ts">
  import { Download, LoaderCircle, Search } from "@lucide/svelte";
  import { api } from "./api";
  import FormatBadge from "./FormatBadge.svelte";
  import { app } from "./store.svelte";
  import type { TargetInfo } from "./types";
  import { categoryLabel, fuzzy } from "./util";

  const picker = $derived(app.picker);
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

  interface Section { title: string; entries: TargetInfo[] }
  const POPULAR = ["pdf", "png", "jpg", "webp", "mp4", "mp3", "docx", "xlsx", "csv", "json", "txt", "gif", "wav", "html", "md", "zip", "epub", "svg", "avif", "webm", "flac", "pptx", "yaml"];
  const sections = $derived.by<Section[]>(() => {
    const q = query.trim();
    if (q) {
      const scored = targets
        .map((t) => ({ t, s: fuzzy(q, t.format.id, t.format.name, ...t.format.extensions) }))
        .filter((x) => x.s >= 0)
        .sort((a, b) => Number(b.t.ready) - Number(a.t.ready) || b.s - a.s);
      return scored.length ? [{ title: "Results", entries: scored.map((x) => x.t) }] : [];
    }
    const out: Section[] = [];
    const recent = app.recent.map((r) => targets.find((t) => t.format.id === r && t.ready)).filter((t): t is TargetInfo => !!t);
    if (recent.length) out.push({ title: "Recent", entries: recent });
    // Popular targets, preferring the source's own category (docx → pdf before png).
    const srcCat = picker?.kind === "row" ? app.items.find((i) => i.id === picker.itemId)?.format?.category : undefined;
    const ready = targets.filter((t) => t.ready && !recent.includes(t));
    const rank = (t: TargetInfo) => {
      const i = POPULAR.indexOf(t.format.id);
      return (i < 0 ? 100 : i) - (t.format.category === srcCat ? 50 : 0) + (t.hops - 1) * 5;
    };
    const suggested = ready
      .filter((t) => POPULAR.includes(t.format.id) || t.format.category === srcCat)
      .sort((a, b) => rank(a) - rank(b))
      .slice(0, 6);
    if (suggested.length) out.push({ title: "Suggested", entries: suggested });
    const cats = new Map<string, TargetInfo[]>();
    for (const t of targets) {
      const l = cats.get(t.format.category) ?? [];
      l.push(t);
      cats.set(t.format.category, l);
    }
    for (const [cat, list] of cats) {
      out.push({ title: categoryLabel[cat as keyof typeof categoryLabel], entries: [...list.filter((t) => t.ready), ...list.filter((t) => !t.ready)] });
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
    app.picker = null;
    query = "";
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
  <div class="flex flex-col px-3 pb-3">
    <div class="search">
      <Search size={14} class="shrink-0 text-muted" />
      <input
        bind:this={inputEl}
        bind:value={query}
        onkeydown={onkey}
        placeholder={picker.kind === "all" ? "Convert all to…" : "Search formats…"}
        class="w-full bg-transparent outline-none placeholder:text-muted"
        aria-label="Search formats"
      />
    </div>
    <div bind:this={listEl} class="-mx-1 mt-1 h-[340px] overflow-y-auto px-1" role="listbox" aria-label="Target formats">
      {#if loading}
        <div class="flex items-center justify-center gap-2 py-10 text-muted"><LoaderCircle size={14} class="animate-spin" />Loading…</div>
      {:else if !flat.length}
        <div class="py-10 text-center text-muted">{query ? "No matching formats" : "No conversions available"}</div>
      {:else}
        {#each sections as s (s.title)}
          <div class="sect" role="presentation">{s.title}</div>
          {#each s.entries as t (t.format.id)}
            {@const idx = flat.findIndex((f) => f.e === t && f.key === `${s.title}:${t.format.id}`)}
            {@const tool = t.missingTools[0]}
            <div
              data-idx={idx}
              role="option"
              tabindex="-1"
              aria-selected={idx === active}
              aria-label="{t.format.name}{t.ready ? '' : ` (needs ${tool?.name ?? 'a tool'})`}"
              onclick={() => choose(t)}
              onkeydown={(e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); choose(t); } }}
              onmousemove={() => (active = idx)}
              class="opt {t.ready ? '' : 'opacity-50'}"
            >
              <span class="w-12 shrink-0"><FormatBadge id={t.format.id} category={t.format.category} /></span>
              <span class="flex-1 truncate">{t.format.name}</span>
              {#if t.ready}
                {#if t.hops > 1}<span class="text-[11px] text-muted" title={t.route}>{t.hops} steps</span>{/if}
              {:else if tool}
                <span class="truncate text-[11px] text-muted">needs {tool.name}</span>
                {#if tool.canInstall}
                  <button
                    onclick={(e) => { e.stopPropagation(); app.install(tool.key); }}
                    class="btn-primary !h-6 !gap-1 !rounded-md !px-2 !text-[11px]"
                  >
                    {#if app.installing.includes(tool.key)}<LoaderCircle size={11} class="animate-spin" />Installing{:else}<Download size={11} />Install{/if}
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
