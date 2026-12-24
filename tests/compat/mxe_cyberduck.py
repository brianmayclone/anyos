#!/usr/bin/env python3
"""Cyberduck for macOS connects to an FTP server of this computer, lists a
folder, renames a file and downloads another. Takes the options of mxe_app.py; --app is the
folder of Cyberduck 9, which is not part of the repository."""
import hashlib
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

from ftp_files import Server

# Connect without a name, open and close the folder, rename a file by a slow
# click, download the other one by a double click, and compare it at the end:
# a gz file ends with the checksum and the size of what is in it.
STEPS = os.environ.get("STEPS") and Path(os.environ["STEPS"]).read_text() or r"""
expect "first_present tid=[0-9]+ win=[0-9]+ size=621x521" 90
wait 6
click 228 149
expect "create_window tid=[0-9]+ win=[0-9]+ size=520x" 30
wait 5
key 1 0 dot 0 dot 2 dot 1 0 0
wait 1
click 460 398
wait 1
click 710 550
expect "connecting to 10.0.2.100:2100" 40
wait 5
click 221 273
wait 4
shot folder
click 221 273
wait 1
click 264 293
wait 3
click 264 293
wait 3
key end x
key ret
expect "create_window tid=[0-9]+ win=[0-9]+ size=420x" 20
wait 2
key ret
wait 6
shot renamed
double 264 313
expect "create_window tid=[0-9]+ win=[0-9]+ size=500x220" 20
wait 8
shot loaded
key ctrl-q
wait 4
click 576 415
wait 5
shot quit
type "gzip -k /Users/brian/Desktop/sample.bin"
wait 2
type "tail -c 8 /Users/brian/Desktop/sample.bin.gz > /tmp/end"
wait 1
type "xxd /tmp/end"
expect "SUM" 20
"""
with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files = folder / "files"
    (files / "Pictures").mkdir(parents=True)
    data = b"".join(hashlib.sha256(b"%d" % i).digest() for i in range(8192))
    (files / "sample.bin").write_bytes(data)
    (files / "readme.txt").write_text("From the server\n")
    server = Server(files)
    (folder / "steps").write_text(STEPS.replace("SUM", " ?".join(f"{b:02x}" for b in struct.pack("<II", zlib.crc32(data), len(data)))))
    here = Path(__file__).parent
    done = subprocess.run([sys.executable, here / "mxe_app.py", *sys.argv[1:], "--netdev", server.netdev(), folder / "steps"],
                          env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Cyberduck"})
    print("asked:", *server.log, sep="\n  ")
    for command in ("RNTO /readme.txtx", "RETR /sample.bin"):
        if command not in server.log:
            raise SystemExit(f"the server was never asked for {command}")
    raise SystemExit(done.returncode)
