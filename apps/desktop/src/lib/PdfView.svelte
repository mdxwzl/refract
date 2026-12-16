<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { Download, ExternalLink, FolderOpen, LoaderCircle, RotateCw, ScanText, Scissors, Square, Trash2, FileOutput } from "@lucide/svelte";
  import { api } from "./api";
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
</script>

{#snippet field(id: string, label: string, placeholder: string, value: string, set: (v: string) => void)}
  <div class="min-w-0 flex-1">
    <label for={id} class="mb-1 block text-[12px] font-medium">{label}</label>
    <input {id} class="field" {placeholder} {value} oninput={(e) => set(e.currentTarget.value)} disabled={!!busy} spellcheck="false" autocomplete="off" />
  </div>
{/snippet}

<div class="min-h-0 flex-1 space-y-2.5 overflow-y-auto px-3 pb-3" style="max-height:520px">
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

    {#if busy}
      <div class="card px-3 py-2.5">
        <div class="flex items-center gap-2 text-[12px]">
          <LoaderCircle size={13} class="animate-spin text-accent" />
          <span class="min-w-0 flex-1 truncate">{busy === "Recognised" ? "Recognising text…" : "Working…"}</span>
          <span class="badge-val tabular-nums">{Math.round(progress * 100)}%</span>
          <button onclick={() => api.cancelJob(jobId)} class="ico-btn" title="Cancel" aria-label="Cancel"><Square size={12} /></button>
        </div>
        <div class="mt-2 h-1 overflow-hidden rounded-full bg-surface-2"><div class="h-full rounded-full bg-accent transition-[width] duration-200" style="width:{Math.max(3, progress * 100)}%"></div></div>
      </div>
    {:else if last.length}
      <div class="card flex items-center gap-2 px-3 py-2 text-[12px]">
        <span class="min-w-0 flex-1 truncate" title={last[0]}>{last.length > 1 ? `${last.length} files` : basename(last[0])}</span>
        <button onclick={() => api.openPath(last[0]).catch(fail)} class="chip"><ExternalLink size={12} />Open</button>
        <button onclick={() => api.revealPath(last[0]).catch(fail)} class="chip"><FolderOpen size={12} />Show</button>
      </div>
    {/if}

    <section>
      <h3 class="sect">Rotate</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="flex items-end gap-2">
          {@render field("pdf-rot-pages", "Page numbers", "All pages", rotatePages, (v) => (rotatePages = v))}
        </div>
        <div class="seg seg-compact">
          {#each [90, 180, 270] as a (a)}
            <button onclick={() => rotate(a)} disabled={!!busy} aria-pressed="false" title="Rotate {a} degrees clockwise" class="flex items-center justify-center gap-1.5">
              <RotateCw size={12} />{a}°
            </button>
          {/each}
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">Pages</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="flex items-end gap-2">
          {@render field("pdf-pages", "Page numbers", "1-3, 5, 7-", pages, (v) => (pages = v))}
        </div>
        <div class="flex gap-2">
          <button onclick={extract} disabled={!!busy || !pages.trim()} class="chip flex-1 justify-center"><FileOutput size={13} />Extract pages</button>
          <button onclick={remove} disabled={!!busy || !pages.trim()} class="chip flex-1 justify-center"><Trash2 size={13} />Delete pages</button>
        </div>
        <p class="text-[10.5px] text-muted">A trailing dash runs to the last page (7- = page 7 to the end). Extract keeps the order you type.</p>
      </div>
    </section>

    <section>
      <h3 class="sect">Split</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="seg seg-compact">
          <button aria-pressed={splitMode === "every"} onclick={() => (splitMode = "every")} disabled={!!busy}>Every page</button>
          <button aria-pressed={splitMode === "ranges"} onclick={() => (splitMode = "ranges")} disabled={!!busy}>By ranges</button>
        </div>
        {#if splitMode === "ranges"}
          <div class="flex items-end gap-2">
            {@render field("pdf-ranges", "Ranges (one file each)", "1-3, 4-6, 7-", ranges, (v) => (ranges = v))}
          </div>
        {/if}
        <button onclick={split} disabled={!!busy || (splitMode === "ranges" && !ranges.trim())} class="chip w-full justify-center"><Scissors size={13} />Split into a folder</button>
      </div>
    </section>

    <section>
      <h3 class="sect">Make searchable (OCR)</h3>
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
          <div class="flex items-end gap-2">
            <div class="min-w-0 flex-1">
              <label for="pdf-lang" class="mb-1 block text-[12px] font-medium">Language</label>
              <select id="pdf-lang" class="field" bind:value={lang} disabled={!!busy}>
                {#each langs as l (l)}<option value={l}>{l}</option>{/each}
              </select>
            </div>
            <button onclick={ocr} disabled={!!busy || !langs.length} class="btn-primary shrink-0"><ScanText size={14} />Make searchable</button>
          </div>
          <p class="text-[10.5px] text-muted">{info.hasText ? "This PDF already has text; OCR re-reads every page as an image." : "Pages are rendered at 300 dpi and read page by page."}</p>
        {/if}
      </div>
    </section>

    <p class="px-1 text-[11px] text-muted">Results are saved next to the original{app.settings.outputMode === "folder" && app.settings.outputDir ? " (in your output folder)" : ""}; the file itself is never changed.</p>
  {/if}
</div>
