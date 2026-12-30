"""Measure the WXE MSI path with and without InstallShield component metadata."""
import json
from pathlib import Path
import re
import subprocess

from common_base import DISK, ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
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
    cli.add_argument("--wxe", type=Path, help="override WXE only in the private overlay")
    cli.add_argument("--x64", action="store_true", help="use the System32 installer for the x86 packages")
    args = cli.parse_args()
    folder, abi = ("system32", "pe32+") if args.x64 else ("syswow64", "pe32")
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    print(meta["commit"])
    out = args.output.resolve()
    out.parent.mkdir(parents=True, exist_ok=True)
    script = Path(__file__).with_name("build-msi-filter.sh")
    subprocess.run(["bash", script, out], check=True)
    disk = out / "run.qcow2"
    changes = [(path, DRIVE + path.name) for path in out.glob("*.msi")]
    if args.wxe:
        changes.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    if args.kernel:
        kernel = args.kernel.resolve(strict=True)
        changes.append((kernel, "/System/kernel.bin"))
    overlay(base, disk, changes)
    if args.kernel:
        inject_esp_kernel(base / DISK, disk, kernel)
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .055
        guest.command("wxe setup", timeout=120)
        cases = [("invalid", "i", 1620), ("plain", "i", 0),
                 ("plain", "x", 0), ("plain", "x", 1605),
                 ("valid", "i", 0), ("valid", "x", 0), ("valid", "x", 1605)]
        for name, operation, status in cases:
            command = f"wxe run c:/windows/{folder}/msiexec.exe /{operation} c:/{name}.msi /qn"
            if operation == "i":
                command += " PUBLIC_FLAG=1"
            guest.command(command, expected_status=status)
        guest.command("sync")
        log = guest.log

    # The shell can return before the kernel prints the installer exit.
    # Split the completed serial log at installer starts, not shell exits.
    trace = log.read_bytes()
    starts = [m.start() for m in re.finditer(rb"\[\d+\] wxe spawn: '[^']+/msiexec\.exe' -> T\d+ ", trace)]
    check(len(starts) == len(cases), "unexpected number of MSI launches")
    for (name, operation, status), begin, end in zip(cases, starts, starts[1:] + [len(trace)]):
        data = trace[begin:end]
        launch, total = measure(data, status)
        engine = re.search(rb"wxe spawn: '[^']+/windows/([^/]+)/msiexec\.exe' -> T\d+ \(([^,]+),", data, re.I)
        check(engine and engine[1].lower() == folder.encode() and engine[2] == abi.encode(),
              "unexpected MSI engine path or architecture")
        for leaf, size in (("hello.txt", 5), ("shared.txt", 7), ("second.txt", 9)):
            prefix = (APP + leaf + " size=").encode()
            if operation == "i" and status == 0 and leaf != "second.txt":
                check(prefix + str(size).encode() + b" " in data, f"missing payload {leaf}")
            else:
                check(prefix not in data, f"unexpected writes to {leaf}")
        print(name, operation, status, "worker start ms", launch, "total ms", total)

    files = read(disk, [DRIVE + "valid.msi", APP + "hello.txt", APP + "second.txt", APP + "shared.txt",
                        APP + ".wxe-msi"])
    check(files == {DRIVE + "valid.msi": (out / "valid.msi").read_bytes()},
          "unexpected package or residual files")


if __name__ == "__main__":
    main()
