"""Reject regular-file case collisions before extracting a cached LXE package."""
import hashlib
from pathlib import Path
import re
import subprocess

from common_base import ROOT, overlay
from linux_gui import boot, parser


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    cache = "/System/var/lxe/cache/bookworm"
    root = "/System/var/lxe/rootfs"
    binary = (args.build / "sysroot/System/bin/lxe").resolve(strict=True)
    contents = out / "fixture"
    (contents / "DEBIAN").mkdir(parents=True)
    control = ("Package: caseprobe\nVersion: 1\nArchitecture: all\n"
               "Maintainer: Test <test@example.invalid>\nDescription: case fixture\n"
               "Installed-Size: 8\n")
    (contents / "DEBIAN/control").write_text(control)
    (contents / "opt").mkdir()
    (contents / "opt/early").write_text("new payload")
    target = "usr/share/caseprobe/include"
    (contents / target).mkdir(parents=True)
    (contents / target / "Xpaint.h").write_bytes(b"A" * 623)
    (contents / target / "xpaint.h").write_bytes(b"B" * 4490)
    archive = out / "caseprobe.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", contents, archive], check=True)
    data = archive.read_bytes()
    source = (Path(__file__).parents[2] / "libs/liblxecore/src/config.rs").read_text()
    required = re.search(r'DEFAULT_INDEX_REQUIRED_PACKAGES: &str =\s*"([^"]+)"', source)[1]
    index = out / "Packages"
    index.write_text(control + f"Filename: pool/caseprobe.deb\nSize: {len(data)}\n"
                     f"MD5sum: {hashlib.md5(data).hexdigest()}\n\n"
                     + "".join(f"Package: {name}\nVersion: 1\nArchitecture: all\n"
                               f"Filename: pool/{name}.deb\nSize: 100\nInstalled-Size: 1\n\n"
                               for name in required.split(",")))
    disk = out / "test.qcow2"
    marker = out / "marker"
    marker.write_text("preserved\n")
    existing = f"{root}/{target}/Xpaint.h"
    overlay(base, disk, [(binary, "/System/bin/lxe"), (marker, existing),
                         (index, cache + "/debian-bookworm-amd64-Packages"),
                         (archive, cache + "/caseprobe_1_caseprobe.deb")])
    with boot(args, disk, fresh=True, online=False) as guest:
        for _ in range(2):
            result = guest.command("lxe apt install -y caseprobe", expected_status=1)
            assert b"case conflict" in result and b"Xpaint.h" in result and b"xpaint.h" in result, result[-800:]
            assert b"Setting up caseprobe" not in result
            assert b"preserved" in guest.command("/System/bin/cat " + existing)
            missing = guest.command("/System/bin/cat " + root + "/opt/early "
                                    "/System/var/lxe/db/bookworm/installed/_System_var_lxe_rootfs/caseprobe")
            assert missing.count(b"No such file or directory") == 2, missing[-800:]
        print("PASS case conflict preserved payload and package state on retry")


if __name__ == "__main__":
    main()
