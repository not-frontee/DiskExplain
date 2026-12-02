# -*- coding: utf-8 -*-
"""Тесты DiskExplain. Запуск из корня проекта:  python -m unittest discover -s tests -v

Только стандартная библиотека. Тесты создают временную папку с «типичным мусором»
(node_modules, .venv, кэши Electron…) и проверяют, что сканер его находит и правильно считает.
"""
import json
import os
import shutil
import sys
import tempfile
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, ROOT)
import diskexplain as dx  # noqa: E402

KB_PATH = os.path.join(ROOT, "knowledge_base.json")


def write(path, size):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "wb") as f:
        f.write(b"\0" * size)


class TestHelpers(unittest.TestCase):
    def test_fmt_size(self):
        self.assertEqual(dx.fmt_size(0), "0 Б")
        self.assertEqual(dx.fmt_size(5 * dx.MB), "5 МБ")
        self.assertEqual(dx.fmt_size(int(1.5 * dx.GB)), "1,5 ГБ")
        self.assertEqual(dx.fmt_size(150 * dx.GB), "150 ГБ")

    @unittest.skipUnless(dx.IS_WIN, "пути Windows")
    def test_normalize_root(self):
        self.assertEqual(dx.normalize_root("C:"), "C:\\")
        self.assertEqual(dx.normalize_root('C:"'), "C:\\")      # так приходит "C:\" из .bat
        self.assertEqual(dx.normalize_root("c:\\"), "c:\\")

    @unittest.skipUnless(dx.IS_WIN, "пути Windows")
    def test_long_paths(self):
        self.assertEqual(dx.to_ext("C:\\a"), "\\\\?\\C:\\a")
        self.assertEqual(dx.from_ext(dx.to_ext("C:\\a")), "C:\\a")
        self.assertEqual(dx.from_ext(dx.to_ext("\\\\srv\\share")), "\\\\srv\\share")

    def test_is_under(self):
        self.assertTrue(dx.is_under("c:\\a\\b", "c:\\a"))
        self.assertTrue(dx.is_under("c:\\a", "c:\\a"))
        self.assertFalse(dx.is_under("c:\\ab", "c:\\a"))


class TestKnowledgeBase(unittest.TestCase):
    def test_real_kb_loads(self):
        kb = dx.KnowledgeBase(KB_PATH, dx.build_profiles())
        self.assertGreater(len(kb.entries), 300)

    def _kb(self, entries):
        fd, p = tempfile.mkstemp(suffix=".json")
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump({"entries": entries}, f)
        self.addCleanup(os.remove, p)
        return dx.KnowledgeBase(p, dx.build_profiles())

    def test_validation(self):
        base = {"id": "x", "title": "X", "category": "C", "level": "safe", "what": "w", "how": "h", "anywhere": ["x"]}
        self._kb([base])
        for bad in ({**base, "level": "maybe"}, {**base, "typo": 1}, {**base, "anywhere": "x"},
                    {k: v for k, v in base.items() if k != "anywhere"}, {**base, "what": ""}):
            with self.assertRaises(ValueError):
                self._kb([bad])
        with self.assertRaises(ValueError):
            self._kb([base, base])                                   # повтор id


class TestScan(unittest.TestCase):
    """Сканирует искусственную папку и проверяет результат."""

    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.mkdtemp(prefix="diskexplain_test_")
        t = cls.tmp
        write(os.path.join(t, "proj", "node_modules", "lib", "a.js"), 3 * dx.MB)
        write(os.path.join(t, "proj", "node_modules", "lib", "node_modules", "dep", "b.js"), 1 * dx.MB)  # вложенный
        write(os.path.join(t, "proj", "src", "main.js"), 1000)
        write(os.path.join(t, "proj", ".venv", "pyvenv.cfg"), 10)
        write(os.path.join(t, "proj", ".venv", "Lib", "x.py"), 2 * dx.MB)
        write(os.path.join(t, "notvenv", ".venv", "x.py"), 2 * dx.MB)                  # без pyvenv.cfg
        write(os.path.join(t, "SomeApp", "Cache", "Cache_Data", "data_1"), 2 * dx.MB)  # кэш Electron
        write(os.path.join(t, "Big", "stuff.bin"), 6 * dx.MB)                          # «неизвестное»
        kb = dx.KnowledgeBase(KB_PATH, dx.build_profiles())
        cls.scanner = dx.Scanner(kb, t, unknown_min=5 * dx.MB, progress=False)
        cls.scanner.run()
        cls.report = dx.build_report(cls.scanner, kb, t, dx.build_profiles(), 0.1, guess=True)
        cls.groups = {g.get("id") or g["key"]: g for g in cls.report["groups"]}

    @classmethod
    def tearDownClass(cls):
        shutil.rmtree(cls.tmp, ignore_errors=True)

    def test_total_size(self):
        self.assertGreaterEqual(self.scanner.total, 16 * dx.MB)
        self.assertLess(self.scanner.total, 17 * dx.MB)

    def test_node_modules_counted_once(self):
        g = self.groups["node_modules"]
        self.assertEqual(len(g["members"]), 1)            # вложенный node_modules не отдельная строка
        self.assertEqual(g["size"], 4 * dx.MB)

    def test_venv_requires_marker(self):
        paths = [m["path"] for m in self.groups["venv"]["members"]]
        self.assertEqual(len(paths), 1)
        self.assertIn("proj", paths[0])

    def test_generic_electron_cache(self):
        self.assertIn("generic_chromium_cache", self.groups)

    def test_unknown_with_guess(self):
        unknown = [g for g in self.report["groups"] if g["level"] == "unknown"]
        self.assertEqual([os.path.basename(g["members"][0]["path"]) for g in unknown], ["Big"])
        self.assertTrue(unknown[0]["guess"])

    def test_totals_do_not_exceed_scanned(self):
        self.assertLessEqual(sum(self.report["totals"].values()), self.scanner.total)

    def test_html_report(self):
        page = dx.render_html(self.report, token="__TOKEN__")
        self.assertIn('id="data"', page)
        self.assertNotIn("__DATA__", page)
        # данные из отчёта не должны ломать разметку
        self.assertNotIn("</script><", page.split('id="data">', 1)[1].split("</script>", 1)[0])


if __name__ == "__main__":
    unittest.main()
