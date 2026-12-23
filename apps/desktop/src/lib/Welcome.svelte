<script lang="ts">
  import { tOr } from "./tOr";
  import { t, type LanguageSetting, type TKey } from "./i18n.svelte";
  import { ArrowLeft, ArrowRight, Check, FilePlus, FileText, Image, LoaderCircle, Monitor, Moon, Package, Sun, Video } from "@lucide/svelte";
  import Logo from "./Logo.svelte";
  import { app } from "./store.svelte";
  import { api } from "./api";
  import { PALETTES } from "./palettes";
  import { ENGINE_SIZE } from "./engineSizes";
  import { isMac, keys } from "./platform";

  const SIZE = ENGINE_SIZE;
  const LABEL: Record<string, string> = { soffice: "LibreOffice", "ebook-convert": "Calibre" };
  const RECOMMENDED = ["ffmpeg", "yt-dlp", "gifsicle", "bg-model", "7z"];
  const GROUPS: { title: TKey; icon: typeof Video; keys: string[] }[] = [
    { title: "setup.group.media", icon: Video, keys: ["ffmpeg", "yt-dlp", "gifsicle", "whisper"] },
    { title: "setup.group.images", icon: Image, keys: ["bg-model", "magick", "inkscape"] },
    { title: "setup.group.docs", icon: FileText, keys: ["soffice", "pandoc", "ebook-convert", "gs", "tesseract"] },
    { title: "setup.group.archives", icon: Package, keys: ["7z"] },
  ];
  const STEPS: TKey[] = ["setup.step.welcome", "setup.step.engines", "setup.step.prefs", "setup.step.done"];
  const LANGUAGES: [LanguageSetting, string][] = [["auto", "Auto"], ["de", "Deutsch"], ["en", "English"]];
  const THEMES = [
    ["system", "settings.theme.system", Monitor],
    ["light", "settings.theme.light", Sun],
    ["dark", "settings.theme.dark", Moon],
  ] as const;

  let step = $state(0);
  const cap = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);

  $effect(() => {
    if (!app.status) app.refreshStatus();
  });
  const byKey = $derived(new Map((app.status?.tools ?? []).map((tl) => [tl.key, tl])));
  const groups = $derived(
    GROUPS.map((g) => ({ ...g, tools: g.keys.map((k) => byKey.get(k)).filter((tl) => !!tl) })).filter((g) => g.tools.length),
  );
  let picked = $state<string[] | null>(null);
  $effect(() => {
    if (picked === null && app.status) picked = RECOMMENDED.filter((k) => byKey.get(k)?.canInstall && !byKey.get(k)?.path);
  });
  let started = $state<string[]>([]);
  const pending = $derived((picked ?? []).filter((k) => !started.includes(k) && !byKey.get(k)?.path));
  const totalMb = $derived(
    pending.reduce((n, k) => {
      const m = /([\d.]+)\s*(MB|GB)/.exec(SIZE[k] ?? "");
      return n + (m ? Number(m[1]) * (m[2] === "GB" ? 1000 : 1) : 0);
    }, 0),
  );

  function toggle(key: string) {
    if (!picked || started.includes(key)) return;
    picked = picked.includes(key) ? picked.filter((k) => k !== key) : [...picked, key];
  }
  function installPicked() {
    for (const k of pending) app.install(k);
    started = [...started, ...pending];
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
  const save = () => app.persist();

  function next() {
    if (step === 1) installPicked();
    step = Math.min(step + 1, STEPS.length - 1);
  }
  function finish() {
    app.settings.onboarded = true;
    app.persist();
  }
  const status = (key: string) =>
    byKey.get(key)?.path ? "done" : app.installing[0] === key ? "running" : app.installing.includes(key) ? "queued" : null;
</script>

<div class="flex min-h-0 flex-1 flex-col">
<div class="min-h-0 flex-1 overflow-y-auto px-5 pb-4">
  <div class="mx-auto flex w-full max-w-[600px] flex-col">
    <!-- step indicator -->
    <ol class="steps mt-1 mb-4" aria-label={t("setup.progress")}>
      {#each STEPS as s, i (s)}
        <li class:is-on={i === step} class:is-done={i < step} aria-current={i === step ? "step" : undefined}>
          <span class="dot">{#if i < step}<Check size={10} strokeWidth={3} />{:else}{i + 1}{/if}</span>
          <span class="lbl">{t(s)}</span>
        </li>
      {/each}
    </ol>

    {#key step}
      <div class="view-in flex flex-1 flex-col">
        {#if step === 0}
          <div class="stage flex flex-col items-center px-6 pt-8 pb-7 text-center">
            <div class="float"><Logo size={64} glow /></div>
            <h1 class="hero mt-4 !text-[24px]">{t("welcome.title")} <span>Refract</span></h1>
            <p class="mt-2 max-w-[400px] text-[13px] leading-[1.55] text-muted">{t("setup.intro")}</p>
          </div>
          <div class="mt-3 grid grid-cols-3 gap-2">
            {#each [["setup.point.local", "setup.point.local_sub"], ["setup.point.formats", "setup.point.formats_sub"], ["setup.point.tools", "setup.point.tools_sub"]] as [a, b] (a)}
              <div class="card px-3 py-2.5">
                <div class="text-[12.5px] font-medium">{t(a as TKey)}</div>
                <div class="mt-0.5 text-[11px] leading-snug text-muted">{t(b as TKey)}</div>
              </div>
            {/each}
          </div>
          <div class="card mt-3 divide-y divide-line">
            <div class="row">
              <span>{t("settings.language")}</span>
              <div class="seg w-[240px]">
                {#each LANGUAGES as [v, label] (v)}
                  <button onclick={() => { app.settings.language = v; save(); }} aria-pressed={(app.settings.language ?? "auto") === v}>{label}</button>
                {/each}
              </div>
            </div>
          </div>
        {:else if step === 1}
          <div class="mb-3">
            <h2 class="text-[16px] font-semibold tracking-[-0.01em]">{t("setup.engines_title")}</h2>
            <p class="mt-1 text-[12px] leading-[1.5] text-muted">{t("setup.engines_sub")}</p>
          </div>
          {#if !app.status || !picked}
            <div class="card flex items-center gap-2 px-3 py-3 text-muted"><LoaderCircle size={13} class="animate-spin" />{t("welcome.looking")}</div>
          {:else}
            <div class="space-y-3">
              {#each groups as g (g.title)}
                {@const Icon = g.icon}
                <section>
                  <h3 class="sect flex items-center gap-1.5"><Icon size={12} />{t(g.title)}</h3>
                  <div class="grid grid-cols-2 gap-1.5">
                    {#each g.tools as tl (tl.key)}
                      {@const on = picked.includes(tl.key)}
                      {@const st = status(tl.key)}
                      <button
                        class="engine engine-card flex items-start gap-2 text-left {on ? 'is-on' : ''}"
                        disabled={!!tl.path || !tl.canInstall || started.includes(tl.key)}
                        onclick={() => toggle(tl.key)}
                        role="checkbox"
                        aria-checked={!!tl.path || on}
                      >
                        <span class="check mt-px" class:is-done={!!tl.path}>
                          {#if st === "running"}<LoaderCircle size={11} class="animate-spin" />{:else if tl.path || on}<Check size={11} strokeWidth={3} />{/if}
                        </span>
                        <div class="min-w-0 flex-1">
                          <div class="flex items-baseline gap-1.5">
                            <span class="truncate text-[12.5px] font-medium">{LABEL[tl.key] ?? tl.name}</span>
                            {#if RECOMMENDED.includes(tl.key) && !tl.path}<span class="rec">{t("setup.recommended")}</span>{/if}
                          </div>
                          <div class="truncate text-[10.5px] text-muted" title={tOr(`tools.${tl.key}.unlocks`, tl.unlocks)}>{cap(tOr(`tools.${tl.key}.unlocks`, tl.unlocks))}</div>
                          <div class="text-[10px] {tl.path ? 'text-ok' : 'text-muted/70'}">
                            {tl.path ? t("welcome.installed") : !tl.canInstall ? t("setup.manual") : (SIZE[tl.key] ?? "")}
                          </div>
                        </div>
                      </button>
                    {/each}
                  </div>
                </section>
              {/each}
            </div>
            <p class="mt-3 text-[11px] text-muted/80">{t("welcome.later")}</p>
          {/if}
        {:else if step === 2}
          <div class="mb-3">
            <h2 class="text-[16px] font-semibold tracking-[-0.01em]">{t("setup.prefs_title")}</h2>
            <p class="mt-1 text-[12px] leading-[1.5] text-muted">{t("setup.prefs_sub")}</p>
          </div>
          <div class="card divide-y divide-line">
            <div class="row">
              <span>{t("settings.theme")}</span>
              <div class="seg w-[240px]">
                {#each THEMES as [v, label, Icon] (v)}
                  <button onclick={() => { app.settings.theme = v; save(); }} aria-pressed={app.settings.theme === v} class="!flex items-center justify-center gap-1.5"><Icon size={13} />{t(label)}</button>
                {/each}
              </div>
            </div>
            <div class="row">
              <span>{t("settings.accent")}</span>
              <div class="flex gap-2" role="radiogroup" aria-label={t("settings.accent")}>
                {#each PALETTES as p (p.id)}
                  <button
                    role="radio"
                    aria-checked={(app.settings.palette ?? "aurora") === p.id}
                    title={p.name}
                    aria-label={p.name}
                    onclick={() => { app.settings.palette = p.id; save(); }}
                    class="swatch"
                    style="background: conic-gradient(from 200deg, {p.colors[0]}, {p.colors[1]}, {p.colors[2]}, {p.colors[0]})"
                  ></button>
                {/each}
              </div>
            </div>
            <div class="row">
              <div class="min-w-0">
                <div>{t("settings.translucent")}</div>
                <div class="text-[11px] text-muted">{t("settings.translucent_sub")}</div>
              </div>
              <button role="switch" aria-checked={app.settings.translucent !== false} aria-label={t("settings.translucent")}
                onclick={() => { app.settings.translucent = app.settings.translucent === false; save(); }} class="switch shrink-0"><span></span></button>
            </div>
            {#if app.settings.translucent !== false}
              {@const op = app.settings.windowOpacity ?? 75}
              <div class="row !block">
                <div class="flex items-center justify-between">
                  <span>{t("settings.opacity")}</span>
                  <span class="text-[11.5px] text-muted tabular-nums">{op} %</span>
                </div>
                <input type="range" min="10" max="95" step="1" value={op}
                  oninput={(e) => (app.settings.windowOpacity = Number(e.currentTarget.value))} onchange={save}
                  class="slider mt-2.5" style="--pct:calc(6px + (100% - 12px) * {(op - 10) / 85})" aria-label={t("settings.opacity")} />
                <div class="mt-1 flex justify-between text-[10px] text-muted/70"><span>{t("settings.opacity_clear")}</span><span>{t("settings.opacity_solid")}</span></div>
              </div>
            {/if}
            {#if !isMac}
              <div class="row">
                <div class="min-w-0">
                  <div>{t("settings.explorer")}</div>
                  <div class="text-[11px] text-muted">{t("settings.explorer_sub")}</div>
                </div>
                <button role="switch" aria-checked={explorer} aria-label={t("settings.explorer")} onclick={toggleExplorer} class="switch shrink-0"><span></span></button>
              </div>
            {/if}
            <div class="row">
              <div class="min-w-0">
                <div>{t("settings.check_updates")}</div>
                <div class="text-[11px] text-muted">{t("settings.check_updates_sub")}</div>
              </div>
              <button role="switch" aria-checked={app.settings.checkUpdates !== false} aria-label={t("settings.check_updates")}
                onclick={() => { app.settings.checkUpdates = app.settings.checkUpdates === false; save(); }} class="switch shrink-0"><span></span></button>
            </div>
          </div>
        {:else}
          <div class="stage flex flex-col items-center px-6 pt-7 pb-6 text-center">
            <div class="done-ring"><Check size={26} strokeWidth={2.5} /></div>
            <h2 class="mt-3 text-[19px] font-semibold tracking-[-0.015em]">{t("setup.done_title")}</h2>
            <p class="mt-1 text-[12.5px] text-muted">{t("setup.done_sub")}</p>
          </div>
          {#if started.length}
            <section class="mt-3">
              <h3 class="sect">{t("welcome.engines")}</h3>
              <div class="card divide-y divide-line">
                {#each started as k (k)}
                  {@const st = status(k)}
                  {@const pr = app.installProgress[k]}
                  <div class="row !py-2">
                    <span class="text-[12.5px]">{LABEL[k] ?? byKey.get(k)?.name ?? k}</span>
                    <span class="flex items-center gap-1.5 text-[11.5px] {st === 'done' ? 'text-ok' : 'text-muted'}">
                      {#if st === "done"}<Check size={12} />{t("welcome.installed")}
                      {:else if st === "running"}<LoaderCircle size={12} class="animate-spin" />{pr != null ? `${Math.round(pr * 100)} %` : t("welcome.installing")}
                      {:else if st === "queued"}{t("welcome.queued")}
                      {:else}{t("setup.failed")}{/if}
                    </span>
                  </div>
                {/each}
              </div>
              {#if app.installing.length}<p class="mt-1.5 px-1 text-[11px] text-muted">{t("setup.background")}</p>{/if}
            </section>
          {/if}
          <section class="mt-3">
            <h3 class="sect">{t("setup.tips")}</h3>
            <div class="card divide-y divide-line text-[12px]">
              <div class="row !py-2"><span>{t("setup.tip.drop")}</span><FilePlus size={13} class="text-muted" /></div>
              <div class="row !py-2"><span>{t("setup.tip.link")}</span><kbd>{keys("Ctrl+V")}</kbd></div>
              <div class="row !py-2"><span>{t("setup.tip.palette")}</span><kbd>{keys("Ctrl+K")}</kbd></div>
            </div>
          </section>
        {/if}
      </div>
    {/key}
  </div>
</div>
<div class="border-t border-line px-5 py-3">
    <div class="mx-auto flex w-full max-w-[600px] items-center gap-2">
      {#if step > 0 && step < STEPS.length - 1}
        <button class="chip !h-9 !px-3" onclick={() => (step -= 1)}><ArrowLeft size={14} />{t("common.back")}</button>
      {/if}
      <div class="flex-1"></div>
      {#if step === 1 && pending.length}
        <span class="text-[11.5px] text-muted">{t("setup.download_total", { size: totalMb >= 1000 ? `${(totalMb / 1000).toFixed(1)} GB` : `${Math.round(totalMb)} MB` })}</span>
      {/if}
      {#if step < STEPS.length - 1}
        <button class="btn-primary !h-9 px-4" onclick={next} disabled={step === 1 && (!app.status || !picked)}>
          {step === 1 && pending.length ? t("setup.install_next", { count: pending.length }) : t("common.continue")}<ArrowRight size={14} />
        </button>
      {:else}
        <button class="btn-primary !h-9 px-5" onclick={finish}>{t("setup.open")}<ArrowRight size={14} /></button>
      {/if}
    </div>
</div>
</div>

<style>
  .steps {
    display: flex;
    gap: 6px;
    list-style: none;
    padding: 0;
  }
  .steps li {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 7px;
    padding-top: 9px;
    border-top: 2px solid var(--color-line);
    color: var(--color-muted);
    font-size: 11.5px;
    transition: border-color 0.25s, color 0.25s;
  }
  .steps li.is-on,
  .steps li.is-done {
    border-top-color: var(--color-accent);
    color: var(--color-fg);
  }
  .steps .dot {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 999px;
    font-size: 10px;
    font-weight: 600;
    background: var(--color-surface-2);
    border: 1px solid var(--color-line);
    flex-shrink: 0;
  }
  .steps li.is-on .dot,
  .steps li.is-done .dot {
    background: var(--color-accent);
    border-color: transparent;
    color: white;
  }
  .steps .lbl {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rec {
    font-size: 9.5px;
    padding: 0 5px;
    border-radius: 999px;
    color: var(--color-accent);
    background: color-mix(in oklab, var(--color-accent) 14%, transparent);
    white-space: nowrap;
  }
  .done-ring {
    display: grid;
    place-items: center;
    width: 54px;
    height: 54px;
    border-radius: 999px;
    color: white;
    background: var(--color-accent);
    box-shadow: 0 0 0 6px color-mix(in oklab, var(--color-accent) 18%, transparent), 0 10px 30px -8px var(--color-accent);
  }
  kbd {
    font: inherit;
    font-size: 10.5px;
    padding: 1px 6px;
    border-radius: 5px;
    border: 1px solid var(--color-line);
    background: var(--color-surface-2);
    color: var(--color-muted);
  }
</style>
