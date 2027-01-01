"""Install, replace and remove distinct samples in both WXE program folders."""
import json
from pathlib import Path
import re
import shutil
import subprocess

from common_base import ROOT, overlay
from guest_files import entry_types, read
from linux_gui import boot, parser
from run import check
from windows_nsis_probe import DRIVE, SETUP


def setup(out, bits, label):
    directory = out / label
    directory.mkdir()
    source = Path(__file__).with_name("windows_nsis_probe.nsi")
    shutil.copyfile(source, directory / source.name)
    payload = (label + "\r\n").encode()
    (directory / "payload.bin").write_bytes(payload)
    subprocess.run(["makensis", "-V2", f"-DPROGRAM_FOLDER={bits}", source.name],
                   cwd=directory, check=True)
    return (directory / SETUP, DRIVE + label + ".exe"), payload


def run(guest, path):
    guest.enter("wxe run -- " + path)
    log = guest.finish_windows(0, 90)
    check(b"wxe spawn: '" + path.encode() + b"' -> T" in log, f"wrong executable for {path}")
    return log


def remove(guest, folder):
    log = run(guest, folder + "/remove.exe")
    workers = re.findall(rb"/Un\.exe' -> T(\d+) ", log)
    check(len(workers) == 1, f"expected one removal worker for {folder}")
    done = rb"lxe exit: tid=" + workers[0] + rb" parent=\d+ code=(\d+) "
    match = re.search(done, log) or re.search(done, guest.wait(done, timeout=60))
    check(match and match[1] == b"0", f"removal worker failed for {folder}")


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--wxe", type=Path)
    args = cli.parse_args()
    base = args.base.resolve(strict=True)
    meta = json.loads((base / "manifest.json").read_text())
    check(meta["flavor"] == "clean", "use a fresh clean baseline")
    out = args.output = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    files, samples = [], {}
    for bits, label in [(32, "old"), (32, "replacement"), (64, "native")]:
        package, samples[label] = setup(out, bits, label)
        files.append(package)
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    print("Guest base", meta["commit"])
    disk = out / "run.qcow2"
    overlay(base, disk, files)
    args.persistent_overlay = True
    legacy = DRIVE + "Program Files (x86)/NsProbe"
    native = DRIVE + "Program Files/NsProbe"
    expected = {}

    def capture(folder, label, name):
        path = "/" + name + ".bin"
        guest.command(f"cp '{folder}/sample.txt' {path}", expected_status=0)
        expected[path] = samples[label]

    with boot(args, disk, qmp=str(out / "qmp"), fresh=True, online=False, cpus=4) as guest:
        guest.delay = .1
        guest.command("wxe setup", timeout=120, expected_status=0)
        run(guest, DRIVE + "old.exe")
        capture(legacy, "old", "first")
        run(guest, DRIVE + "replacement.exe")
        capture(legacy, "replacement", "updated")
        run(guest, DRIVE + "native.exe")
        capture(native, "native", "second")
        capture(legacy, "replacement", "coexist")
        remove(guest, legacy)
        capture(native, "native", "survivor")
        remove(guest, native)
        guest.command("sync", expected_status=0)
    check(read(disk, list(expected)) == expected, "sample mismatch after upgrade or removal")
    paths = entry_types(disk, [legacy, native])
    check(paths == {legacy: None, native: None}, f"installation directories remain: {paths}")
    print("Verified five samples and removal of both directories")


if __name__ == "__main__":
    main()
