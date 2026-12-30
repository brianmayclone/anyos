# SPDX-License-Identifier: MIT
"""Require a successful WXE result for the executable under test."""
import json
import re

from run import check
from windows_apps import FAULT


def clean_base(path, expected):
    """Pin the resolved publication before staging any installer."""
    base = path.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean release image")
    commit = meta["commit"]
    print("Release base", commit, flush=True)
    if expected is not None:
        check(re.fullmatch(r"[a-f0-9]{10,40}", expected)
              and re.fullmatch(r"[a-f0-9]{40}", commit) and commit.startswith(expected),
              f"expected release {expected}, found {commit}")
    return base


def check_setup(block, path, *, report_spins=False):
    spins = 0
    for fault in re.finditer(FAULT + rb"|\[FATAL\]", block):
        check(report_spins and fault[0] == b"SPIN TIMEOUT", "guest diagnostic during installation")
        spins += 1
    if report_spins:
        print("SPIN TIMEOUT records", spins, flush=True)
    spawn = rb"wxe spawn: '" + re.escape(path.encode()) + rb"' -> T(\d+) \(pe32\+?,"
    starts = list(re.finditer(spawn, block))
    check(len(starts) == 1, "expected exactly one installer process")
    setup = starts[0]
    exits = list(re.finditer(rb"wxe run: process (\d+) exited with ([^\r\n]*)", block))
    check(len(exits) == 1 and exits[0].start() >= setup.end()
          and exits[0].groups() == (setup[1], b"0"), "expected successful exit of installer")
    # The kernel can log the PE exit on either side of the WXE status.
    # Guest.command returns through the shell child's code, mid-line.
    kernel = list(re.finditer(rb"lxe exit: tid=" + setup[1] + rb"\b([^\r\n]*)", block))
    check(len(kernel) == 1 and kernel[0].start() >= setup.end()
          and re.match(rb" parent=\d+ code=0 ", kernel[0][1]),
          "missing or conflicting installer kernel exit")
    print(path, int(setup[1]), "exit 0", flush=True)
