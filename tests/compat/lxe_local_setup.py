"""One approval for LXE setup, a local Debian fixture and its declared dependency.

Run with a clean English test desktop, its passwordless test administrator,
dpkg-deb on the host and a network connection to the Debian mirrors.
"""
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def fixture(work):
    root = work / "fixture"
    (root / "DEBIAN").mkdir(parents=True)
    (root / "DEBIAN/control").write_text(
        "Package: setup-probe\nVersion: 1\nArchitecture: all\nDepends: xzoom\n"
        "Maintainer: Test <test@example.invalid>\nDescription: LXE setup probe\n"
        "Installed-Size: 1\n"
    )
    (root / "opt").mkdir()
    (root / "opt/setup-probe").write_text("installed\n")
    archive = work / "probe.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", root, archive], check=True)
    return archive


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--lxe", type=Path)
    cli.add_argument("--compositor", type=Path)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE local package setup #2417")
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        # Only the complete path exists. Splitting at either space must fail.
        package = "/local setup probe.deb"
        files = [(fixture(work), package)]
        if args.lxe:
            files.append((args.lxe.resolve(), "/System/bin/lxe"))
        if args.compositor:
            files.append((args.compositor.resolve(), "/System/compositor/compositor"))
        disk = args.output / "test.qcow2"
        overlay(args.base.resolve(), disk, files)
        qmp = str(work / "qmp")
        args.adjust_qemu = lambda cmd: cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]
        with boot(args, disk, online=True, fresh=True, qmp=qmp, standard_user=True) as guest, pointer(guest, qmp) as mouse:
            guest.open_terminal()
            guest.enter(f"lxe --progress --with-setup pkg install {package}")
            launch = rb"spawn: '/System/bin/lxe' -> T(\d+) "
            tid = re.search(launch, guest.wait(launch, 20))[1]
            time.sleep(2)
            guest.screenshot("setup")
            mouse((620, 515), "left-down", "left-up")
            end = rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) "
            result = guest.wait(end, 900)
            guest.screenshot("result")
            check(re.search(end, result)[1] == b"0", "local setup failed")
            check(b"LXE-PROGRESS next 0 0" in result, "expected first-time setup")
            check(b"Setting up xzoom " in result, "missing dependency")
            check(b"lxe pkg: installed 'setup-probe'" in result, "missing local package")
            check(len(re.findall(launch, guest.log.read_bytes())) == 1, "unexpected LXE launch")
            print("PASS one approval for setup, xzoom and the local package")


if __name__ == "__main__":
    main()
