<script lang="ts">
  import Select from "./Select.svelte";
  import { friendlyError } from "./errors";
  import { listen } from "@tauri-apps/api/event";
  import { ArrowDown, ArrowUp, LoaderCircle, Redo2, Undo2 } from "@lucide/svelte";
  import AudioPlayer from "./AudioPlayer.svelte";
  import { api } from "./api";
  import FilePick from "./FilePick.svelte";
  import OutputLoc from "./OutputLoc.svelte";
  import RunStatus from "./RunStatus.svelte";
  import ToolLayout from "./ToolLayout.svelte";
  import { t, type TKey } from "./i18n.svelte";
  import { app } from "./store.svelte";
  import type { AudioDone, AudioInfo, AudioOp, AudioRequest } from "./types";
  import { basename, formatBytes } from "./util";

  /** the file picked in Files / the header chip */
  const base = $derived(app.audioFor ?? "");
  /**
   * Every single-file result is saved as its own file and becomes the working file: the next edit applies on top of
   * it. `versions[0]` is the original, `cur` the working version (undo / redo move it), `heard` what the player plays.
   */
  let versions = $state<string[]>([]);
  let cur = $state(0);
  let heard = $state(0);
  const path = $derived(versions[cur] ?? base);
  const shown = $derived(versions[heard] ?? path);
  const editing = $derived(heard === cur);

  let info = $state<AudioInfo | null>(null);
  let error = $state("");
  let result = $state<AudioDone | null>(null);
  let loadedBase = "";
  let loadedFor = "";
  $effect(() => {
    const b = base;
    if (!b) {
      loadedBase = "";
      loadedFor = "";
      versions = [];
      info = null;
      return;
    }
    if (b === loadedBase) return;
    loadedBase = b;
    versions = [b];
    cur = 0;
    heard = 0;
    info = null;
    error = "";
    result = null;
    last = [];
    start = "";
    end = "";
  });
  $effect(() => {
    const p = path;
    if (!p || p === loadedFor) return;
    loadedFor = p;
    error = "";
    api
      .audioInfo(p)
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

  const timeRe = /^\d+(:\d{1,2}){0,2}(\.\d+)?$/;
  const badTime = (v: string) => v.trim() !== "" && !timeRe.test(v.trim());
  const toSec = (v: string) => v.trim().split(":").reduce((a, p) => a * 60 + parseFloat(p), 0);
  const dur = (s: number) => {
    const r = Math.round(s);
    const h = Math.floor(r / 3600);
    const m = Math.floor((r % 3600) / 60);
    const sec = String(r % 60).padStart(2, "0");
    return h ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
  };
  const lufs = (v: number) => v.toFixed(1).replace("-", "−");
  const total = $derived(info?.duration ?? null);
  const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : NaN);

  type Mode = "loudness" | "trim" | "fade" | "silence" | "adjust" | "join" | "split";
  let mode = $state<Mode>("loudness");
  const MODES: [Mode, TKey][] = [
    ["loudness", "audio.mode.loudness"],
    ["trim", "audio.mode.trim"],
    ["fade", "audio.mode.fade"],
    ["silence", "audio.mode.silence"],
    ["adjust", "audio.mode.adjust"],
    ["join", "audio.mode.join"],
    ["split", "audio.mode.split"],
  ];
  let outFormat = $state("");
  const FORMATS = ["mp3", "m4a", "opus", "ogg", "flac", "wav"];

  // Loudness
  type Preset = "streaming" | "podcast" | "broadcast" | "custom";
  let preset = $state<Preset>("streaming");
  let customLufs = $state(-16);
  const PRESETS: [Preset, TKey, string][] = [
    ["streaming", "audio.target.streaming", "−14"],
    ["podcast", "audio.target.podcast", "−16"],
    ["broadcast", "audio.target.broadcast", "−23"],
    ["custom", "audio.target.custom", ""],
  ];
  const customBad = $derived(!(num(customLufs) >= -70 && num(customLufs) <= -5));

  // Trim
  let start = $state("");
  let end = $state("");
  const trimBad = $derived(
    badTime(start) ||
      badTime(end) ||
      (!start.trim() && !end.trim()) ||
      (!!start.trim() && !!end.trim() && toSec(end) <= toSec(start)) ||
      (total !== null && !!start.trim() && toSec(start) >= total),
  );
  const clampN = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));
  /** m:ss.cc, seconds with at most two decimals */
  const fmtT = (sec: number) => {
    const cs = Math.round(sec * 100);
    const m = Math.floor(cs / 6000);
    const r = (cs - m * 6000) / 100;
    return `${m}:${r < 10 ? "0" : ""}${r}`;
  };
  /** the trim range the handles show (kept in sync with the two text fields) */
  const trimSel = $derived.by(() => {
    if (total === null || total <= 0) return null;
    const s = start.trim() && !badTime(start) ? clampN(toSec(start), 0, total) : 0;
    const e = end.trim() && !badTime(end) ? clampN(toSec(end), 0, total) : total;
    return e > s ? { start: s, end: e } : { start: Math.min(s, Math.max(0, total - 0.1)), end: total };
  });
  function setSel(s: number, e: number) {
    if (total === null) return;
    start = s < 0.005 ? "" : fmtT(s);
    end = e > total - 0.005 ? "" : fmtT(e);
  }
  const trimLen = $derived.by(() => {
    if (total === null || trimBad) return null;
    const s = start.trim() ? toSec(start) : 0;
    const e = end.trim() ? Math.min(toSec(end), total) : total;
    return e > s ? e - s : null;
  });

  // Fade
  let fadeIn = $state(2);
  let fadeOut = $state(3);
  const fadeBad = $derived(
    !(num(fadeIn) >= 0 && num(fadeOut) >= 0) || (fadeIn <= 0 && fadeOut <= 0) || (total !== null && fadeIn + fadeOut > total),
  );

  // Silence
  let threshold = $state(-45);
  let minGap = $state(0.5);
  let edgesOnly = $state(false);
  const silenceBad = $derived(!(num(threshold) >= -120 && num(threshold) < 0) || !(num(minGap) >= 0.01 && num(minGap) <= 60));

  // Adjust
  type Adj = "volume" | "speed" | "pitch" | "channels";
  let adj = $state<Adj>("volume");
  let volumeDb = $state(3);
  let speedF = $state(1.25);
  let semitones = $state(2);
  let chans = $state<1 | 2>(1);
  const ADJ: [Adj, TKey][] = [["volume", "audio.adj.volume"], ["speed", "audio.adj.speed"], ["pitch", "audio.adj.pitch"], ["channels", "audio.adj.channels"]];
  const adjBad = $derived(
    adj === "volume"
      ? !(num(volumeDb) >= -60 && num(volumeDb) <= 60) || volumeDb === 0
      : adj === "speed"
        ? !(num(speedF) >= 0.5 && num(speedF) <= 4)
        : adj === "pitch"
          ? !(num(semitones) >= -12 && num(semitones) <= 12) || semitones === 0
          : false,
  );

  // Join (queue order, reorderable here)
  let joinOrder = $state<string[]>([]);
  const joinList = $derived.by(() => {
    const files = app.audioFiles;
    const rank = (id: string) => {
      const i = joinOrder.indexOf(id);
      return i < 0 ? Infinity : i;
    };
    return files.map((f, i) => ({ f, i })).sort((a, b) => rank(a.f.id) - rank(b.f.id) || a.i - b.i).map((x) => x.f);
  });
  function move(i: number, d: number) {
    const ids = joinList.map((f) => f.id);
    const j = i + d;
    if (j < 0 || j >= ids.length) return;
    [ids[i], ids[j]] = [ids[j], ids[i]];
    joinOrder = ids;
  }

  // Split
  let everyMin = $state(10);
  const splitBad = $derived(!(num(everyMin) >= 1 / 60) || (total !== null && total <= everyMin * 60));
  const parts = $derived(total && !splitBad ? Math.ceil(total / (everyMin * 60)) : null);
  const splitMarks = $derived.by(() => {
    if (!total || splitBad || everyMin * 60 < total / 200) return [];
    const m: number[] = [];
    for (let t = everyMin * 60; t < total - 0.01; t += everyMin * 60) m.push(t);
    return m;
  });

  // Running job
  let busy = $state<string | null>(null);
  let progress = $state(0);
  let jobId = "";
  let last = $state<string[]>([]);
  $effect(() => {
    let off: (() => void) | undefined;
    let dead = false;
    listen<{ id: string; progress: number }>("audio-progress", (e) => {
      if (e.payload.id === jobId) progress = e.payload.progress;
    }).then((u) => (dead ? u() : (off = u)));
    return () => {
      dead = true;
      off?.();
    };
  });

  async function run(label: TKey, req: AudioOp, name = basename(path)) {
    if (busy) return;
    busy = label;
    progress = 0;
    jobId = `audio-${Date.now()}`;
    result = null;
    const single = req.op !== "join" && req.op !== "split";
    try {
      const r = await api.audioRun({ ...req, id: jobId, to: outFormat || undefined, outputDir: app.outDir(), overwrite: app.settings.overwrite } as AudioRequest);
      last = r.outputs;
      result = r;
      if (single && r.outputs.length === 1) {
        versions = [...versions.slice(0, cur + 1), r.outputs[0]];
        cur = versions.length - 1;
        heard = cur;
        start = "";
        end = "";
      }
      app.addHistory({ kind: "convert", name, outputs: r.outputs, to: r.format, bytes: r.outputBytes ?? undefined });
      const l = r.loudness;
      app.toast("success", `${t(label)}: ${r.outputs.length > 1 ? t("common.file_count", { count: r.outputs.length }) : basename(r.outputs[0])}${l ? ` (${lufs(l.input)} → ${lufs(l.output)} LUFS)` : ""}`);
    } catch (e) {
      const m = String(e);
      if (!/cancel/i.test(m)) app.toast("error", m);
    } finally {
      busy = null;
    }
  }

  const primary = $derived(
    mode === "loudness"
      ? t("audio.normalize")
      : mode === "trim"
        ? `${t("audio.trim")}${trimLen ? ` (${dur(trimLen)})` : ""}`
        : mode === "fade"
          ? t("audio.add_fades")
          : mode === "silence"
            ? t("audio.remove_silence")
            : mode === "adjust"
              ? adj === "volume"
                ? t("audio.volume_n", { n: `${volumeDb > 0 ? "+" : ""}${volumeDb}` })
                : adj === "speed"
                  ? t("audio.speed_n", { n: speedF })
                  : adj === "pitch"
                    ? t("audio.pitch_n", { n: `${semitones > 0 ? "+" : ""}${semitones}` })
                    : chans === 1 ? t("audio.to_mono") : t("audio.to_stereo")
              : mode === "join"
                ? joinList.length > 1 ? t("audio.join_n", { count: joinList.length }) : t("audio.mode.join")
                : parts ? t("audio.split_n", { count: parts }) : t("audio.split"),
  );
  const canRun = $derived(
    !busy &&
      (mode === "join"
        ? joinList.length > 1
        : !!info &&
          (mode === "loudness"
            ? preset !== "custom" || !customBad
            : mode === "trim"
              ? !trimBad
              : mode === "fade"
                ? !fadeBad
                : mode === "silence"
                  ? !silenceBad
                  : mode === "adjust"
                    ? !adjBad
                    : !splitBad)),
  );
  function go() {
    if (!canRun) return;
    const input = path;
    if (mode === "loudness") void run("audio.done.loudness", { op: "normalize", input, target: preset === "custom" ? String(customLufs) : preset });
    else if (mode === "trim") void run("audio.done.trim", { op: "trim", input, start: start.trim() || undefined, end: end.trim() || undefined });
    else if (mode === "fade") void run("audio.done.fade", { op: "fade", input, fadeIn: fadeIn || 0, fadeOut: fadeOut || 0 });
    else if (mode === "silence") void run("audio.done.silence", { op: "silence", input, thresholdDb: threshold, minDuration: minGap, edgesOnly });
    else if (mode === "adjust") {
      if (adj === "volume") void run("audio.done.volume", { op: "volume", input, db: volumeDb });
      else if (adj === "speed") void run("audio.done.speed", { op: "speed", input, factor: speedF });
      else if (adj === "pitch") void run("audio.done.pitch", { op: "pitch", input, semitones });
      else void run("audio.done.channels", { op: "channels", input, channels: chans });
    } else if (mode === "join") void run("audio.done.join", { op: "join", inputs: joinList.map((f) => f.path) }, t("common.audio_count", { count: joinList.length }));
    else void run("audio.done.split", { op: "split", input, every: `${everyMin}m` });
  }
</script>

{#snippet numField(id: string, label: string, value: number, set: (v: number) => void, attrs: { min?: number; max?: number; step?: number })}
  <div class="min-w-0 flex-1">
    <label for={id} class="mb-1 block text-[12px] font-medium">{label}</label>
    <input {id} type="number" class="field" {...attrs} {value} oninput={(e) => set(e.currentTarget.valueAsNumber)} disabled={!!busy} />
  </div>
{/snippet}

{#snippet extra()}
  {#if versions.length > 1}
    {#if cur > 0}
      <div class="seg seg-compact" role="group" aria-label={t("audio.compare")}>
        <button aria-pressed={heard === 0} onclick={() => (heard = 0)}>{t("audio.original")}</button>
        <button aria-pressed={heard === cur} onclick={() => (heard = cur)}>{t("audio.result")}</button>
      </div>
    {/if}
    <button class="chip" onclick={() => { cur -= 1; heard = cur; result = null; start = ""; end = ""; }} disabled={!!busy || cur === 0} title={t("audio.undo")} aria-label={t("audio.undo")}><Undo2 size={13} />{t("audio.undo")}</button>
    {#if cur < versions.length - 1}
      <button class="chip" onclick={() => { cur += 1; heard = cur; result = null; start = ""; end = ""; }} disabled={!!busy} title={t("audio.redo")} aria-label={t("audio.redo")}><Redo2 size={13} /></button>
    {/if}
  {/if}
{/snippet}

{#if !base}
  <ToolLayout><FilePick tool="audio" /></ToolLayout>
{:else}
  <ToolLayout>
    {#snippet footer()}
      <OutputLoc />
      <RunStatus {busy} {progress} {last} oncancel={() => api.cancelJob(jobId)} />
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
        {#if mode !== "join"}
          <div class="card space-y-2 px-3 py-2.5">
            <div class="flex items-baseline justify-between gap-2">
              <span class="min-w-0 truncate text-[12px] font-medium" title={shown}>{basename(shown)}</span>
              {#if editing}
                <span class="flex shrink-0 flex-wrap justify-end gap-1.5 text-[11px] text-muted">
                  <span>{formatBytes(info.sizeBytes)}</span>
                  <span>·</span>
                  <span>{info.channels === 1 ? t("audio.mono") : info.channels === 2 ? t("audio.stereo") : t("audio.channels_n", { count: info.channels })}</span>
                  <span>·</span>
                  <span>{(info.sampleRate / 1000).toFixed(info.sampleRate % 1000 ? 1 : 0)} kHz</span>
                </span>
              {/if}
            </div>
            <AudioPlayer
              path={shown}
              sel={editing && mode === "trim" ? trimSel : null}
              onsel={setSel}
              fades={editing && mode === "fade" && total ? { fin: num(fadeIn) >= 0 ? fadeIn : 0, fout: num(fadeOut) >= 0 ? fadeOut : 0 } : null}
              onfade={(a, b) => {
                fadeIn = a;
                fadeOut = b;
              }}
              marks={editing && mode === "split" ? splitMarks : []}
              {extra}
            />
            {#if !editing}<p class="text-[11px] text-muted">{t("audio.listening_original")}</p>{/if}
          </div>
        {/if}

        {#if app.status && !ffmpeg?.path}
          <div class="warn text-[12px]">{t("audio.ffmpeg_needed")}</div>
        {/if}

        <div class="seg seg-compact" style="flex-wrap:wrap">
          {#each MODES as [m, label] (m)}
            <button aria-pressed={mode === m} onclick={() => (mode = m)} disabled={!!busy} style="flex:1 1 auto">{t(label)}{m === "join" && app.audioFiles.length > 1 ? ` (${app.audioFiles.length})` : ""}</button>
          {/each}
        </div>

        <div class="card space-y-2.5 px-3 py-3">
          {#if mode === "loudness"}
            <div class="seg seg-compact">
              {#each PRESETS as [p, label, v] (p)}
                <button aria-pressed={preset === p} onclick={() => (preset = p)} disabled={!!busy}>{t(label)}{v ? ` ${v}` : ""}</button>
              {/each}
            </div>
            {#if preset === "custom"}
              <div class="flex items-end gap-2">
                {@render numField("a-lufs", t("audio.target_lufs"), customLufs, (v) => (customLufs = v), { min: -70, max: -5, step: 1 })}
                <div class="flex-1"></div>
              </div>
            {/if}
            <p class="text-[11px] text-muted">{t("audio.loudness_hint")}</p>
          {:else if mode === "trim"}
            <div class="flex items-end gap-2">
              <div class="min-w-0 flex-1">
                <label for="a-start" class="mb-1 block text-[12px] font-medium">{t("common.start")}</label>
                <input id="a-start" class="field text-center {badTime(start) ? '!text-danger' : ''}" placeholder="0:00" bind:value={start} disabled={!!busy} spellcheck="false" autocomplete="off" />
              </div>
              <div class="min-w-0 flex-1">
                <label for="a-end" class="mb-1 block text-[12px] font-medium">{t("common.end")}</label>
                <input id="a-end" class="field text-center {badTime(end) ? '!text-danger' : ''}" placeholder={total !== null ? dur(total) : ""} bind:value={end} disabled={!!busy} spellcheck="false" autocomplete="off" />
              </div>
            </div>
            <p class="text-[11px] text-muted">{t("audio.trim_hint")}</p>
          {:else if mode === "fade"}
            <div class="flex items-end gap-2">
              {@render numField("a-fin", t("audio.fade_in"), fadeIn, (v) => (fadeIn = v), { min: 0, step: 0.5 })}
              {@render numField("a-fout", t("audio.fade_out"), fadeOut, (v) => (fadeOut = v), { min: 0, step: 0.5 })}
            </div>
            <p class="text-[11px] text-muted">{t("audio.fade_hint")}</p>
          {:else if mode === "silence"}
            <div class="flex items-end gap-2">
              {@render numField("a-thr", t("audio.threshold"), threshold, (v) => (threshold = v), { min: -120, max: -1, step: 1 })}
              {@render numField("a-gap", t("audio.min_gap"), minGap, (v) => (minGap = v), { min: 0.01, max: 60, step: 0.1 })}
            </div>
            <div class="flex items-center justify-between gap-3 text-[12px]">
              <span class="min-w-0">{t("audio.edges_only")}</span>
              <button role="switch" aria-checked={edgesOnly} aria-label={t("audio.edges_only")} onclick={() => (edgesOnly = !edgesOnly)} disabled={!!busy} class="switch shrink-0"><span></span></button>
            </div>
            <p class="text-[11px] text-muted">{t("audio.silence_hint")}</p>
          {:else if mode === "adjust"}
            <div class="seg seg-compact">
              {#each ADJ as [a, label] (a)}
                <button aria-pressed={adj === a} onclick={() => (adj = a)} disabled={!!busy}>{t(label)}</button>
              {/each}
            </div>
            {#if adj === "volume"}
              <div class="flex items-end gap-2">
                {@render numField("a-vol", t("audio.gain_db"), volumeDb, (v) => (volumeDb = v), { min: -60, max: 60, step: 1 })}
                <div class="flex-1"></div>
              </div>
            {:else if adj === "speed"}
              <div class="seg seg-compact">
                {#each [0.75, 1.25, 1.5, 2] as f (f)}
                  <button onclick={() => (speedF = f)} disabled={!!busy} aria-pressed={speedF === f}>{f}×</button>
                {/each}
              </div>
              <div class="flex items-end gap-2">
                {@render numField("a-speed", t("audio.speed_factor"), speedF, (v) => (speedF = v), { min: 0.5, max: 4, step: 0.05 })}
                <div class="flex-1"></div>
              </div>
              <p class="text-[11px] text-muted">{t("audio.speed_hint")}</p>
            {:else if adj === "pitch"}
              <div class="flex items-end gap-2">
                {@render numField("a-pitch", t("audio.semitones"), semitones, (v) => (semitones = v), { min: -12, max: 12, step: 1 })}
                <div class="flex-1"></div>
              </div>
              <p class="text-[11px] text-muted">{t("audio.pitch_hint")}</p>
            {:else}
              <div class="seg seg-compact">
                <button aria-pressed={chans === 1} onclick={() => (chans = 1)} disabled={!!busy}>{t("audio.mono")}</button>
                <button aria-pressed={chans === 2} onclick={() => (chans = 2)} disabled={!!busy}>{t("audio.stereo")}</button>
              </div>
            {/if}
          {:else if mode === "join"}
            {#if joinList.length < 2}
              <div class="flex items-center gap-2">
                <p class="min-w-0 flex-1 text-[12px] text-muted">{t("audio.join_need_two")}</p>
                <button class="chip shrink-0" onclick={() => app.browseFiles()}>{t("cmd.add_files")}</button>
              </div>
            {:else}
              <ol class="divide-y divide-line overflow-hidden rounded-lg border border-line">
                {#each joinList as f, i (f.id)}
                  <li class="flex items-center gap-2 px-2.5 py-1.5 text-[12px]">
                    <span class="w-4 shrink-0 text-center text-[11px] text-muted tabular-nums">{i + 1}</span>
                    <span class="min-w-0 flex-1 truncate" title={f.path}>{f.name}</span>
                    <button class="ico-btn" onclick={() => move(i, -1)} disabled={!!busy || i === 0} title={t("audio.move_up")} aria-label={t("audio.move_up")}><ArrowUp size={13} /></button>
                    <button class="ico-btn" onclick={() => move(i, 1)} disabled={!!busy || i === joinList.length - 1} title={t("audio.move_down")} aria-label={t("audio.move_down")}><ArrowDown size={13} /></button>
                  </li>
                {/each}
              </ol>
              <p class="text-[11px] text-muted">{t("audio.join_hint")}</p>
            {/if}
          {:else}
            <div class="flex items-end gap-2">
              {@render numField("a-every", t("audio.every_min"), everyMin, (v) => (everyMin = v), { min: 0.1, step: 1 })}
              <div class="flex-1"></div>
            </div>
            <p class="text-[11px] text-muted">{total !== null && splitBad && num(everyMin) > 0 ? t("audio.split_too_short") : t("audio.split_hint")}</p>
          {/if}

          <div class="flex items-end gap-2 border-t border-line pt-2.5">
            <div class="min-w-0 flex-1">
              <label for="a-fmt" class="mb-1 block text-[12px] font-medium">{t("audio.save_as")}</label>
              <Select id="a-fmt" bind:value={outFormat} disabled={!!busy} options={[{ value: "", label: t("audio.keep_format") }, ...FORMATS.map((f) => ({ value: f, label: f.toUpperCase() }))]} />
            </div>
            <div class="flex-1"></div>
          </div>
        </div>

        {#if result}
          {@const l = result.loudness}
          <div class="card space-y-1.5 px-3 py-2.5">
            <div class="flex items-baseline justify-between gap-2">
              <span class="min-w-0 truncate text-[12.5px] font-medium text-ok" title={result.outputs[0]}>
                {result.outputs.length > 1 ? t("common.file_count", { count: result.outputs.length }) : basename(result.outputs[0])}
              </span>
              <span class="shrink-0 text-[11px] text-muted">{result.outputBytes ? formatBytes(result.outputBytes) : ""}</span>
            </div>
            {#if l}
              <div class="flex flex-wrap items-center gap-1.5 text-[11.5px]">
                <span class="badge-val tabular-nums">{lufs(l.input)} → {lufs(l.output)} LUFS</span>
                <span class="text-muted">{t("audio.target_n", { n: lufs(l.target) })} · {t("audio.peak_n", { n: lufs(l.outputTruePeak) })}</span>
              </div>
            {:else}
              <div class="text-[11.5px] text-muted">{result.summary}</div>
            {/if}
          </div>
        {/if}

        <p class="px-1 text-[11px] text-muted">{app.settings.outputMode === "folder" && app.settings.outputDir ? t("audio.saved_note_folder") : t("audio.saved_note")}</p>
      {/if}
    </div>
  </ToolLayout>
{/if}
