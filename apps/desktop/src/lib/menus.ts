import { Copy, ExternalLink, Eraser, FolderOpen, MapPinOff, Tags, Trash2, Upload } from "@lucide/svelte";
import { api } from "./api";
import { t } from "./i18n.svelte";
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
    { label: t("menu.open"), icon: ExternalLink, disabled: off, run: () => api.openPath(out).catch(fail) },
    { label: t("menu.show_in_folder"), icon: FolderOpen, disabled: off, run: () => api.revealPath(out).catch(fail) },
    sep,
    { label: t("menu.edit_metadata"), icon: Tags, disabled: off, run: () => app.openMetadata(out) },
    sep,
    { label: t("menu.copy_file"), icon: Copy, disabled: off, run: () => app.copyFiles(h.outputs) },
    ...(app.sharex ? [{ label: t("menu.upload_sharex"), icon: Upload, disabled: missing, run: () => app.uploadSharex(h.outputs) }] : []),
    sep,
    { label: t("menu.remove_metadata"), icon: Eraser, disabled: off, run: () => void app.stripMetadata(out) },
    ...(out && isPhotoPath(out) ? [{ label: t("menu.remove_location"), icon: MapPinOff, disabled: missing, run: () => void app.stripMetadata(out, true) } as MenuItem] : []),
    sep,
    { label: t("menu.remove_from_history"), icon: Trash2, danger: true, run: () => app.removeHistory(h.id) },
  ];
}
