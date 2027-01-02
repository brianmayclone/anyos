"""Install local Debian fixtures offline and check their recorded architecture."""
import json
from pathlib import Path
import tempfile

from common_base import ROOT, overlay
from linux_gui import boot, parser
from lxe_package_trust import package
from run import check


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    print(json.loads((base / "manifest.json").read_text())["commit"])
    binary = (args.build / "sysroot/System/bin/lxe").resolve(strict=True)
    with tempfile.TemporaryDirectory() as folder:
        work = Path(folder)
        disk = work / "test.qcow2"
        cases = [
            ("upperprobe", "upperprobe_1_all.DEB"),
            ("mixedprobe", "mixedprobe_1_all.Deb"),
            ("plainprobe", "probe.deb"),
            ("renamedprobe", "download_copy.Deb"),
            ("misnamedprobe", "misnamedprobe_1_amd64.deb"),
        ]
        files = [(binary, "/System/bin/lxe")]
        for name, filename in cases:
            archive, _ = package(work, name)
            files.append((archive, f"/{filename}"))
        overlay(base, disk, files)
        with boot(args, disk, fresh=True, online=False) as guest:
            def check_status(name, filename):
                status = guest.command(f"lxe run /usr/bin/dpkg-query -s {name}").splitlines()
                check(f"Package: {name}".encode() in status, "missing package record")
                check(b"Architecture: all" in status, f"wrong architecture for {filename}")

            for name, filename in cases:
                guest.command(f"lxe pkg install-for {name} /{filename}", timeout=90)
                check_status(name, filename)
                payload = guest.command(f"/System/bin/cat /System/var/lxe/rootfs/opt/{name}")
                check(name.encode() in payload, f"missing payload for {filename}")
                print(f"PASS {filename} installed with architecture all")

            # Only the private overlay is changed. Shell startup reconstructs
            # dpkg status from the installation records.
            db = "/System/var/lxe/rootfs/var/lib/dpkg/status"
            guest.command(f"/System/bin/mv {db} {db}.before-test")
            guest.command("lxe shell -c true", timeout=90)
            for name, filename in cases:
                check_status(name, filename)
            print("PASS rebuilt package records preserve the declared architecture")


if __name__ == "__main__":
    main()
