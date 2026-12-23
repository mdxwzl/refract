import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

// The modern pdf.js build needs a newer WebKit than macOS 14 has; the legacy build brings its own polyfills.
// Tauri sets this variable for the commands it runs.
const legacyPdfjs = [
  { find: /^pdfjs-dist$/, replacement: "pdfjs-dist/legacy/build/pdf.mjs" },
  { find: /^pdfjs-dist\/build\//, replacement: "pdfjs-dist/legacy/build/" },
];

export default defineConfig({
  plugins: [tailwindcss(), svelte()],
  resolve: { alias: process.env.TAURI_ENV_PLATFORM === "darwin" ? legacyPdfjs : [] },
  clearScreen: false,
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
  // WebView2 on Windows, WebKit of the oldest supported macOS (14)
  build: { target: ["chrome105", "safari17"], chunkSizeWarningLimit: 1500 },
});
