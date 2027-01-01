#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Type a URL offline in Firefox ESR as UID 1000 and check the bytes in Notepad.

Run with --nvme --output NEW_DIRECTORY on a 1024x768 DE guest. The first
boot installs Debian Firefox from the network. The second runs offline.
Review the startup, address and saved frames for focus. Prefix images
sample the display after HMP dispatch, before all keys necessarily render.
Each JSON event records key, host monotonic start and HMP duration in ns.
"""
import json
import re
import tempfile
import time
from unittest.mock import patch

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from qmp_mouse import SCREEN, pointer
from run import Guest, check

ADDRESS = "https://calibre-ebook.com/download_osx"
RESULT = "/Users/brian/Documents/addresses.txt"
CASES = ("fixed", "weighted", "frames")


class Keyboard:
    """Reuse the German key map. Only the frames case interrupts the stream."""
    text = Guest.text

    def __init__(self, guest, case):
        self.guest = guest
        self.case = case
        self.events = []

    def key(self, key):
        start = time.monotonic_ns()
        response = self.guest.send("sendkey " + key + " 50")
        self.events.append((key, start, time.monotonic_ns() - start))
        check(b"invalid" not in response.lower(), f"monitor rejected {key}")
        if self.case == "frames" and len(self.events) in (4, 8):
            path = self.guest.log.with_name(f"prefix-{len(self.events)}.png")
            self.guest.send(f'screendump "{path}" -f png')
            check(path.is_file(), "missing prefix frame")
        time.sleep(.07 * (1 + key.count("-") if self.case == "weighted" else 1))


def exercise(guest, mouse):
    def keys(*names):
        for name in names:
            guest.key(name)
            time.sleep(.45)

    guest.open_terminal()
    guest.command("touch " + RESULT, expected_status=0)
    guest.enter("lxe gui firefox-esr about:blank")
    gui = rb"spawn: '/System/bin/lxegui' -> T(\d+) "
    browser = re.search(gui, guest.wait(gui, 60))[1]
    guest.wait(rb"first_present tid=" + browser + rb" win=\d+ size=[1-9]\d{2,}x[1-9]\d{2,}", 120)
    time.sleep(8)
    guest.screenshot("startup")
    keys("esc")
    guest.open_terminal()
    guest.enter("/Applications/Notepad.app/Notepad " + RESULT)
    spawn = rb"spawn: '/Applications/Notepad\.app/Notepad' -> T(\d+) "
    tid = re.search(spawn, guest.wait(spawn, 30))[1]
    guest.wait(rb"first_present tid=" + tid + rb" win=\d+ size=760x540", 30)
    time.sleep(1)
    mouse((500, 320), "left-down", "left-up")
    guest.text("control")
    keys("ctrl-a", "ctrl-c", "ctrl-s")
    guest.screenshot("control")
    mouse((90, 225), "left-down", "left-up")
    time.sleep(.8)
    for case in CASES:
        keys("ctrl-l", "backspace")
        keyboard = Keyboard(guest, case)
        keyboard.text(ADDRESS)
        guest.log.with_name(case + ".json").write_text(json.dumps(keyboard.events))
        time.sleep(4)
        guest.screenshot(case)
        keys("ctrl-a", "ctrl-c", "alt-tab", "ctrl-end", "ret", "ctrl-v", "ctrl-s")
        guest.screenshot(case + "-saved")
        # Replace the clipboard with the full, labelled document before retrying.
        # A missing copy must not look like the preceding successful copy.
        if case != CASES[-1]:
            keys("ctrl-a", "ctrl-c", "alt-tab")
    guest.open_terminal()
    guest.command("sync", expected_status=0)


def verify(data):
    check(data == ("control" + ("\n" + ADDRESS) * len(CASES)).encode(),
          "unexpected address bytes or number of lines")
    print("All Firefox address copies match", CASES)


def install(args, disk):
    base = (ROOT / "current").resolve(strict=True)
    print(json.loads((base / "manifest.json").read_text())["commit"])
    overlay(base, disk, [])
    with boot(args, disk, install=True, cpus=3) as guest:
        guest.command("lxe apt install -y firefox-esr", timeout=1200, expected_status=0)
        guest.command("lxe ldconfig", timeout=120, expected_status=0)
        out = guest.command("lxe run --user /usr/bin/firefox-esr --version", expected_status=0)
        version = re.search(rb"Mozilla Firefox [0-9.]+(?:esr)?", out)
        check(version, "missing Firefox version")
        print(version[0].decode())
        guest.command("sync", timeout=120, expected_status=0)
        time.sleep(3)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    check(SCREEN == (1024, 768), "requires the default desktop")
    args.output.mkdir(parents=True)
    disk = args.output / "linux.qcow2"
    install(args, disk)
    check(entry_types(disk, [RESULT])[RESULT] is None, "output file already exists")
    args.persistent_overlay = True
    args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
    ready = Guest.wait_login_ready

    def choose_standard(guest):
        # The install boot leaves the root account selected. Escape returns
        # to the picker with that account focused, so one Down selects UID 1000.
        ready(guest)
        time.sleep(1)
        guest.key("esc")
        time.sleep(1)
        guest.key("down")
        guest.key("right")

    with tempfile.TemporaryDirectory() as work, patch.object(Guest, "wait_login_ready", choose_standard):
        qmp = work + "/qmp"
        with boot(args, disk, fresh=False, standard_user=True, cpus=3, qmp=qmp) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse)
    data = read(disk, [RESULT])[RESULT]
    disk.unlink()
    verify(data)


if __name__ == "__main__":
    main()
