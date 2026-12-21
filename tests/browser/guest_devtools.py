#!/usr/bin/env python3
"""Verify Surf's DevTools in the default 1024x768 guest with a local HTTP fixture."""
import argparse
from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from threading import Thread
import re
import time

from PIL import Image, ImageChops

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


@contextmanager
def serve(page):
    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            if self.path not in ("/dev.html", "/debug.js", "/second.html", "/third.html"):
                self.send_error(404)
                return
            script = self.path == "/debug.js"
            body = b"""let answer = add(41);
window.trace = 'done';
console.log('ready');
function add(v) {
    let n = v + 1;
    return n;
}""" if script else page.read_bytes()
            if self.path in ("/second.html", "/third.html"):
                body = b"<title>Other</title><p>Second tab</p>"
            self.send_response(200)
            self.send_header("Content-Type", "text/javascript" if script else "text/html")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        thread = Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            yield server.server_port
        finally:
            server.shutdown()
            thread.join()


def exercise(args):
    page = args.output / "dev.html"
    page.write_text("""<!doctype html><title>Surf Lab</title>
<style>
body { background: #e2edfa; color: #193357; padding: 32px; }
h1 { font-size: 32px; }
</style>
<body><main><h1>Surf Lab</h1><p>Inspect this page.</p></main>
<script src="/debug.js"></script></body>""")
    fixtures = [(page, "/System/dev.html")]
    if args.surf:
        fixtures.append((args.surf, "/Applications/Surf.app/Surf"))
    disk = args.output / "guest.qcow2"
    overlay(ROOT / "current", disk, fixtures)
    qmp = str(args.output / "qmp")
    with serve(page) as port, boot(args, disk, fresh=True, online=True, standard_user=True, qmp=qmp) as guest, \
            pointer(guest, qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")
            time.sleep(.35)

        def shot(name):
            mouse((480, 360))
            time.sleep(.5)
            capture(guest, name)

        guest.open_terminal()
        enter(guest, "/Applications/Surf.app")
        time.sleep(1.7)
        shot("base")
        click(395, 73)
        guest.key("ctrl-a")
        enter(guest, f"http://10.0.2.2:{port}/dev.html")
        time.sleep(1)
        shot("page")
        guest.key("f12")
        shot("dock")
        click(82, 430)
        click(138, 202)
        shot("picked")
        click(356, 436)
        shot("console")
        click(230, 658)
        enter(guest, "42")
        shot("eval")
        click(868, 655)
        shot("history")
        click(603, 436)
        shot("sources")
        click(137, 521)
        shot("script")
        click(137, 497)
        click(86, 470)
        shot("breakpoint")
        click(122, 470)
        time.sleep(1)
        shot("paused")
        for x, name in [(230, "into"), (266, "out"), (194, "over"), (158, "continued")]:
            click(x, 470)
            shot(name)
        # F11 must step into the function instead of entering fullscreen.
        # Closing tools mid-step must release the worker without replay.
        click(122, 470)
        time.sleep(1.5)
        guest.key("f11")
        shot("keyboard")
        guest.key("f12")
        time.sleep(1)
        guest.key("f12")
        time.sleep(.8)
        click(790, 436)
        shot("network")
        click(145, 562)
        shot("details")
        click(905, 436)
        shot("window")
        click(887, 143)
        shot("redock")
        mouse((491, 411), "left-down", (491, 390), (491, 351), "left-up")
        shot("resize")
        guest.key("f12")
        shot("closed")

        # Keep the first tab open through a new navigation in the second.
        guest.key("f12")
        time.sleep(.6)
        click(790, 436)
        shot("original")
        guest.key("ctrl-t")
        shot("empty")
        for name in ("second", "third"):
            click(395, 73)
            guest.key("ctrl-a")
            enter(guest, f"http://10.0.2.2:{port}/{name}.html")
            time.sleep(1)
            shot(name)
        click(130, 108)
        shot("restored")


def verify(output):
    def frame(name):
        with Image.open(output / f"{name}.png") as image:
            return image.convert("RGB")

    log = (output / "verify.log").read_bytes()
    stops = re.findall(rb"\[devtools\] paused slot=0 line=(\d+)", log)
    check(stops == [b"1", b"5", b"2", b"3", b"1", b"5"], f"unexpected stops {stops}")
    check(log.count(b"[surf-js] ready") == 3, "did not resume exactly once on continue and close")
    for name, line in [("paused", 1), ("into", 5), ("out", 2), ("over", 3), ("keyboard", 5)]:
        image = frame(name)
        r, g, b = image.getpixel((760, 498 + 20 * (line - 1)))
        check(b > r + 60, f"missing execution highlight in {name}")
    page = (226, 237, 250)
    for name in ("page", "closed"):
        check(frame(name).getpixel((340, 520)) == page, f"page height after {name}")
    for name in ("dock", "redock"):
        image = frame(name)
        check(image.getpixel((340, 390)) == page and image.getpixel((340, 520)) != page,
              f"incorrect split after {name}")
    check(frame("window").getpixel((340, 300)) != page, "detached window missing")
    check(frame("resize").getpixel((340, 390)) != page, "divider failed to move")
    # Compare only the body of each panel, away from tab and hover highlights.
    for before, after, box, minimum in [
        ("dock", "picked", (535, 453, 950, 662), 900),
        ("console", "eval", (68, 500, 151, 572), 80),
        ("eval", "history", (72, 646, 296, 666), 200),
        ("sources", "script", (330, 454, 921, 527), 500),
        ("network", "details", (620, 514, 948, 641), 800),
    ]:
        diff = ImageChops.difference(frame(before).crop(box), frame(after).crop(box))
        check(sum(diff.convert("L").histogram()[31:]) >= minimum, f"unchanged {after} panel")
    def names(name):
        # Threshold glyphs so the blue selection background doesn't matter.
        return frame(name).crop((65, 483, 211, 565)).convert("L").point(lambda x: 255 if x > 155 else 0)

    check(names("empty").getbbox() is None, "new tab retained old requests")
    check(names("second").getbbox() and names("third").getbbox(), "missing requests")
    check(ImageChops.difference(names("second"), names("third")).getbbox(), "stale document")
    check(names("third").crop((0, 56, 146, 82)).getbbox() is None, "stale navigation rows")
    check(not ImageChops.difference(names("original"), names("restored")).getbbox(),
          "original request list was not restored")
    errors = frame("third").crop((240, 512, 300, 536))
    check(sum(n for n, (r, g, b) in errors.getcolors(1440) if r > g + 50) > 10, "missing favicon shown as success")
    print("PASS DevTools split, picker, console, history, external source, break, step, resume, HTTP details, detach and close")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--verify-only", action="store_true")
    args = parser.parse_args()
    args.output = args.output.resolve()
    if not args.verify_only:
        args.output.mkdir(parents=True, exist_ok=True)
        exercise(args)
    verify(args.output)
