"""Offline regression checks for App Store details."""
from io import StringIO
from pathlib import Path
import sys
import unittest

STORE = Path(__file__).resolve().parents[2] / "apps/store"
sys.path.insert(0, str(STORE))
import generate_details as gen
from generate_debian import program_rank
sys.path.pop(0)


class Details(unittest.TestCase):
    def test_components_match_catalog_and_use_only_original_images(self):
        image = "org/example/Editor/abcd/screenshots/image-1_orig.png"
        data = f"""Origin: debian-bookworm-main
MediaBaseUrl: {gen.MEDIA}
---
Type: desktop-application
Package: editor
ID: org.example.Extra
Name: {{C: Extra}}
ProjectLicense: Wrong
---
Type: desktop-application
Package: editor
ID: org.example.Editor.desktop
ProjectLicense: MIT
DeveloperName: {{C: Team}}
Url: {{homepage: https://example.org}}
Screenshots:
- source-image: {{url: {image}}}
- source-image: {{url: ../screenshots/other.png}}
- source-image: {{url: https://example.org/screenshots/other.png}}
---
Type: addon
Package: editor
ProjectLicense: Wrong
"""
        self.assertEqual(gen.components(StringIO(data), {"editor"}),
                         {"editor": ("Team", "https://example.org", "MIT", gen.MEDIA + "/" + image)})
        with self.assertRaises(ValueError):
            gen.components(StringIO(data.replace(gen.MEDIA, "https://example.org")), {"editor"})

    def test_compact_program_title_beats_helper_but_not_exact_id(self):
        def rank(title, stem):
            return program_rank({"Package": "myapp", "Name": {"C": title},
                                 "ID": f"org.example.{stem}.desktop"})

        main = rank("My App", "client")
        self.assertLess(main, rank("My App Editor", "editor"))
        self.assertLess(rank("Alternative", "MyApp"), main)
        self.assertEqual(main, rank("My  App", "other"))
        self.assertEqual(rank("My-App", "first"), rank("My App Extra", "second"))

    def test_fields_and_language(self):
        out = StringIO()
        text = {"editor": {"en": r"First\nSecond", "de": "Erste\nZeile"}}
        gen.write([("editor", "A\tB", "file:///test", "1", "3", "7", "MIT", "ignored",
                    "https://example.org/1 https://example.org/1", "", "en", "estimate")], text, out)
        lines = [line.split("\t") for line in out.getvalue().splitlines()]
        self.assertEqual(lines[0], ["editor", "A B", "", "1", "3", "7", "MIT",
                                   r"First\nSecond", "https://example.org/1", "", "en", "estimate"])
        self.assertEqual((lines[1][7], lines[1][10]), ("Erste Zeile", "de"))

    def test_published_tables(self):
        android = {r[0]: r[2] for r in gen.table(STORE / "android.tsv") if r[-1] == "fdroid"}
        for platform in ("linux", "android"):
            seen = set()
            for row in gen.table(STORE / f"details-{platform}.tsv"):
                self.assertIn(len(row), (11, 12))
                self.assertNotIn((row[0], row[10]), seen)
                seen.add((row[0], row[10]))
                self.assertIn(row[10], ("en", "de"))
                self.assertEqual(row[2], gen.website(row[2]))
                self.assertLessEqual(len(row[8].split()), 4)
                for url in row[8].split():
                    self.assertTrue(url.startswith((gen.MEDIA + "/", "https://screenshots.debian.net/screenshot/",
                                                    "https://f-droid.org/repo/" + row[0] + "/")))
                if platform == "android":
                    self.assertEqual(row[3], android[row[0]])
                    self.assertGreater(int(row[4]), 0)
                    self.assertEqual(row[5], "")
                elif row[4]:
                    self.assertEqual(row[11], "estimate")
                    self.assertTrue(row[4].isdecimal() and row[5].isdecimal())
            for key, lang in seen:
                self.assertIn((key, "en"), seen)


if __name__ == "__main__":
    unittest.main()
