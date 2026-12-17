<script lang="ts">
  import { ChevronDown, Check } from "@lucide/svelte";
  import { tick } from "svelte";

  export type SelectOption = { value: string; label: string; disabled?: boolean; title?: string };
  let {
    value = $bindable(""),
    options,
    onchange,
    disabled = false,
    id,
    ariaLabel,
    class: cls = "",
    style = "",
  }: {
    value?: string;
    options: SelectOption[];
    onchange?: (v: string) => void;
    disabled?: boolean;
    id?: string;
    ariaLabel?: string;
    class?: string;
    style?: string;
  } = $props();

  let open = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let list = $state<HTMLDivElement>();
  let active = $state(-1);
  let pos = $state({ left: 0, top: 0, width: 0, maxH: 240, up: false });

  const current = $derived(options.find((o) => o.value === value));

  async function show() {
    if (disabled || !trigger) return;
    const r = trigger.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 8;
    const above = r.top - 8;
    const want = Math.min(260, options.length * 30 + 8);
    const up = below < want && above > below;
    const maxH = Math.max(80, Math.min(260, up ? above : below));
    const width = Math.max(r.width, 120);
    const left = Math.max(8, Math.min(r.left, window.innerWidth - width - 8));
    pos = { left, top: up ? r.top - 4 : r.bottom + 4, width, maxH, up };
    active = Math.max(0, options.findIndex((o) => o.value === value));
    open = true;
    await tick();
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
    if (!options.length) return;
    let i = active;
    for (let n = 0; n < options.length; n++) {
      i = (i + d + options.length) % options.length;
      if (!options[i].disabled) break;
    }
    active = i;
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
    else if (e.key === "Enter" || e.key === " ") { e.preventDefault(); if (options[active]) pick(options[active]); }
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
    role="listbox"
    style="left:{pos.left}px; width:{pos.width}px; max-height:{pos.maxH}px; {pos.up ? `bottom:${window.innerHeight - pos.top}px` : `top:${pos.top}px`}"
  >
    {#each options as o, i (o.value)}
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
        onpointerenter={() => !o.disabled && (active = i)}
        onclick={() => pick(o)}
        onkeydown={() => {}}
      >
        <span class="sel-label">{o.label}</span>
        {#if o.value === value}<Check size={13} />{/if}
      </div>
    {/each}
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
    overflow-y: auto;
    padding: 4px;
    border-radius: 10px;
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
