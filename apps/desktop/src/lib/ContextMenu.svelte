<script lang="ts">
  import { app } from "./store.svelte";

  let el = $state<HTMLDivElement>();
  let pos = $state({ x: 0, y: 0 });
  const menu = $derived(app.menu);

  // Place at the cursor, then nudge inside the window once measured.
  $effect(() => {
    if (!menu || !el) return;
    const r = el.getBoundingClientRect();
    const m = 6;
    pos = {
      x: Math.max(m, Math.min(menu.x, window.innerWidth - r.width - m)),
      y: Math.max(m, Math.min(menu.y, window.innerHeight - r.height - m)),
    };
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
    class="toast pop-in fixed z-[91] w-max min-w-[170px] rounded-[10px] p-1 text-[12.5px]"
    style="left:{pos.x}px;top:{pos.y}px"
  >
    {#each menu.items as it}
      {#if "separator" in it}
        <div class="my-1 h-px bg-line"></div>
      {:else}
        {@const Icon = it.icon as any}
        <button
          role="menuitem"
          disabled={it.disabled}
          class="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-left whitespace-nowrap hover:bg-surface-2 disabled:pointer-events-none disabled:opacity-40 {it.danger ? 'text-danger' : ''}"
          onclick={() => { app.closeMenu(); it.run(); }}
        >
          {#if Icon}<Icon size={13} class="shrink-0 {it.danger ? '' : 'text-muted'}" />{:else}<span class="size-[13px] shrink-0"></span>{/if}
          {it.label}
        </button>
      {/if}
    {/each}
  </div>
{/if}
