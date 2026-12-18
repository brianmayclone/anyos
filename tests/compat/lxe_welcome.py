#!/usr/bin/env python3
"""Exercise the actual LXE welcome prompt as a stock unprivileged user.

Pass a fresh anyOS UEFI image. QEMU writes only to a temporary snapshot.
Requires the 1024x768 desktop, DE keymap and access to Debian mirrors.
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
    args = parser.parse_args()
    if args.output is None:
        args.output = Path(tempfile.mkdtemp(prefix="lxe-welcome-", dir="build"))
    else:
        args.output.mkdir(parents=True)
    print("Output", args.output, flush=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "qmp")
        with boot(args, args.image, fresh=True, online=True, qmp=qmp, standard_user=True) as guest:
            with pointer(guest, qmp) as mouse:
                guest.wait(rb"lxemanager: ui ready \(welcome=true\)")
                guest.screenshot("offer")
                mouse((920, 272), "left-down", "left-up")
                time.sleep(2)
                guest.screenshot("approval")
                mouse((622, 505), "left-down", "left-up")
                output = guest.wait(rb"Setting up make \(|\[ERROR\]\s+pkg:", 900)
                check(b"Setting up gcc-12-base " in output and b"Setting up gcc " in output
                      and b"Setting up make " in output, "incomplete GCC bootstrap")
                time.sleep(5)
                guest.screenshot("ready")
                mouse((920, 272), "left-down", "left-up")
            time.sleep(1)
            guest.open_terminal()
            check(b"apt " in guest.command("lxe run /usr/bin/apt --version"), "missing apt")
            check(b"gcc (Debian " in guest.command("lxe run /usr/bin/gcc --version"), "missing gcc")
            guest.screenshot("versions")


if __name__ == "__main__":
    main()
