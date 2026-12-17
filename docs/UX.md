# Refract UX plan (v0.4)

Refract started as a small converter popup. It now has eleven tools, so the app is organised around **tools**, with the
drop-anything inbox still the fastest entry. The visual style (dark glass, prism palettes, Inter, compact controls) stays;
this plan only changes structure and flows.

## Principles
1. **Every tool is at most two clicks away**: one in the sidebar, or one in a file's context menu.
2. **Files first, then actions**: dropping a file shows the actions that make sense for *that* file type.
3. **The primary action is always visible**: tool views have a sticky footer with the main button (Save, Convert,
   Compress, Download...). The body scrolls; header and footer never do.
4. **Room to see what you do**: previews (image edit, background removal, crop) get real space.
5. **Same look everywhere**: one tool-view layout (header, scroll body, sticky footer) and one card/section style.

## Window
- Resizable. Default 820 x 560, minimum 480 x 440, maximum 1400 x 1000. Size is remembered.
- Placement setting (corner or center) still applies when the window opens from the tray or the shortcut.
- The old auto-fit height (`fit_window`) is gone; the window keeps the size the user chose.
- Translucent background on Windows 11 (Mica; Acrylic on Windows 10) via Tauri window effects, with a Settings
  switch "Translucent window" (default on). Panels keep enough opacity for contrast.

## Layout
```
+-----------+----------------------------------------------+
|  refract  |  Title                          [actions] [x] |
|           +----------------------------------------------+
|  Files  3 |                                              |
|  Download |               view body (scrolls)            |
|  -------- |                                              |
|  Convert  |                                              |
|  Compress |                                              |
|  Image    |                                              |
|  Video    +----------------------------------------------+
|  PDF      |  sticky footer: secondary ...   [Primary]    |
|  Subtitles|                                              |
|  Metadata |                                              |
|  -------- |                                              |
|  History  |                                              |
|  Settings |                                              |
+-----------+----------------------------------------------+
```
- Sidebar: 196 px with icons and labels at widths of 640 px and above; a 56 px icon rail below that (labels as tooltips).
- Sidebar order, by how often things are used: **Files** (inbox/queue, with a count badge), **Download**, then the
  tools **Convert, Compress, Image, Video, PDF, Subtitles, Metadata**, then **History**; **Settings** pinned at the bottom.
- The command palette (Ctrl+K) stays and lists every tool and action.

## Files (home)
- Empty: the drop stage ("Drop anything here"), a grid of tool tiles (one per tool, icon + name + one line), Recent (3).
- With files: the queue list fills the body; the stage shrinks to a slim drop strip on top. Footer: All to..., output
  folder, Convert N.
- Each row shows the file and its target; the row's **action chips** (on hover / always in wide windows) are the top
  actions for its type, e.g. image: Convert, Compress, Edit, Metadata; video: Convert, Compress, Clip, Subtitles;
  PDF: Convert, Compress, PDF tools; audio: Convert, Compress, Subtitles.

## Tool views
- Opening a tool from the sidebar with no file: a tool-specific drop zone ("Drop a PDF to merge, split, rotate or OCR")
  plus "Pick from Files" when the queue has matching files.
- Opening a tool from a file: header shows the file as a chip (click to switch to another queued file of that type).
- Wide windows (>= 760 px body): previews on the left, controls on the right (image edit, video clip, metadata).
- Sticky footer: output location (where it goes) on the left, primary button on the right, progress inline in the footer.

## Context menu order (files, history)
1. Open, Show in folder
2. Convert to..., Compress..., the type tool (Edit image... / Video tools... / PDF tools...), Generate subtitles, Edit metadata...
3. Presets (submenu when there are any)
4. Copy file, Upload with ShareX
5. Remove metadata, Remove location (photos)
6. Remove from list

## Explorer
- One entry: **Open in Refract** (adds the files to Files and shows the window).

## Language
- English and German. Detected from the system, changeable in Settings (Auto / English / Deutsch).
- All UI strings, tray menu and Explorer entry are translated; tool/engine names and format ids are not.
