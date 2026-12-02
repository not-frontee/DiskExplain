# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/), versions: [Semantic Versioning](https://semver.org/).

## [Unreleased]

### Planned
- English interface and knowledge base translation (1.1).

## [1.0.0] — 2026-12-02

First public release.

### Added
- Disk scanner that handles junctions, long paths, cloud-only OneDrive files and compressed/sparse files.
- Knowledge base with 361 entries plus generic rules (Chromium/Electron caches, `node_modules`, `.venv`, Steam libraries on any drive, etc.).
- Guesses for unknown folders based on the registry, `.exe` version info, file types and location.
- HTML report: "safe to free up" total, filters, search, "Open in Explorer" via a token-protected local server.
- Knowledge base validation (`--check-kb`), unit tests and GitHub Actions CI.
- Interface and knowledge base in Russian.
