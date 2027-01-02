"""LXE installs only packages from a signed list, offline on a UEFI overlay."""
from pathlib import Path
import subprocess

from common_base import ROOT, overlay
from linux_gui import boot, parser
from overlay_files import inject_esp_kernel
from signed_index import CACHE, entry, sign


def package(out, name):
    contents = out / name
    (contents / "DEBIAN").mkdir(parents=True)
    control = (f"Package: {name}\nVersion: 1\nArchitecture: all\n"
               f"Maintainer: Test <test@example.invalid>\nDescription: {name}\nInstalled-Size: 4\n")
    (contents / "DEBIAN/control").write_text(control)
    (contents / "opt").mkdir()
    (contents / "opt" / name).write_text(name)
    archive = out / f"{name}.deb"
    subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", contents, archive], check=True)
    return archive, entry(control, name, archive.read_bytes())


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    base = (ROOT / "current").resolve(strict=True)
    binary = (args.build / "sysroot/System/bin/lxe").resolve(strict=True)
    (good, first), (bad, second) = package(out, "goodprobe"), package(out, "badprobe")
    program, index = sign(out, binary, first + second)
    data = bytearray(bad.read_bytes())
    data[-1] ^= 1
    bad.write_bytes(data)
    other = out / "other"
    other.write_bytes(index[0][0].read_bytes().replace(b"goodprobe", b"evilprobe"))
    disk = out / "test.qcow2"
    files = [(program, "/System/bin/lxe"), (binary, "/System/bin/lxe-shipped"), *index, (other, "/System/var/lxe/rootfs/opt/other"),
             (good, CACHE + "/goodprobe_1_goodprobe.deb"), (bad, CACHE + "/badprobe_1_badprobe.deb")]
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel((base / "anyos-uefi.img").resolve(), disk, args.kernel.resolve())
    listed = index[0][1]
    with boot(args, disk, fresh=True, online=False) as guest:
        assert b"LXE-PLAN unknown" in guest.command("/System/bin/lxe-shipped apt plan goodprobe")
        print("PASS a list that somebody else signed is not used")
        assert b"LXE-PLAN 1 0 " in guest.command("lxe apt plan goodprobe")
        result = guest.command("lxe apt install -y badprobe", timeout=300, expected_status=1)
        assert b"[ERROR]\tapt: size or SHA-256 digest of badprobe is wrong:" in result, result[-600:]
        rejected = "/System/var/lxe/rootfs/opt/badprobe"
        result = guest.command(f"/System/bin/ls {rejected}", expected_status=2)
        assert f"'{rejected}': No such file or directory".encode() in result, result[-600:]
        print("PASS a changed package is not installed")
        guest.command("lxe apt install -y goodprobe")
        assert b"goodprobe" in guest.command("/System/bin/cat /System/var/lxe/rootfs/opt/goodprobe")
        print("PASS a package of the signed list")
        guest.command(f"/System/bin/cp /System/var/lxe/rootfs/opt/other {listed}")
        assert b"LXE-PLAN unknown" in guest.command("lxe apt plan evilprobe")
        guest.command("lxe apt install -y evilprobe", timeout=300, expected_status=1)
        print("PASS a changed list is not used")
        guest.command(f"/System/bin/rm -r {CACHE}")
        guest.command("/System/bin/mkdir /tmp/decoy")
        guest.command(f"/System/bin/ln -s /tmp/decoy {CACHE}")
        guest.command("lxe apt install -y goodprobe", timeout=300, expected_status=1)
        guest.command(f"/System/bin/cp /System/bin/ls {CACHE}/inside")
        assert b"inside" not in guest.command("/System/bin/ls /tmp/decoy").split(b"[TRAMPOLINE]")[-1]
        print("PASS a link in place of the cache is replaced")


if __name__ == "__main__":
    main()
