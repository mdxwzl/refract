import { isMac } from "./platform";

const WINDOWS: Record<string, string> = {
  ffmpeg: "≈ 90 MB",
  "yt-dlp": "≈ 20 MB",
  gifsicle: "≈ 1 MB",
  whisper: "≈ 150 MB",
  soffice: "≈ 350 MB",
  pandoc: "≈ 35 MB",
  "ebook-convert": "≈ 200 MB",
  gs: "≈ 70 MB",
  tesseract: "≈ 50 MB",
  "bg-model": "≈ 5 MB",
  inkscape: "≈ 120 MB",
  magick: "≈ 70 MB",
  "7z": "≈ 2 MB",
};
/** Homebrew downloads (Apple silicon) including the libraries they need; less when some are already there. */
const MAC: Record<string, string> = {
  ffmpeg: "≈ 230 MB",
  "yt-dlp": "≈ 100 MB",
  gifsicle: "≈ 1 MB",
  whisper: "≈ 175 MB",
  soffice: "≈ 300 MB",
  pandoc: "≈ 65 MB",
  "ebook-convert": "≈ 420 MB",
  gs: "≈ 140 MB",
  tesseract: "≈ 95 MB",
  "bg-model": "≈ 5 MB",
  inkscape: "≈ 160 MB",
  magick: "≈ 190 MB",
  "7z": "≈ 3 MB",
};

/** Rough download sizes of the installable engines, so the choice is informed. */
export const ENGINE_SIZE = isMac ? MAC : WINDOWS;
