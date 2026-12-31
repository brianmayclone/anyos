#!/usr/bin/env python3
"""The start page of Surf in anyOS: tiles come from visits, can be dragged and
removed, and keep no picture of pages that must not be shown."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
import threading
import time

from PIL import Image

from guest_navigation import boot, capture, check, pointer
from common_base import DISK, overlay
from linux_gui import parser

# Name, colour, what the page has besides its colour.
SITES = {
    "Harbour": ((209, 69, 23), ""),
    "Meadow": ((24, 153, 85), ""),
    "Lagoon": ((17, 91, 183), ""),
    "Starting": ((132, 21, 183), "script"),
    "Just a moment…": ((182, 63, 135), ""),
    "Pending": ((95, 29, 151), "challenge"),
    "Unavailable": ((18, 181, 176), "error"),
    "Private": ((171, 31, 143), "password"),
    "Unkept": ((233, 179, 25), "no-store"),
}


class Site(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        site = self.server
        if self.path != "/":
            return self.send_error(404)
        site.visits += 1
        # Only the last site has problems, for the log of the system.
        problem = 'fetch("/gone?key=SECRET"); setTimeout(() => null.SECRET_1, 100);' if site.extra == "no-store" else ""
        if site.extra == "script":
            problem = "document.title = 'Just a moment...';"
        field = '<input type="password">' if site.extra == "password" else ""
        body = f"""<!doctype html><meta charset="utf-8"><title>{site.name}</title>
            <body style="background:rgb{site.color}">{field}<script>{problem}</script>""".encode()
        self.send_response(503 if site.extra == "error" else 200)
        if site.extra == "challenge":
            self.send_header("CF-Mitigated", "challenge")
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        if site.extra == "no-store":
            self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)


def start():
    """One server for each site, by name."""
    servers = {}
    for name, (color, extra) in SITES.items():
        server = ThreadingHTTPServer(("127.0.0.1", 0), Site)
        server.name, server.color, server.extra, server.visits = name, color, extra, 0
        threading.Thread(target=server.serve_forever, daemon=True).start()
        servers[name] = server
    return servers


def visit(guest, servers):
    """Open all sites one after the other in a new window of Surf."""
    sequence = list(servers.values())
    # A later challenge on a known site must leave its original tile intact.
    if "Private" in servers:
        sequence.insert(sequence.index(servers["Private"]), servers["Harbour"])
    for number, server in enumerate(sequence):
        before = server.visits
        if before:
            server.name, server.color = "Just a moment…", SITES["Just a moment…"][0]
        if server.name in ("Starting", "Private"):
            guest.key("ctrl-t")
            time.sleep(2)
            capture(guest, "control" if server.name == "Starting" else "filtered")
            guest.key("ctrl-w")
            time.sleep(1)
        address = f"http://10.0.2.2:{server.server_port}/"
        if number == 0:
            guest.enter("/Applications/Surf.app " + address)
        else:
            guest.key("ctrl-l")
            time.sleep(.6)
            guest.enter(address)
        deadline = time.monotonic() + 40
        while server.visits == before:
            if time.monotonic() > deadline:
                capture(guest, "not-opened")
                check(False, f"{server.name} was not opened")
            time.sleep(.5)
        # The picture is taken once the page has settled.
        time.sleep(3.5)
        if before:
            server.name, server.color = "Harbour", SITES["Harbour"][0]


def tiles(frame):
    """Middle of the area of each colour, from the first tile to the last."""
    frame = frame.convert("RGB")
    data, (width, height) = frame.load(), frame.size
    found = {}
    for name, (color, _) in SITES.items():
        points = [(x, y) for y in range(0, height, 4) for x in range(0, width, 4) if data[x, y] == color]
        if len(points) > 200:
            found[name] = (sum(x for x, _ in points) // len(points), sum(y for _, y in points) // len(points))
    return dict(sorted(found.items(), key=lambda entry: (entry[1][1] // 40, entry[1][0])))


def exercise(args, disk, servers):
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def look(name):
            capture(guest, name)
            with Image.open(args.output / f"{name}.png") as frame:
                found = tiles(frame)
            print(name, found, flush=True)
            return found

        def drag(start, end):
            mouse(start, "left-down")
            for step in range(1, 9):
                mouse(tuple(a + (b - a) * step // 8 for a, b in zip(start, end)))
                time.sleep(.05)

        time.sleep(1)
        visit(guest, servers)
        def grid(name):
            with Image.open(args.output / f"{name}.png") as frame:
                return frame.convert("RGB").crop((100, 230, 900, 600)).tobytes()
        check(grid("control") == grid("filtered"), "Intermediate page changed the tile grid")
        guest.key("ctrl-t")
        time.sleep(2)
        shown = look("tiles")
        check(set(shown) == {"Harbour", "Meadow", "Lagoon"}, "Wrong pictures")
        first, *_, last = shown
        drag(shown[first], shown[last])
        time.sleep(.5)
        look("dragging")
        mouse(shown[last], "left-up")
        time.sleep(1)
        moved = look("moved")
        # The pointer covers a part of the tile, which shifts its middle a little.
        check(first in moved and max(abs(a - b) for a, b in zip(moved[first], shown[last])) <= 4, "The tile did not move")
        mouse((5, 400))
        # The dragged tile has the keyboard.
        guest.key("delete")
        time.sleep(1)
        check(first not in look("removed"), "The tile was not removed")
        opened = next(name for name in shown if name != first)
        place = look("before")[opened]
        before = servers[opened].visits
        mouse(place, "left-down", "left-up")
        time.sleep(3)
        check(servers[opened].visits == before + 1, "The tile did not open its page")
        guest.key("alt-f4")
        time.sleep(3)
        guest.enter("clear; grep -i surf /System/logs/system.log")
        time.sleep(6)
        look("log")
        guest.enter("/Applications/Surf.app")
        time.sleep(5)
        again = look("again")
        check(opened in again and first not in again, "The tiles were not kept")
    check(b"SECRET" not in guest.log.read_bytes(), "A page wrote into the log")


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected common base")
    disk = args.output / "guest.qcow2"
    overlay(image.parent, disk, [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
                                 (args.anyui.resolve(strict=True), "/Libraries/libanyui.so")])
    servers = start()
    try:
        exercise(args, disk, servers)
    finally:
        for server in servers.values():
            server.shutdown()
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
