<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { Undo2 } from "@lucide/svelte";
  import { api } from "./api";
  import { t } from "./i18n.svelte";
  import { formatBytes } from "./util";

  type Side = { path: string; bytes?: number | null };
  let { original, result = null, onrevert, video = $bindable(null), compact = false }: { compact?: boolean; original: Side; result?: Side | null; onrevert?: () => void; video?: HTMLVideoElement | null } = $props();

  let which = $state<"original" | "result">("original");
  let src = $state("");
  const shown = $derived(which === "result" && result ? result : original);
  const ext = $derived(shown.path.split(".").pop()?.toLowerCase() ?? "");
  const isImg = $derived(["gif", "jpg", "jpeg", "png", "webp", "avif", "bmp", "svg"].includes(ext));
  const isVid = $derived(["mp4", "webm", "mkv", "mov", "m4v", "avi", "ogv"].includes(ext));

  // a new result switches the preview to it; losing it goes back to the original
  $effect(() => {
    which = result ? "result" : "original";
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

<div class="card overflow-hidden p-0">
  <div class="pv-stage" class:compact>
    {#if !src}
      <span></span>
    {:else if isImg}
      <img {src} alt="" class="pv-media" class:compact draggable="false" />
    {:else if isVid}
      {#key src}
        <!-- svelte-ignore a11y_media_has_caption -->
        <video bind:this={video} {src} controls preload="metadata" class="pv-media" class:compact></video>
      {/key}
    {/if}
  </div>
  {#if result}
    <div class="flex items-center gap-2 border-t border-line px-3 py-2">
      <div class="seg seg-compact" role="group" aria-label={t("preview.compare")}>
        <button aria-pressed={which === "original"} onclick={() => (which = "original")}>
          {t("preview.original")}{#if original.bytes} · {formatBytes(original.bytes)}{/if}
        </button>
        <button aria-pressed={which === "result"} onclick={() => (which = "result")}>
          {t("preview.result")}{#if result.bytes} · {formatBytes(result.bytes)}{/if}
        </button>
      </div>
      <div class="flex-1"></div>
      <button class="chip" onclick={onrevert}><Undo2 size={13} />{t("preview.back")}</button>
    </div>
  {/if}
</div>

<style>
  .pv-stage {
    display: flex;
    align-items: center;
    justify-content: center;
    min-height: 120px;
    max-height: 260px;
    background: color-mix(in srgb, #000 35%, var(--surface-2, #12161f));
  }
  .pv-stage.compact {
    min-height: 90px;
    max-height: 32vh;
  }
  .pv-media.compact {
    max-height: 32vh;
  }
  .pv-media {
    display: block;
    max-width: 100%;
    max-height: 260px;
    object-fit: contain;
  }
</style>
