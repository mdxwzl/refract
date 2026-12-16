<script lang="ts">
  /** The Refract prism: three facets in spectrum colors. */
  let { size = 22, glow = false }: { size?: number; glow?: boolean } = $props();
  const uid = Math.random().toString(36).slice(2, 8);
</script>

<svg data-tauri-drag-region class="shrink-0 {glow ? 'logo-glow' : 'logo'}" width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
  <defs>
    <linearGradient id="l{uid}" x1="0" y1="0" x2="1" y2="1"><stop offset="0" style="stop-color: var(--sp0)" /><stop offset="1" style="stop-color: var(--accent)" /></linearGradient>
    <linearGradient id="r{uid}" x1="1" y1="0" x2="0" y2="1"><stop offset="0" style="stop-color: var(--sp3l)" /><stop offset="1" style="stop-color: var(--sp3)" /></linearGradient>
    <linearGradient id="b{uid}" x1="0" y1="0" x2="1" y2="0"><stop offset="0" style="stop-color: var(--base)" /><stop offset="1" style="stop-color: var(--base2)" /></linearGradient>
  </defs>
  <g stroke-linejoin="round" stroke-width="1">
    <polygon points="12,2.5 2.5,21 12,16" fill="url(#l{uid})" stroke="url(#l{uid})" />
    <polygon points="12,2.5 21.5,21 12,16" fill="url(#r{uid})" stroke="url(#r{uid})" />
    <polygon points="2.5,21 21.5,21 12,16" fill="url(#b{uid})" stroke="url(#b{uid})" />
  </g>
  <path d="M12 2.5V16M2.5 21 12 16l9.5 5" stroke="#fff" stroke-opacity="0.5" stroke-width="0.6" stroke-linecap="round" fill="none" />
</svg>
