#!/usr/bin/env python3
"""Measure Surf's page detail and link hit coordinates at desktop scale changes."""
from http.server import BaseHTTPRequestHandler
from io import BytesIO
from pathlib import Path
import time

from PIL import Image, ImageChops

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from linux_gui import parser

MARK = (17, 91, 183)
STATES = ["#187549", "#ae3773", "#9d5524", "#428c97"]
PAGE = """<!doctype html><meta charset="utf-8"><title>Page detail</title>
<style>
body{margin:0;background:white;color:black}
div,a,img{position:absolute;left:16px;display:block}
div{font-family:sans-serif;line-height:48px;white-space:nowrap}
</style>
<a id="link" href="/unexpected" style="top:8px;width:96px;height:24px;background:#115bb7"></a>
<img src="/one.png" srcset="/one.png 1x, /two.png 2x" style="top:40px;width:96px;height:48px">
<div style="top:96px;font-size:16px">Hello 123</div>
<div style="top:160px;font-size:24px">Hello 123</div>
<div style="top:224px;font-size:32px">Hello 123</div>
<script>
var link = document.getElementById("link"), clicks = 0;
link.addEventListener("click", function(e) {
    e.preventDefault();
    link.style.backgroundColor = @STATES@[clicks++];
});
</script>""".replace("@STATES@", str(STATES)).encode()


def grid(density):
    # Independent one-source-pixel stripes on x and y, plus a solid channel
    # identifying the selected file even if both stripes are filtered away.
    w, h = 96 * density, 48 * density
    image = Image.new("RGB", (w, h))
    image.putdata([(255 * (x % 2), 255 * (y % 2), 64 * density)
                   for y in range(h) for x in range(w)])
    data = BytesIO()
    image.save(data, "PNG")
    return data.getvalue()


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path == "/favicon.ico":
            self.send_response(204)
            self.end_headers()
            return
        self.server.visits.append(self.path)
        if self.path == "/first":
            body, mime = PAGE, "text/html"
        elif self.path in ("/one.png", "/two.png"):
            body, mime = grid(1 if self.path == "/one.png" else 2), "image/png"
        else:
            return self.send_error(404)
        self.send_response(200)
        self.send_header("Content-Type", mime)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


def marker(frame, rgb):
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, rgb))
    r, g, b = diff.split()
    mask = ImageChops.lighter(r, ImageChops.lighter(g, b)).point([255] + [0] * 255)
    # Ignore isolated desktop pixels with the same colour as the link.
    for y in range(90, min(520, frame.height)):
        line = mask.crop((0, y, frame.width, y + 1))
        if line.histogram()[255] >= 96:
            x = line.tobytes().find(b"\xff" * 96)
            if x >= 0:
                return x, y
    return None


def region(frame, origin, scale, dy, width, height):
    x, y = origin
    y += dy * scale // 100
    return frame.crop((x, y, x + width * scale // 100, y + height * scale // 100))


def ink(frame, origin, scale, dy):
    line = region(frame, origin, scale, dy, 220, 48)
    bounds = ImageChops.invert(line).getbbox()
    check(bounds is not None, "Missing sample text")
    return line.crop(bounds)


def inspect(frame, origin, scale, reference):
    image = region(frame, origin, scale, 32, 96, 48)
    density = 1 if scale == 100 else 2
    # At 150% three destination centres cover four source pixels. The
    # bilinear weights give 1/6, 1/2, 5/6. A prior 2:1 reduction loses all
    # modulation before the compositor can enlarge the page.
    levels = (43, 128, 212) if scale == 150 else (0, 255)
    wrong = 0
    for y in range(image.height):
        for x in range(image.width):
            r, g, b = image.getpixel((x, y))
            wrong += (abs(r - levels[x % len(levels)]) > 1 or
                      abs(g - levels[y % len(levels)]) > 1 or b != 64 * density)
    text = ink(frame, origin, scale, 88)
    # At 100% a 24/32 px CSS font provides the same physical raster as
    # 16 px at 150/200%. Cropping the ink allows a rounded baseline.
    same = text.size == reference.size and text.tobytes() == reference.tobytes()
    print(scale, "image", image.size, "mismatched pixels", wrong, "text", text.size,
          "reference", reference.size, "identical ink", same, flush=True)
    return wrong == 0 and same


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    failed = []
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        color = MARK
        for i, scale in enumerate((100, 150, 200, 100)):
            if i:
                guest.key("alt-tab")
                time.sleep(1)
                guest.enter("/System/bin/menuprobe")
                time.sleep(2)
                guest.key({100: "1", 150: "2", 200: "3"}[scale])
                time.sleep(2)
                guest.key("alt-f4")
                time.sleep(1)
                guest.key("alt-tab")
                time.sleep(1)
            mouse((810, 475))
            tag = f"detail-{i}-{scale}"

            def snap(name):
                capture(guest, name)
                with Image.open(args.output / (name + ".png")) as screen:
                    return screen.convert("RGB")

            deadline = time.monotonic() + 30
            while True:
                time.sleep(.5)
                frame = snap(tag)
                origin = marker(frame, color)
                if origin:
                    tile = region(frame, origin, scale, 32, 96, 48)
                    if tile.getchannel("B").getextrema() == ((64, 64) if scale == 100 else (128, 128)):
                        break
                check(time.monotonic() < deadline, f"Missing marker or image at {scale}, visits {server.visits}")
            if not i:
                references = {n: ink(frame, origin, 100, dy)
                              for n, dy in [(100, 88), (150, 152), (200, 216)]}
            if not inspect(frame, origin, scale, references[scale]):
                failed.append(tag)
            x, y = origin
            mouse((x + 80 * scale // 100, y + 12 * scale // 100), "left-down", "left-up", (810, 475))
            color = tuple(bytes.fromhex(STATES[i][1:]))
            deadline = time.monotonic() + 8
            while True:
                time.sleep(.4)
                after = snap(tag + "-click")
                if marker(after, color) == origin:
                    break
                check(time.monotonic() < deadline, f"Link hit failed at {scale}")
            print(scale, "clicked", origin, color, "requests", server.visits, flush=True)
    check(server.visits.count("/first") == 1 and "/unexpected" not in server.visits
          and "/one.png" in server.visits and "/two.png" in server.visits, "Unexpected requests")
    check(not failed, f"Page detail differs at {failed}")
    print("PASS image pixels on both axes, physical font references and link hits")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--menuprobe", required=True, type=Path)
    run_fixture(Site, exercise, cli=cli,
                extra_files=lambda args: [(args.menuprobe.resolve(strict=True), "/System/bin/menuprobe")])
