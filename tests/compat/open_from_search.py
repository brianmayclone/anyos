#!/usr/bin/env python3
"""Files that the quick search finds open, also without a program for them."""
import tempfile
import time
from pathlib import Path

from linux_gui import boot, parser
from run import check


def exercise(guest):
    def search(name):
        guest.key("alt-r")
        guest.wait(rb"first_present tid=.*size=580x64", 12)
        time.sleep(1)
        guest.enter(name)

    guest.open_terminal()
    time.sleep(1)
    guest.enter("echo one > zebrafile")
    guest.enter("echo two > zebranote.txt")
    guest.wait(rb"searchd: \d+ entries", 120)
    search("zebranote")
    guest.wait(rb"\[sessionhost/launch\] spawn path='/Applications/Notepad.app'", 15)
    guest.wait(rb"\[permdialog\] entering event loop", 12)
    time.sleep(.7)
    guest.key("esc")
    time.sleep(1)
    search("zebrafile")
    guest.wait(rb"\[sessionhost/launch\] spawn path='/Applications/Finder.app'", 15)
    # The window that asks for a program
    guest.wait(rb"create_window tid=\d+ win=\d+ size=380x420", 20)
    check(b"panicked" not in guest.log.read_bytes(), "a program ended unexpectedly")
    print("PASS found files open, files without a program ask for one")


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
