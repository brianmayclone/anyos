#!/usr/bin/env python3
"""A renamed file stays selected in the Finder, so that Delete never hits another one."""
import tempfile
import time
from pathlib import Path

from linux_gui import boot, parser
from run import check


def exercise(guest):
    guest.open_terminal()
    guest.command("mkdir box")
    for name in ("bbb", "ccc"):
        guest.enter(f"echo {name} > box/{name}")
        time.sleep(.5)
    guest.command("open box")
    time.sleep(5)
    # Typing the first letters selects a file. Its new name puts it in the row
    # above, and the other file gets its old row.
    guest.key("c")
    time.sleep(1)
    guest.key("f2")
    time.sleep(1)
    guest.key("ctrl-a")
    guest.enter("aaa")
    time.sleep(2)
    guest.screenshot("renamed")
    guest.key("delete")
    guest.wait(rb"create_window tid=\d+ win=\d+ size=420x144", 15)
    time.sleep(1)
    guest.key("tab")
    guest.key("ret")
    time.sleep(3)
    guest.screenshot("deleted")
    guest.open_terminal()
    guest.command("cat box/bbb")
    guest.command("cat box/aaa", expected_status=1)
    check(b"panicked" not in guest.log.read_bytes(), "a program ended unexpectedly")
    print("PASS Delete after a new name takes the renamed file")


if __name__ == "__main__":
    cli = parser()
    args = cli.parse_args()
    if not args.image:
        cli.error("provide --image")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, standard_user=True, qmp=qmp) as guest:
            exercise(guest)
