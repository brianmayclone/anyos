#!/usr/bin/env python3
"""Tests of USB, disks and network cards for the Hardware Lab, see docs/hardware-lab.md.

    python3 tests/lab/platform.py --output DIR --usb 0000:00:14.0 --nvme 0000:02:00.0 --disk-model SAMSUNG
    python3 tests/lab/platform.py --output DIR --lan 0000:00:1f.6 --address A --netmask M --gateway G --dns D
    python3 tests/lab/platform.py --output DIR --rehearse       all of them with devices of QEMU, here
    python3 scripts/lab/lab.py run DIR/usb/job.json --on NAME --output build/lab

Each kind gets a folder in DIR with its image, manifest and job. The image has
no desktop, tests/lab/platform.c runs instead. A word such as "later" for an
address prepares the job, the lab refuses it until the address is filled in.

    usb    three starts. The controller runs and names every device that --expect-usb lists
    nvme   writes 192 MiB at three places and compares them, once more after a new start
    sata   the same for a whole SATA controller
    lan    link, five pings to the gateway and one file over HTTP with the right checksum

A disk is only written to if its model is the one of --disk-model and its first MiB is empty. "blkdiscard" or "dd" on the
computer prepares one, so a wrong address cannot erase the Linux there.
"""
import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit
from urllib.request import urlopen

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers"), str(ROOT / "tests/lab")]
from graphics import commit
from module_boot import build_image

VERBOSE = ["-fw_cfg", "name=opt/org.anyos/verbose,string=1"]
FAIL = r"KERNEL PANIC|LAB (FAIL|REFUSED)[^\n]*\n"
USB_FAIL = (r"|xHCI: (halt timeout|reset timeout|BIOS hand-off timeout|controller failed to start|no answer from (slot|device)"
            r"|port \d+ (reset|enumeration) failed)[^\n]*\n")


def compile_program(work, kind, extra=()):
    program = work / "console"
    subprocess.run(["clang", "--target=x86_64-unknown-none", "-nostdlib", "-static", "-fuse-ld=bfd",
                    "-Wl,-Ttext-segment=0x08000000,-z,noexecstack,--build-id=none", "-ffreestanding", "-fno-stack-protector",
                    "-fno-pic", "-mgeneral-regs-only", "-fno-builtin", "-O2", "-Wall", "-Wextra", "-Werror", f"-DTEST={kind}", *extra,
                    ROOT / "tests/lab/platform.c", "-o", program], check=True)
    return program


def make(args, name, kind, extra, tests, devices, files=(), title=None):
    folder = args.output / name
    folder.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="anyos-lab-", dir=args.output) as work:
        work = Path(work)
        program = compile_program(work, kind, extra)
        extra_files = [f"{program}=System/bin/textmode_console"]
        for target, text in files:
            (work / "text").write_text(text)
            extra_files.append(f"{work / 'text'}={target}")
        build_image(work, args.build, [], extra_files).replace(folder / "anyos.img")
    job = {"title": title or name, "image": "anyos.img", "devices": devices, "memory": 4096, "tests": tests}
    (folder / "job.json").write_text(json.dumps(job, indent=1) + "\n")
    (folder / "manifest.json").write_text(json.dumps({"commit": commit()}) + "\n")
    return folder / "job.json"


def usb(args, devices, more):
    wanted = "".join(rf"(?=[\s\S]*USB: device \d+ [^\n]*{re.escape(d.lower())})" for d in args.expect_usb)
    good = rf"\A{wanted}[\s\S]*xHCI: controller running[\s\S]*LAB WAITED[^\n]*\n"
    # The runner looks for "fail" first, so it must not match a good log.
    fail = FAIL + USB_FAIL + rf"|\A(?!{good[2:]})[\s\S]*LAB WAITED[^\n]*\n"
    tests = [{"name": f"usb-{i}", "expect": good, "fail": fail, "timeout": 120, "qemu": VERBOSE + more} for i in (1, 2, 3)]
    return make(args, "usb", "USB", [], tests, devices, title="USB controller: three starts")


def disk(args, name, transport, devices, more, model):
    if not re.fullmatch(r"[\w ./-]{4,40}", model or ""):
        raise SystemExit("A disk needs --disk-model, as lsblk names it")
    tests = [{"name": f"{name}-{step}", "expect": rf"LAB {word}[^\n]*\n", "fail": FAIL + rf"|LAB {other}[^\n]*\n",
              "timeout": 300, "qemu": VERBOSE + more}
             for step, word, other in (("write", "WRITTEN", "VERIFIED"), ("again", "VERIFIED", "WRITTEN"))]
    return make(args, name, "DISK", [f"-DTRANSPORT={transport}", f'-DMODEL="{model}"'], tests, devices, title=f"{name.upper()}: write, start again, compare")


def lan(args, devices, more, driver):
    for word in (args.address, args.netmask, args.gateway, args.dns):
        if not re.fullmatch(r"\d+(\.\d+){3}", word or ""):
            raise SystemExit("--lan needs --address, --netmask, --gateway and --dns")
    url = urlsplit(args.url)
    if url.scheme != "http" or not re.fullmatch(r"[\w./~+:-]+", url.netloc + url.path):
        raise SystemExit("--url has to be a plain http address")
    body = urlopen(args.url, timeout=30).read()
    total = 0xcbf29ce484222325
    for byte in body:
        total = (total ^ byte) * 0x100000001b3 & (1 << 64) - 1
    extra = [f'-DHOST="{url.hostname}"', f"-DPORT={url.port or 80}", f'-DPATH="{url.path}"', f"-DSIZE={len(body)}ull",
             f"-DSUM={total}ull"]
    text = ("iface lo loopback\n  address 127.0.0.1\n  netmask 255.0.0.0\n\niface eth0 static\n"
            f"  address {args.address}\n  netmask {args.netmask}\n  gateway {args.gateway}\n  dns {args.dns}\n")
    tests = [{"name": "lan", "expect": driver + r"[\s\S]*LAB LOADED[^\n]*\n", "fail": FAIL + r"|i219: 8086:[0-9a-f]{4} not started[^\n]*\n",
              "timeout": 180, "qemu": VERBOSE + more} | ({"restart": True} if devices else {})]
    return make(args, "lan", "LAN", extra, tests, devices, [("System/etc/network/interfaces", text)], "Network card: one file")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--output", type=Path, required=True)
    for name in ("usb", "nvme", "sata", "lan"):
        parser.add_argument(f"--{name}", action="append", default=[], metavar="PCI")
    parser.add_argument("--expect-usb", action="append", default=[], metavar="VVVV:PPPP")
    parser.add_argument("--disk-model", help="beginning of the model of the disk that may be erased")
    for name in ("address", "netmask", "gateway", "dns"):
        parser.add_argument(f"--{name}")
    parser.add_argument("--url", help="file of some MiB that never changes")
    parser.add_argument("--driver", default=r"i219: 8086:[0-9a-f]{4} ready", help="line of the network driver")
    parser.add_argument("--rehearse", action="store_true")
    args = parser.parse_args()
    # run-kunit.sh leaves its kernel in the same place. It first tests itself for minutes.
    if b"KUnit integration" in (args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf").read_bytes():
        raise SystemExit("The kernel in the build folder is the one of the kernel tests, build the image again")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    jobs = []
    if args.rehearse:
        for name in ("nvme", "sata"):
            with (args.output / f"{name}.img").open("wb") as file:
                file.truncate(2 << 30)
        drive = lambda name: ["-drive", f"if=none,id=spare,format=raw,file={args.output / name}.img"]
        args.expect_usb = args.expect_usb or ["0627:0001", "46f4:0001"]
        jobs.append(usb(args, [], ["-device", "qemu-xhci,id=x", "-device", "usb-kbd,bus=x.0", "-drive",
                                   f"if=none,id=stick,format=raw,readonly=on,file={args.output / 'nvme.img'}", "-device",
                                   "usb-storage,bus=x.0,drive=stick"]))
        jobs.append(disk(args, "nvme", 7, [], drive("nvme") + ["-device", "nvme,drive=spare,serial=lab"], "QEMU NVMe Ctrl"))
        jobs.append(disk(args, "sata", 2, [], ["-device", "ahci,id=second"] + drive("sata") + ["-device", "ide-hd,drive=spare,bus=second.0"], "QEMU HARDDISK"))
        if args.url:
            # Many rented computers have a network of their own, with the gateway outside.
            args.address, args.netmask, args.gateway, args.dns = "10.0.2.15", "255.255.255.255", "10.0.2.2", "10.0.2.3"
            jobs.append(lan(args, [], ["-netdev", "user,id=n", "-device", "e1000,netdev=n"], ""))
    if args.usb:
        jobs.append(usb(args, args.usb, []))
    if args.nvme:
        jobs.append(disk(args, "nvme", 7, args.nvme, [], args.disk_model))
    if args.sata:
        jobs.append(disk(args, "sata", 2, args.sata, [], args.disk_model))
    if args.lan:
        jobs.append(lan(args, args.lan, [], args.driver))
    if not jobs:
        parser.error("name a device or --rehearse")
    print("\n".join(map(str, jobs)))


if __name__ == "__main__":
    main()
