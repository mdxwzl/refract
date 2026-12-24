<script lang="ts">
  import { isIdle } from "./idle";

  /** The Refract prism: three facets in spectrum colors. */
  let { size = 22, glow = false, shimmer = false }: { size?: number; glow?: boolean; shimmer?: boolean } = $props();
  const uid = Math.random().toString(36).slice(2, 8);

  // The sheen crosses the logo every 9 seconds. Started from here because an endless CSS animation also costs a
  // redraw per frame during its long pause.
  let sheen = $state<SVGRectElement>();
  $effect(() => {
    const el = sheen;
    if (!el || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    const play = () => {
      if (isIdle()) return;
      const at = (x: number) => ({ transform: `translateX(${x}px) skewX(-18deg)` });
      el.animate([at(-30), at(34)], { duration: 1260, easing: "cubic-bezier(0.4, 0, 0.2, 1)" });
    };
    const timer = setInterval(play, 9000);
    return () => clearInterval(timer);
  });
</script>

<svg data-tauri-drag-region class="shrink-0 {glow ? 'logo-glow' : 'logo'}" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <defs>
    <linearGradient id="l{uid}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" style="stop-color: var(--sp0)" /><stop offset="1" style="stop-color: var(--accent)" /></linearGradient>
    <linearGradient id="r{uid}" x1="1" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color: var(--sp3l)" /><stop offset="1" style="stop-color: var(--sp3)" /></linearGradient>
    <clipPath id="c{uid}"><polygon points="12,2.5 21.5,21 2.5,21" /></clipPath>
    <linearGradient id="s{uid}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#fff" stop-opacity="0" /><stop offset="0.5" stop-color="#fff" stop-opacity="0.7" /><stop offset="1" stop-color="#fff" stop-opacity="0" /></linearGradient>
    <linearGradient id="b{uid}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" style="stop-color: var(--base)" /><stop offset="1" style="stop-color: var(--base2)" /></linearGradient>
  </defs>
  <g stroke-linejoin="round" stroke-width="1">
    <polygon points="12,2.5 2.5,21 12,16" fill="url(#l{uid})" stroke="url(#l{uid})" />
    <polygon points="12,2.5 21.5,21 12,16" fill="url(#r{uid})" stroke="url(#r{uid})" />
    <polygon points="2.5,21 21.5,21 12,16" fill="url(#b{uid})" stroke="url(#b{uid})" />
  </g>
  <path d="M12 2.5V16M2.5 21 12 16l9.5 5" stroke="#fff" stroke-opacity="0.5" stroke-width="0.6" stroke-linecap="round" fill="none" />
  {#if shimmer}
    <g clip-path="url(#c{uid})"><rect bind:this={sheen} class="logo-sheen" x="0" y="0" width="7" height="24" fill="url(#s{uid})" /></g>
  {/if}
</svg>
