<script lang="ts">
  import Select, { type SelectOption } from "./Select.svelte";
  import { setLanguage, t, type LanguageSetting, type TKey } from "./i18n.svelte";
  import { tOr } from "./tOr";
  import { Trash2, Check, Download, ExternalLink, LoaderCircle, Monitor, Moon, RefreshCw, Sun, TriangleAlert } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import ShortcutInput from "./ShortcutInput.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import UpdateButton from "./UpdateButton.svelte";
  import { X } from "@lucide/svelte";
  import { formatBytes } from "./util";
  import { PALETTES } from "./palettes";
  import { ENGINE_SIZE } from "./engineSizes";
  import { isMac } from "./platform";

  $effect(() => {
    app.refreshStatus();
  });
  function save() {
    app.persist();
  }
  function saveSize() {
    app.settings.savedW = innerWidth;
    app.settings.savedH = innerHeight;
    save();
  }
  function resetSize() {
    app.settings.savedW = undefined;
    app.settings.savedH = undefined;
    save();
    api.placeWindow(app.settings.corner, 920, 700).catch(() => {});
  }
  // Output file name pattern
  const NAME_TOKENS: [string, TKey][] = [
    ["{name}", "settings.token.name"],
    ["{n}", "settings.token.n"],
    ["{date}", "settings.token.date"],
    ["{time}", "settings.token.time"],
    ["{created}", "settings.token.created"],
    ["{width}", "settings.token.width"],
    ["{height}", "settings.token.height"],
    ["{format}", "settings.token.format"],
  ];
  let nameInput = $state<HTMLInputElement>();
  let nameExample = $state("");
  $effect(() => {
    const p = app.settings.namePattern ?? "";
    api.nameExample(p, "photo.jpg", "webp").then((x) => (nameExample = x)).catch(() => (nameExample = ""));
  });
  function addToken(tok: string) {
    const cur = app.settings.namePattern ?? "";
    const a = nameInput?.selectionStart ?? cur.length;
    const b = nameInput?.selectionEnd ?? cur.length;
    app.settings.namePattern = cur.slice(0, a) + tok + cur.slice(b);
    save();
    const pos = a + tok.length;
    queueMicrotask(() => {
      nameInput?.focus();
      nameInput?.setSelectionRange(pos, pos);
    });
  }
  const WHISPER_MODELS: [string, string][] = [["tiny", "78 MB"], ["base", "148 MB"], ["small", "488 MB"], ["medium", "1.5 GB"]];
  const themes = [
    ["system", "settings.theme.system", Monitor],
    ["light", "settings.theme.light", Sun],
    ["dark", "settings.theme.dark", Moon],
  ] as const;
  const spots = [
    ["top-left", "settings.pos.top-left"],
    ["top-center", "settings.pos.top-center"],
    ["top-right", "settings.pos.top-right"],
    ["middle-left", "settings.pos.middle-left"],
    ["center", "settings.pos.center"],
    ["middle-right", "settings.pos.middle-right"],
    ["bottom-left", "settings.pos.bottom-left"],
    ["bottom-center", "settings.pos.bottom-center"],
    ["bottom-right", "settings.pos.bottom-right"],
  ] as const;
  const spotLabel = $derived(t(spots.find(([v]) => v === app.settings.corner)?.[1] ?? "settings.pos.bottom-right"));
  const LANGUAGES: [LanguageSetting, TKey][] = [["auto", "settings.language.auto"], ["en", "settings.language.en"], ["de", "settings.language.de"]];
  function accentKey(e: KeyboardEvent) {
    const d = e.key === "ArrowRight" || e.key === "ArrowDown" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowUp" ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    const i = PALETTES.findIndex((p) => p.id === (app.settings.palette ?? "aurora"));
    app.settings.palette = PALETTES[(i + d + PALETTES.length) % PALETTES.length].id;
    save();
    const group = (e.currentTarget as HTMLElement).parentElement!;
    setTimeout(() => group.querySelector<HTMLElement>('[aria-checked="true"]')?.focus());
  }
  let watchTo = $state("pdf");
  let watchFormats = $state<SelectOption[]>([]);
  $effect(() => {
    if (!watchFormats.length)
      api.outputFormats().then((g) => (watchFormats = g.flatMap((c) => c.formats.map((f) => ({ value: f.id, label: f.id.toUpperCase(), hint: f.name.toUpperCase() === f.id.toUpperCase() ? undefined : f.name, keywords: f.extensions }))))).catch(() => {});
  });
  // installed engines: size on disk and how they can be removed
  let disk = $state<Record<string, { size: number | null; removal: "managed" | "winget" | "brew" | "manual" }>>({});
  $effect(() => {
    if (!app.status) return; // re-measure after installs and removals
    api.toolDisk().then((l) => (disk = Object.fromEntries(l.map((d) => [d.key, d])))).catch(() => {});
    void app.loadToolVersions();
  });
  // a graphics card that can encode video, and notes about the running version
  let gpu = $state<string | null>(null);
  let hasNews = $state(false);
  $effect(() => {
    api.gpuName().then((n) => (gpu = n)).catch(() => {});
    api.whatsNew().then((n) => (hasNews = n.length > 0)).catch(() => {});
  });
  function useGpu(on: boolean) {
    app.settings.gpu = on;
    save();
    api.setGpu(on).catch(() => {});
  }
  let confirmRemove = $state<string | null>(null);
  let removing = $state<string | null>(null);
  async function removeTool(key: string, name: string) {
    confirmRemove = null;
    removing = key;
    try {
      await api.uninstallTool(key);
      app.toast("info", t("settings.engine_removed", { name }));
    } catch (e) {
      app.toast("error", String(e));
    }
    removing = null;
    await app.refreshStatus();
  }

  let explorer = $state(false);
  $effect(() => {
    api.explorerMenuEnabled().then((v) => (explorer = v)).catch(() => {});
  });
  async function toggleExplorer() {
    const want = !explorer;
    try {
      await api.setExplorerMenu(want);
      explorer = want;
    } catch (e) {
      app.toast("error", String(e));
    }
  }
  let renaming = $state<string | null>(null);
  let renameVal = $state("");
  function startRename(id: string, name: string) {
    renaming = id;
    renameVal = name;
    queueMicrotask(() => document.getElementById("preset-rename")?.focus());
  }
  function endRename(commit: boolean) {
    if (renaming && commit) app.renamePreset(renaming, renameVal);
    renaming = null;
  }
  const MAX_JOBS = 16;
  const SAFE_JOBS = 6;
  const jobs = $derived(app.settings.concurrency ?? 0);
  const risky = $derived(jobs > SAFE_JOBS);
</script>

<ToolLayout>
  <div class="stagger mx-auto max-w-[680px] space-y-3">
    <section>
      <h3 class="sect">{t("settings.appearance")}</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <span>{t("settings.theme")}</span>
          <div class="seg w-[232px]">
            {#each themes as [v, label, Icon] (v)}
              <button onclick={() => { app.settings.theme = v; save(); }} aria-pressed={app.settings.theme === v} title={t(label)} aria-label={t(label)} class="!flex items-center justify-center gap-1.5">
                <Icon size={13} />{t(label)}
              </button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.translucent")}</div>
            <div class="text-[11px] text-muted">{t("settings.translucent_sub")}</div>
          </div>
          <button
            role="switch"
            aria-checked={app.settings.translucent !== false}
            aria-label={t("settings.translucent")}
            onclick={() => { app.settings.translucent = app.settings.translucent === false; save(); }}
            class="switch shrink-0"><span></span></button>
        </div>
        {#if app.settings.translucent !== false}
          {@const op = app.settings.windowOpacity ?? 75}
          <div class="row !block">
            <div class="flex items-center justify-between">
              <span>{t("settings.opacity")}</span>
              <span class="text-[11.5px] text-muted tabular-nums">{op} %</span>
            </div>
            <input
              type="range"
              min="10"
              max="95"
              step="1"
              value={op}
              oninput={(e) => (app.settings.windowOpacity = Number(e.currentTarget.value))}
              onchange={save}
              class="slider mt-2.5"
              style="--pct:calc(6px + (100% - 12px) * {(op - 10) / 85})"
              aria-label={t("settings.opacity")}
            />
            <div class="mt-1 flex justify-between text-[10px] text-muted/70"><span>{t("settings.opacity_clear")}</span><span>{t("settings.opacity_solid")}</span></div>
          </div>
        {/if}
        <div class="row">
          <span>{t("settings.accent")}</span>
          <div class="flex gap-2" role="radiogroup" aria-label={t("settings.accent")}>
            {#each PALETTES as p (p.id)}
              {@const on = (app.settings.palette ?? "aurora") === p.id}
              <button
                role="radio"
                aria-checked={on}
                tabindex={on ? 0 : -1}
                title={p.name}
                aria-label={p.name}
                onclick={() => { app.settings.palette = p.id; save(); }}
                onkeydown={accentKey}
                class="swatch"
                style="background: conic-gradient(from 200deg, {p.colors[0]}, {p.colors[1]}, {p.colors[2]}, {p.colors[0]})"
              ></button>
            {/each}
          </div>
        </div>
        <div class="row">
          <span>{t("settings.language")}</span>
          <Select class="!w-[140px]" ariaLabel={t("settings.language")} value={app.settings.language ?? "auto"} onchange={(v) => { app.settings.language = v as LanguageSetting; save(); }} options={LANGUAGES.map(([v, label]) => ({ value: v, label: t(label) }))} />
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.window_position")}</div>
            <div class="text-[11px] text-muted">{spotLabel}</div>
          </div>
          <div class="screen" role="radiogroup" aria-label={t("settings.window_position")}>
            {#each spots as [v, key] (v)}
              <button
                role="radio"
                aria-checked={app.settings.corner === v}
                onclick={() => { app.settings.corner = v; save(); }}
                title={t(key)}
                aria-label={t(key)}
                class="spot-{v}"
              ><i></i></button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.window_size")}</div>
            <div class="text-[11px] text-muted">{app.settings.savedW && app.settings.savedH ? `${app.settings.savedW} × ${app.settings.savedH}` : t("settings.window_size_default")}</div>
          </div>
          <div class="flex items-center gap-2">
            <button onclick={saveSize} class="chip !h-7 !px-2.5 !text-[11px]">{t("settings.window_size_save")}</button>
            <button onclick={resetSize} disabled={!app.settings.savedW} class="ico-btn !h-7 !w-auto !px-2 !text-[11px]">{t("settings.window_size_reset")}</button>
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.shortcut")}</div>
            <div class="text-[11px] text-muted">{t("settings.shortcut_sub")}</div>
          </div>
          <ShortcutInput />
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">{t("settings.presets")}</h3>
      {#if app.presets.length}
        <div class="card divide-y divide-line">
          {#each app.presets as p (p.id)}
            <div class="row !py-2">
              <div class="min-w-0 flex-1">
                {#if renaming === p.id}
                  <input
                    id="preset-rename"
                    bind:value={renameVal}
                    maxlength="40"
                    aria-label={t("settings.preset_name")}
                    onblur={() => endRename(true)}
                    onkeydown={(e) => { if (e.key === "Enter") endRename(true); else if (e.key === "Escape") { e.stopPropagation(); endRename(false); } }}
                    class="field !h-6 w-full"
                  />
                {:else}
                  <button onclick={() => startRename(p.id, p.name)} class="block max-w-full truncate text-left font-medium hover:underline" title={t("common.rename")}>{p.name}</button>
                {/if}
                <div class="truncate text-[11px] text-muted" title={app.describePreset(p)}>{app.describePreset(p)}</div>
              </div>
              <button onclick={() => app.deletePreset(p.id)} class="ico-btn" title={t("common.delete")} aria-label={t("settings.delete_preset", { name: p.name })}><Trash2 size={13} /></button>
            </div>
          {/each}
        </div>
      {:else}
        <div class="card px-3 py-3 text-[12px] text-muted">{t("settings.presets_empty")}</div>
      {/if}
    </section>

    <section>
      <h3 class="sect">{t("settings.watch")}</h3>
      <div class="card divide-y divide-line">
        {#each app.settings.watchRules ?? [] as r, i (r.folder + i)}
          <div class="row !py-2">
            <div class="min-w-0 flex-1">
              <div class="truncate" title={r.folder}>{r.folder}</div>
              <div class="text-[11px] text-muted">{t("settings.watch_becomes", { format: r.to.toUpperCase() })}</div>
            </div>
            <button role="switch" aria-checked={r.enabled} aria-label={t("settings.watch_aria", { folder: r.folder })} onclick={() => app.toggleWatchRule(i)} class="switch shrink-0"><span></span></button>
            <button onclick={() => app.removeWatchRule(i)} class="ico-btn" title={t("common.remove")} aria-label={t("settings.watch_remove")}><X size={13} /></button>
          </div>
        {/each}
        <div class="row">
          <Select bind:value={watchTo} class="!w-[130px]" ariaLabel={t("settings.watch_convert_to")} search={t("picker.search")} noResults={t("picker.no_results")} options={watchFormats.length ? watchFormats : [{ value: "pdf", label: "PDF" }]} />
          <button onclick={() => app.addWatchRule(watchTo)} class="chip shrink-0">{t("settings.watch_add")}</button>
        </div>
      </div>
      <p class="mt-1.5 px-1 text-[11px] leading-snug text-muted">{t("settings.watch_hint")}</p>
    </section>

    <section>
      <h3 class="sect">{t("settings.output")}</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.save_to")}</div>
            <div class="truncate text-[11px] text-muted" title={app.settings.outputDir}>{app.settings.outputMode === "folder" && app.settings.outputDir ? app.settings.outputDir : t("common.same_folder")}</div>
          </div>
          <div class="flex shrink-0 gap-1">
            {#if app.settings.outputMode === "folder"}<button onclick={() => { app.settings.outputMode = "source"; save(); }} class="chip">{t("common.reset")}</button>{/if}
            <button onclick={() => app.chooseOutputDir()} class="chip">{t("common.choose")}</button>
          </div>
        </div>
        <div class="px-3 py-2.5">
          <div class="flex items-center justify-between gap-2">
            <label for="name-pattern">{t("settings.file_name")}</label>
            <input id="name-pattern" bind:this={nameInput} class="field !w-[200px]" placeholder={t("settings.same_as_original")} spellcheck="false" autocomplete="off"
              bind:value={app.settings.namePattern} oninput={save} />
          </div>
          <div class="mt-1.5 flex flex-wrap gap-1">
            {#each NAME_TOKENS as [tok, tip] (tok)}
              <button class="chip" style="height:22px;padding:0 7px;font-size:11px" title={t(tip)} onclick={() => addToken(tok)}>{tok}</button>
            {/each}
          </div>
          <div class="mt-1.5 truncate text-[11px] text-muted" title={t("settings.output_applies")}>
            {#if (app.settings.namePattern ?? "").trim()}photo.jpg &rarr; <span class="text-fg">{nameExample}</span>{:else}{t("settings.name_empty")}{/if}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.history")}</div>
            <div class="text-[11px] text-muted">{t("history.count", { count: app.history.length })}</div>
          </div>
          <button onclick={() => app.go("history")} class="chip shrink-0">{t("common.open")}</button>
        </div>
        {#if !isMac}
          <div class="row">
            <div class="min-w-0">
              <div>{t("settings.explorer")}</div>
              <div class="text-[11px] text-muted">{t("settings.explorer_sub")}</div>
            </div>
            <button role="switch" aria-checked={explorer} aria-label={t("settings.explorer")} onclick={toggleExplorer} class="switch shrink-0"><span></span></button>
          </div>
        {/if}
        {#if app.sharexFound}
          <div class="row">
            <div class="min-w-0">
              <div>{t("settings.sharex")}</div>
              <div class="text-[11px] text-muted">{t("settings.sharex_sub")}</div>
            </div>
            <button
              role="switch"
              aria-checked={app.settings.sharex !== false}
              aria-label={t("settings.sharex")}
              onclick={() => { app.settings.sharex = app.settings.sharex === false; save(); }}
              class="switch shrink-0"><span></span></button>
          </div>
        {/if}
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.overwrite")}</div>
            <div class="text-[11px] text-muted">{app.settings.overwrite ? t("settings.overwrite_on") : t("settings.overwrite_off")}</div>
          </div>
          <button
            role="switch"
            aria-checked={app.settings.overwrite}
            aria-label={t("settings.overwrite_aria")}
            onclick={() => { app.settings.overwrite = !app.settings.overwrite; save(); }}
            class="switch shrink-0"
          >
            <span></span>
          </button>
        </div>
        {#if gpu}
          <div class="row">
            <div class="min-w-0">
              <div>{t("settings.gpu")}</div>
              <div class="text-[11px] text-muted">{app.settings.gpu === false ? t("settings.gpu_off_sub") : t("settings.gpu_sub", { name: gpu })}</div>
            </div>
            <div class="seg w-[232px] shrink-0" role="group" aria-label={t("settings.gpu")}>
              <button aria-pressed={app.settings.gpu === false} onclick={() => useGpu(false)}>{t("settings.gpu_off")}</button>
              <button aria-pressed={app.settings.gpu !== false} onclick={() => useGpu(true)}>{t("settings.gpu_on")}</button>
            </div>
          </div>
        {/if}
        <div class="block px-3 pt-2.5 pb-3">
          <div class="flex items-baseline justify-between">
            <span>{t("settings.parallel")}</span>
            <span class="badge-val {risky ? 'is-risky' : ''}">{jobs || `${t("common.auto")} · ${app.status?.cpus ?? 4}`}</span>
          </div>
          <input
            type="range"
            min="0"
            max={MAX_JOBS}
            step="1"
            bind:value={app.settings.concurrency}
            onchange={save}
            class="slider mt-2.5 {risky ? 'is-risky' : ''}"
            style="--pct:calc(6px + (100% - 12px) * {jobs / MAX_JOBS}); --safe:calc(6px + (100% - 12px) * {SAFE_JOBS / MAX_JOBS})"
            aria-label={t("settings.parallel_aria")}
          />
          <div class="relative mt-1 flex justify-between text-[10px] text-muted/70"><span>{t("common.auto")}</span><span style="position:absolute; left:calc(6px + (100% - 12px) * {SAFE_JOBS / MAX_JOBS}); transform:translateX(-50%)">{SAFE_JOBS}</span><span>{MAX_JOBS}</span></div>
          {#if risky}
            <div class="warn mt-2.5 flex items-start gap-2">
              <TriangleAlert size={13} class="mt-px shrink-0" />
              <span>{t("settings.parallel_warn", { n: SAFE_JOBS })}</span>
            </div>
          {/if}
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">{t("settings.updates")}</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <div class="min-w-0">
            <div>{t("settings.check_updates")}</div>
            <div class="text-[11px] text-muted">{t("settings.check_updates_sub")}</div>
          </div>
          <button role="switch" aria-checked={app.settings.checkUpdates !== false} aria-label={t("settings.check_updates")}
            onclick={() => { app.settings.checkUpdates = app.settings.checkUpdates === false; save(); }} class="switch shrink-0"><span></span></button>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>Refract {app.status?.version ?? ""}</div>
            <div class="truncate text-[11px] text-muted">
              {#if app.appUpdate}{t("settings.update_available", { version: app.appUpdate.version })}{:else}{t("settings.up_to_date")}{/if}
            </div>
          </div>
          <div class="flex shrink-0 gap-1">
            <UpdateButton />
            {#if hasNews}<button onclick={() => app.showWhatsNew()} class="chip">{t("news.title")}</button>{/if}
            <button onclick={() => app.checkAppUpdate(true)} disabled={app.checkingUpdate} class="chip !gap-1">
              {#if app.checkingUpdate}<LoaderCircle size={11} class="animate-spin" />{t("settings.checking")}{:else}{t("settings.check_now")}{/if}
            </button>
          </div>
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">{t("settings.engines")}</h3>
      {#if !app.status}
        <div class="card flex items-center gap-2 px-3 py-3 text-muted"><LoaderCircle size={13} class="animate-spin" />{t("settings.engines_checking")}</div>
      {:else}
        <div class="card divide-y divide-line">
          {#each app.status.tools as tl (tl.key)}
            <div class="row !py-2">
              <span class="size-1.5 shrink-0 rounded-full {tl.path ? 'bg-ok' : 'bg-muted/40'}"></span>
              <div class="min-w-0 flex-1">
                <div class="font-medium">{tOr(`tool.name.${tl.key}`, tl.name)}</div>
                <div class="truncate text-[11px] text-muted" title={tl.path ?? ""}>
                  {#if tl.path}{app.toolVersions[tl.key] ?? t("welcome.installed")}{#if disk[tl.key]?.size}{" · "}{formatBytes(disk[tl.key].size!)}{/if}
                  {:else}{tOr(`tools.${tl.key}.unlocks`, tl.unlocks)}{#if ENGINE_SIZE[tl.key] && tl.canInstall}{" · "}{ENGINE_SIZE[tl.key]}{/if}{/if}
                </div>
              </div>
              {#if tl.path}
                {#if tl.key === "yt-dlp"}
                  <button onclick={() => app.updateYtdlp()} disabled={app.updatingYtdlp} class="chip shrink-0 !h-6 !gap-1 !px-2 !text-[11px]" title={t("download.update_ytdlp")}>
                    {#if app.updatingYtdlp}<LoaderCircle size={11} class="animate-spin" />{t("download.updating")}{:else}<RefreshCw size={11} />{t("settings.update")}{/if}
                  </button>
                {/if}
                {@const name = tOr(`tool.name.${tl.key}`, tl.name)}
                {#if removing === tl.key}
                  <span class="flex shrink-0 items-center gap-1 text-[11px] text-muted"><LoaderCircle size={11} class="animate-spin" />{t("settings.removing")}</span>
                {:else if confirmRemove === tl.key}
                  <span class="shrink-0 text-[11px] text-muted">{["winget", "brew"].includes(disk[tl.key]?.removal) ? t("settings.remove_confirm_app") : t("settings.remove_confirm")}</span>
                  <button onclick={() => removeTool(tl.key, name)} class="chip shrink-0 !h-6 !px-2 !text-[11px] !text-danger">{t("settings.remove")}</button>
                  <button onclick={() => (confirmRemove = null)} class="chip shrink-0 !h-6 !px-2 !text-[11px]">{t("common.cancel")}</button>
                {:else}
                  <Check size={13} class="shrink-0 text-ok" />
                  {#if disk[tl.key] && disk[tl.key].removal !== "manual"}
                    <button onclick={() => (confirmRemove = tl.key)} class="ico-btn shrink-0 !size-6" title={t("settings.remove_engine", { name })} aria-label={t("settings.remove_engine", { name })}><Trash2 size={12} /></button>
                  {/if}
                {/if}
              {:else if tl.canInstall}
                <button onclick={() => app.install(tl.key)} disabled={app.installing.includes(tl.key)} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
                  {#if app.installing.includes(tl.key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === tl.key ? t("welcome.installing") : t("welcome.queued")}{:else}<Download size={11} />{t("picker.install")}{/if}
                </button>
              {:else}
                <button onclick={() => api.openPath(tl.homepage)} class="flex shrink-0 items-center gap-1 text-[11px] text-muted hover:text-fg">{t("common.website")} <ExternalLink size={10} /></button>
              {/if}
            </div>
            {#if tl.key === "whisper" && tl.path}
              <div class="row !py-2 flex-wrap !justify-start gap-1.5">
                <span class="mr-1 text-[11px] text-muted">{t("settings.models")}</span>
                {#each WHISPER_MODELS as [m, size] (m)}
                  {@const have = app.status.whisperModels.includes(m)}
                  {@const key = `whisper-model:${m}`}
                  {#if have}
                    <span class="flex h-6 items-center gap-1 rounded-md bg-fg/5 px-2 text-[11px]"><Check size={11} class="text-ok" />{m}</span>
                  {:else}
                    <button onclick={() => app.install(key)} disabled={app.installing.includes(key)} class="chip !h-6 !gap-1 !px-2 !text-[11px]" title={t("settings.model_download", { name: m, size })}>
                      {#if app.installing.includes(key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === key && app.installProgress[key] != null ? Math.round(app.installProgress[key] * 100) + "%" : t("welcome.queued")}{:else}<Download size={11} />{m} · {size}{/if}
                    </button>
                  {/if}
                {/each}
              </div>
            {/if}
          {/each}
        </div>
        <p class="mt-2 px-1 text-[11px] leading-snug text-muted">
          {t("settings.built_in", { list: app.status.backends.filter((b) => b.availability.status === "ready" && b.id.startsWith("native")).map((b) => tOr(`backend.name.${b.id}`, b.name.replace(/^Built-in /, ""))).join(", ") || t("common.none") })}
          {#if !app.status.packageManager}{t("settings.needs_winget")}{/if}
        </p>
      {/if}
    </section>
  </div>
</ToolLayout>
