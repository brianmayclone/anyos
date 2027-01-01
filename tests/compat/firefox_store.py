# SPDX-License-Identifier: MIT
"""Inkscape installation in the test account during a Finder paste."""
import re
import time

from run import check

UNPACK = rb"Unpacking inkscape \("
SETUP = rb"Setting up inkscape "


def launch(guest, mouse, *, open_terminal=True):
    """Use the English Store on the stock 1024x768 desktop with Linux first."""
    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(.5)

    guest.key("alt-r")
    guest.wait(rb"\bsize=580x64\b", 20)
    time.sleep(.3)
    guest.enter("app store")
    guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'", 30)
    guest.wait(rb"first_present tid=\d+ win=\d+ size=400x\d+", 30)
    guest.allow()
    guest.wait(rb"first_present tid=\d+ win=\d+ size=964x\d+", 30)
    time.sleep(1)
    click(125, 105)
    guest.text("inkscape")
    time.sleep(5)
    guest.screenshot("store-results")
    click(552, 209)
    time.sleep(1)
    guest.screenshot("store-details")
    click(896, 167)
    launch = rb"spawn: '/System/bin/lxe' -> T(\d+) "
    tid = re.search(launch, guest.wait(launch, 30))[1]
    time.sleep(2)
    guest.screenshot("store-request")
    click(620, 505)
    guest.wait(rb"LXE-PROGRESS fetch ", 180)
    if open_terminal:
        guest.open_terminal()
    return tid


def exit_pattern(tid):
    return rb"lxe exit: tid=" + re.escape(tid) + rb" parent=\d+ code=(-?\d+) "


def package_offsets(window):
    """First durable commit per Inkscape target, relative to the window."""
    files = {}
    for match in re.finditer(
        rb"\[exfat-commit\] path=(/System/var/lxe/rootfs/usr/[^\r\n\[]+?\.lxe-tmp) "
        rb"size=[1-9]\d* entry_dirty=true durable=true\r?\n", window):
        if re.search(rb"/(?:inkscape[./-]|org\.inkscape\.Inkscape[.-])", match[1]):
            files.setdefault(match[1], match.start())
    check(files, "no Inkscape package writes while typing")
    return files.values()


def verify(log, start, end, tid):
    """Count distinct LXE file markers while both typing and unpacking."""
    check(0 <= start < end <= len(log), "invalid typing offsets")
    unpack = list(re.finditer(UNPACK, log))
    setup = list(re.finditer(SETUP, log))
    exits = list(re.finditer(exit_pattern(tid), log))
    check(len(unpack) == len(setup) == len(exits) == 1, "ambiguous Inkscape installation")
    check(setup[0].end() <= exits[0].start() and exits[0][1] == b"0", "Inkscape setup failed")
    common = log[max(start, unpack[0].end()):min(end, setup[0].start())]
    count = len(package_offsets(common))
    check(re.search(rb"\[exfat-commit\] path=/users/brian/received/payload/[0-3]/(?:[0-2]\d|3[01])/"
                    rb"(?:[0-2]\d|3[01])\.bin size=131072 entry_dirty=true durable=true\r?\n",
                    common, re.I), "no Finder writes during the common interval")
    return count
