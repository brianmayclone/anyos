"""One approval for LXE setup, a local Debian fixture and its declared dependency.

Run with a clean English test desktop, its passwordless test administrator,
dpkg-deb on the host and a network connection to the Debian mirrors.
With --check-package-name, reject a different expected name first, then
retry the same file with its actual package name in a separate invocation.
--store-mismatch requires Pillow and empty Downloads on a clean test desktop.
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


def store_mismatch(guest, mouse):
    from store_lxe import local_setup

    def click(x, y):
        mouse((x, y), "left-down", "left-up")
        time.sleep(.8)

    guest.enter('cp /probe.deb "$HOME/Downloads/local setup probe.deb"')
    guest.wait(rb"/Downloads/local setup probe\.deb size=[1-9]\d* entry_dirty=true durable=true", 15)
    guest.key("alt-r")
    guest.wait(rb"size=580x64")
    time.sleep(.4)
    guest.enter("app store")
    guest.wait(rb"PERM_NEEDED for '/Applications/App Store.app'")
    guest.wait(rb"first_present tid=\d+ win=\d+ size=400x\d+")
    guest.allow()
    guest.wait(rb"first_present tid=.*size=964x")
    time.sleep(2)
    local_setup(guest, click, "google chrome", install_dependencies=True, mismatch=True)


def main():
    cli = parser()
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--lxe", type=Path)
    cli.add_argument("--compositor", type=Path)
    mode = cli.add_mutually_exclusive_group()
    mode.add_argument("--store-mismatch", type=Path, metavar="STORE",
                      help="Inject a Store binary and select the generated fixture for Chrome")
    mode.add_argument("--check-package-name", action="store_true",
                      help="Exercise pkg install-for with a wrong and then a matching package name")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "LXE local package setup #2417")
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        # Only the complete path exists. Splitting at either space must fail.
        package = "/local setup probe.deb"
        files = [(fixture(work), "/probe.deb" if args.store_mismatch else package)]
        if args.store_mismatch:
            files.append((args.store_mismatch.resolve(), "/Applications/App Store.app/App Store"))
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
            if args.store_mismatch:
                store_mismatch(guest, mouse)
                return
            launch = rb"spawn: '/System/bin/lxe' -> T(\d+) "

            def install(operation, prefix=""):
                guest.enter(f"lxe --progress --with-setup pkg {operation} {package}")
                tid = re.search(launch, guest.wait(launch, 20))[1]
                time.sleep(2)
                guest.screenshot(prefix + "setup")
                mouse((620, 515), "left-down", "left-up")
                end = rb"lxe exit: tid=" + tid + rb" parent=\d+ code=(\d+) "
                result = guest.wait(end, 900)
                guest.screenshot(prefix + "result")
                return int(re.search(end, result)[1]), result

            if args.check_package_name:
                status, rejected = install("install-for wrong-probe", "mismatch-")
                check(status != 0 and b"lxe pkg: package name does not match" in rejected,
                      "expected rejection of a different Debian package name")
                check(not re.search(rb"(?:Unpacking|Setting up) (?:xzoom|setup-probe) ", rejected),
                      "package or dependency installation started before the name check")
                check(b"lxe pkg: installed " not in rejected, "local package installed despite mismatch")
                print("PASS wrong name rejected before installing xzoom or setup-probe", flush=True)
                status, result = install("install-for setup-probe")
            else:
                status, result = install("install")
            check(status == 0, "local setup failed")
            check(b"LXE-PROGRESS next 0 0" in result, "expected setup before local installation")
            check(b"Setting up xzoom " in result, "missing dependency")
            check(b"lxe pkg: installed 'setup-probe'" in result, "missing local package")
            expected = 2 if args.check_package_name else 1
            check(len(re.findall(launch, guest.log.read_bytes())) == expected, "unexpected LXE launch")
            print("PASS one approval for the successful setup, xzoom and the local package")


if __name__ == "__main__":
    main()
