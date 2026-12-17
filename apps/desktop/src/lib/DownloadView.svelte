<script lang="ts">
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

  const VIDEO_Q: [string, string][] = [["best", "Best"], ["2160", "4K"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"]];
  const AUDIO_Q: [string, string][] = [["best", "Best"], ["320", "320k"], ["192", "192k"], ["128", "128k"]];
  const VIDEO_T = ["webm", "mkv", "mov", "gif", "mp3", "wav"];
  const AUDIO_T = ["wav", "flac", "ogg", "m4a", "opus"];

  const qualities = $derived(kind === "video" ? VIDEO_Q : AUDIO_Q);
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
    const t = setTimeout(() => {
      api
        .urlInfo(u)
        .then((r) => {
          if (!stale) info = r;
        })
        .catch((e) => {
          if (!stale) infoError = String(e);
        })
        .finally(() => {
          if (!stale) loading = false;
        });
    }, 400);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  });

  async function paste() {
    try {
      const t = await navigator.clipboard.readText();
      if (t) url = t.trim();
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
  const statusText = (s: string) => (s === "done" ? "Done" : s === "error" ? "Failed" : s === "cancelled" ? "Cancelled" : "");
</script>

<ToolLayout>
{#snippet footer()}
  <OutputLoc />
  <div class="min-w-0 flex-1 truncate text-right text-[12px] text-muted">
    {#if app.downloads.some((d) => d.status === "running")}
      <LoaderCircle size={12} class="mr-1 inline animate-spin text-accent" />{app.downloads.filter((d) => d.status === "running").length} downloading
    {/if}
  </div>
  <button onclick={go} disabled={!canGo} class="btn-primary shrink-0"><Download size={14} />Download</button>
{/snippet}
<div class="stagger mx-auto max-w-[640px] space-y-2.5">
  <div class="search !pr-0">
    <Link size={14} class="shrink-0 text-muted" />
    <input
      bind:this={inputEl}
      bind:value={url}
      onkeydown={onkey}
      placeholder="Paste a video link…"
      aria-label="Video URL"
      spellcheck="false"
      class="w-full bg-transparent outline-none placeholder:text-muted"
    />
    <button onclick={paste} class="paste-btn" title="Paste from clipboard">Paste</button>
  </div>
  {#if !url.trim()}
    <div class="px-1 text-[11px] leading-snug text-muted">
      Works with YouTube, TikTok, Instagram, X, Twitch, Vimeo, Reddit, SoundCloud and 1000+ other sites. Save as video or audio.
      {#if siteCount}
        <button class="inline-flex items-center gap-1 text-accent hover:underline" onclick={() => (app.sitesOpen = true)}><Globe size={10} />{siteCount.toLocaleString()} supported sites</button>
      {/if}
    </div>
  {:else if validUrl && matched !== undefined}
    <div class="flex items-center gap-1 px-1 text-[11.5px] {matched ? 'text-ok' : 'text-muted'}">
      {#if matched}
        <Check size={12} />{matched.name}
      {:else}
        Not a known site <span class="text-muted/80">· it may still work</span>
        <button class="text-accent hover:underline" onclick={() => (app.sitesOpen = true)}>Browse sites</button>
      {/if}
    </div>
  {/if}

  {#if ytMissing}
    <div class="card space-y-2 px-3 py-3">
      <div>
        <div class="font-medium">yt-dlp is needed to download videos</div>
        <div class="text-[11px] text-muted">{ytdlp?.unlocks ?? "Downloads from YouTube and many other sites."}</div>
      </div>
      {#if ytdlp?.canInstall}
        {@render installBtn("yt-dlp")}
      {:else if ytdlp}
        <button onclick={() => api.openPath(ytdlp.homepage)} class="chip">Website</button>
      {/if}
    </div>
  {:else}
    {#if validUrl}
      <div class="card px-3 py-2.5">
        {#if loading}
          <div class="flex items-center gap-2 text-muted"><LoaderCircle size={13} class="animate-spin" />Fetching details…</div>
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
      <h3 class="sect">Format</h3>
      <div class="seg seg-snug">
        <button onclick={() => (kind = "video")} aria-pressed={kind === "video"}>MP4 · Video</button>
        <button onclick={() => (kind = "audio")} aria-pressed={kind === "audio"}>MP3 · Audio</button>
      </div>
      {#if kind === "audio" && ffMissing}
        <div class="card mt-2 flex items-center justify-between gap-2 px-3 py-2">
          <span class="text-[11.5px] text-muted">MP3 needs FFmpeg.</span>
          {#if ffmpeg?.canInstall}{@render installBtn("ffmpeg")}{/if}
        </div>
      {/if}
    </section>

    <section>
      <h3 class="sect">Quality</h3>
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
            ? "4K comes as AV1/VP9 and may not play on every device."
            : "H.264, plays everywhere (YouTube offers it up to 1080p)."}
        </p>
      {/if}
    </section>

    <div class="card divide-y divide-line">
      {#if info?.playlist}
        <div class="row">
          <div class="min-w-0">
            <div>Playlist · {info.playlist.count} videos</div>
            <div class="truncate text-[11px] text-muted" title={info.playlist.title}>{info.playlist.title}</div>
          </div>
          <div class="flex shrink-0 items-center gap-2">
            <span class="text-[11px] text-muted">Download all</span>
            <button role="switch" aria-checked={allOfPlaylist} aria-label="Download all" onclick={() => (allOfPlaylist = !allOfPlaylist)} class="switch"><span></span></button>
          </div>
        </div>
      {/if}
      {#if kind === "video"}
        <div class="row">
          <span>Subtitles</span>
          <button role="switch" aria-checked={subtitles} aria-label="Subtitles" onclick={() => (subtitles = !subtitles)} class="switch shrink-0"><span></span></button>
        </div>
      {/if}
      <div class="row">
        <div class="min-w-0">
          <div>Subtitles from speech</div>
          <div class="truncate text-[11px] text-muted">
            {#if whisperTool && !whisperTool.path}Whisper is not installed (Settings, Engines){:else}Whisper, offline, saved as .srt{/if}
          </div>
        </div>
        <button role="switch" aria-checked={whisper && !!whisperTool?.path} aria-label="Subtitles from speech" disabled={!whisperTool?.path}
          onclick={() => (whisper = !whisper)} class="switch shrink-0"><span></span></button>
      </div>
      <div class="row">
        <span>Trim</span>
        <div class="flex shrink-0 items-center gap-1.5">
          <input bind:value={trimStart} placeholder="Start" aria-label="Trim start" class="field !w-[72px] text-center {badTime(trimStart) ? '!text-danger' : ''}" />
          <span class="text-muted">-</span>
          <input bind:value={trimEnd} placeholder="End" aria-label="Trim end" class="field !w-[72px] text-center {badTime(trimEnd) ? '!text-danger' : ''}" />
        </div>
      </div>
      <div class="row">
        <span>Then convert to</span>
        <select bind:value={convertTo} disabled={whisper && !!whisperTool?.path} class="field !w-[120px]" aria-label="Then convert to">
          <option value="">Keep {keep}</option>
          {#each targets as t (t)}<option value={t}>{t.toUpperCase()}</option>{/each}
        </select>
      </div>
    </div>

  {/if}

  {#if app.downloads.length}
    <section>
      <h3 class="sect">Downloads</h3>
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
                    {#if d.itemTotal && d.itemTotal > 1}<span>Item {d.itemIndex} of {d.itemTotal}</span>{/if}
                  {:else}
                    <span class={d.status === "error" ? "text-danger/80" : ""} title={d.message ?? ""}>{statusText(d.status)}</span>
                  {/if}
                  {#if d.convertTo}<span>then {d.convertTo.toUpperCase()}</span>{/if}
                </div>
              </div>
              {#if d.status === "running"}
                <button class="ico-btn" onclick={() => app.cancelDownload(d)} title="Cancel" aria-label="Cancel download"><X size={14} /></button>
              {:else}
                {#if d.status === "done" && d.path}
                  <button class="chip shrink-0" onclick={() => api.revealPath(d.path!).catch(() => {})}><FolderOpen size={11} />Open folder</button>
                {/if}
                <button class="ico-btn" onclick={() => app.removeDownload(d)} title="Remove" aria-label="Remove from list"><X size={14} /></button>
              {/if}
            </div>
            {#if d.status === "error" && d.message}
              <div class="mt-1 line-clamp-2 text-[11px] leading-snug text-danger/80" title={d.message}>{d.message}</div>
              {#if isExtractorError(d.message)}
                <button class="chip mt-1.5 !gap-1" disabled={app.updatingYtdlp} onclick={() => app.updateYtdlp(d)}>
                  {#if app.updatingYtdlp}<LoaderCircle size={11} class="animate-spin" />Updating…{:else}<RefreshCw size={11} />Update yt-dlp and retry{/if}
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

  <p class="px-1 text-[10.5px] text-muted">Only download content you have the rights to.</p>
</div>
</ToolLayout>

{#snippet installBtn(key: string)}
  <button onclick={() => app.install(key)} disabled={app.installing.includes(key)} class="btn-primary !h-7 !gap-1 !px-2.5 !text-[11.5px]">
    {#if app.installing.includes(key)}<LoaderCircle size={11} class="animate-spin" />{app.installing[0] === key ? "Installing…" : "Queued"}{:else}<Download size={11} />Install{/if}
  </button>
{/snippet}
