"""Time a trusted, interactive single-file Inno Setup fixture through child launch."""
import hashlib
import json
from pathlib import Path
import re
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from run import check
from windows_setup_frame import add_reference, launch

DRIVE = "/System/var/wxe/drive_c/"
LAUNCHER = rb"\[(\d+)\] wxe spawn: '/System/var/wxe/drive_c/startprobe\.exe' -> T(\d+) \((pe32\+?),"
CHILD = (rb"\[(\d+)\] wxe spawn: '[^'\r\n]+/Temp/is-[^/']+\.tmp/startprobe\.tmp'"
         rb" -> T(\d+) \((pe32\+?),")


def report(log):
    launches = re.findall(LAUNCHER, log)
    children = list(re.finditer(CHILD, log))
    check(len(launches) == len(children) == 1, "expected one launcher and one temporary setup process")
    start, parent, outer = launches[0]
    child_start, child, inner = children[0].groups()
    check(child != parent and int(child_start) >= int(start), "inconsistent setup process records")
    check(not re.search(rb"lxe exit: tid=" + child + rb" ", log[children[0].end():]),
          "setup ended during observation")
    print("Launcher", parent.decode(), outer.decode(), "temporary setup", child.decode(), inner.decode(),
          "guest ms to child", int(child_start) - int(start))


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--fixture", type=Path, required=True, help="trusted interactive test setup EXE")
    add_reference(cli)
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a clean baseline")
    source = args.fixture.resolve(strict=True)
    with source.open("rb") as stream:
        print(meta["commit"], hashlib.file_digest(stream, "sha256").hexdigest())
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    disk = out / "run.qcow2"
    overlay(base, disk, [(source, DRIVE + "startprobe.exe")])
    args.persistent_overlay = True
    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .07
        guest.command("wxe setup", timeout=120)
        launch(guest, "wxe run " + DRIVE + "startprobe.exe", args.reference)
        guest.wait(CHILD, timeout=45)
        # No keyboard or mouse input to the wizard. Inspect the screenshots separately.
        guest.screenshot("first")
        time.sleep(4)
        guest.screenshot("later")
        report(guest.log.read_bytes())


if __name__ == "__main__":
    main()
