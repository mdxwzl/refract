<script lang="ts">
  import { ChevronDown, Check, Search } from "@lucide/svelte";
  import { tick } from "svelte";
  import { fuzzy } from "./util";

  export type SelectOption = { value: string; label: string; disabled?: boolean; title?: string; hint?: string; keywords?: string[] };
  let {
    value = $bindable(""),
    options,
    onchange,
    disabled = false,
    id,
    ariaLabel,
    class: cls = "",
    style = "",
    search,
    noResults = "",
  }: {
    value?: string;
    options: SelectOption[];
    onchange?: (v: string) => void;
    disabled?: boolean;
    id?: string;
    ariaLabel?: string;
    class?: string;
    style?: string;
    /** Placeholder of the search box; leaving it out means no search. */
    search?: string;
    noResults?: string;
  } = $props();

  let open = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let list = $state<HTMLDivElement>();
  let active = $state(-1);
  let query = $state("");
  let input = $state<HTMLInputElement>();
  let pos = $state({ left: 0, top: 0, width: 0, maxH: 240, up: false });

  const current = $derived(options.find((o) => o.value === value));
  const shown = $derived.by(() => {
    const q = query.trim();
    if (!q) return options;
    return options
      .map((o) => ({ o, s: fuzzy(q, o.label, o.hint ?? "", ...(o.keywords ?? [])) }))
      .filter((x) => x.s >= 0)
      .sort((a, b) => b.s - a.s)
      .map((x) => x.o);
  });

  async function show() {
    if (disabled || !trigger) return;
    const r = trigger.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 8;
    const above = r.top - 8;
    const cap = search ? 320 : 260;
    const want = Math.min(cap, options.length * 30 + (search ? 44 : 8));
    const up = below < want && above > below;
    const maxH = Math.max(80, Math.min(cap, up ? above : below));
    const width = Math.max(r.width, search ? 250 : 120);
    const left = Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    pos = { left, top: up ? r.top - 4 : r.bottom + 4, width, maxH, up };
    active = Math.max(0, options.findIndex((o) => o.value === value));
    query = "";
    open = true;
    await tick();
    input?.focus({ preventScroll: true });
    list?.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: "nearest" });
  }
  function close(refocus = true) {
    open = false;
    if (refocus) trigger?.focus();
  }
  function pick(o: SelectOption) {
    if (o.disabled) return;
    value = o.value;
    onchange?.(o.value);
    close();
  }
  function move(d: number) {
    if (!shown.length) return;
    let i = active;
    for (let n = 0; n < shown.length; n++) {
      i = (i + d + shown.length) % shown.length;
      if (!shown[i].disabled) break;
    }
    active = i;
    tick().then(() => list?.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: "nearest" }));
  }
  function onsearch() {
    active = Math.max(0, query.trim() ? 0 : shown.findIndex((o) => o.value === value));
    tick().then(() => list?.querySelector<HTMLElement>('[data-active="true"]')?.scrollIntoView({ block: "nearest" }));
  }
  function onkey(e: KeyboardEvent) {
    if (!open) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        show();
      }
      return;
    }
    if (e.key === "ArrowDown") { e.preventDefault(); move(1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
    else if (e.key === "Enter" || (e.key === " " && !search)) { e.preventDefault(); e.stopPropagation(); if (shown[active]) pick(shown[active]); }
    else if (e.key === "Escape") { e.preventDefault(); e.stopPropagation(); close(); }
    else if (e.key === "Tab") close(false);
  }
  function outside(e: PointerEvent) {
    if (!open) return;
    const n = e.target as Node;
    if (trigger?.contains(n) || list?.contains(n)) return;
    open = false;
  }
</script>

<svelte:window onpointerdown={outside} onresize={() => (open = false)} onblur={() => (open = false)} />

<button
  bind:this={trigger}
  {id}
  type="button"
  class="field sel-trigger {cls}"
  {style}
  {disabled}
  aria-haspopup="listbox"
  aria-expanded={open}
  aria-label={ariaLabel}
  onclick={() => (open ? close() : show())}
  onkeydown={onkey}
>
  <span class="sel-text">{current?.label ?? ""}</span>
  <ChevronDown size={13} class="sel-chev" />
</button>

{#if open}
  <div
    bind:this={list}
    class="sel-pop toast"
    class:sel-up={pos.up}
    style="left:{pos.left}px; width:{pos.width}px; max-height:{pos.maxH}px; {pos.up ? `bottom:${window.innerHeight - pos.top}px` : `top:${pos.top}px`}"
  >
    {#if search}
      <div class="sel-search">
        <Search size={13} class="shrink-0 text-muted" />
        <input
          bind:this={input}
          bind:value={query}
          oninput={onsearch}
          onkeydown={onkey}
          placeholder={search}
          aria-label={search}
          spellcheck="false"
          autocomplete="off"
        />
      </div>
    {/if}
    <div class="sel-list" role="listbox" aria-label={ariaLabel}>
      {#each shown as o, i (o.value)}
        <div
          role="option"
          tabindex="-1"
          aria-selected={o.value === value}
          aria-disabled={o.disabled}
          title={o.title}
          data-active={i === active}
          class="sel-opt"
          class:sel-sel={o.value === value}
          class:sel-act={i === active}
          class:sel-dis={o.disabled}
          onpointermove={() => !o.disabled && (active = i)}
          onclick={() => pick(o)}
          onkeydown={() => {}}
        >
          <span class="sel-label" class:sel-fixed={o.hint}>{o.label}</span>
          {#if o.hint}<span class="sel-hint">{o.hint}</span>{/if}
          {#if o.value === value}<Check size={13} class="shrink-0" />{/if}
        </div>
      {:else}
        <div class="sel-none">{noResults}</div>
      {/each}
    </div>
  </div>
{/if}

<style>
  .sel-trigger {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    text-align: left;
    cursor: pointer;
  }
  .sel-trigger:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .sel-text {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sel-trigger :global(.sel-chev) {
    flex-shrink: 0;
    opacity: 0.6;
  }
  .sel-pop {
    position: fixed;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding: 0;
    border-radius: 10px;
  }
  /* opening upwards: keep the search box next to the trigger, so it stays put as the list shrinks */
  .sel-up {
    flex-direction: column-reverse;
  }
  .sel-up .sel-search {
    border-top: 1px solid var(--border);
    border-bottom: 0;
  }
  .sel-list {
    min-height: 0;
    overflow-y: auto;
    padding: 4px;
  }
  .sel-search {
    display: flex;
    flex-shrink: 0;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
  }
  .sel-search input {
    min-width: 0;
    flex: 1;
    background: transparent;
    color: var(--fg);
    font-size: 12.5px;
    outline: none;
  }
  .sel-search input::placeholder {
    color: var(--muted);
  }
  .sel-none {
    padding: 16px 8px;
    text-align: center;
    font-size: 12px;
    color: var(--muted);
  }
  .sel-fixed {
    flex-shrink: 0;
  }
  .sel-hint {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
    font-weight: 400;
    color: var(--muted);
  }
  .sel-opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    height: 28px;
    padding: 0 8px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--fg);
    cursor: pointer;
  }
  .sel-label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sel-act {
    background: rgb(var(--acc-rgb) / 0.14);
  }
  .sel-sel {
    color: var(--accent);
    font-weight: 500;
  }
  .sel-dis {
    opacity: 0.35;
    cursor: not-allowed;
  }
</style>
