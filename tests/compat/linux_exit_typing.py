#!/usr/bin/env python3
"""Check that the first command after an LXE window exits reaches Terminal."""
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check


def exercise(guest, trial):
    guest.enter("lxe gui --user /opt/keyexit &")
    pattern = rb"linux execve: tid=(\d+) linux='/opt/keyexit'"
    tid = re.search(pattern, guest.wait(pattern, 30))[1]
    time.sleep(2)
    guest.screenshot(f"keyexit-{trial}")
    # Guest.wait sleeps for 200 ms, nearly the whole desktop reap interval.
    # Submit the next command as soon as the Linux client has exited.
    exited = re.compile(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(-?\d+) ")
    with guest.log.open("rb") as stream:
        stream.seek(guest.offset)
        guest.send("sendkey ret 30")
        deadline = time.monotonic() + 8
        data = b""
        while time.monotonic() < deadline:
            data += stream.read()
            done = exited.search(data)
            if done:
                check(done[1] == b"0", f"X11 client failed: {done[1]}")
                guest.enter("id")
                break
            time.sleep(.002)
        else:
            raise TimeoutError("X11 client did not exit on the test key")
    spawned = rb"spawn: '/System/bin/id' -> T(\d+) "
    log = guest.wait(spawned, 5)
    check(re.search(spawned, log[exited.search(log).end():]), "id started before client exit")
    command = re.search(spawned, log)[1]
    guest.wait(rb"lxe exit: tid=" + command + rb" parent=\d+ code=0 ", 5)
    print("PASS client", tid, "followed by id", command, flush=True)


def main():
    cli = parser()
    cli.add_argument("--compositor", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    with tempfile.TemporaryDirectory(dir=args.output) as folder:
        probe = Path(folder) / "keyexit"
        subprocess.run(["cc", "-O2", "-static", Path(__file__).with_name("linux_x11_exit.c"),
                        "-lxcb", "-lXau", "-lXdmcp", "-o", probe], check=True)
        changed = [(probe, "/System/var/lxe/rootfs/opt/keyexit")]
        if args.compositor:
            changed.append((args.compositor.resolve(strict=True), "/System/compositor/compositor"))
        disk = Path(folder) / "test.qcow2"
        overlay(ROOT / "current", disk, changed)
        with boot(args, disk, fresh=True, online=False, standard_user=True) as guest:
            guest.open_terminal()
            for trial in range(4):
                exercise(guest, trial)


if __name__ == "__main__":
    main()
