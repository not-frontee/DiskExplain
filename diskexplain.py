#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""
DiskExplain — a Windows disk analyzer that explains what your folders are.

It scans a drive, matches folders against a knowledge base (knowledge_base.json)
and builds an HTML report: what each folder is, whether it is safe to delete it
and the right way to clean it up. Interface languages live in the lang/ folder.

DiskExplain NEVER deletes anything. It only reads sizes and explains.

Usage:  python diskexplain.py C:\\
Help:   python diskexplain.py --help
Python 3.8+, standard library only, Windows 10/11. MIT License.
"""
from __future__ import annotations

__version__ = "1.1.2"

import argparse
import ctypes
import datetime as dt
import fnmatch
import http.server
import json
import locale
import os
import pathlib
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
LANG_DIR = os.path.join(APP_DIR, "lang")
FALLBACK_LANG = "en"            # used when the Windows language has no translation

# Windows file attributes
FA_SPARSE = 0x200
FA_COMPRESSED = 0x800
FA_OFFLINE = 0x1000
FA_RECALL_ON_OPEN = 0x40000
FA_RECALL_ON_DATA_ACCESS = 0x400000
FA_CLOUD = FA_OFFLINE | FA_RECALL_ON_OPEN | FA_RECALL_ON_DATA_ACCESS
IO_REPARSE_TAG_MOUNT_POINT = 0xA0000003

LEVELS = ("safe", "caution", "danger")
RETAIN_CHILD = 1 * MB           # smaller subfolders are not remembered for "largest inside"
MIN_ITEM = 1 * MB               # matched folders smaller than this are left out of the report


for _s in (sys.stdout, sys.stderr):
    try:
        _s.reconfigure(errors="replace")
    except Exception:
        pass


# ───────────────────────────── languages ─────────────────────────────

class Texts:
    """All interface strings of one language (one lang/*.json file)."""

    def __init__(self, data: dict):
        self.data = data
        self.code = data["code"]
        self.units = data["units"]
        self.decimal = data["decimal"]

    def __call__(self, section: str, key: str, **kw) -> str:
        s = self.data[section][key]
        return s.format(**kw) if kw else s

    def size(self, n: float) -> str:
        return fmt_size(n, self.units, self.decimal)

    def hint(self, hint_id: str) -> str:
        return self.data["hints"].get(hint_id, hint_id)

    def for_report(self) -> dict:
        """The part of the language file the HTML report needs."""
        keep = ("code", "name", "locale", "decimal", "units", "levels", "categories", "report")
        return {k: self.data[k] for k in keep}


def load_languages(lang_dir: str = LANG_DIR) -> dict:
    """{code: Texts} for every lang/*.json file."""
    langs = {}
    try:
        names = sorted(os.listdir(lang_dir))
    except OSError:
        names = []
    for name in names:
        if name.endswith(".json"):
            with open(os.path.join(lang_dir, name), encoding="utf-8") as f:
                t = Texts(json.load(f))
            langs[t.code] = t
    if not langs:
        raise SystemExit(f"No language files found in {lang_dir}")
    return langs


def system_ui_language() -> str:
    """Two-letter code of the Windows display language, e.g. 'ru' or 'en'."""
    name = ""
    if IS_WIN:
        try:
            lcid = ctypes.windll.kernel32.GetUserDefaultUILanguage()
            name = locale.windows_locale.get(lcid, "")
        except Exception:
            name = ""
    if not name:
        try:
            name = locale.getlocale()[0] or ""
        except Exception:
            name = ""
    return name.replace("-", "_").split("_")[0].lower()


def choose_language(requested: str, langs: dict) -> str:
    """--lang if given and available, else the Windows language, else English."""
    if requested and requested.lower() != "auto" and requested.lower() in langs:
        return requested.lower()
    code = system_ui_language()
    if code in langs:
        return code
    return FALLBACK_LANG if FALLBACK_LANG in langs else next(iter(langs))


# ───────────────────────────── paths ─────────────────────────────

def is_junction(de) -> bool:
    """Junctions are not followed, otherwise folders would be counted twice.
    DirEntry.is_junction() exists only since Python 3.12; older versions check the reparse tag."""
    fn = getattr(de, "is_junction", None)
    if fn is not None:
        return fn()
    try:
        return getattr(de.stat(follow_symlinks=False), "st_reparse_tag", 0) == IO_REPARSE_TAG_MOUNT_POINT
    except OSError:
        return False


def to_ext(path: str) -> str:
    """Path with the \\\\?\\ prefix, so paths longer than 260 characters can be read."""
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


def fmt_size(n: float, units=("B", "KB", "MB", "GB"), decimal: str = ".") -> str:
    if n >= GB:
        v = n / GB
        s = f"{v:.0f}" if v >= 100 else f"{v:.1f}"
        return s.replace(".", decimal) + " " + units[3]
    if n >= MB:
        return f"{n / MB:.0f} {units[2]}"
    if n >= 1024:
        return f"{n / 1024:.0f} {units[1]}"
    return f"{int(n)} {units[0]}"


def real(p: str) -> str:
    try:
        if os.path.exists(p):
            return os.path.realpath(p)
    except OSError:
        pass
    return p


# ─────────────────────── WinAPI via ctypes ───────────────────────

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
    """Real on-disk size of compressed/sparse files (.vhdx and the like)."""
    if _GetCompressedFileSizeW is None:
        return None
    high = ctypes.c_ulong(0)
    ctypes.set_last_error(0)
    low = _GetCompressedFileSizeW(path, ctypes.byref(high))
    if low == 0xFFFFFFFF and ctypes.get_last_error() != 0:
        return None
    return (high.value << 32) + low


def exe_version_info(path: str) -> dict:
    """ProductName / CompanyName / FileDescription from the .exe resources."""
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
    """Installed programs from the registry: [(folder, name, publisher)]."""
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
            if not loc and icon:
                icon = icon.split(",")[0].strip().strip('"')
                if icon.lower().endswith((".exe", ".ico", ".dll")):
                    loc = os.path.dirname(icon)
            if not loc or len(loc) < 4:
                continue
            nl = norm(loc).rstrip("\\")
            if any(b in nl + "\\" for b in bad_parts) or ncomp(nl) < 2:
                continue
            if (nl, dn) in seen:
                continue
            seen.add((nl, dn))
            res.append((nl, dn, pub))
        winreg.CloseKey(root)
    return res


# ─────────────────────────── knowledge base ───────────────────────────

VAR_RE = re.compile(r"%([^%]+)%")
KB_KEYS = {"id", "title", "category", "level", "what", "how", "paths", "files", "anywhere", "require",
           "exclude", "exclude_contains", "container", "only_unexplained"}
TRANSLATED = ("title", "what", "how")
TRANSLATION_KEY = re.compile(r"^(title|what|how)_[a-z]{2}$")
USER_VARS = ("USERPROFILE", "LOCALAPPDATA", "APPDATA", "TEMP", "TMP")


def build_profiles() -> list:
    """Environment variable sets: for the current user and for other profiles in C:\\Users."""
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
                    if not de.is_dir(follow_symlinks=False) or de.is_symlink() or is_junction(de):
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
        self.base_lang = data.get("base_lang", "ru")
        self.entries = {}
        self.exact = {}
        self.patterns = defaultdict(list)    # component count → [(literal prefix, pattern, entry)]
        self.anywhere = defaultdict(list)    # folder name → [(path tail, entry)]
        self.anywhere_wild = []              # [(name regex, path tail before it, entry)]
        self.files = {}
        self.file_dirs = set()
        for e in data["entries"]:
            self._validate(e)
            self.entries[e["id"]] = e
            for raw in e.get("paths", []):
                for p in expand_all(raw, profiles):
                    np_ = norm(p)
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
                    # a pattern in the folder name, e.g. "* Previews.lrdata" or "world_of_tanks*"
                    rx = re.compile(fnmatch.translate(last))
                    self.anywhere_wild.append((rx, ("\\" + head) if head else "", e))
                else:
                    self.anywhere[last].append(("\\" + s, e))
            e["_exclude"] = [norm(p).rstrip("\\") for raw in e.get("exclude", []) for p in expand_all(raw, profiles)]
            e["_exclude_contains"] = [s.lower() for s in e.get("exclude_contains", [])]
            req = e.get("require")
            e["_require"] = [req] if isinstance(req, str) else list(req or [])

    def _validate(self, e: dict):
        eid = e.get("id")
        if not eid:
            raise ValueError(f"entry without id: {e.get('title')}")
        if eid in self.entries:
            raise ValueError(f"duplicate id: {eid}")
        if e.get("level") not in LEVELS:
            raise ValueError(f"{eid}: level must be one of {LEVELS}")
        bad = {k for k in e if k not in KB_KEYS and not TRANSLATION_KEY.match(k) and not k.startswith("_")}
        if bad:
            raise ValueError(f"{eid}: unknown fields {sorted(bad)}")
        for k in ("title", "category", "what"):
            if not isinstance(e.get(k), str) or not e[k].strip():
                raise ValueError(f"{eid}: field '{k}' is empty")
        for k in ("paths", "files", "anywhere", "exclude", "exclude_contains"):
            if k in e and not (isinstance(e[k], list) and all(isinstance(x, str) and x for x in e[k])):
                raise ValueError(f"{eid}: field '{k}' must be a list of strings")
        if not (e.get("paths") or e.get("files") or e.get("anywhere")):
            raise ValueError(f"{eid}: needs at least one of paths / files / anywhere")

    def text(self, e: dict, field: str, lang: str) -> str:
        """Entry text in a language: the translation, else English, else the base language."""
        for code in (lang, FALLBACK_LANG):
            if code == self.base_lang:
                break
            v = e.get(f"{field}_{code}")
            if v:
                return v
        return e.get(field, "")

    def missing_translations(self, lang: str) -> list:
        if lang == self.base_lang:
            return []
        return [eid for eid, e in self.entries.items()
                if any(e.get(f) and not e.get(f"{f}_{lang}") for f in TRANSLATED)]

    @staticmethod
    def _anywhere_ok(e, npath, scan_path, active, explained) -> bool:
        if active.get(e["id"]):
            return False                      # already inside the same kind of folder (node_modules in node_modules)
        if explained and e.get("only_unexplained"):
            return False                      # a generic rule never overrides a specific entry higher up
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


# ───────────────────────────── scanner ─────────────────────────────

class Frame:
    __slots__ = ("it", "path", "npath", "depth", "entry", "explained", "files", "fcov",
                 "dsize", "dcov", "nfiles", "children")


class Scanner:
    def __init__(self, kb: KnowledgeBase, root: str, unknown_min: int, progress: bool = True, texts=None):
        self.kb = kb
        self.root = root
        self.unknown_min = max(int(unknown_min), MIN_ITEM)   # a 0 or negative threshold would list empty folders
        self.progress = progress
        self.texts = texts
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

    def _close(self, f: Frame, parent):
        """Finish a folder and pass its totals to the parent."""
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
            elif size >= MIN_ITEM:
                top = [(n, s) for n, s, u in sorted(f.children, key=lambda c: -c[1])[:8]]
                self.items.append({"kind": "kb", "entry": e["id"], "path": f.path, "size": size,
                                   "total": size, "nfiles": f.nfiles, "top": top})
            covered = size
        elif (f.depth > 0 and self.explained_depth == 0 and size - covered >= self.unknown_min
              and parent is not None
              and (parent.depth == 0 or (parent.entry is not None and parent.entry.get("container")))):
            # unknown space is reported at the program level (first subfolder of a shared folder or
            # of the drive root) instead of splitting it into deep subfolders: those show up in "largest inside"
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
        if now - self._last < 0.5 or self.texts is None:
            return
        self._last = now
        p = path if len(path) <= 70 else "…" + path[-69:]
        line = "\r" + self.texts("cli", "progress", dirs=f"{self.n_dirs:,}".replace(",", " "),
                                 files=f"{self.n_files:,}".replace(",", " "), path=p)
        sys.stderr.write(line[:130].ljust(130))
        sys.stderr.flush()

    def run(self):
        root_f = self._open(self.root, to_ext(self.root), 0)
        if root_f is None:
            raise PermissionError(self.root)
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


# ───────────────────── guessing unknown folders ─────────────────────

EXT_GROUPS = {
    "video": ".mp4 .mkv .mov .avi .webm .flv .ts .m2ts .wmv .mts",
    "images": ".jpg .jpeg .png .heic .raw .cr2 .cr3 .nef .arw .dng .psd .tif .tiff .webp .gif .bmp",
    "audio": ".mp3 .flac .wav .m4a .ogg .aac .opus .wma",
    "archives": ".zip .rar .7z .tar .gz .xz .iso .img .zst",
    "vdisks": ".vhdx .vhd .vmdk .vdi .qcow2 .avhdx",
    "game": ".pak .ucas .utoc .vpk .bundle .assets .arc .forge .rpf .bsa .ba2 .wad .bnk .pck .cpk .resources .sound "
            ".big .dat .bk2 .vfs .ress .gcf .bdt .rgssad .wem",
    "models": ".gguf .safetensors .ckpt .pt .pth .onnx .ggml .h5",
    "programs": ".exe .dll .sys .so .pyd .node .jar .msix .appx",
    "installers": ".msi .msp .cab .msu .esd .wim",
    "db": ".db .sqlite .ldb .log .etl .edb .mdf .ndf .ost .pst",
    "docs": ".pdf .docx .doc .xlsx .xls .pptx .ppt .odt .txt .epub",
    "dumps": ".dmp .hdmp .mdmp",
    "temp": ".tmp .temp .part .crdownload",
    "code": ".js .ts .py .pyc .java .class .cs .cpp .h .lib .pdb .obj .o .a .rlib",
    "backups": ".bak .backup .old .bkf",
}
EXT_TO_GROUP = {ext: g for g, exts in EXT_GROUPS.items() for ext in exts.split()}

# (word in the path, hint id in lang/*.json → "hints")
KEYWORDS = [
    ("steam", "steam"), ("epic", "epic"), ("game", "game"), ("minecraft", "minecraft"), ("backup", "backup"),
    ("cache", "cache"), ("temp", "temp"), ("log", "log"), ("dump", "dump"), ("models", "models"), ("ollama", "ollama"),
    ("unity", "unity"), ("unreal", "unreal"), ("docker", "docker"), ("android", "android"), ("nvidia", "nvidia"),
    ("amd", "amd"), ("adobe", "adobe"), ("autodesk", "autodesk"), ("jetbrains", "jetbrains"), ("yandex", "yandex"),
    ("google", "google"), ("microsoft", "microsoft"), ("razer", "razer"), ("logitech", "logitech"),
    ("battle.net", "battlenet"), ("blizzard", "blizzard"), ("riot", "riot"), ("ubisoft", "ubisoft"),
    ("rockstar", "rockstar"), ("wargaming", "wargaming"), ("lesta", "lesta"), ("vk", "vk"), ("1c", "1c"),
    ("kaspersky", "kaspersky"), ("davinci", "davinci"), ("blackmagic", "blackmagic"), ("obs", "obs"),
    ("shadowplay", "shadowplay"), ("claude", "claude"), ("anthropic", "anthropic"), ("openai", "openai"),
    ("cursor", "cursor"), ("python", "python"), ("node", "node"), ("java", "java"), ("vm", "vm"), ("wsl", "wsl"),
    ("photos", "photos"), ("video", "video"),
]


def sample_dir(path: str, limit: int = 60000) -> dict:
    """A quick second walk of an unknown folder: file types, largest files, .exe files."""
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
                            if not is_junction(de):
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
                    ext_sizes[ext] += st.st_size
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
    return {"ext": ext_sizes, "biggest": biggest[:5], "exes": exes[:6]}


class Guesser:
    """Collects clues about an unknown folder once and describes them in every language."""

    def __init__(self, profiles: list, langs: dict):
        self.langs = langs
        self.programs = read_installed_programs()
        cur = profiles[0]
        self.anchors = []   # (normalized path, kind)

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
        self.anchors.sort(key=lambda a: -len(a[0]))
        self.other_homes = [norm(p["USERPROFILE"]) for p in profiles[1:] if p.get("USERPROFILE")]
        self.sysdrive = norm(cur.get("SYSTEMDRIVE", "C:") + "\\")

    def _context(self, path: str):
        """(context kind, program name) from where the folder lives."""
        np_ = norm(path)
        for home in self.other_homes:
            if is_under(np_, home):
                return "other_profile", os.path.basename(home)
        for anchor, kind in self.anchors:
            if is_under(np_, anchor) and np_ != anchor:
                rest = path[len(anchor) + 1:] if len(path) > len(anchor) else ""
                first = rest.split("\\")[0] if rest else os.path.basename(path)
                if kind == "home" and first.startswith("."):
                    kind = "home_hidden"
                return kind, first
        if norm(os.path.dirname(path.rstrip("\\")) + "\\") == self.sysdrive:
            return "root", os.path.basename(path)
        return None, os.path.basename(path.rstrip("\\"))

    def _collect(self, path: str) -> dict:
        np_ = norm(path).rstrip("\\")
        exact, inside, owner = [], [], []
        for loc, dn, pub in self.programs:
            if loc == np_:
                exact.append((dn, pub))
            elif is_under(loc, np_):
                inside.append((dn, pub))
            elif is_under(np_, loc):
                owner.append((dn, pub))
        kind, name = self._context(path)
        smp = sample_dir(path)
        exe = None
        for size, d, exe_path in smp["exes"][:3]:
            info = exe_version_info(exe_path)
            prod = info.get("ProductName") or info.get("FileDescription")
            comp = info.get("CompanyName")
            if prod or comp:
                exe = (os.path.basename(exe_path), prod, comp)
                break
        total = sum(smp["ext"].values()) or 1
        groups = Counter()
        for ext, s in smp["ext"].items():
            groups[EXT_TO_GROUP.get(ext, "other")] += s
        low = path.lower()
        hints = [h for k, h in KEYWORDS if re.search(r"(^|[\\ ._\-])" + re.escape(k), low)]
        dominant = groups.most_common(1)[0][0] if groups else None
        return {
            "exact": exact, "owner": owner, "inside": inside,
            "ctx": kind, "name": name or os.path.basename(path),
            "exe": exe,
            "groups": [(g, s * 100 // total) for g, s in groups.most_common(4) if s * 100 // total >= 5],
            "types": smp["ext"].most_common(4),
            "biggest": [(os.path.basename(p), s) for s, p in smp["biggest"][:3] if s >= 50 * MB],
            "hints": list(dict.fromkeys(hints[-3:])),
            "dominant": dominant if dominant and dominant != "other" and groups[dominant] * 2 > total else None,
        }

    @staticmethod
    def _describe(f: dict, T: Texts) -> tuple:
        def g(key, **kw):
            return T("guess", key, **kw)

        def prog(dn, pub):
            return g("prog_pub", name=dn, pub=pub) if pub and pub.lower() not in dn.lower() else g("prog", name=dn)

        ev, head = [], None
        if f["exact"]:
            head = g("h_program", name=prog(*f["exact"][0]))
            ev.append(g("reg_exact", names=", ".join(prog(*x) for x in f["exact"][:3])))
        elif f["owner"]:
            head = g("h_part", name=prog(*f["owner"][0]))
            ev.append(g("reg_owner", name=prog(*f["owner"][0])))
        if f["inside"]:
            names = list(dict.fromkeys(prog(*x) for x in f["inside"]))
            ev.append(g("reg_inside", names=", ".join(names[:5]) + (g("and_more") if len(names) > 5 else "")))
            if not head:
                head = g("h_programs", names=", ".join(names[:3]))
        if f["ctx"]:
            ev.append(g("ctx_" + f["ctx"], name=f["name"]))
        if f["exe"]:
            exe, prod, comp = f["exe"]
            ev.append(g("exe_inside", exe=exe, info=" / ".join(x for x in (prod, comp) if x)))
            if not head and prod:
                head = (g("h_exe_comp", prod=prod, comp=comp) if comp and comp.lower() not in prod.lower()
                        else g("h_exe", prod=prod))
        if f["groups"]:
            parts = "; ".join(g("group_pct", group=T("ext_groups", gid), pct=pct) for gid, pct in f["groups"])
            types = ", ".join(f"{ext or g('no_ext')} {T.size(s)}" for ext, s in f["types"])
            ev.append(g("content", parts=parts, types=types))
        if f["biggest"]:
            ev.append(g("biggest", files=", ".join(f"{n} ({T.size(s)})" for n, s in f["biggest"])))
        hints = [T.hint(h) for h in f["hints"]]
        if hints:
            ev.append(g("by_name", hints=", ".join(hints)))
        if not head:
            if f["dominant"]:
                head = g("h_dominant", name=f["name"], group=T("ext_groups", f["dominant"]))
            elif hints:
                head = g("h_hint", name=f["name"], hint=hints[-1])
            else:
                head = g("h_data", name=f["name"])
        return head, ev

    def guess(self, path: str) -> dict:
        """{"guess": {lang: headline}, "evidence": {lang: [clues]}}"""
        facts = self._collect(path)
        out = {"guess": {}, "evidence": {}}
        for code, T in self.langs.items():
            out["guess"][code], out["evidence"][code] = self._describe(facts, T)
        return out


# ─────────────────────────── building the report ───────────────────────────

def disk_usage(root: str):
    try:
        u = shutil.disk_usage(root)
        return {"total": u.total, "used": u.used, "free": u.free}
    except OSError:
        return None


def is_admin() -> bool:
    if not IS_WIN:
        return False
    try:
        return bool(ctypes.windll.shell32.IsUserAnAdmin())
    except Exception:
        return False


def build_report(scanner: Scanner, kb: KnowledgeBase, root: str, profiles: list, duration: float,
                 langs: dict, lang: str, guess: bool = True) -> dict:
    items = scanner.items
    # own ("exclusive") size: nested items are subtracted from their nearest ordinary ancestor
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

    groups, order, open_map = {}, [], {}
    guesser = Guesser(profiles, langs) if guess else None
    for oid, it in enumerate(items, 1):
        key = ("unknown:" + it["path"]) if it["kind"] == "unknown" else (it["kind"] + ":" + it["entry"])
        g = groups.get(key)
        if g is None:
            if it["kind"] == "unknown":
                g = {"key": key, "kind": "unknown", "level": "unknown", "category": "unknown",
                     "title": os.path.basename(it["path"].rstrip("\\")) or it["path"], "what": "", "how": ""}
            else:
                e = kb.entries[it["entry"]]
                g = {"key": key, "kind": it["kind"], "level": e["level"], "id": e["id"], "category": e["category"],
                     "title": {c: kb.text(e, "title", c) for c in langs},
                     "what": {c: kb.text(e, "what", c) for c in langs},
                     "how": {c: kb.text(e, "how", c) for c in langs}}
            g["members"] = []
            groups[key] = g
            order.append(key)
        open_map[oid] = (it["path"], bool(it.get("is_file")))
        g["members"].append({"oid": oid, "path": it["path"], "size": it["size"], "total": it["total"],
                             "excl": it["excl"], "nfiles": it["nfiles"], "top": it.get("top", []),
                             "inaccessible": bool(it.get("inaccessible")), "is_file": bool(it.get("is_file"))})

    out_groups = []
    for key in order:
        g = groups[key]
        ms = sorted(g["members"], key=lambda m: -m["size"])
        # nested matches of the same entry are counted once (ancestor lookup in a set: fast even
        # for thousands of folders like __pycache__)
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
            g.update(guesser.guess(ms[0]["path"]))
        out_groups.append(g)
    out_groups.sort(key=lambda g: -g["size"])

    totals = {lv: 0 for lv in (*LEVELS, "unknown")}
    for g in out_groups:
        totals[g["level"]] += g["excl"]
    # the whole-disk picture only makes sense when a whole drive is scanned, not a folder
    is_drive_root = os.path.splitdrive(root)[1] in ("\\", "/")
    du = disk_usage(root) if is_drive_root else None
    inacc = sorted(scanner.inaccessible, key=lambda p: (p.count("\\"), p.lower()))
    return {
        "version": __version__,
        "root": root,
        "created": dt.datetime.now().astimezone().isoformat(timespec="minutes"),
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
        "other": max(0, scanner.total - sum(totals.values())),
        "unaccounted": max(0, du["used"] - scanner.total) if du else 0,
        "unknown_min": scanner.unknown_min,
        "groups": out_groups,
        "lang": lang,
        "fallback": FALLBACK_LANG,
        "base": kb.base_lang,
        "langs": {c: T.for_report() for c, T in langs.items()},
        "_open_map": open_map,
    }


# ───────────────────────────── HTML ─────────────────────────────

HTML_TEMPLATE = r"""<!doctype html>
<html>
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>DiskExplain</title>
<style>
:root{
  --bg:#0f1115; --panel:#171a21; --panel2:#1d212a; --line:#2a2f3a; --text:#e6e8ee; --muted:#9aa3b2; --dim:#6b7383;
  --safe:#3ecf8e; --caution:#f2c14e; --danger:#ef5b5b; --unknown:#8b9cff; --other:#4b5263; --free:#2a2f3a;
  --accent:#6ea8fe;
}
*{box-sizing:border-box}
html,body{margin:0;background:var(--bg);color:var(--text);font:15px/1.5 "Segoe UI Variable Text","Segoe UI",system-ui,sans-serif}
.wrap{max-width:1100px;margin:0 auto;padding:28px 20px 60px}
.head{display:flex;gap:16px;align-items:flex-start;justify-content:space-between}
h1{font-size:26px;font-weight:650;margin:0 0 4px;letter-spacing:-.01em}
.meta{color:var(--muted);font-size:13px}
.langsw{display:flex;border:1px solid var(--line);border-radius:8px;overflow:hidden;flex:none;margin-top:4px}
.langsw button{background:var(--panel);color:var(--muted);border:0;padding:5px 11px;font:inherit;font-size:13px;font-weight:600;cursor:pointer}
.langsw button+button{border-left:1px solid var(--line)}
.langsw button[aria-pressed=true]{background:#263041;color:var(--text)}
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
.mono{font-family:Consolas,monospace;font-size:12.5px}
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
const GB = 1024**3, MB = 1024**2, SMALL = 100*MB;
const LEVELS = ['safe','caution','danger','unknown'];
const ICON = {safe:'🟢', caution:'🟡', danger:'🔴', unknown:'❔'};
const LS_KEY = 'diskexplain.lang';

// language: ?lang= in the address → the last choice made in a report → the language chosen by the app
function pickLang(){
  const q = new URLSearchParams(location.search).get('lang');
  if (q && D.langs[q]) return q;
  try { const s = localStorage.getItem(LS_KEY); if (s && D.langs[s]) return s; } catch(e) {}
  return D.langs[D.lang] ? D.lang : Object.keys(D.langs)[0];
}
let lang = pickLang(), L = D.langs[lang];

function R(key, vars){
  let s = L.report[key] ?? (D.langs[D.fallback]||{report:{}}).report[key] ?? key;
  if (vars) s = String(s).replace(/\{(\w+)\}/g, (m,k) => vars[k] ?? m);
  return s;
}
function tx(v){   // text in the current language from {"ru": "...", "en": "..."} or a plain string
  if (v == null) return '';
  if (typeof v === 'string' || Array.isArray(v)) return v;
  return v[lang] ?? v[D.fallback] ?? v[D.base] ?? Object.values(v)[0] ?? '';
}
function fmt(b){
  const u = L.units;
  if (b >= GB){ const v = b/GB; return (v>=100 ? v.toFixed(0) : v.toFixed(1)).replace('.', L.decimal)+' '+u[3]; }
  if (b >= MB) return Math.round(b/MB)+' '+u[2];
  if (b >= 1024) return Math.round(b/1024)+' '+u[1];
  return b+' '+u[0];
}
function num(n){ return n.toLocaleString(L.locale); }
function plural(n, forms){
  if (forms.length === 3){ const a = n%10, b = n%100;
    return forms[a===1 && b!==11 ? 0 : (a>=2 && a<=4 && (b<10 || b>=20)) ? 1 : 2]; }
  return forms[n === 1 ? 0 : 1];
}
function esc(s){ return String(s ?? '').replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c])); }
function catName(c){ return L.categories[c] || c; }
function levelLabel(k){ return ICON[k]+' '+L.levels[k]; }
function titleOf(g){ return tx(g.title) + (g.kind === 'container' ? R('other_suffix') : ''); }
function toast(t){ const el = document.getElementById('toast'); el.textContent = t; el.classList.add('on');
  clearTimeout(toast._t); toast._t = setTimeout(() => el.classList.remove('on'), 3500); }
async function copyText(t){
  try { await navigator.clipboard.writeText(t); return true; } catch(e) {}
  const ta = document.createElement('textarea'); ta.value = t; document.body.appendChild(ta); ta.select();
  let ok = false; try { ok = document.execCommand('copy'); } catch(e) {} ta.remove(); return ok;
}
async function openPath(oid, path){
  if (location.protocol.startsWith('http') && TOKEN){
    try { const r = await fetch('/open?oid='+oid, {headers:{'X-Token':TOKEN}});
      if (r.ok){ toast(R('toast_opening')); return; } } catch(e) {}
  }
  await copyText(path);
  toast(R('toast_copied_hint'));
}

const state = {levels:new Set(LEVELS), q:'', cat:'', small:false, sort:'size'};

function header(){
  const d = D.disk, t = D.totals;
  const created = new Date(D.created);
  const date = isNaN(created) ? D.created : created.toLocaleString(L.locale, {dateStyle:'medium', timeStyle:'short'});
  let bar = '', legend = '';
  if (d){
    const segs = [['safe',t.safe,L.levels.safe],['caution',t.caution,L.levels.caution],['danger',t.danger,R('seg_danger')],
      ['unknown',t.unknown,L.levels.unknown],['other',D.other+D.unaccounted,R('seg_other')]];
    for (const [k,v,l] of segs){ const w = v/d.total*100;
      if (w > 0) bar += `<i style="width:${w}%;background:var(--${k})" title="${esc(l)}: ${fmt(v)}"></i>`;
      legend += `<span style="--c:var(--${k})">${esc(l)} — ${fmt(v)}</span>`; }
    legend += `<span style="--c:var(--free)">${R('seg_free',{free:fmt(d.free), total:fmt(d.total)})}</span>`;
  }
  const codes = Object.keys(D.langs);
  const switcher = codes.length > 1 ? `<div class="langsw" role="group" aria-label="${esc(R('language'))}">${
    codes.map(c => `<button data-lang="${c}" aria-pressed="${c===lang}" title="${esc(D.langs[c].name)}">${c.toUpperCase()}</button>`).join('')}</div>` : '';
  const note = d ? `<div class="note">${R('disk_note',{used:fmt(d.used), total:fmt(d.total), free:fmt(d.free), scanned:fmt(D.scanned)})}${
      D.unaccounted > GB ? R('disk_unaccounted',{size:fmt(D.unaccounted)}) : ''}${
      D.cloud > GB ? R('disk_cloud',{size:fmt(D.cloud)}) : ''}.</div>` : '';
  return `
  <div class="head"><div>
    <h1>${esc(R('title',{root:D.root}))}</h1>
    <div class="meta">${esc(R('meta',{date, sec:String(D.duration).replace('.', L.decimal), dirs:num(D.n_dirs), files:num(D.n_files)}))}</div>
  </div>${switcher}</div>
  <div class="hero">
    <div class="lead">${R('hero_lead')}</div>
    <div class="big">${t.safe > 0 ? '~'+fmt(t.safe) : fmt(0)}</div>
    <div class="sub">${t.safe > 0 ? '' : R('hero_none')+' '}${t.caution > 0 ? R('hero_sub',{size:fmt(t.caution)}) : ''} ${t.unknown ? R('hero_unknown',{size:fmt(t.unknown)}) : ''}</div>
    ${note}
    <div class="diskbar">${bar}</div>
    <div class="legend">${legend}</div>
  </div>
  <div class="stats">
    ${LEVELS.map(k => `<div class="stat ${k}" data-only="${k}"><div class="l">${esc(levelLabel(k))}</div><div class="v">${fmt(t[k])}</div></div>`).join('')}
  </div>`;
}

function startBlock(){
  const top = D.groups.filter(g => g.level==='safe' && !g.inaccessible).sort((a,b) => b.excl-a.excl).slice(0,6).filter(g => g.excl >= 50*MB);
  if (!top.length) return '';
  return `<section class="block start"><h2>${R('start_title')}</h2><ol>${
    top.map(g => `<li><b>${fmt(g.excl)}</b> — ${esc(titleOf(g))}<div class="how">${esc(tx(g.how))}</div></li>`).join('')}</ol>
  <div class="extra">${R('start_tip')}</div></section>`;
}

function controls(){
  const cnt = k => D.groups.filter(g => g.level === k).length;
  const cats = [...new Set(D.groups.map(g => g.category))].sort((a,b) => catName(a).localeCompare(catName(b), L.locale));
  return `<div class="controls">
    <button class="chip" data-lv="all" aria-pressed="false">${R('all')}</button>
    ${LEVELS.map(k => `<button class="chip" data-lv="${k}" aria-pressed="false">${esc(levelLabel(k))}<span class="n">${cnt(k)}</span></button>`).join('')}
    <select id="cat"><option value="">${R('all_categories')}</option>${cats.map(c => `<option value="${esc(c)}">${esc(catName(c))}</option>`).join('')}</select>
    <select id="sort"><option value="size">${R('sort_size')}</option><option value="excl">${R('sort_excl')}</option><option value="name">${R('sort_name')}</option></select>
    <input type="search" id="q" placeholder="${esc(R('search'))}">
    <label class="chk"><input type="checkbox" id="small"> ${esc(R('small'))}</label>
  </div><div class="count" id="count"></div><div id="list"></div>`;
}

function card(g, maxSize){
  const m0 = g.members[0], many = g.members.length > 1;
  const pct = Math.max(0.5, g.size/maxSize*100);
  let note = '';
  if (g.kind === 'container') note = R(many ? 'note_container_many' : 'note_container_one', {total:fmt(g.members.reduce((s,m) => s+m.total, 0))});
  else if (g.kind === 'unknown' && m0.total > m0.size+MB) note = R('note_unknown', {total:fmt(m0.total), size:fmt(m0.size)});
  else if (g.excl + 100*MB < g.size) note = R('note_nested', {size:fmt(g.size-g.excl)});
  note = note ? `<div class="extra">${note}</div>` : '';
  const inacc = g.inaccessible ? `<div class="extra warn">${R('inaccessible')}</div>` : '';
  let body;
  if (g.kind === 'unknown'){
    body = `<div class="guess">${esc(R('guess',{text:tx(g.guess)}))}</div>
      <ul class="evidence">${(tx(g.evidence) || []).map(e => `<li>${esc(e)}</li>`).join('')}</ul>
      <div class="howbox"><b>${R('unknown_todo_title')}</b>${esc(R('unknown_todo'))}</div>`;
  } else {
    const how = tx(g.how);
    body = `<div class="what">${esc(tx(g.what))}</div>${how ? `<div class="howbox"><b>${R('how_title')}</b>${esc(how)}</div>` : ''}`;
  }
  const top = (!many && m0.top && m0.top.length) ? `<div class="extra">${R(g.kind==='kb' ? 'top_kb' : 'top_unknown')}:<div class="top">${
    m0.top.slice(0,6).map(([n,s]) => `<span>${esc(n)} <b>${fmt(s)}</b></span>`).join('')}</div></div>` : '';
  const members = many ? `<details class="sub"${g.members.length <= 4 ? ' open' : ''}><summary>${g.members.length} ${esc(plural(g.members.length, L.report.folders))}</summary><ul class="members">${
     g.members.slice(0,60).map(m => `<li><span class="p">${esc(m.path)}</span><span class="s">${m.inaccessible ? R('no_access') : fmt(m.size)}</span><button class="btn small" data-open="${m.oid}" data-path="${esc(m.path)}">${R('open_small')}</button></li>`).join('')
     }${g.members.length > 60 ? `<li><span class="p">${R('and_more',{n:g.members.length-60})}</span></li>` : ''}</ul></details>` : '';
  return `<div class="card ${g.level}">
    <div class="row1"><span class="badge">${esc(levelLabel(g.level))}</span><span class="title">${esc(titleOf(g))}</span><span class="cat">${esc(catName(g.category))}</span><span class="size">${g.inaccessible ? '?' : fmt(g.size)}</span></div>
    <div class="bar"><i style="width:${pct}%"></i></div>
    <div class="path">${esc(m0.path)}${many ? ` <span style="color:var(--dim)">${R('plus_more',{n:g.members.length-1})}</span>` : ''}</div>
    ${body}${note}${inacc}${top}${members}
    <div class="actions">${!many ? `<button class="btn" data-open="${m0.oid}" data-path="${esc(m0.path)}">${R('open_explorer')}</button>` : ''}<button class="btn" data-copy="${esc(many ? g.members.map(m => m.path).join('\n') : m0.path)}">${R('copy_path')}</button></div>
  </div>`;
}

function renderList(){
  const q = state.q.trim().toLowerCase();
  const gs = D.groups.filter(g => state.levels.has(g.level)
    && (!state.cat || g.category === state.cat)
    && (state.small || g.size >= SMALL || (g.inaccessible && g.level !== 'danger'))
    && (!q || [titleOf(g), tx(g.what), tx(g.guess), ...g.members.map(m => m.path)].join(' ').toLowerCase().includes(q)));
  if (state.sort === 'name') gs.sort((a,b) => titleOf(a).localeCompare(titleOf(b), L.locale));
  else if (state.sort === 'excl') gs.sort((a,b) => b.excl-a.excl);
  const max = Math.max(1, ...D.groups.map(g => g.size));
  document.getElementById('count').textContent = R('shown',{n:gs.length, total:D.groups.length}) + (state.small ? '' : R('small_hidden'));
  document.getElementById('list').innerHTML = gs.length ? gs.map(g => card(g, max)).join('') : `<div class="empty">${R('nothing')}</div>`;
}

function footer(){
  return `<footer>
  <b>${R('legend_title')}</b>
  <ul>${['legend_safe','legend_caution','legend_danger','legend_unknown','legend_sizes','legend_estimate']
      .map(k => `<li>${esc(R(k,{size:fmt(D.unknown_min)}))}</li>`).join('')}</ul>
  ${D.n_inacc ? `<p>${R('inacc_count',{n:num(D.n_inacc)})}${D.is_admin ? '' : R('inacc_admin')}${R('inacc_examples')}</p><div class="mono">${D.inaccessible.slice(0,12).map(esc).join('<br>')}</div>` : ''}
  <p>${esc(R('footer_kb'))} · v${esc(D.version || '')}</p>
  </footer>`;
}

function syncChips(){
  document.querySelectorAll('.chip[data-lv]').forEach(b => { const k = b.dataset.lv;
    b.setAttribute('aria-pressed', k === 'all' ? String(state.levels.size === 4) : String(state.levels.has(k) && state.levels.size < 4)); });
}

function mount(){
  document.documentElement.lang = lang;
  document.title = 'DiskExplain — ' + R('title',{root:D.root});
  const app = document.getElementById('app');
  app.innerHTML = header() + startBlock() + controls() + footer();
  const q = document.getElementById('q'), cat = document.getElementById('cat'),
        sort = document.getElementById('sort'), small = document.getElementById('small');
  q.value = state.q; cat.value = state.cat; sort.value = state.sort; small.checked = state.small;
  q.addEventListener('input', e => { state.q = e.target.value; renderList(); });
  cat.addEventListener('change', e => { state.cat = e.target.value; renderList(); });
  sort.addEventListener('change', e => { state.sort = e.target.value; renderList(); });
  small.addEventListener('change', e => { state.small = e.target.checked; renderList(); });
  syncChips(); renderList();
}

document.addEventListener('click', e => {
  const lb = e.target.closest('[data-lang]');
  if (lb){ lang = lb.dataset.lang; L = D.langs[lang];
    try { localStorage.setItem(LS_KEY, lang); } catch(err) {}
    mount(); return; }
  const chip = e.target.closest('.chip[data-lv]');
  if (chip){ const k = chip.dataset.lv;
    state.levels = (k === 'all' || (state.levels.size === 1 && state.levels.has(k))) ? new Set(LEVELS) : new Set([k]);
    syncChips(); renderList(); return; }
  const stat = e.target.closest('.stat[data-only]');
  if (stat){ state.levels = new Set([stat.dataset.only]); syncChips(); renderList();
    document.querySelector('.controls').scrollIntoView({behavior:'smooth'}); return; }
  const o = e.target.closest('[data-open]');
  if (o){ openPath(o.dataset.open, o.dataset.path); return; }
  const c = e.target.closest('[data-copy]');
  if (c){ copyText(c.dataset.copy).then(() => toast(R('toast_copied'))); }
});
mount();
</script>
</body>
</html>
"""


def render_html(report: dict, token: str = "") -> str:
    data = {k: v for k, v in report.items() if not k.startswith("_")}
    js = json.dumps(data, ensure_ascii=False).replace("</", "<\\/")
    # data goes in last: otherwise a path or file name containing "__TOKEN__" would break the page
    return HTML_TEMPLATE.replace("__TOKEN__", token).replace("__DATA__", js)


# ───────────────────────── local server ─────────────────────────

def serve(report: dict, open_browser: bool, T: Texts):
    """Serves the report on 127.0.0.1 so "Open in Explorer" can work.
    Only folders listed in the report can be opened, and only with the page's random token."""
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
            if self.headers.get("Host", "") != f"127.0.0.1:{self.server.server_address[1]}":
                return self._send(403, b"forbidden")       # protects against DNS rebinding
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
    print("\n" + T("cli", "server_url", url=url))
    print(T("cli", "server_keep"))
    print(T("cli", "server_close") + "\n", flush=True)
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


def check_kb(kb_path: str, langs: dict, T: Texts) -> int:
    try:
        kb = KnowledgeBase(kb_path, build_profiles())
    except (OSError, ValueError, KeyError, TypeError) as ex:
        print(T("cli", "kb_error", path=kb_path, err=ex), file=sys.stderr)
        return 1
    errors = [f"{eid}: unknown category '{e['category']}' in lang/{c}.json"
              for eid, e in kb.entries.items() for c, L in langs.items() if e["category"] not in L.data["categories"]]
    if errors:
        print(T("cli", "kb_error", path=kb_path, err="; ".join(errors[:5])), file=sys.stderr)
        return 1
    levels = Counter(e["level"] for e in kb.entries.values())
    print(T("cli", "kb_ok", n=len(kb.entries), safe=levels["safe"], caution=levels["caution"], danger=levels["danger"]))
    for code in langs:
        if code == kb.base_lang:
            continue
        missing = kb.missing_translations(code)
        if missing:
            print(T("cli", "kb_missing", lang=code, n=len(missing), ids=", ".join(missing[:8])))
        else:
            print(T("cli", "kb_complete", lang=code))
    return 0


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    langs = load_languages()
    pre = argparse.ArgumentParser(add_help=False)
    pre.add_argument("--lang", default="auto")
    requested = pre.parse_known_args(argv)[0].lang
    lang = choose_language(requested, langs)
    T = langs[lang]
    if requested.lower() not in ("auto", lang):
        print(T("cli", "lang_unknown", req=requested, lang=lang, available=", ".join(langs)), file=sys.stderr)

    def h(key):
        return T("help", key).replace("%", "%%")

    ap = argparse.ArgumentParser(prog="diskexplain", description=T("help", "description"))
    ap.add_argument("root", nargs="?", default="", help=h("root"))
    ap.add_argument("--lang", default="auto", help=h("lang"))
    ap.add_argument("--kb", default=os.path.join(APP_DIR, "knowledge_base.json"), help=h("kb"))
    ap.add_argument("--out", help=h("out"))
    ap.add_argument("--json", dest="json_out", help=h("json"))
    ap.add_argument("--unknown-min-gb", type=float, default=1.0, help=h("unknown_min_gb"))
    ap.add_argument("--no-open", action="store_true", help=h("no_open"))
    ap.add_argument("--no-server", action="store_true", help=h("no_server"))
    ap.add_argument("--no-guess", action="store_true", help=h("no_guess"))
    ap.add_argument("-q", "--quiet", action="store_true", help=h("quiet"))
    ap.add_argument("--check-kb", action="store_true", help=h("check_kb"))
    ap.add_argument("--version", action="version", version=f"DiskExplain {__version__}", help=h("version"))
    args = ap.parse_args(argv)

    if args.check_kb:
        return check_kb(args.kb, langs, T)

    root = normalize_root(args.root)
    if not os.path.isdir(root):
        key = "not_a_folder" if os.path.exists(root) else "not_found"
        print(T("cli", key, root=root), file=sys.stderr)
        return 2
    profiles = build_profiles()
    try:
        kb = KnowledgeBase(args.kb, profiles)
    except (OSError, ValueError, KeyError, TypeError) as ex:
        print(T("cli", "kb_error", path=args.kb, err=ex), file=sys.stderr)
        return 2

    print(T("cli", "scanning", root=root, n=len(kb.entries)))
    print(T("cli", "never_deletes"))
    if IS_WIN and not is_admin():
        print(T("cli", "admin_hint"))
    t0 = time.monotonic()
    sc = Scanner(kb, root, int(args.unknown_min_gb * GB), progress=not args.quiet, texts=T)
    try:
        sc.run()
    except PermissionError:
        print(T("cli", "no_access", root=root), file=sys.stderr)
        return 2
    except KeyboardInterrupt:
        print("\n" + T("cli", "interrupted"), file=sys.stderr)
        return 130
    dur = time.monotonic() - t0
    print(T("cli", "done", sec=f"{dur:.0f}", dirs=f"{sc.n_dirs:,}".replace(",", " "),
            files=f"{sc.n_files:,}".replace(",", " "), size=T.size(sc.total)))
    if not args.no_guess:
        print(T("cli", "analyzing"))
    report = build_report(sc, kb, root, profiles, dur, langs, lang, guess=not args.no_guess)

    t = report["totals"]
    print()
    for lv in ("safe", "caution", "danger", "unknown"):
        print(T("cli", "sum_" + lv, size=T.size(t[lv])))

    page = render_html(report)
    if args.out:
        out = os.path.abspath(args.out)
        os.makedirs(os.path.dirname(out), exist_ok=True)
        with open(out, "w", encoding="utf-8") as f:
            f.write(page)
    else:
        drive = re.sub(r"[^A-Za-z0-9]", "", root)[:10] or "root"
        name = f"diskexplain_{drive}_{dt.datetime.now():%Y-%m-%d_%H%M%S}.html"
        # if the app folder is not writable (e.g. it lives in Program Files), use the temp folder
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
            print(T("cli", "save_failed"), file=sys.stderr)
            return 1
    print("\n" + T("cli", "saved", path=out))
    if args.json_out:
        data = {k: v for k, v in report.items() if not k.startswith("_")}
        with open(args.json_out, "w", encoding="utf-8") as f:
            json.dump(data, f, ensure_ascii=False, indent=1)
        print(T("cli", "json_saved", path=args.json_out))

    if args.no_server:
        if not args.no_open:
            webbrowser.open(pathlib.Path(out).as_uri())
        return 0
    serve(report, open_browser=not args.no_open, T=T)
    return 0


if __name__ == "__main__":
    sys.exit(main())
