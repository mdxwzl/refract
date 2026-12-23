// Wording that differs on macOS (keys, "PC", tray, package manager). Everything else comes from en.ts / de.ts.
import type { Dict } from "./en";

type Overrides = Partial<Record<keyof Dict, string>>;

const en: Overrides = {
  "common.key_ctrl": "⌘",
  "app.add_files_hint": "Add files (⌘O)",
  "app.commands_hint": "Commands (⌘K)",
  "tool.audio.hint": "Level out volume, cut silence, change speed or pitch, join or split. Runs on this Mac.",
  "tool.pdf.hint": "Everything runs on this Mac.",
  "files.drop_sub": "Convert, compress or download. Everything stays on your Mac.",
  "files.convert": "Convert (⌘↩)",
  "image.bg_model_hint": "Needs a small model (4.7 MB), downloaded once and run on this Mac.",
  "settings.remove_confirm_app": "Uninstall with Homebrew?",
  "settings.needs_winget": "One-click install needs Homebrew (brew.sh).",
  "settings.parallel_warn": "More than {n} jobs at once can make your Mac slow and use a lot of memory, especially with video and office files.",
  "setup.intro": "Convert, compress, download and edit. Everything runs on your Mac, nothing is uploaded.",
  "subtitles.whisper_needed": "Whisper writes the subtitles on this Mac. It needs to be installed once.",
};

const de: Overrides = {
  "common.key_ctrl": "⌘",
  "app.add_files_hint": "Dateien hinzufügen (⌘O)",
  "app.commands_hint": "Befehle (⌘K)",
  "tool.audio.hint": "Lautstärke angleichen, Stille entfernen, Tempo oder Tonhöhe ändern, verbinden oder teilen. Läuft auf diesem Mac.",
  "tool.pdf.hint": "Alles läuft auf deinem Mac.",
  "files.drop_sub": "Konvertieren, komprimieren oder herunterladen. Alles bleibt auf deinem Mac.",
  "files.convert": "Konvertieren (⌘↩)",
  "image.bg_model_hint": "Braucht ein kleines Modell (4,7 MB), das einmal geladen und lokal auf diesem Mac ausgeführt wird.",
  "settings.remove_confirm_app": "Mit Homebrew deinstallieren?",
  "settings.needs_winget": "Die Ein-Klick-Installation braucht Homebrew (brew.sh).",
  "settings.parallel_warn": "Mehr als {n} Aufträge gleichzeitig können deinen Mac ausbremsen und viel Speicher brauchen, besonders bei Video- und Office-Dateien.",
  "setup.intro": "Konvertieren, komprimieren, herunterladen und bearbeiten. Alles läuft auf deinem Mac, nichts wird hochgeladen.",
  "subtitles.whisper_needed": "Whisper schreibt die Untertitel auf diesem Mac. Es muss einmal installiert werden.",
};

export const mac = { en, de };
