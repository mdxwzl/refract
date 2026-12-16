import { Copy, ExternalLink, FolderOpen, Trash2, Upload } from "@lucide/svelte";
import { api } from "./api";
import { app, type MenuItem } from "./store.svelte";
import type { HistoryEntry } from "./types";

/** Context menu entries for a finished output (history rows, recent list). */
export function historyMenu(h: HistoryEntry, missing = false): MenuItem[] {
  const out = h.outputs[0];
  const fail = (e: unknown) => app.toast("error", String(e));
  return [
    { label: "Open", icon: ExternalLink, disabled: missing || !out, run: () => api.openPath(out).catch(fail) },
    { label: "Show in folder", icon: FolderOpen, disabled: missing || !out, run: () => api.revealPath(out).catch(fail) },
    { label: "Copy file", icon: Copy, disabled: missing || !out, run: () => app.copyFiles(h.outputs) },
    ...(app.sharex ? [{ label: "Upload with ShareX", icon: Upload, disabled: missing, run: () => app.uploadSharex(h.outputs) }] : []),
    { separator: true } as MenuItem,
    { label: "Remove from history", icon: Trash2, danger: true, run: () => app.removeHistory(h.id) },
  ];
}
