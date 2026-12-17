# Contributing

**English** | [Русский](CONTRIBUTING.ru.md)

The most valuable help is **extending the knowledge base** (`assets/knowledge_base.json`): the more folders the app knows, the fewer "❔ unknown" results everyone gets. Translations into new languages are very welcome too (see below).

## Adding a folder

1. Run DiskExplain and find a folder marked ❔ in the report (or one with a wrong description).
2. Find out which app owns it and the right way to clean it: app settings, official docs or a cleanup command.
3. Add an entry to `assets/knowledge_base.json` (format below). Find a similar entry and put yours next to it.
4. Check your work. Without Rust, with the released program:

   ```
   DiskExplain.exe --check-kb --kb assets\knowledge_base.json
   ```

   With [Rust](https://rustup.rs/) installed (the knowledge base is built into the program, so this checks the new one):

   ```
   cargo run --release -- --check-kb
   cargo test --release
   ```

5. Open a pull request. Don't want to deal with git? Just open an issue using the "Add a folder to the knowledge base" template.

## Entry format

```json
{"id": "my_app_cache",
 "title": "Кэш MyApp",
 "title_en": "MyApp cache",
 "category": "programs",
 "level": "safe",
 "paths": ["%LOCALAPPDATA%/MyApp/Cache"],
 "what": "Что это за папка — простыми словами.",
 "what_en": "What this folder is, in plain words.",
 "how": "Как правильно её чистить.",
 "how_en": "The right way to clean it (app settings, a command, etc.)."}
```

The base language of the knowledge base is Russian (`title`, `what`, `how`); translations go into fields with a language suffix (`title_en`, `what_en`, `how_en`). If you only know English, write the English fields and copy them into the base ones — a maintainer will translate. `--check-kb` lists entries with missing translations.

| Field | Description |
|---|---|
| `id` | unique identifier |
| `title` (+ `title_en`…) | name shown in the report |
| `category` | category code: `system`, `programs`, `browsers`, `messengers`, `games`, `video`, `personal`, `cloud`, `dev` |
| `level` | `safe` 🟢, `caution` 🟡 or `danger` 🔴 |
| `paths` | folders; `*` and the variables `%LOCALAPPDATA%`, `%APPDATA%`, `%TEMP%`, `%WINDIR%`, `%PROGRAMDATA%`, `%PROGRAMFILES%`, `%PROGRAMFILES(X86)%`, `%USERPROFILE%`, `%SYSTEMDRIVE%`, `%PUBLIC%` are allowed; `%DRIVE%` is the root of any drive (for folders every drive has, like `%DRIVE%/$Recycle.Bin`), `%SYSTEMDRIVE%` only the system one |
| `files` | individual files (for example `%SYSTEMDRIVE%/hiberfil.sys`) |
| `anywhere` | a folder name or path tail that matches anywhere on the disk (`node_modules`, `steamapps/common`, `* Previews.lrdata`) |
| `require` | a file that must exist inside (for example `pyvenv.cfg` for `.venv`) |
| `exclude`, `exclude_contains` | where an `anywhere` rule must not match |
| `only_unexplained` | a generic rule never overrides a more specific entry higher up the path |
| `container` | a shared folder (like `Program Files`): subfolders are analyzed separately |
| `what`, `how` (+ `_en`…) | explanation and cleanup instructions |

The app validates the knowledge base on startup and tells you which entry has a problem.

## Translating into your language

No coding needed:

1. Copy `assets/lang/en.json` to `assets/lang/<code>.json` (for example `assets/lang/de.json`), set `"code"`, `"name"`, `"locale"`, `"decimal"` and `"units"`, then translate the values. Keep the keys and the `{placeholders}` unchanged.
2. Optionally add `title_<code>`, `what_<code>`, `how_<code>` to knowledge base entries. Missing ones fall back to English.
3. Write Windows menu paths the way they look in Windows in your language (for example *Einstellungen → System → Speicher*).
4. To try it without building: put a `lang` folder with all language files (`en.json`, `ru.json` and yours) next to `DiskExplain.exe` and run it with `--lang <code>`.
5. In a pull request, also add the file to `EMBEDDED_LANGS` in `src/main.rs` (a maintainer can do it for you). The tests check that your file has all keys and placeholders.

The new language is picked automatically on Windows in that language and appears in the report's language switcher.

## Rules for entries

- **No personal paths.** Use variables only: `%USERPROFILE%`, `%LOCALAPPDATA%`, `%APPDATA%`, `%PROGRAMFILES%`… Write paths with `/`.
- **🟢 `safe` only if deleting definitely breaks nothing** (the cache is recreated, the data is in the cloud). If in doubt, use 🟡 `caution`.
- **`how` must describe the right way**, not just "delete the folder": app settings, Windows Settings → Storage, a command (`npm cache clean --force`) and so on. Manual deletion is the last resort.
- **Write in plain language** for people who are not computer experts.
- Make generic `anywhere` rules as precise as possible: use `require` (a marker file inside) and `exclude` so they do not hit unrelated folders with the same name.

## How the app works

1. **Scan.** The disk is walked in several threads (one thread on a hard disk); the result is exactly the same as with one thread. Junctions are not followed, cloud-only OneDrive files are not counted, and for compressed/sparse files (`.vhdx` etc.) the real on-disk size is used.
2. **Match.** Every folder is compared with the knowledge base. Paths use Windows variables, so they work for any user.
3. **Unknowns.** Anything over 1 GB that is not in the base is marked ❔; the app collects clues from the registry, `.exe` version info, file types and location.
4. **Report.** Totals never count nested folders twice. "Open in Explorer" works through a local server on `127.0.0.1` with a random token and can only open folders listed in the report.
5. **History.** A short summary of every scan is kept in `%LOCALAPPDATA%\DiskExplain\history`; the next scan of the same drive shows what changed.

## Project structure

```
src/main.rs             command line, help, the order of the steps
src/scan.rs             walking the disk (single- and multi-threaded)
src/kb.rs               the knowledge base: loading, checking, matching folders
src/guess.rs            guesses for unknown folders
src/report.rs           the report data and the HTML page
src/server.rs           the local server behind "Open in Explorer"
src/history.rs          comparison with the previous scan
src/lang.rs             interface languages
src/paths.rs            path helpers
src/winapi.rs           Windows API calls
src/tests.rs            tests
assets/                 knowledge base, languages and report template (built into the .exe)
docs/                   screenshots, demo report and the script that builds them
.github/                CI checks, release build and issue / pull request templates
```

## Code

- Rust (stable). Dependencies: `serde_json` and `rayon` only.
- The app **never deletes anything**. This is the core principle of the project.
- Useful commands:

  ```
  cargo run --release -- --check-kb        # is the knowledge base valid?
  cargo test --release                     # tests
  cargo clippy --release --all-targets     # lints
  cargo run --release --example make_demo  # rebuild the demo report
  ```

- On every push GitHub Actions validates the knowledge base, runs the tests and scans a folder. A tag like `v2.1.0` builds `DiskExplain.exe` and attaches it to a draft release.
