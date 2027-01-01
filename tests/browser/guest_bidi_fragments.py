#!/usr/bin/env python3
"""Check visual order, DOM order and link hits across inline bidi fragments."""
from http.server import BaseHTTPRequestHandler
import time

from PIL import Image, ImageChops, ImageFilter

from guest_callback_history import run_fixture
from guest_navigation import boot, capture, check, pointer
from guest_writing_systems import marker

PAGE = """<!doctype html><meta charset="utf-8"><title>Inline direction</title>
<style>
body{margin:0;background:white}
#mark{width:720px;height:8px;background:#888}
.row{position:absolute;left:48px;width:440px;font-size:36px;line-height:64px;white-space:nowrap}
.first{color:#c02020} b{color:#208020} .last{color:#2020c0}
</style>
<div id="mark"></div>
<div class="row" id="letters" dir="rtl" style="top:32px"><span class="first">אב</span><b>גד</b><span class="last">הו</span></div>
<div class="row" id="numbers" dir="rtl" style="top:112px"><span class="first">אב</span><b>123</b><span class="last">גד</span></div>
<div class="row" id="latin" dir="ltr" style="top:192px"><span class="first">AB</span><b>123</b><span class="last">CD</span></div>
<div class="row" id="links" dir="rtl" style="top:272px"><a class="first" href="#first">אב</a><b>123</b><a class="last" href="#last">גד</a></div>
<script>
var bar = document.getElementById('mark');
function logical() {
    return document.getElementById('letters').textContent === 'אבגדהו' &&
           document.getElementById('numbers').textContent === 'אב123גד' &&
           document.getElementById('latin').textContent === 'AB123CD' &&
           document.getElementById('links').textContent === 'אב123גד';
}
// The normal browser keeps the page console private. Report the exact
// hit sequence and logical DOM check through the visible marker instead.
var hits = '';
document.querySelectorAll('a').forEach(function (a) {
    a.addEventListener('click', function (e) {
        e.preventDefault();
        var href = a.getAttribute('href');
        hits += logical() ? href : '!';
        bar.style.backgroundColor = hits === '#first' ? '#315c98' :
            hits === '#first#last' ? '#24735c' : '#b83535';
    });
});
bar.style.backgroundColor = logical() ? '#136f8f' : '#b83535';
</script>""".encode("utf-8")


class Site(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        if self.path != "/first":
            return self.send_error(404)
        self.server.visits.append(self.path)
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(PAGE)))
        self.end_headers()
        self.wfile.write(PAGE)


def ink_masks(row):
    # Extract the dominant channel even when antialiasing softens the ink.
    channels = row.split()
    for i, channel in enumerate(channels):
        others = ImageChops.lighter(channels[i - 1], channels[i - 2])
        yield ImageChops.subtract(channel, others).point(lambda x: 255 if x > 48 else 0)


def same_digits(actual, reference):
    # Allow a fractional pen offset, but never a reversal from 123 to 321.
    if abs(actual.width - reference.width) > 1 or actual.height != reference.height:
        return False
    actual = actual.resize(reference.size, Image.Resampling.NEAREST)
    expand = ImageFilter.MaxFilter(3)
    return all(ImageChops.subtract(a, b.filter(expand)).getbbox() is None
               for a, b in [(actual, reference), (reference, actual)])


def inspect(frame, box):
    left, top, right, bottom = box
    check((right - left, bottom - top) == (720, 8), f"Unexpected reference bar {box}")
    failed, digits, hits = [], {}, {}
    for name, dy, expected in [("letters", 32, "BGR"), ("numbers", 112, "BGR"),
                               ("latin", 192, "RGB"), ("links", 272, "BGR")]:
        row = frame.crop((left, top + dy, right, top + dy + 64))
        masks = list(ink_masks(row))
        bounds = [m.getbbox() for m in masks]
        check(all(bounds), f"{name}: missing ink {bounds}")
        order = "".join(c for _, c in sorted(zip(bounds, "RGB")))
        print(name, "left to right", order, "RGB bounds", bounds, flush=True)
        if order != expected:
            failed.append(name)
        if name != "letters":
            digits[name] = masks[1].crop(bounds[1])
        if name == "links":
            for key, (x0, y0, x1, y1) in zip(("first", "last"), (bounds[0], bounds[2])):
                hits[key] = (left + (x0 + x1) // 2, top + dy + (y0 + y1) // 2)
    for name in ("numbers", "links"):
        if not same_digits(digits[name], digits["latin"]):
            failed.append(name + " digits")
    check(not failed, f"Unexpected visual order: {failed}")
    return hits


def exercise(args, server):
    args.guestfwd = f"tcp:10.0.2.100:80-cmd:nc -N 127.0.0.1 {server.server_port}"
    qmp = str(args.output / "qmp")
    with boot(args, args.image, fresh=True, cpus=3, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        guest.enter("/Applications/Surf.app http://10.0.2.100/first")
        mouse((810, 475))
        deadline = time.monotonic() + 20
        while True:
            time.sleep(.5)
            capture(guest, "fragments")
            with Image.open(args.output / "fragments.png") as screen:
                frame = screen.convert("RGB")
            box = marker(frame)
            if box:
                break
            check(time.monotonic() < deadline, f"Missing logical DOM marker, visits {server.visits}")
        hits = inspect(frame, box)
        for name, expected in [("first", "315c98"), ("last", "24735c")]:
            mouse(hits[name], "left-down", "left-up")
            deadline = time.monotonic() + 6
            while True:
                time.sleep(.4)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as image:
                    pixel = bytes(image.convert("RGB").getpixel((box[0] + 4, box[1] + 4))).hex()
                if pixel == expected:
                    print("clicked", name, hits[name], pixel, flush=True)
                    break
                check(time.monotonic() < deadline, f"Hit test {name} produced {pixel}")
    check(server.visits == ["/first"], f"Unexpected visits {server.visits}")
    print("PASS inline bidi order, digits, DOM order and both link targets")


if __name__ == "__main__":
    run_fixture(Site, exercise)
