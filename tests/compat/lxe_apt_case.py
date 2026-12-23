"""Install a cached LXE package with files that differ only in letter case."""
import hashlib
from pathlib import Path
import re
import subprocess

from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel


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
    probe = out / "linux_case_names"
    subprocess.run(["cc", "-static", "-O2", Path(__file__).with_name("linux_case_names.c"),
                    "-o", probe], check=True)
    files = [(binary, "/System/bin/lxe"), (probe, root + "/opt/linux_case_names"),
             (index, cache + "/debian-bookworm-amd64-Packages"),
             (archive, cache + "/caseprobe_1_caseprobe.deb")]
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel((base / "anyos-uefi.img").resolve(), disk, args.kernel.resolve())
    with boot(args, disk, fresh=True, online=False) as guest:
        install = "lxe apt install -y caseprobe"
        for _ in range(2):  # again over the files of the first time
            guest.command(install)
            install = f"lxe pkg install {cache}/caseprobe_1_caseprobe.deb"
            assert b"PASS" in guest.command(f"lxe run /opt/linux_case_names /{target}")
        assert b"/include" in guest.command(f"/System/bin/cat {root}/var/lib/lxe/case-names")
        print("PASS files that differ in letter case")


if __name__ == "__main__":
    main()
