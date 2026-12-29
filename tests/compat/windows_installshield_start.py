"""Observe the InstallShield 10.50 bootstrap from local BF2 demo media."""
import hashlib
import json
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check
from windows_setup_frame import add_reference, launch

DISC = "/System/var/wxe/drive_c/Disc/"
FILES = ("setup.exe", "setup.ini", "setup.inx", "setup.ibt", "engine32.cab",
         "data1.cab", "data1.hdr", "layout.bin", "Setup.bmp")
START = rb"\[(\d+)\] wxe spawn: '" + re.escape((DISC + "setup.exe").encode()) + rb"' -> T(\d+) \(pe32,"
SCRIPT = rb"\[(\d+)\] wxe file: open 'C:\\Disc\\setup\.inx' error 0\b"


def report(log):
    starts = list(re.finditer(START, log))
    check(len(starts) == 2, f"expected two PE32 setup starts, saw {len(starts)}")
    first, second = starts
    check(first[2] != second[2], "expected two distinct setup processes")
    script = re.search(SCRIPT, log[second.end():])
    check(script, "no successful open of the setup script")
    check(not re.search(rb"lxe exit: tid=" + second[2] + rb" ", log[second.end():]),
          "second setup process ended during observation")
    start = int(first[1])
    check(start <= int(second[1]) <= int(script[1]), "inconsistent guest times")
    print("Setup TIDs", first[2].decode(), second[2].decode(),
          "guest ms to second start", int(second[1]) - start,
          "guest ms to script open", int(script[1]) - start)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--media", type=Path, required=True, help="directory with the demo setup.exe")
    add_reference(cli)
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    print(meta["commit"])
    inputs = []
    for name in FILES:
        path = args.media.resolve(strict=True) / name
        check(path.is_file() and not path.is_symlink(), f"expected regular file {name}")
        with path.open("rb") as stream:
            print(name, hashlib.file_digest(stream, "sha256").hexdigest())
        inputs.append((path, DISC + name))

    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    disk = out / "run.qcow2"
    overlay(base, disk, inputs)
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .07
        guest.command("wxe setup", timeout=120)
        launch(guest, "wxe run " + DISC + "setup.exe", args.reference)
        for _ in range(2):
            guest.wait(START, timeout=60)
        guest.wait(SCRIPT, timeout=60)
        # Observe only. The game payload is deliberately absent.
        guest.screenshot("script")
        time.sleep(10)
        guest.screenshot("later")
        report(guest.log.read_bytes())


if __name__ == "__main__":
    main()
