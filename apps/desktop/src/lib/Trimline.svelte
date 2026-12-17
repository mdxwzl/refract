<script lang="ts">
  import { GripVertical } from "@lucide/svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";

  let {
    path,
    duration,
    video,
    start,
    end,
    disabled = false,
    onchange,
  }: {
    path: string;
    duration: number;
    video: HTMLVideoElement | null;
    start: number;
    end: number;
    disabled?: boolean;
    onchange: (s: number, e: number) => void;
  } = $props();

  const HW = 14; // handle width
  const MIN = 0.1;
  let box = $state<HTMLDivElement | null>(null);
  let width = $state(0);
  let thumbs = $state<string[]>([]);
  let drag = $state<"s" | "e" | "p" | null>(null);
  let cur = $state(0);

  const usable = $derived(Math.max(1, width - HW * 2));
  const x = (sec: number) => HW + (Math.min(Math.max(sec, 0), duration) / duration) * usable;
  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);
  const fmt = (sec: number) => {
    const m = Math.floor(sec / 60);
    const s = sec - m * 60;
    return `${m}:${s.toFixed(2).padStart(5, "0")}`;
  };

  $effect(() => {
    const p = path;
    const d = duration;
    thumbs = [];
    if (!p || !(d > 0)) return;
    let stale = false;
    api
      .videoThumbs(p, d, 10)
      .then((r) => !stale && (thumbs = r))
      .catch(() => {});
    return () => (stale = true);
  });

  function secAt(clientX: number) {
    const r = box!.getBoundingClientRect();
    return clamp(((clientX - r.left - HW) / usable) * duration, 0, duration);
  }
  function seek(sec: number) {
    if (video && Number.isFinite(sec)) video.currentTime = sec;
    cur = sec;
  }
  function begin(which: "s" | "e" | "p", ev: PointerEvent) {
    if (disabled) return;
    ev.preventDefault();
    ev.stopPropagation();
    video?.pause();
    drag = which;
    move(ev);
    const mv = (e: PointerEvent) => move(e);
    const up = () => {
      drag = null;
      window.removeEventListener("pointermove", mv);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
    window.addEventListener("pointermove", mv);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  }
  function move(ev: PointerEvent) {
    const sec = secAt(ev.clientX);
    if (drag === "s") {
      const v = Math.min(sec, end - MIN);
      onchange(Math.max(0, v), end);
      seek(Math.max(0, v));
    } else if (drag === "e") {
      const v = Math.max(sec, start + MIN);
      onchange(start, Math.min(duration, v));
      seek(Math.min(duration, v));
    } else if (drag === "p") seek(sec);
  }
  function key(which: "s" | "e", ev: KeyboardEvent) {
    const step = ev.shiftKey ? 1 : 0.1;
    const dir = ev.key === "ArrowLeft" || ev.key === "ArrowDown" ? -1 : ev.key === "ArrowRight" || ev.key === "ArrowUp" ? 1 : 0;
    if (!dir || disabled) return;
    ev.preventDefault();
    if (which === "s") {
      const v = clamp(start + dir * step, 0, end - MIN);
      onchange(v, end);
      seek(v);
    } else {
      const v = clamp(end + dir * step, start + MIN, duration);
      onchange(start, v);
      seek(v);
    }
  }

  // the playhead follows the video (play / pause live in the preview overlay)
  let raf = 0;
  function tick() {
    if (!video || video.paused) return;
    cur = video.currentTime;
    raf = requestAnimationFrame(tick);
  }
  $effect(() => {
    const v = video;
    if (!v) return;
    const upd = () => {
      if (v.paused) cur = v.currentTime;
    };
    const onPlay = () => {
      cancelAnimationFrame(raf);
      raf = requestAnimationFrame(tick);
    };
    v.addEventListener("seeked", upd);
    v.addEventListener("timeupdate", upd);
    v.addEventListener("play", onPlay);
    return () => {
      v.removeEventListener("seeked", upd);
      v.removeEventListener("timeupdate", upd);
      v.removeEventListener("play", onPlay);
      cancelAnimationFrame(raf);
    };
  });
</script>

<div class="tl">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="tl-box" bind:this={box} bind:clientWidth={width} onpointerdown={(e) => begin("p", e)} class:off={disabled}>
    <div class="tl-strip" style="left:{HW}px;right:{HW}px">
      {#each thumbs as src, i (i)}
        <img {src} alt="" draggable="false" />
      {/each}
    </div>
    <div class="tl-dim" style="left:{HW}px;width:{x(start) - HW}px"></div>
    <div class="tl-dim" style="left:{x(end)}px;right:{HW}px"></div>
    <div class="tl-frame" style="left:{x(start)}px;width:{Math.max(0, x(end) - x(start))}px"></div>
    <div class="tl-head" style="left:{x(cur)}px"></div>
    {#each [["s", x(start) - HW, start], ["e", x(end), end]] as [w, left, val] (w)}
      <div
        class="tl-handle {w === 's' ? 'l' : 'r'}"
        class:on={drag === w}
        style="left:{left}px"
        role="slider"
        tabindex={disabled ? -1 : 0}
        aria-label={w === "s" ? t("common.start") : t("common.end")}
        aria-valuemin={0}
        aria-valuemax={duration}
        aria-valuenow={val as number}
        data-handle={w}
        onpointerdown={(e) => begin(w as "s" | "e", e)}
        onkeydown={(e) => key(w as "s" | "e", e)}
      >
        <GripVertical size={12} strokeWidth={2.5} />
        {#if drag === w}<span class="tl-tip tabular-nums">{fmt(val as number)}</span>{/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .tl-box {
    position: relative;
    height: 44px;
    margin-top: 16px;
    cursor: pointer;
    touch-action: none;
    user-select: none;
    border-radius: 10px;
  }
  .tl-box.off {
    opacity: 0.6;
    pointer-events: none;
  }
  .tl-strip {
    position: absolute;
    top: 0;
    bottom: 0;
    display: flex;
    overflow: hidden;
    background: color-mix(in srgb, var(--fg) 8%, var(--bg));
  }
  .tl-strip img {
    flex: 1 1 0;
    min-width: 0;
    height: 100%;
    object-fit: cover;
    pointer-events: none;
  }
  .tl-dim {
    position: absolute;
    top: 0;
    bottom: 0;
    background: color-mix(in srgb, var(--bg) 72%, transparent);
    pointer-events: none;
  }
  .tl-frame {
    position: absolute;
    top: 0;
    bottom: 0;
    border-top: 3px solid var(--accent);
    border-bottom: 3px solid var(--accent);
    pointer-events: none;
  }
  .tl-head {
    position: absolute;
    top: -4px;
    bottom: -4px;
    width: 2px;
    margin-left: -1px;
    background: #fff;
    box-shadow: 0 0 0 1px rgb(0 0 0 / 0.45);
    border-radius: 2px;
    pointer-events: none;
    z-index: 2;
  }
  .tl-handle {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 14px;
    display: grid;
    place-items: center;
    background: var(--accent);
    color: #fff;
    cursor: ew-resize;
    z-index: 3;
    outline: none;
  }
  .tl-handle.l {
    border-radius: 9px 0 0 9px;
  }
  .tl-handle.r {
    border-radius: 0 9px 9px 0;
  }
  .tl-handle:focus-visible,
  .tl-handle.on {
    background: var(--acc-hi, var(--accent));
    box-shadow: 0 0 0 2px color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .tl-tip {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 50%;
    transform: translateX(-50%);
    padding: 2px 6px;
    border-radius: 6px;
    background: var(--fg);
    color: var(--bg);
    font-size: 11px;
    white-space: nowrap;
    pointer-events: none;
  }
</style>
