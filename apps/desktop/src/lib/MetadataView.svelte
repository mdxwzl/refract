<script lang="ts">
  import { t } from "./i18n.svelte";
  import { CalendarClock, Eraser, LoaderCircle, Save, Undo2, X } from "@lucide/svelte";
  import { api } from "./api";
  import FilePick from "./FilePick.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import type { Meta, MetaField } from "./types";
  import { tOr } from "./tOr";
  import { friendlyError } from "./errors";
  import { locale } from "./i18n.svelte";

  const gLabel = (id: string, label: string) => tOr(`meta.group.${id}`, label);
  const fLabel = (key: string, label: string) => tOr(`meta.field.${key}`, label);
  /** "2024-05-01 12:00:00" (local time) shown in the current locale */
  function showDate(v: string): string {
    const m = v.match(/^(\d{4})-(\d{2})-(\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?/);
    if (!m) return v;
    const d = new Date(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +(m[6] ?? 0));
    return isNaN(+d) ? v : new Intl.DateTimeFormat(locale.value, { dateStyle: "medium", timeStyle: "medium" }).format(d);
  }
  /** Read-only value for display: dates localized, the audio cover marker translated. */
  function showValue(f: MetaField): string {
    if (f.value == null) return "-";
    if (f.kind === "datetime") return showDate(f.value);
    const c = f.key === "cover" ? f.value.match(/^present(?: \((\d+)\))?$/) : null;
    if (c) return c[1] ? t("meta.cover_present_many", { count: c[1] }) : t("meta.cover_present");
    return f.value;
  }

  /** "2024-05-01 12:00:00" <-> the value of <input type="datetime-local" step="1"> */
  const toInput = (v: string | null) => (v ? v.replace(" ", "T").slice(0, 19) : "");
  const fromInput = (v: string) => (v ? v.replace("T", " ").padEnd(19, ":00").slice(0, 19) : "");

  let meta = $state<Meta | null>(null);
  let error = $state("");
  let loading = $state(false);
  let saving = $state(false);
  /** current form values by field key ("" = empty / remove) */
  let vals = $state<Record<string, string>>({});
  let orig = $state<Record<string, string>>({});
  let removeCover = $state(false);

  let loadedFor = "";
  let seq = 0;
  async function load(path: string) {
    const my = ++seq;
    loading = true;
    error = "";
    try {
      const m = await api.metaRead(path);
      if (my !== seq) return;
      meta = m;
      const o: Record<string, string> = {};
      for (const g of m.groups) for (const f of g.fields) o[f.key] = f.kind === "datetime" ? toInput(f.value) : (f.value ?? "");
      orig = o;
      vals = { ...o };
      removeCover = false;
    } catch (e) {
      if (my !== seq) return;
      error = friendlyError(e);
      meta = null;
    } finally {
      if (my === seq) loading = false;
    }
  }
  $effect(() => {
    const p = app.metaFor;
    if (p && p !== loadedFor) {
      loadedFor = p;
      void load(p);
    } else if (!p) {
      loadedFor = "";
    }
  });

  const isChanged = (f: MetaField) => (f.key === "cover" ? removeCover : f.editable && (vals[f.key] ?? "") !== (orig[f.key] ?? ""));
  const changed = $derived(meta ? meta.groups.flatMap((g) => g.fields).filter(isChanged) : []);

  async function save() {
    const path = app.metaFor;
    if (!path || !changed.length || saving) return;
    const set: Record<string, string | null> = {};
    for (const f of changed) {
      if (f.key === "cover") set.cover = null;
      else {
        const v = vals[f.key].trim();
        set[f.key] = v === "" ? null : f.kind === "datetime" ? fromInput(v) : v;
      }
    }
    saving = true;
    try {
      await api.metaWrite(path, { set });
      await load(path);
      app.toast("success", t("common.saved"));
    } catch (e) {
      app.toast("error", friendlyError(e));
    } finally {
      saving = false;
    }
  }

  // ---- set all dates
  let allOpen = $state(false);
  let allVal = $state("");
  const dateFields = $derived(meta ? meta.groups.flatMap((g) => g.fields).filter((f) => f.kind === "datetime" && f.editable) : []);
  function openAll() {
    allOpen = !allOpen;
    if (allOpen && !allVal) {
      const first = dateFields.map((f) => vals[f.key]).find(Boolean);
      allVal = first || toInput(new Date(Date.now() - new Date().getTimezoneOffset() * 60000).toISOString());
    }
  }
  function applyAll() {
    if (!allVal) return;
    const v = allVal.length === 16 ? allVal + ":00" : allVal;
    for (const f of dateFields) vals[f.key] = v;
    allOpen = false;
  }

  // ---- remove everything (needs a second click)
  let confirming = $state(false);
  let confirmTimer: ReturnType<typeof setTimeout> | undefined;
  let removing = $state(false);
  async function removeAll() {
    const path = app.metaFor;
    if (!path || removing) return;
    if (!confirming) {
      confirming = true;
      clearTimeout(confirmTimer);
      confirmTimer = setTimeout(() => (confirming = false), 4000);
      return;
    }
    clearTimeout(confirmTimer);
    confirming = false;
    removing = true;
    try {
      await app.stripMetadata(path);
      await load(path);
    } finally {
      removing = false;
    }
  }
  $effect(() => () => clearTimeout(confirmTimer));
  const canStrip = $derived(meta != null && meta.kind !== "other");
</script>

{#if !app.metaFor}
  <ToolLayout><FilePick tool="metadata" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <div class="min-w-0 flex-1 truncate text-[12px] text-muted">{t("meta.footer")}</div>
      <button onclick={save} disabled={!meta || !changed.length || saving} class="btn-primary shrink-0">
        {#if saving}<LoaderCircle size={13} class="animate-spin" />{:else}<Save size={13} />{/if}{t("common.save")}{changed.length ? ` (${changed.length})` : ""}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[680px]">
    {#if error}
      <div class="warn text-[12px] text-danger">{error}</div>
    {:else if !meta}
      <div class="flex h-24 items-center justify-center text-muted"><LoaderCircle size={15} class="animate-spin" /></div>
    {:else}
      <div class="flex flex-wrap items-center gap-1.5 pb-2">
        <button onclick={openAll} aria-pressed={allOpen} disabled={!dateFields.length} class="chip {allOpen ? 'is-set' : ''}"><CalendarClock size={13} />{t("meta.set_dates")}</button>
        <button
          onclick={removeAll}
          disabled={!canStrip || removing}
          class="chip {confirming ? '!bg-danger/15 !text-danger' : ''}"
          title={canStrip ? t("meta.remove_all_hint") : t("meta.remove_all_none")}
        >
          {#if removing}<LoaderCircle size={13} class="animate-spin" />{:else}<Eraser size={13} />{/if}{confirming ? t("meta.really") : t("meta.remove_all")}
        </button>
      </div>
      {#if allOpen}
        <div class="mb-2.5 flex items-center gap-1.5">
          <input type="datetime-local" step="1" bind:value={allVal} class="field min-w-0 flex-1" aria-label={t("meta.dates_aria")} />
          <button onclick={applyAll} disabled={!allVal} class="chip is-set shrink-0">{t("common.apply")}</button>
        </div>
      {/if}

      <div class="stagger space-y-1">
        {#each meta.groups as g (g.id)}
        <section>
          <h3 class="sect">{gLabel(g.id, g.label)}</h3>
          <div class="card divide-y divide-line">
            {#each g.fields as f (f.key)}
              {@const dirty = isChanged(f)}
              <div class="flex min-h-[40px] items-center gap-2 px-3 py-1">
                <label for={"m-" + f.key} class="flex shrink-0 items-center gap-1.5 text-[12px] {f.editable ? '' : 'text-muted'}" style="width:104px;min-width:104px">
                  <i class="inline-block size-1.5 shrink-0 rounded-full {dirty ? 'bg-accent' : 'bg-transparent'}"></i>
                  <span class="truncate" title={fLabel(f.key, f.label)}>{fLabel(f.key, f.label)}</span>
                </label>
                {#if f.key === "cover"}
                  <span id="m-cover" class="min-w-0 flex-1 truncate text-[12px] {removeCover ? 'text-danger' : 'text-muted'}" style={removeCover ? 'text-decoration:line-through' : ''}>{f.value == null ? t("meta.none_value") : showValue(f)}</span>
                  {#if f.editable}
                    <button onclick={() => (removeCover = !removeCover)} class="chip !h-6 !px-2 !text-[11px]">
                      {#if removeCover}<Undo2 size={11} />{t("meta.keep")}{:else}<X size={11} />{t("common.remove")}{/if}
                    </button>
                  {/if}
                {:else if !f.editable}
                  <span id={"m-" + f.key} class="min-w-0 flex-1 truncate text-[12px] text-muted" title={f.value ?? ""}>{showValue(f)}</span>
                {:else if f.kind === "datetime"}
                  <input id={"m-" + f.key} type="datetime-local" step="1" bind:value={vals[f.key]} class="field min-w-0 flex-1 {vals[f.key] ? '' : 'is-empty'}" />
                {:else if f.kind === "number"}
                  <input id={"m-" + f.key} type="number" min="1" max="8" value={vals[f.key] ?? ""} oninput={(e) => (vals[f.key] = e.currentTarget.value)} class="field min-w-0 flex-1" placeholder={t("meta.not_set")} />
                {:else}
                  <input id={"m-" + f.key} type="text" bind:value={vals[f.key]} class="field min-w-0 flex-1" placeholder={f.key === "gps" ? "lat,lon" : t("meta.not_set")} />
                  {#if f.key === "gps" && vals[f.key]}
                    <button onclick={() => (vals[f.key] = "")} class="ico-btn" title={t("meta.remove_location")} aria-label={t("meta.remove_location")}><X size={13} /></button>
                  {/if}
                {/if}
              </div>
            {/each}
          </div>
        </section>
        {/each}
        <p class="px-1 pt-1 text-[11px] text-muted">{t("meta.hint")}</p>
      </div>
    {/if}
    </div>
  </ToolLayout>
{/if}
