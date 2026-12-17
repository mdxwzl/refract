<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { Combine, Download, LoaderCircle, RotateCw, ScanText, Scissors, Trash2, FileOutput } from "@lucide/svelte";
  import { api } from "./api";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { app } from "./store.svelte";
  import type { PdfInfo, PdfOp, PdfRequest } from "./types";
  import { basename, formatBytes } from "./util";

  const path = $derived(app.pdfFor ?? "");

  let info = $state<PdfInfo | null>(null);
  let error = $state("");
  let loadedFor = "";
  $effect(() => {
    const p = path;
    if (!p || p === loadedFor) return;
    loadedFor = p;
    info = null;
    error = "";
    last = [];
    rotatePages = pages = ranges = "";
    api
      .pdfInfo(p)
      .then((i) => {
        if (p === path) info = i;
      })
      .catch((e) => {
        if (p === path) error = String(e);
      });
  });

  // OCR languages (an error here means Tesseract is not installed)
  let langs = $state<string[]>([]);
  let langError = $state("");
  let lang = $state(app.settings.ocrLang ?? "eng");
  const tess = $derived(app.status?.tools.find((t) => t.key === "tesseract"));
  function loadLangs() {
    api
      .pdfLangs()
      .then((l) => {
        langs = l;
        langError = "";
        if (!l.includes(lang)) lang = l.includes("eng") ? "eng" : (l[0] ?? "eng");
      })
      .catch((e) => (langError = String(e)));
  }
  $effect(() => {
    if (!app.status) app.refreshStatus();
    app.toolsVersion;
    loadLangs();
  });

  // Fields
  let rotatePages = $state("");
  let pages = $state("");
  let splitMode = $state<"every" | "ranges">("every");
  let ranges = $state("");

  // Running job
  let busy = $state<string | null>(null);
  let progress = $state(0);
  let jobId = "";
  let last = $state<string[]>([]);
  $effect(() => {
    let off: (() => void) | undefined;
    let dead = false;
    listen<{ id: string; progress: number }>("pdf-progress", (e) => {
      if (e.payload.id === jobId) progress = e.payload.progress;
    }).then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  });

  async function run(label: string, req: PdfOp) {
    if (busy || !path) return;
    busy = label;
    progress = 0;
    jobId = `pdf-${Date.now()}`;
    try {
      const r = await api.pdfRun({ ...req, id: jobId, outputDir: app.outDir(), overwrite: app.settings.overwrite } as PdfRequest);
      last = r.outputs;
      app.addHistory({ kind: "convert", name: basename(path), outputs: r.outputs, to: "pdf", bytes: r.outputBytes ?? undefined });
      app.toast("success", `${label}: ${r.summary}${r.outputs.length === 1 ? ` (${basename(r.outputs[0])})` : ""}`);
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) app.toast("error", m);
    } finally {
      busy = null;
    }
  }
  const rotate = (angle: number) => run("Rotated", { op: "rotate", input: path, angle, pages: rotatePages.trim() || undefined });
  const extract = () => run("Extracted", { op: "extract", input: path, pages });
  const remove = () => run("Deleted", { op: "delete", input: path, pages });
  const split = () => run("Split", { op: "split", input: path, ranges: splitMode === "ranges" ? ranges : undefined });
  function ocr() {
    app.settings.ocrLang = lang;
    app.persist();
    return run("Recognised", { op: "ocr", input: path, lang });
  }

  const mm = (pt: number) => Math.round((pt * 25.4) / 72);
  const paper = (w: number, h: number) => {
    const [a, b] = [Math.min(w, h), Math.max(w, h)];
    const near = (x: number, y: number) => Math.abs(x - y) < 3;
    return near(a, 595) && near(b, 842) ? "A4" : near(a, 612) && near(b, 792) ? "Letter" : near(a, 420) && near(b, 595) ? "A5" : "";
  };
  const fail = (e: unknown) => app.toast("error", String(e));
  // What the footer button does
  type Mode = "rotate" | "pages" | "split" | "ocr" | "merge";
  let mode = $state<Mode>("rotate");
  let angle = $state(90);
  let pagesOp = $state<"extract" | "delete">("extract");
  let a4 = $state(false);
  const MODES: [Mode, string][] = [["rotate", "Rotate"], ["pages", "Pages"], ["split", "Split"], ["ocr", "OCR"], ["merge", "Merge"]];
  const mergeList = $derived(app.mergeable);
  const primary = $derived(
    mode === "rotate" ? `Rotate ${angle}°` : mode === "pages" ? (pagesOp === "extract" ? "Extract pages" : "Delete pages") : mode === "split" ? "Split" : mode === "ocr" ? "Make searchable" : `Merge ${mergeList.length}`,
  );
  const canRun = $derived(
    !busy && !app.merging && (mode === "rotate" ? true : mode === "pages" ? !!pages.trim() : mode === "split" ? splitMode === "every" || !!ranges.trim() : mode === "ocr" ? !!langs.length && !langError : mergeList.length > 1),
  );
  function go() {
    if (!canRun) return;
    if (mode === "rotate") void rotate(angle);
    else if (mode === "pages") void (pagesOp === "extract" ? extract() : remove());
    else if (mode === "split") void split();
    else if (mode === "ocr") void ocr();
    else void app.mergeQueue(a4);
  }

</script>

{#snippet field(id: string, label: string, placeholder: string, value: string, set: (v: string) => void)}
  <div class="min-w-0 flex-1">
    <label for={id} class="mb-1 block text-[12px] font-medium">{label}</label>
    <input {id} class="field" {placeholder} {value} oninput={(e) => set(e.currentTarget.value)} disabled={!!busy} spellcheck="false" autocomplete="off" />
  </div>
{/snippet}

{#if !path && !mergeList.length}
  <ToolLayout><FilePick tool="pdf" /></ToolLayout>
{:else if !path}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      <div class="min-w-0 flex-1 text-right text-[12px] text-muted">{mergeList.length} files in Files</div>
      <button onclick={() => app.mergeQueue(a4)} disabled={mergeList.length < 2 || app.merging} class="btn-primary shrink-0">
        {#if app.merging}<LoaderCircle size={14} class="animate-spin" />Merging…{:else}<Combine size={14} />Merge {mergeList.length}{/if}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[560px] space-y-3">
      <FilePick tool="pdf" />
      {#if mergeList.length > 1}
        <label class="flex items-center gap-2 px-1 text-[12px]"><input type="checkbox" bind:checked={a4} />Fit images onto A4 pages when merging</label>
      {/if}
    </div>
  </ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      {#if app.merging}
        <RunStatus busy="Merging" progress={-1} label="Merging…" />
      {:else}
        <RunStatus {busy} {progress} label={busy === "Recognised" ? "Recognising text…" : "Working…"} {last} oncancel={() => api.cancelJob(jobId)} />
      {/if}
      <button onclick={go} disabled={!canRun} class="btn-primary shrink-0">
        {#if busy || app.merging}<LoaderCircle size={14} class="animate-spin" />Working…{:else}{primary}{/if}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[640px] space-y-2.5">
      {#if error}
        <div class="warn text-[12px] text-danger">{error}</div>
      {:else if !info}
        <div class="flex h-24 items-center justify-center text-muted"><LoaderCircle size={15} class="animate-spin" /></div>
      {:else}
        <div class="card px-3 py-2.5">
          <div class="flex items-baseline justify-between gap-2">
            <span class="text-[14px] font-medium tabular-nums">{info.pages} page{info.pages === 1 ? "" : "s"}</span>
            <span class="truncate text-[11.5px] text-muted">
              {mm(info.widthPt)} × {mm(info.heightPt)} mm{paper(info.widthPt, info.heightPt) ? ` (${paper(info.widthPt, info.heightPt)})` : ""} · {formatBytes(info.sizeBytes)}
            </span>
          </div>
          <div class="mt-1.5 flex flex-wrap gap-1.5 text-[11px]">
            <span class="badge-val">{info.hasText ? "Has text" : "No text layer"}</span>
            <span class="badge-val">PDF {info.version}</span>
            {#if info.encrypted}<span class="badge-val is-risky">Was protected</span>{/if}
          </div>
        </div>

        <div class="seg seg-compact">
          {#each MODES as [m, label] (m)}
            <button aria-pressed={mode === m} onclick={() => (mode = m)} disabled={!!busy}>{label}{m === "merge" && mergeList.length > 1 ? ` (${mergeList.length})` : ""}</button>
          {/each}
        </div>

        {#if mode === "rotate"}
          <div class="card space-y-2.5 px-3 py-3">
            {@render field("pdf-rot-pages", "Page numbers", "All pages", rotatePages, (v) => (rotatePages = v))}
            <div class="seg seg-compact">
              {#each [90, 180, 270] as a (a)}
                <button onclick={() => (angle = a)} disabled={!!busy} aria-pressed={angle === a} title="Rotate {a} degrees clockwise" class="flex items-center justify-center gap-1.5">
                  <RotateCw size={12} />{a}°
                </button>
              {/each}
            </div>
          </div>
        {:else if mode === "pages"}
          <div class="card space-y-2.5 px-3 py-3">
            {@render field("pdf-pages", "Page numbers", "1-3, 5, 7-", pages, (v) => (pages = v))}
            <div class="seg seg-compact">
              <button onclick={() => (pagesOp = "extract")} disabled={!!busy} aria-pressed={pagesOp === "extract"} class="flex items-center justify-center gap-1.5"><FileOutput size={12} />Extract pages</button>
              <button onclick={() => (pagesOp = "delete")} disabled={!!busy} aria-pressed={pagesOp === "delete"} class="flex items-center justify-center gap-1.5"><Trash2 size={12} />Delete pages</button>
            </div>
            <p class="text-[10.5px] text-muted">A trailing dash runs to the last page (7- = page 7 to the end). Extract keeps the order you type.</p>
          </div>
        {:else if mode === "split"}
          <div class="card space-y-2.5 px-3 py-3">
            <div class="seg seg-compact">
              <button aria-pressed={splitMode === "every"} onclick={() => (splitMode = "every")} disabled={!!busy}>Every page</button>
              <button aria-pressed={splitMode === "ranges"} onclick={() => (splitMode = "ranges")} disabled={!!busy}>By ranges</button>
            </div>
            {#if splitMode === "ranges"}
              {@render field("pdf-ranges", "Ranges (one file each)", "1-3, 4-6, 7-", ranges, (v) => (ranges = v))}
            {/if}
            <p class="flex items-center gap-1.5 text-[10.5px] text-muted"><Scissors size={11} />Splits into a folder next to the original.</p>
          </div>
        {:else if mode === "ocr"}
          <div class="card space-y-2.5 px-3 py-3">
            {#if langError}
              <div class="warn flex items-center gap-2">
                <span class="min-w-0 flex-1 text-[11.5px]">Tesseract is needed for OCR.</span>
                {#if tess?.canInstall}
                  <button onclick={() => app.install("tesseract")} disabled={app.installing.includes("tesseract")} class="btn-primary !h-6 !gap-1 !px-2 !text-[11px]">
                    {#if app.installing.includes("tesseract")}<LoaderCircle size={11} class="animate-spin" />Installing…{:else}<Download size={11} />Install{/if}
                  </button>
                {/if}
              </div>
            {:else}
              <div class="min-w-0">
                <label for="pdf-lang" class="mb-1 block text-[12px] font-medium">Language</label>
                <select id="pdf-lang" class="field" bind:value={lang} disabled={!!busy}>
                  {#each langs as l (l)}<option value={l}>{l}</option>{/each}
                </select>
              </div>
              <p class="flex items-center gap-1.5 text-[10.5px] text-muted"><ScanText size={11} />{info.hasText ? "This PDF already has text; OCR re-reads every page as an image." : "Pages are rendered at 300 dpi and read page by page."}</p>
            {/if}
          </div>
        {:else}
          <div class="card px-3 py-3">
            {#if mergeList.length > 1}
              <div class="mb-2 text-[12px]">Merges the PDFs and images in Files, in this order:</div>
              <ol class="space-y-1">
                {#each mergeList as m, k (m.id)}
                  <li class="flex items-center gap-2 text-[12px]"><span class="badge-val w-6 text-center">{k + 1}</span><span class="min-w-0 flex-1 truncate">{m.name}</span></li>
                {/each}
              </ol>
              <label class="mt-3 flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={a4} />Fit images onto A4 pages</label>
            {:else}
              <p class="text-[12px] text-muted">Add at least two PDFs or images to Files to merge them into one PDF.</p>
            {/if}
          </div>
        {/if}

        <p class="px-1 text-[11px] text-muted">Results are saved next to the original{app.settings.outputMode === "folder" && app.settings.outputDir ? " (in your output folder)" : ""}; the file itself is never changed.</p>
      {/if}
    </div>
  </ToolLayout>
{/if}
