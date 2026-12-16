// Renders the Refract logo (a faceted prism in spectrum colors) to app-icon.svg/png.
// Run `pnpm icons` to regenerate every platform icon from it.
import { Resvg } from "@resvg/resvg-js";
import { writeFileSync } from "node:fs";

const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#1a1538"/><stop offset="1" stop-color="#07080f"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.5" cy="0.62" r="0.55">
      <stop offset="0" stop-color="#7c5cff" stop-opacity="0.5"/><stop offset="1" stop-color="#7c5cff" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="fl" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="#c4b5fd"/><stop offset="1" stop-color="#7c5cff"/>
    </linearGradient>
    <linearGradient id="fr" x1="1" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="#a5f3fc"/><stop offset="1" stop-color="#22d3ee"/>
    </linearGradient>
    <linearGradient id="fb" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" stop-color="#6d4cff"/><stop offset="1" stop-color="#2563eb"/>
    </linearGradient>
  </defs>
  <rect x="32" y="32" width="960" height="960" rx="224" fill="url(#bg)"/>
  <rect x="32" y="32" width="960" height="960" rx="224" fill="url(#glow)"/>
  <g stroke-linejoin="round" stroke-width="18">
    <polygon points="512,196 236,736 512,600" fill="url(#fl)" stroke="url(#fl)"/>
    <polygon points="512,196 788,736 512,600" fill="url(#fr)" stroke="url(#fr)"/>
    <polygon points="236,736 788,736 512,600" fill="url(#fb)" stroke="url(#fb)"/>
  </g>
  <path d="M512 196 L512 600 M236 736 L512 600 L788 736" stroke="#ffffff" stroke-opacity="0.55" stroke-width="10" stroke-linecap="round" fill="none"/>
  <rect x="32" y="32" width="960" height="960" rx="224" fill="none" stroke="#ffffff" stroke-opacity="0.08" stroke-width="6"/>
</svg>`;

writeFileSync("app-icon.svg", svg);
writeFileSync("app-icon.png", new Resvg(svg, { fitTo: { mode: "width", value: 1024 } }).render().asPng());
