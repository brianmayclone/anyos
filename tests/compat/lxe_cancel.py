"""Check libc cancellation and KDE's device monitor in isolated LXE boots.

Compile linux_cancel.c as documented there, then run
python3 tests/compat/lxe_cancel.py ./cancel --output build/lxe-cancel
"""

from pathlib import Path
import subprocess

from common_base import ROOT, DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check


def main():
    cli = parser()
    cli.add_argument("binary", type=Path)
    args = cli.parse_args()
    if args.image:
        cli.error("requires a fresh shared LXE image")
    base = (ROOT / "current").resolve(strict=True)
    out = args.output.resolve()
    out.mkdir(parents=True)
    args.output = out
    disk = out / "test.qcow2"
    files = [(args.binary.resolve(strict=True), "/System/var/lxe/rootfs/opt/cancel")]
    if args.kernel:
        flat = out / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, flat)
    args.persistent_overlay = True
    with boot(args, disk, install=True, fresh=True) as guest:
        guest.command("lxe apt install -y libusbmuxd6 libgcc-s1", 300)
    args.persistent_overlay = False
    failures = []
    for mode, marker in (("timeout", b"PASS ordinary pselect timeout"),
                         ("cancel", b"PASS cancelled pselect"),
                         ("monitor", b"PASS device monitor stopped")):
        args.output = out / mode
        args.output.mkdir()
        with boot(args, disk) as guest:
            try:
                log = guest.command("lxe run --user /opt/cancel " + mode, 20)
                check(marker in log, f"{mode} did not complete successfully")
                print(marker.decode(), flush=True)
            except TimeoutError:
                failures.append(mode)
    check(not failures, f"hung during shutdown: {failures}")


if __name__ == "__main__":
    main()
