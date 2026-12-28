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

import linux_gui
from run import check

HERE = Path(__file__).resolve().parent
ROOTFS = "/System/var/lxe/rootfs"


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
            guest.enter("webview @page &")
            time.sleep(2)
            shown = guest.command("lxe run /opt/page @page /opt/page.bmp")
            check(b"WEBVIEW_OK" in shown, "the page of a program")
            time.sleep(2)
            guest.enter(f"open {ROOTFS}/opt/page.bmp")
            time.sleep(6)
            guest.key("ret")  # the first start of Image Viewer asks for access
            time.sleep(5)
            guest.screenshot("page")
        server.shutdown()
    print("PASS a page for a Linux program")


if __name__ == "__main__":
    main()
