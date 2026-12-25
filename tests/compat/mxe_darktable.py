#!/usr/bin/env python3
"""darktable develops a photo: once with its command and once in the darkroom of its
window. The result of the command goes to an FTP server of this computer. Takes the
options of mxe_app.py; --app is darktable.app, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageStat

from ftp_files import Server

# The first start translates the program.
STEPS = r"""
expect "made.png size=" 100
wait 4
type "ftp 10.0.2.100"
wait 3
type "put /Users/brian/made.png /made.png"
wait 4
type "bye"
wait 2
type "mxe run /Applications/darktable.app/Contents/MacOS/darktable /Users/brian/photo.jpg"
wait 60
click 738 499
wait 3
click 54 38
wait 6
shot darkroom
click 836 370
wait 6
shot module
key ctrl-q
wait 8
shot closed
"""
TOOL = "mxe run /Applications/darktable.app/Contents/MacOS/darktable-cli"

with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files, photo = folder / "files", folder / "photo.jpg"
    files.mkdir()
    (folder / "steps").write_text(STEPS)
    subprocess.run(["ffmpeg", "-v", "error", "-f", "lavfi", "-i", "testsrc2=size=1200x800:rate=1", "-frames:v", "1", "-q:v", "2", photo], check=True)
    server = Server(files)
    done = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--file", f"{photo}=/Users/Shared/photo.jpg",
                           "--run", f"cd $HOME && cp /Users/Shared/photo.jpg photo.jpg && {TOOL} photo.jpg made.png --width 600",
                           "--netdev", server.netdev(), folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/darktable"})
    if done.returncode:
        raise SystemExit(done.returncode)
    if not (files / "made.png").exists():
        raise SystemExit("no picture arrived")
    made = Image.open(files / "made.png").convert("RGB")
    away = max(ImageStat.Stat(ImageChops.difference(made, Image.open(photo).convert("RGB").resize(made.size))).mean)
    print(f"{made.size[0]}x{made.size[1]}, {away:.1f} of 255 away from the photo", flush=True)
    if made.size != (600, 400) or away > 4:
        raise SystemExit("the photo has changed")
    print("PASS the developed photo", flush=True)
