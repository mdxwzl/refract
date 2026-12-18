<script lang="ts">
  import { friendlyError } from "./errors";
  import Select from "./Select.svelte";
  import { locale, t } from "./i18n.svelte";
  import { onMount } from "svelte";
  import { Check, Download, FolderOpen, Globe, Link, LoaderCircle, RefreshCw, X } from "@lucide/svelte";
  import { api } from "./api";
  import OutputLoc from "./OutputLoc.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app, isExtractorError } from "./store.svelte";
  import type { DownloadKind, Site, UrlInfo } from "./types";

  let url = $state(app.pendingUrl ?? "");
  app.pendingUrl = null;
  let kind = $state<DownloadKind>("video");
  let videoQ = $state("best");
  let audioQ = $state("best");
  let convertTo = $state("");
  let info = $state<UrlInfo | null>(null);
  let infoError = $state("");
  let loading = $state(false);
  let known = $state<Set<string>>(new Set());
  let trimStart = $state("");
  let trimEnd = $state("");
  let allOfPlaylist = $state(false);
  let subtitles = $state(false);
  let whisper = $state(false);
  let inputEl = $state<HTMLInputElement>();
  let siteCount = $state(0);
  /** offline host match of the pasted link; undefined = no answer yet */
  let matched = $state<Site | null | undefined>(undefined);

  const VIDEO_Q: [string, string][] = [["best", "Best"], ["2160", "4K"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"], ["240", "240p"]];
  const AUDIO_Q: [string, string][] = [["best", "Best"], ["320", "320k"], ["192", "192k"], ["128", "128k"]];
  const VIDEO_T = ["webm", "mkv", "mov", "gif", "mp3", "wav"];
  const AUDIO_T = ["wav", "flac", "ogg", "m4a", "opus"];

  /** Options above what the video offers are hidden; "best" is always there. */
  const tooHigh = (k: "video" | "audio", v: string) => {
    const n = Number(v);
    if (!info || !Number.isFinite(n)) return false;
    const max = k === "video" ? info.maxHeight : info.maxAbr;
    // video heights are rarely exact (e.g. 1076 for "1080"), so allow a little slack
    return max != null && n > (k === "video" ? max * 1.05 : max * 1.1);
  };
  /** What "Best" gives: H.264 tops out at 1080p, so higher videos still land at 1080p unless 4K is picked. */
  const bestH = $derived(info?.maxHeight ? Math.min(Math.round(info.maxHeight), 1080) : null);
  const qualities = $derived(
    kind === "audio"
      ? AUDIO_Q.filter(([v]) => !tooHigh("audio", v))
      : VIDEO_Q.filter(([v]) => {
          if (v === "best" || v === "2160") return !tooHigh("video", v);
          const n = Number(v);
          if (bestH == null) return n !== 240;
          // only steps below what Best already gives; 240p only for videos up to 720p
          return n < bestH * 0.95 && (n !== 240 || bestH <= 760);
        }).map(([v, l]): [string, string] => (v === "best" && bestH ? [v, `${l} (${bestH}p)`] : [v, l])),
  );
  $effect(() => {
    if (!qualities.some(([v]) => v === videoQ) && kind === "video") videoQ = "best";
    if (tooHigh("audio", audioQ)) audioQ = "best";
  });
  const quality = $derived(kind === "video" ? videoQ : audioQ);
  const targets = $derived((kind === "video" ? VIDEO_T : AUDIO_T).filter((t) => known.size === 0 || known.has(t)));
  const keep = $derived(kind === "video" ? "MP4" : "MP3");

  const validUrl = $derived(/^https?:\/\/\S+\.\S+/i.test(url.trim()));
  const ytdlp = $derived(app.status?.tools.find((t) => t.key === "yt-dlp"));
  const ffmpeg = $derived(app.status?.tools.find((t) => t.key === "ffmpeg"));
  const ytMissing = $derived(!!app.status && (!ytdlp || !ytdlp.path));
  const whisperTool = $derived(app.status?.tools.find((t) => t.key === "whisper"));
  const ffMissing = $derived(!!app.status && !!ffmpeg && !ffmpeg.path);

  onMount(() => {
    app.refreshStatus();
    inputEl?.focus();
    api.supportedSites().then((s) => (siteCount = s.length)).catch(() => {});
    api
      .listFormats()
      .then((g) => (known = new Set(g.flatMap((c) => c.formats.map((f) => f.id)))))
      .catch(() => {});
  });

  // Reset the conversion target when it no longer applies to the chosen kind.
  $effect(() => {
    if (convertTo && !targets.includes(convertTo)) convertTo = "";
  });

  // Instant "is this site supported?" hint from the host (no network).
  $effect(() => {
    const u = url.trim();
    matched = undefined;
    if (!validUrl) return;
    let stale = false;
    api
      .matchSiteHost(u)
      .then((m) => {
        if (!stale) matched = m;
      })
      .catch(() => {});
    return () => (stale = true);
  });

  // Debounced preview lookup.
  $effect(() => {
    const u = url.trim();
    info = null;
    infoError = "";
    if (!validUrl || ytMissing) {
      loading = false;
      return;
    }
    loading = true;
    let stale = false;
    const timer = setTimeout(() => {
      api
        .urlInfo(u)
        .then((r) => {
          if (!stale) info = r;
        })
        .catch((e) => {
          if (!stale) infoError = friendlyError(e);
        })
        .finally(() => {
          if (!stale) loading = false;
        });
    }, 400);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  async function paste() {
    try {
      const text = await navigator.clipboard.readText();
      if (text) url = text.trim();
    } catch {
      /* clipboard unavailable */
    }
  }
  function fmtDur(s: number) {
    const h = Math.floor(s / 3600);
    const m = Math.floor((s % 3600) / 60);
    const sec = Math.floor(s % 60);
    const p = (n: number) => String(n).padStart(2, "0");
    return h ? `${h}:${p(m)}:${p(sec)}` : `${m}:${p(sec)}`;
  }
  const timeRe = /^\d+(:\d{1,2}){0,2}(\.\d+)?$/;
  const badTime = (v: string) => v.trim() !== "" && !timeRe.test(v.trim());
  const trimBad = $derived(badTime(trimStart) || badTime(trimEnd));
  const canGo = $derived(validUrl && !ytMissing && !!app.status && !trimBad);
  function go() {
    if (!canGo || trimBad) return;
    const pl = allOfPlaylist && !!info?.playlist;
    app.startDownload({
      url: url.trim(),
      title: pl ? info!.playlist!.title : (info?.title ?? url.trim()),
      kind,
      quality,
      convertTo: whisper ? null : convertTo || null,
      whisper: whisper && !!whisperTool?.path,
      extra: {
        start: trimStart.trim() || undefined,
        end: trimEnd.trim() || undefined,
        playlist: pl,
        subtitles: kind === "video" && subtitles,
      },
    });
    url = "";
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === "Enter") {
      e.preventDefault();
      go();
    }
  }
  const statusText = (s: string) => (s === "done" ? t("common.done") : s === "error" ? t("download.failed") : s === "cancelled" ? t("download.cancelled") : "");
</script>

<ToolLayout>
{#snippet footer()}
  <OutputLoc />
  <div class="min-w-0 flex-1 truncate text-right text-[12px] text-muted">
    {#if app.downloads.some((d) => d.status === "running")}
      <LoaderCircle size={12} class="mr-1 inline animate-spin text-accent" />{t("download.running", { count: app.downloads.filter((d) => d.status === "running").length })}
    {/if}
  </div>
  <button onclick={go} disabled={!canGo} class="btn-primary shrink-0"><Download size={14} />{t("download.start")}</button>
{/snippet}
<div class="stagger mx-auto max-w-[640px] space-y-2.5">
  <div class="search !pr-0">
    <Link size={14} class="shrink-0 text-muted" />
    <input
      bind:this={inputEl}
      bind:value={url}
      onkeydown={onkey}
      placeholder={t("download.placeholder")}
      aria-label={t("download.url_aria")}
      spellcheck="false"
      class="w-full bg-transparent outline-none placeholder:text-muted"
    />
    <button onclick={paste} class="paste-btn" title={t("download.paste_clipboard")}>{t("common.paste")}</button>
  </div>
  {#if !url.trim()}
    <div class="px-1 text-[11px] leading-snug text-muted">
      {t("download.works_with")}
      {#if siteCount}
        <button class="inline-flex items-center gap-1 text-accent hover:underline" onclick={() => (app.sitesOpen = true)}><Globe size={10} />{t("download.sites_count", { count: siteCount.toLocaleString(locale.value) })}</button>
      {/if}
    </div>
  {:else if validUrl && matched !== undefined}
    <div class="flex items-center gap-1 px-1 text-[11.5px] {matched ? 'text-ok' : 'text-muted'}">
      {#if matched}
        <Check size={12} />{matched.name.charAt(0).toUpperCase() + matched.name.slice(1)}
      {:else}
        {t("download.not_known")} <span class="text-muted/80">{t("download.may_work")}</span>
        <button class="text-accent hover:underline" onclick={() => (app.sitesOpen = true)}>{t("download.browse_sites")}</button>
      {/if}
    </div>
  {/if}

  {#if ytMissing}
    <div class="card space-y-2 px-3 py-3">
      <div>
        <div class="font-medium">{t("download.ytdlp_needed")}</div>
        <div class="text-[11px] text-muted">{t("download.ytdlp_unlocks")}</div>
      </div>
      {#if ytdlp?.canInstall}
        {@render installBtn("yt-dlp")}
      {:else if ytdlp}
        <button onclick={() => api.openPath(ytdlp.homepage)} class="chip">{t("common.website")}</button>
      {/if}
    </div>
  {:else}
    {#if validUrl}
      <div class="card px-3 py-2.5">
        {#if loading}
          <div class="flex items-center gap-2 text-muted"><LoaderCircle size={13} class="animate-spin" />{t("download.fetching")}</div>
        {:else if infoError}
          <div class="line-clamp-3 text-[11.5px] text-danger/80">{infoError}</div>
        {:else if info}
          <div class="flex items-center gap-2.5">
            {#if info.thumbnail}
              <img src={info.thumbnail} alt="" class="aspect-video w-24 shrink-0 rounded-md bg-surface-2 object-cover" />
            {/if}
            <div class="min-w-0">
              <div class="line-clamp-2 leading-snug font-medium">{info.title}</div>
              <div class="mt-0.5 truncate text-[11px] text-muted">
                {[info.uploader, info.durationSec != null ? fmtDur(info.durationSec) : null].filter(Boolean).join(" · ")}
              </div>
            </div>
          </div>
        {/if}
      </div>
    {/if}

    <section>
      <h3 class="sect">{t("download.format")}</h3>
      <div class="seg seg-snug">
        <button onclick={() => (kind = "video")} aria-pressed={kind === "video"}>{t("download.mp4")}</button>
        <button onclick={() => (kind = "audio")} aria-pressed={kind === "audio"}>{t("download.mp3")}</button>
      </div>
      {#if kind === "audio" && ffMissing}
        <div class="card mt-2 flex items-center justify-between gap-2 px-3 py-2">
          <span class="text-[11.5px] text-muted">{t("download.mp3_ffmpeg")}</span>
          {#if ffmpeg?.canInstall}{@render installBtn("ffmpeg")}{/if}
        </div>
      {/if}
    </section>

    <section>
      <h3 class="sect">{t("download.quality")}</h3>
      <div class="seg seg-compact">
        {#each qualities as [v, label] (v)}
          <button
            onclick={() => (kind === "video" ? (videoQ = v) : (audioQ = v))}
            aria-pressed={quality === v}>{label}</button>
        {/each}
      </div>
      {#if kind === "video"}
        <p class="mt-1.5 px-1 text-[11px] leading-snug text-muted">
          {quality === "2160"
            ? t("download.4k_note")
            : info?.maxHeight != null && info.maxHeight <= 1100
              ? t("download.h264_note_short")
              : t("download.h264_note")}
        </p>
      {/if}
    </section>

    <div class="card divide-y divide-line">
      {#if info?.playlist}
        <div class="row">
          <div class="min-w-0">
            <div>{t("download.playlist", { count: info.playlist.count })}</div>
            <div class="truncate text-[11px] text-muted" title={info.playlist.title}>{info.playlist.title}</div>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <span class="text-[11px] text-muted">{t("download.all")}</span>
            <button role="switch" aria-checked={allOfPlaylist} aria-label={t("download.all")} onclick={() => (allOfPlaylist = !allOfPlaylist)} class="switch"><span></span></button>
          </div>
        </div>
      {/if}
      {#if kind === "video"}
        <div class="row">
          <span>{t("download.subtitles")}</span>
          <button role="switch" aria-checked={subtitles} aria-label={t("download.subtitles")} onclick={() => (subtitles = !subtitles)} class="switch shrink-0"><span></span></button>
        </div>
      {/if}
      <div class="row">
        <div class="min-w-0">
          <div>{t("download.subtitles_speech")}</div>
          <div class="truncate text-[11px] text-muted">
            {#if whisperTool && !whisperTool.path}{t("download.whisper_missing")}{:else}{t("download.whisper_hint")}{/if}
          </div>
        </div>
        <button role="switch" aria-checked={whisper && !!whisperTool?.path} aria-label={t("download.subtitles_speech")} disabled={!whisperTool?.path}
          onclick={() => (whisper = !whisper)} class="switch shrink-0"><span></span></button>
      </div>
      <div class="row">
        <span>{t("download.trim")}</span>
        <div class="flex shrink-0 items-center gap-1.5">
          <input bind:value={trimStart} placeholder={t("common.start")} aria-label={t("download.trim_start")} class="field !w-[72px] text-center {badTime(trimStart) ? '!text-danger' : ''}" />
          <span class="text-muted">-</span>
          <input bind:value={trimEnd} placeholder={t("common.end")} aria-label={t("download.trim_end")} class="field !w-[72px] text-center {badTime(trimEnd) ? '!text-danger' : ''}" />
        </div>
      </div>
      <div class="row">
        <span>{t("download.then_convert")}</span>
        <Select bind:value={convertTo} disabled={whisper && !!whisperTool?.path} class="!w-[120px]" ariaLabel={t("download.then_convert")} options={[{ value: "", label: t("download.keep", { format: keep }) }, ...targets.map((tg) => ({ value: tg, label: tg.toUpperCase() }))]} />
      </div>
    </div>

  {/if}

  {#if app.downloads.length}
    <section>
      <h3 class="sect">{t("download.list")}</h3>
      <div class="card divide-y divide-line">
        {#each app.downloads as d (d.id)}
          <div class="px-3 py-2">
            <div class="flex items-center gap-2">
              <div class="min-w-0 flex-1">
                <div class="truncate font-medium" title={d.title}>{d.title}</div>
                <div class="flex items-center gap-1.5 text-[11px] text-muted">
                  <span class="badge-val">{d.kind === "video" ? "MP4" : "MP3"}</span>
                  {#if d.status === "running"}
                    <span>{Math.round(d.progress * 100)}%</span>
                    {#if d.itemTotal && d.itemTotal > 1}<span>{t("download.item_of", { index: d.itemIndex ?? 0, total: d.itemTotal })}</span>{/if}
                  {:else}
                    <span class={d.status === "error" ? "text-danger/80" : ""} title={d.message ?? ""}>{statusText(d.status)}</span>
                  {/if}
                  {#if d.convertTo}<span>{t("download.then", { format: d.convertTo.toUpperCase() })}</span>{/if}
                </div>
              </div>
              {#if d.status === "running"}
                <button class="ico-btn" onclick={() => app.cancelDownload(d)} title={t("common.cancel")} aria-label={t("download.cancel")}><X size={14} /></button>
              {:else}
                {#if d.status === "done" && d.path}
                  <button class="chip shrink-0" onclick={() => api.revealPath(d.path!).catch(() => {})}><FolderOpen size={11} />{t("common.open_folder")}</button>
                {/if}
                <button class="ico-btn" onclick={() => app.removeDownload(d)} title={t("common.remove")} aria-label={t("download.remove")}><X size={14} /></button>
              {/if}
            </div>
            {#if d.status === "error" && d.message}
              <div class="mt-1 line-clamp-2 text-[11px] leading-snug text-danger/80" title={d.message}>{friendlyError(d.message)}</div>
              {#if isExtractorError(d.message)}
                <button class="chip mt-1.5 !gap-1" disabled={app.updatingYtdlp} onclick={() => app.updateYtdlp(d)}>
                  {#if app.updatingYtdlp}<LoaderCircle size={11} class="animate-spin" />{t("download.updating")}{:else}<RefreshCw size={11} />{t("download.update_retry")}{/if}
                </button>
              {/if}
            {/if}
            {#if d.status === "running"}
              <div class="meter mt-1.5"><div style="width:{Math.max(2, d.progress * 100)}%"></div></div>
            {/if}
          </div>
        {/each}
      </div>
    </section>
  {/if}

  <p class="px-1 text-[10.5px] text-muted">{t("download.rights")}</p>
</div>
</ToolLayout>

{#snippet installBtn(key: string)}
  <button onclick={() => app.install(key)} disabled={app.installing.includes(key)} class="btn-primary !h-7 !gap-1 !px-2.5 !text-[11.5px]">
    {#if app.installing.includes(key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === key ? t("welcome.installing") : t("welcome.queued")}{:else}<Download size={11} />{t("picker.install")}{/if}
  </button>
{/snippet}
