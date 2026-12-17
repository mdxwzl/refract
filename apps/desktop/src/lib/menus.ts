import { Copy, ExternalLink, Eraser, FolderOpen, MapPinOff, Tags, Trash2, Upload } from "@lucide/svelte";
import { api } from "./api";
import { app, type MenuItem } from "./store.svelte";
import type { HistoryEntry } from "./types";
import { isPhotoPath } from "./util";

/** Context menu entries for a finished output (history rows, recent list); same order as a file's menu. */
export function historyMenu(h: HistoryEntry, missing = false): MenuItem[] {
  const out = h.outputs[0];
  const fail = (e: unknown) => app.toast("error", String(e));
  const sep = { separator: true } as MenuItem;
  const off = missing || !out;
  return [
    { label: "Open", icon: ExternalLink, disabled: off, run: () => api.openPath(out).catch(fail) },
    { label: "Show in folder", icon: FolderOpen, disabled: off, run: () => api.revealPath(out).catch(fail) },
    sep,
    { label: "Edit metadata…", icon: Tags, disabled: off, run: () => app.openMetadata(out) },
    sep,
    { label: "Copy file", icon: Copy, disabled: off, run: () => app.copyFiles(h.outputs) },
    ...(app.sharex ? [{ label: "Upload with ShareX", icon: Upload, disabled: missing, run: () => app.uploadSharex(h.outputs) }] : []),
    sep,
    { label: "Remove metadata", icon: Eraser, disabled: off, run: () => void app.stripMetadata(out) },
    ...(out && isPhotoPath(out) ? [{ label: "Remove location", icon: MapPinOff, disabled: missing, run: () => void app.stripMetadata(out, true) } as MenuItem] : []),
    sep,
    { label: "Remove from history", icon: Trash2, danger: true, run: () => app.removeHistory(h.id) },
  ];
}
