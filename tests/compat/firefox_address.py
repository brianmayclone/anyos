#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Type a URL in Firefox ESR as UID 1000 and check the bytes in Notepad.

Run with --nvme --output NEW_DIRECTORY on a 1024x768 DE guest. The first
boot installs Debian Firefox from the network. The second runs offline unless testing Store.
Review the startup, address and saved frames for focus. Prefix images
sample the display after HMP dispatch, before all keys necessarily render.
Each JSON event records key, host monotonic start and HMP duration in ns.
With --copy-load, check all 150 copies and at least one per key stream.
With --finder-load, paste a generated tree in Finder and type once at fixed
speed. With --store-load the second boot also needs Debian access. On the
stock test image with a passwordless test administrator, install Inkscape
from the Store and start the Finder paste when LXE begins unpacking it.
--gimp DMG uses the original disk image instead of the generated tree.
It checks concurrent bundle and package writes, not Store exit status.
"""
import json
import re
import tempfile
import time
from pathlib import Path
from unittest.mock import patch

import firefox_finder
import firefox_gimp
from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from qmp_mouse import SCREEN, pointer
from run import Guest, check

ADDRESS = "https://calibre-ebook.com/download_osx"
RESULT = "/Users/brian/Documents/addresses.txt"
CASES = ("fixed", "weighted", "frames")
SOURCE = "/System/bin/address-input.bin"
TARGET = "/Users/brian/Documents/address-copy.bin"
SCRIPT = "/System/bin/address-load.sh"
COPY_COUNT = 150


def verify_load(log, windows, parent):
    """Check the whole serial copy/sleep workload, including gaps between inputs."""
    children = list(re.finditer(rb"lxe exit: tid=(\d+) parent=" + parent + rb" code=(-?\d+) ", log))
    check(len(children) == COPY_COUNT * 2, "incomplete or unexpected copy script children")
    starts = {}
    for match in re.finditer(rb"spawn: '/System/bin/(cp|sleep)' -> T(\d+) ", log):
        starts.setdefault(match[2], []).append((match[1], match.end()))
    previous = 0
    seen = set()
    for i, child in enumerate(children):
        tid, status = child.groups()
        expected = b"sleep" if i % 2 else b"cp"
        check(status == b"0" and tid not in seen and len(starts.get(tid, [])) == 1,
              f"failed or ambiguous child at step {i + 1}")
        seen.add(tid)
        program, offset = starts[tid][0]
        check(program == expected and previous < offset <= child.start(), f"unexpected launch at step {i + 1}")
        previous = child.end()
    return verify_overlap(log, windows, parent)


def verify_overlap(log, windows, parent):
    """Count complete cp lifetimes inside the serial offsets of each key stream."""
    check(set(windows) == set(CASES), "missing typing interval")
    counts = {}
    previous = 0
    for case in CASES:
        start, end = windows[case]
        check(previous <= start < end <= len(log), f"invalid interval for {case}")
        previous = end
        launches = re.compile(rb"spawn: '/System/bin/cp' -> T(\d+) ").finditer(log, start, end)
        count = 0
        for launch in launches:
            exits = list(re.finditer(rb"lxe exit: tid=" + launch[1] + rb" parent=(\d+) code=(-?\d+) ", log))
            check(len(exits) == 1, f"ambiguous cp exit for {case}")
            result = exits[0]
            check(result.start() >= launch.end() and result.groups() == (parent, b"0"),
                  f"unexpected cp result for {case}")
            if result.end() <= end:
                count += 1
        check(count, f"no complete copy during {case}")
        counts[case] = count
    return counts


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


def exercise(guest, mouse, copy_load, finder_load=False, store_load=False, gimp=False):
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
    if finder_load:
        return firefox_finder.exercise(guest, mouse, Keyboard(guest, "fixed"), ADDRESS, RESULT, store_load, gimp)
    windows = {}
    if copy_load:
        guest.enter("sh " + SCRIPT + " &")
        shell = rb"spawn: '/System/bin/sh' -> T(\d+) "
        parent = re.search(shell, guest.wait(shell, 30))[1]
        guest.wait(rb"spawn: '/System/bin/cp' -> T\d+ ", 30)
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
        start = guest.log.stat().st_size
        keyboard.text(ADDRESS)
        windows[case] = (start, guest.log.stat().st_size)
        guest.log.with_name(case + ".json").write_text(json.dumps(keyboard.events))
        time.sleep(4)
        guest.screenshot(case)
        keys("ctrl-a", "ctrl-c", "alt-tab", "ctrl-end", "ret", "ctrl-v", "ctrl-s")
        guest.screenshot(case + "-saved")
        # Replace the clipboard with the full, labelled document before retrying.
        # A missing copy must not look like the preceding successful copy.
        if case != CASES[-1]:
            keys("ctrl-a", "ctrl-c", "alt-tab")
    if copy_load:
        # The load shell may have exited while the last document was saved.
        done = rb"lxe exit: tid=" + parent + rb" parent=\d+ code=(-?\d+) "
        guest.wait(done, 180)
        log = guest.log.read_bytes()
        check(re.findall(done, log) == [b"0"], "copy script failed")
        guest.log.with_name("copy-windows.json").write_text(json.dumps(
            {"parent": int(parent), "windows": windows}))
        print("Copies during typing", verify_load(log, windows, parent))
    guest.open_terminal()
    guest.command("sync", expected_status=0)


def verify(data):
    check(data == ("control" + ("\n" + ADDRESS) * len(CASES)).encode(),
          "unexpected address bytes or number of lines")
    print("All Firefox address copies match", CASES)


def install(args, disk):
    base = (ROOT / "current").resolve(strict=True)
    print(json.loads((base / "manifest.json").read_text())["commit"])
    files = []
    if args.gimp:
        files = firefox_gimp.fixture(args.gimp)
    elif args.finder_load:
        files = firefox_finder.fixtures(args.output)
    if args.copy_load:
        source = args.output / "input.bin"
        source.write_bytes(bytes(range(256)) * 4096)
        script = args.output / "load.sh"
        script.write_text((f"/System/bin/cp {SOURCE} {TARGET} || exit 1\n"
                           "/System/bin/sleep 0.5\n") * COPY_COUNT)
        files = [(source, SOURCE), (script, SCRIPT)]
    overlay(base, disk, files)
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
    cli = parser()
    load = cli.add_mutually_exclusive_group()
    load.add_argument("--finder-load", action="store_true", help="paste a generated tree with Finder while typing once")
    load.add_argument("--copy-load", action="store_true", help="copy 1 MiB repeatedly while typing")
    load.add_argument("--store-load", action="store_true", help="install Inkscape via Store during Finder test")
    load.add_argument("--gimp", metavar="DMG", type=Path,
                      help="install GIMP 3.2.8 ARM64 from Finder while Store unpacks Inkscape")
    args = cli.parse_args()
    args.store_load |= bool(args.gimp)
    args.finder_load |= args.store_load
    args.output = args.output.resolve()
    check(SCREEN == (1024, 768), "requires the default desktop")
    args.output.mkdir(parents=True)
    disk = args.output / "linux.qcow2"
    install(args, disk)
    outputs = [RESULT, TARGET] if args.copy_load else [RESULT]
    check(all(kind is None for kind in entry_types(disk, outputs).values()), "output file already exists")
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
        with boot(args, disk, fresh=False, standard_user=True, cpus=3, qmp=qmp, online=args.store_load) as guest:
            with pointer(guest, qmp) as mouse:
                paths = exercise(guest, mouse, args.copy_load, args.finder_load, args.store_load, bool(args.gimp))
    if args.finder_load and not args.gimp:
        firefox_finder.verify(disk, args.output, paths)
    data = read(disk, outputs)
    disk.unlink()
    if args.copy_load:
        check(data.get(TARGET) == (args.output / "input.bin").read_bytes(), "copy mismatch")
    if args.gimp:
        firefox_gimp.workload((args.output / "verify.log").read_bytes(), *paths)
    if args.finder_load:
        check(data.get(RESULT) == ADDRESS.encode(), "unexpected Firefox address")
        print("PASS exact address during Finder copy")
    else:
        verify(data[RESULT])


if __name__ == "__main__":
    main()
