<script lang="ts">
  import { t } from "./i18n.svelte";
  import { X } from "@lucide/svelte";
  import { api } from "./api";
  import { isMac } from "./platform";
  import { app } from "./store.svelte";

  let recording = $state(false);
  let held = $state<string[]>([]);

  const MODS: [keyof KeyboardEvent, string][] = [
    ["ctrlKey", "Ctrl"],
    ["altKey", "Alt"],
    ["shiftKey", "Shift"],
    ["metaKey", "Super"],
  ];
  const MOD_CODES = /^(Control|Alt|Shift|Meta|OS)(Left|Right)?$/;

  /** KeyboardEvent.code → accelerator key name understood by the shell. */
  function keyName(code: string): string | null {
    if (/^Key[A-Z]$/.test(code)) return code.slice(3);
    if (/^Digit\d$/.test(code)) return code.slice(5);
    if (/^F\d{1,2}$/.test(code)) return code;
    if (/^Numpad\d$/.test(code)) return code;
    const ok = ["Space", "Enter", "Tab", "Backspace", "Delete", "Insert", "Home", "End", "PageUp", "PageDown", "ArrowUp", "ArrowDown", "ArrowLeft", "ArrowRight", "Backquote", "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "Semicolon", "Quote", "Comma", "Period", "Slash"];
    return ok.includes(code) ? code : null;
  }
  const PRETTY: Record<string, string> = {
    ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→", Backquote: "`", Minus: "-", Equal: "=",
    BracketLeft: "[", BracketRight: "]", Backslash: "\\", Semicolon: ";", Quote: "'", Comma: ",", Period: ".", Slash: "/",
    ...(isMac ? { Ctrl: "⌃", Alt: "⌥", Shift: "⇧", Super: "⌘" } : {}),
  };
  const parts = $derived(recording ? held : (app.settings.shortcut?.split("+") ?? []));

  async function apply(acc: string | null) {
    const prev = app.settings.shortcut;
    try {
      await api.setShortcut(acc);
      app.settings.shortcut = acc ?? undefined;
      app.persist();
    } catch (e) {
      app.toast("error", String(e));
      api.setShortcut(prev ?? null).catch(() => {});
    }
  }
  function start() {
    recording = true;
    held = [];
    // Don't let the current shortcut fire while recording a new one.
    api.setShortcut(null).catch(() => {});
  }
  function stop(restore: boolean) {
    recording = false;
    held = [];
    if (restore) api.setShortcut(app.settings.shortcut ?? null).catch(() => {});
  }
  function onkeydown(e: KeyboardEvent) {
    if (!recording) {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        start();
      }
      return;
    }
    e.preventDefault();
    e.stopPropagation();
    const mods = MODS.filter(([k]) => e[k]).map(([, n]) => n);
    if (e.code === "Escape" && !mods.length) return stop(true);
    if ((e.code === "Backspace" || e.code === "Delete") && !mods.length) {
      stop(false);
      apply(null);
      return;
    }
    if (MOD_CODES.test(e.code)) {
      held = mods;
      return;
    }
    const key = keyName(e.code);
    if (!key) return;
    // A bare letter would steal normal typing; F-keys are fine alone.
    if (!mods.length && !/^F\d/.test(key)) {
      held = [key];
      return;
    }
    const acc = [...mods, key].join("+");
    stop(false);
    apply(acc);
  }
  function onkeyup(e: KeyboardEvent) {
    if (recording) held = MODS.filter(([k]) => e[k]).map(([, n]) => n);
  }
</script>

<div class="flex shrink-0 items-center gap-1">
  <button
    class="shortcut {recording ? 'is-rec' : ''}"
    onclick={() => (recording ? stop(true) : start())}
    onblur={() => recording && stop(true)}
    {onkeydown}
    {onkeyup}
    aria-label={recording ? t("settings.shortcut_press") : app.settings.shortcut ? t("settings.shortcut_change", { keys: app.settings.shortcut }) : t("settings.shortcut_record")}
  >
    {#if parts.length}
      {#each parts as p, i (i)}<span class="kbd">{PRETTY[p] ?? p}</span>{/each}
      {#if recording}<span class="text-muted">…</span>{/if}
    {:else}
      <span class={recording ? "text-accent" : "text-muted"}>{recording ? t("settings.shortcut_keys") : t("settings.shortcut_set")}</span>
    {/if}
  </button>
  {#if app.settings.shortcut && !recording}
    <button class="ico-btn !size-6" onclick={() => apply(null)} title={t("settings.shortcut_remove")} aria-label={t("settings.shortcut_remove")}><X size={12} /></button>
  {/if}
</div>
