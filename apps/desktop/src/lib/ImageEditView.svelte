<script lang="ts">
  import { friendlyError } from "./errors";
  import { Crop, Download, ExternalLink, FlipHorizontal2, FlipVertical2, FolderOpen, LoaderCircle, Lock, LockOpen, RotateCcw, RotateCw, Save, Sparkles, X } from "@lucide/svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import type { EditRequest, EditPreview, EditResize } from "./types";
  import { basename, formatBytes } from "./util";

  const path = $derived(app.editFor ?? "");

  // ---- the image
  let preview = $state<EditPreview | null>(null);
  let error = $state("");
  let loadedFor = "";
  $effect(() => {
    const p = path;
    if (!p || p === loadedFor) return;
    loadedFor = p;
    preview = null;
    error = "";
    done = null;
    resetAll();
    api
      .editPreview(p)
      .then((v) => {
        if (p === path) preview = v;
      })
      .catch((e) => {
        if (p === path) error = String(e);
      });
  });

  // ---- orientation: result = rotate(rot) after an optional left-right mirror
  let rot = $state(0);
  let mirror = $state(false);
  const swap = $derived(rot === 90 || rot === 270);
  const tw = $derived(preview ? (swap ? preview.height : preview.width) : 1);
  const th = $derived(preview ? (swap ? preview.width : preview.height) : 1);
  function turn(cw: boolean) {
    rot = (rot + (cw ? 90 : 270)) % 360;
    geometryChanged();
  }
  function flipH() {
    rot = (360 - rot) % 360;
    mirror = !mirror;
    geometryChanged();
  }
  function flipV() {
    rot = (540 - rot) % 360;
    mirror = !mirror;
    geometryChanged();
  }

  // ---- preview geometry (display pixels)
  let innerH = $state(560);
  let frameW = $state(400);
  /** side by side (preview left, controls right) when the body is wide enough; the frame follows the window */
  let wide = $state(false);
  const BW = $derived(Math.max(120, frameW - 12));
  const BH = $derived(wide ? Math.max(200, Math.min(620, innerH - 48 - 52 - 100)) : Math.max(180, Math.min(340, Math.round(innerH * 0.4))));
  const scale = $derived(Math.min(BW / tw, BH / th, 3));
  const dispW = $derived(Math.max(1, Math.round(tw * scale)));
  const dispH = $derived(Math.max(1, Math.round(th * scale)));
  const imgW = $derived(swap ? dispH : dispW);
  const imgH = $derived(swap ? dispW : dispH);

  // ---- crop
  type R = { x: number; y: number; w: number; h: number };
  const ASPECTS: { id: string; label: string; r: number | null }[] = [
    { id: "free", label: "", r: null },
    { id: "1:1", label: "1:1", r: 1 },
    { id: "4:3", label: "4:3", r: 4 / 3 },
    { id: "16:9", label: "16:9", r: 16 / 9 },
    { id: "9:16", label: "9:16", r: 9 / 16 },
  ];
  let aspect = $state("free");
  let crop = $state<R | null>(null);
  const ratio = $derived(ASPECTS.find((a) => a.id === aspect)?.r ?? null);
  const MIN = 14;
  // the preview changed size (window resized): keep the crop frame on the same part of the picture
  let prevDisp = 0;
  $effect.pre(() => {
    const w = dispW;
    if (prevDisp && w !== prevDisp && crop) {
      const k = w / prevDisp;
      crop = { x: crop.x * k, y: crop.y * k, w: crop.w * k, h: crop.h * k };
    }
    prevDisp = w;
  });

  function geometryChanged() {
    crop = null;
  }
  function startCrop(id: string) {
    if (crop && aspect === id) {
      crop = null; // clicking the active chip turns cropping off
      return;
    }
    aspect = id;
    const r = ASPECTS.find((a) => a.id === id)?.r ?? null;
    let w = dispW * 0.8;
    let h = dispH * 0.8;
    if (r) {
      h = w / r;
      if (h > dispH * 0.9) {
        h = dispH * 0.9;
        w = h * r;
      }
      if (w > dispW * 0.9) {
        w = dispW * 0.9;
        h = w / r;
      }
    }
    crop = { x: (dispW - w) / 2, y: (dispH - h) / 2, w, h };
  }
  /** crop in image pixels */
  const cropPx = $derived.by(() => {
    if (!crop) return null;
    const x = Math.max(0, Math.min(tw - 1, Math.round((crop.x / dispW) * tw)));
    const y = Math.max(0, Math.min(th - 1, Math.round((crop.y / dispH) * th)));
    const w = Math.max(1, Math.min(tw - x, Math.round((crop.w / dispW) * tw)));
    // a fixed shape gets its exact ratio (the preview is rounded to whole display pixels)
    const h = Math.max(1, Math.min(th - y, ratio ? Math.round(w / ratio) : Math.round((crop.h / dispH) * th)));
    return { x, y, w, h };
  });

  let wrapEl = $state<HTMLDivElement>();
  type Drag = { mode: "move" | "nw" | "ne" | "sw" | "se"; p0: { x: number; y: number }; r0: R };
  let drag: Drag | null = null;
  function pt(e: PointerEvent, clampIt: boolean) {
    const b = wrapEl!.getBoundingClientRect();
    const x = ((e.clientX - b.left) * dispW) / b.width;
    const y = ((e.clientY - b.top) * dispH) / b.height;
    return clampIt ? { x: Math.max(0, Math.min(dispW, x)), y: Math.max(0, Math.min(dispH, y)) } : { x, y };
  }
  function down(e: PointerEvent, mode: Drag["mode"]) {
    if (!crop || !wrapEl) return;
    e.preventDefault();
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { mode, p0: pt(e, false), r0: { ...crop } };
  }
  function move(e: PointerEvent) {
    if (!drag || !crop || !wrapEl) return;
    const { mode, r0 } = drag;
    if (mode === "move") {
      const p = pt(e, false);
      crop = {
        ...r0,
        x: Math.max(0, Math.min(dispW - r0.w, r0.x + p.x - drag.p0.x)),
        y: Math.max(0, Math.min(dispH - r0.h, r0.y + p.y - drag.p0.y)),
      };
      return;
    }
    const p = pt(e, true);
    // the corner opposite to the one being dragged stays put
    const ax = mode === "nw" || mode === "sw" ? r0.x + r0.w : r0.x;
    const ay = mode === "nw" || mode === "ne" ? r0.y + r0.h : r0.y;
    const right = p.x >= ax;
    const down_ = p.y >= ay;
    let w = Math.abs(p.x - ax);
    let h = Math.abs(p.y - ay);
    if (ratio) {
      w = Math.max(w, h * ratio);
      w = Math.min(w, right ? dispW - ax : ax, (down_ ? dispH - ay : ay) * ratio);
      w = Math.max(w, MIN * Math.max(1, ratio));
      h = w / ratio;
      if (h > (down_ ? dispH - ay : ay)) {
        h = down_ ? dispH - ay : ay;
        w = h * ratio;
      }
    } else {
      w = Math.max(MIN, w);
      h = Math.max(MIN, h);
    }
    crop = { x: right ? ax : ax - w, y: down_ ? ay : ay - h, w, h };
  }
  function up() {
    drag = null;
  }

  // ---- resize
  let resizeMode = $state<"off" | "px" | "pct">("off");
  let lock = $state(true);
  let pxW = $state(0);
  let pxH = $state(0);
  let pct = $state(50);
  const baseW = $derived(cropPx ? cropPx.w : tw);
  const baseH = $derived(cropPx ? cropPx.h : th);
  function setMode(m: "off" | "px" | "pct") {
    resizeMode = m;
    if (m === "px") {
      pxW = baseW;
      pxH = baseH;
    }
  }
  // keep a locked height in step when the crop changes
  $effect(() => {
    const [w, h] = [baseW, baseH];
    if (resizeMode === "px" && lock && pxW > 0) pxH = Math.max(1, Math.round((pxW * h) / w));
  });
  function setW(v: string) {
    pxW = Math.max(0, Math.min(32000, Math.round(Number(v)) || 0));
    if (lock) pxH = Math.max(1, Math.round((pxW * baseH) / baseW));
  }
  function setH(v: string) {
    pxH = Math.max(0, Math.min(32000, Math.round(Number(v)) || 0));
    if (lock) pxW = Math.max(1, Math.round((pxH * baseW) / baseH));
  }
  const resizeReq = $derived.by((): EditResize | undefined => {
    if (resizeMode === "px" && pxW > 0 && pxH > 0 && (pxW !== baseW || pxH !== baseH)) return { mode: "exact", w: pxW, h: pxH };
    if (resizeMode === "pct" && pct > 0 && pct !== 100) return { mode: "percent", percent: pct };
    return undefined;
  });
  const outW = $derived(resizeReq?.mode === "exact" ? resizeReq.w : resizeReq?.mode === "percent" ? Math.max(1, Math.round((baseW * resizeReq.percent) / 100)) : baseW);
  const outH = $derived(resizeReq?.mode === "exact" ? resizeReq.h : resizeReq?.mode === "percent" ? Math.max(1, Math.round((baseH * resizeReq.percent) / 100)) : baseH);

  // ---- background
  let bgOn = $state(false);
  let bgFill = $state<"transparent" | "white" | "custom">("transparent");
  let bgColor = $state("#ffffff");
  let feather = $state(1);
  const bgTool = $derived(app.status?.tools.find((t) => t.key === "bg-model"));
  const modelReady = $derived(!!bgTool?.path);
  const installing = $derived(app.installing.includes("bg-model"));
  $effect(() => {
    if (!app.status) app.refreshStatus();
    app.toolsVersion;
  });

  // live preview of the background removal (the command applies the geometry itself and returns the result)
  let bgImg = $state<string | null>(null);
  let bgKey = $state("");
  let bgLoading = $state(false);
  let bgErr = $state("");
  /** the preview is only valid for the orientation and for "cropped or not" it was computed for */
  const geoKey = $derived(`${path}|${rot}|${mirror}|${crop ? 1 : 0}`);
  const bgShow = $derived(bgOn && modelReady && !!bgImg && bgKey === geoKey);
  $effect(() => {
    const color = bgFill === "transparent" ? null : bgFill === "white" ? "#ffffff" : bgColor;
    if (!bgOn || !modelReady || !path || !preview || (color && !/^#[0-9a-f]{6}$/i.test(color))) {
      bgImg = null;
      bgLoading = false;
      bgErr = "";
      return;
    }
    const key = geoKey;
    const p = path;
    const f = feather;
    const edits = { rotate: rot, flipH: mirror, flipV: false, crop: cropPx ? { ...cropPx } : null };
    bgLoading = true;
    bgErr = "";
    let stale = false;
    const timer = setTimeout(() => {
      api
        .edBgPreview(p, edits, color, f)
        .then((url) => {
          if (stale) return;
          bgImg = url;
          bgKey = key;
          bgLoading = false;
        })
        .catch((e) => {
          const m = String(e);
          if (stale || /superseded/i.test(m)) return;
          bgErr = m;
          bgLoading = false;
        });
    }, 250);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  // ---- save
  let replace = $state(false);
  let busy = $state(false);
  let done = $state<{ output: string; width: number; height: number; bytes: number } | null>(null);
  const pending = $derived(rot !== 0 || mirror || !!crop || !!resizeReq || bgOn);
  const summary = $derived(
    [
      rot !== 0 || mirror ? t("image.summary.rotate") : "",
      crop ? t("image.summary.crop", { w: cropPx?.w ?? 0, h: cropPx?.h ?? 0 }) : "",
      resizeReq ? t("image.summary.resize", { w: outW, h: outH }) : "",
      bgOn ? t("image.summary.bg") : "",
    ]
      .filter(Boolean)
      .join(" · "),
  );
  const outExt = $derived.by(() => {
    const ext = path.split(".").pop()?.toLowerCase() ?? "png";
    if (bgOn && bgFill === "transparent") return ext === "webp" ? "webp" : "png";
    return ["png", "jpg", "webp", "gif", "bmp", "tiff", "avif"].includes(ext) ? ext : ext === "jpeg" ? "jpg" : "png";
  });

  function resetAll() {
    rot = 0;
    mirror = false;
    crop = null;
    aspect = "free";
    resizeMode = "off";
    bgOn = false;
    bgFill = "transparent";
    replace = false;
  }

  async function save() {
    if (busy || !pending || !preview) return;
    if (bgOn && !modelReady) return;
    busy = true;
    done = null;
    const req: EditRequest = {
      input: path,
      rotate: rot,
      flipH: mirror,
      flipV: false,
      crop: cropPx ?? undefined,
      resize: resizeReq,
      removeBg: bgOn ? { color: bgFill === "transparent" ? undefined : bgFill === "white" ? "#ffffff" : bgColor, feather } : undefined,
      outputDir: app.outDir(),
      overwrite: app.settings.overwrite,
    };
    try {
      const r = await api.editRun(req);
      done = r;
      app.addHistory({ kind: "convert", name: basename(path), outputs: [r.output], to: r.output.split(".").pop()?.toLowerCase() ?? outExt, bytes: r.bytes });
      app.toast("success", t("image.saved_toast", { name: basename(r.output), w: r.width, h: r.height, size: formatBytes(r.bytes) }));
      if (replace) {
        await app.replaceInQueue(path, r.output);
        app.editFor = null;
        app.go("files");
      }
    } catch (e) {
      app.toast("error", String(e));
    } finally {
      busy = false;
    }
  }
  let bodyW = $state(0);
  $effect(() => {
    wide = bodyW >= 560;
  });
  const checker = "background-color:#2a2f3a;background-image:conic-gradient(#343a47 25%,transparent 0 50%,#343a47 0 75%,transparent 0);background-size:14px 14px";
</script>

<svelte:window bind:innerHeight={innerH} />

{#if !path}
  <ToolLayout><FilePick tool="image" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      {#if busy}
        <RunStatus busy={bgOn ? "bg" : "save"} progress={-1} label={bgOn ? t("image.removing_bg") : t("image.saving")} />
      {:else if done}
        <RunStatus last={[done.output]} />
      {:else}
        <div class="min-w-0 flex-1 text-[12px] text-muted" title={pending ? summary : ""}><span class="block truncate {pending ? 'hidden sm:block' : ''}">{pending ? summary : t("image.no_changes")}</span></div>
      {/if}
      <label class="hidden shrink-0 cursor-pointer items-center gap-1.5 text-[11.5px] text-muted sm:flex" title={t("image.replace_hint")}>
        <input type="checkbox" bind:checked={replace} disabled={busy} /> {t("image.replace")}
      </label>
      {#if pending}
        <button onclick={() => { resetAll(); done = null; }} disabled={busy} class="chip shrink-0">{t("common.reset")}</button>
      {/if}
      <button onclick={save} disabled={busy || !pending || (bgOn && !modelReady)} class="btn-primary shrink-0" title={t("image.saves_as", { name: basename(path).replace(/\.[^.]+$/, '') + "-edited." + outExt })}>
        {#if busy}<LoaderCircle size={14} class="animate-spin" />{bgOn ? t("image.removing") : t("image.saving")}{:else}<Save size={14} />{t("common.save")}{/if}
      </button>
    {/snippet}
    <div bind:clientWidth={bodyW}>
    {#if error}
      <div class="warn text-[12px] text-danger">{friendlyError(error)}</div>
    {:else if !preview}
      <div class="flex h-24 items-center justify-center text-muted"><LoaderCircle size={15} class="animate-spin" /></div>
    {:else}
      <div class="split">
        <div class="split-pin min-w-0">
    <div class="card p-1.5">
      <div bind:clientWidth={frameW} class="flex items-center justify-center" style="height:{BH}px;{checker};border-radius:8px">
        <div bind:this={wrapEl} class="relative select-none overflow-hidden" style="width:{dispW}px;height:{dispH}px;touch-action:none">
          <img
            src={preview.dataUrl}
            alt={t("image.preview")}
            draggable="false"
            class="pointer-events-none absolute max-w-none"
            style="width:{imgW}px;height:{imgH}px;left:{(dispW - imgW) / 2}px;top:{(dispH - imgH) / 2}px;transform:rotate({rot}deg) scaleX({mirror ? -1 : 1});transform-origin:center;transition:transform 160ms ease"
          />
          {#if bgShow}
            <div class="pointer-events-none absolute" style="left:{crop ? crop.x : 0}px;top:{crop ? crop.y : 0}px;width:{crop ? crop.w : dispW}px;height:{crop ? crop.h : dispH}px;{bgFill === 'transparent' ? checker : ''}">
              <img src={bgImg} alt="" draggable="false" class="size-full" style="object-fit:fill" />
            </div>
          {/if}
          {#if crop}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div
              class="absolute"
              style="left:{crop.x}px;top:{crop.y}px;width:{crop.w}px;height:{crop.h}px;box-shadow:0 0 0 999px rgb(0 0 0 / 0.55);outline:1.5px solid #fff;cursor:move;touch-action:none"
              onpointerdown={(e) => down(e, "move")}
              onpointermove={move}
              onpointerup={up}
              onpointercancel={up}
            >
              <div class="pointer-events-none absolute inset-0" style="background-image:linear-gradient(to right,transparent 33.2%,rgb(255 255 255 / .35) 33.3%,transparent 33.5%,transparent 66.5%,rgb(255 255 255 / .35) 66.6%,transparent 66.8%),linear-gradient(to bottom,transparent 33.2%,rgb(255 255 255 / .35) 33.3%,transparent 33.5%,transparent 66.5%,rgb(255 255 255 / .35) 66.6%,transparent 66.8%)"></div>
              {#each [["nw", "left:-7px;top:-7px;cursor:nwse-resize"], ["ne", "right:-7px;top:-7px;cursor:nesw-resize"], ["sw", "left:-7px;bottom:-7px;cursor:nesw-resize"], ["se", "right:-7px;bottom:-7px;cursor:nwse-resize"]] as [m, pos] (m)}
                <!-- svelte-ignore a11y_no_static_element_interactions -->
                <div
                  class="absolute flex items-center justify-center"
                  style="width:16px;height:16px;touch-action:none;{pos}"
                  onpointerdown={(e) => down(e, m as Drag["mode"])}
                  onpointermove={move}
                  onpointerup={up}
                  onpointercancel={up}
                >
                  <div class="pointer-events-none" style="width:9px;height:9px;background:#fff;border-radius:2px;box-shadow:0 0 0 1px rgb(0 0 0 / .5)"></div>
                </div>
              {/each}
            </div>
          {/if}
          {#if bgOn && bgLoading}
            <span class="absolute right-1.5 top-1.5 flex size-6 items-center justify-center rounded-full bg-black/55 text-white"><LoaderCircle size={13} class="animate-spin" /></span>
          {/if}
        </div>
      </div>
      <div class="flex items-center justify-between px-1.5 pb-0.5 pt-1.5 text-[11px] text-muted tabular-nums">
        <span>{preview.width} × {preview.height} px · {formatBytes(preview.bytes)}</span>
        <span>{pending ? `→ ${outW} × ${outH} px` : ""}</span>
      </div>
    </div>

        </div>
        <div class="min-w-0 space-y-2.5">
    <section>
      <h3 class="sect">{t("image.rotate_flip")}</h3>
      <div class="card px-3 py-2.5">
        <div class="grid grid-cols-4 gap-1.5">
          <button onclick={() => turn(false)} disabled={busy} class="chip justify-center" title={t("image.rotate_left")} aria-label={t("image.rotate_left")}><RotateCcw size={14} /></button>
          <button onclick={() => turn(true)} disabled={busy} class="chip justify-center" title={t("image.rotate_right")} aria-label={t("image.rotate_right")}><RotateCw size={14} /></button>
          <button onclick={flipH} disabled={busy} class="chip justify-center" title={t("image.flip_h")} aria-label={t("image.flip_h")}><FlipVertical2 size={14} /></button>
          <button onclick={flipV} disabled={busy} class="chip justify-center" title={t("image.flip_v")} aria-label={t("image.flip_v")}><FlipHorizontal2 size={14} /></button>
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">{t("image.crop")}</h3>
      <div class="card space-y-2 px-3 py-2.5">
        <div class="flex flex-wrap items-center gap-1.5">
          {#each ASPECTS as a (a.id)}
            <button onclick={() => startCrop(a.id)} disabled={busy} class="chip !h-6 !px-2.5 !text-[11px] {crop && aspect === a.id ? 'is-set' : ''}" aria-pressed={!!crop && aspect === a.id}>{a.id === "free" ? t("image.aspect_free") : a.id}</button>
          {/each}
          {#if crop}
            <button onclick={() => (crop = null)} class="ico-btn ml-auto" title={t("image.crop_remove")} aria-label={t("image.crop_remove")}><X size={13} /></button>
          {/if}
        </div>
        <p class="text-[10.5px] text-muted">
          {#if cropPx}<span class="tabular-nums">{t("image.crop_info", { w: cropPx.w, h: cropPx.h, x: cropPx.x, y: cropPx.y })}</span> {t("image.crop_drag")}{:else}{t("image.crop_pick")}{/if}
        </p>
      </div>
    </section>

    <section>
      <h3 class="sect">{t("image.resize")}</h3>
      <div class="card space-y-2.5 px-3 py-2.5">
        <div class="seg seg-compact">
          <button aria-pressed={resizeMode === "off"} onclick={() => setMode("off")} disabled={busy}>{t("image.keep_size")}</button>
          <button aria-pressed={resizeMode === "px"} onclick={() => setMode("px")} disabled={busy}>{t("image.pixels")}</button>
          <button aria-pressed={resizeMode === "pct"} onclick={() => setMode("pct")} disabled={busy}>{t("image.percent")}</button>
        </div>
        {#if resizeMode === "px"}
          <div class="flex items-end gap-2">
            <div class="min-w-0 flex-1">
              <label for="ed-w" class="mb-1 block text-[12px] font-medium">{t("common.width")}</label>
              <input id="ed-w" class="field tabular-nums" inputmode="numeric" value={pxW || ""} oninput={(e) => setW(e.currentTarget.value)} disabled={busy} />
            </div>
            <button onclick={() => (lock = !lock)} class="ico-btn mb-0.5" title={lock ? t("image.aspect_locked") : t("image.aspect_unlocked")} aria-label={t("image.lock_aspect")} aria-pressed={lock}>
              {#if lock}<Lock size={13} />{:else}<LockOpen size={13} />{/if}
            </button>
            <div class="min-w-0 flex-1">
              <label for="ed-h" class="mb-1 block text-[12px] font-medium">{t("common.height")}</label>
              <input id="ed-h" class="field tabular-nums" inputmode="numeric" value={pxH || ""} oninput={(e) => setH(e.currentTarget.value)} disabled={busy} />
            </div>
          </div>
        {:else if resizeMode === "pct"}
          <div class="flex items-center gap-3">
            <input type="range" min="5" max="200" step="1" bind:value={pct} class="slider" style="--pct:{((pct - 5) / 195) * 100}%; --safe:100%" aria-label={t("image.percent")} disabled={busy} />
            <span class="badge-val w-12 shrink-0 text-center">{pct}%</span>
          </div>
        {/if}
      </div>
    </section>

    <section>
      <h3 class="sect">{t("image.background")}</h3>
      <div class="card space-y-2.5 px-3 py-2.5">
        <div class="flex items-center gap-2">
          <Sparkles size={14} class="shrink-0 text-accent" />
          <span class="min-w-0 flex-1 text-[12px] font-medium">{t("image.remove_bg")}</span>
          <button role="switch" aria-checked={bgOn} aria-label={t("image.remove_bg")} onclick={() => (bgOn = !bgOn)} disabled={busy} class="switch shrink-0"><span></span></button>
        </div>
        {#if bgOn}
          {#if !modelReady}
            <div class="warn flex items-center gap-2">
              <span class="min-w-0 flex-1 text-[11.5px]">{t("image.bg_model_hint")}</span>
              <button onclick={() => app.install("bg-model")} disabled={installing || !bgTool?.canInstall} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
                {#if installing}<LoaderCircle size={11} class="animate-spin" />{Math.round((app.installProgress["bg-model"] ?? 0) * 100)}%{:else}<Download size={11} />{t("picker.install")}{/if}
              </button>
            </div>
          {/if}
          <div class="seg seg-compact">
            <button aria-pressed={bgFill === "transparent"} onclick={() => (bgFill = "transparent")} disabled={busy}>{t("image.bg_transparent")}</button>
            <button aria-pressed={bgFill === "white"} onclick={() => (bgFill = "white")} disabled={busy}>{t("image.bg_white")}</button>
            <button aria-pressed={bgFill === "custom"} onclick={() => (bgFill = "custom")} disabled={busy}>{t("image.bg_colour")}</button>
          </div>
          {#if bgFill === "custom"}
            <div class="flex items-center gap-2">
              <input type="color" bind:value={bgColor} aria-label={t("image.bg_colour_aria")} disabled={busy} style="width:34px;height:26px;padding:0;border:0;background:none;cursor:pointer" />
              <input class="field tabular-nums" style="max-width:110px" bind:value={bgColor} spellcheck="false" aria-label={t("image.bg_hex")} disabled={busy} />
            </div>
          {/if}
          <div>
            <div class="mb-1 flex items-center justify-between text-[12px]"><span class="font-medium">{t("image.soft_edge")}</span><span class="badge-val">{feather === 0 ? t("common.off") : `${feather} px`}</span></div>
            <input type="range" min="0" max="8" step="0.5" bind:value={feather} class="slider" style="--pct:{(feather / 8) * 100}%; --safe:100%" aria-label={t("image.soft_edge_aria")} disabled={busy} />
          </div>
          {#if bgErr}<p class="text-[10.5px] text-danger">{friendlyError(bgErr)}</p>{/if}
          <p class="text-[10.5px] text-muted">{bgFill === "transparent" ? t("image.bg_applied_transparent", { format: outExt.toUpperCase() }) : t("image.bg_applied")}</p>
        {/if}
      </div>
    </section>

        </div>
      </div>
      <p class="mt-3 px-1 text-[11px] text-muted">{t("image.saved_as")} <span class="tabular-nums">…-edited.{outExt}</span> {t("image.saved_hint")}</p>
    {/if}
    </div>
  </ToolLayout>
{/if}
