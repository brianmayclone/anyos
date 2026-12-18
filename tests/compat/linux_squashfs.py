"""Verify native and private LXE SquashFS mounts in an offline anyOS VM."""
import hashlib
from pathlib import Path
import shutil
import subprocess

from linux_gui import boot, parser, stage
from run import check

# Public amd64 hello-world revision 29 fixture. Do not redistribute it.
SAMPLE_SHA256 = "a14a4c44b085499d45f4182388b941fc9d5d87c5fe04f7405e087f52da61c407"

CORE_SHA256 = "61f30f9653cb4b7ee58263c185f428ad2f1f0f183cdc8f864e474a571fd44853"


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--sample", required=True, type=Path, help="hello-world_29.snap")
    cli.add_argument("--core", type=Path, help="optional amd64 core_17292.snap")
    args = cli.parse_args()
    if args.image:
        cli.error("Use a fresh image for the read-only mount test")
    if args.sample.stat().st_size != 20480 or hashlib.sha256(args.sample.read_bytes()).hexdigest() != SAMPLE_SHA256:
        cli.error("Expected the original amd64 hello-world revision 29 Snap")
    if args.core:
        with args.core.open("rb") as stream:
            if hashlib.file_digest(stream, "sha256").hexdigest() != CORE_SHA256:
                cli.error("Expected the original amd64 core revision 17292 Snap")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)

    def prepare(root, opt):
        (root / "mnt/snap").mkdir(parents=True, exist_ok=True)
        (opt.parent / "mnt").mkdir(parents=True, exist_ok=True)
        shutil.copyfile(args.sample, opt / "hello.snap")
        shutil.copyfile(args.sample, root / "hello.snap")
        tests = [("linux_squashfs.c", "probe"), ("linux_loopdev.c", "loop"),
                 ("linux_fdinfo.c", "fdinfo")]
        if args.core:
            shutil.copyfile(args.core, opt / "core.snap")
            tests.append(("linux_snap_base.c", "base"))
        for source, binary in tests:
            subprocess.run(["cc", "-static", "-O2", Path(__file__).with_name(source),
                            "-o", opt / binary], check=True)

    disk = stage(args, prepare)
    try:
        with boot(args, disk, online=False, fresh=True) as guest:
            if args.core:
                check(b"BASE_OK" in guest.command("lxe run /opt/base"), "base image failed")
            check(b"FDINFO_OK" in guest.command("lxe run /opt/fdinfo"), "mount ID discovery failed")
            check(b"SNAP_OK" in guest.command("lxe run /opt/probe"), "private mount failed")
            check(b"LOOP_OK" in guest.command("lxe run /opt/loop"), "loop device failure")
            guest.command("mount -t squashfs /hello.snap /mnt/snap")
            manifest = "cat /mnt/snap/meta/snap.yaml"
            check(b"name: hello-world" in guest.command(manifest), "manifest mismatch")
            guest.command("umount /mnt/snap")
            check(b"No such file" in guest.command(manifest), "covered file still visible")
            check(b"NAMESPACE PASS" in guest.command("lxe run /opt/testns"), "namespace regression")
    finally:
        disk.unlink(missing_ok=True)
    print("SquashFS native and LXE mounts passed")


if __name__ == "__main__":
    main()
