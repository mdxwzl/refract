<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { ChevronLeft, ChevronRight, Maximize, Minimize, SquareSplitHorizontal, Pause, Play, Undo2, Volume, Volume1, Volume2, VolumeX } from "@lucide/svelte";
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
    compare = false,
  }: {
    /** offer a before/after slider over the picture once there is a result of the same kind */
    compare?: boolean;
    compact?: boolean;
    original: Side;
    result?: Side | null;
    onrevert?: () => void;
    video?: HTMLVideoElement | null;
    /** selection to play within (Clip mode); when set, `trim` is shown over the original instead of the seek bar */
    range?: { start: number; end: number } | null;
    trim?: Snippet;
  } = $props();

  let which = $state<"original" | "result" | "compare">("original");
  let src = $state("");
  const shown = $derived(which === "result" && result ? result : original);
  const kind = (p: string) => {
    const e = p.split(".").pop()?.toLowerCase() ?? "";
    return ["gif", "jpg", "jpeg", "png", "webp", "avif", "bmp"].includes(e) ? "img" : ["mp4", "webm", "mkv", "mov", "m4v"].includes(e) ? "vid" : "";
  };
  /** the slider works when original and result are both pictures or both videos */
  const canCompare = $derived(compare && !!result && !!kind(original.path) && kind(original.path) === kind(result.path));
  const comparing = $derived(which === "compare" && canCompare);

  // ---- before/after slider: the result is laid over the original and cut off left of the line
  let split = $state(50);
  let rsrc = $state("");
  let rvideo = $state<HTMLVideoElement | null>(null);
  let cmpBox = $state<HTMLElement | null>(null);
  $effect(() => {
    const p = comparing && result ? result.path : "";
    rsrc = "";
    if (!p) return;
    let stale = false;
    api
      .audioAllow(p)
      .catch(() => {})
      .then(() => {
        if (!stale) rsrc = convertFileSrc(p);
      });
    return () => (stale = true);
  });
  // ---- zoom (wheel, around the pointer) and pan (drag when zoomed)
  let z = $state(1);
  let tx = $state(0);
  let ty = $state(0);
  let zw = $state(1);
  let zh = $state(1);
  const zt = $derived(z > 1 ? `transform:translate(${tx}px,${ty}px) scale(${z});transform-origin:0 0` : "");
  /** where the divider falls on the (zoomed) picture, in its own percent */
  const clipPct = $derived(Math.min(100, Math.max(0, ((split / 100) * zw - tx) / z / Math.max(zw, 1) * 100)));
  function clampPan() {
    tx = Math.min(0, Math.max(zw - zw * z, tx));
    ty = Math.min(0, Math.max(zh - zh * z, ty));
  }
  function zoomAt(px: number, py: number, nz: number) {
    nz = Math.min(8, Math.max(1, nz));
    tx = px - ((px - tx) * nz) / z;
    ty = py - ((py - ty) * nz) / z;
    z = nz;
    clampPan();
  }
  function resetZoom() {
    z = 1;
    tx = 0;
    ty = 0;
  }
  $effect(() => {
    const box = cmpBox;
    if (!box) return;
    const wheel = (e: WheelEvent) => {
      e.preventDefault();
      const r = box.getBoundingClientRect();
      zoomAt(e.clientX - r.left, e.clientY - r.top, z * Math.exp(-e.deltaY * 0.0015));
    };
    box.addEventListener("wheel", wheel, { passive: false });
    return () => box.removeEventListener("wheel", wheel);
  });
  // a new file starts unzoomed
  $effect(() => {
    void original.path;
    resetZoom();
  });
  /** drag pans when zoomed; a plain click plays/pauses a video or moves the divider on a picture */
  function boxDown(ev: PointerEvent) {
    if (ev.button !== 0) return;
    const sx = ev.clientX;
    const sy = ev.clientY;
    const ox = tx;
    const oy = ty;
    let moved = false;
    const mv = (e: PointerEvent) => {
      if (!moved && Math.hypot(e.clientX - sx, e.clientY - sy) < 4) return;
      moved = true;
      if (z > 1) {
        tx = ox + e.clientX - sx;
        ty = oy + e.clientY - sy;
        clampPan();
      } else if (comparing) splitAt(e);
    };
    const up = (e: PointerEvent) => {
      window.removeEventListener("pointermove", mv);
      window.removeEventListener("pointerup", up);
      if (moved) return;
      if (isVid) toggle();
      else if (comparing) splitAt(e);
    };
    window.addEventListener("pointermove", mv);
    window.addEventListener("pointerup", up);
  }
  function boxDbl(ev: MouseEvent) {
    if (isVid) return; // two clicks already played and paused
    if (z > 1) return resetZoom();
    const r = (ev.currentTarget as HTMLElement).getBoundingClientRect();
    zoomAt(ev.clientX - r.left, ev.clientY - r.top, 2.5);
  }

  // ---- fullscreen: the preview covers the window and the window covers the screen
  let fs = $state(false);
  function toggleFs() {
    fs = !fs;
    getCurrentWindow().setFullscreen(fs).catch(() => {});
  }
  $effect(() => () => {
    if (fs) getCurrentWindow().setFullscreen(false).catch(() => {});
  });
  /** while fullscreen the card lives at the end of <body>, out of any scrolling or transformed parent */
  // Esc leaves fullscreen first (caught before the app's own Esc, which would leave the view)
  $effect(() => {
    if (!fs) return;
    const esc = (e: KeyboardEvent) => {
      if (e.key !== "Escape") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      toggleFs();
    };
    window.addEventListener("keydown", esc, true);
    return () => window.removeEventListener("keydown", esc, true);
  });
  function portal(node: HTMLElement, on: boolean) {
    const mark = document.createComment("preview");
    const move = (v: boolean) => {
      const wasPlaying = !!video && !video.paused;
      if (v && node.parentNode !== document.body) {
        node.before(mark);
        document.body.appendChild(node);
      } else if (!v && mark.parentNode) {
        mark.replaceWith(node);
      }
      if (wasPlaying) void video?.play().catch(() => {});
    };
    move(on);
    return {
      update: move,
      destroy() {
        if (mark.parentNode) mark.remove();
        if (node.parentNode === document.body) node.remove();
      },
    };
  }

  function splitAt(ev: PointerEvent) {
    if (!cmpBox) return;
    const r = cmpBox.getBoundingClientRect();
    split = Math.min(Math.max(((ev.clientX - r.left) / r.width) * 100, 0), 100);
  }
  function splitDown(ev: PointerEvent) {
    ev.stopPropagation();
    ev.preventDefault();
    splitAt(ev);
    const mv = (e: PointerEvent) => splitAt(e);
    const up = () => {
      window.removeEventListener("pointermove", mv);
      window.removeEventListener("pointerup", up);
    };
    window.addEventListener("pointermove", mv);
    window.addEventListener("pointerup", up);
  }
  function splitKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 10 : 2;
    if (e.key === "ArrowLeft") split = Math.max(0, split - step);
    else if (e.key === "ArrowRight") split = Math.min(100, split + step);
    else return;
    e.preventDefault();
  }
  // the result video follows the original: same play state, same time
  $effect(() => {
    const v = video;
    const r = rvideo;
    if (!v || !r) return;
    const sync = () => {
      if (Math.abs(r.currentTime - v.currentTime) > 0.12) r.currentTime = v.currentTime;
    };
    const play = () => {
      sync();
      void r.play().catch(() => {});
    };
    const pause = () => {
      r.pause();
      r.currentTime = v.currentTime;
    };
    r.muted = true;
    sync();
    if (!v.paused) play();
    v.addEventListener("play", play);
    v.addEventListener("pause", pause);
    v.addEventListener("seeked", sync);
    v.addEventListener("timeupdate", sync);
    return () => {
      v.removeEventListener("play", play);
      v.removeEventListener("pause", pause);
      v.removeEventListener("seeked", sync);
      v.removeEventListener("timeupdate", sync);
    };
  });
  const ext = $derived(shown.path.split(".").pop()?.toLowerCase() ?? "");
  const isImg = $derived(["gif", "jpg", "jpeg", "png", "webp", "avif", "bmp", "svg"].includes(ext));
  const isVid = $derived(["mp4", "webm", "mkv", "mov", "m4v", "avi", "ogv"].includes(ext));

  let playing = $state(false);
  let cur = $state(0);
  let vdur = $state(0);
  let hover = $state(false);
  // volume and mute are remembered across files and sessions
  let volume = $state(Math.min(1, Math.max(0, Number(localStorage.getItem("refract.volume") ?? 1)) || 0));
  let muted = $state(localStorage.getItem("refract.muted") === "1");
  $effect(() => {
    if (!video) return;
    video.volume = volume;
    video.muted = muted || volume === 0;
  });
  $effect(() => {
    localStorage.setItem("refract.volume", String(volume));
    localStorage.setItem("refract.muted", muted ? "1" : "0");
  });
  const silent = $derived(muted || volume === 0);
  function toggleMute() {
    if (silent && volume === 0) volume = 0.5;
    muted = !silent;
  }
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
    split = 50;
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

{#snippet view(vid: boolean)}
  <!-- the picture (and, when comparing, the result over it), zoomable with the wheel and pannable by dragging -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="cmp" class:zoomed={z > 1} bind:this={cmpBox} bind:clientWidth={zw} bind:clientHeight={zh} onpointerdown={boxDown} ondblclick={boxDbl}>
    {#if vid}
      <!-- svelte-ignore a11y_media_has_caption -->
      <video bind:this={video} {src} preload="metadata" class="pv-media" class:compact style={zt}></video>
      {#if comparing && rsrc}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video bind:this={rvideo} src={rsrc} preload="auto" muted class="cmp-top" style="{zt};clip-path:inset(0 0 0 {clipPct}%)" aria-hidden="true"></video>
      {/if}
    {:else}
      <img {src} alt={t("preview.original")} class="pv-media" class:compact draggable="false" style={zt} />
      {#if comparing && rsrc}<img src={rsrc} alt={t("preview.result")} class="cmp-top" draggable="false" style="{zt};clip-path:inset(0 0 0 {clipPct}%)" />{/if}
    {/if}
    {#if comparing}
      <span class="cmp-tag l">{t("preview.original")}{#if original.bytes}{" · "}{formatBytes(original.bytes)}{/if}</span>
      <span class="cmp-tag r">{t("preview.result")}{#if result?.bytes}{" · "}{formatBytes(result.bytes)}{/if}</span>
      <div
        class="cmp-line"
        style="left:{split}%"
        role="slider"
        tabindex="0"
        aria-label={t("preview.slider")}
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={Math.round(split)}
        onpointerdown={splitDown}
        onkeydown={splitKey}
      >
        <span class="cmp-knob"><ChevronLeft size={11} strokeWidth={2.5} /><ChevronRight size={11} strokeWidth={2.5} /></span>
      </div>
    {/if}
    {#if z > 1}
      <button class="pv-zoom" onpointerdown={(e) => e.stopPropagation()} onclick={resetZoom} title={t("preview.zoom_reset")}>{Math.round(z * 100)} %</button>
    {/if}
    {#if !vid}
      <button class="pv-fsbtn" onpointerdown={(e) => e.stopPropagation()} onclick={toggleFs} title={fs ? t("preview.fullscreen_exit") : t("preview.fullscreen")} aria-label={fs ? t("preview.fullscreen_exit") : t("preview.fullscreen")}>
        {#if fs}<Minimize size={14} />{:else}<Maximize size={14} />{/if}
      </button>
    {/if}
  </div>
{/snippet}

<div class="card overflow-hidden p-0" class:pv-full={fs} use:portal={fs}>
  <div class="pv-stage" class:compact>
    {#if !src}
      <span></span>
    {:else if isImg}
      {@render view(false)}
    {:else if isVid}
      {#key src}
        <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
        <div class="pv-wrap" class:idle={playing && !hover} onpointerenter={() => (hover = true)} onpointerleave={() => (hover = false)}>
          {@render view(true)}
          <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
          <div class="pv-ov" onclick={(e) => e.stopPropagation()}>
            <div class="pv-row">
              <button class="pv-play" onclick={toggle} aria-label={playing ? t("video.trim.pause") : t("video.trim.play")}>
                {#if playing}<Pause size={13} />{:else}<Play size={13} />{/if}
              </button>
              <span class="tabular-nums">{fmt(cur)} / {fmt(vdur)}</span>
              <div class="pv-vol">
                <button class="pv-mute" onclick={toggleMute} aria-label={silent ? t("video.unmute") : t("video.mute")} title={silent ? t("video.unmute") : t("video.mute")}>
                  {#if silent}<VolumeX size={15} />{:else if volume < 0.34}<Volume size={15} />{:else if volume < 0.67}<Volume1 size={15} />{:else}<Volume2 size={15} />{/if}
                </button>
                <input
                  type="range"
                  min="0"
                  max="1"
                  step="0.01"
                  value={silent ? 0 : volume}
                  oninput={(e) => { volume = Number(e.currentTarget.value); muted = false; }}
                  aria-label={t("video.volume")}
                  style="--v:{(silent ? 0 : volume) * 100}%"
                />
              </div>
              <span class="flex-1"></span>
              {#if showTrim && range}<span class="pv-sel tabular-nums">{t("video.trim.selected", { time: fmt(Math.max(0, range.end - range.start)) })}</span>{/if}
              <button class="pv-mute" onclick={toggleFs} title={fs ? t("preview.fullscreen_exit") : t("preview.fullscreen")} aria-label={fs ? t("preview.fullscreen_exit") : t("preview.fullscreen")}>
                {#if fs}<Minimize size={15} />{:else}<Maximize size={15} />{/if}
              </button>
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
      <div class="seg seg-compact pv-seg" role="group" aria-label={t("preview.compare")}>
        <button aria-pressed={which === "original"} onclick={() => (which = "original")}>
          {t("preview.original")}{#if original.bytes && !canCompare}{" · "}{formatBytes(original.bytes)}{/if}
        </button>
        <button aria-pressed={which === "result"} onclick={() => (which = "result")}>
          {t("preview.result")}{#if result.bytes && !canCompare}{" · "}{formatBytes(result.bytes)}{/if}
        </button>
      </div>
      {#if canCompare}
        <button class="chip" class:is-on={comparing} aria-pressed={comparing} onclick={() => (which = comparing ? "result" : "compare")} title={t("preview.slider_hint")}>
          <SquareSplitHorizontal size={13} />{t("preview.side_by_side")}
        </button>
      {/if}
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
  .pv-vol {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .pv-mute {
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    border-radius: 6px;
    color: #fff;
    opacity: 0.9;
  }
  .pv-mute:hover {
    opacity: 1;
    background: rgb(255 255 255 / 0.12);
  }
  .pv-vol input {
    appearance: none;
    width: 0;
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, #fff var(--v), rgb(255 255 255 / 0.3) var(--v));
    cursor: pointer;
    opacity: 0;
    transition: width 0.18s, opacity 0.18s;
  }
  /* the slider slides out next to the speaker on hover or keyboard focus */
  .pv-vol:hover input,
  .pv-vol:focus-within input {
    width: 72px;
    opacity: 1;
  }
  .pv-vol input::-webkit-slider-thumb {
    appearance: none;
    width: 11px;
    height: 11px;
    border-radius: 999px;
    background: #fff;
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.4);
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
  /* the view switch keeps its labels whole */
  .pv-seg > button {
    flex: none;
    padding: 0 10px;
  }
  .chip.is-on {
    color: var(--fg);
    background: color-mix(in srgb, var(--accent) 16%, var(--surface-2));
    box-shadow: inset 0 0 0 1px rgb(var(--acc-rgb) / 0.5);
  }
  /* ---- before/after slider ---- */
  .cmp {
    position: relative;
    display: block;
    max-width: 100%;
    line-height: 0;
    user-select: none;
  }
  .cmp {
    overflow: hidden;
    touch-action: none;
  }
  .cmp.zoomed {
    cursor: grab;
  }
  .cmp.zoomed:active {
    cursor: grabbing;
  }
  .cmp .pv-media {
    cursor: inherit;
  }
  .pv-zoom {
    position: absolute;
    bottom: 8px;
    left: 50%;
    transform: translateX(-50%);
    padding: 3px 9px;
    border-radius: 999px;
    background: rgb(0 0 0 / 0.6);
    color: #fff;
    font-size: 11px;
    font-weight: 600;
    line-height: 1.4;
  }
  .pv-fsbtn {
    position: absolute;
    right: 8px;
    bottom: 8px;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
    opacity: 0;
    transition: opacity 0.18s;
  }
  .cmp:hover .pv-fsbtn,
  .pv-fsbtn:focus-visible,
  .pv-full .pv-fsbtn {
    opacity: 1;
  }
  /* ---- fullscreen ---- */
  .pv-full {
    position: fixed;
    inset: 0;
    z-index: 300;
    display: flex;
    flex-direction: column;
    border-radius: 0 !important;
    background: var(--bg);
  }
  .pv-full .pv-stage {
    flex: 1;
    min-height: 0;
    max-height: none;
    background: var(--bg);
  }
  .pv-full .pv-wrap {
    height: 100%;
    align-items: center;
    border-radius: 0;
    background: transparent;
  }
  .pv-full .pv-media {
    max-height: calc(100vh - 110px);
    background: transparent;
  }
  .cmp-top {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: contain;
    pointer-events: none;
  }
  .cmp-line {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 24px;
    margin-left: -12px;
    cursor: ew-resize;
    touch-action: none;
    outline: none;
  }
  .cmp-line::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: 11px;
    width: 2px;
    background: #fff;
    box-shadow: 0 0 4px rgb(0 0 0 / 0.45);
  }
  .cmp-knob {
    position: absolute;
    top: 50%;
    left: 50%;
    display: flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    margin: -15px 0 0 -15px;
    border-radius: 999px;
    background: #fff;
    color: #111827;
    box-shadow: 0 2px 8px rgb(0 0 0 / 0.35);
  }
  .cmp-line:focus-visible .cmp-knob {
    box-shadow: 0 0 0 3px rgb(var(--acc-rgb) / 0.6), 0 2px 8px rgb(0 0 0 / 0.35);
  }
  .cmp-tag {
    position: absolute;
    top: 8px;
    padding: 3px 7px;
    border-radius: 6px;
    background: rgb(0 0 0 / 0.55);
    color: #fff;
    font-size: 10.5px;
    font-weight: 500;
    line-height: 1.3;
    pointer-events: none;
  }
  .cmp-tag.l {
    left: 8px;
  }
  .cmp-tag.r {
    right: 8px;
  }
</style>
