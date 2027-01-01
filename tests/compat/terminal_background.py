#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check Terminal's built-in echo after & as UID 1000 on a clean desktop.

Inspect verify-builtin.png for 'done' and a fresh prompt below the command.
The second case also checks the bytes of a redirected echo after shutdown.
"""
from pathlib import Path
import re

from common_base import ROOT, overlay
from guest_files import entry_types, metadata, read
from linux_gui import boot, parser
from run import check
from shell_background import TERMINAL

OUTPUT = "/Users/brian/Documents/builtin.txt"


def builtin(guest, target=None):
    line = "sleep 5 & echo done" + (" > " + target if target else "")
    print(line, flush=True)
    guest.offset = guest.log.stat().st_size
    guest.enter(line)
    launch = rb"spawn: '/System/bin/sleep' -> T(\d+) "
    start = guest.wait(launch, 20)
    sleeper = re.search(launch, start)[1]
    if not target:
        guest.screenshot("builtin")
    # Use enter rather than command. Both children have the same parent and
    # either exit can arrive while the second line is being typed.
    guest.enter("id")
    done = guest.done.replace(rb"tid=\d+", rb"tid=(\d+)").replace(b"code=0 ", rb"code=(-?\d+) ")
    log = start + guest.wait(done, 20) + guest.wait(done, 20)
    marker = re.findall(rb"spawn: '/System/bin/id' -> T(\d+) ", log)
    check(len(marker) == 1 and marker[0] != sleeper, "expected one fresh id process")
    check(b"spawn: '/System/bin/echo'" not in log, "expected built-in echo")
    exits = re.findall(done, log)
    check(exits == [(marker[0], b"0"), (sleeper, b"0")], f"expected id before sleep, got {exits}")
    print("PASS id before sleep", exits, flush=True)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--terminal", type=Path)
    cli.add_argument("--anyui", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    terminal = args.terminal or args.build / "sysroot" / TERMINAL
    files = [(terminal.resolve(strict=True), "/" + TERMINAL)]
    if args.anyui:
        files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
    disk = args.output / "test.qcow2"
    overlay(args.base.resolve(strict=True), disk, files)
    try:
        check(entry_types(disk, [OUTPUT])[OUTPUT] is None, "test target already exists")
        with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
            guest.delay = .07
            guest.open_terminal()
            builtin(guest)
            builtin(guest, OUTPUT)
            guest.command("sync", expected_status=0)
        check(read(disk, [OUTPUT]).get(OUTPUT) == b"done\n", "unexpected built-in output")
        check(metadata(disk, [OUTPUT])[OUTPUT].uid == 1000, "unexpected file owner")
        print("PASS exact echo bytes and UID 1000")
    finally:
        disk.unlink()


if __name__ == "__main__":
    main()
