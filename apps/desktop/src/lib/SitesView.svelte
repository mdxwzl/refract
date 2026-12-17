<script lang="ts">
  import { locale, t } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { Check, LoaderCircle, Search, X } from "@lucide/svelte";
  import { api } from "./api";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import type { Site, UrlCheck } from "./types";

  const ROW = 32;
  let VIEW = $state(300);

  let sites = $state.raw<Site[]>([]);
  let loading = $state(true);
  let error = $state("");
  let query = $state("");
  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let inputEl = $state<HTMLInputElement>();

  onMount(() => {
    inputEl?.focus();
    api
      .supportedSites()
      .then((s) => (sites = s))
      .catch((e) => (error = String(e)))
      .finally(() => (loading = false));
  });

  const q = $derived(query.trim());
  const isUrl = $derived(/^https?:\/\/\S+/i.test(q));
  const squash = (s: string) => s.toLowerCase().replace(/[^a-z0-9]/g, "");
  // pre-lowered haystacks so a keystroke is one pass over ~1300 strings
  const hay = $derived(sites.map((s) => `${s.name.toLowerCase()}|${s.id.toLowerCase()}|${squash(s.name)}`));
  const shown = $derived.by(() => {
    if (!q || isUrl) return sites;
    const lo = q.toLowerCase();
    const sq = squash(q);
    return sites.filter((_, i) => hay[i].includes(lo) || (sq && hay[i].endsWith("|" + sq)) || (sq && hay[i].includes(sq)));
  });
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW) - 4));
  const last = $derived(Math.min(shown.length, Math.ceil((scrollTop + VIEW) / ROW) + 4));
  const slice = $derived(shown.slice(first, last));

  // new search: back to the top
  $effect(() => {
    void q;
    if (scroller) scroller.scrollTop = 0;
    scrollTop = 0;
  });

  let check = $state<UrlCheck | null>(null);
  let checking = $state(false);
  let checkError = $state("");
  $effect(() => {
    const u = q;
    check = null;
    checkError = "";
    if (!isUrl) {
      checking = false;
      return;
    }
    checking = true;
    let stale = false;
    const timer = setTimeout(() => {
      api
        .checkSiteUrl(u)
        .then((r) => {
          if (!stale) check = r;
        })
        .catch((e) => {
          if (!stale) checkError = String(e);
        })
        .finally(() => {
          if (!stale) checking = false;
        });
    }, 350);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });
  const siteName = (id: string | null) => (id ? (sites.find((s) => s.id === id)?.name ?? id) : null);
</script>

<ToolLayout scroll={false}>
<div class="mx-auto flex min-h-0 w-full max-w-[640px] flex-1 flex-col">
  <div class="search shrink-0">
    <Search size={14} class="shrink-0 text-muted" />
    <input
      bind:this={inputEl}
      bind:value={query}
      placeholder={t("sites.search")}
      aria-label={t("sites.search_aria")}
      spellcheck="false"
      class="w-full bg-transparent outline-none placeholder:text-muted"
    />
    {#if query}<button class="ico-btn !size-5" onclick={() => { query = ""; inputEl?.focus(); }} title={t("common.clear")} aria-label={t("common.clear")}><X size={12} /></button>{/if}
  </div>

  {#if isUrl}
    <div class="mt-2 flex min-h-5 items-center gap-1.5 px-1 text-[12px]">
      {#if checking}
        <LoaderCircle size={12} class="animate-spin text-muted" /><span class="text-muted">{t("sites.checking")}</span>
      {:else if checkError}
        <span class="text-danger/80">{checkError}</span>
      {:else if check}
        {#if check.supported}
          <Check size={13} class="text-ok" /><span class="text-ok">{t("sites.supported")}{siteName(check.site) ? ` (${siteName(check.site)})` : ""}</span>
        {:else}
          <X size={13} class="text-danger" /><span class="text-danger">{t("sites.not_supported")}</span>
        {/if}
      {/if}
    </div>
  {:else}
    <div class="mt-2 px-1 text-[11.5px] text-muted">{#if loading}{t("common.loading")}{:else}{t("sites.count", { shown: shown.length.toLocaleString(locale.value), total: sites.length.toLocaleString(locale.value) })}{/if}</div>
  {/if}

  <div
    bind:this={scroller}
    onscroll={(e) => (scrollTop = e.currentTarget.scrollTop)}
    bind:clientHeight={VIEW}
    class="card mt-1.5 min-h-0 flex-1 overflow-y-auto"
  >
    {#if loading}
      <div class="flex items-center justify-center gap-2 py-10 text-muted"><LoaderCircle size={13} class="animate-spin" />{t("sites.loading")}</div>
    {:else if error}
      <div class="px-3 py-6 text-center text-[12px] text-danger/80">{error}</div>
    {:else if !shown.length}
      <div class="py-10 text-center text-muted">{t("common.no_matches")}</div>
    {:else}
      <div style="height:{shown.length * ROW}px;position:relative">
        <div style="position:absolute;top:{first * ROW}px;left:0;right:0">
          {#each slice as s (s.id)}
            <div class="flex items-center gap-2 px-3" style="height:{ROW}px">
              <span class="min-w-0 truncate text-[12.5px]" title={s.name}>{s.name}</span>
              {#if s.id.toLowerCase() !== s.name.toLowerCase()}<span class="shrink-0 truncate text-[11px] text-muted">{s.id}</span>{/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>
</ToolLayout>
