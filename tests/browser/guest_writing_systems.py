#!/usr/bin/env python3
"""Check CJK fallback and visual order in two RTL runs at 100% desktop scale."""
from http.server import BaseHTTPRequestHandler
from pathlib import Path
import time

from PIL import Image, ImageChops, ImageFilter

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from linux_gui import parser

ROOT = Path(__file__).resolve().parents[2]
MARK = (19, 111, 143)
CJK = "日本語中文あア"
PAIRS = ((96, "دا"), (152, "אב"))


def page():
    parts = ['''<!doctype html><meta charset="utf-8"><title>Writing systems</title>
<style>body{margin:0;background:white;color:black}
div{position:absolute;height:44px;font-size:24px;line-height:44px;white-space:nowrap}
#mark{left:0;top:0;width:720px;height:8px;background:#136f8f}</style>
<div id="mark"></div>''']

    def label(x, y, text):
        parts.append(f'<div style="left:{x}px;top:{y}px">{text}</div>')

    for index, char in enumerate(CJK):
        label(32 + 56 * index, 32, char)
    for y, word in PAIRS:
        label(32, y, word)
        label(152, y, word[0])
        label(224, y, word[1])
    label(32, 224, '<a href="#ja">日本語</a><a href="#zh">中文</a>あア')
    parts.append("""<script>
    document.querySelectorAll('a').forEach(function (a) {
      a.addEventListener('click', function (e) {
        e.preventDefault();
        document.getElementById('mark').style.backgroundColor =
          a.getAttribute('href') === '#ja' ? '#315c98' : '#24735c';
      });
    });
    </script>""")
    label(32, 280, "العربية 123")
    label(32, 336, "עברית 456")
    return "".join(parts).encode("utf-8")


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/first":
            return self.send_error(404)
        self.server.visits.append(self.path)
        body = page()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


def marker(frame):
    diff = ImageChops.difference(frame, Image.new("RGB", frame.size, MARK))
    r, g, b = diff.split()
    mask = ImageChops.lighter(r, ImageChops.lighter(g, b)).point([255] + [0] * 255)
    return mask.getbbox()


def inspect(frame, box):
    left, top, right, bottom = box
    check((right - left, bottom - top) == (720, 8), f"Unexpected reference bar {box}")

    def ink(x, y, width=48):
        cell = frame.crop((left + x - 4, top + y, left + x + width, top + y + 44))
        mask = cell.convert("L").point(lambda value: 255 if value < 160 else 0)
        bounds = mask.getbbox()
        return mask.crop(bounds) if bounds else None

    glyphs = [ink(32 + i * 56, 32) for i in range(len(CJK))]
    distinct = {(im.size, im.tobytes()) for im in glyphs if im}
    print("CJK", CJK, [im.size if im else None for im in glyphs], "distinct", len(distinct))
    failures = [] if len(distinct) == len(CJK) else ["CJK"]
    def matches(edge, reference):
        # A fractional pen position can shift the antialiased boundary.
        # Both outlines must fit inside the other with a one-pixel tolerance.
        if not edge.getbbox():
            return False
        edge = edge.crop(edge.getbbox())
        if edge.height != reference.height or abs(edge.width - reference.width) > 1:
            return False
        edge = edge.resize(reference.size, Image.Resampling.NEAREST)
        expand = ImageFilter.MaxFilter(3)
        return (ImageChops.subtract(edge, reference.filter(expand)).getbbox() is None
                and ImageChops.subtract(reference, edge.filter(expand)).getbbox() is None)

    for y, word in PAIRS:
        # Neither pair joins. Match both outer edges independently of spacing.
        pair, first, last = ink(32, y, 80), ink(152, y), ink(224, y)
        correct = False
        if pair and first and last and first != last and pair.width >= first.width + last.width:
            lhs = pair.crop((0, 0, last.width, pair.height))
            rhs = pair.crop((pair.width - first.width, 0, pair.width, pair.height))
            correct = matches(lhs, last) and matches(rhs, first)
        print("RTL", word, [im.size if im else None for im in (pair, first, last)], correct)
        if not correct:
            failures.append(word)
    check(not failures, f"Unexpected glyphs or visual order: {failures}")


def fonts(args):
    if not args.font_lib and not args.font:
        return []
    check(args.font_lib and args.font, "Supply both --font-lib and --font")
    license_file = ROOT / "sysroot/System/fonts/LICENSE-DroidSansFallback.txt"
    return [
        (args.font_lib.resolve(strict=True), "/Libraries/libfont.so"),
        (args.font.resolve(strict=True), "/System/fonts/DroidSansFallbackFull.ttf"),
        (license_file, "/System/fonts/" + license_file.name),
    ]


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        deadline = time.monotonic() + 20
        while True:
            time.sleep(.5)
            capture(guest, "writing")
            with Image.open(args.output / "writing.png") as screen:
                frame = screen.convert("RGB")
            box = marker(frame)
            if box:
                break
            check(time.monotonic() < deadline, f"Missing page marker, visits {server.visits}")
        inspect(frame, box)
        # Probe either side of the boundary after three 24px glyphs.
        for dx, name, expected in [(69, "ja", "315c98"), (75, "zh", "24735c")]:
            mouse((box[0] + 32 + dx, box[1] + 246), "left-down", "left-up")
            deadline = time.monotonic() + 6
            while True:
                time.sleep(.4)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    pixel = bytes(image.convert("RGB").getpixel((box[0]+4, box[1]+4))).hex()
                if pixel == expected:
                    print("clicked", name, dx, pixel)
                    break
                check(time.monotonic() < deadline, f"Hit test {name} produced {pixel}")
    check(server.visits == ["/first"], f"Unexpected visits {server.visits}")
    print("PASS distinct CJK glyphs and reversed Arabic and Hebrew pairs")


if __name__ == "__main__":
    cli = parser()
    for name in ("--font-lib", "--font"):
        cli.add_argument(name, type=Path)
    run_fixture(Site, exercise, cli=cli, extra_files=fonts)
