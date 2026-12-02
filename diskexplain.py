#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
DiskExplain — анализатор диска, который объясняет, что лежит в папках.

Сканирует диск, сверяет папки с базой знаний (knowledge_base.json) и строит
HTML-отчёт: что это за папка, можно ли её удалять и как правильно чистить.

Программа НИЧЕГО НЕ УДАЛЯЕТ — только читает размеры и объясняет.

Запуск:   python diskexplain.py C:\\
Справка:  python diskexplain.py --help
Только стандартная библиотека Python 3.8+ (рассчитано на Windows 10/11). Лицензия MIT.
"""
from __future__ import annotations

__version__ = "1.0.0"

import argparse
import ctypes
import datetime as dt
import fnmatch
import html
import http.server
import json
import pathlib
import os
import re
import secrets
import shutil
import struct
import subprocess
import sys
import time
import webbrowser
from collections import Counter, defaultdict
from urllib.parse import parse_qs, urlparse

IS_WIN = os.name == "nt"
MB = 1024 ** 2
GB = 1024 ** 3
APP_DIR = os.path.dirname(os.path.abspath(__file__))

# Атрибуты файлов Windows
FA_SPARSE = 0x200
FA_COMPRESSED = 0x800
FA_OFFLINE = 0x1000
FA_RECALL_ON_OPEN = 0x40000
FA_RECALL_ON_DATA_ACCESS = 0x400000
FA_CLOUD = FA_OFFLINE | FA_RECALL_ON_OPEN | FA_RECALL_ON_DATA_ACCESS

LEVELS = ("safe", "caution", "danger")
RETAIN_CHILD = 1 * MB          # подпапки меньше этого не запоминаем для «крупнейших внутри»
MIN_ITEM = 1 * MB              # найденные по базе папки меньше этого не попадают в отчёт


for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(errors="replace")
    except Exception:
        pass


# ───────────────────────────── пути ─────────────────────────────

IO_REPARSE_TAG_MOUNT_POINT = 0xA0000003


def is_junction(de) -> bool:
    """Точка соединения (junction) — в неё не заходим, иначе папки посчитаются дважды.
    DirEntry.is_junction() есть только с Python 3.12, для старых версий смотрим тег reparse."""
    fn = getattr(de, "is_junction", None)
    if fn is not None:
        return fn()
    try:
        return getattr(de.stat(follow_symlinks=False), "st_reparse_tag", 0) == IO_REPARSE_TAG_MOUNT_POINT
    except OSError:
        return False


def to_ext(path: str) -> str:
    """Путь с префиксом \\\\?\\ — чтобы читать пути длиннее 260 символов."""
    if not IS_WIN or path.startswith("\\\\?\\"):
        return path
    if path.startswith("\\\\"):
        return "\\\\?\\UNC\\" + path[2:]
    return "\\\\?\\" + path


def from_ext(path: str) -> str:
    if path.startswith("\\\\?\\UNC\\"):
        return "\\\\" + path[8:]
    if path.startswith("\\\\?\\"):
        return path[4:]
    return path


def norm(path: str) -> str:
    return os.path.normcase(os.path.normpath(path))


def ncomp(npath: str) -> int:
    return npath.rstrip("\\/").count(os.sep) + 1


def is_under(npath: str, nparent: str) -> bool:
    nparent = nparent.rstrip("\\")
    return npath == nparent or npath.startswith(nparent + "\\")


def fmt_size(n: float) -> str:
    if n >= GB:
        v = n / GB
        s = f"{v:.0f}" if v >= 100 else f"{v:.1f}"
        return s.replace(".", ",") + " ГБ"
    if n >= MB:
        return f"{n / MB:.0f} МБ"
    if n >= 1024:
        return f"{n / 1024:.0f} КБ"
    return f"{int(n)} Б"


def real(p: str) -> str:
    try:
        if os.path.exists(p):
            return os.path.realpath(p)
    except OSError:
        pass
    return p


# ─────────────────────── WinAPI через ctypes ───────────────────────

_GetCompressedFileSizeW = None
if IS_WIN:
    try:
        _k32 = ctypes.WinDLL("kernel32", use_last_error=True)
        _GetCompressedFileSizeW = _k32.GetCompressedFileSizeW
        _GetCompressedFileSizeW.argtypes = [ctypes.c_wchar_p, ctypes.POINTER(ctypes.c_ulong)]
        _GetCompressedFileSizeW.restype = ctypes.c_ulong
    except Exception:
        _GetCompressedFileSizeW = None


def allocated_size(path: str):
    """Реальный размер на диске для сжатых/разреженных файлов (vhdx и т.п.)."""
    if _GetCompressedFileSizeW is None:
        return None
    high = ctypes.c_ulong(0)
    ctypes.set_last_error(0)
    low = _GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == 0xFFFFFFFF and ctypes.get_last_error() != 0:
        return None
    return (high.value << 32) + low


def exe_version_info(path: str) -> dict:
    """ProductName / CompanyName / FileDescription из ресурсов .exe."""
    if not IS_WIN:
        return {}
    try:
        ver = ctypes.WinDLL("version")
        ver.GetFileVersionInfoSizeW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p]
        ver.GetFileVersionInfoSizeW.restype = ctypes.c_uint
        ver.GetFileVersionInfoW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint, ctypes.c_uint, ctypes.c_void_p]
        ver.VerQueryValueW.argtypes = [ctypes.c_void_p, ctypes.c_wchar_p,
                                       ctypes.POINTER(ctypes.c_void_p), ctypes.POINTER(ctypes.c_uint)]
        size = ver.GetFileVersionInfoSizeW(path, None)
        if not size:
            return {}
        buf = ctypes.create_string_buffer(size)
        if not ver.GetFileVersionInfoW(path, 0, size, buf):
            return {}
        lp, ln = ctypes.c_void_p(), ctypes.c_uint()
        cps = []
        if ver.VerQueryValueW(buf, "\\VarFileInfo\\Translation", ctypes.byref(lp), ctypes.byref(ln)) and ln.value >= 4:
            raw = ctypes.string_at(lp.value, ln.value)
            for i in range(0, len(raw) - 3, 4):
                cps.append(struct.unpack_from("<HH", raw, i))
        cps += [(0x0409, 0x04B0), (0x0409, 0x04E4), (0x0419, 0x04B0)]
        out = {}
        for key in ("ProductName", "CompanyName", "FileDescription"):
            for lang, cp in cps:
                q = f"\\StringFileInfo\\{lang:04x}{cp:04x}\\{key}"
                if ver.VerQueryValueW(buf, q, ctypes.byref(lp), ctypes.byref(ln)) and ln.value > 1:
                    val = ctypes.wstring_at(lp.value, ln.value - 1).strip()
                    if val:
                        out[key] = val
                        break
        return out
    except Exception:
        return {}


def read_installed_programs() -> list:
    """Список установленных программ из реестра: (папка, название, издатель)."""
    if not IS_WIN:
        return []
    try:
        import winreg
    except ImportError:
        return []
    sub = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"
    sources = [
        (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_64KEY),
        (winreg.HKEY_LOCAL_MACHINE, winreg.KEY_WOW64_32KEY),
        (winreg.HKEY_CURRENT_USER, 0),
    ]
    bad_parts = ("\\windows\\", "\\installer", "package cache", "\\{", "\\system32")
    res, seen = [], set()

    def q(k, name):
        try:
            v = winreg.QueryValueEx(k, name)[0]
            return v.strip() if isinstance(v, str) else ""
        except OSError:
            return ""

    for hive, flag in sources:
        try:
            root = winreg.OpenKey(hive, sub, 0, winreg.KEY_READ | flag)
        except OSError:
            continue
        i = 0
        while True:
            try:
                name = winreg.EnumKey(root, i)
            except OSError:
                break
            i += 1
            try:
                with winreg.OpenKey(root, name, 0, winreg.KEY_READ | flag) as k:
                    dn, pub = q(k, "DisplayName"), q(k, "Publisher")
                    loc, icon = q(k, "InstallLocation").strip('"'), q(k, "DisplayIcon")
            except OSError:
                continue
            if not dn:
                continue
            if not loc:
                if icon:
                    icon = icon.split(",")[0].strip().strip('"')
                    if icon.lower().endswith((".exe", ".ico", ".dll")):
                        loc = os.path.dirname(icon)
            if not loc or len(loc) < 4:
                continue
            nl = norm(loc).rstrip("\\")
            if any(b in nl + "\\" for b in bad_parts) or ncomp(nl) < 2:
                continue
            key = (nl, dn)
            if key in seen:
                continue
            seen.add(key)
            res.append((nl, dn, pub))
        winreg.CloseKey(root)
    return res


# ─────────────────────────── база знаний ───────────────────────────

VAR_RE = re.compile(r"%([^%]+)%")
KB_KEYS = {"id", "title", "category", "level", "what", "how", "paths", "files", "anywhere", "require",
           "exclude", "exclude_contains", "container", "only_unexplained"}
USER_VARS = ("USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP")


def build_profiles() -> list:
    """Наборы переменных окружения: для текущего пользователя и для других профилей в C:\\Users."""
    env = {k.upper(): v for k, v in os.environ.items()}
    sysd = env.get("SYSTEMDRIVE", "C:")
    base = {"SYSTEMDRIVE": sysd}
    for k in ("WINDIR", "SYSTEMROOT", "PROGRAMDATA", "ALLUSERSPROFILE", "PROGRAMFILES",
              "PROGRAMFILES(X86)", "PROGRAMW6432", "PUBLIC", "COMMONPROGRAMFILES"):
        if env.get(k):
            base[k] = real(env[k])
    cur = dict(base)
    for k in USER_VARS:
        if env.get(k):
            cur[k] = real(env[k])
    profiles = [cur]
    cur_home = norm(cur.get("USERPROFILE", ""))
    skip = {"public", "default", "default user", "all users", "defaultapppool"}
    try:
        with os.scandir(sysd + "\\Users") as it:
            for de in it:
                try:
                    if (not de.is_dir(follow_symlinks=False) or de.is_symlink()
                            or is_junction(de)):
                        continue
                except OSError:
                    continue
                if de.name.lower() in skip or norm(de.path) == cur_home:
                    continue
                p = de.path
                profiles.append({**base, "USERPROFILE": p,
                                 "LOCALAPPDATA": p + "\\AppData\\Local",
                                 "APPDATA": p + "\\AppData\\Roaming",
                                 "TEMP": p + "\\AppData\\Local\\Temp",
                                 "TMP": p + "\\AppData\\Local\\Temp"})
    except OSError:
        pass
    return profiles


def expand_all(raw: str, profiles: list) -> list:
    out = []
    for vars_ in profiles:
        missing = []

        def rep(m):
            v = vars_.get(m.group(1).upper())
            if v is None:
                missing.append(m.group(1))
                return ""
            return v

        s = VAR_RE.sub(rep, raw)
        if not missing and s not in out:
            out.append(s)
    return out


class KnowledgeBase:
    def __init__(self, path: str, profiles: list):
        with open(path, encoding="utf-8") as f:
            data = json.load(f)
        self.entries = {}
        self.exact = {}
        self.patterns = defaultdict(list)    # число компонентов → [(префикс, шаблон, запись)]
        self.anywhere = defaultdict(list)    # имя папки → [(хвост пути, запись)]
        self.anywhere_wild = []              # [(регулярка имени, хвост пути до него, запись)]
        self.files = {}
        self.file_dirs = set()
        self.container_paths = set()
        for e in data["entries"]:
            eid = e.get("id")
            if not eid:
                raise ValueError(f"запись без id: {e.get('title')}")
            if eid in self.entries:
                raise ValueError(f"Повтор id в базе знаний: {eid}")
            if e.get("level") not in LEVELS:
                raise ValueError(f"{eid}: level должен быть одним из {LEVELS}")
            bad = set(e) - KB_KEYS
            if bad:
                raise ValueError(f"{eid}: неизвестные поля {sorted(bad)}")
            for k in ("title", "category", "what"):
                if not isinstance(e.get(k), str) or not e[k].strip():
                    raise ValueError(f"{eid}: не заполнено поле {k}")
            for k in ("paths", "files", "anywhere", "exclude", "exclude_contains"):
                if k in e and not (isinstance(e[k], list) and all(isinstance(x, str) and x for x in e[k])):
                    raise ValueError(f"{eid}: поле {k} должно быть списком строк")
            if not (e.get("paths") or e.get("files") or e.get("anywhere")):
                raise ValueError(f"{eid}: нужно хотя бы одно из paths / files / anywhere")
            self.entries[eid] = e
            for raw in e.get("paths", []):
                for p in expand_all(raw, profiles):
                    np_ = norm(p)
                    if e.get("container"):
                        self.container_paths.add(np_)
                    if any(c in np_ for c in "*?["):
                        cut = min(i for i in (np_.find("*"), np_.find("?"), np_.find("[")) if i >= 0)
                        self.patterns[ncomp(np_)].append((np_[:cut], np_, e))
                    else:
                        self.exact.setdefault(np_, e)
            for raw in e.get("files", []):
                for p in expand_all(raw, profiles):
                    np_ = norm(p)
                    self.files.setdefault(np_, e)
                    self.file_dirs.add(os.path.dirname(np_))
            for raw in e.get("anywhere", []):
                s = norm(raw).strip("\\")
                head, _, last = s.rpartition("\\")
                if any(c in last for c in "*?["):
                    # шаблон в имени папки, например «* Previews.lrdata» или «world_of_tanks*»
                    rx = re.compile(fnmatch.translate(last))
                    self.anywhere_wild.append((rx, ("\\" + head) if head else "", e))
                else:
                    self.anywhere[last].append(("\\" + s, e))
            e["_exclude"] = [norm(p).rstrip("\\") for raw in e.get("exclude", []) for p in expand_all(raw, profiles)]
            e["_exclude_contains"] = [s.lower() for s in e.get("exclude_contains", [])]
            req = e.get("require")
            e["_require"] = [req] if isinstance(req, str) else list(req or [])

    @staticmethod
    def _anywhere_ok(e, npath, scan_path, active, explained) -> bool:
        if active.get(e["id"]):
            return False                      # уже внутри такой же папки (node_modules в node_modules)
        if explained and e.get("only_unexplained"):
            return False                      # общее правило не перебивает конкретную запись выше по пути
        if any(is_under(npath, x) for x in e["_exclude"]):
            return False
        if any(s in npath for s in e["_exclude_contains"]):
            return False
        if e["_require"] and not any(os.path.exists(os.path.join(scan_path, r)) for r in e["_require"]):
            return False
        return True

    def match_dir(self, npath: str, nc: int, lname: str, scan_path: str, active: Counter,
                  explained: bool = False):
        e = self.exact.get(npath)
        if e is not None:
            return e
        pats = self.patterns.get(nc)
        if pats:
            for prefix, pat, e in pats:
                if npath.startswith(prefix) and fnmatch.fnmatchcase(npath, pat):
                    return e
        cands = self.anywhere.get(lname)
        if cands:
            for suffix, e in cands:
                if npath.endswith(suffix) and self._anywhere_ok(e, npath, scan_path, active, explained):
                    return e
        for rx, head, e in self.anywhere_wild:
            if rx.match(lname) and (not head or npath[:-len(lname) - 1].endswith(head)) \
                    and self._anywhere_ok(e, npath, scan_path, active, explained):
                return e
        return None


# ───────────────────────────── сканер ─────────────────────────────

class Frame:
    __slots__ = ("it", "path", "npath", "depth", "entry", "explained", "files", "fcov",
                 "dsize", "dcov", "nfiles", "children")


class Scanner:
    def __init__(self, kb: KnowledgeBase, root: str, unknown_min: int, progress: bool = True):
        self.kb = kb
        self.root = root
        self.unknown_min = unknown_min
        self.progress = progress
        self.items = []
        self.inaccessible = []
        self.n_inacc = 0
        self.n_dirs = 0
        self.n_files = 0
        self.n_links = 0
        self.cloud_bytes = 0
        self.total = 0
        self.active = Counter()
        self.explained_depth = 0
        self._last = 0.0
        self._entries = 0

    # -- открыть папку
    def _open(self, path: str, ext: str, depth: int):
        npath = os.path.normcase(path)
        nc = ncomp(npath)
        lname = npath.rstrip("\\").rsplit("\\", 1)[-1]
        entry = (self.kb.match_dir(npath, nc, lname, ext, self.active, self.explained_depth > 0)
                 if depth > 0 else None)
        try:
            it = os.scandir(ext)
        except OSError:
            self.n_inacc += 1
            if len(self.inaccessible) < 5000:
                self.inaccessible.append(path)
            if entry is not None and not entry.get("container"):
                self.items.append({"kind": "kb", "entry": entry["id"], "path": path, "size": 0,
                                   "total": 0, "nfiles": 0, "top": [], "inaccessible": True})
            return None
        f = Frame()
        f.it, f.path, f.npath, f.depth, f.entry = it, path, npath, depth, entry
        f.files = f.fcov = f.dsize = f.dcov = f.nfiles = 0
        f.children = []
        f.explained = False
        if entry is not None:
            self.active[entry["id"]] += 1
            if not entry.get("container"):
                f.explained = True
                self.explained_depth += 1
        self.n_dirs += 1
        return f

    # -- закрыть папку и передать итоги родителю
    def _close(self, f: Frame, parent):
        try:
            f.it.close()
        except Exception:
            pass
        size = f.files + f.dsize
        covered = f.fcov + f.dcov
        e = f.entry
        if e is not None:
            self.active[e["id"]] -= 1
            if f.explained:
                self.explained_depth -= 1
            if e.get("container"):
                residual = max(0, size - covered)
                if residual >= MIN_ITEM:
                    top = [(n, u) for n, s, u in sorted(f.children, key=lambda c: -c[2])[:8] if u > 0]
                    self.items.append({"kind": "container", "entry": e["id"], "path": f.path,
                                       "size": residual, "total": size, "nfiles": f.nfiles, "top": top})
            else:
                if size >= MIN_ITEM:
                    top = [(n, s) for n, s, u in sorted(f.children, key=lambda c: -c[1])[:8]]
                    self.items.append({"kind": "kb", "entry": e["id"], "path": f.path, "size": size,
                                       "total": size, "nfiles": f.nfiles, "top": top})
            covered = size
        elif (f.depth > 0 and self.explained_depth == 0 and size - covered >= self.unknown_min
              and parent is not None
              and (parent.depth == 0 or (parent.entry is not None and parent.entry.get("container")))):
            # «неизвестное» показываем на уровне программы (первая подпапка общей папки или корня диска),
            # а не дробим на глубокие подпапки — их видно в списке «крупнейшее внутри»
            top = [(n, u) for n, s, u in sorted(f.children, key=lambda c: -c[2])[:8] if u > 0]
            self.items.append({"kind": "unknown", "entry": None, "path": f.path, "size": size - covered,
                               "total": size, "nfiles": f.nfiles, "top": top})
            covered = size
        if parent is not None:
            parent.dsize += size
            parent.dcov += covered
            parent.nfiles += f.nfiles
            if size >= RETAIN_CHILD:
                name = f.path.rstrip("\\").rsplit("\\", 1)[-1]
                parent.children.append((name, size, size - covered))
        else:
            self.total = size

    def _tick(self, path: str):
        now = time.monotonic()
        if now - self._last < 0.5:
            return
        self._last = now
        p = path if len(path) <= 70 else "…" + path[-69:]
        line = f"\r  папок: {self.n_dirs:,}  файлов: {self.n_files:,}  → {p}".replace(",", " ")
        sys.stderr.write(line[:130].ljust(130))
        sys.stderr.flush()

    def run(self):
        root_f = self._open(self.root, to_ext(self.root), 0)
        if root_f is None:
            raise SystemExit(f"Нет доступа к {self.root}")
        stack = [root_f]
        kb_files = self.kb.files
        file_dirs = self.kb.file_dirs
        while stack:
            f = stack[-1]
            try:
                de = next(f.it, None)
            except OSError:
                de = None
            if de is None:
                stack.pop()
                self._close(f, stack[-1] if stack else None)
                continue
            self._entries += 1
            if self.progress and self._entries % 4000 == 0:
                self._tick(f.path)
            try:
                if de.is_dir(follow_symlinks=False):
                    if is_junction(de):
                        self.n_links += 1
                        continue
                    cf = self._open(from_ext(de.path), de.path, f.depth + 1)
                    if cf is not None:
                        stack.append(cf)
                    continue
                if de.is_symlink():
                    self.n_links += 1
                    continue
                st = de.stat(follow_symlinks=False)
            except OSError:
                continue
            size = st.st_size
            attrs = getattr(st, "st_file_attributes", 0)
            if attrs & FA_CLOUD:
                self.cloud_bytes += size
                size = 0
            elif attrs & (FA_SPARSE | FA_COMPRESSED) and size >= 64 * MB:
                alloc = allocated_size(de.path)
                if alloc is not None:
                    size = alloc
            f.files += size
            f.nfiles += 1
            self.n_files += 1
            if f.npath in file_dirs:
                e = kb_files.get(os.path.join(f.npath, de.name.lower()))
                if e is not None:
                    f.fcov += size
                    self.items.append({"kind": "kb", "entry": e["id"], "path": from_ext(de.path),
                                       "size": size, "total": size, "nfiles": 1, "top": [], "is_file": True})
        if self.progress:
            sys.stderr.write("\r" + " " * 130 + "\r")
            sys.stderr.flush()


# ───────────────────── догадки о неизвестных папках ─────────────────────

EXT_GROUPS = {
    "видео": ".mp4 .mkv .mov .avi .webm .flv .ts .m2ts .wmv .mts",
    "фото и изображения": ".jpg .jpeg .png .heic .raw .cr2 .cr3 .nef .arw .dng .psd .tif .tiff .webp .gif .bmp",
    "музыка и аудио": ".mp3 .flac .wav .m4a .ogg .aac .opus .wma",
    "архивы и образы дисков": ".zip .rar .7z .tar .gz .xz .iso .img .zst",
    "виртуальные диски (ВМ, WSL, Docker)": ".vhdx .vhd .vmdk .vdi .qcow2 .avhdx",
    "игровые ресурсы": ".pak .ucas .utoc .vpk .bundle .assets .arc .forge .rpf .bsa .ba2 .wad .bnk .pck .cpk .resources .sound .big .dat .bk2 .vfs .ress .gcf .bdt .rgssad .wem",
    "модели нейросетей": ".gguf .safetensors .ckpt .pt .pth .onnx .ggml .h5",
    "программные файлы": ".exe .dll .sys .so .pyd .node .jar .msix .appx",
    "установщики": ".msi .msp .cab .msu .esd .wim",
    "базы данных и журналы": ".db .sqlite .ldb .log .etl .edb .mdf .ndf .ost .pst",
    "документы": ".pdf .docx .doc .xlsx .xls .pptx .ppt .odt .txt .epub",
    "дампы памяти": ".dmp .hdmp .mdmp",
    "временные файлы": ".tmp .temp .part .crdownload",
    "код и библиотеки разработки": ".js .ts .py .pyc .java .class .cs .cpp .h .lib .pdb .obj .o .a .rlib",
    "резервные копии": ".bak .backup .old .bkf",
}
EXT_TO_GROUP = {ext: g for g, exts in EXT_GROUPS.items() for ext in exts.split()}

KEYWORD_HINTS = [
    ("steam", "что-то связанное со Steam"), ("epic", "Epic Games"), ("game", "игры"),
    ("minecraft", "Minecraft"), ("backup", "резервные копии"), ("cache", "кэш (обычно можно чистить средствами программы)"),
    ("temp", "временные файлы"), ("log", "журналы"), ("dump", "дампы"), ("models", "модели (3D-модели игр или нейросети)"),
    ("ollama", "Ollama — локальные нейросети"), ("unity", "Unity"), ("unreal", "Unreal Engine"),
    ("docker", "Docker"), ("android", "Android-разработка"), ("nvidia", "NVIDIA"), ("amd", "AMD"),
    ("adobe", "Adobe"), ("autodesk", "Autodesk"), ("jetbrains", "JetBrains IDE"), ("yandex", "Яндекс"),
    ("google", "Google"), ("microsoft", "Microsoft"), ("razer", "Razer"), ("logitech", "Logitech"),
    ("battle.net", "Battle.net"), ("blizzard", "Blizzard"), ("riot", "Riot Games"), ("ubisoft", "Ubisoft"),
    ("rockstar", "Rockstar Games"), ("wargaming", "Wargaming (Мир танков и др.)"), ("lesta", "Леста Игры"),
    ("vk", "VK"), ("1c", "1С"), ("kaspersky", "Kaspersky"), ("davinci", "DaVinci Resolve"),
    ("blackmagic", "Blackmagic (DaVinci Resolve)"), ("obs", "OBS Studio"), ("shadowplay", "NVIDIA ShadowPlay"),
    ("claude", "Claude (Anthropic)"), ("anthropic", "Anthropic / Claude"), ("openai", "OpenAI"),
    ("cursor", "редактор Cursor"), ("python", "Python"), ("node", "Node.js"), ("java", "Java"),
    ("vm", "виртуальные машины"), ("wsl", "WSL / Linux"), ("photos", "фото"), ("video", "видео"),
]


def sample_dir(path: str, limit: int = 60000) -> dict:
    """Быстрый повторный обход неизвестной папки: типы файлов, крупные файлы, exe-шники."""
    ext_sizes = Counter()
    biggest = []
    exes = []
    stack = [(path, 0)]
    seen = 0
    while stack and seen < limit:
        p, d = stack.pop()
        try:
            with os.scandir(to_ext(p)) as it:
                for de in it:
                    seen += 1
                    try:
                        if de.is_dir(follow_symlinks=False):
                            if is_junction(de):
                                continue
                            stack.append((from_ext(de.path), d + 1))
                            continue
                        if de.is_symlink():
                            continue
                        st = de.stat(follow_symlinks=False)
                    except OSError:
                        continue
                    if getattr(st, "st_file_attributes", 0) & FA_CLOUD:
                        continue
                    ext = os.path.splitext(de.name)[1].lower()
                    ext_sizes[ext or "(без расширения)"] += st.st_size
                    biggest.append((st.st_size, from_ext(de.path)))
                    if len(biggest) > 40:
                        biggest.sort(reverse=True)
                        del biggest[10:]
                    if ext == ".exe" and d <= 3:
                        exes.append((st.st_size, d, from_ext(de.path)))
        except OSError:
            continue
    biggest.sort(reverse=True)
    exes.sort(key=lambda x: (x[1], -x[0]))
    return {"ext": ext_sizes, "biggest": biggest[:5], "exes": exes[:6], "complete": not stack}


class Guesser:
    def __init__(self, profiles: list):
        self.programs = read_installed_programs()
        cur = profiles[0]
        self.anchors = []   # (норм. путь, тип)
        def add(var, kind):
            if cur.get(var):
                self.anchors.append((norm(cur[var]).rstrip("\\"), kind))
        add("PROGRAMFILES", "pf"); add("PROGRAMFILES(X86)", "pf"); add("PROGRAMW6432", "pf")
        if cur.get("LOCALAPPDATA"):
            self.anchors.append((norm(cur["LOCALAPPDATA"] + "\\Programs"), "localprog"))
            self.anchors.append((norm(cur["LOCALAPPDATA"] + "\\Packages"), "packages"))
        add("LOCALAPPDATA", "local"); add("APPDATA", "roaming")
        if cur.get("USERPROFILE"):
            self.anchors.append((norm(cur["USERPROFILE"] + "\\AppData\\LocalLow"), "locallow"))
        add("PROGRAMDATA", "programdata"); add("WINDIR", "windows"); add("USERPROFILE", "home")
        self.other_homes = [norm(p["USERPROFILE"]) for p in profiles[1:] if p.get("USERPROFILE")]
        self.sysdrive = norm(cur.get("SYSTEMDRIVE", "C:") + "\\")

    def _context(self, path: str):
        np_ = norm(path)
        for home in self.other_homes:
            if is_under(np_, home):
                return ("Профиль другого пользователя Windows (" + os.path.basename(home) + ")", None)
        for anchor, kind in sorted(self.anchors, key=lambda a: -len(a[0])):
            if is_under(np_, anchor) and np_ != anchor:
                rest = path[len(anchor) + 1:] if len(path) > len(anchor) else ""
                first = rest.split("\\")[0] if rest else os.path.basename(path)
                texts = {
                    "pf": f"Лежит в Program Files — так выглядит установленная программа «{first}».",
                    "localprog": f"Программа «{first}», установленная только для вашего пользователя.",
                    "packages": f"Данные приложения из Microsoft Store ({first}).",
                    "local": f"Локальные данные программы «{first}» (AppData\\Local): кэши, базы, иногда сама программа.",
                    "roaming": f"Настройки и данные программы «{first}» (AppData\\Roaming).",
                    "locallow": f"Данные программы «{first}» (AppData\\LocalLow) — часто игры на Unity.",
                    "programdata": f"Общие данные программы «{first}» (ProgramData).",
                    "windows": "Внутри папки Windows — системные файлы, вручную не трогать.",
                    "home": (f"Скрытая папка «{first}» в профиле — обычно данные или кэш инструментов разработчика."
                             if first.startswith(".") else f"Папка «{first}» в вашем профиле пользователя."),
                }
                return (texts[kind], first)
        parent = norm(os.path.dirname(path.rstrip("\\")) + "\\")
        if parent == self.sysdrive:
            return ("Папка в корне диска — сюда часто ставят игры и программы или складывают свои файлы.",
                    os.path.basename(path))
        return (None, os.path.basename(path.rstrip("\\")))

    def guess(self, item: dict) -> dict:
        path = item["path"]
        np_ = norm(path).rstrip("\\")
        evidence = []
        headline = None
        # 1. реестр установленных программ
        exact, inside, owner = [], [], []
        for loc, dn, pub in self.programs:
            if loc == np_:
                exact.append((dn, pub))
            elif is_under(loc, np_):
                inside.append((dn, pub))
            elif is_under(np_, loc):
                owner.append((dn, pub))
        def nm(dn, pub):
            return f"«{dn}»" + (f" ({pub})" if pub and pub.lower() not in dn.lower() else "")
        if exact:
            headline = "Программа " + nm(*exact[0])
            evidence.append("Папка установки программы " + ", ".join(nm(*x) for x in exact[:3]) + " (по данным реестра).")
        elif owner:
            headline = "Часть программы " + nm(*owner[0])
            evidence.append("Находится внутри папки установки " + nm(*owner[0]) + ".")
        if inside:
            names = list(dict.fromkeys(nm(*x) for x in inside))
            evidence.append("Внутри установлены: " + ", ".join(names[:5]) + (" и др." if len(names) > 5 else "") + ".")
            if not headline:
                headline = "Папка с программами: " + ", ".join(n for n in names[:3])
        # 2. расположение
        ctx, first = self._context(path)
        if ctx:
            evidence.append(ctx)
        # 3. содержимое
        smp = sample_dir(path)
        for size, d, exe in smp["exes"][:3]:
            info = exe_version_info(exe)
            prod = info.get("ProductName") or info.get("FileDescription")
            comp = info.get("CompanyName")
            if prod or comp:
                s = " / ".join(x for x in (prod, comp) if x)
                evidence.append(f"Внутри программа: {os.path.basename(exe)} — {s}.")
                if not headline and prod:
                    headline = f"Скорее всего, «{prod}»" + (f" ({comp})" if comp and comp.lower() not in prod.lower() else "")
                break
        total = sum(smp["ext"].values()) or 1
        groups = Counter()
        for ext, s in smp["ext"].items():
            groups[EXT_TO_GROUP.get(ext, "прочее")] += s
        parts = [f"{g} — {s * 100 // total}%" for g, s in groups.most_common(4) if s * 100 // total >= 5]
        top_ext = ", ".join(f"{e} {fmt_size(s)}" for e, s in smp["ext"].most_common(4))
        if parts:
            evidence.append("По содержимому: " + "; ".join(parts) + f" (типы: {top_ext}).")
        if smp["biggest"]:
            big = ", ".join(f"{os.path.basename(p)} ({fmt_size(s)})" for s, p in smp["biggest"][:3] if s >= 50 * MB)
            if big:
                evidence.append("Крупнейшие файлы: " + big + ".")
        # 4. ключевые слова
        low = path.lower()
        hints = [h for k, h in KEYWORD_HINTS if re.search(r"(^|[\\ ._\-])" + re.escape(k), low)]
        if hints:
            evidence.append("По названию похоже на: " + ", ".join(dict.fromkeys(hints[-3:])) + ".")
        if not headline:
            dominant = groups.most_common(1)[0][0] if groups else None
            if dominant and dominant != "прочее" and groups[dominant] * 2 > total:
                headline = f"Папка «{first or os.path.basename(path)}»: в основном {dominant}"
            elif hints:
                headline = f"Папка «{first or os.path.basename(path)}» — похоже на {hints[-1]}"
            else:
                headline = f"Данные «{first or os.path.basename(path)}»"
        return {"headline": headline, "evidence": evidence}


# ─────────────────────────── сборка отчёта ───────────────────────────

def disk_usage(root: str):
    try:
        u = shutil.disk_usage(root)
        return {"total": u.total, "used": u.used, "free": u.free}
    except OSError:
        return None


def build_report(scanner: Scanner, kb: KnowledgeBase, root: str, profiles: list, duration: float,
                 guess: bool = True) -> dict:
    items = scanner.items
    # исключительный размер: вычитаем вложенные элементы из ближайшего «обычного» предка
    by_path = {}
    for it in items:
        it["excl"] = it["size"]
        if it["kind"] == "kb" and not it.get("is_file"):
            by_path[norm(it["path"]).rstrip("\\")] = it
    for it in items:
        p = norm(it["path"]).rstrip("\\")
        while True:
            parent = os.path.dirname(p)
            if parent == p or not parent:
                break
            p = parent
            anc = by_path.get(p)
            if anc is not None and anc is not it:
                anc["excl"] = max(0, anc["excl"] - it["size"])
                break

    groups = {}
    order = []
    guesser = Guesser(profiles) if guess else None
    oid = 0
    open_map = {}
    for it in items:
        if it["kind"] == "unknown":
            key = "unknown:" + it["path"]
        else:
            key = it["kind"] + ":" + it["entry"]
        g = groups.get(key)
        if g is None:
            if it["kind"] == "unknown":
                g = {"key": key, "kind": "unknown", "level": "unknown", "title": os.path.basename(it["path"].rstrip("\\")) or it["path"],
                     "category": "Неизвестно", "what": "", "how": "", "members": []}
            else:
                e = kb.entries[it["entry"]]
                g = {"key": key, "kind": it["kind"], "level": e["level"], "id": e["id"],
                     "title": e["title"] + (" — прочее" if it["kind"] == "container" else ""),
                     "category": e.get("category", "Прочее"), "what": e.get("what", ""), "how": e.get("how", ""),
                     "members": []}
            groups[key] = g
            order.append(key)
        oid += 1
        open_map[oid] = (it["path"], bool(it.get("is_file")))
        g["members"].append({"oid": oid, "path": it["path"], "size": it["size"], "total": it["total"],
                             "excl": it["excl"], "nfiles": it["nfiles"], "top": it.get("top", []),
                             "inaccessible": bool(it.get("inaccessible")), "is_file": bool(it.get("is_file"))})

    out_groups = []
    for key in order:
        g = groups[key]
        ms = sorted(g["members"], key=lambda m: -m["size"])
        # в сумме группы не считаем дважды вложенные друг в друга совпадения
        # (проверяем предков по множеству — быстро даже для тысяч папок вроде __pycache__)
        paths = [norm(m["path"]).rstrip("\\") for m in ms]
        pset = set(paths)
        size = 0
        for m, p in zip(ms, paths):
            q, nested = p, False
            while True:
                parent = os.path.dirname(q)
                if parent == q or not parent:
                    break
                q = parent
                if q in pset:
                    nested = True
                    break
            if not nested:
                size += m["size"]
        g["members"] = ms
        g["size"] = size
        g["excl"] = sum(m["excl"] for m in ms)
        g["inaccessible"] = all(m["inaccessible"] for m in ms)
        if g["kind"] == "unknown" and guesser is not None and ms:
            gs = guesser.guess(ms[0])
            g["guess"] = gs["headline"]
            g["evidence"] = gs["evidence"]
        out_groups.append(g)
    out_groups.sort(key=lambda g: -g["size"])

    totals = {lv: 0 for lv in (*LEVELS, "unknown")}
    for g in out_groups:
        totals[g["level"]] += g["excl"]
    classified = sum(totals.values())
    # общая картина диска имеет смысл, только когда сканируется весь диск, а не папка
    is_drive_root = os.path.splitdrive(root)[1] in ("\\", "/")
    du = disk_usage(root) if is_drive_root else None
    unaccounted = max(0, du["used"] - scanner.total) if du else 0

    inacc = sorted(scanner.inaccessible, key=lambda p: (p.count("\\"), p.lower()))
    return {
        "root": root,
        "created": dt.datetime.now().strftime("%d.%m.%Y %H:%M"),
        "duration": round(duration, 1),
        "disk": du,
        "scanned": scanner.total,
        "cloud": scanner.cloud_bytes,
        "n_dirs": scanner.n_dirs,
        "n_files": scanner.n_files,
        "n_inacc": scanner.n_inacc,
        "inaccessible": inacc[:40],
        "is_admin": is_admin(),
        "totals": totals,
        "other": max(0, scanner.total - classified),
        "unaccounted": unaccounted,
        "unknown_min": scanner.unknown_min,
        "groups": out_groups,
        "_open_map": open_map,
    }


def is_admin() -> bool:
    if not IS_WIN:
        return False
    try:
        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


# ───────────────────────────── HTML ─────────────────────────────

HTML_TEMPLATE = r"""<!doctype html>
<html lang="ru">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>DiskExplain — что лежит на диске __ROOT__</title>
<style>
:root{
  --bg:#0f1115; --panel:#171a21; --panel2:#1d212a; --line:#2a2f3a; --text:#e6e8ee; --muted:#9aa3b2; --dim:#6b7383;
  --safe:#3ecf8e; --caution:#f2c14e; --danger:#ef5b5b; --unknown:#8b9cff; --other:#4b5263; --free:#2a2f3a;
  --accent:#6ea8fe;
}
*{box-sizing:border-box}
html,body{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
.wrap{max-width:1100px;margin:0 auto;padding:28px 20px 60px}
h1{font-size:26px;font-weight:650;margin:0 0 4px;letter-spacing:-.01em}
.meta{color:var(--muted);font-size:13px}
.hero{margin-top:22px;background:linear-gradient(135deg,#14251d,#171a21 55%);border:1px solid #23402f;border-radius:16px;padding:22px 24px}
.hero .lead{font-size:15px;color:var(--muted)}
.hero .big{font-size:40px;font-weight:700;color:var(--safe);line-height:1.15;margin:2px 0 6px;font-variant-numeric:tabular-nums}
.hero .sub{color:var(--text);opacity:.9}
.hero .note{color:var(--muted);font-size:13px;margin-top:8px}
.stats{display:grid;grid-template-columns:repeat(4,1fr);gap:10px;margin-top:16px}
.stat{background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:12px 14px;cursor:pointer;transition:border-color .15s}
.stat:hover{border-color:#3a4150}
.stat .l{font-size:13px;color:var(--muted)}
.stat .v{font-size:22px;font-weight:650;font-variant-numeric:tabular-nums}
.stat.safe .v{color:var(--safe)} .stat.caution .v{color:var(--caution)} .stat.danger .v{color:var(--danger)} .stat.unknown .v{color:var(--unknown)}
.diskbar{display:flex;height:14px;border-radius:7px;overflow:hidden;margin-top:18px;background:var(--free)}
.diskbar i{display:block;height:100%}
.legend{display:flex;flex-wrap:wrap;gap:6px 16px;margin-top:8px;font-size:12.5px;color:var(--muted)}
.legend span::before{content:"";display:inline-block;width:9px;height:9px;border-radius:2px;margin-right:6px;background:var(--c)}
section.block{margin-top:26px}
h2{font-size:17px;font-weight:620;margin:0 0 10px}
.start ol{margin:0;padding-left:22px}
.start li{margin:6px 0}
.start li b{font-variant-numeric:tabular-nums}
.start .how{color:var(--muted);font-size:13.5px;white-space:pre-line}
.controls{position:sticky;top:0;z-index:5;background:rgba(15,17,21,.94);backdrop-filter:blur(6px);padding:12px 0;border-bottom:1px solid var(--line);display:flex;flex-wrap:wrap;gap:8px;align-items:center}
.chip{border:1px solid var(--line);background:var(--panel);color:var(--text);border-radius:999px;padding:6px 12px;font:inherit;font-size:13.5px;cursor:pointer}
.chip[aria-pressed=true]{background:#263041;border-color:var(--accent)}
.chip .n{color:var(--muted);margin-left:4px;font-variant-numeric:tabular-nums}
input[type=search],select{background:var(--panel);border:1px solid var(--line);color:var(--text);border-radius:10px;padding:7px 10px;font:inherit;font-size:13.5px}
input[type=search]{flex:1;min-width:180px}
label.chk{font-size:13px;color:var(--muted);display:flex;gap:6px;align-items:center;cursor:pointer}
.count{font-size:13px;color:var(--muted);margin:10px 0 0}
.card{background:var(--panel);border:1px solid var(--line);border-left:4px solid var(--c);border-radius:12px;padding:14px 16px;margin-top:10px}
.card.safe{--c:var(--safe)} .card.caution{--c:var(--caution)} .card.danger{--c:var(--danger)} .card.unknown{--c:var(--unknown)}
.row1{display:flex;gap:10px;align-items:baseline;flex-wrap:wrap}
.badge{font-size:12px;font-weight:600;color:var(--c);border:1px solid color-mix(in srgb,var(--c) 45%,transparent);background:color-mix(in srgb,var(--c) 12%,transparent);padding:1px 8px;border-radius:999px;white-space:nowrap}
.title{font-weight:620;font-size:16px}
.cat{font-size:12px;color:var(--dim)}
.size{margin-left:auto;font-weight:650;font-size:17px;font-variant-numeric:tabular-nums;white-space:nowrap}
.bar{height:4px;background:var(--panel2);border-radius:2px;margin:8px 0 6px;overflow:hidden}
.bar i{display:block;height:100%;background:var(--c);opacity:.8}
.path{font:12.5px/1.4 Consolas,"Cascadia Mono",monospace;color:var(--muted);word-break:break-all}
.what{margin-top:8px}
.guess{margin-top:8px;font-weight:600;color:var(--unknown)}
.evidence{margin:4px 0 0;padding-left:18px;color:var(--muted);font-size:13.5px}
.howbox{margin-top:8px;background:var(--panel2);border-radius:8px;padding:8px 12px;font-size:13.5px;white-space:pre-line}
.howbox b{color:var(--muted);font-weight:600;display:block;font-size:12px;text-transform:uppercase;letter-spacing:.04em;margin-bottom:2px}
.extra{margin-top:8px;font-size:13px;color:var(--muted)}
details.sub{margin-top:8px;font-size:13px}
details.sub summary{cursor:pointer;color:var(--accent)}
.members{margin:6px 0 0;padding:0;list-style:none}
.members li{display:flex;gap:8px;align-items:center;padding:4px 0;border-top:1px solid var(--line)}
.members li .p{flex:1;font:12.5px Consolas,monospace;color:var(--muted);word-break:break-all}
.members li .s{font-variant-numeric:tabular-nums;white-space:nowrap}
.top{display:flex;flex-wrap:wrap;gap:4px 14px;margin-top:4px}
.top span{font-size:12.5px;color:var(--muted)}
.top span b{color:var(--text);font-weight:500}
.actions{display:flex;gap:8px;margin-top:10px;flex-wrap:wrap}
button.btn{background:#222837;border:1px solid #333b4d;color:var(--text);border-radius:8px;padding:5px 11px;font:inherit;font-size:13px;cursor:pointer}
button.btn:hover{background:#2a3244;border-color:var(--accent)}
button.btn.small{padding:2px 8px;font-size:12px}
.warn{color:var(--caution)}
footer{margin-top:36px;color:var(--muted);font-size:13px;border-top:1px solid var(--line);padding-top:16px}
footer ul{padding-left:18px}
footer code,.mono{font-family:Consolas,monospace;font-size:12.5px}
#toast{position:fixed;left:50%;bottom:24px;transform:translateX(-50%) translateY(20px);background:#263041;border:1px solid var(--accent);color:var(--text);padding:10px 16px;border-radius:10px;opacity:0;transition:.2s;pointer-events:none;max-width:90vw;font-size:14px}
#toast.on{opacity:1;transform:translateX(-50%)}
.empty{color:var(--muted);padding:30px;text-align:center}
@media (max-width:760px){.stats{grid-template-columns:repeat(2,1fr)}.hero .big{font-size:30px}}
</style>
</head>
<body>
<div class="wrap" id="app"></div>
<div id="toast"></div>
<script type="application/json" id="data">__DATA__</script>
<script>
const D = JSON.parse(document.getElementById('data').textContent);
const TOKEN = "__TOKEN__";
const GB = 1024**3, MB = 1024**2;
const LV = {
  safe:{label:'🟢 Можно удалять', short:'Можно удалять'},
  caution:{label:'🟡 С последствиями', short:'С последствиями'},
  danger:{label:'🔴 Нельзя удалять', short:'Нельзя удалять'},
  unknown:{label:'❔ Неизвестно', short:'Неизвестно'}
};
function fmt(b){
  if(b>=GB){const v=b/GB;return (v>=100?v.toFixed(0):v.toFixed(1)).replace('.',',')+' ГБ'}
  if(b>=MB) return Math.round(b/MB)+' МБ';
  if(b>=1024) return Math.round(b/1024)+' КБ';
  return b+' Б';
}
function esc(s){return String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]))}
function num(n){return n.toLocaleString('ru-RU')}
function toast(t){const el=document.getElementById('toast');el.textContent=t;el.classList.add('on');clearTimeout(toast._t);toast._t=setTimeout(()=>el.classList.remove('on'),3500)}
async function copyText(t){
  try{await navigator.clipboard.writeText(t);return true}catch(e){}
  const ta=document.createElement('textarea');ta.value=t;document.body.appendChild(ta);ta.select();
  let ok=false;try{ok=document.execCommand('copy')}catch(e){} ta.remove();return ok;
}
async function openPath(oid,path){
  if(location.protocol.startsWith('http') && TOKEN){
    try{const r=await fetch('/open?oid='+oid,{headers:{'X-Token':TOKEN}});
      if(r.ok){toast('Открываю в Проводнике…');return}}catch(e){}
  }
  await copyText(path);
  toast('Путь скопирован. Нажмите Win+R, вставьте (Ctrl+V) и Enter — откроется Проводник.');
}

const state={levels:new Set(['safe','caution','danger','unknown']),q:'',cat:'',small:false,sort:'size'};
const cats=[...new Set(D.groups.map(g=>g.category))].sort((a,b)=>a.localeCompare(b,'ru'));
const SMALL=100*MB;

function header(){
  const d=D.disk, t=D.totals;
  const safeAll=t.safe;
  let bar='', legend='';
  if(d){
    const segs=[['safe',t.safe,'Можно удалять'],['caution',t.caution,'С последствиями'],['danger',t.danger,'Системное'],
      ['unknown',t.unknown,'Неизвестно'],['other',D.other+D.unaccounted,'Прочее и неучтённое']];
    for(const [k,v,l] of segs){const w=v/d.total*100; if(w>0) bar+=`<i style="width:${w}%;background:var(--${k})" title="${l}: ${fmt(v)}"></i>`;
      legend+=`<span style="--c:var(--${k})">${l} — ${fmt(v)}</span>`}
    legend+=`<span style="--c:var(--free)">Свободно — ${fmt(d.free)} из ${fmt(d.total)}</span>`;
  }
  return `
  <h1>Что лежит на диске ${esc(D.root)}</h1>
  <div class="meta">Отчёт от ${esc(D.created)} · сканирование ${String(D.duration).replace('.',',')} с · ${num(D.n_dirs)} папок, ${num(D.n_files)} файлов · программа ничего не удаляет</div>
  <div class="hero">
    <div class="lead">Можно безопасно освободить</div>
    <div class="big">~${fmt(safeAll)}</div>
    <div class="sub">Ещё <b>~${fmt(t.caution)}</b> — можно, но с последствиями (читайте пояснения в 🟡). ${t.unknown?`Не распознано: <b>${fmt(t.unknown)}</b> в крупных папках.`:''}</div>
    ${d?`<div class="note">Занято ${fmt(d.used)} из ${fmt(d.total)}, свободно <b>${fmt(d.free)}</b>. Просканировано ${fmt(D.scanned)}${D.unaccounted>GB?`; ещё ~${fmt(D.unaccounted)} занято тем, что прочитать не удалось (точки восстановления, защищённые папки)`:''}${D.cloud>GB?`; ${fmt(D.cloud)} в OneDrive и других облаках хранятся только в облаке и места не занимают`:''}.</div>`:''}
    <div class="diskbar">${bar}</div>
    <div class="legend">${legend}</div>
  </div>
  <div class="stats">
    ${['safe','caution','danger','unknown'].map(k=>`<div class="stat ${k}" data-only="${k}"><div class="l">${LV[k].label}</div><div class="v">${fmt(t[k])}</div></div>`).join('')}
  </div>`;
}

function startBlock(){
  const top=D.groups.filter(g=>g.level==='safe'&&!g.inaccessible).sort((a,b)=>b.excl-a.excl).slice(0,6).filter(g=>g.excl>=50*MB);
  if(!top.length) return '';
  return `<section class="block start"><h2>С чего начать</h2><ol>${top.map(g=>`<li><b>${fmt(g.excl)}</b> — ${esc(g.title)}<div class="how">${esc(g.how)}</div></li>`).join('')}</ol>
  <div class="extra">Совет: многое из списка чистится одним действием — Параметры → Система → Память → Временные файлы.</div></section>`;
}

function controls(){
  const cnt=k=>D.groups.filter(g=>g.level===k).length;
  return `<div class="controls">
    <button class="chip" data-lv="all" aria-pressed="false">Все</button>
    ${['safe','caution','danger','unknown'].map(k=>`<button class="chip" data-lv="${k}" aria-pressed="${state.levels.has(k)}">${LV[k].label}<span class="n">${cnt(k)}</span></button>`).join('')}
    <select id="cat"><option value="">Все категории</option>${cats.map(c=>`<option>${esc(c)}</option>`).join('')}</select>
    <select id="sort"><option value="size">По размеру</option><option value="excl">По «чистому» размеру</option><option value="name">По названию</option></select>
    <input type="search" id="q" placeholder="Поиск: Chrome, Steam, node_modules, путь…">
    <label class="chk"><input type="checkbox" id="small"> мелкие (&lt;100 МБ)</label>
  </div><div class="count" id="count"></div><div id="list"></div>`;
}

function card(g,maxSize){
  const m0=g.members[0];
  const many=g.members.length>1;
  const pct=Math.max(0.5,g.size/maxSize*100);
  let sizeNote='';
  if(g.kind==='container') sizeNote=`<div class="extra">Это остаток: всего в ${many?'этих папках':'папке'} ${fmt(g.members.reduce((s,m)=>s+m.total,0))}, крупное внутри разобрано отдельными строками.</div>`;
  else if(g.kind==='unknown' && m0.total>m0.size+MB) sizeNote=`<div class="extra">Всего в папке ${fmt(m0.total)}, из них не распознано ${fmt(m0.size)} (остальное описано отдельными строками).</div>`;
  else if(g.excl+100*MB<g.size) sizeNote=`<div class="extra">Из них ${fmt(g.size-g.excl)} описаны отдельными строками ниже/выше (например, кэш внутри).</div>`;
  const inacc=g.inaccessible?`<div class="extra warn">Нет доступа на чтение — размер не определён. Запустите программу от имени администратора, чтобы увидеть больше.</div>`:'';
  let body='';
  if(g.kind==='unknown'){
    body=`<div class="guess">Догадка: ${esc(g.guess||'')}</div>
      <ul class="evidence">${(g.evidence||[]).map(e=>`<li>${esc(e)}</li>`).join('')}</ul>
      <div class="howbox"><b>Что делать</b>Этой папки нет в базе знаний — не удаляйте вслепую. Если это программа или игра — удаляйте через Параметры → Приложения → Установленные приложения или через её лаунчер. Если это ваши файлы — решайте сами. Можно дописать папку в knowledge_base.json.</div>`;
  } else {
    body=`<div class="what">${esc(g.what)}</div>${g.how?`<div class="howbox"><b>Как правильно чистить</b>${esc(g.how)}</div>`:''}`;
  }
  const top=(!many && m0.top && m0.top.length)?`<div class="extra">${g.kind==='kb'?'Крупнейшее внутри':'Крупнейшее нераспознанное внутри'}:<div class="top">${m0.top.slice(0,6).map(([n,s])=>`<span>${esc(n)} <b>${fmt(s)}</b></span>`).join('')}</div></div>`:'';
  const members=many?`<details class="sub"${g.members.length<=4?' open':''}><summary>${g.members.length} ${plural(g.members.length,'папка','папки','папок')}</summary><ul class="members">${
     g.members.slice(0,60).map(m=>`<li><span class="p">${esc(m.path)}</span><span class="s">${m.inaccessible?'нет доступа':fmt(m.size)}</span><button class="btn small" data-open="${m.oid}" data-path="${esc(m.path)}">Открыть</button></li>`).join('')
     }${g.members.length>60?`<li><span class="p">…и ещё ${g.members.length-60}</span></li>`:''}</ul></details>`:'';
  return `<div class="card ${g.level}">
    <div class="row1"><span class="badge">${LV[g.level].label}</span><span class="title">${esc(g.title)}</span><span class="cat">${esc(g.category)}</span><span class="size">${g.inaccessible?'?':fmt(g.size)}</span></div>
    <div class="bar"><i style="width:${pct}%"></i></div>
    <div class="path">${esc(m0.path)}${many?` <span style="color:var(--dim)">+ ещё ${g.members.length-1}</span>`:''}</div>
    ${body}${sizeNote}${inacc}${top}${members}
    <div class="actions">${!many?`<button class="btn" data-open="${m0.oid}" data-path="${esc(m0.path)}">📂 Открыть в Проводнике</button>`:''}<button class="btn" data-copy="${esc(many?g.members.map(m=>m.path).join('\n'):m0.path)}">Копировать путь</button></div>
  </div>`;
}
function plural(n,a,b,c){const m10=n%10,m100=n%100;if(m10===1&&m100!==11)return a;if(m10>=2&&m10<=4&&(m100<10||m100>=20))return b;return c}

function renderList(){
  const q=state.q.trim().toLowerCase();
  let gs=D.groups.filter(g=>state.levels.has(g.level)
    && (!state.cat||g.category===state.cat)
    && (state.small||g.size>=SMALL||g.inaccessible&&g.level!=='danger')
    && (!q||(g.title+' '+g.what+' '+(g.guess||'')+' '+g.members.map(m=>m.path).join(' ')).toLowerCase().includes(q)));
  if(state.sort==='name') gs.sort((a,b)=>a.title.localeCompare(b.title,'ru'));
  else if(state.sort==='excl') gs.sort((a,b)=>b.excl-a.excl);
  const max=Math.max(1,...D.groups.map(g=>g.size));
  document.getElementById('count').textContent=`Показано ${gs.length} из ${D.groups.length}`+(state.small?'':' (мелкие скрыты)');
  document.getElementById('list').innerHTML=gs.length?gs.map(g=>card(g,max)).join(''):'<div class="empty">Ничего не найдено</div>';
}

function footer(){
  return `<footer>
  <b>Как читать отчёт</b>
  <ul>
   <li>🟢 — можно удалять без вреда (кэши, временные файлы). Всё равно лучше чистить способом из подсказки, а не вручную.</li>
   <li>🟡 — можно, но с последствиями: потеряете откат, придётся перекачивать, это ваши файлы и т.п.</li>
   <li>🔴 — нельзя удалять вручную: сломается Windows или программы.</li>
   <li>❔ — папки больше ${fmt(D.unknown_min)}, которых нет в базе знаний; рядом — догадка, что это.</li>
   <li>Размер папок — логический (как в «Свойствах»). Для WinSxS он завышен из-за жёстких ссылок. Файлы OneDrive «только в облаке» не считаются.</li>
   <li>Сумма «можно освободить» не учитывает вложенность дважды, но это оценка: часть файлов может быть занята запущенными программами.</li>
  </ul>
  ${D.n_inacc?`<p>Не удалось прочитать папок: <b>${num(D.n_inacc)}</b>${D.is_admin?'':' — запустите от имени администратора, чтобы увидеть больше'}. Например:</p><div class="mono">${D.inaccessible.slice(0,12).map(esc).join('<br>')}</div>`:''}
  <p>DiskExplain · база знаний: knowledge_base.json рядом с программой — её можно дополнять.</p>
  </footer>`;
}

const app=document.getElementById('app');
app.innerHTML=header()+startBlock()+controls()+footer();
document.getElementById('q').addEventListener('input',e=>{state.q=e.target.value;renderList()});
document.getElementById('cat').addEventListener('change',e=>{state.cat=e.target.value;renderList()});
document.getElementById('sort').addEventListener('change',e=>{state.sort=e.target.value;renderList()});
document.getElementById('small').addEventListener('change',e=>{state.small=e.target.checked;renderList()});
function syncChips(){document.querySelectorAll('.chip[data-lv]').forEach(b=>{const k=b.dataset.lv;b.setAttribute('aria-pressed',k==='all'?String(state.levels.size===4):String(state.levels.has(k)&&state.levels.size<4))})}
document.querySelectorAll('.chip[data-lv]').forEach(b=>b.addEventListener('click',()=>{
  const k=b.dataset.lv;
  if(k==='all'||(state.levels.size===1&&state.levels.has(k))) state.levels=new Set(['safe','caution','danger','unknown']);
  else state.levels=new Set([k]);
  syncChips();renderList();
}));
document.querySelectorAll('.stat[data-only]').forEach(s=>s.addEventListener('click',()=>{
  state.levels=new Set([s.dataset.only]);syncChips();renderList();
  document.querySelector('.controls').scrollIntoView({behavior:'smooth'});
}));
document.addEventListener('click',e=>{
  const o=e.target.closest('[data-open]'); if(o){openPath(o.dataset.open,o.dataset.path);return}
  const c=e.target.closest('[data-copy]'); if(c){copyText(c.dataset.copy).then(()=>toast('Путь скопирован'))}
});
syncChips();renderList();
</script>
</body>
</html>
"""


def render_html(report: dict, token: str = "") -> str:
    data = {k: v for k, v in report.items() if not k.startswith("_")}
    js = json.dumps(data, ensure_ascii=False).replace("</", "<\\/")
    # данные подставляем последними: иначе путь или имя файла с текстом «__TOKEN__» испортил бы отчёт
    return (HTML_TEMPLATE.replace("__TOKEN__", token)
            .replace("__ROOT__", html.escape(report["root"]))
            .replace("__DATA__", js))


# ───────────────────────── локальный сервер ─────────────────────────

def serve(report: dict, open_browser: bool):
    token = secrets.token_urlsafe(24)
    open_map = report["_open_map"]
    page = render_html(report, token).encode("utf-8")

    class Handler(http.server.BaseHTTPRequestHandler):
        def _send(self, code, body=b"", ctype="text/plain; charset=utf-8"):
            self.send_response(code)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            host = self.headers.get("Host", "")
            if host != f"127.0.0.1:{self.server.server_address[1]}":
                return self._send(403, b"forbidden")
            u = urlparse(self.path)
            if u.path in ("/", "/index.html"):
                return self._send(200, page, "text/html; charset=utf-8")
            if u.path == "/open":
                if self.headers.get("X-Token") != token:
                    return self._send(403, b"forbidden")
                try:
                    oid = int(parse_qs(u.query).get("oid", ["0"])[0])
                except ValueError:
                    return self._send(400, b"bad id")
                target = open_map.get(oid)
                if not target:
                    return self._send(404, b"unknown id")
                path, is_file = target
                try:
                    if is_file or not os.path.isdir(path):
                        subprocess.Popen(f'explorer.exe /select,"{path}"')
                    else:
                        os.startfile(path)
                except OSError as ex:
                    return self._send(500, str(ex).encode("utf-8"))
                return self._send(200, b"ok")
            return self._send(404, b"not found")

        def log_message(self, *args):
            pass

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    url = f"http://127.0.0.1:{srv.server_address[1]}/"
    print(f"\nОтчёт открыт в браузере: {url}")
    print("Кнопки «Открыть в Проводнике» работают, пока это окно открыто.")
    print("Закройте окно (или нажмите Ctrl+C), когда закончите.\n", flush=True)
    if open_browser:
        webbrowser.open(url)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        srv.server_close()


# ───────────────────────────── main ─────────────────────────────

def normalize_root(arg: str) -> str:
    a = (arg or "").strip().strip('"').strip()
    if not a:
        a = (os.environ.get("SYSTEMDRIVE", "C:") + "\\") if IS_WIN else "/"
    if re.fullmatch(r"[A-Za-z]:", a):
        a += "\\"
    a = os.path.abspath(a)
    if re.fullmatch(r"[A-Za-z]:", a):
        a += "\\"
    return a


def main(argv=None):
    ap = argparse.ArgumentParser(
        prog="diskexplain",
        description="Анализатор диска, который объясняет, что лежит в папках. Ничего не удаляет.")
    ap.add_argument("root", nargs="?", default="", help="что сканировать (по умолчанию C:\\)")
    ap.add_argument("--kb", default=os.path.join(APP_DIR, "knowledge_base.json"), help="путь к базе знаний")
    ap.add_argument("--out", help="куда сохранить HTML-отчёт (по умолчанию папка reports рядом с программой)")
    ap.add_argument("--json", dest="json_out", help="дополнительно сохранить сырые данные в JSON")
    ap.add_argument("--unknown-min-gb", type=float, default=1.0, help="порог для «❔ неизвестно», ГБ (по умолчанию 1)")
    ap.add_argument("--no-open", action="store_true", help="не открывать отчёт в браузере")
    ap.add_argument("--no-server", action="store_true",
                    help="не запускать локальный сервер (кнопка «Открыть в Проводнике» будет копировать путь)")
    ap.add_argument("--no-guess", action="store_true", help="не угадывать владельцев неизвестных папок (быстрее)")
    ap.add_argument("-q", "--quiet", action="store_true", help="без индикатора прогресса")
    ap.add_argument("--check-kb", action="store_true", help="только проверить базу знаний на ошибки и выйти")
    ap.add_argument("--version", action="version", version=f"DiskExplain {__version__}")
    args = ap.parse_args(argv)

    if args.check_kb:
        try:
            kb = KnowledgeBase(args.kb, build_profiles())
        except (OSError, ValueError, KeyError, TypeError) as ex:
            print(f"Ошибка в базе знаний {args.kb}: {ex}", file=sys.stderr)
            return 1
        levels = Counter(e["level"] for e in kb.entries.values())
        print(f"База знаний в порядке. Записей: {len(kb.entries)} "
              f"(🟢 {levels['safe']}, 🟡 {levels['caution']}, 🔴 {levels['danger']}).")
        return 0

    root = normalize_root(args.root)
    if not os.path.isdir(root):
        print(f"Папка или диск не найдены: {root}", file=sys.stderr)
        return 2
    profiles = build_profiles()
    try:
        kb = KnowledgeBase(args.kb, profiles)
    except (OSError, ValueError, KeyError, TypeError) as ex:
        print(f"Не удалось загрузить базу знаний {args.kb}: {ex}", file=sys.stderr)
        return 2

    print(f"DiskExplain — сканирую {root}  (записей в базе знаний: {len(kb.entries)})")
    print("Программа ничего не удаляет, только читает размеры.")
    if IS_WIN and not is_admin():
        print("Подсказка: от имени администратора будет видно больше системных папок.")
    t0 = time.monotonic()
    sc = Scanner(kb, root, int(args.unknown_min_gb * GB), progress=not args.quiet)
    try:
        sc.run()
    except KeyboardInterrupt:
        print("\nПрервано.", file=sys.stderr)
        return 130
    dur = time.monotonic() - t0
    nd, nf = f"{sc.n_dirs:,}".replace(",", " "), f"{sc.n_files:,}".replace(",", " ")
    print(f"Готово за {dur:.0f} с: {nd} папок, {nf} файлов, {fmt_size(sc.total)}.")
    if not args.no_guess:
        print("Разбираю неизвестные папки…")
    report = build_report(sc, kb, root, profiles, dur, guess=not args.no_guess)

    t = report["totals"]
    print(f"\n  🟢 Можно безопасно освободить: ~{fmt_size(t['safe'])}")
    print(f"  🟡 С последствиями:            ~{fmt_size(t['caution'])}")
    print(f"  🔴 Системное, не трогать:       {fmt_size(t['danger'])}")
    print(f"  ❔ Неизвестно:                  {fmt_size(t['unknown'])}")

    page = render_html(report)
    if args.out:
        out = os.path.abspath(args.out)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        with open(out, "w", encoding="utf-8") as f:
            f.write(page)
    else:
        drive = re.sub(r"[^A-Za-z0-9]", "", root)[:10] or "root"
        name = f"diskexplain_{drive}_{dt.datetime.now():%Y-%m-%d_%H%M%S}.html"
        # если рядом с программой писать нельзя (например, она лежит в Program Files) — сохраняем во временную папку
        for folder in (os.path.join(APP_DIR, "reports"), os.path.join(os.environ.get("TEMP", APP_DIR), "DiskExplain")):
            out = os.path.join(folder, name)
            try:
                os.makedirs(folder, exist_ok=True)
                with open(out, "w", encoding="utf-8") as f:
                    f.write(page)
                break
            except OSError:
                continue
        else:
            print("Не удалось сохранить отчёт ни рядом с программой, ни во временной папке.", file=sys.stderr)
            return 1
    print(f"\nОтчёт сохранён: {out}")
    if args.json_out:
        data = {k: v for k, v in report.items() if not k.startswith("_")}
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=1)
        print(f"Данные JSON: {args.json_out}")

    if args.no_server:
        if not args.no_open:
            webbrowser.open(pathlib.Path(out).as_uri())
        return 0
    serve(report, open_browser=not args.no_open)
    return 0


if __name__ == "__main__":
    sys.exit(main())
