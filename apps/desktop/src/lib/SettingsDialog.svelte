<script lang="ts">
  import { Trash2, Check, Download, ExternalLink, LoaderCircle, Monitor, Moon, RefreshCw, Sun, TriangleAlert } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import ShortcutInput from "./ShortcutInput.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { X } from "@lucide/svelte";
  import { PALETTES } from "./palettes";

  $effect(() => {
    app.refreshStatus();
  });
  function save() {
    app.persist();
  }
  // Output file name pattern
  const NAME_TOKENS: [string, string][] = [
    ["{name}", "original file name"],
    ["{n}", "counter in the batch ({n:3} pads to 001)"],
    ["{date}", "today, YYYY-MM-DD"],
    ["{time}", "now, HH-MM-SS"],
    ["{created}", "date of the original file"],
    ["{width}", "width in pixels (images and videos)"],
    ["{height}", "height in pixels (images and videos)"],
    ["{format}", "target format"],
  ];
  let nameInput = $state<HTMLInputElement>();
  let nameExample = $state("");
  $effect(() => {
    const p = app.settings.namePattern ?? "";
    api.nameExample(p, "photo.jpg", "webp").then((x) => (nameExample = x)).catch(() => (nameExample = ""));
  });
  function addToken(t: string) {
    const cur = app.settings.namePattern ?? "";
    const a = nameInput?.selectionStart ?? cur.length;
    const b = nameInput?.selectionEnd ?? cur.length;
    app.settings.namePattern = cur.slice(0, a) + t + cur.slice(b);
    save();
    const pos = a + t.length;
    queueMicrotask(() => {
      nameInput?.focus();
      nameInput?.setSelectionRange(pos, pos);
    });
  }
  const WHISPER_MODELS: [string, string][] = [["tiny", "78 MB"], ["base", "148 MB"], ["small", "488 MB"], ["medium", "1.5 GB"]];
  const themes = [
    ["system", "System", Monitor],
    ["light", "Light", Sun],
    ["dark", "Dark", Moon],
  ] as const;
  const spots = [
    ["top-left", "Top left"],
    ["top-center", "Top"],
    ["top-right", "Top right"],
    ["middle-left", "Left"],
    ["center", "Center"],
    ["middle-right", "Right"],
    ["bottom-left", "Bottom left"],
    ["bottom-center", "Bottom"],
    ["bottom-right", "Bottom right"],
  ] as const;
  const spotLabel = $derived(spots.find(([v]) => v === app.settings.corner)?.[1] ?? "Bottom right");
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
  let formatGroups = $state<{ label: string; ids: string[] }[]>([]);
  $effect(() => {
    if (!formatGroups.length)
      api.listFormats().then((g) => (formatGroups = g.map((c) => ({ label: c.label, ids: c.formats.map((f) => f.id) })))).catch(() => {});
  });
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
  {#snippet footer()}
    <OutputLoc />
    <div class="min-w-0 flex-1 truncate text-right text-[12px] text-muted">
      Refract {app.status?.version ?? ""}{#if app.appUpdate} · {app.appUpdate.version} is available{/if}
    </div>
    {#if app.appUpdate}<button onclick={() => api.openPath(app.appUpdate!.url).catch(() => {})} class="chip shrink-0">View release</button>{/if}
    <button onclick={() => app.checkAppUpdate(true)} disabled={app.checkingUpdate} class="btn-primary shrink-0">
      {#if app.checkingUpdate}<LoaderCircle size={13} class="animate-spin" />Checking…{:else}<RefreshCw size={13} />Check for updates{/if}
    </button>
  {/snippet}
  <div class="stagger mx-auto max-w-[680px] space-y-3">
    <section>
      <h3 class="sect">Appearance</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <span>Theme</span>
          <div class="seg w-[232px]">
            {#each themes as [v, label, Icon] (v)}
              <button onclick={() => { app.settings.theme = v; save(); }} aria-pressed={app.settings.theme === v} title={label} aria-label={label} class="!flex items-center justify-center gap-1.5">
                <Icon size={13} />{label}
              </button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>Translucent window</div>
            <div class="text-[11px] text-muted">Lets the desktop shine through (Windows 11 Mica)</div>
          </div>
          <button
            role="switch"
            aria-checked={app.settings.translucent !== false}
            aria-label="Translucent window"
            onclick={() => { app.settings.translucent = app.settings.translucent === false; save(); }}
            class="switch shrink-0"><span></span></button>
        </div>
        <div class="row">
          <span>Accent</span>
          <div class="flex gap-2" role="radiogroup" aria-label="Accent">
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
          <div class="min-w-0">
            <div>Window position</div>
            <div class="text-[11px] text-muted">{spotLabel}</div>
          </div>
          <div class="screen" role="radiogroup" aria-label="Window position">
            {#each spots as [v, label] (v)}
              <button
                role="radio"
                aria-checked={app.settings.corner === v}
                onclick={() => { app.settings.corner = v; save(); }}
                title={label}
                aria-label={label}
                class="spot-{v}"
              ><i></i></button>
            {/each}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>Open shortcut</div>
            <div class="text-[11px] text-muted">Shows refract from anywhere</div>
          </div>
          <ShortcutInput />
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">Presets</h3>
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
                    aria-label="Preset name"
                    onblur={() => endRename(true)}
                    onkeydown={(e) => { if (e.key === "Enter") endRename(true); else if (e.key === "Escape") { e.stopPropagation(); endRename(false); } }}
                    class="field !h-6 w-full"
                  />
                {:else}
                  <button onclick={() => startRename(p.id, p.name)} class="block max-w-full truncate text-left font-medium hover:underline" title="Rename">{p.name}</button>
                {/if}
                <div class="truncate text-[11px] text-muted" title={app.describePreset(p)}>{app.describePreset(p)}</div>
              </div>
              <button onclick={() => app.deletePreset(p.id)} class="ico-btn" title="Delete" aria-label="Delete preset {p.name}"><Trash2 size={13} /></button>
            </div>
          {/each}
        </div>
      {:else}
        <div class="card px-3 py-3 text-[12px] text-muted">No presets yet. Save one from the Options or Compress view.</div>
      {/if}
    </section>

    <section>
      <h3 class="sect">Watch folders</h3>
      <div class="card divide-y divide-line">
        {#each app.settings.watchRules ?? [] as r, i (r.folder + i)}
          <div class="row !py-2">
            <div class="min-w-0 flex-1">
              <div class="truncate" title={r.folder}>{r.folder}</div>
              <div class="text-[11px] text-muted">New files become {r.to.toUpperCase()}</div>
            </div>
            <button role="switch" aria-checked={r.enabled} aria-label="Watch {r.folder}" onclick={() => app.toggleWatchRule(i)} class="switch shrink-0"><span></span></button>
            <button onclick={() => app.removeWatchRule(i)} class="ico-btn" title="Remove" aria-label="Remove rule"><X size={13} /></button>
          </div>
        {/each}
        <div class="row">
          <select bind:value={watchTo} class="field !w-[130px]" aria-label="Convert new files to">
            {#each formatGroups as g (g.label)}
              <optgroup label={g.label}>{#each g.ids as id (id)}<option value={id}>{id.toUpperCase()}</option>{/each}</optgroup>
            {:else}
              <option value="pdf">PDF</option>
            {/each}
          </select>
          <button onclick={() => app.addWatchRule(watchTo)} class="chip shrink-0">Add folder…</button>
        </div>
      </div>
      <p class="mt-1.5 px-1 text-[11px] leading-snug text-muted">New files that appear in a watched folder are converted automatically.</p>
    </section>

    <section>
      <h3 class="sect">Output</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <div class="min-w-0">
            <div>Save to</div>
            <div class="truncate text-[11px] text-muted" title={app.settings.outputDir}>{app.settings.outputMode === "folder" && app.settings.outputDir ? app.settings.outputDir : "Same folder as the source"}</div>
          </div>
          <div class="flex shrink-0 gap-1">
            {#if app.settings.outputMode === "folder"}<button onclick={() => { app.settings.outputMode = "source"; save(); }} class="chip">Reset</button>{/if}
            <button onclick={() => app.chooseOutputDir()} class="chip">Choose…</button>
          </div>
        </div>
        <div class="px-3 py-2.5">
          <div class="flex items-center justify-between gap-2">
            <label for="name-pattern">File name</label>
            <input id="name-pattern" bind:this={nameInput} class="field !w-[200px]" placeholder="Same as the original" spellcheck="false" autocomplete="off"
              bind:value={app.settings.namePattern} oninput={save} />
          </div>
          <div class="mt-1.5 flex flex-wrap gap-1">
            {#each NAME_TOKENS as [t, tip] (t)}
              <button class="chip" style="height:22px;padding:0 7px;font-size:11px" title={tip} onclick={() => addToken(t)}>{t}</button>
            {/each}
          </div>
          <div class="mt-1.5 truncate text-[11px] text-muted" title="Applies to conversions and compression">
            {#if (app.settings.namePattern ?? "").trim()}photo.jpg &rarr; <span class="text-fg">{nameExample}</span>{:else}Empty keeps the original name (compressed files get -compressed){/if}
          </div>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>History</div>
            <div class="text-[11px] text-muted">{app.history.length} finished {app.history.length === 1 ? "file" : "files"}</div>
          </div>
          <button onclick={() => app.go("history")} class="chip shrink-0">Open</button>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>Explorer menu</div>
            <div class="text-[11px] text-muted">Adds Convert with Refract to the right-click menu</div>
          </div>
          <button role="switch" aria-checked={explorer} aria-label="Explorer menu" onclick={toggleExplorer} class="switch shrink-0"><span></span></button>
        </div>
        {#if app.sharexFound}
          <div class="row">
            <div class="min-w-0">
              <div>ShareX upload</div>
              <div class="text-[11px] text-muted">Shows an upload button on finished files</div>
            </div>
            <button
              role="switch"
              aria-checked={app.settings.sharex !== false}
              aria-label="ShareX upload"
              onclick={() => { app.settings.sharex = app.settings.sharex === false; save(); }}
              class="switch shrink-0"><span></span></button>
          </div>
        {/if}
        <div class="row">
          <div class="min-w-0">
            <div>Overwrite existing</div>
            <div class="text-[11px] text-muted">{app.settings.overwrite ? "Replace files with the same name" : "Keep both, add (1), (2)…"}</div>
          </div>
          <button
            role="switch"
            aria-checked={app.settings.overwrite}
            aria-label="Overwrite existing files"
            onclick={() => { app.settings.overwrite = !app.settings.overwrite; save(); }}
            class="switch shrink-0"
          >
            <span></span>
          </button>
        </div>
        <div class="block px-3 pt-2.5 pb-3">
          <div class="flex items-baseline justify-between">
            <span>Parallel jobs</span>
            <span class="badge-val {risky ? 'is-risky' : ''}">{jobs || `Auto · ${app.status?.cpus ?? 4}`}</span>
          </div>
          <input
            type="range"
            min="0"
            max={MAX_JOBS}
            step="1"
            bind:value={app.settings.concurrency}
            onchange={save}
            class="slider mt-2.5 {risky ? 'is-risky' : ''}"
            style="--pct:{(jobs / MAX_JOBS) * 100}%; --safe:{(SAFE_JOBS / MAX_JOBS) * 100}%"
            aria-label="Parallel conversions"
          />
          <div class="mt-1 flex justify-between text-[10px] text-muted/70"><span>Auto</span><span>{SAFE_JOBS}</span><span>{MAX_JOBS}</span></div>
          {#if risky}
            <div class="warn mt-2.5 flex items-start gap-2">
              <TriangleAlert size={13} class="mt-px shrink-0" />
              <span>More than {SAFE_JOBS} jobs at once can make your PC slow and use a lot of memory, especially with video and office files.</span>
            </div>
          {/if}
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">Updates</h3>
      <div class="card divide-y divide-line">
        <div class="row">
          <div class="min-w-0">
            <div>Check for updates</div>
            <div class="text-[11px] text-muted">Looks at GitHub once a day for a new Refract</div>
          </div>
          <button role="switch" aria-checked={app.settings.checkUpdates !== false} aria-label="Check for updates"
            onclick={() => { app.settings.checkUpdates = app.settings.checkUpdates === false; save(); }} class="switch shrink-0"><span></span></button>
        </div>
        <div class="row">
          <div class="min-w-0">
            <div>Refract {app.status?.version ?? ""}</div>
            <div class="truncate text-[11px] text-muted">
              {#if app.appUpdate}{app.appUpdate.version} is available{:else}Up to date as of the last check{/if}
            </div>
          </div>
          <div class="flex shrink-0 gap-1">
            {#if app.appUpdate}<button onclick={() => api.openPath(app.appUpdate!.url).catch(() => {})} class="chip">View release</button>{/if}
            <button onclick={() => app.checkAppUpdate(true)} disabled={app.checkingUpdate} class="chip !gap-1">
              {#if app.checkingUpdate}<LoaderCircle size={11} class="animate-spin" />Checking…{:else}Check now{/if}
            </button>
          </div>
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">Engines</h3>
      {#if !app.status}
        <div class="card flex items-center gap-2 px-3 py-3 text-muted"><LoaderCircle size={13} class="animate-spin" />Checking tools…</div>
      {:else}
        <div class="card divide-y divide-line">
          {#each app.status.tools as t (t.key)}
            <div class="row !py-2">
              <span class="size-1.5 shrink-0 rounded-full {t.path ? 'bg-ok' : 'bg-muted/40'}"></span>
              <div class="min-w-0 flex-1">
                <div class="font-medium">{t.name}</div>
                <div class="truncate text-[11px] text-muted" title={t.path ?? ""}>{t.path ? (t.version ?? "Installed") : t.unlocks}</div>
              </div>
              {#if t.path}
                {#if t.key === "yt-dlp"}
                  <button onclick={() => app.updateYtdlp()} disabled={app.updatingYtdlp} class="chip shrink-0 !h-6 !gap-1 !px-2 !text-[11px]" title="Update yt-dlp (fixes most download errors)">
                    {#if app.updatingYtdlp}<LoaderCircle size={11} class="animate-spin" />Updating…{:else}<RefreshCw size={11} />Update{/if}
                  </button>
                {/if}
                <Check size={13} class="shrink-0 text-ok" />
              {:else if t.canInstall}
                <button onclick={() => app.install(t.key)} disabled={app.installing.includes(t.key)} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
                  {#if app.installing.includes(t.key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === t.key ? "Installing…" : "Queued"}{:else}<Download size={11} />Install{/if}
                </button>
              {:else}
                <button onclick={() => api.openPath(t.homepage)} class="flex shrink-0 items-center gap-1 text-[11px] text-muted hover:text-fg">Website <ExternalLink size={10} /></button>
              {/if}
            </div>
            {#if t.key === "whisper" && t.path}
              <div class="row !py-2 flex-wrap !justify-start gap-1.5">
                <span class="mr-1 text-[11px] text-muted">Models</span>
                {#each WHISPER_MODELS as [m, size] (m)}
                  {@const have = app.status.whisperModels.includes(m)}
                  {@const key = `whisper-model:${m}`}
                  {#if have}
                    <span class="flex h-6 items-center gap-1 rounded-md bg-fg/5 px-2 text-[11px]"><Check size={11} class="text-ok" />{m}</span>
                  {:else}
                    <button onclick={() => app.install(key)} disabled={app.installing.includes(key)} class="chip !h-6 !gap-1 !px-2 !text-[11px]" title="Download the {m} model ({size})">
                      {#if app.installing.includes(key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === key && app.installProgress[key] != null ? Math.round(app.installProgress[key] * 100) + "%" : "Queued"}{:else}<Download size={11} />{m} · {size}{/if}
                    </button>
                  {/if}
                {/each}
              </div>
            {/if}
          {/each}
        </div>
        <p class="mt-2 px-1 text-[11px] leading-snug text-muted">
          Built in: {app.status.backends.filter((b) => b.availability.status === "ready" && b.id.startsWith("native")).map((b) => b.name.replace(/^Built-in /, "")).join(", ") || "none"}.
          {#if !app.status.winget}One-click install needs winget.{/if}
        </p>
      {/if}
    </section>
  </div>
</ToolLayout>
