#!/usr/bin/env python3
"""Switch a VM off and restart it while Linux programs write, then check its disk.

Each round starts linux_shutdown_load, ends the system with the terminal
command, waits for QEMU to exit, runs fsck.exfat on the system partition and
starts the same disk again to compare the data that was synced.
"""
import json
from pathlib import Path
import subprocess
import tempfile
import time

from linux_gui import HERE, boot, check, parser, stage

FOLDER = "/var/tmp/shutdown"


def prepare(root, opt):
    subprocess.run(["cc", "-O2", "-static", "-pthread", HERE / "linux_shutdown_load.c", "-o",
                    opt / "linux_shutdown_load"], check=True)


def fsck(disk):
    """Check the system partition of a disk that no VM uses."""
    with tempfile.TemporaryDirectory(dir=disk.parent) as work:
        raw, part = Path(work) / "disk.img", Path(work) / "system.img"
        subprocess.run(["qemu-img", "convert", "-O", "raw", disk, raw], check=True)
        table = json.loads(subprocess.check_output(["sfdisk", "--json", raw]))["partitiontable"]
        system = table["partitions"][1]
        subprocess.run(["dd", f"if={raw}", f"of={part}", "bs=1M", "iflag=skip_bytes,count_bytes",
                        f"skip={system['start'] * 512}", f"count={system['size'] * 512}",
                        "conv=sparse", "status=none"], check=True)
        result = subprocess.run(["fsck.exfat", "-n", part], capture_output=True, text=True)
        return result.returncode, (result.stdout + result.stderr).strip()


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--rounds", type=int, default=2, help="how often to test each of shutdown and reboot")
    cli.add_argument("--limit", type=int, default=30, help="seconds until the VM must have ended")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    args.persistent_overlay = True
    disk = stage(args, prepare)
    print("before:", fsck(disk), flush=True)
    failed = []
    for number in range(args.rounds * 2):
        action = ("shutdown", "reboot")[number % 2]
        with boot(args, disk, install=not number) as guest:
            if number:
                out = guest.command(f"lxe run /opt/linux_shutdown_load check {FOLDER}", 120)
                check(b"linux_shutdown_load: PASS" in out, "synced data is missing")
            out = guest.command(f"lxe run /opt/linux_shutdown_load start {FOLDER}", 60)
            check(b"linux_shutdown_load: STARTED" in out, "the load did not start")
            time.sleep(4 + number)
            began = time.monotonic()
            try:
                guest.enter(action)
            except OSError:
                pass  # The VM can end before the monitor answers.
            try:
                guest.process.wait(args.limit)
                ended = f"ended after {time.monotonic() - began:.1f} s"
            except subprocess.TimeoutExpired:
                guest.screenshot(f"{action}-{number}-hangs")
                ended = "still runs"
                failed.append(f"{action} {number}: {ended}")
            log = guest.log.read_bytes()
        (args.output / f"round-{number}.log").write_bytes(log)
        for text in (b"vfs: a file access does not end", b"PANIC", b"EXCEPTION:"):
            if text in log:
                failed.append(f"{action} {number}: {text.decode()}")
        status, report = fsck(disk)
        print(f"{action} {number}: {ended}, fsck.exfat {status}: {report.splitlines()[-1]}", flush=True)
        if status:
            failed.append(f"{action} {number}: {report}")
    with boot(args, disk) as guest:
        out = guest.command(f"lxe run /opt/linux_shutdown_load check {FOLDER}", 120)
        check(b"linux_shutdown_load: PASS" in out, "synced data is missing")
    check(not failed, "\n".join(failed))
    print("Shutdown and restart with busy Linux programs passed")


if __name__ == "__main__":
    main()
