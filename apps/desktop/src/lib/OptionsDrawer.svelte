<script lang="ts">
  import Select from "./Select.svelte";
  import { t } from "./i18n.svelte";
  import { ChevronRight } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import PresetSave from "./PresetSave.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import type { OptionSpec } from "./types";
  import { optLabel, optHelp, optChoice } from "./tOr";
  import { friendlyError } from "./errors";
  let engines = $state<{ id: string; name: string }[]>([]);

  const item = $derived(app.items.find((i) => i.id === app.optionsFor));
  let specs = $state<OptionSpec[]>([]);
  let showAdvanced = $state(false);

  $effect(() => {
    const it = item;
    specs = [];
    engines = [];
    if (!it?.format || !it.to) return;
    let stale = false;
    api
      .routeOptions(it.format.id, it.to)
      .then((r) => {
        if (stale) return;
        specs = r.options;
        engines = r.engines;
      })
      .catch((e) => {
        if (!stale) app.toast("error", friendlyError(e));
      });
    return () => (stale = true);
  });

  const basic = $derived(specs.filter((s) => !s.advanced));
  const advanced = $derived(specs.filter((s) => s.advanced));
  const hasQuality = $derived(specs.some((s) => s.key === "quality"));
  const siblings = $derived(item ? app.items.filter((i) => i !== item && i.to === item.to && i.format?.id === item.format?.id && !i.busy) : []);

  function val(s: OptionSpec): string {
    const v = item?.options[s.key];
    if (v !== undefined) return v;
    return String((s.kind as { default: unknown }).default);
  }
  function pctOf(s: OptionSpec): number {
    if (s.kind.type !== "int" && s.kind.type !== "float") return 0;
    const span = s.kind.max - s.kind.min;
    const v = Number(val(s));
    return span > 0 && Number.isFinite(v) ? Math.min(1, Math.max(0, (v - s.kind.min) / span)) : 0;
  }
  let focusedKey = $state("");
  // 0 means "leave it to the engine / keep as is" when the help says so, or when 0 is both the minimum and the default
  const zeroAuto = (s: OptionSpec) =>
    (s.kind.type === "int" || s.kind.type === "float") && ((s.kind.min === 0 && /^0 = /.test(s.help ?? "")) || s.kind.default === 0);
  const showAuto = (s: OptionSpec) => zeroAuto(s) && Number(val(s)) === 0 && focusedKey !== s.key;
  function set(key: string, v: string | number | boolean) {
    if (item) item.options[key] = String(v);
  }
  function preset(q: number | null) {
    if (!item) return;
    const via = item.options.via;
    item.options = { ...(via ? { via } : {}), ...(q === null ? {} : { quality: String(q) }) };
  }
  function applyToSimilar() {
    if (!item) return;
    for (const s of siblings) s.options = { ...item.options };
    app.toast("success", t("options.applied", { count: siblings.length }));
  }
  function savePreset(name: string) {
    if (!item?.format || !item.to) return;
    app.addPreset({ name, kind: "convert", from: item.format.id, to: item.to, options: $state.snapshot(item.options) });
  }
  const isPreset = (q: number | null) =>
    q === null
      ? Object.keys(item?.options ?? {}).filter((k) => k !== "via").length === 0
      : item?.options.quality === String(q) && Object.keys(item.options).filter((k) => k !== "via").length === 1;
</script>

{#snippet control(s: OptionSpec)}
  <div class="py-2.5">
    <div class="mb-1.5 flex items-center justify-between gap-2">
      <label class="text-[12px] font-medium" for={"opt-" + s.key}>{optLabel(s.key, s.label)}</label>
      {#if s.kind.type === "int" || s.kind.type === "float"}
        <input
          type={showAuto(s) ? "text" : "number"}
          min={s.kind.min}
          max={s.kind.max}
          step={s.kind.type === "float" ? 0.1 : 1}
          value={showAuto(s) ? t("common.auto") : val(s)}
          onfocus={() => (focusedKey = s.key)}
          onblur={() => (focusedKey = "")}
          oninput={(e) => set(s.key, e.currentTarget.value)}
          aria-label={t("options.value_of", { name: optLabel(s.key, s.label) })}
          class="field !w-16 text-right tabular-nums"
        />
      {:else if s.kind.type === "bool"}
        <button
          id={"opt-" + s.key}
          role="switch"
          aria-checked={val(s) === "true"}
          aria-label={optLabel(s.key, s.label)}
          onclick={() => set(s.key, val(s) !== "true")}
          class="switch"
        >
          <span></span>
        </button>
      {/if}
    </div>
    {#if s.kind.type === "int" || s.kind.type === "float"}
      <input
        id={"opt-" + s.key}
        type="range"
        min={s.kind.min}
        max={s.kind.max}
        step={s.kind.type === "float" ? (s.kind.max - s.kind.min) / 100 : 1}
        value={val(s)}
        oninput={(e) => set(s.key, e.currentTarget.value)}
        class="slider"
        style="--pct:calc(6px + (100% - 12px) * {pctOf(s)}); --safe:100%"
      />
    {:else if s.kind.type === "choice"}
      {#if s.kind.values.length <= 4}
        <div class="seg">
          {#each s.kind.values as [v, label] (v)}
            <button onclick={() => set(s.key, v)} aria-pressed={val(s).toLowerCase() === v.toLowerCase()}>{optChoice(s.key, v, label)}</button>
          {/each}
        </div>
      {:else}
        <Select id={"opt-" + s.key} value={val(s)} onchange={(v) => set(s.key, v)} options={s.kind.values.map(([v, label]) => ({ value: v, label: optChoice(s.key, v, label) }))} />
      {/if}
    {:else if s.kind.type === "text"}
      <input
        id={"opt-" + s.key}
        value={item?.options[s.key] ?? ""}
        placeholder={s.kind.placeholder || s.kind.default}
        oninput={(e) => (e.currentTarget.value ? set(s.key, e.currentTarget.value) : item && delete item.options[s.key])}
        class="field"
      />
    {/if}
    {#if s.help}<p class="mt-1 text-[11px] text-muted">{optHelp(s.key, s.help)}</p>{/if}
  </div>
{/snippet}

{#if item}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      <div class="min-w-0 flex-1 truncate text-right text-[12px] text-muted">{item.name} → {item.to?.toUpperCase()}</div>
      <button class="btn-primary shrink-0" onclick={() => (app.optionsFor = null)}>{t("common.done")}</button>
    {/snippet}
    <div class="mx-auto max-w-[640px]">
    {#if hasQuality}
      <div class="seg mb-2">
        {#each [[null, t("options.balanced")], [60, t("options.small")], [95, t("options.max")]] as [q, label] (label)}
          <button onclick={() => preset(q as number | null)} aria-pressed={isPreset(q as number | null)}>{label}</button>
        {/each}
      </div>
    {/if}
    {#if engines.length > 1 || specs.length}
      <div class="card px-3">
        {#if engines.length > 1}
          <div class="py-2.5">
            <label class="mb-1.5 block text-[12px] font-medium" for="opt-via">{t("options.engine")}</label>
            <Select
              id="opt-via"
              value={item.options.via ?? ""}
              onchange={(v) => (v ? set("via", v) : delete item.options.via)}
              options={[{ value: "", label: t("options.engine_auto") }, ...engines.map((en) => ({ value: en.id, label: en.name }))]}
            />
          </div>
        {/if}
        <div class="divide-y divide-line {engines.length > 1 && basic.length ? 'border-t border-line' : ''}">
          {#each basic as s (s.key)}{@render control(s)}{/each}
        </div>
        {#if advanced.length}
          <button onclick={() => (showAdvanced = !showAdvanced)} class="flex w-full items-center gap-1 border-t border-line py-2.5 text-[12px] font-medium text-muted hover:text-fg" aria-expanded={showAdvanced}>
            <ChevronRight size={13} class="transition-transform {showAdvanced ? 'rotate-90' : ''}" /> {t("options.advanced")}
          </button>
          {#if showAdvanced}
            <div class="divide-y divide-line border-t border-line">
              {#each advanced as s (s.key)}{@render control(s)}{/each}
            </div>
          {/if}
        {/if}
      </div>
    {:else}
      <p class="py-8 text-center text-muted">{t("options.none")}</p>
    {/if}
    {#if siblings.length}
      <button onclick={applyToSimilar} class="chip mt-2 w-full justify-center">
        {t("options.apply_similar", { count: siblings.length, from: item.format?.id.toUpperCase() ?? "", to: item.to?.toUpperCase() ?? "" })}
      </button>
    {/if}
    <div class="mt-2"><PresetSave suggest="{item.format?.id.toUpperCase()} → {item.to?.toUpperCase()}" onsave={savePreset} /></div>
    </div>
  </ToolLayout>
{/if}
