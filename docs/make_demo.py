# -*- coding: utf-8 -*-
"""Builds a demo report from fictional data (for the README screenshots).

Run from the project root:  python docs/make_demo.py
Texts come from the real knowledge base, language files and report template in assets/;
paths, sizes and the "previous scan" are made up. Screenshots: open docs/demo_report.html?lang=en or ?lang=ru.
Standard library only.
"""
import json
import os

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ASSETS = os.path.join(ROOT, "assets")
GB, MB = 1024 ** 3, 1024 ** 2
FALLBACK = "en"

with open(os.path.join(ASSETS, "knowledge_base.json"), encoding="utf-8") as f:
    KB = json.load(f)
ENTRIES = {e["id"]: e for e in KB["entries"]}
BASE = KB.get("base_lang", "ru")
LANGS = {}
for name in sorted(os.listdir(os.path.join(ASSETS, "lang"))):
    if name.endswith(".json"):
        with open(os.path.join(ASSETS, "lang", name), encoding="utf-8") as f:
            d = json.load(f)
        LANGS[d["code"]] = d
with open(os.path.join(ASSETS, "report_template.html"), encoding="utf-8") as f:
    TEMPLATE = f.read()


def text(e, field, lang):
    """Entry text in a language: the translation, else English, else the base language."""
    for code in (lang, FALLBACK):
        if code == BASE:
            break
        if e.get(f"{field}_{code}"):
            return e[f"{field}_{code}"]
    return e.get(field, "")


U = r"C:\Users\User"
L, R = U + r"\AppData\Local", U + r"\AppData\Roaming"

# (entry id, [(path, size in GB, [(subfolder, GB), ...])], size in GB at the previous scan or None = new)
DEMO = [
    ("steam_common", [(r"C:\Program Files (x86)\Steam\steamapps\common", 150.2,
                       [("Cyberpunk 2077", 71.2), ("Baldurs Gate 3", 66.0), ("Counter-Strike 2", 34.1), ("Hades II", 9.6)])], 116.4),
    ("videos", [(U + r"\Videos", 22.4, [("Counter-Strike 2", 14.1), ("Captures", 6.2), ("Discord Clips", 2.1)])], 19.0),
    ("windows_old", [(r"C:\Windows.old", 24.6, [("Windows", 17.9), ("Program Files", 4.1), ("Users", 2.3)])], None),
    ("winsxs", [(r"C:\Windows\WinSxS", 14.2, [])], 13.9),
    ("hiberfil", [(r"C:\hiberfil.sys", 12.7, [])], 12.7),
    ("downloads", [(U + r"\Downloads", 18.3, [("win11.iso", 6.1), ("Installers", 4.4)])], 11.2),
    ("node_modules", [(U + r"\Projects\site\node_modules", 1.4, []), (U + r"\Projects\bot\node_modules", 0.9, []),
                      (U + r"\Projects\old-shop\node_modules", 2.6, [])], 4.8),
    ("chrome_cache", [(L + r"\Google\Chrome\User Data\Default\Cache", 2.9, []),
                      (L + r"\Google\Chrome\User Data\Default\Service Worker\CacheStorage", 1.8, [])], 2.2),
    ("telegram_cache", [(R + r"\Telegram Desktop\tdata\user_data", 6.4, [])], 5.1),
    ("nvidia_shader", [(L + r"\NVIDIA\DXCache", 3.9, [])], 3.8),
    ("softdist_download", [(r"C:\Windows\SoftwareDistribution\Download", 4.6, [])], 1.2),
    ("user_temp", [(L + r"\Temp", 7.3, [])], 6.0),
    ("recycle_bin", [(r"C:\$Recycle.Bin", 34.2, [])], 30.9),
    ("discord_cache", [(R + r"\discord\Cache", 1.1, [])], 0.9),
    ("docker_disk", [(L + r"\Docker\wsl", 12.5, [("disk", 12.5)])], 12.1),
    ("pip_cache", [(L + r"\pip\cache", 1.7, [])], 1.6),
    ("pagefile", [(r"C:\pagefile.sys", 31.9, [])], 31.9),
    ("system32", [(r"C:\Windows\System32", 11.8, [("DriverStore", 6.2)])], 11.7),
]
# groups of the previous scan that are gone now: (entry id, size in GB)
GONE = [("nvidia_installers", 2.4)]

# Unknown folders: (path, GB, top, GB at the previous scan, {lang: (guess, [evidence])}).
# The guess texts are what the app writes for such folders (see src/guess.rs).
UNKNOWN = [
    (r"C:\Games\SomeOnlineGame", 23.5, [("client", 21.4), ("launcher", 1.6)], 23.1, {
        "en": ("Most likely “SomeOnlineGame Launcher” (Example Studio)", [
            "A folder in the drive root — people often install games and programs here or keep their own files.",
            "Contains a program: launcher.exe — SomeOnlineGame Launcher / Example Studio.",
            "Contents: game assets 91%; program files 6% (types: .pak 21.3 GB, .dll 1.2 GB).",
            "The name suggests: games."]),
        "ru": ("Скорее всего, «SomeOnlineGame Launcher» (Example Studio)", [
            "Папка в корне диска — сюда часто ставят игры и программы или складывают свои файлы.",
            "Внутри программа: launcher.exe — SomeOnlineGame Launcher / Example Studio.",
            "По содержимому: игровые ресурсы — 91%; программные файлы — 6% (типы: .pak 21,3 ГБ, .dll 1,2 ГБ).",
            "По названию похоже на: игры."]),
    }),
    (R + r"\SomeEditor", 3.4, [("cache", 2.7)], None, {
        "en": ("Folder “SomeEditor”: mostly video", [
            "Settings and data of “SomeEditor” (AppData\\Roaming).",
            "Contents: video 78%; databases and logs 12% (types: .mp4 2.6 GB, .db 410 MB)."]),
        "ru": ("Папка «SomeEditor»: в основном видео", [
            "Настройки и данные программы «SomeEditor» (AppData\\Roaming).",
            "По содержимому: видео — 78%; базы данных и журналы — 12% (типы: .mp4 2,6 ГБ, .db 410 МБ)."]),
    }),
]


def per_lang(e, field):
    return {c: text(e, field, c) for c in LANGS}


def member(oid, path, gb, top):
    size = int(gb * GB)
    return {"oid": oid, "path": path, "size": size, "total": size, "excl": size, "nfiles": 1000,
            "top": [[n, int(s * GB)] for n, s in top], "inaccessible": False, "is_file": path.endswith(".sys")}


def gb_or_none(v):
    return None if v is None else int(v * GB)


groups, oid = [], 0
for eid, members, prev in DEMO:
    e = ENTRIES[eid]
    ms = []
    for path, gb, top in members:
        oid += 1
        ms.append(member(oid, path, gb, top))
    ms.sort(key=lambda m: -m["size"])
    size = sum(m["size"] for m in ms)
    groups.append({"key": "kb:" + eid, "kind": "kb", "level": e["level"], "id": eid, "category": e["category"],
                   "title": per_lang(e, "title"), "what": per_lang(e, "what"), "how": per_lang(e, "how"),
                   "members": ms, "size": size, "excl": size, "inaccessible": False, "prev": gb_or_none(prev)})
for path, gb, top, prev, texts in UNKNOWN:
    oid += 1
    m = member(oid, path, gb, top)
    groups.append({"key": "unknown:" + path, "kind": "unknown", "level": "unknown", "category": "unknown",
                   "title": os.path.basename(path), "what": "", "how": "", "members": [m],
                   "size": m["size"], "excl": m["size"], "inaccessible": False, "prev": gb_or_none(prev),
                   "guess": {c: texts[c][0] for c in LANGS}, "evidence": {c: texts[c][1] for c in LANGS}})
groups.sort(key=lambda g: -g["size"])

totals = {k: 0 for k in ("safe", "caution", "danger", "unknown")}
for g in groups:
    totals[g["level"]] += g["excl"]
gone = [{"key": "kb:" + eid, "title": per_lang(ENTRIES[eid], "title"), "level": ENTRIES[eid]["level"], "size": int(gb * GB)}
        for eid, gb in GONE]

total_disk, used, prev_used = 476 * GB, 441 * GB, 389 * GB
prev_totals = dict(totals, safe=totals["safe"] - int(6.3 * GB), caution=totals["caution"] - int(39.8 * GB))
with open(os.path.join(ROOT, "Cargo.toml"), encoding="utf-8") as f:
    version = next(l.split('"')[1] for l in f if l.startswith("version"))
report = {
    "version": version, "root": "C:\\", "created": "2026-12-02T12:00", "duration": 9.8,
    "disk": {"total": total_disk, "used": used, "free": total_disk - used},
    "scanned": used - 9 * GB, "cloud": 0, "n_dirs": 184_312, "n_files": 912_448, "n_inacc": 41,
    "inaccessible": [r"C:\System Volume Information", r"C:\Program Files\WindowsApps", r"C:\Windows\CSC"],
    "is_admin": False, "totals": totals, "other": max(0, used - 9 * GB - sum(totals.values())),
    "unaccounted": 9 * GB, "unknown_min": GB, "groups": groups,
    "lang": "en", "fallback": FALLBACK, "base": BASE,
    "langs": {c: {k: d[k] for k in ("code", "name", "locale", "decimal", "units", "levels", "categories", "report")}
              for c, d in LANGS.items()},
    "previous": {"created": "2026-11-18T12:00", "local": "2026-11-18 15:00", "scanned": prev_used - 9 * GB,
                 "disk": {"total": total_disk, "used": prev_used, "free": total_disk - prev_used}, "totals": prev_totals},
    "gone": gone,
}
# the same embedding as src/report.rs: every "<" escaped, so nothing in the data can end the <script> block
data = json.dumps(report, ensure_ascii=False).replace("<", "\\u003c")
page = TEMPLATE.replace("__TOKEN__", "").replace("__DATA__", data)
out = os.path.join(ROOT, "docs", "demo_report.html")
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write(page)
print(out)
