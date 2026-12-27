#!/usr/bin/env python3
"""Start of the built-in 2D driver for Intel cards on the model intel_gpu.py.

    cargo ... --features intel-boot-guest-test  (kernel, into BUILD/kernel)
    python3 tests/drivers/intel_boot.py --build BUILD --output DIR

The kernel takes the model's picture as the one of the firmware. A normal start
has to leave the card alone. The entry of the start menu for the 2D test is
checked with several settings of the picture, a tiled one, a notebook whose
firmware caches all graphics memory, an engine that never answers or stops
later, and a computer that freezes at each attempt: after two of those the
system has to start without the card. The last entry of the start menu leaves
the card alone. With --desktop the pointer is tested too. One guest runs at a time.
"""
import argparse
import contextlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests"), str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
from module_boot import build_image, vm_preview, vm_process

GOOD = r"fill, copy and CSB verified"
DRAWN = GOOD + r"[\s\S]*pattern: 60 fills, copied true, 4800 of 4800 pixels, 0 outside"


@contextlib.contextmanager
def monitor_of(path):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect(str(path))
        stream = sock.makefile("rw")

        def ask(command, **arguments):
            stream.write(json.dumps({"execute": command, "arguments": arguments}) + "\n")
            stream.flush()
            while not {"return", "error"} & json.loads(stream.readline()).keys():
                pass
        stream.readline()
        ask("qmp_capabilities")
        yield ask


def move_mouse(path):
    """Up and to the left"""
    with monitor_of(path) as ask:
        for _ in range(20):
            ask("input-send-event", events=[{"type": "rel", "data": {"axis": a, "value": -5}} for a in "xy"])
            time.sleep(.05)
    time.sleep(2)


def choose(path, log, picture, up):
    """Opens the start menu and takes the entry `up` lines above the last one,
    "No graphics acceleration". """
    while "Querying GOP" not in log.read_text(errors="replace"):
        time.sleep(.05)
    time.sleep(1)
    with monitor_of(path) as ask:
        for key in ["esc"] + ["down"] * 20 + ["up"] * up + ["ret"]:
            if key == "ret":
                time.sleep(1)  # until the menu is drawn
                ask("screendump", filename=str(picture), format="png")
            ask("send-key", keys=[{"type": "qcode", "data": key}])
            time.sleep(.15)


def run(args, work, image, name, expect, model=(), stop=None, card="intel_gpu.py"):
    """One start of the guest. `stop`: pull the plug at this line."""
    log, sock = args.output / f"{name}.log", work / "gpu.sock"
    log.write_bytes(b"")
    with (args.output / f"{name}-model.log").open("w") as out:
        card = subprocess.Popen([sys.executable, ROOT / "tests/drivers" / card, "--socket", sock, "--picture",
                                 args.output / f"{name}.png", "--id", args.id, *model], stdout=out, stderr=out)
        try:
            while not sock.exists():
                time.sleep(.05)
            command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "2048",
                       "-machine", "q35,memory-backend=ram", "-global", "q35-pcihost.pci-hole64-size=0", "-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=0", "-display", "none", "-vga", "std", "-nic", "none",
                       "-object", "memory-backend-memfd,id=ram,size=2048M,share=on", "-no-reboot",
                       "-serial", f"file:{log.resolve()}",
                       "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
                       "-drive", f"if=none,id=os,format=raw,cache=unsafe,file={image}", "-device", "ide-hd,drive=os,bus=ide.0",
                       "-device", '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"%s"}}' % sock]
            monitor = work / "qmp"
            up = {"menu": 0, "pointer": 2, "module": 3, "2d": 4}.get(name.split("-")[0])
            if up is not None:
                command += ["-qmp", f"unix:{monitor},server=on,wait=off"]
            attach = vm_preview.standalone_monitor(command)
            start, result = time.monotonic(), "timeout"
            with vm_process(command) as vm:
                attach(vm, log)
                if up is not None:
                    choose(monitor, log, (args.output / f"{name}-menu.png").resolve(), up)
                while time.monotonic() - start < args.limit and vm.poll() is None:
                    text = log.read_text(errors="replace")
                    if re.search("KERNEL PANIC|FATAL|No bootable option|End Crash Report", text):
                        result = "panic"
                        break
                    if re.search(stop or expect, text):
                        result = "PASS"
                        break
                    time.sleep(.02)
                if result == "PASS" and name.startswith("module"):
                    time.sleep(20)  # until the login screen stands
                if result == "PASS" and name.startswith(("pointer", "module")):
                    move_mouse(monitor)
                if stop:
                    vm.kill()
        finally:
            try:
                card.wait(5)
            except subprocess.TimeoutExpired:
                card.kill()
            sock.unlink(missing_ok=True)
    print(f"{result:8} {name}, {time.monotonic() - start:.0f} s", flush=True)
    if result != "PASS":
        print("\n".join(log.read_text(errors="replace").splitlines()[-25:]))
    if result == "PASS" and name in ("module", "module-monitor", "module-lit", "module-hang"):
        told = (args.output / f"{name}-model.log").read_text()
        seen = re.search(r"picture: .* (\d+) colours", told)
        light = re.search(r"backlight: (\d+)%", told)
        print("        ", seen[0] if seen else "no picture", "", light[0] if light else "no backlight")
        # A display that was off gets a level one can see, else that of the firmware stays.
        level = {"module": "80", "module-lit": "40", "module-hang": "40"}.get(name)
        # The test pattern has a few hundred colours.
        return bool(seen) and int(seen[1]) > 1000 and (level is None or bool(light) and light[1] == level)
    if result == "PASS" and name in ("module-gone", "module-deaf", "module-slow"):  # the screen was left alone
        told = (args.output / f"{name}-model.log").read_text()
        return ("of the firmware" in told and "switched off 0 times" in told and "built-in display: on" in told
                and "backlight: 40%" in told)
    if result == "PASS" and name == "pointer":
        shown = [l for l in (args.output / "pointer-model.log").read_text().splitlines() if l.startswith("pointer:")]
        print("        ", *shown)
        place = re.search(r"pixels at (\d+),(\d+)", "".join(shown))
        return bool(place) and int(place[1]) < 512 and int(place[2]) < 384  # it started in the middle
    return result == "PASS"


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--build", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    p.add_argument("--desktop", type=Path, metavar="SYSROOT", help="compare the desktop with and without the card")
    p.add_argument("--module", type=Path, help="i915.mod, tested as the start menu offers it, needs --desktop."
                   " With an empty file the desktop has to start without it")
    p.add_argument("--limit", type=float, default=60, help="seconds for each start")
    p.add_argument("--id", default="9b41", help="device ID of the model")
    p.add_argument("--only", help="regular expression for the names of the checks")
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/Intel 2D start")
    ran = r"[\s\S]*2D acceleration after 20 s: "
    off = "off after failed starts"
    checks = [
        ("normal", "2D acceleration: only starts from its entry in the start menu", ["--firmware"], None),
        ("2d-firmware", DRAWN + ran + "running", ["--firmware"], None),
        ("2d-settings", DRAWN + ran + "running", ["--firmware", "c4902030"], None),
        ("2d-tiled", r"ctl=84000400" + ran + r"firmware picture is tiled or compressed\s[\s\S]*ctl=84000400[\s\S]*wanted: ", ["--firmware", "84000400"], None),
        ("2d-plain-hang", "scratch fill did not complete" + ran + "scratch fill", ["--firmware", "--fault", "hang"], None),
        ("2d-plain-lose", GOOD + r"[\s\S]*pattern: (?!60)\d+ fills, copied false" + ran + "BCS submission or completion lost",
         ["--firmware", "--fault", "lose"], None),
        ("menu", r"gpu=off[\s\S]*2D acceleration: only starts from its entry", ["--firmware"], None),
        ("2d", r"gpu=intel2d[\s\S]*memory types: 03030303 before, 00030303 now[\s\S]*first copy on the screen: correct"
         r"[\s\S]*pattern: 60 fills, copied true, 4800 of 4800 pixels, 0 outside" + ran + "running",
         ["--firmware", "--notebook"], None),
        ("2d-hang", "scratch fill did not complete" + ran + "scratch fill",
         ["--firmware", "--notebook", "--fault", "hang"], None),
        ("2d-lose", r"first copy on the screen: correct" + ran + "BCS submission or completion lost",
         ["--firmware", "--notebook", "--fault", "lose"], None),
        ("2d-freeze1", "", ["--firmware"], GOOD),
        ("2d-freeze2", "", ["--firmware"], GOOD),
        ("2d-after", off, ["--firmware"], None),
        ("2d-again", off, ["--firmware"], None),
    ]
    if args.desktop:
        checks = [("pointer", r"gpu=pointer[\s\S]*hardware pointer: running" + ran + "running",
                   ["--firmware"], None),
                  ("2d-with", DRAWN + ran + "running", ["--firmware"], None),
                  ("2d-without", ran + "firmware picture is tiled or compressed", ["--firmware", "84000400"], None)]
    if args.desktop and args.module:
        shown = r"gpu=i915[\s\S]*Desktop on Intel graphics driver[\s\S]*Userspace started"
        shown_later = r"[\s\S]*Desktop on Intel graphics driver[\s\S]*Userspace started"
        without = r"no picture for the desktop[\s\S]*Userspace started"
        state = str(args.output / "state.json")
        checks = [("module", shown, ["--panel", "--reserved", "--save", state], None),
                  ("module-lit", shown, ["--panel", "--lit", state], None),  # the screen is on before the driver
                  ("module-monitor", shown, [], None),
                  # The engines hang, the card is gone, the panel is silent, or it is ready after the desktop.
                  ("module-hang", r"wedged on init" + shown_later, ["--panel", "--lit", state, "--fault", "hang"], None),
                  ("module-gone", without, ["--panel", "--lit", state, "--fault", "gone"], None),
                  ("module-deaf", r"its picture stays as it is[\s\S]*" + without,
                   ["--panel", "--lit", state, "--fault", "deaf"], None),
                  ("module-slow", without + r"[\s\S]*too late, the desktop uses the screen|too late, the desktop"
                   r" uses the screen[\s\S]*Userspace started", ["--panel", "--lit", state, "--fault", "slow"], None)]
        if args.module.stat().st_size == 0:
            checks = [("module-broken", r"Module i915: [\s\S]*no picture for the desktop[\s\S]*Userspace started", [], None)]
    good = True
    with tempfile.TemporaryDirectory(prefix="anyos-intel-") as work:
        work = Path(work)
        if args.desktop and args.module:
            place = args.desktop / "System/Drivers/modules"
            place.mkdir(parents=True, exist_ok=True)
            shutil.copy(args.module, place / "i915.mod")
        if args.desktop:
            image = args.output / "disk.img"
            subprocess.run([args.build / "buildsystem/mkimage", "--uefi", "--bootloader", args.build / "bootx64.efi",
                            "--kernel", args.build / "kernel/x86_64-anyos/release/anyos_kernel.elf", "--output", image,
                            "--image-size", "4096", "--sysroot", args.desktop, "--reset"],
                           check=True, stdout=subprocess.DEVNULL)
        else:
            image = build_image(work, args.build, [], [])
        for name, expect, model, stop in checks:
            if not args.only or re.search(args.only, name):
                good &= run(args, work, image, name, expect, model, stop)
        if args.desktop:
            image.unlink()
    return 0 if good else 1


if __name__ == "__main__":
    sys.exit(main())
