"""Offline LXE APT space accounting on an isolated UEFI overlay."""
import hashlib
from pathlib import Path
import re
import subprocess
import time

from common_base import DISK, ROOT, overlay
from overlay_files import inject_esp_kernel
from linux_gui import boot, parser


def allocation_bitmap(path):
    # Fresh exfatprogs volume. The first heap cluster holds the bitmap.
    with path.open("rb") as stream:
        boot_sector = stream.read(512)
        heap = int.from_bytes(boot_sector[88:92], "little") << boot_sector[108]
        clusters = int.from_bytes(boot_sector[92:96], "little")
        stream.seek(heap)
        bitmap = stream.read((clusters + 7) // 8)
        assert bitmap and 0 < sum(byte.bit_count() for byte in bitmap) < clusters
        return bitmap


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
               "Installed-Size: 4096\n")
    (contents / "DEBIAN/control").write_text(control)
    (contents / "opt").mkdir()
    (contents / "opt/spaceprobe").write_bytes(bytes(4096 * 1024))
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
    if args.kernel:
        flat = out / "kernel.bin"
        subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
        inject_esp_kernel(base / DISK, disk, flat)
    scratch = out / "small.img"
    with scratch.open("xb") as file:
        file.truncate(4 << 20)
    subprocess.run(["mkfs.exfat", "-L", "small", scratch], check=True)
    before = allocation_bitmap(scratch)
    with boot(args, disk, fresh=True, online=False, scratch_partition=scratch) as guest:
        result = guest.command("lxe apt install -y spaceprobe needspace", expected_status=1)
        assert b"Download: 2.0 KiB. Cached archives:" in result, result[-600:]
        assert re.search(rb"(?m)^\[ERROR\]\s+lxe apt: Not enough disk space", result)
        assert b"attempt " not in result
        print("PASS insufficient space before download")
        guest.enter("lxe apt install unknownspace")
        result = guest.wait(rb"Do you want to continue", 30)
        assert b"Estimated additional installed size: unknown" in result
        guest.enter("n")
        guest.wait(b"Abort.", 15)
        guest.wait(guest.done.replace(b"code=0 ", b"code=1 "), 15)
        time.sleep(.65)
        print("PASS invalid estimate and cancellation")
        guest.command("umount /Volumes/disk1")
        target = "/System/var/lxe/rootfs/opt"
        guest.command("mount -t fat /dev/sdb " + target)
        marker = target + "/existing"
        guest.command("/System/bin/echo preserved > " + marker)
        for _ in range(2):
            result = guest.command("lxe apt install -y spaceprobe", expected_status=1)
            assert b"Unpacking spaceprobe" in result and b"err=NoSpace" in result
            assert b"[ERROR]\tlxe apt: Not enough disk space on " + target.encode() in result
            assert b"Target: " + target.encode() + b"/spaceprobe" in result
            assert b"dependency for" not in result and b"retrying" not in result
            assert b"preserved" in guest.command("/System/bin/cat " + marker)
        guest.command("/System/bin/rm " + marker)
        guest.command("umount " + target)
        result = guest.command("lxe apt install -y spaceprobe", timeout=60)
        assert b"Download: 0 B. Cached archives:" in result
        assert b"Estimated additional installed size: 4.0 MiB" in result
        print("PASS cached archive installed offline", len(data), "compressed bytes")
    after = allocation_bitmap(scratch)
    assert before == after, "unlinked partial archive left allocated clusters"
    print("PASS allocation bitmap restored after failed extraction and unlink")


if __name__ == "__main__":
    main()
