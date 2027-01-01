#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Check background jobs in Terminal or on a text boot with --text-console PATH."""
from contextlib import nullcontext
from pathlib import Path
import re
from unittest.mock import patch

from common_base import DISK, ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check
from serial_log import stage_log_control
from windows_textmode import TextGuest

TERMINAL = "Applications/Terminal.app/Terminal"
EXPECTED = {"/one": b"one", "/two": b"two", "/quoted": b"a&b"}
BINARY = bytes(range(256)) * 257 + b"\x00\xffend"
OLD = b"old contents must be truncated"
# Echo must leave stdin untouched. dd consumes exactly one line that would
# otherwise be a valid shell command. The shell resumes at the next echo.
SCRIPT = (b"/System/bin/echo -n before > /before\n"
          b"/System/bin/dd bs=5 count=1 status=none > /taken\n"
          b"true\n"
          b"/System/bin/echo -n after > /after\n")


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


def redirected(guest, program, args, via_sh):
    """Wait for the foreground sleep even if its sibling finishes first."""
    line = f"/System/bin/{program} {args} & sleep 1"
    if via_sh:
        line = f"sh -c '{line}'"
    print(line, flush=True)
    guest.enter(line)
    shell = re.search(rb"parent=(\d+)", guest.done)[1]

    def spawned(name):
        pattern = rb"spawn: '/System/bin/" + name.encode() + rb"' -> T(\d+) "
        return re.search(pattern, guest.wait(pattern, 30))[1]

    parent = spawned("sh") if via_sh else shell
    worker = spawned(program)
    # A short echo can end even before sleep is spawned. Keep all records
    # from here so both exit orders are accepted.
    start = guest.offset
    sleeper = spawned("sleep")
    guest.offset = start
    pending = {worker: parent, sleeper: parent}
    if via_sh:
        pending[parent] = shell
    while pending:
        pattern = rb"lxe exit: tid=(" + b"|".join(pending) + rb") parent=(\d+) code=(-?\d+) "
        result = re.search(pattern, guest.wait(pattern, 30))
        tid, owner, code = result.groups()
        check(owner == pending[tid] and code == b"0", f"{line}: {result[0]!r}")
        del pending[tid]
    print("PASS child exits", parent, worker, sleeper, flush=True)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--terminal", type=Path)
    mode.add_argument("--text-console", type=Path)
    cli.add_argument("--sh", type=Path)
    cli.add_argument("--anyui", type=Path, help="matching libanyui.so for older shared images")
    args = cli.parse_args()
    if args.text_console and (args.anyui or args.host_gpu):
        cli.error("text mode uses neither libanyui nor a graphical desktop")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    args.persistent_overlay = True
    if args.text_console:
        tools = args.output / "System/bin"
        tools.mkdir(parents=True)
        stage_log_control(args.output, args.output, "loud", 1)
        files = [(args.text_console.resolve(strict=True), "/System/bin/textmode_console"),
                 (tools / "loud", "/System/bin/loud")]
    else:
        terminal = args.terminal or args.build / "sysroot" / TERMINAL
        files = [(terminal.resolve(strict=True), "/" + TERMINAL)]
    if args.anyui:
        files.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
    expected = EXPECTED.copy()
    source = args.output / "input"
    source.write_bytes(BINARY)
    files.append((source, "/input"))
    old = args.output / "old"
    old.write_bytes(OLD)
    suffixes = ("", "-sh") if args.sh else ("",)
    for suffix in suffixes:
        files.append((old, "/out" + suffix))
        expected["/out" + suffix] = b"neu"
        expected["/copy" + suffix] = BINARY
    if args.sh:
        files.append((args.sh.resolve(strict=True), "/System/bin/sh"))
        script = args.output / "commands"
        script.write_bytes(SCRIPT.replace(b"/taken\n", b"/taken\r\n"))
        files.append((script, "/commands"))
        foreground = args.output / "foreground"
        foreground.write_bytes(SCRIPT.replace(b"> /", b"> /fg-"))
        files.append((foreground, "/foreground"))
        for prefix in ("/", "/fg-"):
            expected.update({prefix + "before": b"before", prefix + "taken": b"true\n", prefix + "after": b"after"})
        expected["/script"] = b"script"
        expected["/value"] = b"one"
    disk = args.output / "test.qcow2"
    base = args.base.resolve(strict=True)
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    try:
        if args.kernel:
            inject_esp_kernel(base / DISK, disk, args.kernel.resolve(strict=True))
        for suffix in suffixes:
            target = "/out" + suffix
            check(read(disk, [target])[target] == OLD, f"missing old contents of {target}")
        login = patch("linux_gui.Guest", TextGuest) if args.text_console else nullcontext()
        with login, boot(args, disk, fresh=True, online=False) as guest:
            guest.delay = .07
            guest.command("true && /System/bin/echo -n 'a&b' &> /quoted", expected_status=0)
            overlap(guest, "sleep 4 & /System/bin/echo -n one > /one 2>&1", 1)
            overlap(guest, "sleep 8 & sleep 8 &", 2)
            if args.sh:
                guest.command("sh -c 'sleep 2 & /System/bin/echo -n script > /script'", expected_status=0)
                guest.command("sh -c 'x=one& /System/bin/echo -n $x > /value'", expected_status=0)
            for suffix in suffixes:
                redirected(guest, "echo", "-n neu > /out" + suffix, bool(suffix))
                redirected(guest, "cat", "< /input > /copy" + suffix, bool(suffix))
            if args.sh:
                redirected(guest, "sh", "< /commands", False)
                guest.command("sh < /foreground", expected_status=0)
            guest.command("sync", expected_status=0)
        saved = read(disk, expected)
        failed = [path for path, data in expected.items() if saved.get(path) != data]
        check(not failed, f"unexpected redirected output in {failed}")
        print("PASS exact bytes", {path: len(data) for path, data in saved.items()})
    finally:
        disk.unlink()


if __name__ == "__main__":
    main()
