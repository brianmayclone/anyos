#!/usr/bin/env python3
"""Inkscape turns a drawing into PNG and PDF with its command, then a rectangle is drawn
and saved in its window. The results go to an FTP server of this computer. Takes the
options of mxe_app.py; --app is Inkscape.app, which is not part of the repository."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET

from PIL import Image

from ftp_files import Server

TOOL = "/Applications/Inkscape.app/Contents/MacOS/inkscape"
DRAWING = """<svg xmlns="http://www.w3.org/2000/svg" width="400" height="300" viewBox="0 0 400 300">
<defs><linearGradient id="g"><stop offset="0" stop-color="#ff0000"/><stop offset="1" stop-color="#0000ff"/></linearGradient></defs>
<rect width="400" height="300" fill="#ffffff"/><rect x="20" y="20" width="160" height="100" fill="url(#g)"/>
<circle cx="300" cy="80" r="50" fill="#00a000"/><text x="40" y="190" font-family="Inter" font-size="36" fill="#202020">Gr\u00fc\u00dfe</text></svg>
"""
# The first start translates the program.
STEPS = f"""
expect "made.pdf size=" 120
wait 4
type "mxe run {TOOL} $HOME/drawing.svg"
wait 60
shot open
click 54 38
wait 5
key 5
wait 3
key r
drag 400 420 480 480
wait 2
shot drawn
key ctrl-s
wait 4
key ctrl-q
wait 6
shot closed
type "ftp 10.0.2.100"
wait 3
type "put /Users/brian/made.png /made.png"
wait 3
type "put /Users/brian/made.pdf /made.pdf"
wait 3
type "put /Users/brian/drawing.svg /drawing.svg"
wait 3
type "bye"
wait 2
"""

with tempfile.TemporaryDirectory() as folder:
    folder = Path(folder)
    files = folder / "files"
    files.mkdir()
    (folder / "steps").write_text(STEPS)
    (folder / "drawing.svg").write_text(DRAWING, encoding="utf-8")
    server = Server(files)
    done = subprocess.run([sys.executable, Path(__file__).parent / "mxe_app.py", *sys.argv[1:], "--file", f"{folder}/drawing.svg=/Users/Shared/drawing.svg",
                           "--run", f"cd $HOME && cp /Users/Shared/drawing.svg drawing.svg && mxe run {TOOL} drawing.svg -o made.png && mxe run {TOOL} drawing.svg -o made.pdf",
                           "--netdev", server.netdev(), folder / "steps"], env={**os.environ, "ANYOS_VM_PREVIEW_LABEL": "MXE/Inkscape"})
    if done.returncode:
        raise SystemExit(done.returncode)
    subprocess.run(["pdftoppm", "-r", "96", "-png", "-singlefile", files / "made.pdf", folder / "page"], check=True)
    for name, picture in (("PNG", files / "made.png"), ("PDF", folder / "page.png")):
        p = Image.open(picture).convert("RGB")
        dark = sum(max(p.getpixel((x, y))) < 100 for x in range(40, 160) for y in range(160, 200))
        near = lambda at, want: all(abs(a - b) < 12 for a, b in zip(p.getpixel(at), want))
        if p.size != (400, 300) or not near((300, 80), (0, 160, 0)) or not near((100, 70), (128, 0, 128)) or not 300 < dark < 2000:
            raise SystemExit(f"{name} is wrong: {p.size}, {dark} dark points of text")
        print(f"PASS {name}, {dark} dark points of text", flush=True)
    boxes = [r for r in ET.parse(files / "drawing.svg").getroot().iter("{http://www.w3.org/2000/svg}rect")]
    if len(boxes) != 3 or not float(boxes[-1].get("width")) > 5:
        raise SystemExit(f"{len(boxes)} rectangles in the saved drawing")
    print("PASS the new rectangle was saved", flush=True)
