<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { Pause, Play } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import { untrack } from "svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import type { AudioPeaks } from "./types";
  import Waveform from "./Waveform.svelte";

  /**
   * Waveform plus transport: play/pause (Space), click or drag to seek, current time / duration.
   * Switching `path` keeps the position (and keeps playing), which is what makes A/B listening work.
   */
  let {
    path,
    sel = null,
    onsel,
    fades = null,
    onfade,
    marks = [],
    extra,
  }: {
    path: string;
    sel?: { start: number; end: number } | null;
    onsel?: (start: number, end: number) => void;
    fades?: { fin: number; fout: number } | null;
    onfade?: (fin: number, fout: number) => void;
    marks?: number[];
    extra?: Snippet;
  } = $props();

  let audio = $state<HTMLAudioElement>();
  let peaks = $state<AudioPeaks | null>(null);
  let loading = $state(false);
  let time = $state(0);
  let playing = $state(false);
  let adur = $state(0);
  let playErr = $state(false);
  const duration = $derived(peaks?.duration ?? adur);

  let seq = 0;
  let peakId = "";
  let pending: { t: number; play: boolean } | null = null;
  let triedPreview = false;

  // waveform
  $effect(() => {
    const p = path;
    if (peakId) api.cancelJob(peakId);
    const id = `peaks-${++seq}-${Date.now()}`;
    peakId = id;
    loading = true;
    api
      .audioPeaks(id, p, 1600)
      .then((r) => {
        if (peakId === id) {
          peaks = r;
          loading = false;
        }
      })
      .catch(() => {
        if (peakId === id) {
          peaks = null;
          loading = false;
        }
      });
    return () => {
      if (peakId === id) api.cancelJob(id);
    };
  });

  // playback source
  $effect(() => {
    const p = path;
    const a = audio;
    if (!a) return;
    pending = { t: untrack(() => time), play: untrack(() => playing) };
    triedPreview = false;
    playErr = false;
    api
      .audioAllow(p)
      .then(() => {
        if (p !== path) return;
        a.src = convertFileSrc(p);
        a.load();
      })
      .catch(() => (playErr = true));
  });
  $effect(() => {
    const a = audio;
    return () => a?.pause();
  });

  function onmeta() {
    if (!audio) return;
    adur = Number.isFinite(audio.duration) ? audio.duration : 0;
    if (pending) {
      const d = adur || Infinity;
      if (pending.t > 0) audio.currentTime = Math.min(pending.t, Math.max(0, d - 0.05));
      if (pending.play) void audio.play().catch(() => {});
      pending = null;
    }
  }
  async function onerror() {
    if (!audio || !audio.src || triedPreview) {
      playErr = true;
      return;
    }
    // the webview can't decode this one: play a WAV copy instead
    triedPreview = true;
    const p = path;
    try {
      const wav = await api.audioPreview(`preview-${Date.now()}`, p);
      if (p !== path || !audio) return;
      audio.src = convertFileSrc(wav);
      audio.load();
    } catch {
      playErr = true;
    }
  }

  // 60 fps playhead while playing
  $effect(() => {
    if (!playing) return;
    let raf = 0;
    const tick = () => {
      if (audio) time = audio.currentTime;
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  });

  function seek(tt: number) {
    if (!audio) return;
    const v = Math.min(Math.max(0, tt), duration || tt);
    time = v;
    try {
      audio.currentTime = v;
    } catch {
      /* not loaded yet */
    }
  }
  function toggle() {
    if (!audio || playErr) return;
    if (audio.paused) {
      if (duration && audio.currentTime >= duration - 0.05) seek(0);
      void audio.play().catch(() => (playErr = true));
    } else audio.pause();
  }

  function onkey(e: KeyboardEvent) {
    if (e.code !== "Space" || e.ctrlKey || e.metaKey || e.altKey) return;
    const el = e.target as HTMLElement | null;
    if (el && (/^(INPUT|TEXTAREA|SELECT)$/.test(el.tagName) || el.isContentEditable)) return;
    // keep a focused button from also "clicking" on Space
    e.preventDefault();
    if (e.type === "keydown" && !e.repeat) toggle();
  }

  const fmt = (s: number) => {
    const v = Math.max(0, s);
    const m = Math.floor(v / 60);
    const sec = v - m * 60;
    const h = Math.floor(m / 60);
    const body = `${String(h ? m % 60 : m).padStart(h ? 2 : 1, "0")}:${sec.toFixed(1).padStart(4, "0")}`;
    return h ? `${h}:${body}` : body;
  };
</script>

<svelte:window onkeydown={onkey} onkeyup={onkey} />

<audio
  bind:this={audio}
  preload="auto"
  onloadedmetadata={onmeta}
  onerror={onerror}
  onplay={() => (playing = true)}
  onpause={() => {
    playing = false;
    if (audio) time = audio.currentTime;
  }}
  onended={() => {
    playing = false;
    if (audio) time = audio.currentTime;
  }}
  onseeked={() => {
    if (audio && !playing) time = audio.currentTime;
  }}
></audio>

<div class="space-y-2">
  <Waveform
    peaks={peaks?.peaks ?? null}
    {duration}
    {time}
    {loading}
    {sel}
    {onsel}
    {fades}
    {onfade}
    {marks}
    onseek={seek}
    startLabel={t("common.start")}
    endLabel={t("common.end")}
    fadeInLabel={t("audio.fade_in")}
    fadeOutLabel={t("audio.fade_out")}
  />
  <div class="flex flex-wrap items-center gap-x-3 gap-y-1.5">
    <button
      class="ap-play"
      onclick={toggle}
      disabled={playErr}
      title="{playing ? t('audio.pause') : t('audio.play')} (Space)"
      aria-label={playing ? t("audio.pause") : t("audio.play")}
    >
      {#if playing}<Pause size={15} fill="currentColor" />{:else}<Play size={15} fill="currentColor" class="ml-px" />{/if}
    </button>
    <span class="text-[12.5px] tabular-nums"><span class="font-medium">{fmt(time)}</span><span class="text-muted">&nbsp;/ {duration ? fmt(duration) : "–:––"}</span></span>
    {#if playErr}<span class="text-[11px] text-danger">{t("audio.cant_play")}</span>{/if}
    <div class="ml-auto flex flex-wrap items-center gap-1.5">{@render extra?.()}</div>
  </div>
</div>

<style>
  .ap-play {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 32px;
    height: 32px;
    flex: none;
    border-radius: 50%;
    color: var(--accent-fg);
    background: var(--accent);
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 0.28),
      0 2px 10px var(--accent-glow);
    transition:
      transform 0.12s,
      filter 0.12s;
  }
  .ap-play:hover:not(:disabled) {
    filter: brightness(1.1);
    transform: scale(1.06);
  }
  .ap-play:active:not(:disabled) {
    transform: scale(0.96);
  }
  .ap-play:disabled {
    opacity: 0.4;
  }
</style>
