# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/), versions: [Semantic Versioning](https://semver.org/).

## Unreleased

### Added
- Knowledge base: 4 more entries (559 in all) for game clip recorders: Medal (`C:\Medal`, `Videos\Medal`, #6),
  Outplayed, Insights Capture and SteelSeries Moments. All are "caution": these are your own videos.

## 2.4.1 — 2026-12-17

### Fixed
- Unfinished Steam downloads (`steamapps\downloading`) are no longer counted as safe to delete: a game Steam
  is downloading right now lives there, and deleting it makes Steam start over. The card says to cancel
  unneeded downloads in Steam instead.
- "Can be freed" no longer counts files that have hard links in other folders too. A package store
  (pnpm, uv, conda `pkgs`) used to show its whole size as safe to delete, but its files are also the
  projects' `node_modules` and `.venv`, so deleting the store alone frees almost nothing. The card and the
  top of the page say how much of a folder is shared this way.
- Comparing with a scan made before 2.4.0 (history or `--compare`) says that sizes were counted another
  way then, so WinSxS and compressed folders look smaller only because of that.
- `--compare` no longer looks at the disk now: an unknown folder missing from the newer report is listed
  as "gone or now under the threshold" instead of being judged by whether it exists on this PC today.
- No longer safe, now "caution": PC maker folders `C:\SWTOOLS`, `C:\HP`, `C:\Lenovo` (like `C:\SWSetup`
  already), `%ProgramData%\Intel\Package Cache` (installers needed to uninstall Intel software),
  `%ProgramData%\USOPrivate` (Windows Update state). Chocolatey's own `.chocolatey` folder is no longer
  offered as package backups, and only `kdenlive\cache` is, not the whole Kdenlive folder.
- Steam installed outside Program Files (`D:\Steam`…) is recognized: its logs, caches, user data and
  client files get the same cards.
- A folder whose listing breaks off in the middle is named among the folders that could not be read
  completely, instead of silently counting as fully read.

### Changed
- The scanner keeps less in memory on big drives (roughly a third less): folder names instead of full paths,
  and hard links are found by sorting the file ids once instead of keeping a set of all of them.

## 2.4.0 — 2026-12-17

### Added
- `--compare old.html new.html`: compares two saved reports (pages or `--json` files) without scanning. The console
  lists what grew, shrank, appeared or disappeared, and the page of the newer report shows the changes since the
  older one. A page of several drives is compared drive by drive.

### Fixed
- A file with several hard links is counted once, in the first folder where it is found. WinSxS and the folders
  it shares files with no longer look bigger than they are; the report says how much was not counted twice.
  The WinSxS description now says so instead of warning that its size is overstated.
- Sizes are the space files take on disk, not their logical size: files compressed by CompactOS (WOF) or NTFS
  compression count with their compressed size, tiny files with what they really occupy.
- The Recycle Bin, System Volume Information and `pagefile.sys` are recognized on every drive, not only on the
  system one. Knowledge base paths can use `%DRIVE%` for "the root of any drive".
- No longer marked safe to delete, now "caution": match replays (Fortnite, CS2, Dota 2, PUBG, Rocket League),
  the Spotify cache (it holds downloaded tracks), `*-updater` folders and unpacked PC maker drivers (`C:\Drivers`,
  `C:\Intel`…). Their texts say what to check first.

### Changed
- One scanner instead of two: folders are listed in parallel, then added up in directory order. With one thread
  (`--threads 1`, hard disks) the same code runs; the result does not depend on the number of threads.
- Folders are listed with one call per folder that also returns file ids and sizes on disk, without opening files.

## 2.3.4 — 2026-12-14

### Added
- Knowledge base: 68 more entries (554 in all), checked against real scans:
  - general rules that cover many apps at once: downloaded app updates (`*-updater`), Electron apps in
    AppData\Local\Programs, anti-cheats (Easy Anti-Cheat, BattlEye, EA, Vanguard), Steam client files and cache;
  - big space users: CCTV recordings, car diagnostics, SAS.Planet maps, sample libraries (Native Instruments,
    Splice, EastWest), DCS World and X-Plane, LaTeX, ArcGIS and QGIS, NVIDIA ChatRTX, Citrix, cloud backup apps,
    MetaTrader, Stable Diffusion WebUI / Forge / Kohya, Flutter SDK, Syzygy tablebases;
  - apps popular in Asia: QQ and WeGame, Baidu Netdisk, Xunlei, NetEase Cloud Music, Kugou, DingTalk, Feishu,
    KakaoTalk, LINE, Nexon, Garena, DMM, Wuthering Waves;
  - regional apps: ConsultantPlus and Garant, Kontur, censorship bypass tools, QuickBooks, TurboTax and Quicken
    (your tax files are marked as do not delete);
  - and more: Epic Online Services, CD PROJEKT RED launcher, Mono, Firefox, Arizona RP / MTA, streaming downloads,
    media servers, synced folders, password managers (do not delete), Anki, photo, DJ and 3D apps, developer tools.

### Fixed
- `node_modules` inside apps (Discord, Codex and other tools) is no longer offered for deletion: only projects'.
- The exe's version info names the author as "frontee".

## 2.3.3 — 2026-12-10

### Added
- The exe has version info, an icon and a manifest: Properties → Details shows the name, version, author and
  license, and Explorer and Task Manager show the DiskExplain icon.
- Documents, Videos, Pictures, Music, Downloads and Desktop moved by OneDrive (or by hand) are found where
  Windows really keeps them, so the folders of games and programs inside them are recognized there too.
- Knowledge base: 9 more entries (486 in all): crypto wallets, browser wallet extensions, Ledger Live /
  Trezor Suite, full node blockchains and crypto apps; Adobe shared components; a Git repository made over
  the whole user folder by mistake; driver packs from the PC maker; VS Code and HoYoPlay installed in a
  folder of their own.

### Fixed
- "Copy unknown folders" for a scan of several drives names the drives instead of "*".
- Switching drives in a report of several drives resets the comparison with an earlier scan to that drive's.
- An explicit folder or drive wins over `--all`.
- Knowledge base: duplicate and wrong paths removed, VK Play and MY.GAMES merged, Xfer Serum presets added.

## 2.3.2 — 2026-12-03

### Fixed
- Progress goes down the window one line per update, each line fitted to the window width (a long path
  is shortened from the left). Before, a window narrower than 130 characters got broken, wrapped lines.

### Changed
- README: an animation of the scan and a shorter screenshot of the report (English and Russian).

## 2.3.1 — 2026-12-03

### Added
- Knowledge base: 93 more folders (477 in all): VR (VRChat cache, Meta Quest Link, SteamVR), game mods and
  launchers (BeamNG, Assetto Corsa, ETS2/ATS, Paradox, Mod Organizer 2, r2modman, The Sims 4, Star Citizen,
  Black Desert, MY.GAMES, 4game, Amazon Games, Heroic, Playnite…), CS2 and Dota 2 replays, Wallpaper Engine,
  AI tools (Pinokio, Text Generation WebUI, Whisper, Topaz), engineering and dev tools (ESP-IDF, STM32, Keil,
  Vivado, Quartus, Arduino/PlatformIO, Podman, Rancher Desktop, Haskell, Julia…), 3D and design apps (Daz 3D,
  Megascans, Maxon, Houdini, ArchiCAD, Twinmotion/Lumion…), Garmin Express updates, Netflix downloads,
  backup apps, driver packs and more.

### Changed
- "Where to start" shows the 5 biggest items; up to 10 more are under "Show more".

## 2.3.0 — 2026-12-03

### Added
- **All drives in one report.** On a double-click with several local drives the program asks which to scan
  (Enter = all, or letters such as `CD`; the Russian keyboard layout works too). `--all` scans all of them
  without asking. The report has a tile for every drive and "All drives": totals add up, and the same kind of
  folder on several drives (Recycle Bin, Steam games…) is one card with all its paths. "What changed" is kept
  per drive.

## 2.2.1 — 2026-12-03

### Added
- "Copy unknown folders" and "Save as .txt" next to the list: all unknown folders as one text (paths with
  %USERPROFILE% etc. instead of your folders, size, guess, what is inside), to send for the knowledge base.

## 2.2.0 — 2026-12-02

### Added
- Light theme in the Windows 11 style. By default it follows the Windows setting; a button next to EN | RU switches it.
- "Help the knowledge base" button on unknown folders: it opens a ready GitHub issue with the path (your own
  folders replaced by %USERPROFILE%, %APPDATA%…), the size and the guess. Nothing is sent unless you send it.
- "What changed" can compare with the last scan, a week ago or a month ago. History keeps the last 30 scans
  plus one a day for 90 days. A scan made by another version of the program is marked: part of the change may
  come from the updated knowledge base, not from the disk.
- `--install-menu` / `--uninstall-menu`: "Scan with DiskExplain" in the right-click menu of folders and drives
  (current user only, no administrator rights).
- Knowledge base: VS Code / Cursor project data (workspaceStorage), logs, the Insiders cache and the editor itself
  (with old versions left after updates); Waves; audio plugins (AAX / VST / CLAP: Avid, Plugin Alliance, iZotope,
  Arturia…); Nexus Mods App.

### Changed
- The top of the report is shorter: the big number, one plain line about used and free space, and the disk bar.
  The legend is gone (the tiles below are the legend); technical details (scanned, unaccounted, cloud,
  inaccessible folders) are folded in the footer.
- The program window closes by itself after 30 minutes without using the report.

### Fixed
- Unknown folders in Common Files are named after themselves ("Common Files\Avid" is Avid), not "Common Files".

### Removed
- `--no-guess` (guessing is fast enough to always run) and the "by own size" sorting.

## 2.1.2 — 2026-12-02

### Added
- Knowledge base: the cache and session folders of Telegram Desktop clients (Telegram, AyuGram, 64Gram, Kotatogram)
  are recognized wherever the client is installed, not only in `%APPDATA%`. Found by testing on a second PC.

### Changed
- Less text at the top of the report: "What changed" shows the 5 biggest changes (the rest on click) without
  repeating "grew/shrank", and "Where to start" is one line per item with the instructions on click.

## 2.1.1 — 2026-12-02

### Fixed
- Comparison with the previous scan: unknown folders are compared only when both scans used the same "unknown" threshold,
  and a folder that only became smaller than the threshold is no longer listed as gone.
- `--lang` without a value no longer takes the next option as a language name.
- With `--no-open` the console no longer says the report was opened in the browser.
- The report no longer shows an empty "Guess:" line for unknown folders when started with `--no-guess`.
- The local server no longer spins when Windows refuses new connections.
- The release checksum file `DiskExplain.exe.sha256` works with `sha256sum -c`.

## 2.1.0 — 2026-12-02

### Added
- Multi-threaded scan: about 1 million files in ~10 seconds on an SSD instead of ~60. The report is exactly the same as with one thread.
  Hard disks are detected and scanned in one thread; `--threads N` sets the number by hand.
- Unknown folders are analyzed in parallel too.
- Comparison with the previous scan: the console and the report show what grew, shrank, appeared or disappeared,
  each card shows its change, and the list can be sorted by growth. Summaries are kept in `%LOCALAPPDATA%\DiskExplain\history`; `--no-history` turns this off.
- Knowledge base: War Thunder, Microsoft Flight Simulator, VK Play, STALCRAFT, Path of Exile, Windows offline maps,
  Notion, Figma, Obsidian, Postman, built-in WebView2 browser data of unknown apps, Audacity unsaved projects,
  Internet Download Manager unfinished downloads, Kdenlive cache (377 entries).
- Guesses recognize backup images (Acronis, Macrium, AOMEI, Veeam).

### Changed
- Name hints in guesses come only from the folder's own part of the path: a folder inside `Temp\claude\` no longer "looks like Claude",
  and a user named "Gamer" no longer makes every folder "look like a game".
- All messages are translated, including command-line errors; `--unknown-min-gb 0,5` is accepted with a comma.

### Fixed
- An error in the middle of listing a folder (for example an unplugged drive) could hang the scan.
- When started by double-click, an error message no longer disappears with the window: the program waits for Enter.
- A broken `lang\*.json` next to the program no longer stops it from starting.
- A program or folder name with `{braces}` no longer garbles the guess text.
- A file name can no longer break the report page.
- `.` and `..` in the path are resolved.

## 2.0.0 — 2026-12-02

### Changed
- Rewritten in Rust: one `DiskExplain.exe` of about 1 MB that needs nothing installed. The knowledge base, languages and report template
  are built in; a `knowledge_base.json` or a `lang` folder next to the program overrides them.
- The same features and the same results as 1.1.2 (checked on a full scan of drive C:).

### Added
- `--help` in the user's language.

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
