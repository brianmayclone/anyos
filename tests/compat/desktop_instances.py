#!/usr/bin/env python3
"""Verify bundle launch policy in a fresh 1024x768 English desktop snapshot."""
import re
import tempfile
import time
from pathlib import Path

from PIL import Image, ImageChops
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def exercise(guest, mouse, output):
    result = rb"\[sessionhost\] launch result requester_sub=\d+ tid=(\d+)"

    def launch(name):
        guest.key("alt-r")
        guest.wait(rb"first_present tid=.*size=580x64", 12)
        time.sleep(.65)
        guest.enter(name)
        log = guest.wait(rb"PERM_NEEDED for |" + result, 15)
        if b"PERM_NEEDED for " in log:
            guest.wait(rb"\[permdialog\] entering event loop", 12)
            time.sleep(.7)
            guest.key("ret")
            log = guest.wait(result, 15)
        tid = int(re.search(result, log)[1])
        check(0 < tid < 0xfffffffd, f"launch failed for {name}")
        print(name, tid, flush=True)
        time.sleep(1)
        return tid

    def sidebar(label):
        guest.screenshot(label)
        with Image.open(output / f"verify-{label}.png") as image:
            return image.convert("RGB").crop((44, 80, 196, 320))

    store = launch("app store")
    visible = sidebar("visible")
    mouse((64, 39), "left-down", "left-up")
    time.sleep(1)
    hidden = sidebar("minimized")
    check(ImageChops.difference(visible, hidden).getbbox(), "store did not minimize")
    check(launch("app store") == store, "new instance after minimize")
    check(not ImageChops.difference(visible, sidebar("restored")).getbbox(), "sidebar not restored")
    monitor = launch("activity monitor")
    check(launch("activity monitor") == monitor, "multiple activity monitors")
    check(launch("calculator") != launch("calculator"), "calculator should allow two windows")
    check(launch("app store") == store, "lost running store")
    guest.key("alt-f4")
    guest.wait(rb"lxe exit: tid=%d parent=\d+ code=0 " % store, 15)
    check(launch("app store") != store, "stale instance after exit")
    check(guest.log.read_bytes().count(b"spawn: '/Applications/App Store.app' -> T") == 2,
          "unexpected number of store launches")


if __name__ == "__main__":
    cli = parser()
    args = cli.parse_args()
    if not args.image:
        cli.error("provide --image containing the updated kernel and manifests")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, standard_user=True, qmp=qmp) as guest:
            with pointer(guest, qmp) as mouse:
                exercise(guest, mouse, args.output)
