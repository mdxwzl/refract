import { Captions, Clapperboard, Crop, FileText, FoldVertical, Tags, Wand2 } from "@lucide/svelte";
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

export const TOOLS: ToolDef[] = [
  { id: "convert", label: "Convert", desc: "Between 200+ formats", icon: Wand2, dropTitle: "Drop files to convert", dropHint: "Images, video, audio, documents, ebooks, data and more." },
  { id: "compress", label: "Compress", desc: "Smaller images, video, audio, PDF", icon: FoldVertical, dropTitle: "Drop a file to compress", dropHint: "Images, GIFs, video, audio and PDFs get smaller in the same format." },
  { id: "image", label: "Image", desc: "Crop, resize, rotate, no background", icon: Crop, dropTitle: "Drop an image to edit", dropHint: "Crop, resize, rotate, flip or remove the background.", filters: [{ name: "Images", extensions: IMG }] },
  { id: "video", label: "Video", desc: "Clip, GIF, mute, speed, subtitles", icon: Clapperboard, dropTitle: "Drop a video", dropHint: "Cut clips, make GIFs, remove sound, change speed or burn in subtitles.", filters: [{ name: "Video", extensions: VID }] },
  { id: "pdf", label: "PDF", desc: "Merge, split, rotate, OCR", icon: FileText, dropTitle: "Drop a PDF to merge, split, rotate or OCR", dropHint: "Everything runs on this PC.", filters: [{ name: "PDF", extensions: ["pdf"] }] },
  { id: "subtitles", label: "Subtitles", desc: "Speech to text with Whisper", icon: Captions, dropTitle: "Drop audio or video to transcribe", dropHint: "Whisper writes SRT, VTT or plain text, offline.", filters: [{ name: "Audio and video", extensions: [...VID, ...AUD] }] },
  { id: "metadata", label: "Metadata", desc: "View, edit or remove EXIF and tags", icon: Tags, dropTitle: "Drop a file to see its metadata", dropHint: "Edit dates, tags and location, or strip everything." },
];

export const toolDef = (id: ToolId) => TOOLS.find((t) => t.id === id)!;
