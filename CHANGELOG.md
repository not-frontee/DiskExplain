# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/), versions: [Semantic Versioning](https://semver.org/).

## 1.1.2 — 2026-12-02

### Added
- Knowledge base: TikTok LIVE Studio (program and data) and Roblox installed in Program Files.
  Found by testing on a second PC.

## 1.1.1 — 2026-12-02

### Fixed
- A zero or negative `--unknown-min-gb` no longer lists empty folders as unknown.
- A clear message when a file is given instead of a folder.
- The report no longer says "safe to free up ~0 B" when nothing is safe to delete.
- The launcher handles a trailing backslash in the path (for example a dragged drive `D:\`).
- CI runs only for the main branch and pull requests (no duplicate runs for tags).

## 1.1.0 — 2026-12-02

### Added
- English interface. The language follows the Windows display language; other languages fall back to English.
- `--lang auto|en|ru` option and an `EN | RU` switcher in the report (the choice is remembered).
- English translation of all 361 knowledge base entries, with Windows menu paths as they appear in English Windows.
- Language files in `lang/`: a new language can be added without changing the code.
- Separate English and Russian screenshots.

### Changed
- Knowledge base categories are now language-neutral codes (`system`, `games`, `dev`…).
- Code comments are in English.
- `--check-kb` also reports missing translations.

## 1.0.0 — 2026-12-02

First public release.

### Added
- Disk scanner that handles junctions, long paths, cloud-only OneDrive files and compressed/sparse files.
- Knowledge base with 361 entries plus generic rules (Chromium/Electron caches, `node_modules`, `.venv`, Steam libraries on any drive, etc.).
- Guesses for unknown folders based on the registry, `.exe` version info, file types and location.
- HTML report: "safe to free up" total, filters, search, "Open in Explorer" via a token-protected local server.
- Knowledge base validation (`--check-kb`), unit tests and GitHub Actions CI.
- Interface and knowledge base in Russian.
