<script lang="ts">
  import { Check, LoaderCircle } from "@lucide/svelte";
  import { app } from "./store.svelte";

  // Rough download sizes, so the choice is informed.
  const SIZE: Record<string, string> = {
    ffmpeg: "≈ 90 MB",
    soffice: "≈ 350 MB",
    pandoc: "≈ 35 MB",
    "ebook-convert": "≈ 200 MB",
    gs: "≈ 70 MB",
    inkscape: "≈ 120 MB",
    magick: "≈ 70 MB",
    "7z": "≈ 2 MB",
    tesseract: "≈ 50 MB",
    gifsicle: "≈ 1 MB",
  };
  const LABEL: Record<string, string> = { soffice: "LibreOffice", "ebook-convert": "Calibre" };
  const RECOMMENDED = ["ffmpeg", "7z", "pandoc"];

  $effect(() => {
    if (!app.status) app.refreshStatus();
  });
  // ffprobe ships with FFmpeg.
  const tools = $derived((app.status?.tools ?? []).filter((t) => t.key !== "ffprobe"));
  let picked = $state<string[] | null>(null);
  $effect(() => {
    if (picked === null && app.status) picked = tools.filter((t) => !t.path && t.canInstall && RECOMMENDED.includes(t.key)).map((t) => t.key);
  });
  let started = $state(false);

  function toggle(key: string) {
    if (!picked) return;
    picked = picked.includes(key) ? picked.filter((k) => k !== key) : [...picked, key];
  }
  function finish() {
    app.settings.onboarded = true;
    app.persist();
  }
  function go() {
    if (!picked?.length) return finish();
    for (const k of picked) app.install(k);
    started = true;
  }
</script>

<div class="flex min-h-0 flex-1 flex-col px-3 pb-3">
  <div class="stagger-item px-1 pt-2 pb-4">
    <h1 class="hero">Welcome <span>aboard</span></h1>
    <p class="mt-1.5 text-[12.5px] leading-[1.55] text-muted">
      Images, audio, PDFs, data and archives convert out of the box. Engines unlock more formats. Pick what you need; the rest can be added later in Settings.
    </p>
  </div>
  {#if app.status && picked && tools.every((t) => t.path)}
    <div class="sect !pt-0">All engines are already installed</div>
  {:else}
    <div class="sect !pt-0">Engines</div>
  {/if}

  {#if !app.status || !picked}
    <div class="card flex items-center gap-2 px-3 py-3 text-muted"><LoaderCircle size={13} class="animate-spin" />Looking for installed engines…</div>
  {:else}
    <div class="card stagger min-h-0 overflow-y-auto divide-y divide-line">
      {#each tools as t (t.key)}
        {@const on = picked.includes(t.key)}
        {@const busy = app.installing.includes(t.key)}
        <button
          class="row engine w-full text-left {on ? 'is-on' : ''}"
          disabled={!!t.path || !t.canInstall || started}
          onclick={() => toggle(t.key)}
          role="checkbox"
          aria-checked={!!t.path || on}
        >
          <span class="check" class:is-done={!!t.path}>
            {#if busy}<LoaderCircle size={11} class="animate-spin" />{:else if t.path || on}<Check size={11} strokeWidth={3} />{/if}
          </span>
          <div class="min-w-0 flex-1">
            <div class="flex items-baseline gap-1.5">
              <span class="font-medium">{LABEL[t.key] ?? t.name}</span>
              <span class="text-[10.5px] text-muted/70">{t.path ? "Installed" : (SIZE[t.key] ?? "")}</span>
            </div>
            <div class="truncate text-[11px] text-muted" title={t.unlocks}>
              {#if busy}{app.installing[0] === t.key ? "Installing…" : "Queued"}{:else}{t.unlocks}{/if}
            </div>
          </div>
        </button>
      {/each}
    </div>
    <div class="flex items-center gap-2 pt-3">
      {#if started}
        <span class="min-w-0 flex-1 truncate text-[11.5px] text-muted">
          {app.installing.length ? `Installing ${app.installing.length} engine${app.installing.length === 1 ? "" : "s"}…` : "All done"}
        </span>
        <button class="btn-primary" onclick={finish}>Continue</button>
      {:else}
        {#if picked.length}<button class="chip" onclick={finish}>Skip</button>{/if}
        <span class="flex-1"></span>
        <button class="btn-primary" onclick={go}>
          {picked.length ? `Install ${picked.length} engine${picked.length === 1 ? "" : "s"}` : "Get started"}
        </button>
      {/if}
    </div>
  {/if}
</div>
