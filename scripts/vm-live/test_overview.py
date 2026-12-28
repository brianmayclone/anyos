"""Run with Playwright and Google Chrome. Uses only synthetic loopback traffic."""
import json
from pathlib import Path
import tempfile
import threading
import time
import unittest
from http.server import ThreadingHTTPServer

from playwright.sync_api import sync_playwright
import server


class Overview(unittest.TestCase):
    def test_slow_frames_and_focus_recovery(self):
        with tempfile.TemporaryDirectory() as work, sync_playwright() as playwright:
            root = Path(work)
            old = server.ROOT
            self.addCleanup(setattr, server, "ROOT", old)
            server.ROOT = root
            for index in range(10):
                key = f"{index:020x}"
                (root / f"{key}.json").write_text(json.dumps(
                    dict(name=f"Test {index}", started=time.time(), group="Demo")))
                (root / f"{key}.png").touch()
            release = threading.Event()
            hits = []

            class Handler(server.Handler):
                def do_GET(self):
                    hits.append(self.path)
                    if self.path.startswith("/frame/"):
                        release.wait(7)
                    super().do_GET()

            with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as http:
                http.authorities = {f"127.0.0.1:{http.server_port}"}
                threading.Thread(target=http.serve_forever, daemon=True).start()
                browser = playwright.chromium.launch(channel="chrome", headless=True)
                try:
                    page = browser.new_page()
                    def wait_until(expression):
                        for _ in range(100):
                            if page.evaluate(expression):
                                return
                            page.wait_for_timeout(100)
                        self.fail(expression)

                    page.goto(f"http://127.0.0.1:{http.server_port}/")
                    wait_until("machines.size === 10")
                    png = page.locator("body").screenshot()
                    for path in root.glob("*.png"):
                        path.write_bytes(png)
                    page.wait_for_timeout(1800)
                    self.assertGreaterEqual(hits.count("/api/vms"), 3)
                    self.assertLessEqual(sum(p.startswith("/frame/") for p in hits), 4)
                    # At five seconds the first requests time out and queued
                    # cards must get a turn, even before the server recovers.
                    page.wait_for_timeout(3700)
                    self.assertGreaterEqual(hits.count("/api/vms"), 8)
                    self.assertGreater(len({p for p in hits if p.startswith("/frame/")}), 4)
                    release.set()
                    wait_until("document.querySelectorAll('#grid img').length === 10")
                    key = "0" * 20
                    # A machine that still runs keeps its card without a picture.
                    (root / (key + ".json")).touch()
                    (root / (key + ".png")).unlink()
                    wait_until("!machines.get('0'.repeat(20)).vm.frame")
                    self.assertTrue(page.evaluate("machines.get('0'.repeat(20)).screen.firstElementChild.complete"))
                    (root / (key + ".png")).write_bytes(png)
                    (root / (key + ".json")).touch()
                    page.evaluate("show('0'.repeat(20))")
                    wait_until("machines.get('0'.repeat(20)).shown === machines.get('0'.repeat(20)).vm.frame")
                    page.wait_for_timeout(450)
                    self.assertEqual(list(root.glob("*.focus")), [root / (key + ".focus")])
                    page.keyboard.press("Escape")
                    page.wait_for_timeout(250)
                    total = len([p for p in hits if p.startswith("/api/focus/")])
                    page.wait_for_timeout(600)
                    self.assertEqual(total, len([p for p in hits if p.startswith("/api/focus/")]))
                finally:
                    release.set()
                    browser.close()
                    http.shutdown()


if __name__ == "__main__":
    unittest.main()
