<script lang="ts">
  import { ChevronRight, Download, LoaderCircle, Minimize2 } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import type { GifOverrides, GifSettings } from "./types";
  import { formatBytes } from "./util";

  const item = $derived(app.items.find((i) => i.id === app.compressFor));
  const fid = $derived(item?.format?.id ?? "");
  const isGif = $derived(fid === "gif");

  let level = $state(app.settings.compressLevel ?? 50);
  let gif = $state<GifOverrides>({});
  let showAdv = $state(false);
  let detail = $state("");
  let eff = $state<GifSettings | null>(null);
  let est = $state<number | null>(null);
  let estimating = $state(false);
  let estError = $state("");

  const loss = $derived(level < 20 ? "Barely visible" : level < 50 ? "Slight" : level < 80 ? "Noticeable" : "Strong");
  const gifsicleMissing = $derived(isGif && !!app.status && !app.status.tools.find((t) => t.key === "gifsicle")?.path);
  const gifsicleTool = $derived(app.status?.tools.find((t) => t.key === "gifsicle"));
  const saved = $derived(est !== null && item && item.size > 0 ? Math.round((1 - est / item.size) * 100) : null);

  // Reset the advanced overrides when the slider moves: the slider sets everything.
  function onSlide() {
    gif = {};
  }

  $effect(() => {
    if (!app.status) app.refreshStatus();
  });

  // Instant description of what the level does.
  $effect(() => {
    if (!fid) return;
    const l = level;
    const g = $state.snapshot(gif);
    api.compressPlan(fid, l, g).then((p) => {
      detail = p.detail;
      eff = p.gif;
    });
  });

  // Debounced real estimate.
  $effect(() => {
    if (!item || !fid) return;
    const path = item.path;
    const l = level;
    const g = $state.snapshot(gif);
    estimating = true;
    estError = "";
    let stale = false;
    const t = setTimeout(() => {
      api
        .compressEstimate(path, fid, l, g)
        .then((r) => {
          if (stale) return;
          est = r.bytes;
          estimating = false;
        })
        .catch((e) => {
          if (stale) return;
          est = null;
          estError = String(e);
          estimating = false;
        });
    }, 300);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  function run() {
    if (!item) return;
    app.startCompress([item], level, isGif ? $state.snapshot(gif) : undefined);
    app.compressFor = null;
  }
  const colorOpts = [256, 128, 64, 32];
  const dropOpts: [number, string][] = [[1, "None"], [2, "Every 2nd"], [3, "Every 3rd"]];
  const scaleOpts = [100, 75, 50];
</script>

{#if item}
  <div class="min-h-0 flex-1 space-y-2.5 overflow-y-auto px-3 pb-3">
    <div class="card px-3 py-3">
      <div class="flex items-baseline justify-between">
        <span class="text-[12px] font-medium">Compression</span>
        <span class="badge-val">{level}</span>
      </div>
      <input
        type="range"
        min="0"
        max="100"
        step="1"
        bind:value={level}
        oninput={onSlide}
        class="slider mt-2.5"
        style="--pct:{level}%; --safe:100%"
        aria-label="Compression"
      />
      <div class="mt-1 flex justify-between text-[10px] text-muted/70"><span>Light</span><span>Strong</span></div>
      <div class="mt-2 text-[12px]"><span class="font-medium">{loss}</span> quality loss</div>
      <div class="mt-0.5 text-[11px] text-muted">{detail}</div>
    </div>

    <div class="card flex items-center gap-3 px-3 py-3">
      <div class="min-w-0 flex-1">
        <div class="text-[11px] text-muted">Original</div>
        <div class="text-[14px] font-medium tabular-nums">{formatBytes(item.size)}</div>
      </div>
      <ChevronRight size={14} class="shrink-0 text-muted" />
      <div class="min-w-0 flex-1">
        <div class="text-[11px] text-muted">Estimated</div>
        <div class="flex items-center gap-1.5 text-[14px] font-medium tabular-nums">
          {#if est !== null}{formatBytes(est)}{:else if estimating}<LoaderCircle size={13} class="animate-spin text-muted" />{:else}-{/if}
          {#if estimating && est !== null}<LoaderCircle size={11} class="animate-spin text-muted" />{/if}
        </div>
      </div>
      {#if saved !== null}
        <span class="badge-val {saved <= 0 ? 'is-risky' : ''}">{saved > 0 ? `-${saved}` : `+${-saved}`}%</span>
      {/if}
    </div>
    {#if estError}<p class="px-1 text-[11px] text-danger">{estError}</p>{/if}

    {#if isGif}
      {#if gifsicleMissing}
        <div class="warn flex items-center gap-2">
          <span class="min-w-0 flex-1 text-[11.5px]">Install gifsicle for better GIF compression.</span>
          {#if gifsicleTool?.canInstall}
            <button onclick={() => app.install("gifsicle")} disabled={app.installing.includes("gifsicle")} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
              {#if app.installing.includes("gifsicle")}<LoaderCircle size={11} class="animate-spin" />Installing…{:else}<Download size={11} />Install{/if}
            </button>
          {/if}
        </div>
      {/if}
      <div class="card px-3">
        <button onclick={() => (showAdv = !showAdv)} class="flex w-full items-center gap-1 py-2.5 text-[12px] font-medium text-muted hover:text-fg" aria-expanded={showAdv}>
          <ChevronRight size={13} class="transition-transform {showAdv ? 'rotate-90' : ''}" /> Advanced
        </button>
        {#if showAdv && eff}
          <div class="divide-y divide-line border-t border-line">
            <div class="py-2.5">
              <div class="mb-1.5 flex items-center justify-between"><label for="gif-lossy" class="text-[12px] font-medium">Lossy</label><span class="badge-val">{eff.lossy}</span></div>
              <input id="gif-lossy" type="range" min="0" max="200" step="5" value={eff.lossy} oninput={(e) => (gif = { ...gif, lossy: +e.currentTarget.value })} class="slider" style="--pct:{(eff.lossy / 200) * 100}%; --safe:100%" />
              <p class="mt-1 text-[11px] text-muted">Lossy LZW compression. Needs gifsicle.</p>
            </div>
            <div class="flex items-center justify-between py-2.5">
              <label for="gif-colors" class="text-[12px] font-medium">Colors</label>
              <select id="gif-colors" class="field !w-28" value={eff.colors} onchange={(e) => (gif = { ...gif, colors: +e.currentTarget.value })}>
                {#each colorOpts as c (c)}<option value={c}>{c}</option>{/each}
              </select>
            </div>
            <div class="flex items-center justify-between py-2.5">
              <label for="gif-drop" class="text-[12px] font-medium">Drop frames</label>
              <select id="gif-drop" class="field !w-28" value={eff.keepEvery} onchange={(e) => (gif = { ...gif, keepEvery: +e.currentTarget.value })}>
                {#each dropOpts as [v, l] (v)}<option value={v}>{l}</option>{/each}
              </select>
            </div>
            <div class="flex items-center justify-between py-2.5">
              <label for="gif-scale" class="text-[12px] font-medium">Scale</label>
              <select id="gif-scale" class="field !w-28" value={eff.scale} onchange={(e) => (gif = { ...gif, scale: +e.currentTarget.value })}>
                {#each scaleOpts as s (s)}<option value={s}>{s}%</option>{/each}
              </select>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    <button onclick={run} class="btn-primary w-full justify-center"><Minimize2 size={14} />Compress</button>
    <p class="px-1 text-[11px] text-muted">Saved next to the original as {item.name.replace(/(\.[^.]+)?$/, "-compressed$1")}.</p>
  </div>
{/if}
