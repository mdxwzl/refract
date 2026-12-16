# refract desktop

Tauri 2 + Svelte 5 (runes) + TypeScript + Tailwind CSS v4. The Rust side (`src-tauri`) is a thin layer over `refract-core` / `refract-backends` / `refract-compress`, plus yt-dlp downloads, the tray, watch folders and ShareX upload.

```sh
pnpm install
pnpm tauri dev                 # run the app with hot reload
pnpm check                     # svelte-check
pnpm build                     # frontend bundle only (vite)
pnpm tauri build --no-bundle   # release exe without installer
pnpm tauri build               # installers
pnpm icons                     # regenerate app icons from scripts/make-icon.mjs
```

Rust only: `cargo build -p refract-desktop` / `cargo clippy -p refract-desktop -- -D warnings`.

Layout: `src/lib/store.svelte.ts` holds app state (per-job fine-grained runes), `src/lib/api.ts` wraps the Tauri commands, components live in `src/lib`.
Settings and recent formats are persisted in `localStorage`.
