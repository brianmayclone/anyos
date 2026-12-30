#!/usr/bin/env python3
"""Write on FAT sticks and a memory card in anyOS and check them outside.

usage: fat_sticks.py DISK OUTPUT [--kernel KERNEL.elf] [--mbr]

With --kernel, DISK must be the published clean anyos-uefi.img. Both kernel
copies go into a disposable overlay. The kernel must log controller and
protocol at registration. Without --kernel, boot DISK in snapshot mode and
check only the file operations and volume identities.

One medium each at EHCI, xHCI, a USB SCSI drive and an SD card reader. anyOS copies,
renames and deletes. Then the host compares every file and runs fsck.fat.
"""
import argparse
import hashlib
import os
import re
import subprocess
import sys
import tempfile
import types
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "compat"))
import linux_gui
from fat_files import add, files, payload
from fat_partition import START, Partition, mounted_partition
from fat_guest import kernel_disk, retain_log
from run import check, guest_diagnostics

# Name, size in MiB, format, device in front of the drive
MEDIA = [
    ("ehci", 64, 16, ["-device", "usb-ehci,id=tehci"], "usb-storage,bus=tehci.0,removable=on"),
    ("xhci", 256, 32, ["-device", "qemu-xhci,id=txhci"], "usb-storage,bus=txhci.0,port=1,removable=on"),
    ("uas", 300, 32, ["-device", "usb-uas,id=tuas,bus=txhci.0,port=2"], "scsi-hd,bus=tuas.0,removable=on"),
    ("card", 512, 32, ["-device", "sdhci-pci"], "sd-card"),
]


# Typed keys get lost on a busy host, so the medium brings its own commands.
SCRIPT = b"""cp /System/bin/node "$1/first.bin" || exit 11
mkdir "$1/A folder with a long name" || exit 12
cp "$1/first.bin" "$1/A folder with a long name/The copy.bin" || exit 13
cp /System/bin/ls "$1/program" || exit 14
mv "$1/first.bin" "$1/renamed file.bin" || exit 15
cp /System/bin/cat "$1/gone" || exit 16
rm "$1/gone" || exit 17
if [ -n "$2" ]; then cp "$1/renamed file.bin" "$2/from another.bin" || exit 18; fi
if [ -n "$2" ]; then cp "$1/ID.BIN" "$2/source medium.bin" || exit 19; fi
sync
"""


def marker(name):
    return payload(f"anyOS FAT fixture {name}\n".encode())


def check_exchange(found):
    # node is identical on all four media. The second copy identifies its
    # source in every sector, so mixed or reordered sectors also fail.
    destinations = []
    for name, have in found.items():
        check(have.get("ID.BIN") == marker(name), f"{name}: wrong medium marker")
        if "from another.bin" in have or "source medium.bin" in have:
            destinations.append(name)
    check(len(destinations) == 1, f"unexpected copy destinations: {destinations}")
    dest = destinations[0]
    received = found[dest]
    sources = [name for name in found if received.get("source medium.bin") == found[name]["ID.BIN"]]
    check(len(sources) == 1 and sources[0] != dest, f"{dest}: missing or invalid source marker")
    source = sources[0]
    check(received.get("from another.bin") == found[source]["renamed file.bin"],
          f"{source} to {dest}: cross-volume copy differs")
    return source, dest


def mounted_media(log, mbr):
    # The four fixtures have distinct volume sizes. Match the registration,
    # filesystem and public mount ID before sending a command to any path.
    expected = {mib * 2048: (name, bits) for name, mib, bits, *_ in MEDIA}
    check(len(expected) == len(MEDIA), "ambiguous fixture capacities")
    devices = {}
    paths = {}
    disks = set()
    opened = set()
    for line in log.splitlines():
        entry = re.search(rb"\[blockdev\] registered: id=(\d+) disk=(\d+) "
                          rb"part=(None|Some\(0\)) start=(\d+) size=(\d+)\b", line)
        if entry:
            public, disk, part, start, size = entry.groups()
            disk = int(disk)
            if int(size) not in expected or not (disk == 10 or 12 <= disk <= 25):
                continue
            name, bits = expected[int(size)]
            partitioned = mbr and name == "ehci"
            check((name == "card") == (disk == 10), f"{name}: wrong disk class")
            check((part, int(start)) == ((b"Some(0)", START) if partitioned else (b"None", 0)),
                  f"{name}: unexpected extent")
            check(public not in devices and disk not in disks, f"{name}: repeated device")
            disks.add(disk)
            suffix = "p1" if partitioned else ""
            node = "sd" + chr(97 + disk) + ("1" if partitioned else "")
            path = f"/Volumes/disk{disk}{suffix}"
            devices[public] = (name, path, node, bits)
        mount = re.search(rb"\[auto-mount\] (\S+) -> (\S+) \((\d+)\)", line)
        if mount and mount[3] in devices:
            name, path, node, bits = devices[mount[3]]
            check(name not in paths and (mount[1], mount[2]) == (node.encode(), path.encode()),
                  f"{name}: unexpected mount")
            check((path, bits) in opened, f"{name}: missing FAT{bits} open")
            paths[name] = path
        volume = re.search(rb"vfs: (\S+) has Fat(16|32)\b", line)
        if volume:
            for _, path, _, bits in devices.values():
                if volume[1] == path.encode() and int(volume[2]) == bits:
                    opened.add((path, bits))
    check(len(paths) == len(MEDIA), f"mounted {paths}")
    if mbr:
        check(mounted_partition(log) == paths["ehci"], "wrong partitioned stick")
    return paths


def check_transports(log, paths):
    # The driver registers a disk after its auto-mount. Do not infer the
    # selected transport from a detection message for an earlier probe.
    for name, controller, protocol in (("ehci", b"Ehci", b"0x50"),
                                       ("xhci", b"Xhci", b"0x50"),
                                       ("uas", b"Xhci", b"0x62")):
        path = paths[name].encode()
        disk = path.removeprefix(b"/Volumes/disk").split(b"p")[0]
        mounts = list(re.finditer(rb"\[auto-mount\] \S+ -> " + path + rb" \(\d+\)", log))
        events = list(re.finditer(rb"USB Storage: (?:registered as )?disk " + disk +
                                  rb" \(hd(\d+)\)([^\r\n]*)", log))
        check(len(mounts) == len(events) == 1 and mounts[0].end() < events[0].start(),
              f"{name}: missing or ambiguous USB registration")
        check(events[0][1] == disk and events[0][2] == b" controller=" + controller +
              b" protocol=" + protocol, f"{name}: unexpected USB transport")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("disk", type=Path)
    cli.add_argument("output", type=Path)
    cli.add_argument("--kernel", type=Path)
    cli.add_argument("--mbr", action="store_true", help="use MBR type 06 on the EHCI FAT16 stick")
    args = cli.parse_args()
    disk, out = args.disk.resolve(strict=True), args.output.resolve()
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Drivers/FAT USB and SD copies")
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out, prefix="fat-sticks-") as work:
        run(disk, out, Path(work), args.kernel, args.mbr)


def run(disk, out, work, kernel=None, mbr=False):
    if kernel:
        disk = kernel_disk(disk, kernel, work)
    log_path = retain_log(work, out, "fat-sticks-")
    partition = None
    extra = ["-fw_cfg", "name=opt/org.anyos/verbose,string=1"]
    for name, size, bits, before, device in MEDIA:
        image = work / f"{name}.img"
        with image.open("xb") as f:
            f.truncate(size << 20)
        hidden = ["-h", str(START)] if mbr and name == "ehci" else []
        subprocess.run(["/usr/sbin/mkfs.fat", "-F", str(bits), "-n", name.upper(), *hidden, image], check=True,
                       stdout=subprocess.DEVNULL)
        add(image, "DO.SH", SCRIPT)
        add(image, "ID.BIN", marker(name))
        if hidden:
            partition = Partition(image)
            image = partition.image
        path = str(image).replace(",", ",,")
        extra += before + ["-drive", f"if=none,id=t{name},file={path},format=raw,snapshot=off", "-device", f"{device},drive=t{name}"]

    args = types.SimpleNamespace(output=work, persistent_overlay=bool(kernel), qemu="/usr/bin/qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd",
                                 host_gpu=None, adjust_qemu=lambda command: command + extra)
    with linux_gui.boot(args, disk, fresh=True) as guest:
        log = guest.log.read_bytes()
        paths = mounted_media(log, mbr)
        if kernel:
            check_transports(log, paths)
        else:
            print("Snapshot file check only, USB transports unverified", flush=True)
        for name, *_ in MEDIA:
            path = paths[name]
            target = " " + paths["ehci"] if name == "uas" else ""
            guest.command(f"sh {path}/DO.SH {path}{target}")
        # The media are read while the guest is on: sync has to be enough.
        images = {name: work / f"{name}.img" for name, *_ in MEDIA}
        if partition:
            images["ehci"] = partition.extract(work / "synced.img")
        found = {name: files(image) for name, image in images.items()}
    final_log = log_path.read_bytes()
    if kernel:
        check_transports(final_log, paths)
    errors = guest_diagnostics(final_log)
    check(not errors, f"guest diagnostics: {errors}")
    if partition:
        images["ehci"] = partition.extract(work / "stopped.img")
        check(files(images["ehci"]) == found["ehci"], "FAT16 files changed after sync")
    source, dest = check_exchange(found)
    check((source, dest) == ("uas", "ehci"), f"unexpected copy from {source} to {dest}")
    for name, *_ in MEDIA:
        have = found[name]
        wanted = {"A folder with a long name/The copy.bin", "renamed file.bin", "program"}
        check(wanted == set(have) - {"from another.bin", "source medium.bin", "ID.BIN", "DO.SH"}, f"{name}: {sorted(have)}")
        check(have["DO.SH"] == SCRIPT, f"{name}: the script has changed")
        check(have["renamed file.bin"] == have["A folder with a long name/The copy.bin"], f"{name}: the copy differs")
        check(len(have["renamed file.bin"]) > 2 << 20, f"{name}: wrong size")
        verdict = subprocess.run(["/usr/sbin/fsck.fat", "-n", images[name]], capture_output=True, text=True)
        check(verdict.returncode == 0 and "irty" not in verdict.stdout, f"{name}: {verdict.stdout}")
        print("PASS", name, hashlib.md5(have["renamed file.bin"]).hexdigest())
    programs = {found[name]["program"] for name, *_ in MEDIA}
    check(len(programs) == 1, "the copies of one program differ")
    check(len({found[name]["renamed file.bin"] for name, *_ in MEDIA}) == 1, "the copies of one file differ")
    print(f"PASS copy from {source} to {dest}")
    print("PASS sticks and card")


if __name__ == "__main__":
    main()
