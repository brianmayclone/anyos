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
        cases = [("upperprobe", "DEB"), ("mixedprobe", "Deb")]
        files = [(binary, "/System/bin/lxe")]
        for name, suffix in cases:
            archive, _ = package(work, name)
            files.append((archive, f"/{name}_1_all.{suffix}"))
        overlay(base, disk, files)
        with boot(args, disk, fresh=True, online=False) as guest:
            for name, suffix in cases:
                guest.command(f"lxe pkg install-for {name} /{name}_1_all.{suffix}", timeout=90)
                status = guest.command(f"lxe run /usr/bin/dpkg-query -s {name}").splitlines()
                check(f"Package: {name}".encode() in status, "missing package record")
                check(b"Architecture: all" in status, f"wrong architecture for {suffix}")
                payload = guest.command(f"/System/bin/cat /System/var/lxe/rootfs/opt/{name}")
                check(name.encode() in payload, f"missing payload for {suffix}")
                print(f"PASS .{suffix} installed with architecture all")


if __name__ == "__main__":
    main()
