# 🧭 DiskExplain

**English** | [Русский](README.ru.md)

**A Windows disk analyzer that explains what your folders actually are.**

WizTree and WinDirStat show you *how much* space folders take. DiskExplain tells you *what they are*, whether it is safe to delete them and *the right way* to clean them up.

> 🛡️ DiskExplain **never deletes anything**. It only reads sizes and explains. You stay in control.

> 🌐 **Language note:** the app interface and the knowledge base are currently **in Russian**. English support is planned for version 1.1, and help with translation is very welcome.

![DiskExplain report](docs/screenshot.png)

<sub>Screenshot made with fictional data. See [`docs/demo_report.html`](docs/demo_report.html).</sub>

---

## Features

- 🔍 **Fast scan** (`C:\` by default): about 1 million files in ~30 seconds. Survives access-denied folders, handles paths longer than 260 characters, skips junctions so nothing is counted twice, and ignores OneDrive files that exist only in the cloud.
- 📚 **Knowledge base with 360+ entries**: Windows (Temp, WinSxS, Windows.old, updates, hiberfil/pagefile), browsers, Discord, Telegram, Steam/Epic/Xbox, NVIDIA/AMD shader caches, emulators, Adobe, Docker/WSL, `node_modules`, npm/pip/Gradle/NuGet caches and much more.
- 🧩 **Generic rules** that work for any app: Chromium/Electron caches, `node_modules`, `.venv`, `obj`, Rust `target`, Steam libraries on any drive, and so on.
- 🚦 **For every folder**: a clear name, a plain-language explanation and a safety level:

  | Label | Meaning |
  |---|---|
  | 🟢 **Safe to delete** | caches and temp files that are recreated automatically |
  | 🟡 **Has consequences** | possible, but you lose rollback, need to re-download, or it is your own data |
  | 🔴 **Do not delete** | breaks Windows or installed programs |
  | ❔ **Unknown** | folders over 1 GB that are not in the knowledge base, with a **guess** of what they are |

- 🕵️ **Guesses unknown folders** using the installed-programs registry, `.exe` version info, the file types inside and the folder location.
- 📊 **HTML report** that opens automatically: "you can safely free up ~XX GB", a list sorted by size, filters, search and an "Open in Explorer" button. Dark theme.
- 📴 **Works offline.** No data ever leaves your computer.

## Quick start

Requires **Windows 10/11** and **[Python 3.8+](https://www.python.org/downloads/)**. No third-party packages.

1. Download the project (**Code → Download ZIP**) and unpack it.
2. Double-click **`DiskExplain.bat`**.
3. The report opens in your browser in about half a minute. Keep the black console window open while you read the report: the "Open in Explorer" button works through it.

> If the `.bat` file says Python is not found, install it from [python.org](https://www.python.org/downloads/) and tick **Add python.exe to PATH** during setup.

Or from the command line:

```bash
python diskexplain.py C:\
```

To analyze another drive or folder, drag it onto `DiskExplain.bat` or pass the path: `python diskexplain.py D:\`.

> 💡 Run as administrator to see more system folders (for example `C:\Windows\Temp`).

## Options

| Option | Description |
|---|---|
| `path` | what to scan (default `C:\`) |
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

## How it works

1. **Scan.** The disk is walked with `os.scandir`. For compressed and sparse files (`.vhdx` and others) the real on-disk size is used.
2. **Match.** Every folder is compared with `knowledge_base.json`. Paths use Windows variables (`%LOCALAPPDATA%`, `%APPDATA%`, `%PROGRAMFILES%`…), so they work for any user.
3. **Unknowns.** Anything over 1 GB that is not in the base is marked ❔, and the app collects clues: registry entries, product and company names from `.exe` files, file types and location.
4. **Report.** Totals never count nested folders twice. "Open in Explorer" works through a local server on `127.0.0.1` with a random token, and it can only open folders listed in the report.

## Extending the knowledge base

Found a folder the app does not know? Add an entry to `knowledge_base.json`:

```json
{"id": "my_app_cache",
 "title": "MyApp cache",
 "category": "Программы",
 "level": "safe",
 "paths": ["%LOCALAPPDATA%/MyApp/Cache"],
 "what": "What this folder is, in plain words.",
 "how": "The right way to clean it (app settings, a command, etc.)."}
```

<details>
<summary>All entry fields</summary>

| Field | Description |
|---|---|
| `id` | unique identifier |
| `title`, `category` | name and category shown in the report |
| `level` | `safe` 🟢, `caution` 🟡 or `danger` 🔴 |
| `paths` | folders; `*` and the variables `%LOCALAPPDATA%`, `%APPDATA%`, `%TEMP%`, `%WINDIR%`, `%PROGRAMDATA%`, `%PROGRAMFILES%`, `%PROGRAMFILES(X86)%`, `%USERPROFILE%`, `%SYSTEMDRIVE%`, `%PUBLIC%` are allowed |
| `files` | individual files (for example `%SYSTEMDRIVE%/hiberfil.sys`) |
| `anywhere` | a folder name or path tail that matches anywhere on the disk (`node_modules`, `steamapps/common`, `* Previews.lrdata`) |
| `require` | a file that must exist inside (for example `pyvenv.cfg` for `.venv`) |
| `exclude`, `exclude_contains` | where an `anywhere` rule must not match |
| `only_unexplained` | a generic rule never overrides a more specific entry higher up the path |
| `container` | a shared folder (like `Program Files`): subfolders are analyzed separately |
| `what`, `how` | explanation and cleanup instructions |

The app validates the knowledge base on startup and tells you which entry has a problem.
</details>

Pull requests with new entries are very welcome! 🙌 See [CONTRIBUTING.md](CONTRIBUTING.md). Not into git? Open an issue using the "Add a folder to the knowledge base" template.

## Project structure

```
diskexplain.py          the app (scanner, guesser, report, local server)
knowledge_base.json     knowledge base
DiskExplain.bat         double-click launcher
tests/                  tests (unittest)
docs/                   screenshot, demo report and the script that builds them
.github/                CI checks and issue / pull request templates
```

## For developers

```bash
python diskexplain.py --check-kb              # is the knowledge base valid?
python -m unittest discover -s tests -v       # tests
python docs/make_demo.py                      # rebuild the demo report
```

On every push GitHub Actions validates the knowledge base and runs the tests on Python 3.8, 3.12 and 3.13.

## Privacy

- Everything runs locally, without internet access.
- Reports are saved to the `reports` folder and contain paths and file names from your computer. **Do not publish them** unless you want to share what is on your disk. They are excluded from git (see `.gitignore`).

## ⚠️ Disclaimer

DiskExplain only gives recommendations. The knowledge base is compiled carefully but cannot cover every program and situation. Before deleting anything, make sure you really do not need it, and whenever possible clean up with built-in Windows tools or the app's own settings, as the report suggests. The authors are not responsible for any data loss.

## License

[MIT](LICENSE)
