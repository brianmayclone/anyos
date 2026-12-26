#!/usr/bin/env python3
"""Tests of scripts/build_wiki.py, then a check of the real pages."""
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "scripts"))
import build_wiki  # noqa: E402


class Sample(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.put("docs/guide.md", "# Guide\n\n## Step 1: go\n\n## Same\n\n## Same\n")
        self.put("docs/a.png", "")
        self.put("docs/wiki/Home.md", "# Home\n\n[Next](Next.md)\n")
        self.put("docs/wiki/Next.md", "# Next\n\n## Part\n")
        self.put("docs/wiki/_Sidebar.md", "[Home](Home.md) [Next](Next.md)\n")
        self.put("docs/wiki/_Footer.md", "Footer\n")

    def put(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def build(self, home=None):
        if home is not None:
            self.put("docs/wiki/Home.md", home)
        wiki = build_wiki.Wiki(self.root)
        return wiki.build(), wiki.errors

    def mistake(self, home, what):
        _, errors = self.build(home)
        self.assertEqual(len(errors), 1, errors)
        self.assertIn(what, errors[0])

    def test_links(self):
        pages, errors = self.build(
            "[p](Next.md#part) [f](../guide.md#step-1-go) [s](../guide.md#same-1) [d](..) "
            "![pic](../a.png) [w](https://example.org/x) [here](#top)\n# Top\n")
        self.assertEqual(errors, [])
        base = "https://github.com/brianmayclone/anyos"
        self.assertEqual(pages["Home"].splitlines()[0],
            f"[p](Next#part) [f]({base}/blob/main/docs/guide.md#step-1-go) "
            f"[s]({base}/blob/main/docs/guide.md#same-1) [d]({base}/tree/main/docs) "
            "![pic](https://raw.githubusercontent.com/brianmayclone/anyos/main/docs/a.png) "
            "[w](https://example.org/x) [here](#top)")

    def test_picture_as_link(self):
        pages, errors = self.build("[![pic](../a.png)](Next.md)\n")
        self.assertEqual(errors, [])
        self.assertTrue(pages["Home"].endswith("/docs/a.png)](Next)\n"))

    def test_code_stays(self):
        text = "`[a](b.md)` [n](Next.md)\n\n```sh\n# no heading [a](b.md)\n```\n"
        pages, errors = self.build(text)
        self.assertEqual(errors, [])
        self.assertEqual(pages["Home"], text.replace("Next.md", "Next"))

    def test_link_with_code(self):
        pages, errors = self.build("[`next`](Next.md)\n")
        self.assertEqual((pages["Home"], errors), ("[`next`](Next)\n", []))

    def test_mistakes(self):
        self.mistake("[x](Gone.md)", "missing file")
        self.mistake("[x](../../../outside.md)", "missing file")
        self.mistake("[x](Next.md#gone)", "missing heading")
        self.mistake("[x](../guide.md#same-2)", "missing heading")
        self.mistake("![](../a.png)", "without a description")
        self.mistake("![x](../guide.md)", "not a picture")
        self.mistake("[x](https://github.com/brianmayclone/anyos/blob/main/README.md)", "relative path")

    def test_sidebar(self):
        self.put("docs/wiki/Lost.md", "# Lost\n")
        _, errors = self.build()
        self.assertEqual(errors, ["Lost: not in the sidebar"])

    def test_write_removes_only_old_pages(self):
        out = self.root / "out"
        self.put("out/Old.md", "old")
        self.put("out/.git/config", "keep")
        self.put("out/picture.png", "keep")
        build_wiki.write(self.build()[0], out)
        self.assertEqual(sorted(p.name for p in out.iterdir()),
            [".git", "Home.md", "Next.md", "_Footer.md", "_Sidebar.md", "picture.png"])


class Pages(unittest.TestCase):
    def test_real_pages(self):
        wiki = build_wiki.Wiki()
        wiki.build()
        self.assertEqual(wiki.errors, [])


if __name__ == "__main__":
    unittest.main()
