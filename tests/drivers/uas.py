#!/usr/bin/env python3
"""Exercise USB Attached SCSI and BOT on disposable QEMU xHCI ports."""
import argparse
import json
from pathlib import Path
import shlex
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
sys.path.insert(0, str(HERE.parent / "compat"))
from common_base import ROOT, overlay
from linux_gui import boot
from run import check


def run(args, work, disk, model):
    out = args.output / model
    out.mkdir(parents=True, exist_ok=True)
    media = work / (model + ".raw")
    with media.open("xb") as f:
        f.truncate(16 << 20)
        f.seek(100 * 512)
        f.write(b"anyOS disposable UAS test image v1\0")
    hc = {"high": ",p3=0", "disabled": ",streams=off"}.get(model, "")
    extra = ["-device", "qemu-xhci,id=hc" + hc,
             "-drive", f"if=none,id=stick,format=raw,file={media},cache=directsync,snapshot=off"]
    if model == "bot":
        extra += ["-device", "usb-storage,id=test,bus=hc.0,drive=stick,port=1"]
    else:
        extra += ["-device", "usb-uas,id=test,bus=hc.0,port=1",
                  "-device", "scsi-hd,bus=test.0,drive=stick,scsi-id=0,lun=0"]
    wrapper = work / "qemu"
    wrapper.write_text('#!/bin/sh\nexec qemu-system-x86_64 "$@" ' + shlex.join(extra) + '\n')
    wrapper.chmod(0o700)
    options = argparse.Namespace(output=out, qemu=wrapper, ovmf=args.ovmf)
    with boot(options, disk, fresh=True, cpus=2) as guest:
        if model in ("super", "high"):
            speed = b"SuperSpeed" if model == "super" else b"High-Speed"
            check(b"proto=62 (Mass Storage) [" + speed + b"]" in guest.log.read_bytes(),
                  "unexpected link speed")
        result = guest.command("uasio", 30)
        if model == "disabled":
            check(b"UAS: no xHCI stream support" in guest.log.read_bytes(), "missing stream check")
            check(b"PASS no USB disk" in result, "bound unsupported disk")
            print("PASS", model, flush=True)
            return
        expected = b"PASS BOT IO" if model == "bot" else b"PASS UAS IO"
        check(expected in result, "USB disk read/write failed")
        guest.send("device_del test")
        guest.wait(rb"USB Storage: disk \d+ .* removed", 15)
        check(b"PASS no USB disk" in guest.command("uasio", 30), "stale disk")
    with media.open("rb") as f:
        f.seek(101 * 512)
        expected = bytes((i * 13 + i // 512) & 255 for i in range(131 * 512))
        check(f.read(len(expected)) == expected, "backing file data mismatch")
    print("PASS", model, flush=True)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--output", type=Path, required=True)
    cli.add_argument("--esp", type=Path)
    cli.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    modes = ("super", "high", "disabled", "bot")
    cli.add_argument("--mode", choices=modes)
    args = cli.parse_args()
    base = (ROOT / "current").resolve()
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        obj = work / "probe.o"
        probe = work / "probe"
        subprocess.run(["clang", "-O2", "-ffreestanding", "-fno-stack-protector", "-fno-pie",
                        "-mno-red-zone", "-mgeneral-regs-only", "-I", REPO / "include", "-c", HERE / "uas_io.c",
                        "-o", obj], check=True)
        subprocess.run(["ld.lld", "-T", REPO / "libs/stdlib/link.ld", "--oformat=binary",
                        obj, "-o", probe], check=True)
        disk = work / "test.qcow2"
        overlay(base, disk, [(probe, "/System/bin/uasio")])
        if args.esp:
            if args.esp.stat().st_size != 33554432:
                raise ValueError("Expected a complete 32 MiB ESP")
            subprocess.run(["qemu-io", "-f", "qcow2", "-c",
                            "write -q -s " + shlex.quote(str(args.esp)) + " 1048576 33554432",
                            disk], check=True)
        for mode in ([args.mode] if args.mode else modes):
            run(args, work, disk, mode)
