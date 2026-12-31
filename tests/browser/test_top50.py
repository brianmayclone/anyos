"""Offline checks for Surf's static capture format."""
import hashlib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import top50


class CaptureTest(unittest.TestCase):
    def test_exact_fifty(self):
        rows = top50.sites()
        self.assertEqual(len(rows), 50)
        self.assertTrue(all(row["url"].startswith("https://") for row in rows))

    def test_reference_preserves_utf8_and_line_endings(self):
        data = "<pre>ö\r\n界\rnext\n</pre>".encode()
        with tempfile.TemporaryDirectory() as tmp, patch.object(top50, "reference", return_value={}) as render:
            folder = Path(tmp)
            (folder / "document.html").write_bytes(data)
            top50.reference_snapshot(None, folder)
            self.assertEqual(render.call_args.args[1].encode(), data)

    def test_reference_hash_describes_rendered_input(self):
        data = b"<title>First</title>"

        def render(browser, document, folder):
            self.assertEqual(document.encode(), data)
            (folder / "document.html").write_bytes(b"<title>Second</title>")
            return {}

        with tempfile.TemporaryDirectory() as tmp, patch.object(top50, "reference", render):
            folder = Path(tmp)
            (folder / "document.html").write_bytes(data)
            result = top50.reference_snapshot(None, folder)
            self.assertEqual(result["sha256"], hashlib.sha256(data).hexdigest())

    def test_preserves_sheet_order_and_ignores_script_markup(self):
        page = """<html lang="en"><base href="/assets/">
<script>const tag = '<link rel="stylesheet" href="ignored.css">'</script>
<style>.first{color:green}</style>
<link rel="stylesheet" href="ok.css" media="print">
<link rel="stylesheet" href="missing.css">
<style>.last{color:blue}</style>
<meta http-equiv="refresh" content="0;url=/elsewhere">
</html>"""

        def fetch(url, mime):
            if mime == "text/html":
                return url, page
            if url.endswith("/missing.css"):
                raise OSError()
            self.assertEqual(url, "https://example.invalid/assets/ok.css")
            return url, "body{margin:0}"

        with tempfile.TemporaryDirectory() as folder, patch.object(top50, "fetch", fetch):
            meta = top50.capture("https://example.invalid/", Path(folder))
            html = (Path(folder) / "document.html").read_text()
        self.assertEqual((meta["css"], meta["links"], meta["refresh_tags"]), (1, 2, 1))
        self.assertIn('<style media="print">body{margin:0}</style>', html)
        self.assertLess(html.index(".first"), html.index("body{"))
        self.assertLess(html.index("body{"), html.index(".last"))
        self.assertNotIn("elsewhere", html)


if __name__ == "__main__":
    unittest.main()
