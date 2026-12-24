#!/usr/bin/env python3
"""Notepad and Image Viewer print: Ctrl+P, a page range and two copies reach a
test printer on this machine, a picture follows. The guest has no other network.
Needs `nc`, `pdfinfo` and `pdftoppm`."""
import argparse
from http.server import HTTPServer
import os
from pathlib import Path
import subprocess
import sys
import threading

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "printing"))
from ipp_sink import Sink

# The first start of an app asks for access to files and printers.
STEPS = """
wait 5
key ret
wait 6
shot notepad
key ctrl-p
wait 4
click 597 318
text "1-2"
double 597 362
text 2
wait 1
shot dialog
click 667 578
wait 8
shot printed
click 542 726
wait 2
type "open /Users/Shared/Picture.png &"
wait 5
key ret
wait 6
key ctrl-p
wait 4
shot picture
key ret
wait 8
shot end
"""

cli = argparse.ArgumentParser(description=__doc__)
cli.add_argument("--base", type=Path, required=True)
cli.add_argument("--output", type=Path, required=True)
cli.add_argument("--file", action="append", default=[], help="SOURCE=TARGET, one more file for the guest")
args = cli.parse_args()
args.output.mkdir(parents=True)
os.environ["ANYOS_VM_PREVIEW_LABEL"] = "MXE/printing from apps"
steps, printer, text, picture = (args.output / n for n in ("steps.txt", "printer.conf", "Notes.txt", "Picture.png"))
steps.write_text(STEPS)
printer.write_text("ipp://10.0.2.100:631/pdf")
text.write_text("Grüße aus dem Editor – 100 €\n\tif (a != b) { return; }\n" + "".join(f"line {n} " + "word " * (n % 40) + "\n" for n in range(1, 151)))
image = Image.new("RGBA", (3000, 1500), (200, 30, 30, 255))
image.paste((0, 0, 0, 0), (1500, 0, 3000, 1500))  # The right half shows the paper.
image.save(picture)
Sink.keep = []
with HTTPServer(("127.0.0.1", 0), Sink) as server:
    threading.Thread(target=server.serve_forever, daemon=True).start()
    subprocess.run([
        sys.executable, HERE / "mxe_app.py", "--base", args.base, "--output", args.output / "guest", "--cpus", "4",
        *(v for f in [*args.file, f"{text}=/Users/Shared/Notes.txt", f"{picture}=/Users/Shared/Picture.png", f"{printer}=/System/etc/printer.conf"] for v in ("--file", f)),
        "--netdev", f"user,id=n0,restrict=on,guestfwd=tcp:10.0.2.100:631-cmd:nc -N 127.0.0.1 {server.server_port}",
        "--run", "open /Users/Shared/Notes.txt &", steps], check=True)
    server.shutdown()


def page(data, name):
    pdf = args.output / f"{name}.pdf"
    pdf.write_bytes(data)
    subprocess.run(["pdftoppm", "-r", "72", "-png", pdf, args.output / name], check=True)
    return subprocess.check_output(["pdfinfo", pdf], text=True), sorted(args.output.glob(f"{name}-*.png"))


assert len(Sink.keep) == 3 and Sink.keep[0] == Sink.keep[1], f"{len(Sink.keep)} documents instead of two equal ones and a picture"
info, pages = page(Sink.keep[0], "text")
assert "Notes.txt" in info and len(pages) == 2 and "595.28 x 841.89" in info, info
dark = [sum(v < 128 for v in Image.open(p).convert("L").tobytes()) for p in pages]
assert min(dark) > 1000, f"empty pages: {dark}"
info, pages = page(Sink.keep[2], "picture")
shown = Image.open(pages[0]).convert("RGB")
(w, h), red = shown.size, shown.getpixel((shown.width // 4 + 20, shown.height // 2))
assert red[0] > 180 and red[1] < 60 and shown.convert("L").getpixel((w * 3 // 4 - 20, h // 2)) > 250, red
print("PASS text and a picture printed")
