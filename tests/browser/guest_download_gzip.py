#!/usr/bin/env python3
"""Check large gzip-coded attachments in Surf on a clean 1024x768 desktop.

The network is restricted to this server. Each attachment would expand to
65 MiB, beyond the 64 MiB page decoder limit. Only the second CRC is wrong.
"""
import gzip
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from tempfile import TemporaryDirectory
from threading import Event, Thread
import time

from guest_download_open import Desktop, capture, check, pointer
from common_base import DISK, overlay
import linux_gui


class Site(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/":
            data = b"""<!doctype html><title>Attachments</title>
            <style>body{margin:0} a{display:block;height:140px;background:#ddebfa}
            a+a{background:#e5f6de}</style>
            <div style="height:140px"></div>
            <a href="/valid.bin">Valid CRC</a><a href="/bad.bin">Bad CRC</a>"""
            self.send_response(200)
            self.send_header("Content-Type", "text/html")
        elif self.path in self.server.release:
            self.server.paths.append(self.path)
            data = self.server.packed
            if self.path == "/bad.bin":
                data = data[:-8] + bytes([data[-8] ^ 1]) + data[-7:]
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header("Content-Disposition", f'attachment; filename="{self.path[1:]}"')
            self.send_header("Content-Encoding", "gzip")
        else:
            return self.send_error(404)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        if self.path in self.server.release:
            # Even on the old build, let the user choose a destination before
            # the last bytes arrive and the decoder reports its result.
            self.wfile.write(data[:1024])
            if not self.server.release[self.path].wait(45):
                return
            data = data[1024:]
        self.wfile.write(data)


def exercise(args, disk, server):
    qmp = str(args.output / "qmp")
    args.netdev = f"user,id=n0,restrict=on,ipv6=off,guestfwd=tcp:10.0.2.100:8795-cmd:nc -N 127.0.0.1 {server.server_port}"
    results = []
    with linux_gui.boot(args, disk, fresh=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def click(x, y):
            mouse((x, y), "left-down", "left-up")

        click(513, 719)
        time.sleep(2)
        guest.key("ctrl-l")
        guest.enter("http://10.0.2.100:8795/")
        guest.wait(rb"nav done: tab=0 status=200", 30)
        time.sleep(1)
        for number, (path, release) in enumerate(server.release.items(), 1):
            click(380, 335 if number == 1 else 455)
            guest.wait(f"download {number} starts".encode(), 30)
            time.sleep(2)
            capture(guest, f"save-{number}")
            click(843, 636)
            release.set()
            result = guest.wait(f"download {number} ends: (?:Done|Failed|NoSpace|Cancelled)".encode(), 90)
            results.append(result.rsplit(b"ends: ", 1)[1])
            print(path, results[-1])
            time.sleep(1)
        click(866, 72)
        time.sleep(1)
        capture(guest, "list")
    check(server.paths == list(server.release), f"Unexpected downloads {server.paths}")
    check(results == [b"Done", b"Failed"], f"Unexpected outcomes {results}")


def main():
    cli = linux_gui.parser()
    cli.add_argument("--surf", type=Path, help="override only the Surf executable")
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
        server.packed = gzip.compress(bytes(range(256)) * (65 * 4096), mtime=0)
        server.release = {"/valid.bin": Event(), "/bad.bin": Event()}
        server.paths = []
        thread = Thread(target=server.serve_forever)
        thread.start()
        try:
            exercise(args, disk, server)
        finally:
            for release in server.release.values():
                release.set()
            server.shutdown()
            thread.join()
    print("PASS 65 MiB download and rejection of incorrect gzip CRC")


if __name__ == "__main__":
    main()
