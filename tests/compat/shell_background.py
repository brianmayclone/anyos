#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check that Terminal starts each job before a single & in the background."""
from pathlib import Path
import re

from common_base import ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from run import check

TERMINAL = "Applications/Terminal.app/Terminal"
EXPECTED = {"/one": b"one", "/two": b"two", "/quoted": b"a&b"}


def overlap(guest, line, count):
    """The marker program must finish before any of the sleepers."""
    print(line, flush=True)
    guest.enter(line)
    spawn = rb"spawn: '/System/bin/sleep' -> T(\d+) "
    sleepers = []
    for _ in range(count):
        sleepers.append(re.search(spawn, guest.wait(spawn, 20))[1])
    if count == 2:
        # The trailing & must leave the prompt ready for another command.
        guest.enter("/System/bin/echo -n two > /two")
    def finished():
        log = guest.wait(guest.done.replace(b"code=0 ", rb"code=-?\d+ "), 30)
        match = re.search(guest.done.replace(rb"tid=\d+", rb"tid=(\d+)"), log)
        check(match, f"{line}: failed child {log[-150:]!r}")
        return match[1], log

    first, log = finished()
    echo = re.findall(rb"spawn: '/System/bin/echo' -> T(\d+) ", log)
    check(echo == [first], f"{line}: first exit {first}, expected echo {echo}")
    rest = [finished()[0] for _ in sleepers]
    check(sorted(rest) == sorted(sleepers), f"{line}: sleepers {sleepers}, exits {rest}")
    print("PASS echo before sleep", first, rest, flush=True)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--terminal", type=Path)
    cli.add_argument("--sh", type=Path)
    cli.add_argument("--anyui", type=Path, help="matching libanyui.so for older shared images")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    terminal = args.terminal or args.build / "sysroot" / TERMINAL
    files = [(terminal.resolve(strict=True), "/" + TERMINAL)]
    if args.anyui:
        files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
    expected = EXPECTED.copy()
    if args.sh:
        files.append((args.sh.resolve(strict=True), "/System/bin/sh"))
        expected["/script"] = b"script"
        expected["/value"] = b"one"
    disk = args.output / "test.qcow2"
    overlay(args.base, disk, files)
    try:
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.delay = .07
            guest.command("true && /System/bin/echo -n 'a&b' &> /quoted", expected_status=0)
            overlap(guest, "sleep 4 & /System/bin/echo -n one > /one 2>&1", 1)
            overlap(guest, "sleep 8 & sleep 8 &", 2)
            if args.sh:
                guest.command("sh -c 'sleep 2 & /System/bin/echo -n script > /script'", expected_status=0)
                guest.command("sh -c 'x=one& /System/bin/echo -n $x > /value'", expected_status=0)
            guest.command("sync", expected_status=0)
        saved = read(disk, expected)
        check(saved == expected, f"unexpected redirected output {saved!r}")
        print("PASS exact bytes", saved)
    finally:
        disk.unlink()


if __name__ == "__main__":
    main()
