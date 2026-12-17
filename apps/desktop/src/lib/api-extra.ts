// Additions to api.ts that are merged later (kept separate while the UI is being restructured).
import { invoke } from "@tauri-apps/api/core";

export interface EditsBeforeBg {
  /** Clockwise degrees: 0, 90, 180, 270. */
  rotate?: number;
  flipH?: boolean;
  flipV?: boolean;
  /** Crop in full-size pixels of the flipped/rotated image. */
  crop?: { x: number; y: number; w: number; h: number } | null;
}

/**
 * Background-removal preview (max 640 px, PNG data URL). Newer calls supersede older ones: a superseded call
 * rejects with "superseded", which callers should ignore.
 */
export function edBgPreview(
  path: string,
  editsBeforeBg?: EditsBeforeBg,
  color?: string | null,
  feather?: number,
): Promise<string> {
  return invoke<string>("edit_bg_preview", { path, editsBeforeBg: editsBeforeBg ?? null, color: color ?? null, feather: feather ?? 0 });
}

/** Tells the backend (tray menu, Explorer entry) which language the UI uses. */
export function setLocaleBackend(locale: "en" | "de"): Promise<void> {
  return invoke("set_locale", { locale });
}
