#!/usr/bin/env python3
"""A Linux program shows a page with the service for web pages.

usage: web_view.py DISK OUTPUT
"""
import functools
import http.server
import subprocess
import sys
import tempfile
import threading
import time
import types
from pathlib import Path

from PIL import Image

import linux_gui
from run import check

HERE = Path(__file__).resolve().parent
ROOTFS = "/System/var/lxe/rootfs"


def edge_positions(row, edge):
    """Yield pixel-aligned RGB matches, including overlapping edges."""
    offset = 0
    while (start := row.find(edge, offset)) >= 0:
        x, remainder = divmod(start, 3)
        offset = (x + 1) * 3
        if not remainder:
            yield x


def clicked_button(screen):
    """Find the 200 × 60 button at 100% zoom, wherever the viewer opened."""
    rgb = screen.convert("RGB")
    green = (0, 255, 0)
    edge = bytes(green) * 200
    for y in range(rgb.height - 59):
        row = rgb.crop((0, y, rgb.width, y + 1)).tobytes()
        for x in edge_positions(row, edge):
            button = rgb.crop((x, y, x + 200, y + 60))
            if button.crop((0, 59, 200, 60)).tobytes() != edge:
                continue
            colors = {color: n for n, color in button.getcolors(12000)}
            if colors.get(green, 0) >= 10000 and colors.get((255, 255, 255), 0) >= 50:
                return True
    return False


def main():
    disk, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    args = types.SimpleNamespace(output=out, qemu="/usr/bin/qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd",
                                 host_gpu=None)
    with tempfile.TemporaryDirectory() as files:
        subprocess.run(["cc", "-static", "-O2", "-Wall", "-Wextra", "-Werror",
                        "-I", HERE.parents[1] / "libs/libwebwire/include", HERE / "web_view.c",
                        "-o", Path(files) / "page"], check=True)
        serve = functools.partial(http.server.SimpleHTTPRequestHandler, directory=files)
        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), serve)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        with linux_gui.boot(args, disk, fresh=True, online=True) as guest:
            guest.command(f"mkdir -p {ROOTFS}/opt")
            guest.command(f"wget -O {ROOTFS}/opt/page http://10.0.2.2:{server.server_port}/page")
            # A separate service exits when its last client leaves. The Linux
            # identity of root can use the service without writing to /opt.
            guest.enter("webview @userpage &")
            time.sleep(2)
            user = guest.command("lxe run --user /opt/page @userpage")
            # The client launcher and its background service are both children
            # of the shell. Either can exit first. Consume both before reuse.
            user += guest.wait(guest.done, 15)
            check(b"WEBVIEW_OK uid=59999 euid=59999" in user.splitlines(),
                  "WebView with the Linux identity of root")
            guest.enter("webview @page &")
            time.sleep(2)
            # A rejected connection must leave this same service available.
            denied = guest.command("lxe run /opt/page @page --expect-denied")
            check(b"WEBVIEW_DENIED uid=1000 euid=1000 EACCES" in denied.splitlines(),
                  "WebView should reject a different user")
            shown = guest.command("lxe run /opt/page @page /opt/page.bmp")
            shown += guest.wait(guest.done, 15)
            check(b"WEBVIEW_OK uid=0 euid=0" in shown.splitlines(), "WebView as root")
            time.sleep(2)
            guest.enter(f"open {ROOTFS}/opt/page.bmp")
            time.sleep(6)
            guest.allow()  # the first start of Image Viewer asks for access
            time.sleep(5)
            guest.screenshot("page")
            with Image.open(out / "verify-page.png") as screen:
                check(clicked_button(screen), "missing green button in the saved picture")
        server.shutdown()
    print("PASS a page for a Linux program")


if __name__ == "__main__":
    main()
