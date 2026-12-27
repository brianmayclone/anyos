#!/usr/bin/env python3
"""Write on FAT sticks and a memory card in anyOS and check them outside.

usage: fat_sticks.py DISK OUTPUT

One medium each at EHCI, xHCI, a USB SCSI drive and an SD card reader. anyOS copies,
renames and deletes. Then the host compares every file and runs fsck.fat.
"""
import hashlib
import subprocess
import sys
import types
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import linux_gui
from fat_files import files
from run import check

# Name, size in MiB, format, device in front of the drive
MEDIA = [
    ("ehci", 64, 16, ["-device", "usb-ehci,id=tehci"], "usb-storage,bus=tehci.0,removable=on"),
    ("xhci", 256, 32, ["-device", "qemu-xhci,id=txhci"], "usb-storage,bus=txhci.0,port=1,removable=on"),
    ("uas", 300, 32, ["-device", "usb-uas,id=tuas,bus=txhci.0,port=2"], "scsi-hd,bus=tuas.0,removable=on"),
    ("card", 512, 32, ["-device", "sdhci-pci"], "sd-card"),
]


def main():
    disk, out = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
    out.mkdir(parents=True, exist_ok=True)
    extra = []
    for name, size, bits, before, device in MEDIA:
        image = out / f"{name}.img"
        image.unlink(missing_ok=True)
        with image.open("wb") as f:
            f.truncate(size << 20)
        subprocess.run(["/usr/sbin/mkfs.fat", "-F", str(bits), "-n", name.upper(), image], check=True,
                       stdout=subprocess.DEVNULL)
        extra += before + ["-drive", f"if=none,id=t{name},file={image},format=raw,snapshot=off", "-device", f"{device},drive=t{name}"]

    args = types.SimpleNamespace(output=out, qemu="/usr/bin/qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd",
                                 host_gpu=None, adjust_qemu=lambda command: command + extra)
    with linux_gui.boot(args, disk, fresh=True) as guest:
        log = guest.log.read_bytes()
        paths = sorted(set(line.split()[2].decode() for line in log.splitlines() if b"vfs: /Volumes/" in line and b" has Fat" in line))
        check(len(paths) == len(MEDIA), f"mounted {paths}")
        guest.command("ls /Volumes")
        for path in paths:
            guest.command(f"mkdir '{path}/A folder with a long name'")
            guest.command(f"dd if=/dev/urandom of='{path}/first.bin' bs=65536 count=40")
            guest.command(f"cp '{path}/first.bin' '{path}/A folder with a long name/The copy.bin'")
            guest.command(f"cp /System/bin/ls '{path}/program'")
            guest.command(f"mv '{path}/first.bin' '{path}/renamed file.bin'")
            guest.command(f"cp /System/bin/cat '{path}/gone'")
            guest.command(f"rm '{path}/gone'")
        # From one medium to the next
        guest.command(f"cp '{paths[0]}/renamed file.bin' '{paths[-1]}/from the first.bin'")
        guest.command("sync")
        # The media are read while the guest is on: sync has to be enough.
        found = {name: files(out / f"{name}.img") for name, *_ in MEDIA}
    copied = 0
    for name, *_ in MEDIA:
        have = found[name]
        copied += "from the first.bin" in have
        wanted = {"A folder with a long name/The copy.bin", "renamed file.bin", "program"}
        check(wanted == set(have) - {"from the first.bin"}, f"{name}: {sorted(have)}")
        check(have["renamed file.bin"] == have["A folder with a long name/The copy.bin"], f"{name}: the copy differs")
        check(len(have["renamed file.bin"]) == 65536 * 40, f"{name}: wrong size")
        verdict = subprocess.run(["/usr/sbin/fsck.fat", "-n", out / f"{name}.img"], capture_output=True, text=True)
        check(verdict.returncode == 0 and "irty" not in verdict.stdout, f"{name}: {verdict.stdout}")
        print("PASS", name, hashlib.md5(have["renamed file.bin"]).hexdigest())
        (out / f"{name}.img").unlink()
    programs = {found[name]["program"] for name, *_ in MEDIA}
    check(len(programs) == 1, "the copies of one program differ")
    check(copied == 1, "nothing was copied between two media")
    print("PASS sticks and card")


if __name__ == "__main__":
    main()
