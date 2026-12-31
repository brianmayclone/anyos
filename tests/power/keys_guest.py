#!/usr/bin/env python3
"""Special keys of the firmware up to the desktop, and the button that wakes the
computer from sleep, in a virtual machine.

  python3 tests/power/keys_guest.py --build build/common-base/current \\
      --kernel build/kernel/x86_64-anyos/release/anyos_kernel.elf --output build/power/keys

--kernel needs FATtools, see tests/compat/overlay_files.py.

An own ACPI table brings INT33D6, a WMI device and the ones of Panasonic and
Fujitsu. The battery is asked every
few seconds and then reports the key that the test has chosen. The pictures are
for looking at them. This is a model of the firmware, not a notebook.
"""
from pathlib import Path
import subprocess
import sys
import time

sys.path[:0] = [str(Path(__file__).parents[1] / name) for name in ("assist", "compat")]
from common_base import DISK, overlay
from overlay_files import inject_esp_kernel
from window import boot, check, parser
from sleep_soak import SOURCE, put, until

# push rax; the call for the power settings (726, 7) with "power button: turn off"
# and "lid: sleep"; exit
TURN_OFF = bytes.fromhex("5048c7c0d602000048c7c30700000049c7c2060000400f0548c7c0010000004831db0f05")
LOUDER, MICROPHONE, POWER, ARM, LOUDER_WMI, DISPLAY, MICROPHONE_FLAG = 1, 2, 3, 4, 5, 6, 7


def main():
    cli = parser()
    cli.add_argument("--iasl", default="iasl")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    table = args.output / "keys.aml"
    subprocess.run([args.iasl, "-p", table.with_suffix(""), Path(__file__).with_suffix(".asl")],
                   check=True, stdout=subprocess.DEVNULL)
    disk = args.output / "keys.qcow2"
    base = args.build.resolve()
    args.adjust_qemu = lambda cmd: [
        *cmd, "-machine", "q35", "-global", "ICH9-LPC.disable_s3=0", "-acpitable", f"file={table}",
        "-chardev", "null,id=wish", "-device", "isa-serial,iobase=0x2e8,irq=5,chardev=wish",
        "-audiodev", "none,id=sound", "-device", "intel-hda", "-device", "hda-duplex,audiodev=sound"]
    try:
        overlay(base, disk, [])
        if args.kernel:
            flat = args.output / "kernel.bin"
            subprocess.run(["objcopy", "-O", "binary", args.kernel, flat], check=True)
            inject_esp_kernel(base / DISK, disk, flat)
            flat.unlink()
        with boot(args, disk) as guest:
            log = lambda: guest.log.read_bytes()

            def press(number, name):
                guest.send(f"o /b 0x2ef {number}")
                for shot in range(1, 9):  # the display of a level goes away again
                    time.sleep(1)
                    guest.screenshot(f"{name}-{shot}")

            check(b"Intel=buttons WMI=1 own=1" in log(), "the keys were not found")
            guest.open_terminal()
            put(guest, "s", SOURCE)
            put(guest, "o", TURN_OFF)
            guest.enter("chmod 755 /tmp/s /tmp/o")
            press(LOUDER, "louder")
            press(LOUDER_WMI, "louder-wmi")
            press(MICROPHONE, "microphone")
            press(MICROPHONE_FLAG, "microphone-flag")
            press(DISPLAY, "display")
            guest.key("alt-f4")  # the settings, so that the terminal gets the keys again
            time.sleep(2)
            press(POWER, "power")
            guest.key("esc")
            time.sleep(1)
            guest.screenshot("closed")
            guest.enter("/tmp/o")
            guest.send(f"o /b 0x2ef {ARM}")
            time.sleep(8)
            guest.enter("/tmp/s")
            until("never asleep", lambda: b"suspended" in guest.send("info status"))
            time.sleep(1)
            guest.send("system_wakeup")
            until("does not wake up", lambda: b"[sleep] awake after" in log())
            on = lambda: guest.process.poll() is None
            # Turning off in order takes a few seconds.
            for shot in range(1, 16):
                time.sleep(1)
                check(on(), "the button that woke the computer has turned it off")
                if shot < 5:
                    guest.screenshot(f"woken-{shot}")
            # The same button, pressed later, has to do it.
            guest.send(f"o /b 0x2ef {POWER}")
            until("the power button does not turn it off", lambda: not on())
        print("PASS, now look at the pictures in", args.output)
    finally:
        disk.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
