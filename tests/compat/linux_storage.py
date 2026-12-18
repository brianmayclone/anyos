#!/usr/bin/env python3
"""Verify that cold LXE reads complete while the block worker shares a busy CPU."""
import subprocess

from linux_gui import HERE, boot, check, parser, stage


def prepare(root, opt):
    subprocess.run(["cc", "-static", "-O2", HERE / "linux_storage.c", "-o", opt / "diskwait"],
                   check=True)
    with (opt / "cold.bin").open("xb") as data:
        for i in range(64):
            data.seek(i * 256 * 1024)
            data.write(bytes([i + 1]))
        data.truncate(16 << 20)


def main():
    cli = parser()
    cli.description = __doc__
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, prepare)
    # Keep both CPU-bound children and the native storage worker on one CPU.
    # Spare cores can otherwise hide a priority inversion on the worker's CPU.
    with boot(args, disk, fresh=not args.image, cpus=1) as guest:
        output = guest.command("lxe run --user /opt/diskwait")
        check(b"COLD DISK PASS" in output, "cold reads stalled or returned wrong bytes")
        print("PASS cold reads under CPU contention")


if __name__ == "__main__":
    main()
