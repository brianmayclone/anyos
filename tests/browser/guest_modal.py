#!/usr/bin/env python3
"""Exercise native modal dialogs with a real pointer and keyboard offline."""
import argparse
from pathlib import Path
import time

from PIL import Image

from guest_navigation import boot, capture, check, enter, pointer
from common_base import ROOT, overlay


PAGE = """<!doctype html><body style="background:#5b93ab">
<button id="settings" style="position:fixed;left:450px;top:80px;z-index:9999">Settings</button>
<dialog id="consent" style="position:fixed;left:100px;top:80px;width:300px;height:120px;
    background:#ffeebb;margin:0;padding:0">
%s
</dialog>
<script>
var d=document.getElementById("consent"), reopened=false;
document.getElementById("settings").addEventListener("click",function(){
    reopened=true;
    document.body.style.backgroundColor="#598277";
    d.showModal();
});
%s
d.showModal();
</script>"""

BUTTON = '<button id="decline" value="decline">Decline optional cookies</button>'
CLICK = """document.getElementById("decline").addEventListener("click",function(){
    d.close("decline");
});"""
FORM = '<form method="dialog" action="file:///System/invalid.html">' + BUTTON + '</form>'
CHOICE = """d.addEventListener("close",function(){
    if (d.returnValue==="decline" && !reopened) {
        document.body.style.backgroundColor="#7563ad";
    }
});"""


def exercise(args):
    disk = args.output / "guest.qcow2"
    page = args.output / "modal.html"
    page.write_text(PAGE % ((FORM, CHOICE) if args.form else (BUTTON, CLICK)))
    files = [(page, "/System/modal.html")]
    if args.surf:
        files.append((args.surf, "/Applications/Surf.app/Surf"))
    overlay(args.base, disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, standard_user=True, qmp=qmp, cpus=2) as guest, \
            pointer(guest, qmp) as mouse:
        def expect(name, color):
            mouse((700, 500))
            deadline = time.monotonic() + 6
            while True:
                time.sleep(.25)
                capture(guest, name)
                with Image.open(args.output / f"{name}.png") as frame:
                    actual = frame.convert("RGB").getpixel((260, 260))
                if actual == color:
                    return
                check(time.monotonic() < deadline, f"{name}: expected {color}, got {actual}")

        guest.open_terminal()
        enter(guest, "/Applications/Surf.app file:///System/modal.html")
        guest.wait(rb"loaded local file: /System/modal.html", 10)
        expect("visible", (255, 238, 187))
        mouse((535, 216), "left-down", "left-up")
        mouse((215, 216), "left-down", "left-up")
        expect("declined", (117, 99, 173) if args.form else (91, 147, 171))
        mouse((535, 216), "left-down", "left-up")
        expect("reopened", (255, 238, 187))
        guest.key("esc")
        expect("dismissed", (89, 130, 119))
    print("PASS native modal blocks background, closes, reopens and handles Escape")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--form", action="store_true", help="use a local dialog form")
    parser.add_argument("--base", type=Path, default=ROOT / "current")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    exercise(args)
