# Contributing

**English** | [Русский](CONTRIBUTING.ru.md)

The most valuable help is **extending the knowledge base** (`knowledge_base.json`): the more folders the app knows, the fewer "❔ unknown" results everyone gets.

> The knowledge base texts are currently in Russian. Entries written in English are welcome too: they will be kept for the English version planned in 1.1.

## Adding a folder

1. Run DiskExplain and find a folder marked ❔ in the report (or one with a wrong description).
2. Find out which app owns it and the right way to clean it: app settings, official docs or a cleanup command.
3. Add an entry to `knowledge_base.json` (format in the [README](README.md#extending-the-knowledge-base)). Find a similar entry and put yours next to it.
4. Check your work:

   ```bash
   python diskexplain.py --check-kb
   python -m unittest discover -s tests
   ```

5. Open a pull request. Don't want to deal with git? Just open an issue using the "Add a folder to the knowledge base" template.

## Rules for entries

- **No personal paths.** Use variables only: `%USERPROFILE%`, `%LOCALAPPDATA%`, `%APPDATA%`, `%PROGRAMFILES%`… Write paths with `/`.
- **🟢 `safe` only if deleting definitely breaks nothing** (the cache is recreated, the data is in the cloud). If in doubt, use 🟡 `caution`.
- **`how` must describe the right way**, not just "delete the folder": app settings, Windows Settings → Storage, a command (`npm cache clean --force`) and so on. Manual deletion is the last resort.
- **Write in plain language** for people who are not computer experts.
- Make generic `anywhere` rules as precise as possible: use `require` (a marker file inside) and `exclude` so they do not hit unrelated folders with the same name.

## Code

- Python standard library only, compatible with Python 3.8+.
- The app **never deletes anything**. This is the core principle of the project.
- Run the tests before opening a pull request; GitHub Actions also runs them on Python 3.8, 3.12 and 3.13.
