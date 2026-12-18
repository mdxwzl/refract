<script lang="ts">
  import Select from "./Select.svelte";
  import { t } from "./i18n.svelte";
  import { friendlyError } from "./errors";
  import { optLabel, optHelp, optChoice } from "./tOr";
  import { ChevronRight, Download, LoaderCircle, FoldVertical } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import MediaPreview from "./MediaPreview.svelte";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import PresetSave from "./PresetSave.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import type { CompressPlan, OptionSpec } from "./types";
  import { formatBytes } from "./util";

  const item = $derived(app.items.find((i) => i.id === app.compressFor));
  const fid = $derived(item?.format?.id ?? "");
  const isGif = $derived(fid === "gif");
  const sizeable = $derived(["gif", "jpg", "png", "webp", "avif", "pdf"].includes(fid));

  let level = $state(app.settings.compressLevel ?? 50);
  /** explicit overrides of the advanced controls; everything else follows the slider */
  let opts = $state<Record<string, string>>({});
  let loadedFor = "";
  let plan = $state<CompressPlan | null>(null);
  let est = $state<number | null>(null);
  let estimating = $state(false);
  let estError = $state("");

  $effect(() => {
    if (fid && fid !== loadedFor) {
      loadedFor = fid;
      opts = { ...(app.settings.compressOpts?.[fid] ?? app.settings.compressSaved?.[fid] ?? {}) };
      plan = null;
      est = null;
    }
  });

  const open = $derived(app.settings.compressAdvOpen ?? false);
  const loss = $derived(level < 20 ? t("compress.loss.barely") : level < 50 ? t("compress.loss.slight") : level < 80 ? t("compress.loss.noticeable") : t("compress.loss.strong"));
  const gifsicle = $derived(app.status?.tools.find((t) => t.key === "gifsicle"));
  const gifsicleMissing = $derived(isGif && !!app.status && !gifsicle?.path);
  const saved = $derived(est !== null && item && item.size > 0 ? Math.round((1 - est / item.size) * 100) : null);
  const sizeMode = $derived(sizeable && (opts.mode ?? plan?.values.mode) === "size");
  const targetMb = $derived(opts["target-size"] ?? "");
  const TARGETS = $derived(fid === "pdf" ? [2, 5, 10, 25] : [8, 10, 25, 50]);
  const targetChips = $derived(sizeable && item ? TARGETS.filter((mb) => mb * 1_000_000 < item.size) : []);
  function toggleTarget(mb: number) {
    if (sizeMode && Number(targetMb) === mb) {
      const { mode: _m, "target-size": _t, ...rest } = opts;
      opts = rest;
    } else {
      opts = { ...opts, mode: "size", "target-size": String(mb) };
    }
  }
  const customActive = $derived(sizeMode && !TARGETS.includes(Number(targetMb)));
  function toggleCustom() {
    if (customActive) {
      const { mode: _m, "target-size": _t, ...rest } = opts;
      opts = rest;
    } else {
      opts = { ...opts, mode: "size", "target-size": "" };
      if (!open) toggleOpen();
    }
  }
  const overriddenCount = $derived(Object.keys(opts).length);

  $effect(() => {
    if (!app.status) app.refreshStatus();
  });

  // Controls and the description follow the level and the overrides (instant, no encoding).
  $effect(() => {
    if (!fid || loadedFor !== fid) return;
    const l = level;
    const o = $state.snapshot(opts);
    let stale = false;
    api.compressPlan(fid, l, o).then((p) => {
      if (!stale) plan = p;
    });
    return () => (stale = true);
  });

  // Debounced real estimate; the previous value stays visible while the next one is computed.
  $effect(() => {
    if (!item || !fid || loadedFor !== fid) return;
    const path = item.path;
    const l = level;
    const o = $state.snapshot(opts);
    estimating = true;
    estError = "";
    let stale = false;
    const timer = setTimeout(() => {
      api
        .compressEstimate(path, fid, l, o)
        .then((r) => {
          if (stale) return;
          est = r.bytes;
          estimating = false;
        })
        .catch((e) => {
          if (stale) return;
          estError = String(e);
          estimating = false;
        });
    }, 300);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  function val(s: OptionSpec): string {
    return opts[s.key] ?? plan?.values[s.key] ?? "";
  }
  function setOpt(key: string, v: string | number | boolean) {
    opts = { ...opts, [key]: String(v) };
  }
  function reset(key: string) {
    const { [key]: _, ...rest } = opts;
    opts = rest;
  }
  function visible(s: OptionSpec): boolean {
    const v = (k: string) => opts[k] ?? plan?.values[k];
    switch (s.key) {
      case "oxipng-level": return v("mode") === "lossless";
      case "colors": return fid === "png" ? v("mode") === "lossy" : v("mode") !== "size";
      case "dither": return fid === "png" ? v("mode") === "lossy" : true;
      case "crf": return v("mode") !== "size";
      case "target-size": return v("mode") === "size";
      case "preset": case "dpi": return !(sizeable && v("mode") === "size");
      case "quality": case "lossy": case "scale": case "keep-every": case "lossless": return !(sizeable && v("mode") === "size");
      default: return true;
    }
  }
  const shown = $derived((plan?.specs ?? []).filter(visible));
  function toggleOpen() {
    app.settings.compressAdvOpen = !open;
    app.persist();
  }
  function saveDefault() {
    app.settings.compressSaved = { ...(app.settings.compressSaved ?? {}), [fid]: { ...opts } };
    app.persist();
    app.toast("success", t("compress.saved_default"));
  }

  function savePreset(name: string) {
    app.addPreset({ name, kind: "compress", formatId: fid, level, opts: $state.snapshot(opts) });
  }
  function run() {
    if (!item) return;
    const o = $state.snapshot(opts);
    app.settings.compressOpts = { ...(app.settings.compressOpts ?? {}), [fid]: o };
    app.startCompress([item], level, o);
  }
  const previewable = $derived(["gif", "jpg", "png", "webp", "avif", "mp4", "webm", "mkv", "mov", "m4v"].includes(fid));
  const resultSide = $derived(item && item.compressing && item.status === "done" && item.outputs[0] ? { path: item.outputs[0], bytes: item.outBytes } : null);
  /** Only drops the result from this view; the compressed file stays on disk. */
  function backToOriginal() {
    if (!item) return;
    item.status = "idle";
    item.outputs = [];
    item.outBytes = null;
    item.compressing = false;
  }
  const alternatives: Record<string, [string, string][]> = {
    gif: [["mp4", "MP4"], ["webm", "WebM"]],
    wav: [["mp3", "MP3"], ["opus", "Opus"]],
    flac: [["mp3", "MP3"], ["opus", "Opus"]],
  };
  function convertInstead(to: string) {
    if (!item) return;
    app.setTarget(item, to);
    app.compressFor = null;
    app.go("files");
    app.toast("info", t("compress.target_set", { format: to.toUpperCase() }));
  }
  const pctOf = (s: OptionSpec) => {
    const k = s.kind as { min: number; max: number };
    return ((Number(val(s)) - k.min) / (k.max - k.min)) * 100;
  };
</script>

{#snippet dot(s: OptionSpec)}
  {#if s.key in opts}
    <span class="ml-1.5 inline-flex items-center gap-1 text-[10.5px] text-accent">
      <i class="inline-block size-1.5 rounded-full bg-accent"></i>
      <button onclick={() => reset(s.key)} class="underline-offset-2 hover:underline" aria-label={t("compress.reset_aria", { name: optLabel(s.key, s.label) })}>{t("common.reset")}</button>
    </span>
  {/if}
{/snippet}

{#if !item}
  <ToolLayout><FilePick tool="compress" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      <div class="min-w-0 flex-1 truncate text-right text-[12px] tabular-nums text-muted" title={t("compress.saved_as", { name: item.name.replace(/(\.[^.]+)?$/, `-compressed.${plan?.outputFormat ?? fid}`) })}>
        {#if estimating}<LoaderCircle size={12} class="mr-1 inline animate-spin" />{/if}
        {#if est !== null}{formatBytes(item.size)} → <b class="font-semibold text-fg">{formatBytes(est)}</b>{#if saved !== null}<span class="ml-1.5 {saved > 0 ? 'text-ok' : 'text-danger'}">{saved > 0 ? `-${saved}` : `+${-saved}`}%</span>{/if}{/if}
      </div>
      {#if item.busy}
        <button onclick={() => app.cancel(item)} class="chip shrink-0">{t("common.cancel")}</button>
      {/if}
      <button onclick={run} disabled={item.busy} class="btn-primary shrink-0">
        {#if item.busy}<LoaderCircle size={14} class="animate-spin" />{Math.round(item.progress * 100)}%{:else}<FoldVertical size={14} />{t("compress.run")}{/if}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[640px] space-y-2.5">
    {#if previewable}
      <MediaPreview original={{ path: item.path, bytes: item.size }} result={resultSide} onrevert={backToOriginal} compare />
    {/if}
    <div class="card px-3 py-3">
      <div class="flex items-baseline justify-between">
        <span class="text-[12px] font-medium">{t("compress.title")}</span>
        <span class="badge-val">{level}</span>
      </div>
      <input type="range" min="0" max="100" step="1" bind:value={level} disabled={sizeMode} class="slider mt-2.5 {sizeMode ? 'opacity-40' : ''}" style="--pct:{level}%; --safe:100%" aria-label={t("compress.title")} />
      <div class="mt-1 flex justify-between text-[10px] text-muted/70"><span>{t("compress.light")}</span><span>{t("compress.strong")}</span></div>
      {#if sizeMode}
        <div class="mt-2 text-[12px]"><span class="font-medium">{t("compress.target_under", { mb: targetMb || "?" })}</span></div>
      {:else}
        <div class="mt-2 text-[12px]">{t("compress.quality_loss", { level: loss })}</div>
      {/if}
      {#if targetChips.length}
        <div class="mt-2 flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
          <span>{t("compress.fit_under")}</span>
          {#each targetChips as mb (mb)}
            <button onclick={() => toggleTarget(mb)} aria-pressed={sizeMode && Number(targetMb) === mb} class="chip !h-6 !px-2 !text-[11px] {sizeMode && Number(targetMb) === mb ? 'is-set' : ''}">{mb} MB</button>
          {/each}
          <button onclick={toggleCustom} aria-pressed={customActive} class="chip !h-6 !px-2 !text-[11px] {customActive ? 'is-set' : ''}">{t("compress.custom")}</button>
        </div>
      {/if}
      <div class="mt-0.5 min-h-[16px] text-[11px] text-muted">{plan?.detail ?? ""}</div>
    </div>

    <div class="card flex items-center gap-3 px-3 py-3">
      <div class="min-w-0 flex-1">
        <div class="text-[11px] text-muted">{t("compress.original")}</div>
        <div class="text-[14px] font-medium tabular-nums">{formatBytes(item.size)}</div>
      </div>
      <ChevronRight size={14} class="shrink-0 text-muted" />
      <div class="min-w-0 flex-1">
        <div class="text-[11px] text-muted">{t("compress.estimated")}</div>
        <div class="flex h-[21px] items-center gap-1.5 text-[14px] font-medium tabular-nums">
          {#if est !== null}{formatBytes(est)}{:else if !estimating}-{/if}
          {#if estimating}<LoaderCircle size={12} class="animate-spin text-muted" />{/if}
        </div>
      </div>
      <span class="badge-val min-w-[44px] text-center {saved !== null && saved <= 0 ? 'is-risky' : ''}">{saved !== null ? (saved > 0 ? `-${saved}` : `+${-saved}`) + "%" : " "}</span>
    </div>
    {#if estError}<p class="px-1 text-[11px] text-danger">{friendlyError(estError)}</p>{/if}

    {#if gifsicleMissing}
      <div class="warn flex items-center gap-2">
        <span class="min-w-0 flex-1 text-[11.5px]">{t("compress.gifsicle_hint")}</span>
        {#if gifsicle?.canInstall}
          <button onclick={() => app.install("gifsicle")} disabled={app.installing.includes("gifsicle")} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
            {#if app.installing.includes("gifsicle")}<LoaderCircle size={11} class="animate-spin" />{t("picker.installing")}{:else}<Download size={11} />{t("picker.install")}{/if}
          </button>
        {/if}
      </div>
    {/if}

    {#if alternatives[fid]}
      <div class="flex flex-wrap items-center gap-1.5 px-1 text-[11px] text-muted">
        <span>{isGif ? t("compress.alt_gif") : t("compress.alt_audio")}</span>
        {#each alternatives[fid] as [to, label] (to)}
          <button onclick={() => convertInstead(to)} class="chip">{label}</button>
        {/each}
      </div>
    {/if}

    <div class="card px-3">
      <div class="flex items-center justify-between">
        <button onclick={toggleOpen} class="flex items-center gap-1 py-2.5 text-[12px] font-medium text-muted hover:text-fg" aria-expanded={open}>
          <ChevronRight size={13} class="transition-transform {open ? 'rotate-90' : ''}" /> {t("options.advanced")}
          {#if overriddenCount}<span class="badge-val ml-1">{overriddenCount}</span>{/if}
        </button>
        {#if open}
          <div class="flex gap-2.5 text-[11px] text-muted">
            <button onclick={saveDefault} class="hover:text-fg hover:underline">{t("compress.save_default")}</button>
            <button onclick={() => (opts = {})} disabled={!overriddenCount} class="hover:text-fg hover:underline disabled:opacity-40">{t("common.reset_all")}</button>
          </div>
        {/if}
      </div>
      {#if open}
        <div class="grid grid-cols-2 gap-x-3 gap-y-2.5 border-t border-line py-3">
          {#if !plan}
            <div class="col-span-2 flex h-16 items-center justify-center text-muted"><LoaderCircle size={14} class="animate-spin" /></div>
          {/if}
          {#each shown as s (s.key)}
            {#if s.kind.type === "int" || s.kind.type === "float"}
              <div class="col-span-2">
                <div class="mb-1 flex items-center justify-between">
                  <label for={"c-" + s.key} class="text-[12px] font-medium">{optLabel(s.key, s.label)}{@render dot(s)}</label>
                  <span class="badge-val tabular-nums">{val(s) === "0" && /^0 = /.test(s.help ?? "") ? t("common.auto") : val(s)}</span>
                </div>
                <input
                  id={"c-" + s.key}
                  type="range"
                  min={s.kind.min}
                  max={s.kind.max}
                  step={s.kind.type === "float" ? 0.1 : 1}
                  value={val(s)}
                  oninput={(e) => setOpt(s.key, e.currentTarget.value)}
                  class="slider"
                  style="--pct:{pctOf(s)}%; --safe:100%"
                />
                {#if s.help}<p class="mt-0.5 text-[10.5px] text-muted">{optHelp(s.key, s.help)}</p>{/if}
              </div>
            {:else if s.kind.type === "bool"}
              <div class="flex items-center justify-between gap-2 self-end pb-1">
                <span class="text-[12px] font-medium">{optLabel(s.key, s.label)}{@render dot(s)}</span>
                <button role="switch" aria-checked={val(s) === "true"} aria-label={optLabel(s.key, s.label)} onclick={() => setOpt(s.key, val(s) !== "true")} class="switch shrink-0"><span></span></button>
              </div>
            {:else if s.kind.type === "choice"}
              <div class="min-w-0">
                <label for={"c-" + s.key} class="mb-1 block text-[12px] font-medium">{optLabel(s.key, s.label)}{@render dot(s)}</label>
                <Select id={"c-" + s.key} value={val(s)} onchange={(v) => setOpt(s.key, v)} options={s.kind.values.map(([v, label]) => ({ value: v, label: optChoice(s.key, v, label) }))} />
              </div>
            {:else}
              <div class="min-w-0">
                <label for={"c-" + s.key} class="mb-1 block text-[12px] font-medium">{optLabel(s.key, s.label)}{@render dot(s)}</label>
                <input id={"c-" + s.key} class="field" placeholder={s.kind.placeholder} value={opts[s.key] ?? ""} oninput={(e) => (e.currentTarget.value ? setOpt(s.key, e.currentTarget.value) : reset(s.key))} />
              </div>
            {/if}
          {/each}
        </div>
      {/if}
    </div>

    <PresetSave suggest="{fid.toUpperCase()} compress {level}" onsave={savePreset} />
    <p class="px-1 text-[11px] text-muted">{t("compress.saved_as", { name: item.name.replace(/(\.[^.]+)?$/, `-compressed.${plan?.outputFormat ?? fid}`) })}</p>
    </div>
  </ToolLayout>
{/if}
