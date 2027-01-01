#!/usr/bin/env python3
"""Check that the first command after an LXE window exits reaches Terminal."""
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, trial, mouse=None):
    mode = "button" if mouse else "key"
    guest.enter("lxe gui --user /opt/keyexit" + (" button" if mouse else "") + " &")
    pattern = rb"linux execve: tid=(\d+) linux='/opt/keyexit'"
    tid = re.search(pattern, guest.wait(pattern, 30))[1]
    time.sleep(2)
    guest.screenshot(f"keyexit-{mode}-{trial}")
    if mouse:
        # Centered 320x180 client on the stock 1024x768 desktop.
        mouse((366, 305))
    # Guest.wait sleeps for 200 ms, nearly the whole desktop reap interval.
    # Submit the next command as soon as the Linux client has exited.
    exited = re.compile(rb"lxe exit: tid=" + tid + rb" parent=(\d+) code=(-?\d+) ")
    with guest.log.open("rb") as stream:
        stream.seek(guest.offset)
        if mouse:
            # Do not sleep for the normal pointer delay after the click.
            delay = guest.delay
            try:
                guest.delay = 0
                mouse("left-down", "left-up")
            finally:
                guest.delay = delay
        else:
            guest.send("sendkey ret 30")
        deadline = time.monotonic() + 8
        data = b""
        while time.monotonic() < deadline:
            data += stream.read()
            done = exited.search(data)
            if done:
                check(done[2] == b"0", f"X11 client failed: {done[2]}")
                guest.enter("id")
                break
            time.sleep(.002)
        else:
            raise TimeoutError(f"X11 client did not exit on {mode}")
    spawned = rb"spawn: '/System/bin/id' -> T(\d+) "
    partial = rb"sys_spawn: FAILED path='/System/bin/d'"
    log = guest.wait(spawned + b"|" + partial, 8)
    end = exited.search(log)
    check(end, "command attempted before client exit")
    output = log[end.end():]
    if re.search(partial, output):
        print("FAIL", mode, "client", tid, "window owner", end[1], "received d instead of id", flush=True)
        return False
    command = re.search(spawned, output)[1]
    guest.wait(rb"lxe exit: tid=" + command + rb" parent=\d+ code=0 ", 5)
    print("PASS", mode, "client", tid, "followed by id", command, flush=True)
    return True


def main():
    cli = parser()
    cli.add_argument("--compositor", type=Path)
    cli.add_argument("--lxegui", type=Path)
    cli.add_argument("--anyui", type=Path, help="libanyui.so matching the supplied lxegui")
    cli.add_argument("--button", action="store_true", help="click the window close button instead of Enter")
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
        if args.lxegui:
            changed.append((args.lxegui.resolve(strict=True), "/System/bin/lxegui"))
        if args.anyui:
            changed.append((args.anyui.resolve(strict=True), "/Libraries/libanyui.so"))
        disk = Path(folder) / "test.qcow2"
        overlay(ROOT / "current", disk, changed)
        qmp = str(Path(folder) / "qmp")
        with boot(args, disk, fresh=True, online=False, standard_user=True, qmp=qmp) as guest, \
                pointer(guest, qmp, delay=0) as mouse:
            guest.open_terminal()
            results = [exercise(guest, trial, mouse if args.button else None) for trial in range(4)]
            check(all(results), f"first letter lost in {results.count(False)} of {len(results)} trials")


if __name__ == "__main__":
    main()
