<script lang="ts">
  import { listen } from "@tauri-apps/api/event";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { AudioLines, Captions, ExternalLink, FolderOpen, Gauge, LoaderCircle, RotateCw, Scissors, Square, VolumeX } from "@lucide/svelte";
  import { api } from "./api";
  import { app } from "./store.svelte";
  import type { VideoInfo, VideoOp, VideoRequest } from "./types";
  import { basename, formatBytes } from "./util";

  const path = $derived(app.videoFor ?? "");

  let info = $state<VideoInfo | null>(null);
  let error = $state("");
  let loadedFor = "";
  $effect(() => {
    const p = path;
    if (!p || p === loadedFor) return;
    loadedFor = p;
    info = null;
    error = "";
    last = [];
    api
      .videoInfo(p)
      .then((i) => {
        if (p === path) info = i;
      })
      .catch((e) => {
        if (p === path) error = String(e);
      });
  });
  $effect(() => {
    if (!app.status) app.refreshStatus();
  });

  const ffmpeg = $derived(app.status?.tools.find((t) => t.key === "ffmpeg"));
  const whisperTool = $derived(app.status?.tools.find((t) => t.key === "whisper"));
  const models = $derived(app.status?.whisperModels ?? []);
  const whisperReady = $derived(!!whisperTool?.path && models.length > 0);

  // Clip
  let start = $state("");
  let end = $state("");
  let clipTo = $state<"gif" | "mp4" | "webm">("gif");
  let fps = $state(12);
  let clipWidth = $state("");
  let fast = $state(false);
  let looping = $state(true);
  const timeRe = /^\d+(:\d{1,2}){0,2}(\.\d+)?$/;
  const badTime = (v: string) => v.trim() !== "" && !timeRe.test(v.trim());
  const toSec = (v: string) => v.trim().split(":").reduce((a, p) => a * 60 + parseFloat(p), 0);
  const rangeBad = $derived(badTime(start) || badTime(end) || (!!start.trim() && !!end.trim() && !badTime(start) && !badTime(end) && toSec(end) <= toSec(start)));
  const clipLen = $derived.by(() => {
    if (!info || rangeBad) return null;
    const s = start.trim() ? toSec(start) : 0;
    const e = end.trim() ? Math.min(toSec(end), info.duration) : info.duration;
    return e > s ? e - s : null;
  });

  // Subtitles
  let srt = $state("");
  let useWhisper = $state(false);
  let model = $state("base");
  let language = $state("auto");
  let fontSize = $state(24);
  let margin = $state(20);
  $effect(() => {
    if (models.length && !models.includes(model)) model = models.includes("base") ? "base" : models[0];
  });
  async function chooseSrt() {
    const r = await openDialog({ title: "Subtitle file", filters: [{ name: "Subtitles", extensions: ["srt", "vtt", "ass", "ssa"] }] });
    if (typeof r === "string") {
      srt = r;
      useWhisper = false;
    }
  }

  // Audio / speed / rotate
  let audioTo = $state("mp3");

  // Running job
  let busy = $state<string | null>(null);
  let progress = $state(0);
  let jobId = "";
  let last = $state<string[]>([]);
  $effect(() => {
    let off: (() => void) | undefined;
    let dead = false;
    listen<{ id: string; progress: number }>("video-progress", (e) => {
      if (e.payload.id === jobId) progress = e.payload.progress;
    }).then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  });

  async function run(label: string, req: VideoOp) {
    if (busy || !path) return;
    busy = label;
    progress = 0;
    jobId = `video-${Date.now()}`;
    try {
      const r = await api.videoRun({ ...req, id: jobId, outputDir: app.outDir(), overwrite: app.settings.overwrite } as VideoRequest);
      last = r.outputs;
      app.addHistory({ kind: "convert", name: basename(path), outputs: r.outputs, to: r.format, bytes: r.outputBytes ?? undefined });
      app.toast("success", `${label}: ${basename(r.outputs[0])} (${r.summary}${r.outputBytes ? `, ${formatBytes(r.outputBytes)}` : ""})`);
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) app.toast("error", m);
    } finally {
      busy = null;
    }
  }
  const saveClip = () =>
    run("Clip saved", {
      op: "clip",
      input: path,
      start: start.trim() || undefined,
      end: end.trim() || undefined,
      to: clipTo,
      fps: clipTo === "gif" ? fps : undefined,
      width: Number(clipWidth) > 0 ? Number(clipWidth) : undefined,
      fast: fast && clipTo === "mp4",
      looping,
    });
  const mute = () => run("Muted", { op: "mute", input: path });
  const audio = () => run("Audio saved", { op: "audio", input: path, to: audioTo });
  const subs = () =>
    run("Subtitled", { op: "subs", input: path, srt: useWhisper ? undefined : srt, whisper: useWhisper, model, language, fontSize, margin });
  const speed = (f: number) => run("Speed changed", { op: "speed", input: path, factor: f });
  const rotate = (angle: number) => run("Rotated", { op: "rotate", input: path, angle });

  const dur = (s: number) => {
    const t = Math.round(s * 10) / 10;
    const m = Math.floor(t / 60);
    const sec = t - m * 60;
    return `${m}:${sec % 1 === 0 ? String(sec).padStart(2, "0") : sec.toFixed(1).padStart(4, "0")}`;
  };
  const fail = (e: unknown) => app.toast("error", String(e));
  const LANGS: [string, string][] = [["auto", "Detect"], ["en", "English"], ["de", "German"], ["fr", "French"], ["es", "Spanish"], ["it", "Italian"], ["nl", "Dutch"], ["pt", "Portuguese"], ["ja", "Japanese"], ["zh", "Chinese"]];
</script>

<div class="min-h-0 flex-1 space-y-2.5 overflow-y-auto px-3 pb-3" style="max-height:520px">
  {#if error}
    <div class="warn text-[12px] text-danger">{error}</div>
  {:else if !info}
    <div class="flex h-24 items-center justify-center text-muted"><LoaderCircle size={15} class="animate-spin" /></div>
  {:else}
    <div class="card px-3 py-2.5">
      <div class="flex items-baseline justify-between gap-2">
        <span class="text-[14px] font-medium tabular-nums">{dur(info.duration)}</span>
        <span class="truncate text-[11.5px] text-muted">{info.width} × {info.height} · {formatBytes(info.sizeBytes)}</span>
      </div>
      <div class="mt-1.5 flex flex-wrap gap-1.5 text-[11px]">
        <span class="badge-val">{info.hasAudio ? "Has sound" : "No sound"}</span>
      </div>
    </div>

    {#if app.status && !ffmpeg?.path}
      <div class="warn text-[12px]">FFmpeg is needed for video tools. Install it in Settings, Engines.</div>
    {/if}

    {#if busy}
      <div class="card px-3 py-2.5">
        <div class="flex items-center gap-2 text-[12px]">
          <LoaderCircle size={13} class="animate-spin text-accent" />
          <span class="min-w-0 flex-1 truncate">{busy === "Subtitled" && useWhisper ? "Listening, then burning in…" : "Working…"}</span>
          <span class="badge-val tabular-nums">{Math.round(progress * 100)}%</span>
          <button onclick={() => api.cancelJob(jobId)} class="ico-btn" title="Cancel" aria-label="Cancel"><Square size={12} /></button>
        </div>
        <div class="mt-2 h-1 overflow-hidden rounded-full bg-surface-2"><div class="h-full rounded-full bg-accent transition-[width] duration-200" style="width:{Math.max(3, progress * 100)}%"></div></div>
      </div>
    {:else if last.length}
      <div class="card flex items-center gap-2 px-3 py-2 text-[12px]">
        <span class="min-w-0 flex-1 truncate" title={last[0]}>{basename(last[0])}</span>
        <button onclick={() => api.openPath(last[0]).catch(fail)} class="chip"><ExternalLink size={12} />Open</button>
        <button onclick={() => api.revealPath(last[0]).catch(fail)} class="chip"><FolderOpen size={12} />Show</button>
      </div>
    {/if}

    <section>
      <h3 class="sect">Clip</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="flex items-end gap-2">
          <div class="min-w-0 flex-1">
            <label for="v-start" class="mb-1 block text-[12px] font-medium">Start</label>
            <input id="v-start" class="field text-center {badTime(start) ? '!text-danger' : ''}" placeholder="0:00" bind:value={start} disabled={!!busy} spellcheck="false" autocomplete="off" />
          </div>
          <div class="min-w-0 flex-1">
            <label for="v-end" class="mb-1 block text-[12px] font-medium">End</label>
            <input id="v-end" class="field text-center {badTime(end) ? '!text-danger' : ''}" placeholder={dur(info.duration)} bind:value={end} disabled={!!busy} spellcheck="false" autocomplete="off" />
          </div>
        </div>
        <div class="seg seg-compact">
          {#each ["gif", "mp4", "webm"] as t (t)}
            <button aria-pressed={clipTo === t} onclick={() => (clipTo = t as typeof clipTo)} disabled={!!busy}>{t === "gif" ? "As GIF" : t === "mp4" ? "As MP4" : "As WebM"}</button>
          {/each}
        </div>
        <div class="flex items-end gap-2">
          {#if clipTo === "gif"}
            <div class="min-w-0 flex-1">
              <label for="v-fps" class="mb-1 block text-[12px] font-medium">Frames per second</label>
              <input id="v-fps" type="number" min="1" max="30" class="field" bind:value={fps} disabled={!!busy} />
            </div>
          {/if}
          <div class="min-w-0 flex-1">
            <label for="v-w" class="mb-1 block text-[12px] font-medium">Width (px)</label>
            <input id="v-w" type="number" min="16" class="field" placeholder={clipTo === "gif" ? "480" : "Original"} bind:value={clipWidth} disabled={!!busy} />
          </div>
        </div>
        {#if clipTo === "gif"}
          <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={looping} disabled={!!busy} />Loop forever</label>
        {:else if clipTo === "mp4"}
          <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={fast} disabled={!!busy} />Fast cut (no re-encoding, snaps to keyframes)</label>
        {/if}
        <button onclick={saveClip} disabled={!!busy || rangeBad} class="btn-primary w-full justify-center">
          <Scissors size={14} />Save clip{clipLen ? ` (${dur(clipLen)})` : ""}
        </button>
      </div>
    </section>

    <section>
      <h3 class="sect">Sound</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <button onclick={mute} disabled={!!busy || !info.hasAudio} class="chip w-full justify-center"><VolumeX size={13} />Remove sound (keeps the picture as is)</button>
        <div class="flex items-end gap-2">
          <div class="min-w-0 flex-1">
            <label for="v-audio" class="mb-1 block text-[12px] font-medium">Extract audio as</label>
            <select id="v-audio" class="field" bind:value={audioTo} disabled={!!busy}>
              {#each ["mp3", "m4a", "wav", "flac", "opus"] as f (f)}<option value={f}>{f.toUpperCase()}</option>{/each}
            </select>
          </div>
          <button onclick={audio} disabled={!!busy || !info.hasAudio} class="chip shrink-0" style="height:34px"><AudioLines size={13} />Extract</button>
        </div>
      </div>
    </section>

    <section>
      <h3 class="sect">Subtitles</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="flex items-center gap-2">
          <span class="min-w-0 flex-1 truncate text-[12px] {srt && !useWhisper ? '' : 'text-muted'}" title={srt}>{useWhisper ? "Generated with Whisper" : srt ? basename(srt) : "No file chosen"}</span>
          <button onclick={chooseSrt} disabled={!!busy} class="chip shrink-0">Choose file…</button>
        </div>
        <label class="flex items-center gap-2 text-[12px] {whisperReady ? '' : 'text-muted'}">
          <input type="checkbox" bind:checked={useWhisper} disabled={!!busy || !whisperReady} />
          Generate with Whisper{#if !whisperReady} (install Whisper in Settings){/if}
        </label>
        {#if useWhisper}
          <div class="flex items-end gap-2">
            <div class="min-w-0 flex-1">
              <label for="v-model" class="mb-1 block text-[12px] font-medium">Model</label>
              <select id="v-model" class="field" bind:value={model} disabled={!!busy}>{#each models as m (m)}<option value={m}>{m}</option>{/each}</select>
            </div>
            <div class="min-w-0 flex-1">
              <label for="v-lang" class="mb-1 block text-[12px] font-medium">Language</label>
              <select id="v-lang" class="field" bind:value={language} disabled={!!busy}>{#each LANGS as [v, l] (v)}<option value={v}>{l}</option>{/each}</select>
            </div>
          </div>
        {/if}
        <div class="flex items-end gap-2">
          <div class="min-w-0 flex-1">
            <label for="v-fs" class="mb-1 block text-[12px] font-medium">Font size</label>
            <input id="v-fs" type="number" min="8" max="96" class="field" bind:value={fontSize} disabled={!!busy} />
          </div>
          <div class="min-w-0 flex-1">
            <label for="v-mg" class="mb-1 block text-[12px] font-medium">Bottom margin</label>
            <input id="v-mg" type="number" min="0" max="120" class="field" bind:value={margin} disabled={!!busy} />
          </div>
        </div>
        <button onclick={subs} disabled={!!busy || (!useWhisper && !srt)} class="chip w-full justify-center"><Captions size={13} />Burn in subtitles</button>
      </div>
    </section>

    <section>
      <h3 class="sect">Speed and rotation</h3>
      <div class="card space-y-2.5 px-3 py-3">
        <div class="seg seg-compact">
          {#each [0.5, 1.5, 2, 4] as f (f)}
            <button onclick={() => speed(f)} disabled={!!busy} aria-pressed="false" class="flex items-center justify-center gap-1.5"><Gauge size={12} />{f}×</button>
          {/each}
        </div>
        <div class="seg seg-compact">
          {#each [90, 180, 270] as a (a)}
            <button onclick={() => rotate(a)} disabled={!!busy} aria-pressed="false" title="Rotate {a} degrees clockwise" class="flex items-center justify-center gap-1.5"><RotateCw size={12} />{a}°</button>
          {/each}
        </div>
      </div>
    </section>

    <p class="px-1 text-[11px] text-muted">Results are saved next to the original{app.settings.outputMode === "folder" && app.settings.outputDir ? " (in your output folder)" : ""}; the video itself is never changed.</p>
  {/if}
</div>
