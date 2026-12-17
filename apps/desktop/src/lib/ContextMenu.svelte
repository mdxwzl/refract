<script lang="ts">
  import { ChevronRight } from "@lucide/svelte";
  import { untrack } from "svelte";
  import { app } from "./store.svelte";

  let el = $state<HTMLDivElement>();
  let pos = $state.raw({ x: 0, y: 0 });
  /** index of the open submenu */
  let sub = $state<number | null>(null);
  let flip = $state(false);
  /** neither side has room for a submenu: it opens below its row, over the menu */
  let under = $state(false);
  /** the menu is taller than the window: tighter rows */
  let tight = $state(false);
  const menu = $derived(app.menu);
  const SUB_W = 220;

  // Place at the cursor, then nudge inside the window once measured.
  $effect(() => {
    if (!menu || !el) return;
    const r = el.getBoundingClientRect();
    const m = 6;
    const x = Math.max(m, Math.min(menu.x, window.innerWidth - r.width - m));
    const y = Math.max(m, Math.min(menu.y, window.innerHeight - r.height - m));
    untrack(() => {
      pos = { x, y };
      const roomR = window.innerWidth - (x + r.width);
      flip = roomR < SUB_W && x > roomR;
      under = Math.max(roomR, x) < SUB_W;
      tight = r.height > window.innerHeight - 2 * m - 4;
    });
  });
  $effect(() => {
    void menu;
    untrack(() => (sub = null));
  });

  $effect(() => {
    if (!menu) return;
    const close = () => app.closeMenu();
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.stopPropagation();
        close();
      }
    };
    window.addEventListener("blur", close);
    window.addEventListener("resize", close);
    window.addEventListener("wheel", close, { passive: true, capture: true });
    window.addEventListener("scroll", close, true);
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("blur", close);
      window.removeEventListener("resize", close);
      window.removeEventListener("wheel", close, true);
      window.removeEventListener("scroll", close, true);
      window.removeEventListener("keydown", key, true);
    };
  });
</script>

{#if menu}
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
  <div class="fixed inset-0 z-[90]" onclick={() => app.closeMenu()} oncontextmenu={(e) => { e.preventDefault(); app.closeMenu(); }}></div>
  <div
    bind:this={el}
    role="menu"
    class="toast pop-in fixed z-[91] w-max min-w-[170px] rounded-[10px] p-1 text-[12.5px] {tight ? 'cm-tight' : ''}"
    style="left:{pos.x}px;top:{pos.y}px"
  >
    {#each menu.items as it, i}
      {#if "separator" in it}
        <div class="my-1 h-px bg-line"></div>
      {:else}
        {@const Icon = it.icon as any}
        {#if it.submenu}
          <div class="relative" onmouseenter={() => (sub = i)} role="presentation">
            <button
              role="menuitem"
              aria-haspopup="menu"
              aria-expanded={sub === i}
              class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left whitespace-nowrap hover:bg-surface-2 {sub === i ? 'bg-surface-2' : ''}"
              onclick={() => (sub = sub === i ? null : i)}
            >
              {#if Icon}<Icon size={13} class="shrink-0 text-muted" />{:else}<span class="size-[13px] shrink-0"></span>{/if}
              <span class="flex-1">{it.label}</span>
              <ChevronRight size={12} class="shrink-0 text-muted" />
            </button>
            {#if sub === i}
              <div class="toast pop-in absolute z-[92] w-max min-w-[170px] max-w-[260px] rounded-[10px] p-1 {under ? 'top-full left-3' : flip ? 'top-[-5px] right-full mr-1' : 'top-[-5px] left-full ml-1'}" role="menu">
                {#each it.submenu as sit}
                  {#if !("separator" in sit)}
                    {@const SIcon = sit.icon as any}
                    <button
                      role="menuitem"
                      disabled={sit.disabled}
                      class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left whitespace-nowrap hover:bg-surface-2 disabled:pointer-events-none disabled:opacity-40"
                      onclick={() => { app.closeMenu(); sit.run(); }}
                    >
                      {#if SIcon}<SIcon size={13} class="shrink-0 text-muted" />{/if}
                      <span class="truncate">{sit.label}</span>
                    </button>
                  {/if}
                {/each}
              </div>
            {/if}
          </div>
        {:else}
          <button
            role="menuitem"
            disabled={it.disabled}
            class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left whitespace-nowrap hover:bg-surface-2 disabled:pointer-events-none disabled:opacity-40 {it.danger ? 'text-danger' : ''}"
            onmouseenter={() => (sub = null)}
            onclick={() => { app.closeMenu(); it.run(); }}
          >
            {#if Icon}<Icon size={13} class="shrink-0 {it.danger ? '' : 'text-muted'}" />{:else}<span class="size-[13px] shrink-0"></span>{/if}
            {it.label}
          </button>
        {/if}
      {/if}
    {/each}
  </div>
{/if}

<style>
  .cm-tight :global(button[role="menuitem"]) {
    padding-block: 3px;
  }
  .cm-tight :global(.my-1) {
    margin-block: 2px;
  }
</style>
