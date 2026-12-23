#!/usr/bin/env python3
"""Transmission for macOS downloads a file from a web server of this computer,
pauses it, quits and is asked for its list. Takes the options of mxe_app.py;
--app is the folder of Transmission 4, which is not part of the repository."""
import functools
import hashlib
import http.server
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading


def encode(x):
    if isinstance(x, int):
        return b"i%de" % x
    if isinstance(x, (bytes, str)):
        x = x.encode() if isinstance(x, str) else x
        return b"%d:%s" % (len(x), x)
    if isinstance(x, list):
        return b"l" + b"".join(map(encode, x)) + b"e"
    return b"d" + b"".join(encode(k) + encode(x[k]) for k in sorted(x)) + b"e"


class Files(http.server.SimpleHTTPRequestHandler):
    """Serves one part of a file, as web seeds are asked for."""
    asked = 0

    def do_GET(self):
        data = (Path(self.directory) / "sample.bin").read_bytes()
        first, last = (self.headers.get("Range", "bytes=0-").removeprefix("bytes=").split("-") + [""])[:2]
        part = data[int(first):int(last) + 1 if last else None]
        Files.asked += len(part)
        self.send_response(206)
        self.send_header("Content-Range", f"bytes {first}-{int(first) + len(part) - 1}/{len(data)}")
        self.send_header("Content-Length", str(len(part)))
        self.end_headers()
        self.wfile.write(part)

    def log_message(self, *_):
        pass


STEPS = r"""
wait 13
key ret
wait 2
click 727 650
wait 15
shot loaded
click 400 290
right 400 290
wait 1
shot menu
click 461 278
wait 1
shot paused
key ctrl-q
wait 6
shot quit
type "cp /Users/Shared/sample.bin /System/var/lxe/rootfs/tmp/sample.bin"
wait 1
type "lxe run /usr/bin/sha256sum /tmp/sample.bin"
wait 4
shot list
expect HASH
"""
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    data = b"".join(hashlib.sha256(b"%d" % i).digest() for i in range(65536))
    (folder / "sample.bin").write_bytes(data)
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), functools.partial(Files, directory=folder))
    threading.Thread(target=server.serve_forever, daemon=True).start()
    size = 1 << 17
    pieces = b"".join(hashlib.sha1(data[i:i + size]).digest() for i in range(0, len(data), size))
    # The guest reaches nothing but this server. With an IPv6 address, Transmission
    # binds its web client to it and cannot reach a source that only has IPv4.
    (folder / "sample.torrent").write_bytes(encode({
        "url-list": "http://10.0.2.100/sample.bin",
        "info": {"name": "sample.bin", "length": len(data), "piece length": size, "pieces": pieces, "private": 1}}))
    (folder / "steps").write_text(STEPS.replace("HASH", hashlib.sha256(data).hexdigest()))
    here = Path(__file__).parent
    done = subprocess.run([sys.executable, here / "mxe_app.py", *sys.argv[1:], "--netdev", "user,id=n0,restrict=on,ipv6=off,"
                              f"guestfwd=tcp:10.0.2.100:80-cmd:nc 127.0.0.1 {server.server_port}",
                           "--file", f"{folder}/sample.torrent=/Users/Shared/sample.torrent",
                           "--run", "mxe run /Applications/Transmission.app/Contents/MacOS/Transmission /Users/Shared/sample.torrent",
                           folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Transmission"})
    print(f"served {Files.asked} of {len(data)} bytes")
    raise SystemExit(done.returncode or Files.asked < len(data))
