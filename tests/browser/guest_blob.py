#!/usr/bin/env python3
"""Check that Surf renders a fetched WebP via a local Blob URL exactly once."""
import argparse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from io import BytesIO
from pathlib import Path
from threading import Thread
import time

from PIL import Image
from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay

COLOR = (19, 201, 111)
PAGE = b"""<!doctype html><body>
<div id="test" style="width:160px;height:120px;background-color:red"></div>
<script>
fetch('/asset.webp').then(r => r.blob()).then(b => {
    const url = URL.createObjectURL(b);
    document.getElementById('test').style.backgroundImage = 'url(' + url + ')';
});
</script></body>"""


def exercise(args):
    asset = BytesIO()
    Image.new("RGB", (160, 120), COLOR).save(asset, "WEBP", lossless=True)
    requests = []

    class Handler(BaseHTTPRequestHandler):
        def do_GET(self):
            requests.append(self.path)
            if self.path == "/blob.html":
                body, mime = PAGE, "text/html"
            elif self.path == "/asset.webp":
                body, mime = asset.getvalue(), "image/webp"
            else:
                self.send_error(404)
                return
            self.send_response(200)
            self.send_header("Content-Type", mime)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

    disk = args.output / "guest.qcow2"
    overlay(ROOT / "current", disk, [(args.surf, "/Applications/Surf.app/Surf")])
    qmp = str(args.output / "qmp")
    with ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server:
        Thread(target=server.serve_forever, daemon=True).start()
        try:
            with boot(args, disk, fresh=True, online=True, standard_user=True, qmp=qmp) as guest, \
                    pointer(guest, qmp) as mouse:
                guest.open_terminal()
                enter(guest, "/Applications/Surf.app")
                time.sleep(2)
                mouse((395, 73), "left-down", "left-up")
                guest.key("ctrl-a")
                enter(guest, f"http://10.0.2.2:{server.server_port}/blob.html")
                for _ in range(12):
                    time.sleep(1)
                    capture(guest, "blob")
                    with Image.open(args.output / "blob.png") as frame:
                        count = sum(n for n, rgb in frame.convert("RGB").getcolors(1024 * 768) if rgb == COLOR)
                    if count >= 18000:
                        break
                print(requests, count)
                check(count >= 18000, "missing WebP pixels")
                check(requests.count("/asset.webp") == 1, "unexpected fetch count")
                check(not any("blob:" in path for path in requests), "object URL sent to server")
        finally:
            server.shutdown()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    exercise(args)
