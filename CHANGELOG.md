# Changelog

What changed for people who use Refract, newest version first. The release workflow puts the section of a version at
the top of its GitHub release. How to keep this file is described in [CLAUDE.md](CLAUDE.md#changelog-and-releases).

## [Unreleased]

## [0.4.19] - 2026-12-24

### Added
- Videos can be converted on the graphics card (NVIDIA, AMD or Intel), which is up to several times faster. Choose
  between processor and graphics card in Settings. Compressing always uses the processor.
- After an update Refract shows once what is new. You can open it again in Settings under Updates.

### Changed
- Less memory: long file lists only keep the rows you see, and in the tray Refract gives most of its memory back.
- Refract needs far less CPU: the animated background and logo redraw less often and pause while you use another window.
- The download page, the tools and the engine list are ready at once instead of after several seconds.
- Long file lists scroll smoothly.
- Compressing PNG and writing WebP is faster, using more processor cores.
- The image editor frees the memory of a picture when you close it.

### Fixed
- Installing an engine during a conversion no longer blocks the format lists until that conversion is done.

## [0.4.18] - 2026-12-24

### Added
- Windows: Refract installs new versions itself. When one is available, click **Update and restart**.
- Onyx, a black colour palette with a blue accent (Settings → Accent).

## [0.4.17] - 2026-12-24

### Added
- Background removal: a brush to touch up the cut-out. It can follow the edges in the picture.
- Image editor: copy the edited picture to the clipboard.

### Changed
- The Windows installer shows copyright, homepage and a description in its file properties.

## [0.4.16] - 2026-12-24

No changes in the app, only in how releases are built.

## [0.4.15] - 2026-12-24

### Added
- Refract for macOS (Apple silicon, macOS 14 or newer) as a `.dmg`. Engines are installed with Homebrew, and text
  recognition uses Apple's Vision.

## [0.4.14] - 2026-12-20

### Changed
- Watched folders: the list of target formats has a search and only shows formats Refract can write.

## [0.4.13] - 2026-12-18

The oldest release on this page. Earlier versions are not listed.
