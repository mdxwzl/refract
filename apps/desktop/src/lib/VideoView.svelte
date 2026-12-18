<script lang="ts">
  import Select from "./Select.svelte";
  import { friendlyError } from "./errors";
  import { listen } from "@tauri-apps/api/event";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { AudioLines, Captions, Gauge, LoaderCircle, RotateCw, Scissors, VolumeX } from "@lucide/svelte";
  import { api } from "./api";
  import MediaPreview from "./MediaPreview.svelte";
  import Trimline from "./Trimline.svelte";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { t, type TKey } from "./i18n.svelte";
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
    result = null;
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
  let clipTo = $state<"gif" | "mp4" | "webm">("mp4");
  let fps = $state(12);
  let clipWidth = $state("");
  let fast = $state(false);
  let pvVideo = $state<HTMLVideoElement | null>(null);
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

  const trimS = $derived(info && !badTime(start) && start.trim() ? Math.min(toSec(start), info.duration) : 0);
  const trimE = $derived(info && !badTime(end) && end.trim() ? Math.min(toSec(end), info.duration) : (info?.duration ?? 0));
  const fmtT = (sec: number) => {
    const m = Math.floor(sec / 60);
    const r = (sec - m * 60).toFixed(2).replace(/\.?0+$/, "");
    return `${m}:${r.padStart(r.includes(".") ? 5 : 2, "0")}`;
  };
  function trimChange(s: number, e: number) {
    start = s <= 0.005 ? "" : fmtT(s);
    end = info && e >= info.duration - 0.005 ? "" : fmtT(e);
  }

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
    const r = await openDialog({ title: t("video.subtitle_file"), filters: [{ name: t("video.subtitles_filter"), extensions: ["srt", "vtt", "ass", "ssa"] }] });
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
  /** the latest video / GIF result, shown against the original; the file itself is never touched */
  let result = $state<{ path: string; bytes: number | null } | null>(null);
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

  async function run(label: TKey, req: VideoOp) {
    if (busy || !path) return;
    busy = label;
    progress = 0;
    jobId = `video-${Date.now()}`;
    try {
      const r = await api.videoRun({ ...req, id: jobId, outputDir: app.outDir(), overwrite: app.settings.overwrite } as VideoRequest);
      last = r.outputs;
      result = /\.(mp4|webm|mkv|mov|m4v|gif)$/i.test(r.outputs[0] ?? "") ? { path: r.outputs[0], bytes: r.outputBytes ?? null } : null;
      app.addHistory({ kind: "convert", name: basename(path), outputs: r.outputs, to: r.format, bytes: r.outputBytes ?? undefined });
      app.toast("success", `${t(label)}: ${basename(r.outputs[0])} (${r.summary}${r.outputBytes ? `, ${formatBytes(r.outputBytes)}` : ""})`);
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) app.toast("error", m);
    } finally {
      busy = null;
    }
  }
  const saveClip = () =>
    run("video.done.clip", {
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
  const mute = () => run("video.done.muted", { op: "mute", input: path });
  const audio = () => run("video.done.audio", { op: "audio", input: path, to: audioTo });
  const subs = () =>
    run("video.done.subs", { op: "subs", input: path, srt: useWhisper ? undefined : srt, whisper: useWhisper, model, language, fontSize, margin });
  const speed = (f: number) => run("video.done.speed", { op: "speed", input: path, factor: f });
  const rotate = (angle: number) => run("video.done.rotated", { op: "rotate", input: path, angle });

  const dur = (s: number) => {
    const r = Math.round(s * 10) / 10;
    const m = Math.floor(r / 60);
    const sec = r - m * 60;
    return `${m}:${sec % 1 === 0 ? String(sec).padStart(2, "0") : sec.toFixed(1).padStart(4, "0")}`;
  };
  const fail = (e: unknown) => app.toast("error", String(e));
  const LANGS: [string, string][] = [["auto", "auto"], ["en", "English"], ["de", "Deutsch"], ["fr", "Français"], ["es", "Español"], ["it", "Italiano"], ["nl", "Nederlands"], ["pt", "Português"], ["ja", "日本語"], ["zh", "中文"]];
  // What the footer button does
  type Mode = "clip" | "sound" | "subs" | "adjust";
  let mode = $state<Mode>("clip");
  let soundOp = $state<"mute" | "extract">("extract");
  let adjOp = $state<"speed" | "rotate">("speed");
  let speedF = $state(2);
  let rotAngle = $state(90);
  const MODES: [Mode, TKey][] = [["clip", "video.mode.clip"], ["sound", "video.mode.sound"], ["subs", "video.mode.subs"], ["adjust", "video.mode.adjust"]];
  const primary = $derived(
    mode === "clip"
      ? `${t("video.save_clip")}${clipLen ? ` (${dur(clipLen)})` : ""}`
      : mode === "sound"
        ? soundOp === "mute" ? t("video.remove_sound") : t("video.extract_as", { format: audioTo.toUpperCase() })
        : mode === "subs"
          ? t("video.burn_in")
          : adjOp === "speed" ? t("video.speed_n", { n: speedF }) : t("video.rotate_n", { n: rotAngle }),
  );
  const canRun = $derived(
    !busy && !!info && (mode === "clip" ? !rangeBad : mode === "sound" ? info.hasAudio : mode === "subs" ? useWhisper || !!srt : true),
  );
  function go() {
    if (!canRun) return;
    if (mode === "clip") void saveClip();
    else if (mode === "sound") void (soundOp === "mute" ? mute() : audio());
    else if (mode === "subs") void subs();
    else void (adjOp === "speed" ? speed(speedF) : rotate(rotAngle));
  }
</script>

{#if !path}
  <ToolLayout><FilePick tool="video" /></ToolLayout>
{:else}
  {#snippet hdr()}
    <div class="mx-auto max-w-[640px] space-y-2">
      <MediaPreview compact bind:video={pvVideo} original={{ path, bytes: info?.sizeBytes }} {result} onrevert={() => (result = null)} range={mode === "clip" && info && info.duration > 0 ? { start: trimS, end: trimE } : null}>
        {#snippet trim()}
          {#if info}<Trimline {path} duration={info.duration} video={pvVideo} start={trimS} end={trimE} disabled={!!busy} onchange={trimChange} />{/if}
        {/snippet}
      </MediaPreview>
    </div>
  {/snippet}
  <ToolLayout header={info && !error ? hdr : undefined}>
    {#snippet footer()}
      <OutputLoc />
      <RunStatus {busy} {progress} label={busy === "video.done.subs" && useWhisper ? t("video.listening") : t("common.working")} {last} oncancel={() => api.cancelJob(jobId)} />
      <button onclick={go} disabled={!canRun} class="btn-primary shrink-0">
        {#if busy}<LoaderCircle size={14} class="animate-spin" />{t("common.working")}{:else}{primary}{/if}
      </button>
    {/snippet}
    <div class="mx-auto max-w-[640px] space-y-2.5">
      {#if error}
        <div class="warn text-[12px] text-danger">{friendlyError(error)}</div>
      {:else if !info}
        <div class="flex h-24 items-center justify-center text-muted"><LoaderCircle size={15} class="animate-spin" /></div>
      {:else}
        <div class="flex items-baseline gap-2 px-1 text-[11.5px] text-muted">
          <span class="text-[13px] font-medium tabular-nums text-fg">{dur(info.duration)}</span>
          <span class="truncate">{info.width} × {info.height} · {formatBytes(info.sizeBytes)} · {info.hasAudio ? t("video.has_sound") : t("video.no_sound")}</span>
        </div>

        {#if app.status && !ffmpeg?.path}
          <div class="warn text-[12px]">{t("video.ffmpeg_needed")}</div>
        {/if}

        <div class="seg seg-compact">
          {#each MODES as [m, label] (m)}
            <button aria-pressed={mode === m} onclick={() => (mode = m)} disabled={!!busy}>{t(label)}</button>
          {/each}
        </div>

        {#if mode === "clip"}
          <div class="card space-y-2.5 px-3 py-3">
            <div class="flex items-end gap-2">
              <div class="min-w-0 flex-1">
                <label for="v-start" class="mb-1 block text-[12px] font-medium">{t("common.start")}</label>
                <input id="v-start" class="field text-center {badTime(start) ? '!text-danger' : ''}" placeholder="0:00" bind:value={start} disabled={!!busy} spellcheck="false" autocomplete="off" />
              </div>
              <div class="min-w-0 flex-1">
                <label for="v-end" class="mb-1 block text-[12px] font-medium">{t("common.end")}</label>
                <input id="v-end" class="field text-center {badTime(end) ? '!text-danger' : ''}" placeholder={dur(info.duration)} bind:value={end} disabled={!!busy} spellcheck="false" autocomplete="off" />
              </div>
            </div>
            <div class="seg seg-compact">
              {#each ["mp4", "gif", "webm"] as c (c)}
                <button aria-pressed={clipTo === c} onclick={() => (clipTo = c as typeof clipTo)} disabled={!!busy}>{t("video.as_format", { format: c === "gif" ? "GIF" : c === "mp4" ? "MP4" : "WebM" })}</button>
              {/each}
            </div>
            <div class="flex items-end gap-2">
              {#if clipTo === "gif"}
                <div class="min-w-0 flex-1">
                  <label for="v-fps" class="mb-1 block text-[12px] font-medium">{t("video.fps")}</label>
                  <input id="v-fps" type="number" min="1" max="30" class="field" bind:value={fps} disabled={!!busy} />
                </div>
              {/if}
              <div class="min-w-0 flex-1">
                <label for="v-w" class="mb-1 block text-[12px] font-medium">{t("video.width_px")}</label>
                <input id="v-w" type="number" min="16" class="field" placeholder={clipTo === "gif" ? "480" : t("common.original")} bind:value={clipWidth} disabled={!!busy} />
              </div>
            </div>
            {#if clipTo === "gif"}
              <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={looping} disabled={!!busy} />{t("video.loop")}</label>
            {:else if clipTo === "mp4"}
              <label class="flex items-center gap-2 text-[12px]"><input type="checkbox" bind:checked={fast} disabled={!!busy} />{t("video.fast_cut")}</label>
            {/if}
          </div>
        {:else if mode === "sound"}
          <div class="card space-y-2.5 px-3 py-3">
            <div class="seg seg-compact">
              <button aria-pressed={soundOp === "extract"} onclick={() => (soundOp = "extract")} disabled={!!busy} class="flex items-center justify-center gap-1.5"><AudioLines size={12} />{t("video.extract_audio")}</button>
              <button aria-pressed={soundOp === "mute"} onclick={() => (soundOp = "mute")} disabled={!!busy} class="flex items-center justify-center gap-1.5"><VolumeX size={12} />{t("video.remove_sound")}</button>
            </div>
            {#if soundOp === "extract"}
              <div class="min-w-0">
                <label for="v-audio" class="mb-1 block text-[12px] font-medium">{t("video.extract_audio_as")}</label>
                <Select id="v-audio" bind:value={audioTo} disabled={!!busy} options={["mp3", "m4a", "wav", "flac", "opus"].map((f) => ({ value: f, label: f.toUpperCase() }))} />
              </div>
            {:else}
              <p class="text-[11px] text-muted">{t("video.remove_sound_hint")}</p>
            {/if}
            {#if !info.hasAudio}<p class="text-[11px] text-warn">{t("video.no_sound_note")}</p>{/if}
          </div>
        {:else if mode === "subs"}
          <div class="card space-y-2.5 px-3 py-3">
            <div class="flex items-center gap-2">
              <span class="min-w-0 flex-1 truncate text-[12px] {srt && !useWhisper ? '' : 'text-muted'}" title={srt}>{useWhisper ? t("video.generated_whisper") : srt ? basename(srt) : t("video.no_file")}</span>
              <button onclick={chooseSrt} disabled={!!busy} class="chip shrink-0">{t("common.choose")}</button>
            </div>
            <label class="flex items-center gap-2 text-[12px] {whisperReady ? '' : 'text-muted'}">
              <input type="checkbox" bind:checked={useWhisper} disabled={!!busy || !whisperReady} />
              {t("video.use_whisper")}{#if !whisperReady} {t("video.whisper_install")}{/if}
            </label>
            {#if useWhisper}
              <div class="flex items-end gap-2">
                <div class="min-w-0 flex-1">
                  <label for="v-model" class="mb-1 block text-[12px] font-medium">{t("common.model")}</label>
                  <Select id="v-model" bind:value={model} disabled={!!busy} options={models.map((m) => ({ value: m, label: m }))} />
                </div>
                <div class="min-w-0 flex-1">
                  <label for="v-lang" class="mb-1 block text-[12px] font-medium">{t("common.language")}</label>
                  <Select id="v-lang" bind:value={language} disabled={!!busy} options={LANGS.map(([v, l]) => ({ value: v, label: v === "auto" ? t("video.detect") : l }))} />
                </div>
              </div>
            {/if}
            <div class="flex items-end gap-2">
              <div class="min-w-0 flex-1">
                <label for="v-fs" class="mb-1 block text-[12px] font-medium">{t("video.font_size")}</label>
                <input id="v-fs" type="number" min="8" max="96" class="field" bind:value={fontSize} disabled={!!busy} />
              </div>
              <div class="min-w-0 flex-1">
                <label for="v-mg" class="mb-1 block text-[12px] font-medium">{t("video.bottom_margin")}</label>
                <input id="v-mg" type="number" min="0" max="120" class="field" bind:value={margin} disabled={!!busy} />
              </div>
            </div>
            <p class="flex items-center gap-1.5 text-[10.5px] text-muted"><Captions size={11} />{t("video.burn_hint")}</p>
          </div>
        {:else}
          <div class="card space-y-2.5 px-3 py-3">
            <div class="seg seg-compact">
              <button aria-pressed={adjOp === "speed"} onclick={() => (adjOp = "speed")} disabled={!!busy} class="flex items-center justify-center gap-1.5"><Gauge size={12} />{t("video.speed")}</button>
              <button aria-pressed={adjOp === "rotate"} onclick={() => (adjOp = "rotate")} disabled={!!busy} class="flex items-center justify-center gap-1.5"><RotateCw size={12} />{t("video.rotate")}</button>
            </div>
            {#if adjOp === "speed"}
              <div class="seg seg-compact">
                {#each [0.5, 1.5, 2, 4] as f (f)}
                  <button onclick={() => (speedF = f)} disabled={!!busy} aria-pressed={speedF === f}>{f}×</button>
                {/each}
              </div>
            {:else}
              <div class="seg seg-compact">
                {#each [90, 180, 270] as a (a)}
                  <button onclick={() => (rotAngle = a)} disabled={!!busy} aria-pressed={rotAngle === a} title={t("video.rotate_title", { n: a })}>{a}°</button>
                {/each}
              </div>
            {/if}
          </div>
        {/if}

        <p class="px-1 text-[11px] text-muted">{app.settings.outputMode === "folder" && app.settings.outputDir ? t("video.saved_note_folder") : t("video.saved_note")}</p>
      {/if}
    </div>
  </ToolLayout>
{/if}
