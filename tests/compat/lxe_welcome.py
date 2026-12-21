#!/usr/bin/env python3
"""Exercise the on-demand LXE Manager as a stock unprivileged user.

Pass a fresh anyOS UEFI image. QEMU writes only to a temporary snapshot.
Requires the 1024x768 desktop and DE keymap. Full setup needs Debian mirrors.
"""
import argparse
from pathlib import Path
import tempfile
import time

from linux_gui import boot
from qmp_mouse import pointer
from run import check


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("image", type=Path)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--output", type=Path)
    parser.add_argument("--legacy-compositor", action="store_true",
                        help="expect a pre-#479 compositor and a current Manager")
    parser.add_argument("--launch-only", action="store_true",
                        help="stop after the manual launch, without downloading LXE")
    args = parser.parse_args()
    if args.output is None:
        args.output = Path(tempfile.mkdtemp(prefix="lxe-welcome-", dir="build"))
    else:
        args.output.mkdir(parents=True)
    print("Output", args.output, flush=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, online=not args.launch_only, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                if args.legacy_compositor:
                    guest.wait(rb"lxemanager: ignored legacy welcome request", 10)
                else:
                    check(b"LXE Manager.app' -> T" not in guest.log.read_bytes(),
                          "LXE Manager spawned automatically at login")
                check(b"lxemanager: ui ready" not in guest.log.read_bytes(),
                      "LXE Manager launched automatically at login")
                guest.screenshot("desktop")
                guest.key("alt-r")
                guest.wait(rb"\bsize=580x64\b")
                time.sleep(.2)
                guest.enter("lxe manager")
                guest.wait(rb"lxemanager: ui ready")
                time.sleep(.4)
                guest.screenshot("manager")
                if args.launch_only:
                    print("PASS: quiet login and manual LXE Manager launch", flush=True)
                    return
                mouse((634, 453), "left-down", "left-up")
                time.sleep(2)
                guest.screenshot("approval")
                mouse((622, 505), "left-down", "left-up")
                time.sleep(2)
                guest.screenshot("progress")
                mouse((634, 453), "left-down", "left-up")
                time.sleep(.6)
                guest.screenshot("details")
                output = guest.wait(rb"Setting up htop \(|\[ERROR\]\s+pkg:", 900)
                check(b"Setting up apt " in output and b"Setting up htop " in output,
                      "incomplete desktop bootstrap")
                for name in (b"gcc", b"libc6-dev", b"linux-libc-dev", b"make"):
                    check(b"Unpacking " + name + b" " not in output,
                          f"desktop setup pulled development package {name!r}")
                time.sleep(5)
                guest.screenshot("ready")
                mouse((634, 453), "left-down", "left-up")
            time.sleep(1)
            guest.open_terminal()
            check(b"apt " in guest.command("lxe run /usr/bin/apt --version"), "missing apt")
            check(b"htop " in guest.command("lxe run /usr/bin/htop --version"), "missing htop")
            guest.screenshot("versions")


if __name__ == "__main__":
    main()
