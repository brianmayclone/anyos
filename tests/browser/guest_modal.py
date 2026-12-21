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
<button id="decline">Decline optional cookies</button>
</dialog>
<script>
var d=document.getElementById("consent");
document.getElementById("settings").addEventListener("click",function(){
    document.body.style.backgroundColor="#598277";
    d.showModal();
});
document.getElementById("decline").addEventListener("click",function(){
    d.close("decline");
});
d.showModal();
</script>"""


def exercise(args):
    disk = args.output / "guest.qcow2"
    page = args.output / "modal.html"
    page.write_text(PAGE)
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
        expect("declined", (91, 147, 171))
        mouse((535, 216), "left-down", "left-up")
        expect("reopened", (255, 238, 187))
        guest.key("esc")
        expect("dismissed", (89, 130, 119))
    print("PASS native modal blocks background, closes, reopens and handles Escape")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--surf", type=Path)
    parser.add_argument("--base", type=Path, default=ROOT / "current")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    exercise(args)
