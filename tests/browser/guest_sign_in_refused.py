#!/usr/bin/env python3
"""The bar of Surf on a site whose sign-in with Google was refused.

Two local sites load the script of Google's button, one in its document and
one with a script. The answer comes from Google itself, once for each site.
Nothing is typed there and nobody signs in.

Then another program opens addresses, as programs do for a sign-in: a page of
its own service that names Google, one that leads on to Google, and one that
has nothing to do with Google."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from common_base import DISK, overlay
from linux_gui import parser

BUTTON = "https://accounts.google.com/gsi/client"
PAGES = {
    "document": f'<script src="{BUTTON}" async></script>',
    "script": f'<script>const s=document.createElement("script");s.src="{BUTTON}";document.head.append(s)</script>',
    "none": "",
}
SECRET = "fdc1b7e2"
TOP = (300, 128, 700, 158)


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        body = f"<!doctype html><title>{self.server.page}</title><style>body{{background:#1c9957}}</style>{PAGES[self.server.page]}"
        path = self.path.split("?")[0]
        self.send_response(302 if path in ("/start", "/authorize") else 200 if path in ("/", "/login", "/login/app-google-auth", "/login/google") else 404)
        if path in ("/start", "/authorize"):
            self.send_header("Location", "https://accounts.google.com/" if path == "/start" else "/login/google?step=2")
        self.send_header("Content-Type", "text/html")
        self.end_headers()
        self.wfile.write(body.encode())


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--language", default="en")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    words = Path(__file__).resolve().parents[2] / "sysroot/System/translations/de.json"
    language = args.output / "language.conf"
    language.write_text(args.language)
    disk = args.output / "guest.qcow2"
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (words, "/System/translations/de.json"),
                                 (language, "/System/settings/language.conf")])
    servers = {}
    for page in PAGES:
        server = servers[page] = ThreadingHTTPServer(("127.0.0.1", 0), Site)
        server.page = page
        threading.Thread(target=server.serve_forever, daemon=True).start()
    qmp = str(args.output / "qmp")
    try:
        with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            def covered(tag):
                """Whether something stands above the green page."""
                capture(guest, tag)
                with Image.open(args.output / (tag + ".png")) as picture:
                    red, green, blue = picture.convert("RGB").crop(TOP).resize((1, 1)).getpixel((0, 0))
                return not (green > 120 and red < 60 and blue < 120)

            def go(page):
                guest.key("ctrl-l")
                time.sleep(.6)
                guest.enter(f"10.0.2.2:{servers[page].server_port}/")
                time.sleep(12)

            time.sleep(1)
            guest.enter(f"/Applications/Surf.app http://10.0.2.2:{servers['none'].server_port}/")
            time.sleep(8)
            check(not covered("1-none"), "A bar without a reason")
            go("document")
            check(covered("2-document"), "No bar for a script in the document")
            go("none")
            check(not covered("3-none"), "The bar stayed on another site")
            go("script")
            check(covered("4-script"), "No bar for a script added later")
            mouse((940, 144), "left-down", "left-up")
            time.sleep(1.5)
            check(not covered("5-closed"), "The bar does not close")
            go("none")
            go("script")
            check(not covered("6-again"), "The bar came back on a site where it was closed")
            go("document")
            check(covered("7-other"), "Closing the bar on one site closed it on another")
            for tag, path, wanted in [("8-plain", "/login", False), ("9-between", "/login/app-google-auth", True),
                                      ("10-leads", "/start", True), ("11-own", "/authorize", True)]:
                guest.key("alt-f4")
                time.sleep(3)
                guest.enter(f"/Applications/Surf.app http://10.0.2.2:{servers['none'].server_port}{path}?state={SECRET}")
                time.sleep(12)
                check(covered(tag) == wanted, f"Wrong bar for a program that opens {path}")
                if tag == "9-between":
                    go("none")
                    check(not covered("9-left"), "The bar stayed after the sign-in was left")
        for log in args.output.glob("*.log"):
            check(SECRET.encode() not in log.read_bytes(), "An address of a sign-in is in the system log")
    finally:
        for server in servers.values():
            server.shutdown()
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
