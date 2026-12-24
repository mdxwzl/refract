// Renders the Refract logo (a faceted prism in spectrum colors) to app-icon.svg/png.
// Run `pnpm icons` to regenerate every platform icon from it (macOS gets its own icon with the margin Apple's grid asks for).
import { Resvg } from "@resvg/resvg-js";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";

const AURORA = { sp0: "#c4b5fd", sp3: "#22d3ee", sp3l: "#a5f3fc", base: "#6d4cff", base2: "#2563eb", accent: "#7c5cff" };

const hex = (rgb) => "#" + rgb.split(/\s+/).map((n) => Number(n).toString(16).padStart(2, "0")).join("");

/** Palettes parsed from the `:root[data-palette=...]` blocks of app.css (single source of truth). */
function palettes() {
  const css = readFileSync("src/app.css", "utf8");
  const out = {};
  for (const m of css.matchAll(/data-palette="(\w+)"\]\s*\{([^}]*)\}/g)) {
    const v = Object.fromEntries([...m[2].matchAll(/--([\w-]+):\s*([^;]+);/g)].map((x) => [x[1], x[2].trim()]));
    if (!v["acc-rgb"]) continue; // a block with extra tweaks for a palette
    out[m[1]] = { sp0: v.sp0, sp3: v.sp3, sp3l: v.sp3l, base: v.base, base2: v.base2, accent: hex(v["acc-rgb"]) };
  }
  out.onyx.tile = ["#1c1c1c", "#050505"]; // neutral, like the theme itself
  return out;
}

const iconSvg = (c, size = 1024) => `<svg xmlns="http://www.w3.org/2000/svg" width="${size}" height="${size}" viewBox="0 0 1024 1024">
  <defs>
    <linearGradient id="bg" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${c.tile?.[0] ?? "#1a1538"}"/><stop offset="1" stop-color="${c.tile?.[1] ?? "#07080f"}"/>
    </linearGradient>
    <radialGradient id="glow" cx="0.5" cy="0.62" r="0.55">
      <stop offset="0" stop-color="${c.accent}" stop-opacity="0.5"/><stop offset="1" stop-color="${c.accent}" stop-opacity="0"/>
    </radialGradient>
    <linearGradient id="fl" x1="0" y1="0" x2="1" y2="1">
      <stop offset="0" stop-color="${c.sp0}"/><stop offset="1" stop-color="${c.accent}"/>
    </linearGradient>
    <linearGradient id="fr" x1="1" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="${c.sp3l}"/><stop offset="1" stop-color="${c.sp3}"/>
    </linearGradient>
    <linearGradient id="fb" x1="0" y1="0" x2="1" y2="0">
      <stop offset="0" stop-color="${c.base}"/><stop offset="1" stop-color="${c.base2}"/>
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

const png = (source, size) => new Resvg(source, { fitTo: { mode: "width", value: size } }).render().asPng();

/** macOS icons keep a margin: the tile is 824 of 1024 px, here it is 960. */
const macSvg = iconSvg(AURORA)
  .replace("</defs>", '</defs>\n  <g transform="translate(512 512) scale(0.8583) translate(-512 -512)">')
  .replace("</svg>", "</g>\n</svg>");

/** An .icns file: a list of PNGs, each with a four letter code for its size. */
function icns(source) {
  const sizes = { icp4: 16, icp5: 32, ic07: 128, ic08: 256, ic09: 512, ic10: 1024, ic11: 32, ic12: 64, ic13: 256, ic14: 512 };
  const chunk = (type, data) => {
    const head = Buffer.alloc(8);
    head.write(type, "latin1");
    head.writeUInt32BE(data.length + 8, 4);
    return Buffer.concat([head, data]);
  };
  return chunk("icns", Buffer.concat(Object.entries(sizes).map(([type, size]) => chunk(type, png(source, size)))));
}

const svg = iconSvg(AURORA);
writeFileSync("app-icon.svg", svg);
writeFileSync("app-icon.png", png(svg, 1024));
writeFileSync("src-tauri/icons/macos.icns", icns(macSvg));

// One 256px icon per accent palette, for the runtime window / tray icon (set_app_icon).
const dir = "src-tauri/icons/palettes";
mkdirSync(dir, { recursive: true });
for (const [id, c] of Object.entries(palettes())) {
  writeFileSync(`${dir}/${id}.png`, png(iconSvg(c, 256), 256));
}
