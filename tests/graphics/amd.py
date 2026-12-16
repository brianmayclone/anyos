#!/usr/bin/env python3
"""Run the same BIOS image with emulated ATI RV100 and Standard VGA."""
import argparse
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.run import Guest, check


def screenshot(guest, target):
    ppm = target.with_suffix(".ppm")
    guest.send(f'screendump "{ppm}"')
    with Image.open(ppm) as frame:
        check(frame.size == (1024, 768), f"unexpected screen size {frame.size}")
        frame.save(target)
    ppm.unlink()


def exercise(args, work, ati):
    name = "ati" if ati else "vga"
    display = ["-vga", "none", "-device", "ati-vga,model=rv100"] if ati else ["-vga", "std"]
    serial = work / f"{name}.serial"
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as sock:
        monitor = str(Path(tmp) / "monitor")
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048",
               "-nic", "none", "-display", "none", *display,
               "-drive", f"if=none,id=os,format=raw,snapshot=on,file={args.image}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
               "-serial", f"file:{serial}", "-no-reboot",
               "-monitor", f"unix:{monitor},server=on,wait=off"]
        with (work / f"{name}.qemu.log").open("w") as log, subprocess.Popen(
                cmd, stdout=log, stderr=subprocess.STDOUT) as proc:
            try:
                for _ in range(100):
                    if Path(monitor).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(monitor)
                guest = Guest(proc, sock, serial, False)
                guest.wait(rb"12345K[^\r\n]*SW", 18)
                guest.key("ret")
                startup = guest.wait(rb"first_present tid=\d+ win=\d+ size=340x280", 22)
                if ati:
                    check(b"AMD/ATI 0x5159 firmware scanout" in startup, "missing ATI backend")
                    check(b"768 pages, WC" in startup, "boot aperture not write-combined")
                    check(b"WC, 2D copy/fill" in startup, "RV100 scratch readback failed")
                time.sleep(.6)
                guest.key("right")
                time.sleep(.4)
                guest.key("ret")
                guest.wait(rb"dock: screen_size=1024x768", 15)
                # Avoid interleaving terminal markers with startup service output.
                time.sleep(6)
                screenshot(guest, work / f"{name}-desktop.png")
                guest.key("alt-r")
                guest.wait(rb"size=580x64", 8)
                time.sleep(.7)
                guest.enter("terminal")
                guest.wait(rb"first_present tid=\d+ win=\d+ size=640x400", 10)
                time.sleep(.8)
                guest.enter("gpuinfo --test")
                info = guest.wait(rb"Primary sphere rays path=Cpu pixels=6144 mismatches=0", 8)
                check(b"Driver 2D=false 3D=false" in info, "unexpected user-space plugin")
                check(b"Compute native-f32=false native-q8=false fragment-dispatch=false" in info,
                      "scanout unexpectedly advertised a compute engine")
                check(b"Compute ABI=1 max-upload=0 native-budget=0" in info,
                      "expected versioned compute discovery without native allocations")
                if ati:
                    check(b"Compute PCI=1002:5159" in info and b"firmware-scanout=true" in info,
                          "missing ATI firmware identity")
                    check(b"GPU backend=amd plugin-loaded=false" in info, "unexpected GPU module")
                    check(b"failed to read '/System/Drivers/gpu/amd.drv'" not in info,
                          "redundant firmware plugin lookup")
                time.sleep(.5)
                screenshot(guest, work / f"{name}-gpuinfo.png")
                guest.enter("panel")
                data = guest.wait(rb"SCROLL frames=180 total_ms=\d+ over_20ms=\d+", 12)
                print(name, re.search(rb"SCROLL [^\r\n]+", data)[0].decode(), flush=True)
                screenshot(guest, work / f"{name}-panel.png")
            finally:
                if proc.poll() is None:
                    try:
                        sock.sendall(b"quit\n")
                        proc.wait(timeout=4)
                    except (OSError, subprocess.TimeoutExpired):
                        proc.terminate()
                        proc.wait(timeout=4)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--image", type=Path, required=True, help="verbose BIOS disk with panel")
    parser.add_argument("--output", type=Path)
    args = parser.parse_args()
    args.image = args.image.resolve(strict=True)
    work = (args.output or Path(tempfile.mkdtemp(prefix="ati-", dir="build"))).resolve()
    work.mkdir(parents=True, exist_ok=True)
    print(work, flush=True)
    for ati in [True, False]:
        exercise(args, work, ati)
    with Image.open(work / "ati-panel.png") as a, Image.open(work / "vga-panel.png") as b:
        diff = ImageChops.difference(a, b).crop((62, 68, 962, 668))
        check(diff.getbbox() is None, "ATI client differs from VGA")
        check(a.getpixel((390, 417)) == (52, 72, 99), "missing panel")
    print("PASS 540000 matching client pixels")


if __name__ == "__main__":
    main()
