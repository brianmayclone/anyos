# SPDX-License-Identifier: MIT
"""Require a successful WXE result for the executable under test."""
import re

from run import check
from windows_apps import FAULT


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
    exits = list(re.finditer(rb"wxe run: process (\d+) exited with (\d+)\b", block))
    check(len(exits) == 1 and exits[0].start() >= setup.end()
          and exits[0].groups() == (setup[1], b"0"), "expected successful exit of installer")
    print(path, int(setup[1]), "exit 0", flush=True)
