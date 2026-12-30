#!/usr/bin/env python3
"""Open a download from Surf without clicking through to the page underneath.

Run on a clean 1024x768 desktop with a German keyboard and nc -N on the host.
Only the local test server is reachable. The guest receives the file in Surf.
"""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from guest_navigation import capture, check, pointer
from common_base import DISK, overlay
import linux_gui


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        self.server.paths.append(self.path)
        if self.path == "/":
            data = b"""<!doctype html><title>Downloads</title>
            <style>body{margin:0} a{display:block;height:140px;background:#ddebfa}
            a+a{background:#e5f6de}</style>
            <a href="/behind">Link behind the list</a>
            <a href="/sample.txt">Download</a>
            <a href="/slow" download="slow.txt">Slow file</a>"""
        elif self.path == "/sample.txt":
            data = b"Local download test"
        elif self.path == "/slow":
            self.server.release.wait(60)
            return
        else:
            return self.send_error(404)
        self.send_response(200)
        if self.path == "/sample.txt":
            self.send_header("Content-Disposition", 'attachment; filename="sample.txt"')
            self.send_header("Content-Type", "text/plain")
        else:
            self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


class Desktop(linux_gui.Guest):
    def open_terminal(self):
        # The entire test uses the dock and the browser.
        pass


def exercise(args, disk, server):
    qmp = str(args.output / "qmp")
    args.netdev = f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:8795-cmd:nc -N 127.0.0.1 {server.server_port}"
    with linux_gui.boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")

        click(513, 719)
        time.sleep(2)
        guest.key("ctrl-l")
        guest.enter("http://10.0.2.100:8795/")
        guest.wait(rb"nav done: tab=0 status=200", 30)
        time.sleep(1)
        capture(guest, "page")
        click(380, 335)
        guest.wait(rb"download 1 starts", 30)
        time.sleep(2)
        capture(guest, "save")
        click(843, 636)
        guest.wait(rb"download 1 ends: Done", 30)
        time.sleep(1)
        if args.cancel_other:
            click(380, 455)
            guest.wait(rb"download 2 starts", 30)
            time.sleep(2)
            click(843, 636)
            time.sleep(1)
        click(866, 72)
        time.sleep(.6)
        capture(guest, "list")
        start = guest.log.stat().st_size
        if args.cancel_other:
            # Release the lower row, then cancel the upper transfer within
            # one double-click interval. Only the cancellation should run.
            mouse((654, 213), "left-down", "left-up")
            mouse((853, 153), "left-down", together=True)
            mouse("left-up")
        else:
            mouse((654, 153), "left-down", "left-up", "left-down", "left-up")
        time.sleep(3)
        capture(guest, "opened")
    launches = guest.log.read_bytes()[start:].count(b"spawn: '/System/bin/open' ->")
    print("Requests", server.paths, "open processes", launches)
    check(server.paths.count("/sample.txt") == 1, "Expected one download")
    if args.cancel_other:
        check("/slow" in server.paths and b"download 2 cancelled" in guest.log.read_bytes()[start:],
              "Missing cancellation of second download")
        check(launches == 0, "Previous row opened after cancellation")
    else:
        check(launches == 1, "Expected one launch")
    check("/behind" not in server.paths, "Second click reached the page")


def main():
    cli = linux_gui.parser()
    cli.add_argument("--surf", type=Path, help="override only the Surf executable")
    cli.add_argument("--cancel-other", action="store_true", help="Cancel another download during the first click")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    image = args.image.resolve(strict=True)
    check(image.name == DISK, "Expected a shared base")
    files = [(args.surf.resolve(strict=True), "/Applications/Surf.app/Surf")] if args.surf else []
    linux_gui.Guest = Desktop
    with TemporaryDirectory(dir=args.output) as work, ThreadingHTTPServer(("127.0.0.1", 0), Site) as server:
        disk = Path(work) / "guest.qcow2"
        overlay(image.parent, disk, files)
        server.paths = []
        server.release = Event()
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            exercise(args, disk, server)
        finally:
            server.release.set()
            server.shutdown()
            thread.join()
    print("PASS cancellation supersedes click" if args.cancel_other else "PASS one download, one open, no click through")


if __name__ == "__main__":
    main()
