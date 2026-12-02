# -*- coding: utf-8 -*-
"""Строит демо-отчёт на вымышленных данных (для README и скриншота).

Запуск из корня проекта:  python docs/make_demo.py
Тексты берутся из настоящей базы знаний, пути и размеры — выдуманные.
"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import diskexplain as dx  # noqa: E402

GB, MB = dx.GB, dx.MB
U = r"C:\Users\User"
L, R = U + r"\AppData\Local", U + r"\AppData\Roaming"

kb = json.load(open(os.path.join(ROOT, "knowledge_base.json"), encoding="utf-8"))
ENTRIES = {e["id"]: e for e in kb["entries"]}

# (id записи, [(путь, размер в ГБ, [(подпапка, ГБ), ...])])
DEMO = [
    ("steam_common", [(r"C:\Program Files (x86)\Steam\steamapps\common", 150.2,
                       [("Cyberpunk 2077", 71.2), ("Baldurs Gate 3", 66.0), ("Counter-Strike 2", 34.1), ("Hades II", 9.6)])]),
    ("videos", [(U + r"\Videos", 64.8, [("Counter-Strike 2", 41.3), ("Captures", 12.9), ("Discord Clips", 3.2)])]),
    ("windows_old", [(r"C:\Windows.old", 24.6, [("Windows", 17.9), ("Program Files", 4.1), ("Users", 2.3)])]),
    ("winsxs", [(r"C:\Windows\WinSxS", 14.2, [])]),
    ("hiberfil", [(r"C:\hiberfil.sys", 12.7, [])]),
    ("downloads", [(U + r"\Downloads", 18.3, [("win11.iso", 6.1), ("Установщики", 4.4)])]),
    ("node_modules", [(U + r"\Projects\site\node_modules", 1.4, []), (U + r"\Projects\bot\node_modules", 0.9, []),
                      (U + r"\Projects\old-shop\node_modules", 2.6, [])]),
    ("chrome_cache", [(L + r"\Google\Chrome\User Data\Default\Cache", 2.9, []),
                      (L + r"\Google\Chrome\User Data\Default\Service Worker\CacheStorage", 1.8, [])]),
    ("telegram_cache", [(R + r"\Telegram Desktop\tdata\user_data", 6.4, [])]),
    ("nvidia_shader", [(L + r"\NVIDIA\DXCache", 3.9, [])]),
    ("softdist_download", [(r"C:\Windows\SoftwareDistribution\Download", 4.6, [])]),
    ("user_temp", [(L + r"\Temp", 7.3, [])]),
    ("recycle_bin", [(r"C:\$Recycle.Bin", 5.2, [])]),
    ("discord_cache", [(R + r"\discord\Cache", 1.1, [])]),
    ("docker_disk", [(L + r"\Docker\wsl", 38.5, [("disk", 38.5)])]),
    ("pip_cache", [(L + r"\pip\cache", 1.7, [])]),
    ("pagefile", [(r"C:\pagefile.sys", 8.0, [])]),
    ("system32", [(r"C:\Windows\System32", 11.8, [("DriverStore", 6.2)])]),
]
UNKNOWN = [
    (r"C:\Games\SomeOnlineGame", 23.5, "Скорее всего, «SomeOnlineGame Launcher» (Example Studio)",
     ["Папка в корне диска — сюда часто ставят игры и программы или складывают свои файлы.",
      "Внутри программа: launcher.exe — SomeOnlineGame Launcher / Example Studio.",
      "По содержимому: игровые ресурсы — 91%; программные файлы — 6% (типы: .pak 21,3 ГБ, .dll 1,2 ГБ).",
      "По названию похоже на: игры."], [("client", 21.4), ("launcher", 1.6)]),
    (R + r"\SomeEditor", 3.4, "Данные «SomeEditor»",
     ["Настройки и данные программы «SomeEditor» (AppData\\Roaming).",
      "По содержимому: видео — 78%; базы данных и журналы — 12% (типы: .mp4 2,6 ГБ, .db 410 МБ)."], [("cache", 2.7)]),
]

groups, oid = [], 0
for eid, members in DEMO:
    e = ENTRIES[eid]
    ms = []
    for path, gb, top in members:
        oid += 1
        size = int(gb * GB)
        ms.append({"oid": oid, "path": path, "size": size, "total": size, "excl": size, "nfiles": 1000,
                   "top": [(n, int(s * GB)) for n, s in top], "inaccessible": False, "is_file": path.endswith(".sys")})
    ms.sort(key=lambda m: -m["size"])
    size = sum(m["size"] for m in ms)
    groups.append({"key": "kb:" + eid, "kind": "kb", "level": e["level"], "id": eid, "title": e["title"],
                   "category": e["category"], "what": e["what"], "how": e["how"], "members": ms,
                   "size": size, "excl": size, "inaccessible": False})
for path, gb, guess, ev, top in UNKNOWN:
    oid += 1
    size = int(gb * GB)
    groups.append({"key": "unknown:" + path, "kind": "unknown", "level": "unknown", "title": os.path.basename(path),
                   "category": "Неизвестно", "what": "", "how": "", "guess": guess, "evidence": ev,
                   "members": [{"oid": oid, "path": path, "size": size, "total": size, "excl": size, "nfiles": 500,
                                "top": [(n, int(s * GB)) for n, s in top], "inaccessible": False, "is_file": False}],
                   "size": size, "excl": size, "inaccessible": False})
groups.sort(key=lambda g: -g["size"])

totals = {k: 0 for k in ("safe", "caution", "danger", "unknown")}
for g in groups:
    totals[g["level"]] += g["excl"]
total_disk, used = 476 * GB, 441 * GB
report = {
    "root": "C:\\", "created": "02.12.2026 12:00", "duration": 31.4,
    "disk": {"total": total_disk, "used": used, "free": total_disk - used},
    "scanned": used - 9 * GB, "cloud": 0, "n_dirs": 184_312, "n_files": 912_448, "n_inacc": 41,
    "inaccessible": [r"C:\System Volume Information", r"C:\Program Files\WindowsApps", r"C:\Windows\CSC"],
    "is_admin": False, "totals": totals, "other": max(0, used - 9 * GB - sum(totals.values())),
    "unaccounted": 9 * GB, "unknown_min": GB, "groups": groups,
}
out = os.path.join(ROOT, "docs", "demo_report.html")
with open(out, "w", encoding="utf-8") as f:
    f.write(dx.render_html(report))
print(out)
