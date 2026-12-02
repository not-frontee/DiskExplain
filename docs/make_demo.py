# -*- coding: utf-8 -*-
"""Builds a demo report from fictional data (for the README screenshots).

Run from the project root:  python docs/make_demo.py
Texts come from the real knowledge base and language files; paths and sizes are made up.
Screenshots: open docs/demo_report.html?lang=en or ?lang=ru.
"""
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import diskexplain as dx  # noqa: E402

GB = dx.GB
U = r"C:\Users\User"
L, R = U + r"\AppData\Local", U + r"\AppData\Roaming"

LANGS = dx.load_languages()
KB = dx.KnowledgeBase(os.path.join(ROOT, "knowledge_base.json"), [{}])   # no variables needed: only texts are used

# (entry id, [(path, size in GB, [(subfolder, GB), ...])])
DEMO = [
    ("steam_common", [(r"C:\Program Files (x86)\Steam\steamapps\common", 150.2,
                       [("Cyberpunk 2077", 71.2), ("Baldurs Gate 3", 66.0), ("Counter-Strike 2", 34.1), ("Hades II", 9.6)])]),
    ("videos", [(U + r"\Videos", 22.4, [("Counter-Strike 2", 14.1), ("Captures", 6.2), ("Discord Clips", 2.1)])]),
    ("windows_old", [(r"C:\Windows.old", 24.6, [("Windows", 17.9), ("Program Files", 4.1), ("Users", 2.3)])]),
    ("winsxs", [(r"C:\Windows\WinSxS", 14.2, [])]),
    ("hiberfil", [(r"C:\hiberfil.sys", 12.7, [])]),
    ("downloads", [(U + r"\Downloads", 18.3, [("win11.iso", 6.1), ("Installers", 4.4)])]),
    ("node_modules", [(U + r"\Projects\site\node_modules", 1.4, []), (U + r"\Projects\bot\node_modules", 0.9, []),
                      (U + r"\Projects\old-shop\node_modules", 2.6, [])]),
    ("chrome_cache", [(L + r"\Google\Chrome\User Data\Default\Cache", 2.9, []),
                      (L + r"\Google\Chrome\User Data\Default\Service Worker\CacheStorage", 1.8, [])]),
    ("telegram_cache", [(R + r"\Telegram Desktop\tdata\user_data", 6.4, [])]),
    ("nvidia_shader", [(L + r"\NVIDIA\DXCache", 3.9, [])]),
    ("softdist_download", [(r"C:\Windows\SoftwareDistribution\Download", 4.6, [])]),
    ("user_temp", [(L + r"\Temp", 7.3, [])]),
    ("recycle_bin", [(r"C:\$Recycle.Bin", 34.2, [])]),
    ("discord_cache", [(R + r"\discord\Cache", 1.1, [])]),
    ("docker_disk", [(L + r"\Docker\wsl", 12.5, [("disk", 12.5)])]),
    ("pip_cache", [(L + r"\pip\cache", 1.7, [])]),
    ("pagefile", [(r"C:\pagefile.sys", 31.9, [])]),
    ("system32", [(r"C:\Windows\System32", 11.8, [("DriverStore", 6.2)])]),
]
UNKNOWN = [
    (r"C:\Games\SomeOnlineGame", 23.5, [("client", 21.4), ("launcher", 1.6)],
     {"exact": [], "owner": [], "inside": [], "ctx": "root", "name": "SomeOnlineGame",
      "exe": ("launcher.exe", "SomeOnlineGame Launcher", "Example Studio"),
      "groups": [("game", 91), ("programs", 6)], "types": [(".pak", int(21.3 * GB)), (".dll", int(1.2 * GB))],
      "biggest": [], "hints": ["game"], "dominant": "game"}),
    (R + r"\SomeEditor", 3.4, [("cache", 2.7)],
     {"exact": [], "owner": [], "inside": [], "ctx": "roaming", "name": "SomeEditor", "exe": None,
      "groups": [("video", 78), ("db", 12)], "types": [(".mp4", int(2.6 * GB)), (".db", 410 * dx.MB)],
      "biggest": [], "hints": [], "dominant": "video"}),
]


def member(oid, path, gb, top):
    size = int(gb * GB)
    return {"oid": oid, "path": path, "size": size, "total": size, "excl": size, "nfiles": 1000,
            "top": [(n, int(s * GB)) for n, s in top], "inaccessible": False, "is_file": path.endswith(".sys")}


groups, oid = [], 0
for eid, members in DEMO:
    e = KB.entries[eid]
    ms = []
    for path, gb, top in members:
        oid += 1
        ms.append(member(oid, path, gb, top))
    ms.sort(key=lambda m: -m["size"])
    size = sum(m["size"] for m in ms)
    groups.append({"key": "kb:" + eid, "kind": "kb", "level": e["level"], "id": eid, "category": e["category"],
                   "title": {c: KB.text(e, "title", c) for c in LANGS},
                   "what": {c: KB.text(e, "what", c) for c in LANGS},
                   "how": {c: KB.text(e, "how", c) for c in LANGS},
                   "members": ms, "size": size, "excl": size, "inaccessible": False})
for path, gb, top, facts in UNKNOWN:
    oid += 1
    m = member(oid, path, gb, top)
    g = {"key": "unknown:" + path, "kind": "unknown", "level": "unknown", "category": "unknown",
         "title": os.path.basename(path), "what": "", "how": "", "members": [m],
         "size": m["size"], "excl": m["size"], "inaccessible": False, "guess": {}, "evidence": {}}
    for code, T in LANGS.items():
        g["guess"][code], g["evidence"][code] = dx.Guesser._describe(facts, T)
    groups.append(g)
groups.sort(key=lambda g: -g["size"])

totals = {k: 0 for k in ("safe", "caution", "danger", "unknown")}
for g in groups:
    totals[g["level"]] += g["excl"]
total_disk, used = 476 * GB, 441 * GB
report = {
    "version": dx.__version__, "root": "C:\\", "created": "2026-12-02T12:00", "duration": 31.4,
    "disk": {"total": total_disk, "used": used, "free": total_disk - used},
    "scanned": used - 9 * GB, "cloud": 0, "n_dirs": 184_312, "n_files": 912_448, "n_inacc": 41,
    "inaccessible": [r"C:\System Volume Information", r"C:\Program Files\WindowsApps", r"C:\Windows\CSC"],
    "is_admin": False, "totals": totals, "other": max(0, used - 9 * GB - sum(totals.values())),
    "unaccounted": 9 * GB, "unknown_min": GB, "groups": groups,
    "lang": "en", "fallback": dx.FALLBACK_LANG, "base": KB.base_lang,
    "langs": {c: T.for_report() for c, T in LANGS.items()},
}
out = os.path.join(ROOT, "docs", "demo_report.html")
with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write(dx.render_html(report))
print(out)
