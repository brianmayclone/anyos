"""Check LXE name resolution across native volume changes on a private disk."""

from pathlib import Path
import subprocess
import tempfile

from common_base import DISK, ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    base = (ROOT / "current").resolve(strict=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        work = Path(work)
        disk = work / "test.qcow2"
        scratch = work / "scratch.img"
        with scratch.open("xb") as file:
            file.truncate(4 << 20)
        subprocess.run(["mkfs.exfat", "-L", "small", scratch], check=True)

        binary = work / "checkpaths"
        source = Path(__file__).with_name("linux_path_cache.c")
        subprocess.run(["cc", "-O2", "-static", source, "-o", binary], check=True)
        overlay(base, disk, [(binary, "/System/var/lxe/rootfs/opt/checkpaths")])
        if args.kernel:
            flat = work / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
            inject_esp_kernel(base / DISK, disk, flat)

        target = "/System/var/lxe/rootfs/mnt"
        probe = "lxe run --user /opt/checkpaths mount"
        with boot(args, disk, fresh=True, cpus=2, scratch_partition=scratch) as guest:
            # Write before the first miss. Creating the file after mounting
            # would independently invalidate the cache and mask the bug.
            guest.command("/System/bin/echo testcase > /Volumes/disk1/marker")
            guest.command("umount /Volumes/disk1")
            assert b"MOUNT_MISSING" in guest.command(probe)
            guest.command("mount -t fat /dev/sdb " + target)
            assert b"MOUNT_PRESENT" in guest.command(probe)
            guest.command("umount " + target)
            assert b"MOUNT_MISSING" in guest.command(probe)
            assert b"path probe passed" in guest.command("lxe run /opt/checkpaths")
            print("PASS native mount, unmount and LXE path cache")


if __name__ == "__main__":
    main()
