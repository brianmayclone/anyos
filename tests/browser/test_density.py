"""Small host checks of the local density fixture and its measurements."""
from http.client import HTTPConnection
from http.server import HTTPServer
from io import BytesIO
from threading import Thread
import unittest

from PIL import Image

from density_probe import COLORS, REFERENCE, Fixture, compare, measure, readings


class DensityTests(unittest.TestCase):
    def test_reload_and_sources(self):
        with HTTPServer(("127.0.0.1", 0), Fixture) as server:
            server.trial, server.visits = 0, []
            worker = Thread(target=server.serve_forever, args=(.01,), daemon=True)
            worker.start()
            connection = HTTPConnection(*server.server_address, timeout=2)

            def get(path):
                connection.request("GET", path)
                reply = connection.getresponse()
                self.assertEqual(reply.status, 200)
                self.assertEqual(reply.getheader("Cache-Control"), "no-store")
                return reply.read()

            try:
                for n in (1, 2):
                    html = get("/first").decode()
                    self.assertIn(f'/{n}/one.png 1x, /{n}/two.png 2x', html)
                    for d, name in enumerate(("one", "two"), 1):
                        with Image.open(BytesIO(get(f"/{n}/{name}.png"))) as im:
                            self.assertEqual(im.size, (48*d, 32*d))
                            self.assertEqual(im.getcolors(), [(48*32*d*d, COLORS[d])])
            finally:
                connection.close()
                server.shutdown()
                worker.join()
            self.assertEqual(server.visits, ["/first", "/1/one.png", "/1/two.png",
                                             "/first", "/2/one.png", "/2/two.png"])

    def test_independent_pixels_and_script(self):
        for scale, density, name in [(100, 1, "one"), (150, 2, "two"), (200, 2, "two")]:
            frame = Image.new("RGB", (400, 300), "white")
            frame.paste(REFERENCE, (0, 0, 80*scale//100, 40*scale//100))
            frame.paste(COLORS[density], (0, 100, 48*scale//100, 100+32*scale//100))
            data = (scale/100, 320, 240, 80, 40, 48, 32, 48, 32, density)
            visits = ["/1/one.png", f"/2/{name}.png"]
            pixels = measure(frame)
            self.assertEqual(compare(scale, data, pixels, visits, 2), [])
            self.assertEqual(compare(scale, data[:-1]+(0,), pixels, visits, 2), ["currentSrc"])
            self.assertEqual(compare(scale, data, pixels, visits*2, 2), ["requests"])
            frame.paste(COLORS[3-density], (0, 100, 48*scale//100, 100+32*scale//100))
            self.assertEqual(compare(scale, data, measure(frame), visits, 2), ["painted source"])
            frame.putpixel((300, 240), REFERENCE)
            with self.assertRaises(ValueError):
                measure(frame)

    def test_live_change_and_reuse(self):
        data = (2, 512, 161, 80, 40, 48, 32, 48, 32, 2)
        pixels = ((160, 80), 2, (96, 64))
        one = ["/first", "/1/one.png"]
        both = one + ["/1/two.png"]
        for before, after, expected in [(one, both, []), (both, both, []),
                                        (one, one, ["requests"]), (both, both + ["/first"], ["requests"])]:
            self.assertEqual(compare(200, data, pixels, after, 1, previous=before), expected)

    def test_report_for_this_load(self):
        log = b"[surf-js] measure 1 1\n[surf-js] density 1 1 300 200 80 40 48 32 48 32 1\r\n"
        self.assertEqual(readings(log, 1)[-1], 1)
        with self.assertRaises(ValueError):
            readings(log, 1, phase=2)
        with self.assertRaises(ValueError):
            readings(log + log, 1)
        with self.assertRaises(ValueError):
            readings(log, 2)
        with self.assertRaises(ValueError):
            readings(log + b"[surf-js] density 1 1", 1)


if __name__ == "__main__":
    unittest.main()
