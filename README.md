# 🧭 DiskExplain

**English** | [Русский](README.ru.md)

**A Windows disk analyzer that explains what your folders are and whether it is safe to delete them.**

WizTree and WinDirStat show *how much* space folders take. DiskExplain tells you *what they are* and *the right way* to clean them up. It **never deletes anything**: it only reads sizes and explains.

![DiskExplain report](docs/screenshot.png)

<sub>Screenshot made with fictional data. To try a demo report, download [`docs/demo_report.html`](docs/demo_report.html) and open it in your browser.</sub>

## Features

- 🔍 **Fast scan**: about 1 million files in ~30 seconds on an SSD.
- 📚 **360+ known folders**: Windows, browsers, games and launchers, GPU caches, messengers, dev tools (`node_modules`, `.venv`, npm/pip/Gradle caches…) and more.
- 🚦 **A clear label for every folder**: 🟢 safe to delete · 🟡 has consequences · 🔴 do not delete · ❔ unknown (with a guess of what it is).
- 📊 **HTML report** that opens automatically: "you can safely free up ~XX GB", filters, search, "Open in Explorer".
- 🌐 **English and Russian.** The language follows your Windows display language and can be switched in the report with one click.
- 📴 **Works offline.** No data leaves your computer.

## Quick start

Requires **Windows 10/11** and **[Python 3.8+](https://www.python.org/downloads/)**. No other dependencies.

1. Download the project (**Code → Download ZIP**) and unpack it.
2. Double-click **`DiskExplain.bat`**.
3. The report opens in your browser in about half a minute (longer on an HDD). Keep the console window open while you read it.

Or from the command line: `python diskexplain.py C:\` (any drive or folder works). Run as administrator to see more system folders.

> If the `.bat` file says Python is not found, install it from [python.org](https://www.python.org/downloads/) and tick **Add python.exe to PATH**.

<details>
<summary>Command-line options</summary>

| Option | Description |
|---|---|
| `path` | what to scan (default `C:\`) |
| `--lang en` | interface language: `auto` (Windows display language, default), `en`, `ru` |
| `--unknown-min-gb 1` | minimum size for "unknown" folders |
| `--out file.html` | where to save the report (default: the `reports` folder) |
| `--json file.json` | also save raw data as JSON |
| `--kb file.json` | use a different knowledge base |
| `--no-open` | do not open the report in a browser |
| `--no-server` | no local server: "Open in Explorer" copies the path instead |
| `--no-guess` | do not guess owners of unknown folders (faster) |
| `-q` | no progress indicator |
| `--check-kb` | only validate the knowledge base |
| `--version` | show version |
</details>

## How it works

DiskExplain walks the disk, matches every folder against [`knowledge_base.json`](knowledge_base.json) and builds the report. Folders over 1 GB that are not in the base are marked ❔, and the app guesses their owner from the Windows registry, `.exe` details and the file types inside.

## Contributing

The easiest way to help is to add folders to the knowledge base or translate the app into your language: see [CONTRIBUTING.md](CONTRIBUTING.md). Not into git? Open an issue using the "Add a folder" template.

## Privacy and disclaimer

Everything runs locally. Reports are saved to the `reports` folder and contain paths from your computer, so do not publish them.

DiskExplain only gives recommendations. Before deleting anything, make sure you do not need it, and prefer the cleanup method the report suggests. The authors are not responsible for any data loss.

## License

[MIT](LICENSE)
