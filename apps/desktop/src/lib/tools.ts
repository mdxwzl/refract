import { AudioWaveform, Captions, Clapperboard, Crop, FileText, FoldVertical, Tags, Wand2 } from "@lucide/svelte";
import { t } from "./i18n.svelte";
import type { ToolId } from "./store.svelte";

export interface ToolDef {
  id: ToolId;
  label: string;
  /** one line for the tile on the home page */
  desc: string;
  icon: unknown;
  /** text of the tool's own drop zone */
  dropTitle: string;
  dropHint: string;
  /** extensions the file dialog offers (all files when absent) */
  filters?: { name: string; extensions: string[] }[];
}

const IMG = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tiff", "tif", "avif", "heic"];
const VID = ["mp4", "mkv", "webm", "mov", "avi", "m4v", "wmv", "flv"];
const AUD = ["mp3", "m4a", "aac", "ogg", "opus", "wav", "flac"];

function def(id: ToolId, icon: unknown, filters?: ToolDef["filters"]): ToolDef {
  return {
    id,
    icon,
    filters,
    get label() { return t(`nav.${id}`); },
    get desc() { return t(`tool.${id}.desc`); },
    get dropTitle() { return t(`tool.${id}.drop`); },
    get dropHint() { return t(`tool.${id}.hint`); },
  };
}

export const TOOLS: ToolDef[] = [
  def("convert", Wand2),
  def("compress", FoldVertical),
  def("image", Crop, [{ name: "Images", extensions: IMG }]),
  def("video", Clapperboard, [{ name: "Video", extensions: VID }]),
  def("audio", AudioWaveform, [{ name: "Audio", extensions: AUD }]),
  def("pdf", FileText, [{ name: "PDF", extensions: ["pdf"] }]),
  def("subtitles", Captions, [{ name: "Audio / Video", extensions: [...VID, ...AUD] }]),
  def("metadata", Tags),
];

export const toolDef = (id: ToolId) => TOOLS.find((t) => t.id === id)!;
