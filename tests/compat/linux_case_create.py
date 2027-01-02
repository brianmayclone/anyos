"""A Linux program makes files that differ only in letter case. They are still there after a restart."""
from pathlib import Path
import subprocess

from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from run import check


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    args.persistent_overlay = True
    probe = out / "linux_case_create"
    subprocess.run(["cc", "-static", "-O2", "-Wall", Path(__file__).with_name("linux_case_create.c"), "-o", probe], check=True)
    disk = out / "test.qcow2"
    files = [(probe, "/System/var/lxe/rootfs/opt/linux_case_create")]
    if args.kernel:
        flat = out / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        files.append((flat, "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel((base / "anyos-uefi.img").resolve(), disk, flat)
    for run in ("", " again"):
        with boot(args, disk, fresh=True, online=False) as guest:
            guest.passes(b"linux_case_create: PASS", f"lxe run /opt/linux_case_create /opt{run}", "names in other letters" + run)
            guest.command("sync")
            check(not guest.failures, "\n".join(guest.failures))
    print("PASS files that a program makes in other letters")


if __name__ == "__main__":
    main()
