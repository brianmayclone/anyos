"""Measure the WXE MSI path with and without InstallShield component metadata."""
import json
from pathlib import Path
import re
import subprocess

from common_base import ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from run import check

DRIVE = "/System/var/wxe/drive_c/"
APP = DRIVE + "Program Files (x86)/MsiFeatures/"


def measure(data, expected, *, worker_count=1):
    starts = list(re.finditer(rb"\[(\d+)\] wxe spawn: '[^']+/msiexec\.exe' -> T(\d+) ", data))
    check(len(starts) == 1, "expected one msiexec start")
    start = starts[0]
    exits = {}
    for event in re.finditer(rb"\[(\d+)\] lxe exit: tid=(\d+) parent=(\d+) code=(-?\d+) ", data):
        exits.setdefault(event[2], []).append(event)
    ends = exits.get(start[2], [])
    check(len(ends) == 1 and int(ends[0][4]) == expected, "missing or unexpected msiexec exit")
    end = ends[0]
    # The outer launcher starts before msiexec. Count the worker starts
    # independently of their exits so a missing or failed exit cannot hide one.
    spawn = re.compile(rb"\[(\d+)\] spawn: '/System/bin/wxe' -> T(\d+) ")
    workers = list(spawn.finditer(data, start.end(), end.start()))
    check(0 < worker_count == len(workers) == len({w[2] for w in workers}),
          "unexpected worker starts")
    for worker in workers:
        events = exits.get(worker[2], [])
        check(len(events) == 1, "missing or duplicate worker exit")
        event = events[0]
        check(event[3] == start[2] and event[4] == b"0", "wrong worker parent or exit code")
        check(worker.end() <= event.start() < end.start(), "worker exit out of order")
        check(int(start[1]) <= int(worker[1]) <= int(event[1]) <= int(end[1]), "inconsistent guest clock")
    return int(workers[0][1]) - int(start[1]), int(end[1]) - int(start[1])


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    print(meta["commit"])
    out = args.output.resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    script = Path(__file__).with_name("build-msi-filter.sh")
    subprocess.run(["bash", script, out], check=True)
    disk = out / "run.qcow2"
    packages = [(path, DRIVE + path.name) for path in out.glob("*.msi")]
    overlay(base, disk, packages)
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .055
        guest.command("wxe setup", timeout=120)
        for name, operation, status in [("invalid", "i", 1620), ("plain", "i", 0),
                                        ("plain", "x", 0), ("plain", "x", 1605),
                                        ("valid", "i", 0), ("valid", "x", 0), ("valid", "x", 1605)]:
            command = f"wxe run c:/windows/syswow64/msiexec.exe /{operation} c:/{name}.msi /qn"
            if operation == "i":
                command += " PUBLIC_FLAG=1"
            data = guest.command(command, expected_status=status)
            launch, total = measure(data, status)
            for leaf, size in (("hello.txt", 5), ("shared.txt", 7), ("second.txt", 9)):
                prefix = (APP + leaf + " size=").encode()
                if operation == "i" and status == 0 and leaf != "second.txt":
                    check(prefix + str(size).encode() + b" " in data, f"missing payload {leaf}")
                else:
                    check(prefix not in data, f"unexpected writes to {leaf}")
            print(name, operation, status, "worker start ms", launch, "total ms", total)

        guest.command("sync")

    files = read(disk, [DRIVE + "valid.msi", APP + "hello.txt", APP + "second.txt", APP + "shared.txt",
                        APP + ".wxe-msi"])
    check(files == {DRIVE + "valid.msi": (out / "valid.msi").read_bytes()},
          "unexpected package or residual files")


if __name__ == "__main__":
    main()
