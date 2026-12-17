<script lang="ts">
  import { LoaderCircle } from "@lucide/svelte";

  /**
   * The track as a waveform with a playhead you can click or drag. Optional overlays for the audio tools:
   * a trim selection with draggable handles, fade ramps (draggable) and split markers.
   */
  let {
    peaks,
    duration,
    time = 0,
    loading = false,
    sel = null,
    onsel,
    fades = null,
    onfade,
    marks = [],
    onseek,
    startLabel = "Start",
    endLabel = "End",
    fadeInLabel = "Fade in",
    fadeOutLabel = "Fade out",
  }: {
    peaks: number[] | null;
    duration: number;
    time?: number;
    loading?: boolean;
    /** trim selection in seconds; shows two handles */
    sel?: { start: number; end: number } | null;
    onsel?: (start: number, end: number) => void;
    /** fade ramp lengths in seconds */
    fades?: { fin: number; fout: number } | null;
    onfade?: (fin: number, fout: number) => void;
    /** vertical markers (split points), in seconds */
    marks?: number[];
    onseek?: (t: number) => void;
    startLabel?: string;
    endLabel?: string;
    fadeInLabel?: string;
    fadeOutLabel?: string;
  } = $props();

  const MIN_SEL = 0.1;
  let box = $state<HTMLDivElement>();
  let cv = $state<HTMLCanvasElement>();
  let w = $state(0);
  let h = $state(0);
  let dragging = $state<"seek" | "start" | "end" | "fin" | "fout" | null>(null);

  $effect(() => {
    if (!box) return;
    const ro = new ResizeObserver(() => {
      w = box!.clientWidth;
      h = box!.clientHeight;
    });
    ro.observe(box);
    return () => ro.disconnect();
  });

  const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
  const pct = (t: number) => (duration > 0 ? clamp(t / duration, 0, 1) * 100 : 0);
  const round = (v: number, step: number) => Math.round(v / step) * step;

  function draw() {
    if (!cv || !w || !h) return;
    const dpr = window.devicePixelRatio || 1;
    const W = Math.round(w * dpr);
    const H = Math.round(h * dpr);
    if (cv.width !== W || cv.height !== H) {
      cv.width = W;
      cv.height = H;
    }
    const g = cv.getContext("2d");
    if (!g) return;
    g.clearRect(0, 0, W, H);
    const cs = getComputedStyle(cv);
    const accent = cs.getPropertyValue("--accent").trim() || "#7c5cff";
    const muted = cs.getPropertyValue("--muted").trim() || "#888";
    const mid = H / 2;
    // center line
    g.fillStyle = muted;
    g.globalAlpha = 0.35;
    g.fillRect(0, Math.round(mid), W, Math.max(1, Math.round(dpr)));
    g.globalAlpha = 1;
    if (!peaks || peaks.length < 2 || duration <= 0) return;
    const nb = peaks.length / 2;
    const scale = mid * 0.94;
    const s0 = sel ? (sel.start / duration) * W : 0;
    const s1 = sel ? (sel.end / duration) * W : W;
    const colW = Math.max(1, Math.round(dpr));
    for (let x = 0; x < W; x += colW) {
      const a = Math.floor((x / W) * nb);
      const b = Math.max(a + 1, Math.ceil(((x + colW) / W) * nb));
      let lo = 0;
      let hi = 0;
      for (let i = a; i < b && i < nb; i++) {
        if (peaks[i * 2] < lo) lo = peaks[i * 2];
        if (peaks[i * 2 + 1] > hi) hi = peaks[i * 2 + 1];
      }
      const y0 = mid - hi * scale;
      const y1 = mid - lo * scale;
      const inside = x + colW / 2 >= s0 && x + colW / 2 <= s1;
      g.fillStyle = inside ? accent : muted;
      g.globalAlpha = inside ? 0.95 : 0.4;
      g.fillRect(x, y0, colW, Math.max(colW, y1 - y0));
    }
    g.globalAlpha = 1;
  }
  $effect(() => {
    // redraw when any input changes
    void [peaks, duration, sel?.start, sel?.end, w, h];
    draw();
  });
  // the palette (and light/dark) can change under us
  $effect(() => {
    const mo = new MutationObserver(() => draw());
    mo.observe(document.documentElement, { attributes: true });
    return () => mo.disconnect();
  });

  function timeAt(e: PointerEvent): number {
    const r = box!.getBoundingClientRect();
    return clamp((e.clientX - r.left) / Math.max(1, r.width), 0, 1) * duration;
  }

  /** Follow the pointer on the window until it is released (works whether or not capture is granted). */
  function track(kind: NonNullable<typeof dragging>, onmove: (e: PointerEvent) => void) {
    dragging = kind;
    const up = () => {
      window.removeEventListener("pointermove", onmove);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
      dragging = null;
    };
    window.addEventListener("pointermove", onmove);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
  }

  function down(e: PointerEvent) {
    if (!duration || e.button !== 0) return;
    onseek?.(timeAt(e));
    track("seek", (ev) => onseek?.(timeAt(ev)));
  }

  function setStart(v: number) {
    if (!sel) return;
    onsel?.(round(clamp(v, 0, sel.end - MIN_SEL), 0.01), sel.end);
  }
  function setEnd(v: number) {
    if (!sel) return;
    onsel?.(sel.start, round(clamp(v, sel.start + MIN_SEL, duration), 0.01));
  }
  function setFin(v: number) {
    if (!fades) return;
    onfade?.(round(clamp(v, 0, Math.max(0, duration - fades.fout)), 0.05), fades.fout);
  }
  function setFout(v: number) {
    if (!fades) return;
    onfade?.(fades.fin, round(clamp(v, 0, Math.max(0, duration - fades.fin)), 0.05));
  }
  const apply = (k: "start" | "end" | "fin" | "fout", v: number) =>
    k === "start" ? setStart(v) : k === "end" ? setEnd(v) : k === "fin" ? setFin(v) : setFout(v);

  function hdown(k: "start" | "end" | "fin" | "fout", e: PointerEvent) {
    if (e.button !== 0) return;
    e.stopPropagation();
    e.preventDefault();
    (e.currentTarget as HTMLElement).focus();
    track(k, (ev) => {
      const t = timeAt(ev);
      apply(k, k === "fout" ? duration - t : t);
    });
  }
  function hkey(k: "start" | "end" | "fin" | "fout", e: KeyboardEvent) {
    const step = e.shiftKey ? 1 : e.altKey ? 0.01 : 0.1;
    const cur = k === "start" ? sel?.start : k === "end" ? sel?.end : k === "fin" ? fades?.fin : fades?.fout;
    if (cur === undefined) return;
    // for the fade-out handle "right" lengthens the ramp towards the left, so flip it
    const dir = k === "fout" ? -1 : 1;
    let v: number | null = null;
    if (e.key === "ArrowRight") v = cur + dir * step;
    else if (e.key === "ArrowLeft") v = cur - dir * step;
    else if (e.key === "Home") v = k === "end" ? (sel?.start ?? 0) + MIN_SEL : 0;
    else if (e.key === "End") v = k === "start" ? (sel?.end ?? duration) - MIN_SEL : duration;
    if (v === null) return;
    e.preventDefault();
    e.stopPropagation();
    apply(k, v);
  }

  const fin = $derived(fades ? (clamp(fades.fin, 0, duration) / Math.max(duration, 0.001)) * 100 : 0);
  const fout = $derived(fades ? (clamp(fades.fout, 0, duration) / Math.max(duration, 0.001)) * 100 : 0);
  const shownMarks = $derived(marks.length > 200 ? [] : marks);
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={box}
  class="wf"
  class:is-dragging={dragging !== null}
  role="group"
  aria-label="Waveform"
  onpointerdown={down}
>
  <canvas bind:this={cv} class="wf-cv"></canvas>

  {#if fades && duration > 0}
    <svg class="wf-svg" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#if fin > 0}
        <polygon points="0,0 {fin},0 0,50" class="wf-dim" />
        <polygon points="0,100 {fin},100 0,50" class="wf-dim" />
        <polyline points="0,50 {fin},0" class="wf-ramp" vector-effect="non-scaling-stroke" />
        <polyline points="0,50 {fin},100" class="wf-ramp" vector-effect="non-scaling-stroke" />
      {/if}
      {#if fout > 0}
        <polygon points="100,0 {100 - fout},0 100,50" class="wf-dim" />
        <polygon points="100,100 {100 - fout},100 100,50" class="wf-dim" />
        <polyline points="100,50 {100 - fout},0" class="wf-ramp" vector-effect="non-scaling-stroke" />
        <polyline points="100,50 {100 - fout},100" class="wf-ramp" vector-effect="non-scaling-stroke" />
      {/if}
    </svg>
  {/if}

  {#each shownMarks as m, i (i)}
    <div class="wf-mark" style="left:{pct(m)}%"></div>
  {/each}

  {#if sel && duration > 0}
    <div class="wf-edge" style="left:{pct(sel.start)}%"></div>
    <div class="wf-edge" style="left:{pct(sel.end)}%"></div>
  {/if}

  <div class="wf-head" style="left:{pct(time)}%"><span></span></div>

  {#if sel && duration > 0}
    <div
      class="wf-h wf-h-start"
      class:on={dragging === "start"}
      style="left:clamp(9px, {pct(sel.start)}%, calc(100% - 9px))"
      role="slider"
      tabindex="0"
      aria-label={startLabel}
      aria-valuemin={0}
      aria-valuemax={duration}
      aria-valuenow={sel.start}
      onpointerdown={(e) => hdown("start", e)}
      onkeydown={(e) => hkey("start", e)}
    ><i></i></div>
    <div
      class="wf-h wf-h-end"
      class:on={dragging === "end"}
      style="left:clamp(9px, {pct(sel.end)}%, calc(100% - 9px))"
      role="slider"
      tabindex="0"
      aria-label={endLabel}
      aria-valuemin={0}
      aria-valuemax={duration}
      aria-valuenow={sel.end}
      onpointerdown={(e) => hdown("end", e)}
      onkeydown={(e) => hkey("end", e)}
    ><i></i></div>
  {/if}

  {#if fades && duration > 0}
    <div
      class="wf-k"
      class:on={dragging === "fin"}
      style="left:clamp(7px, {fin}%, calc(100% - 7px))"
      role="slider"
      tabindex="0"
      aria-label={fadeInLabel}
      aria-valuemin={0}
      aria-valuemax={duration}
      aria-valuenow={fades.fin}
      onpointerdown={(e) => hdown("fin", e)}
      onkeydown={(e) => hkey("fin", e)}
    ></div>
    <div
      class="wf-k"
      class:on={dragging === "fout"}
      style="left:clamp(7px, {100 - fout}%, calc(100% - 7px))"
      role="slider"
      tabindex="0"
      aria-label={fadeOutLabel}
      aria-valuemin={0}
      aria-valuemax={duration}
      aria-valuenow={fades.fout}
      onpointerdown={(e) => hdown("fout", e)}
      onkeydown={(e) => hkey("fout", e)}
    ></div>
  {/if}

  {#if loading}
    <div class="wf-load"><LoaderCircle size={15} class="animate-spin" /></div>
  {/if}
</div>

<style>
  .wf {
    position: relative;
    height: 96px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--fg) 4%, transparent);
    box-shadow: inset 0 0 0 1px var(--border);
    cursor: pointer;
    touch-action: none;
    user-select: none;
    overflow: hidden;
  }
  @media (max-height: 520px) {
    .wf {
      height: 76px;
    }
  }
  .wf-cv {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .wf-svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .wf-dim {
    fill: color-mix(in srgb, var(--bg) 72%, transparent);
  }
  .wf-ramp {
    fill: none;
    stroke: var(--acc-hi);
    stroke-width: 1.5;
  }
  .wf-mark {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 0;
    border-left: 1px dashed var(--acc-hi);
    opacity: 0.85;
    pointer-events: none;
  }
  .wf-edge {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 2px;
    margin-left: -1px;
    background: var(--acc-hi);
    pointer-events: none;
  }
  .wf-head {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 0;
    pointer-events: none;
    z-index: 3;
  }
  .wf-head::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    left: -1px;
    width: 2px;
    background: var(--fg);
    box-shadow: 0 0 6px rgb(0 0 0 / 0.4);
  }
  .wf-head span {
    position: absolute;
    top: 0;
    left: -4px;
    border: 4px solid transparent;
    border-top-color: var(--fg);
  }
  .wf-h {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 18px;
    margin-left: -9px;
    cursor: ew-resize;
    z-index: 4;
    outline: none;
  }
  .wf-h i {
    position: absolute;
    top: 50%;
    left: 50%;
    width: 8px;
    height: 26px;
    transform: translate(-50%, -50%);
    border-radius: 4px;
    background: var(--acc-hi);
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.45);
    transition: transform 0.12s;
  }
  .wf-h:hover i,
  .wf-h.on i,
  .wf-h:focus-visible i {
    transform: translate(-50%, -50%) scaleY(1.2) scaleX(1.25);
    background: #fff;
  }
  .wf-h:focus-visible i {
    outline: 2px solid var(--acc-hi);
    outline-offset: 2px;
  }
  .wf-k {
    position: absolute;
    top: 4px;
    width: 14px;
    height: 14px;
    margin-left: -7px;
    border-radius: 50%;
    background: var(--acc-hi);
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.45);
    cursor: ew-resize;
    z-index: 4;
    outline: none;
  }
  .wf-k:hover,
  .wf-k.on,
  .wf-k:focus-visible {
    background: #fff;
    transform: scale(1.15);
  }
  .wf-load {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--muted);
    pointer-events: none;
  }
</style>
