# -*- coding: utf-8 -*-
"""DiskExplain tests. Run from the project root:  python -m unittest discover -s tests -v

Standard library only. The scan tests create a temporary folder with typical clutter
(node_modules, .venv, Electron caches…) and check that the scanner finds and counts it correctly.
"""
import json
import os
import re
import shutil
import sys
import tempfile
import unittest
from unittest import mock

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import diskexplain as dx  # noqa: E402

KB_PATH = os.path.join(ROOT, "knowledge_base.json")
LANGS = dx.load_languages()


def write(path, size):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(b"\0" * size)


class TestHelpers(unittest.TestCase):
    def test_fmt_size(self):
        self.assertEqual(dx.fmt_size(0), "0 B")
        self.assertEqual(dx.fmt_size(5 * dx.MB), "5 MB")
        self.assertEqual(dx.fmt_size(int(1.5 * dx.GB)), "1.5 GB")
        self.assertEqual(LANGS["ru"].size(int(1.5 * dx.GB)), "1,5 ГБ")
        self.assertEqual(LANGS["en"].size(150 * dx.GB), "150 GB")

    @unittest.skipUnless(dx.IS_WIN, "Windows paths")
    def test_normalize_root(self):
        self.assertEqual(dx.normalize_root("C:"), "C:\\")
        self.assertEqual(dx.normalize_root('C:"'), "C:\\")      # this is how "C:\" arrives from a .bat file
        self.assertEqual(dx.normalize_root("c:\\"), "c:\\")

    @unittest.skipUnless(dx.IS_WIN, "Windows paths")
    def test_long_paths(self):
        self.assertEqual(dx.to_ext("C:\\a"), "\\\\?\\C:\\a")
        self.assertEqual(dx.from_ext(dx.to_ext("C:\\a")), "C:\\a")
        self.assertEqual(dx.from_ext(dx.to_ext("\\\\srv\\share")), "\\\\srv\\share")

    def test_is_under(self):
        self.assertTrue(dx.is_under("c:\\a\\b", "c:\\a"))
        self.assertTrue(dx.is_under("c:\\a", "c:\\a"))
        self.assertFalse(dx.is_under("c:\\ab", "c:\\a"))


class TestLanguages(unittest.TestCase):
    def test_both_languages_present(self):
        self.assertIn("ru", LANGS)
        self.assertIn("en", LANGS)

    def test_same_keys_everywhere(self):
        """Every language file has exactly the same keys as English, and the same {placeholders}."""
        ref = LANGS["en"].data
        for code, T in LANGS.items():
            for section, value in ref.items():
                if not isinstance(value, dict):
                    continue
                self.assertEqual(set(T.data[section]), set(value), f"{code}: section '{section}'")
                for key, text in value.items():
                    if isinstance(text, str):
                        self.assertEqual(set(re.findall(r"\{(\w+)\}", T.data[section][key])),
                                         set(re.findall(r"\{(\w+)\}", text)), f"{code}: {section}.{key}")

    def test_choose_language(self):
        with mock.patch.object(dx, "system_ui_language", return_value="ru"):
            self.assertEqual(dx.choose_language("auto", LANGS), "ru")
            self.assertEqual(dx.choose_language("en", LANGS), "en")       # --lang wins
            self.assertEqual(dx.choose_language("xx", LANGS), "ru")       # unknown --lang → Windows language
        with mock.patch.object(dx, "system_ui_language", return_value="de"):
            self.assertEqual(dx.choose_language("auto", LANGS), "en")     # no German → English
        with mock.patch.object(dx, "system_ui_language", return_value="en"):
            self.assertEqual(dx.choose_language("RU", LANGS), "ru")

    def test_cli_runs_in_both_languages(self):
        for code in ("ru", "en"):
            with mock.patch("sys.stdout"):
                self.assertEqual(dx.main(["--check-kb", "--lang", code]), 0)


class TestKnowledgeBase(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.kb = dx.KnowledgeBase(KB_PATH, dx.build_profiles())

    def test_real_kb_loads(self):
        self.assertGreater(len(self.kb.entries), 300)

    def test_english_translation_complete(self):
        self.assertEqual(self.kb.missing_translations("en"), [])

    def test_categories_exist_in_every_language(self):
        for eid, e in self.kb.entries.items():
            for code, T in LANGS.items():
                self.assertIn(e["category"], T.data["categories"], f"{eid} / {code}")

    def test_text_fallback(self):
        e = {"title": "Кэш", "title_en": "Cache"}
        self.assertEqual(self.kb.text(e, "title", "ru"), "Кэш")
        self.assertEqual(self.kb.text(e, "title", "en"), "Cache")
        self.assertEqual(self.kb.text(e, "title", "de"), "Cache")          # no German → English
        self.assertEqual(self.kb.text({"title": "Кэш"}, "title", "en"), "Кэш")   # no translation → base

    def _kb(self, entries):
        fd, p = tempfile.mkstemp(suffix=".json")
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump({"entries": entries}, f)
        self.addCleanup(os.remove, p)
        return dx.KnowledgeBase(p, dx.build_profiles())

    def test_validation(self):
        base = {"id": "x", "title": "X", "category": "dev", "level": "safe", "what": "w", "how": "h", "anywhere": ["x"]}
        self._kb([base])
        self._kb([{**base, "title_de": "X", "what_de": "w"}])               # translations are allowed
        for bad in ({**base, "level": "maybe"}, {**base, "typo": 1}, {**base, "anywhere": "x"},
                    {k: v for k, v in base.items() if k != "anywhere"}, {**base, "what": ""}):
            with self.assertRaises(ValueError):
                self._kb([bad])
        with self.assertRaises(ValueError):
            self._kb([base, base])                                         # duplicate id


class TestScan(unittest.TestCase):
    """Scans an artificial folder and checks the result."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="diskexplain_test_")
        t = cls.tmp
        write(os.path.join(t, "proj", "node_modules", "lib", "a.js"), 3 * dx.MB)
        write(os.path.join(t, "proj", "node_modules", "lib", "node_modules", "dep", "b.js"), 1 * dx.MB)  # nested
        write(os.path.join(t, "proj", "src", "main.js"), 1000)
        write(os.path.join(t, "proj", ".venv", "pyvenv.cfg"), 10)
        write(os.path.join(t, "proj", ".venv", "Lib", "x.py"), 2 * dx.MB)
        write(os.path.join(t, "notvenv", ".venv", "x.py"), 2 * dx.MB)                  # no pyvenv.cfg
        write(os.path.join(t, "SomeApp", "Cache", "Cache_Data", "data_1"), 2 * dx.MB)  # Electron cache
        write(os.path.join(t, "Big", "stuff.bin"), 6 * dx.MB)                          # "unknown"
        kb = dx.KnowledgeBase(KB_PATH, dx.build_profiles())
        cls.scanner = dx.Scanner(kb, t, unknown_min=5 * dx.MB, progress=False)
        cls.scanner.run()
        cls.report = dx.build_report(cls.scanner, kb, t, dx.build_profiles(), 0.1, LANGS, "en", guess=True)
        cls.groups = {g.get("id") or g["key"]: g for g in cls.report["groups"]}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_total_size(self):
        self.assertGreaterEqual(self.scanner.total, 16 * dx.MB)
        self.assertLess(self.scanner.total, 17 * dx.MB)

    def test_node_modules_counted_once(self):
        g = self.groups["node_modules"]
        self.assertEqual(len(g["members"]), 1)            # nested node_modules is not a separate row
        self.assertEqual(g["size"], 4 * dx.MB)

    def test_venv_requires_marker(self):
        paths = [m["path"] for m in self.groups["venv"]["members"]]
        self.assertEqual(len(paths), 1)
        self.assertIn("proj", paths[0])

    def test_generic_electron_cache(self):
        self.assertIn("generic_chromium_cache", self.groups)

    def test_texts_in_every_language(self):
        g = self.groups["node_modules"]
        for field in ("title", "what", "how"):
            self.assertEqual(set(g[field]), set(LANGS))
            self.assertNotEqual(g[field]["ru"], g[field]["en"])

    def test_unknown_with_guess_in_every_language(self):
        unknown = [g for g in self.report["groups"] if g["level"] == "unknown"]
        self.assertEqual([os.path.basename(g["members"][0]["path"]) for g in unknown], ["Big"])
        for code in LANGS:
            self.assertTrue(unknown[0]["guess"][code])
            self.assertTrue(unknown[0]["evidence"][code])

    def test_totals_do_not_exceed_scanned(self):
        self.assertLessEqual(sum(self.report["totals"].values()), self.scanner.total)

    def test_zero_threshold_lists_no_empty_folders(self):
        os.makedirs(os.path.join(self.tmp, "empty", "a"), exist_ok=True)
        kb = dx.KnowledgeBase(KB_PATH, dx.build_profiles())
        sc = dx.Scanner(kb, os.path.join(self.tmp, "empty"), unknown_min=0, progress=False)
        sc.run()
        self.assertEqual([it for it in sc.items if it["kind"] == "unknown"], [])

    def test_html_report(self):
        page = dx.render_html(self.report, token="__TOKEN__")
        self.assertNotIn("__DATA__", page)
        data = json.loads(page.split('id="data">', 1)[1].split("</script>", 1)[0])
        self.assertEqual(set(data["langs"]), set(LANGS))
        self.assertEqual(data["lang"], "en")
        self.assertNotIn("_open_map", data)


if __name__ == "__main__":
    unittest.main()
