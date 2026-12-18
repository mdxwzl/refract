<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { Pause, Play, Undo2 } from "@lucide/svelte";
  import type { Snippet } from "svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import { formatBytes } from "./util";

  type Side = { path: string; bytes?: number | null };
  let {
    original,
    result = null,
    onrevert,
    video = $bindable(null),
    compact = false,
    range = null,
    trim,
  }: {
    compact?: boolean;
    original: Side;
    result?: Side | null;
    onrevert?: () => void;
    video?: HTMLVideoElement | null;
    /** selection to play within (Clip mode); when set, `trim` is shown over the original instead of the seek bar */
    range?: { start: number; end: number } | null;
    trim?: Snippet;
  } = $props();

  let which = $state<"original" | "result">("original");
  let src = $state("");
  const shown = $derived(which === "result" && result ? result : original);
  const ext = $derived(shown.path.split(".").pop()?.toLowerCase() ?? "");
  const isImg = $derived(["gif", "jpg", "jpeg", "png", "webp", "avif", "bmp", "svg"].includes(ext));
  const isVid = $derived(["mp4", "webm", "mkv", "mov", "m4v", "avi", "ogv"].includes(ext));

  let playing = $state(false);
  let cur = $state(0);
  let vdur = $state(0);
  let hover = $state(false);
  let seekBox = $state<HTMLDivElement | null>(null);
  const showTrim = $derived(!!trim && !!range && which === "original");
  const fmt = (s: number) => {
    const v = Number.isFinite(s) ? Math.max(0, s) : 0;
    return `${Math.floor(v / 60)}:${Math.floor(v % 60).toString().padStart(2, "0")}`;
  };
  const lim = $derived(showTrim && range ? range : null);
  function toggle() {
    const v = video;
    if (!v) return;
    if (!v.paused) return void v.pause();
    if (lim && (v.currentTime < lim.start || v.currentTime >= lim.end - 0.05)) v.currentTime = lim.start;
    else if (v.ended) v.currentTime = 0;
    void v.play();
  }
  let raf = 0;
  function tick() {
    const v = video;
    if (!v || v.paused) return;
    cur = v.currentTime;
    if (lim && v.currentTime >= lim.end - 0.02) {
      v.pause();
      v.currentTime = lim.end;
      return;
    }
    raf = requestAnimationFrame(tick);
  }
  $effect(() => {
    const v = video;
    if (!v) return;
    const onPlay = () => {
      playing = true;
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    };
    const onPause = () => {
      playing = false;
      cur = v.currentTime;
    };
    const onTime = () => {
      if (v.paused) cur = v.currentTime;
    };
    const onMeta = () => (vdur = v.duration);
    v.addEventListener("play", onPlay);
    v.addEventListener("pause", onPause);
    v.addEventListener("ended", onPause);
    v.addEventListener("seeked", onTime);
    v.addEventListener("timeupdate", onTime);
    v.addEventListener("loadedmetadata", onMeta);
    if (v.readyState >= 1) onMeta();
    return () => {
      cancelAnimationFrame(raf);
      v.removeEventListener("play", onPlay);
      v.removeEventListener("pause", onPause);
      v.removeEventListener("ended", onPause);
      v.removeEventListener("seeked", onTime);
      v.removeEventListener("timeupdate", onTime);
      v.removeEventListener("loadedmetadata", onMeta);
    };
  });
  function seekAt(ev: PointerEvent) {
    if (!video || !seekBox || !(vdur > 0)) return;
    const r = seekBox.getBoundingClientRect();
    video.currentTime = Math.min(Math.max((ev.clientX - r.left) / r.width, 0), 1) * vdur;
    cur = video.currentTime;
  }
  function seekDown(ev: PointerEvent) {
    ev.stopPropagation();
    seekAt(ev);
    const mv = (e: PointerEvent) => seekAt(e);
    const up = () => {
      window.removeEventListener("pointermove", mv);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", mv);
    window.addEventListener("pointerup", up);
  }
  function onKey(e: KeyboardEvent) {
    if (e.code !== "Space" || !isVid || !video || !video.isConnected) return;
    const el = e.target as HTMLElement | null;
    if (el && /^(INPUT|TEXTAREA|SELECT|BUTTON)$/.test(el.tagName)) return;
    if (el?.isContentEditable || el?.getAttribute("role") === "slider") return;
    e.preventDefault();
    toggle();
  }

  // a new result switches the preview to it; losing it goes back to the original
  $effect(() => {
    which = result ? "result" : "original";
  });
  $effect(() => {
    const p = shown.path;
    let stale = false;
    src = "";
    api
      .audioAllow(p)
      .catch(() => {})
      .then(() => {
        if (!stale) src = convertFileSrc(p);
      });
    return () => (stale = true);
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="card overflow-hidden p-0">
  <div class="pv-stage" class:compact>
    {#if !src}
      <span></span>
    {:else if isImg}
      <img {src} alt="" class="pv-media" class:compact draggable="false" />
    {:else if isVid}
      {#key src}
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <div class="pv-wrap" class:idle={playing && !hover} onpointerenter={() => (hover = true)} onpointerleave={() => (hover = false)}>
          <!-- svelte-ignore a11y_media_has_caption, a11y_click_events_have_key_events -->
          <video bind:this={video} {src} preload="metadata" class="pv-media" class:compact onclick={toggle}></video>
          <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
          <div class="pv-ov" onclick={(e) => e.stopPropagation()}>
            <div class="pv-row">
              <button class="pv-play" onclick={toggle} aria-label={playing ? t("video.trim.pause") : t("video.trim.play")}>
                {#if playing}<Pause size={13} />{:else}<Play size={13} />{/if}
              </button>
              <span class="tabular-nums">{fmt(cur)} / {fmt(vdur)}</span>
              <span class="flex-1"></span>
              {#if showTrim && range}<span class="pv-sel tabular-nums">{t("video.trim.selected", { time: fmt(Math.max(0, range.end - range.start)) })}</span>{/if}
            </div>
          </div>
        </div>
      {/key}
    {/if}
  </div>
  {#if isVid && src}
    <!-- the timeline sits under the picture, never over it -->
    <div class="pv-tl">
      {#if showTrim}
        {@render trim?.()}
      {:else}
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <div class="pv-seek" bind:this={seekBox} onpointerdown={seekDown}>
          <div class="pv-fill" style="width:{vdur > 0 ? (cur / vdur) * 100 : 0}%"></div>
        </div>
      {/if}
    </div>
  {/if}
  {#if result}
    <div class="flex items-center gap-2 border-t border-line px-3 py-2">
      <div class="seg seg-compact" role="group" aria-label={t("preview.compare")}>
        <button aria-pressed={which === "original"} onclick={() => (which = "original")}>
          {t("preview.original")}{#if original.bytes}{" · "}{formatBytes(original.bytes)}{/if}
        </button>
        <button aria-pressed={which === "result"} onclick={() => (which = "result")}>
          {t("preview.result")}{#if result.bytes}{" · "}{formatBytes(result.bytes)}{/if}
        </button>
      </div>
      <div class="flex-1"></div>
      <button class="chip" onclick={onrevert}><Undo2 size={13} />{t("preview.back")}</button>
    </div>
  {/if}
</div>

<style>
  /* letterbox: a lifted, palette-tinted surface instead of pure black */
  .pv-stage,
  .pv-wrap,
  .pv-media {
    --pv-bg: radial-gradient(120% 90% at 50% 40%, color-mix(in srgb, var(--accent) 10%, var(--surface-2)), color-mix(in srgb, var(--accent) 4%, var(--surface)));
  }
  .pv-stage {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 120px;
    max-height: 260px;
    background: var(--pv-bg);
  }
  .pv-stage.compact {
    min-height: 90px;
    max-height: none;
  }
  .pv-wrap {
    position: relative;
    display: flex;
    justify-content: center;
    width: 100%;
    max-width: 100%;
    border-radius: 10px 10px 0 0;
    overflow: hidden;
    background: var(--pv-bg);
  }
  .pv-media.compact {
    max-height: clamp(150px, 40vh, 520px);
  }
  @media (max-height: 500px) {
    .pv-media.compact {
      max-height: 32vh;
    }
  }
  .pv-media {
    display: block;
    max-width: 100%;
    max-height: 260px;
    object-fit: contain;
    background: var(--pv-bg);
    cursor: pointer;
  }
  .pv-ov {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    padding: 26px 8px 6px;
    background: linear-gradient(to top, rgb(0 0 0 / 0.7), rgb(0 0 0 / 0));
    color: #fff;
    font-size: 11.5px;
    transition: opacity 0.25s;
    cursor: default;
  }
  /* playing and the pointer is elsewhere: the controls get out of the way */
  .pv-wrap.idle .pv-ov {
    opacity: 0;
    pointer-events: none;
  }
  .pv-row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .pv-tl {
    padding: 6px 8px 7px;
  }
  .pv-play {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 999px;
    background: var(--accent);
    color: #fff;
  }
  .pv-sel {
    font-weight: 600;
    color: #fff;
  }
  .pv-seek {
    height: 12px;
    display: flex;
    align-items: center;
    cursor: pointer;
    touch-action: none;
    position: relative;
  }
  .pv-seek::before {
    content: "";
    position: absolute;
    left: 0;
    right: 0;
    height: 4px;
    border-radius: 2px;
    background: color-mix(in srgb, var(--fg) 14%, transparent);
  }
  .pv-fill {
    position: relative;
    height: 4px;
    border-radius: 2px;
    background: var(--accent);
  }
</style>
