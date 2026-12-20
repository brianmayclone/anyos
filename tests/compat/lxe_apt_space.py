"""Offline LXE APT space accounting on an isolated UEFI overlay."""
import hashlib
from pathlib import Path
import re
import subprocess
import time

from common_base import ROOT, overlay
from linux_gui import boot, parser


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    cache = "/System/var/lxe/cache/bookworm"
    binary = (args.build / "sysroot/System/bin/lxe").resolve(strict=True)
    contents = out / "fixture"
    (contents / "DEBIAN").mkdir(parents=True)
    control = ("Package: spaceprobe\nVersion: 1\nArchitecture: all\n"
               "Maintainer: Test <test@example.invalid>\nDescription: space fixture\n"
               "Installed-Size: 512\n")
    (contents / "DEBIAN/control").write_text(control)
    (contents / "opt").mkdir()
    (contents / "opt/spaceprobe").write_bytes(bytes(512 * 1024))
    archive = out / "spaceprobe.deb"
    subprocess.run(["dpkg-deb", "-Zxz", "--build", contents, archive], check=True)
    data = archive.read_bytes()
    assert len(data) < 8192
    source = (Path(__file__).parents[2] / "libs/liblxecore/src/config.rs").read_text()
    required = re.search(r'DEFAULT_INDEX_REQUIRED_PACKAGES: &str =\s*"([^"]+)"', source)[1]
    index = out / "Packages"
    def entry(name, size, installed):
        return (f"Package: {name}\nVersion: 1\nArchitecture: all\nFilename: pool/{name}.deb\n"
                f"Size: {size}\nInstalled-Size: {installed}\n\n")
    index.write_text(control + f"Filename: pool/spaceprobe.deb\nSize: {len(data)}\n"
                     f"MD5sum: {hashlib.md5(data).hexdigest()}\n\n"
                     + entry("needspace", 2048, 1024 * 1024 * 64)
                     + entry("unknownspace", 4096, 2**64)
                     + "".join(entry(name, 100, 1) for name in required.split(",")))
    disk = out / "test.qcow2"
    overlay(base, disk, [(binary, "/System/bin/lxe"),
                         (index, cache + "/debian-bookworm-amd64-Packages"),
                         (archive, cache + "/spaceprobe_1_spaceprobe.deb")])
    with boot(args, disk, fresh=True, online=False) as guest:
        result = guest.command("lxe apt install -y spaceprobe needspace", expected_status=1)
        assert b"Download: 2.0 KiB. Cached archives:" in result, result[-600:]
        assert b"Not enough disk space" in result and b"attempt " not in result
        print("PASS insufficient space before download")
        guest.enter("lxe apt install unknownspace")
        result = guest.wait(rb"Do you want to continue", 30)
        assert b"Estimated additional installed size: unknown" in result
        guest.enter("n")
        guest.wait(b"Abort.", 15)
        guest.wait(guest.done.replace(b"code=0 ", b"code=1 "), 15)
        time.sleep(.65)
        print("PASS invalid estimate and cancellation")
        result = guest.command("lxe apt install -y spaceprobe", timeout=60)
        assert b"Download: 0 B. Cached archives:" in result
        assert b"Estimated additional installed size: 512.0 KiB" in result
        print("PASS cached archive installed offline", len(data), "compressed bytes")


if __name__ == "__main__":
    main()
