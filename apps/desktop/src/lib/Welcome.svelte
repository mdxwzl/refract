<script lang="ts">
  import { tOr } from "./tOr";
  import { t } from "./i18n.svelte";
  import { Check, LoaderCircle } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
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

<div class="min-h-0 flex-1 overflow-y-auto px-4 pb-4">
<div class="mx-auto flex w-full max-w-[560px] flex-col">
  <div class="stage stagger-item flex flex-col items-center px-4 pt-5 pb-4 text-center">
    <div class="float"><Logo size={56} glow /></div>
    <h1 class="hero mt-3 !text-[21px]">{t("welcome.title")} <span>Refract</span></h1>
    <p class="mt-1 text-[12px] leading-[1.5] text-muted">{t("welcome.sub")}</p>
  </div>
  {#if app.status && picked && tools.every((t) => t.path)}
    <div class="sect">{t("welcome.all_installed")}</div>
  {:else}
    <div class="sect">{t("welcome.engines")}</div>
  {/if}

  {#if !app.status || !picked}
    <div class="card flex items-center gap-2 px-3 py-3 text-muted"><LoaderCircle size={13} class="animate-spin" />{t("welcome.looking")}</div>
  {:else}
    <div class="stagger grid grid-cols-2 gap-1.5">
      {#each tools as tl (tl.key)}
        {@const on = picked.includes(tl.key)}
        {@const busy = app.installing.includes(tl.key)}
        <button
          class="engine engine-card flex items-start gap-2 text-left {on ? 'is-on' : ''}"
          disabled={!!tl.path || !tl.canInstall || started}
          onclick={() => toggle(tl.key)}
          role="checkbox"
          aria-checked={!!tl.path || on}
        >
          <span class="check mt-px" class:is-done={!!tl.path}>
            {#if busy}<LoaderCircle size={11} class="animate-spin" />{:else if tl.path || on}<Check size={11} strokeWidth={3} />{/if}
          </span>
          <div class="min-w-0 flex-1">
            <div class="truncate text-[12.5px] font-medium">{LABEL[tl.key] ?? tl.name}</div>
            <div class="truncate text-[10.5px] text-muted" title={tOr(`tools.${tl.key}.unlocks`, tl.unlocks)}>
              {#if busy}{app.installing[0] === tl.key ? t("welcome.installing") : t("welcome.queued")}{:else}{tOr(`tools.${tl.key}.unlocks`, tl.unlocks)}{/if}
            </div>
            <div class="text-[10px] {tl.path ? 'text-ok' : 'text-muted/70'}">{tl.path ? t("welcome.installed") : (SIZE[tl.key] ?? "")}</div>
          </div>
        </button>
      {/each}
    </div>
    <div class="flex flex-col gap-2 pt-3">
      {#if started}
        <span class="truncate text-center text-[11.5px] text-muted">
          {app.installing.length ? t("welcome.installing_n", { count: app.installing.length }) : t("welcome.all_done")}
        </span>
        <button class="btn-primary w-full justify-center !h-9" onclick={finish}>{t("common.continue")}</button>
      {:else}
        <button class="btn-primary w-full justify-center !h-9" onclick={go}>
          {picked.length ? t("welcome.install_start", { count: picked.length }) : t("welcome.get_started")}
        </button>
        {#if picked.length}<button class="text-[11.5px] text-muted hover:text-fg" onclick={finish}>{t("common.skip_for_now")}</button>{/if}
        <p class="text-center text-[11px] text-muted/80">{t("welcome.later")}</p>
      {/if}
    </div>
  {/if}
</div>
</div>
