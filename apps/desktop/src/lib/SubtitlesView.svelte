<script lang="ts">
  import { Captions, Check, Download, LoaderCircle, X } from "@lucide/svelte";
  import CategoryIcon from "./CategoryIcon.svelte";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import { categoryColor, formatBytes } from "./util";

  const files = $derived(app.subItems);
  const whisperTool = $derived(app.status?.tools.find((t) => t.key === "whisper"));
  const models = $derived(app.status?.whisperModels ?? []);
  const ready = $derived(!!whisperTool?.path && models.length > 0);
  const MODEL_SIZE: [string, string][] = [["tiny", "78 MB"], ["base", "148 MB"], ["small", "488 MB"], ["medium", "1.5 GB"]];
  const LANGS: [string, string][] = [["auto", "Detect automatically"], ["en", "English"], ["de", "German"], ["fr", "French"], ["es", "Spanish"], ["it", "Italian"], ["nl", "Dutch"], ["pl", "Polish"], ["pt", "Portuguese"], ["ru", "Russian"], ["tr", "Turkish"], ["ja", "Japanese"], ["zh", "Chinese"]];
  const FORMATS: [string, string][] = [["srt", "SRT"], ["vtt", "VTT"], ["txt", "Text"]];

  let model = $state("base");
  let language = $state("auto");
  let to = $state("srt");
  let translate = $state(false);

  $effect(() => {
    if (!app.status) app.refreshStatus();
  });
  $effect(() => {
    if (models.length && !models.includes(model)) model = models.includes("base") ? "base" : models[0];
  });

  const running = $derived(files.filter((f) => f.busy));
  const progress = $derived(running.length ? running.reduce((a, f) => a + (f.status === "running" ? f.progress : 0), 0) / running.length : 0);
  const doneOut = $derived(files.filter((f) => f.status === "done" && f.to && ["srt", "vtt", "txt"].includes(f.to)).flatMap((f) => f.outputs));
  const failed = $derived(files.filter((f) => f.status === "error"));
  const canRun = $derived(ready && files.length > 0 && !running.length);

  function generate() {
    if (!canRun) return;
    for (const f of files) {
      app.setTarget(f, to);
      f.options = { model, language, ...(translate ? { translate: "true" } : {}) };
    }
    app.start(files);
  }
  const others = $derived(app.toolItems("subtitles").filter((i) => !app.subsFor.includes(i.id)));
</script>

{#if !files.length}
  <ToolLayout><FilePick tool="subtitles" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      {#if running.length}
        <RunStatus busy="Listening" {progress} label="Listening…" oncancel={() => running.forEach((f) => app.cancel(f))} />
      {:else if failed.length}
        <div class="min-w-0 flex-1 truncate text-[12px] text-danger" title={failed[0].message}>{failed[0].message}</div>
      {:else}
        <RunStatus last={doneOut} />
      {/if}
      <button onclick={generate} disabled={!canRun} class="btn-primary shrink-0">
        {#if running.length}<LoaderCircle size={14} class="animate-spin" />Working…{:else}<Captions size={14} />Generate{files.length > 1 ? ` ${files.length}` : ""}{/if}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[640px] space-y-2.5">
      <section>
        <h3 class="sect">{files.length > 1 ? "Files" : "File"}</h3>
        <div class="card divide-y divide-line">
          {#each files as f (f.id)}
            {@const c = f.format ? categoryColor[f.format.category] : "#888"}
            <div class="flex items-center gap-2.5 px-3 py-2">
              <span class="flex size-7 shrink-0 items-center justify-center rounded-lg" style="color:{c};background:color-mix(in srgb, {c} 14%, transparent)"><CategoryIcon category={f.format?.category} size={14} /></span>
              <span class="min-w-0 flex-1">
                <span class="block truncate text-[12.5px] font-medium" title={f.path}>{f.name}</span>
                <span class="block text-[11px] text-muted">{formatBytes(f.size)}{#if f.status === "done"} · <Check size={11} class="inline text-ok" /> done{:else if f.busy} · {Math.round(f.progress * 100)}%{/if}</span>
              </span>
              <button class="ico-btn" onclick={() => (app.subsFor = app.subsFor.filter((x) => x !== f.id))} disabled={f.busy} title="Remove from this list" aria-label="Remove"><X size={13} /></button>
            </div>
          {/each}
        </div>
        {#if others.length}
          <div class="mt-1.5 flex flex-wrap items-center gap-1.5 text-[11px] text-muted">
            <span>Add from Files</span>
            {#each others.slice(0, 4) as o (o.id)}
              <button class="chip !h-6 !max-w-[180px] !px-2 !text-[11px]" onclick={() => (app.subsFor = [...app.subsFor, o.id])}><span class="truncate">{o.name}</span></button>
            {/each}
          </div>
        {/if}
      </section>

      {#if app.status && !whisperTool?.path}
        <div class="warn flex items-center gap-2">
          <span class="min-w-0 flex-1 text-[11.5px]">Whisper writes the subtitles on this PC. It needs to be installed once.</span>
          {#if whisperTool?.canInstall}
            <button onclick={() => app.install("whisper")} disabled={app.installing.includes("whisper")} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
              {#if app.installing.includes("whisper")}<LoaderCircle size={11} class="animate-spin" />Installing…{:else}<Download size={11} />Install{/if}
            </button>
          {/if}
        </div>
      {:else if app.status && !models.length}
        <div class="warn space-y-1.5">
          <div class="text-[11.5px]">A speech model is needed (downloaded once).</div>
          <div class="flex flex-wrap gap-1.5">
            {#each MODEL_SIZE.slice(0, 3) as [m, size] (m)}
              {@const key = `whisper-model:${m}`}
              <button onclick={() => app.install(key)} disabled={app.installing.includes(key)} class="chip !h-6 !gap-1 !px-2 !text-[11px]">
                {#if app.installing.includes(key)}<LoaderCircle size={11} class="animate-spin" />{app.installProgress[key] != null ? Math.round(app.installProgress[key] * 100) + "%" : "Queued"}{:else}<Download size={11} />{m} · {size}{/if}
              </button>
            {/each}
          </div>
        </div>
      {/if}

      <section>
        <h3 class="sect">Options</h3>
        <div class="card space-y-2.5 px-3 py-3">
          <div class="seg seg-compact" role="group" aria-label="Output format">
            {#each FORMATS as [v, label] (v)}
              <button aria-pressed={to === v} onclick={() => (to = v)} disabled={running.length > 0}>{label}</button>
            {/each}
          </div>
          <div class="flex items-end gap-2">
            <div class="min-w-0 flex-1">
              <label for="sub-model" class="mb-1 block text-[12px] font-medium">Model</label>
              <select id="sub-model" class="field" bind:value={model} disabled={!models.length || running.length > 0}>
                {#each models as m (m)}<option value={m}>{m}</option>{:else}<option value="">None installed</option>{/each}
              </select>
            </div>
            <div class="min-w-0 flex-1">
              <label for="sub-lang" class="mb-1 block text-[12px] font-medium">Spoken language</label>
              <select id="sub-lang" class="field" bind:value={language} disabled={running.length > 0}>
                {#each LANGS as [v, l] (v)}<option value={v}>{l}</option>{/each}
              </select>
            </div>
          </div>
          <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={translate} disabled={running.length > 0} />Translate to English</label>
        </div>
      </section>

      <p class="px-1 text-[11px] text-muted">The {to.toUpperCase()} file is saved next to the original{app.settings.outputMode === "folder" && app.settings.outputDir ? " (in your output folder)" : ""}. Bigger models are slower but more accurate.</p>
    </div>
  </ToolLayout>
{/if}
