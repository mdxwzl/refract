<script lang="ts">
  import { friendlyError } from "./errors";
  import { Brush, ChevronDown, Copy, Crop, Download, Eraser, FlipHorizontal2, FlipVertical2, LoaderCircle, Lock, LockOpen, RotateCcw, RotateCw, Save, ScanText, Sparkles, SquareDashed, Undo2, X } from "@lucide/svelte";
  import { save as saveDialog } from "@tauri-apps/plugin-dialog";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { keys } from "./platform";
  import { app } from "./store.svelte";
  import type { EditRequest, EditPreview, EditResize, EditStroke } from "./types";
  import { basename, formatBytes } from "./util";

  const path = $derived(app.editFor ?? "");

  /** saving */
  let busy = $state(false);

  // ---- the image
  let preview = $state<EditPreview | null>(null);
  let error = $state("");
  let loadedFor = $state("");
  let reloads = $state(0);
  $effect(() => {
    if (path) return () => void api.editClose().catch(() => {});
  });
  $effect(() => {
    const p = path;
    const n = reloads;
    if (!p || `${p}|${n}` === loadedFor) return;
    loadedFor = `${p}|${n}`;
    preview = null;
    error = "";
    done = null;
    ocrText = null;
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
    { id: "1:1", label: "1:1", r: 1 },
    { id: "4:3", label: "4:3", r: 4 / 3 },
    { id: "16:9", label: "16:9", r: 16 / 9 },
    { id: "9:16", label: "9:16", r: 9 / 16 },
  ];
  let aspect = $state("free");
  const FREE = { id: "free", label: "", r: null };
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
    painted = [];
  }
  function startCrop(id: string) {
    brush = "off";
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

  // Live preview of the background removal, on the whole picture as it is on disk: it replaces the picture in the
  // editor, so rotating and cropping work on the cut-out (saving also removes the background first).
  let bgImg = $state<string | null>(null);
  let bgKey = $state("");
  let bgLoading = $state(false);
  let bgErr = $state("");
  const bgShow = $derived(bgOn && modelReady && !!bgImg && bgKey === path);
  let sentStrokes: EditStroke[] = [];
  $effect(() => {
    const color = bgFill === "transparent" ? null : bgFill === "white" ? "#ffffff" : bgColor;
    if (!bgOn || !modelReady || !path || !preview || (color && !/^#[0-9a-f]{6}$/i.test(color))) {
      bgImg = null;
      bgLoading = false;
      painted = [];
      bgErr = "";
      return;
    }
    const p = path;
    const f = feather;
    const st = strokes;
    const wait = st === sentStrokes ? 250 : 0; // a finished stroke shows at once, sliders settle first
    sentStrokes = st;
    bgLoading = true;
    bgErr = "";
    let stale = false;
    const timer = setTimeout(() => {
      api
        .edBgPreview(p, undefined, color, f, st)
        .then((url) => {
          if (stale) return;
          bgImg = url;
          bgKey = p;
          painted = [];
          bgLoading = false;
        })
        .catch((e) => {
          const m = String(e);
          if (stale || /superseded/i.test(m)) return;
          bgErr = m;
          bgLoading = false;
          painted = [];
        });
    }, wait);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });

  // ---- brush: take parts out of the cut-out or bring them back. Strokes are kept in pixels of the picture on disk, so
  // they stay in place when it is rotated, mirrored or cropped; `painted` shows them until the new preview is there.
  type Painted = { erase: boolean; smart: boolean; size: number; pts: { x: number; y: number }[] };
  let brush = $state<"off" | "erase" | "restore">("off");
  let brushSize = $state(40);
  let brushSmart = $state(true);
  let strokes = $state.raw<EditStroke[]>([]);
  let painted = $state.raw<Painted[]>([]);
  let stroke = $state.raw<Painted | null>(null);
  let brushAt = $state.raw<{ x: number; y: number } | null>(null);
  const brushOn = $derived(brush !== "off" && bgShow && !busy);
  function pickBrush(b: "erase" | "restore") {
    brush = brush === b ? "off" : b;
    ocrPick = false;
    ocrSel = null;
  }
  /** a point of the preview in pixels of the picture as it is on disk */
  function toSource(p: { x: number; y: number }): [number, number] {
    const [u, v] = [p.x / dispW, p.y / dispH];
    let [x, y] = rot === 90 ? [v, 1 - u] : rot === 180 ? [1 - u, 1 - v] : rot === 270 ? [1 - v, u] : [u, v];
    if (mirror) x = 1 - x;
    return [x * preview!.width, y * preview!.height];
  }
  function brushDown(e: PointerEvent) {
    if (e.button !== 0 || !brushOn) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    stroke = { erase: brush === "erase", smart: brushSmart, size: brushSize, pts: [pt(e, false)] };
  }
  function brushMove(e: PointerEvent) {
    const p = pt(e, false);
    brushAt = p;
    if (!stroke) return;
    const last = stroke.pts[stroke.pts.length - 1];
    if (Math.hypot(p.x - last.x, p.y - last.y) >= Math.max(1, stroke.size * 0.06)) stroke = { ...stroke, pts: [...stroke.pts, p] };
  }
  function brushUp() {
    if (!stroke) return;
    const s = stroke;
    stroke = null;
    painted = [...painted, s];
    strokes = [...strokes, { erase: s.erase, smart: s.smart, radius: (s.size / 2) * (tw / dispW), points: s.pts.map(toSource) }];
  }
  function undoStroke() {
    if (busy || stroke || !strokes.length) return;
    strokes = strokes.slice(0, -1);
    painted = painted.slice(0, -1);
  }
  function onUndoKey(e: KeyboardEvent) {
    if (brush === "off" || !strokes.length || !(e.ctrlKey || e.metaKey) || e.shiftKey || e.key.toLowerCase() !== "z") return;
    if (e.target instanceof HTMLTextAreaElement || (e.target instanceof HTMLInputElement && e.target.type !== "range")) return;
    e.preventDefault();
    undoStroke();
  }

  // ---- text recognition: the whole picture, or a frame drawn over it
  let ocrBusy = $state(false);
  let ocrText = $state<string | null>(null);
  let ocrPick = $state(false);
  let ocrSel = $state<R | null>(null);
  let ocrP0: { x: number; y: number } | null = null;
  function toPx(r: R) {
    const x = Math.max(0, Math.min(tw - 1, Math.round((r.x / dispW) * tw)));
    const y = Math.max(0, Math.min(th - 1, Math.round((r.y / dispH) * th)));
    return { x, y, w: Math.max(1, Math.min(tw - x, Math.round((r.w / dispW) * tw))), h: Math.max(1, Math.min(th - y, Math.round((r.h / dispH) * th))) };
  }
  async function runOcr(area: R | null) {
    if (ocrBusy || !path) return;
    ocrBusy = true;
    try {
      const txt = await api.edOcr(path, { rotate: rot, flipH: mirror, flipV: false, crop: area ? toPx(area) : null });
      ocrText = txt.trim();
    } catch (e) {
      app.toast("error", friendlyError(String(e)));
    } finally {
      ocrBusy = false;
      ocrSel = null;
    }
  }
  function ocrDown(e: PointerEvent) {
    if (!wrapEl) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    ocrP0 = pt(e, true);
    ocrSel = { ...ocrP0, w: 0, h: 0 };
  }
  function ocrMove(e: PointerEvent) {
    if (!ocrP0) return;
    const p = pt(e, true);
    ocrSel = { x: Math.min(p.x, ocrP0.x), y: Math.min(p.y, ocrP0.y), w: Math.abs(p.x - ocrP0.x), h: Math.abs(p.y - ocrP0.y) };
  }
  function ocrUp() {
    if (!ocrP0) return;
    ocrP0 = null;
    const r = ocrSel;
    ocrPick = false;
    if (r && r.w > 6 && r.h > 6) runOcr(r);
    else ocrSel = null;
  }
  async function copyOcr() {
    if (!ocrText) return;
    try {
      await navigator.clipboard.writeText(ocrText);
      app.toast("success", t("image.ocr_copied"));
    } catch (e) {
      app.toast("error", String(e));
    }
  }

  // ---- save: the edits are unsaved changes to the file; Save writes them into it, Save as into a new file
  let done = $state<{ output: string; width: number; height: number; bytes: number } | null>(null);
  let menuOpen = $state(false);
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
    return ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tiff", "tif", "avif", "qoi", "tga"].includes(ext) ? ext : "png";
  });
  /** where Save writes: the file itself, unless its format cannot hold the result (transparency in a JPG) */
  const saveTarget = $derived(path.replace(/\.[^.\\/]+$/, "") + "." + outExt);

  function resetAll() {
    rot = 0;
    mirror = false;
    crop = null;
    aspect = "free";
    resizeMode = "off";
    bgOn = false;
    bgFill = "transparent";
    brush = "off";
    strokes = [];
    painted = [];
    stroke = null;
    ocrPick = false;
    ocrSel = null;
  }

  const pendingEdits = (): EditRequest => ({
    input: path,
    rotate: rot,
    flipH: mirror,
    flipV: false,
    crop: cropPx ?? undefined,
    resize: resizeReq,
    removeBg: bgOn ? { color: bgFill === "transparent" ? undefined : bgFill === "white" ? "#ffffff" : bgColor, feather, strokes } : undefined,
  });

  /** the picture as it looks now goes to the clipboard, the file stays as it is */
  let copying = $state(false);
  async function copyImage() {
    if (busy || copying || !preview || (bgOn && !modelReady)) return;
    copying = true;
    try {
      await api.editCopy(pendingEdits());
      app.toast("success", t("image.copied"));
    } catch (e) {
      app.toast("error", friendlyError(String(e)));
    } finally {
      copying = false;
    }
  }

  async function save(as = false) {
    menuOpen = false;
    if (busy || !preview) return;
    if (!as && !pending) return;
    if (bgOn && !modelReady) return;
    let target = saveTarget;
    if (as) {
      const stem = basename(path).replace(/\.[^.]+$/, "");
      const picked = await saveDialog({
        defaultPath: path.replace(/[^\\/]+$/, "") + `${stem}-edited.${outExt}`,
        filters: [{ name: t("image.images"), extensions: ["png", "jpg", "jpeg", "webp", "bmp", "tiff", "gif", "avif"] }],
      });
      if (!picked) return;
      target = picked;
    }
    busy = true;
    done = null;
    const req: EditRequest = { ...pendingEdits(), output: target };
    try {
      const r = await api.editRun(req);
      app.addHistory({ kind: "convert", name: basename(path), outputs: [r.output], to: r.output.split(".").pop()?.toLowerCase() ?? outExt, bytes: r.bytes });
      app.toast("success", t("image.saved_toast", { name: basename(r.output), w: r.width, h: r.height, size: formatBytes(r.bytes) }));
      // the editor now shows the saved file, without pending edits
      if (!as && r.output !== path) await app.replaceInQueue(path, r.output);
      if (r.output === path) reloads++;
      else app.editFor = r.output;
    } catch (e) {
      app.toast("error", friendlyError(String(e)));
    } finally {
      busy = false;
    }
  }
  let bodyW = $state(0);
  $effect(() => {
    wide = bodyW >= 560;
  });
  const imgStyle = $derived(
    `width:${imgW}px;height:${imgH}px;left:${(dispW - imgW) / 2}px;top:${(dispH - imgH) / 2}px;transform:rotate(${rot}deg) scaleX(${mirror ? -1 : 1});transform-origin:center;transition:transform 160ms ease`,
  );
  const checker = "background-color:#2a2f3a;background-image:conic-gradient(#343a47 25%,transparent 0 50%,#343a47 0 75%,transparent 0);background-size:14px 14px";
</script>

<svelte:window bind:innerHeight={innerH} onkeydown={onUndoKey} />

{#if !path}
  <ToolLayout><FilePick tool="image" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      {#if busy}
        <RunStatus busy={bgOn ? "bg" : "save"} progress={-1} label={bgOn ? t("image.removing_bg") : t("image.saving")} />
      {:else}
        <div class="min-w-0 flex-1 text-[12px] text-muted" title={pending ? summary : ""}><span class="block truncate {pending ? 'hidden sm:block' : ''}">{pending ? summary : t("image.no_changes")}</span></div>
      {/if}
      {#if pending}
        <button onclick={() => resetAll()} disabled={busy} class="chip shrink-0">{t("common.reset")}</button>
      {/if}
      <button onclick={copyImage} disabled={busy || copying || !preview || (bgOn && !modelReady)} class="chip shrink-0" title={t("image.copy_hint")} aria-label={t("image.copy_hint")}>
        {#if copying}<LoaderCircle size={13} class="animate-spin" />{:else}<Copy size={13} />{/if}<span class="hidden sm:inline">{t("image.copy")}</span>
      </button>
      <div class="relative flex shrink-0">
        <button onclick={() => save()} disabled={busy || !pending || (bgOn && !modelReady)} class="btn-primary !rounded-r-none" title={saveTarget === path ? t("image.save_over", { name: basename(path) }) : t("image.saves_as", { name: basename(saveTarget) })}>
          {#if busy}<LoaderCircle size={14} class="animate-spin" />{bgOn ? t("image.removing") : t("image.saving")}{:else}<Save size={14} />{t("common.save")}{/if}
        </button>
        <button onclick={() => (menuOpen = !menuOpen)} disabled={busy || (bgOn && !modelReady)} class="btn-primary !rounded-l-none !px-1.5" style="border-left:1px solid rgb(0 0 0 / .18)" aria-label={t("image.save_more")} aria-expanded={menuOpen}><ChevronDown size={14} /></button>
        {#if menuOpen}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="fixed inset-0 z-[999]" onclick={() => (menuOpen = false)}></div>
          <div class="toast pop-in absolute bottom-[calc(100%+6px)] right-0 z-[1000] min-w-44 rounded-[10px] p-1">
            <button class="save-opt" onclick={() => save(true)}><Download size={13} />{t("image.save_as")}</button>
          </div>
        {/if}
      </div>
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
          {#if brushOn && brush === "restore"}
            <!-- what was cut away, faintly, to see where to paint -->
            <img src={preview.dataUrl} alt="" draggable="false" class="pointer-events-none absolute max-w-none" style="{imgStyle};opacity:.35" />
          {/if}
          <img
            src={bgShow ? bgImg : preview.dataUrl}
            alt={t("image.preview")}
            draggable="false"
            class="pointer-events-none absolute max-w-none"
            style={imgStyle}
          />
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
          {#if ocrPick || ocrSel}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="absolute inset-0 z-10" style="cursor:crosshair;touch-action:none;{ocrPick && !ocrSel ? 'background:rgb(0 0 0 / .25)' : ''}" onpointerdown={ocrDown} onpointermove={ocrMove} onpointerup={ocrUp} onpointercancel={ocrUp}>
              {#if ocrSel}
                <div class="pointer-events-none absolute" style="left:{ocrSel.x}px;top:{ocrSel.y}px;width:{ocrSel.w}px;height:{ocrSel.h}px;box-shadow:0 0 0 999px rgb(0 0 0 / .45);outline:1.5px dashed var(--accent);border-radius:2px"></div>
              {/if}
            </div>
          {/if}
          {#if brushOn}
            <!-- svelte-ignore a11y_no_static_element_interactions -->
            <div class="absolute inset-0 z-10" style="cursor:none;touch-action:none" onpointerdown={brushDown} onpointermove={brushMove} onpointerup={brushUp} onpointercancel={brushUp} onpointerleave={() => (brushAt = null)}>
              <svg class="pointer-events-none absolute inset-0" width={dispW} height={dispH} fill="none" stroke-linecap="round" stroke-linejoin="round">
                {#each stroke ? [...painted, stroke] : painted as s, i (i)}
                  <path d="M{s.pts[0].x} {s.pts[0].y}{s.pts.map((p) => `L${p.x} ${p.y}`).join('')}" stroke={s.erase ? "#ff4d5e" : "#3ddc84"} stroke-width={s.size} opacity="0.45" />
                {/each}
              </svg>
              {#if brushAt}
                <div class="pointer-events-none absolute rounded-full" style="left:{brushAt.x - brushSize / 2}px;top:{brushAt.y - brushSize / 2}px;width:{brushSize}px;height:{brushSize}px;border:1.5px solid #fff;box-shadow:0 0 0 1px rgb(0 0 0 / .55), inset 0 0 0 1px rgb(0 0 0 / .35)"></div>
                {#if brushSmart && brushSize >= 12}
                  <div class="pointer-events-none absolute rounded-full" style="left:{brushAt.x - 2}px;top:{brushAt.y - 2}px;width:4px;height:4px;background:#fff;box-shadow:0 0 0 1px rgb(0 0 0 / .55)"></div>
                {/if}
              {/if}
            </div>
          {/if}
          {#if (bgOn && bgLoading) || ocrBusy}
            <span class="absolute right-1.5 top-1.5 z-20 flex size-6 items-center justify-center rounded-full bg-black/55 text-white"><LoaderCircle size={13} class="animate-spin" /></span>
          {/if}
        </div>
      </div>
      <div class="flex items-center gap-2 px-1.5 pb-0.5 pt-1.5 text-[11px] text-muted tabular-nums">
        <span class="min-w-0 flex-1 truncate">{preview.width} × {preview.height} px · {formatBytes(preview.bytes)}{pending && (outW !== preview.width || outH !== preview.height) ? ` → ${outW} × ${outH} px` : ""}</span>
        <div class="flex shrink-0 items-center gap-0.5">
          <button onclick={() => turn(false)} disabled={busy} class="ico-btn !size-6" title={t("image.rotate_left")} aria-label={t("image.rotate_left")}><RotateCcw size={13} /></button>
          <button onclick={() => turn(true)} disabled={busy} class="ico-btn !size-6" title={t("image.rotate_right")} aria-label={t("image.rotate_right")}><RotateCw size={13} /></button>
          <button onclick={flipH} disabled={busy} class="ico-btn !size-6" title={t("image.flip_h")} aria-label={t("image.flip_h")}><FlipVertical2 size={13} /></button>
          <button onclick={flipV} disabled={busy} class="ico-btn !size-6" title={t("image.flip_v")} aria-label={t("image.flip_v")}><FlipHorizontal2 size={13} /></button>
        </div>
      </div>
    </div>

        </div>
        <div class="min-w-0 space-y-2.5">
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
          {#if bgShow}
            <div>
              <div class="mb-1 flex h-6 items-center justify-between text-[12px]">
                <span class="font-medium">{t("image.brush")}</span>
                {#if strokes.length}<button onclick={undoStroke} disabled={busy} class="ico-btn !size-6" title="{t('image.brush_undo')} ({keys('Ctrl+Z')})" aria-label={t("image.brush_undo")}><Undo2 size={13} /></button>{/if}
              </div>
              <div class="flex gap-1.5">
                <button onclick={() => pickBrush("erase")} disabled={busy} aria-pressed={brush === "erase"} class="chip flex-1 justify-center {brush === 'erase' ? 'is-set' : ''}"><Eraser size={13} />{t("image.brush_erase")}</button>
                <button onclick={() => pickBrush("restore")} disabled={busy} aria-pressed={brush === "restore"} class="chip flex-1 justify-center {brush === 'restore' ? 'is-set' : ''}"><Brush size={13} />{t("image.brush_restore")}</button>
              </div>
            </div>
            {#if brush !== "off"}
              <div>
                <div class="mb-1 flex items-center justify-between text-[12px]"><span class="font-medium">{t("image.brush_size")}</span><span class="badge-val">{brushSize} px</span></div>
                <input type="range" min="4" max="160" step="2" bind:value={brushSize} class="slider" style="--pct:{((brushSize - 4) / 156) * 100}%; --safe:100%" aria-label={t("image.brush_size")} disabled={busy} />
                <p class="mt-1 text-[10.5px] text-muted">{t(brush === "erase" ? "image.brush_hint_erase" : "image.brush_hint_restore")}</p>
              </div>
              <div class="flex items-center gap-2">
                <div class="min-w-0 flex-1">
                  <div class="text-[12px] font-medium">{t("image.brush_edges")}</div>
                  <p class="text-[10.5px] text-muted">{t("image.brush_edges_sub")}</p>
                </div>
                <button role="switch" aria-checked={brushSmart} aria-label={t("image.brush_edges")} onclick={() => (brushSmart = !brushSmart)} disabled={busy} class="switch shrink-0"><span></span></button>
              </div>
            {/if}
          {/if}
          {#if bgErr}<p class="text-[10.5px] text-danger">{friendlyError(bgErr)}</p>{/if}
          {#if saveTarget !== path}<p class="text-[10.5px] text-muted">{t("image.bg_format", { format: outExt.toUpperCase() })}</p>{/if}
        {/if}
      </div>
    </section>

    <section>
      <h3 class="sect">{t("image.crop")}</h3>
      <div class="card space-y-2 px-3 py-2.5">
        {#if crop}
          <div class="flex items-start gap-1.5">
            <div class="flex min-w-0 flex-1 flex-wrap gap-1">
              {#each [FREE, ...ASPECTS] as a (a.id)}
                <button onclick={() => startCrop(a.id)} disabled={busy} class="chip !h-6 !px-2 !text-[11px] {aspect === a.id ? 'is-set' : ''}" aria-pressed={aspect === a.id}>{a.id === "free" ? t("image.aspect_free") : a.id}</button>
              {/each}
            </div>
            <button onclick={() => (crop = null)} class="ico-btn shrink-0" title={t("image.crop_remove")} aria-label={t("image.crop_remove")}><X size={13} /></button>
          </div>
        {:else}
          <button onclick={() => startCrop(FREE.id)} disabled={busy} class="chip w-full justify-center"><Crop size={13} />{t("image.crop_start")}</button>
        {/if}
        {#if cropPx}<p class="text-[10.5px] text-muted"><span class="tabular-nums">{t("image.crop_info", { w: cropPx.w, h: cropPx.h, x: cropPx.x, y: cropPx.y })}</span> {t("image.crop_drag")}</p>{/if}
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
      <h3 class="sect">{t("image.ocr")}</h3>
      <div class="card space-y-2 px-3 py-2.5">
        <div class="flex flex-wrap items-center gap-1.5">
          <button onclick={() => runOcr(null)} disabled={busy || ocrBusy} class="chip !h-6 !gap-1 !px-2.5 !text-[11px]"><ScanText size={12} />{t("image.ocr_all")}</button>
          <button onclick={() => { ocrPick = !ocrPick; ocrSel = null; brush = "off"; }} disabled={busy || ocrBusy} class="chip !h-6 !gap-1 !px-2.5 !text-[11px] {ocrPick ? 'is-set' : ''}" aria-pressed={ocrPick}><SquareDashed size={12} />{t("image.ocr_area")}</button>
        </div>
        {#if ocrPick}<p class="text-[10.5px] text-muted">{t("image.ocr_area_hint")}</p>{/if}
        {#if ocrText !== null}
          {#if ocrText}
            <textarea class="field !h-auto min-h-20 resize-y !py-1.5 text-[12px] leading-snug" rows="5" bind:value={ocrText} spellcheck="false"></textarea>
            <div class="flex items-center justify-end gap-1.5">
              <button onclick={() => (ocrText = null)} class="chip !h-6 !px-2.5 !text-[11px]">{t("image.ocr_clear")}</button>
              <button onclick={copyOcr} class="chip !h-6 !gap-1 !px-2.5 !text-[11px]"><Copy size={12} />{t("image.ocr_copy")}</button>
            </div>
          {:else}
            <p class="text-[11px] text-muted">{t("image.ocr_empty")}</p>
          {/if}
        {/if}
      </div>
    </section>

        </div>
      </div>
    {/if}
    </div>
  </ToolLayout>
{/if}

<style>
  .save-opt {
    display: flex;
    width: 100%;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--fg);
  }
  .save-opt:hover {
    background: rgb(var(--acc-rgb) / 0.14);
  }
</style>
