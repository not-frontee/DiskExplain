# 🧭 DiskExplain

**English** | [Русский](README.ru.md)

**A Windows disk analyzer that explains what your folders are and whether it is safe to delete them.**

WizTree and WinDirStat show *how much* space folders take. DiskExplain tells you *what they are* and *the right way* to clean them up. It **never deletes anything**: it only reads sizes and explains.

![DiskExplain scanning a drive](docs/demo.gif)

![DiskExplain report](docs/screenshot.png)

<sub>The animation and the screenshot are made with fictional data. To try a demo report, download [`docs/demo_report.html`](docs/demo_report.html) and open it in your browser.</sub>

## Features

- 🔍 **Fast scan**: about 1 million files in ~10 seconds on an SSD, using several threads (the first scan after a restart takes longer, while Windows reads the disk).
- 📚 **550+ known folders**: Windows, browsers, games and launchers, GPU caches, messengers, dev tools (`node_modules`, `.venv`, npm/pip/Gradle caches…) and more.
- 🚦 **A clear label for every folder**: 🟢 safe to delete · 🟡 has consequences · 🔴 do not delete · ❔ unknown (with a guess of what it is).
- 📊 **HTML report** that opens automatically: "you can safely free up ~XX GB", filters, search, "Open in Explorer", light and dark theme.
- 💽 **All drives at once**: with several drives the program asks which to scan and shows one report with a drive switcher.
- 📈 **What changed**: what grew, shrank, appeared or disappeared — since the last scan, a week or a month ago, or between any two saved reports (`--compare`).
- 📏 **Real sizes**: the space folders really take on disk. Compressed files (CompactOS) count with their compressed size, and hard links (WinSxS) are counted once.
- 🌐 **English and Russian.** The language follows your Windows display language and can be switched in the report with one click.
- 📦 **One small file.** `DiskExplain.exe` is about 1.4 MB, needs no installation and nothing else.
- 📴 **Works offline.** No data leaves your computer.

## Quick start

Requires **Windows 10/11**.

1. Download **`DiskExplain.exe`** from the [latest release](https://github.com/not-frontee/DiskExplain/releases/latest).
2. Double-click it. With several drives it asks which to scan: Enter = all.
3. The report opens in your browser in a few seconds (longer on an HDD). Keep the console window open while you read it: the "Open in Explorer" buttons work through it (it closes itself after 30 minutes without using the report).

To scan another drive or folder, drag it onto `DiskExplain.exe`, or run `DiskExplain.exe D:\` from the command line. After `DiskExplain.exe --install-menu` the right-click menu of folders and drives has "Scan with DiskExplain". Run as administrator to see more system folders.

> **Windows shows "Windows protected your PC"?** The program is not signed with a paid certificate, so SmartScreen does not know it yet. Click **More info → Run anyway**. The source code is in this repository, and every release file is built from it by GitHub Actions.

<details>
<summary>Command-line options</summary>

| Option | Description |
|---|---|
| `path` | what to scan (default `C:\`) |
| `--lang en` | interface language: `auto` (Windows display language, default), `en`, `ru` |
| `--unknown-min-gb 1` | minimum size for "unknown" folders |
| `--out file.html` | where to save the report (default: the `reports` folder next to the program) |
| `--json file.json` | also save raw data as JSON |
| `--compare old.html new.html` | compare two saved reports (`.html` or `.json`): what grew, shrank, appeared or disappeared; nothing is scanned |
| `--kb file.json` | use a different knowledge base |
| `--all` | scan all local drives without asking |
| `--threads N` | number of scan threads (default: up to 8 on an SSD, 1 on a hard disk) |
| `--no-open` | do not open the report in a browser |
| `--no-server` | no local server: "Open in Explorer" copies the path instead |
| `--install-menu` | add "Scan with DiskExplain" to the right-click menu of folders and drives (current user, no admin rights) |
| `--uninstall-menu` | remove it from the menu |
| `--no-history` | do not compare with the previous scan and do not remember this one |
| `-q` | no progress indicator |
| `--check-kb` | only validate the knowledge base |
| `--version` | show version |
</details>

## How it works

DiskExplain walks the disk in several threads, matches every folder against [`assets/knowledge_base.json`](assets/knowledge_base.json) and builds the report. Folders over 1 GB that are not in the base are marked ❔, and the app guesses their owner from the Windows registry, `.exe` details and the file types inside.

After each scan a short summary (sizes only) is kept in `%LOCALAPPDATA%\DiskExplain\history`, so the next scan of the same drive can show what changed. The last 30 scans of each drive or folder are kept, plus one a day for 90 days, to compare with a week or a month ago. Any two saved reports can also be compared directly: `DiskExplain.exe --compare old.html new.html`.

Sizes are the space files really take on disk: compressed files (CompactOS, NTFS compression) count with their compressed size, and a file with several hard links (as in WinSxS) is counted once, in the first folder where it is found. If that folder is safe to delete but the same files are also in other folders (a package cache and the projects made from it), those bytes are not counted in "can be freed": deleting only that folder would not free them.

The knowledge base, the languages and the report template are built into the `.exe`. Put a `knowledge_base.json` or a `lang` folder next to it to use your own.

## Building from source

Install [Rust](https://rustup.rs/), then:

```
cargo build --release                  # target\release\diskexplain.exe
cargo test --release                   # tests
cargo run --release -- --check-kb      # validate the knowledge base
```

It builds and runs on Windows only: the scanner uses the Windows API directly.

## Contributing

The easiest way to help is to add folders to the knowledge base or translate the app into your language: see [CONTRIBUTING.md](CONTRIBUTING.md). Not into git? Click "Help the knowledge base" on an unknown folder in the report: a ready issue opens.

## Privacy and disclaimer

Everything runs locally. Reports are saved to the `reports` folder next to the program (or to `%TEMP%\DiskExplain` if that folder is not writable, for example in Program Files) and contain paths from your computer, so do not publish them. Scan summaries in `%LOCALAPPDATA%\DiskExplain\history` contain paths too; delete that folder to forget them.

DiskExplain only gives recommendations. Before deleting anything, make sure you do not need it, and prefer the cleanup method the report suggests. The authors are not responsible for any data loss.

## License

[MIT](LICENSE)
