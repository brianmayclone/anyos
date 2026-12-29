"""Measure a silent NSIS setup in an offline guest with a fresh clean overlay."""
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess

from common_base import ROOT, overlay
from guest_files import read
from linux_gui import boot, parser
from run import check

DRIVE = "/System/var/wxe/drive_c/"
SETUP = "nsprobe.exe"
REMOVE = "NsProbe/remove.exe"


def process(log, suffix):
    starts = re.findall(rb"\[(\d+)\] wxe spawn: '[^'\r\n]*/" + re.escape(suffix.encode())
                        + rb"' -> T(\d+) ", log)
    check(len(starts) == 1, f"expected one start of {suffix}, got {starts}")
    start, tid = starts[0]
    end = re.findall(rb"\[(\d+)\] lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) ", log)
    check(len(end) == 1 and end[0][1] == b"0", f"{suffix} exit: {end}")
    return int(start), int(end[0][0])


def timings(log, records):
    setup, installed = process(log, SETUP)
    remove, launcher_end = process(log, REMOVE)
    child, removed = process(log, "Un.exe")
    entries = [line.split() for line in records.decode("ascii").splitlines()]
    check([name for name, _ in entries] == "init install installed uninit remove removed".split(),
          f"unexpected NSIS phases: {entries}")
    init, begin, end, uninit, delete, deleted = [int(value) for _, value in entries]
    stamps = [setup, init, begin, end, installed, remove, child, uninit, delete, deleted, removed]
    check(stamps == sorted(stamps), f"inconsistent guest times: {stamps}")
    return {"start_to_init": init - setup, "install_section": end - begin,
            "setup_total": installed - setup, "uninstall_to_init": uninit - remove,
            "delete_section": deleted - delete, "uninstall_total": max(removed, launcher_end) - remove}


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--binary", action="store_true", help="install a reproducible 1 MiB binary sample")
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    source = Path(__file__).with_suffix(".nsi")
    shutil.copyfile(source, out / source.name)
    payload = (hashlib.shake_256(b"anyOS NSIS test").digest(1 << 20)
               if args.binary else source.read_bytes())
    (out / "payload.bin").write_bytes(payload)
    subprocess.run(["makensis", "-V2", source.name], cwd=out, check=True)
    exe = out / SETUP
    print(meta["commit"], hashlib.sha256(exe.read_bytes()).hexdigest())
    disk = out / "run.qcow2"
    overlay(base, disk, [(exe, DRIVE + SETUP)])
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .07
        guest.command("wxe setup", timeout=120)
        guest.command("wxe run " + DRIVE + SETUP, expected_status=0)
        # Keep a copy outside the install directory for verification after shutdown.
        guest.command("cp " + DRIVE + "NsProbe/sample.txt /ns-copy.bin", expected_status=0)
        data = guest.command("wxe run " + DRIVE + REMOVE, expected_status=0)
        # The launcher can exit while the temporary uninstaller is still running.
        worker = re.search(rb"/Un\.exe' -> T(\d+) ", data)
        check(worker, "no temporary uninstaller")
        done = rb"lxe exit: tid=" + worker[1] + rb" parent=\d+ code=\d+ "
        if not re.search(done, data):
            guest.wait(done, timeout=30)
        guest.command("sync")

    marker = DRIVE + "ns-times.txt"
    files = read(disk, [marker, "/ns-copy.bin", DRIVE + "NsProbe/sample.txt", DRIVE + REMOVE])
    check(files.pop("/ns-copy.bin", None) == payload, "installed content differs from input")
    print("Verified payload", len(payload), hashlib.sha256(payload).hexdigest())
    check(set(files) == {marker}, f"missing timing file or incomplete removal: {list(files)}")
    (out / "times.txt").write_bytes(files[marker])
    print("Guest milliseconds", timings(guest.log.read_bytes(), files[marker]))


if __name__ == "__main__":
    main()
