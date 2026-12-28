#!/usr/bin/env python3
"""Install own drivers in small anyOS guests and start them again and again.

Every case has its own disk and a plan with one line for each start: iNAME
installs /mods/NAME.mod, rNAME removes, l lists, pNAME shows what it printed, a signs in,
o makes the list writable for everyone, c takes that back, sN waits N seconds and b restarts in an
orderly way. uWORD does it as an administrator that nobody asked, and xNAME
installs from a program that is not driverctl. An
expectation is a list of texts that the kernel log of a start has to contain,
in this order. "!TEXT" must not appear. The power is cut when the last text
appeared, or when the guest restarts.
"""
import argparse
import mmap
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

from module_boot import FLAGS, ROOT
import vm_preview
from vm_process import vm_process

FAULTS = {"good": 0, "crashes": 1, "hangs": 2, "later": 3, "fails": 4, "taken": 0, "foreign": 0, "holder": 5}
STARTS = "starting, installed by the owner"
CRASHED = "The_computer_stopped_unexpectedly"
# In a file of the guest, which only the host changes. The last byte is the number.
COUNTER = b"anyOS own drivers, this start: "
# What the console does at each start, unless a driver is faster in stopping it.
CASES = {
    "restart": [
        ("igood itaken iforeign l b", ["installed-good", "refused-A_driver_of_anyOS", "refused-It_was_built_for_another",
                                       "list-good_waiting", "restart"]),
        ("s2 l pgood b", ["holds a device", "sees only its device", "looked from a thread",
                          "list-good_running", r"printed-\d+_sees_only_its_device", "restart"]),
        ("s2 l rgood l b", [STARTS, "list-good_running", "removed-good", "list-'", "restart"]),
        ("l", ["!" + STARTS, "list-'", "DONE"])],
    "rights": [
        ("xgood l igood xgood uilater urgood l", [
            "stranger-refused-good", "list-'", "installed-good", "stranger-refused-good",
            "refused-nobody_allowed_it", "kept-good", "list-good_waiting", "DONE"])],
    "crash": [
        ("igood icrashes b", ["installed-crashes", "restart"]),
        ("s600", [STARTS, r"In the driver: crashes \+ 0x", "EXCEPTION"]),
        ("l b", ["!" + STARTS, "list-good_blocked_" + CRASHED + ".*crashes_blocked_" + CRASHED, "restart"]),
        ("igood l b", ["!" + STARTS, "installed-good", "list-crashes_blocked.*good_waiting", "restart"]),
        ("s2 l", [STARTS, "list-crashes_blocked.*good_running", "DONE"])],
    "later": [
        ("ilater b", ["installed-later", "restart"]),
        ("a s600", [STARTS, "signed-in", r"KERNEL PANIC|EXCEPTION"]),
        ("l", ["!" + STARTS, "list-later_blocked", "DONE"])],
    "power-cut": [
        ("igood b", ["installed-good", "restart"]),
        ("s600", [STARTS, "textmode_console spawned"]),
        ("l", ["!" + STARTS, "list-good_blocked", "DONE"])],
    "open-list": [
        ("igood o b", ["installed-good", "opened", "restart"]),
        # It is not trusted, but it is not replaced by a new one either.
        ("l ilater l c b", ["!" + STARTS, "cannot be read, none of its drivers loads", "list-'",
                            "refused-The_list_of_installed_drivers_cannot_be_read", "list-'", "closed", "restart"]),
        ("s2 l", [STARTS, "list-good_running", "DONE"])],
    "proof": [
        ("igood ihangs ifails b", ["installed-fails", "restart"]),
        ("a s63 l", [STARTS, "signed-in", "runs with its own drivers",
                     "list-good_running.*hangs_blocked_It_did_not_finish.*fails_blocked_anyos_module_init_returned_-5"]),
        ("s2 l", [STARTS, "list-good_running.*hangs_blocked.*fails_blocked", "DONE"])],
}


def source():
    return subprocess.run([sys.executable, ROOT / "scripts/with_source.py"], check=True, capture_output=True,
                          text=True).stdout.strip()


def build(work, output):
    root = work / "root"
    for folder in ("mods", "System/bin", "System/etc", "System/users", "System/Drivers/modules"):
        (root / folder).mkdir(parents=True)
    kernel = source()
    for name, fault in FAULTS.items():
        subprocess.run(["clang", *FLAGS, "-I", ROOT / "drivers/module/include", f"-DFAULT={fault}",
                        f'-DANYOS_MODULE="{name}"', f'-DANYOS_KERNEL="{"0123" if name == "foreign" else kernel}"',
                        "-c", ROOT / "tests/drivers/own_driver.c", "-o", root / f"mods/{name}.mod"], check=True)
    for name in ("taken", "holder"):
        shutil.copy(root / f"mods/{name}.mod", root / "System/Drivers/modules")
    (root / "System/etc/modules.conf").write_text("holder\n")
    (root / "System/users/passwd").write_text("root::0:0:Root:/\nadmin::1000:0:Local administrator:/\n")
    (root / "System/users/group").write_text("root:0:root,admin\n")
    for program, flags in {"textmode_console": [], "driverctl": ["-DDRIVERCTL"]}.items():
        subprocess.run(["clang", "--target=x86_64-unknown-none", "-nostdlib", "-static", "-fuse-ld=bfd",
                        "-ffreestanding", "-fno-stack-protector", "-fno-pic", "-mno-red-zone", "-mgeneral-regs-only",
                        "-O1", "-Wall", "-Wextra", "-Werror", *flags,
                        "-Wl,-Ttext-segment=0x08000000,-z,noexecstack,--build-id=none",
                        ROOT / "tests/drivers/own_console.c", "-o", root / "System/bin" / program], check=True)
    images = {}
    for name, starts in CASES.items():
        (root / "start").write_bytes(COUNTER + b"0")
        (root / "plan").write_text("".join(plan + "\n" for plan, _ in starts))
        images[name] = work / f"{name}.img"
        subprocess.run([output / "buildsystem/mkimage", "--uefi", "--bootloader", output / "bootx64.efi",
                        "--kernel", output / "kernel/x86_64-anyos/release/anyos_kernel.elf", "--output", images[name],
                        "--sysroot", root, "--image-size", "192", "--reset"], check=True, stdout=subprocess.DEVNULL)
    return images


def count(image, number):
    """Tells the console which line of the plan it is."""
    with image.open("r+b") as disk, mmap.mmap(disk.fileno(), 0) as data:
        at = data.find(COUNTER)
        assert at >= 0 and data.find(COUNTER, at + 1) < 0, "the counter has to be there once"
        data[at + len(COUNTER)] = ord(str(number))


def first_missing(texts, log):
    """The first of these texts that does not follow the ones before it."""
    at = 0
    for text in texts:
        found = re.compile(text).search(log, at)
        if not found:
            return text
        at = found.end()
    return None


def start(image, log, wanted, ovmf):
    """Returns what is missing or wrong."""
    log.write_bytes(b"")
    command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "1024", "-machine", "q35",
               "-display", "none", "-vga", "std", "-nic", "none", "-no-reboot", "-serial", f"file:{log.resolve()}",
               "-drive", f"if=pflash,readonly=on,format=raw,file={ovmf}",
               "-drive", f"if=none,id=os,format=raw,file={image}", "-device", "ide-hd,drive=os,bus=ide.0",
               "-device", "edu", "-device", "edu", "-device", "qemu-xhci"]
    never = [w[1:] for w in wanted if w[0] == "!"]
    texts = [w for w in wanted if w[0] != "!"]
    restarts = wanted[-1] == "restart"
    attach = vm_preview.standalone_monitor(command)
    begin = time.monotonic()
    with vm_process(command) as vm:
        attach(vm, log)
        while time.monotonic() - begin < 100:
            text = log.read_text(errors="replace")
            # Hidden from the driver, so a mistake shows at once.
            bad = [w for w in [*never, "sees devices in use", "misses its device"] if re.search(w, text)]
            if bad:
                return "found " + bad[0]
            missing = first_missing(texts, text)
            if missing is None and (not restarts or vm.poll() is not None):
                return ""
            if vm.poll() is not None:
                break
            time.sleep(.05)
        return f"missing {missing or 'the end of the guest'}"


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--build", type=Path, default=ROOT / "build")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--case", action="append", choices=CASES, default=[])
    parser.add_argument("--logs", type=Path, required=True)
    args = parser.parse_args()
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "anyOS Studio/Own drivers")
    args.logs.mkdir(parents=True, exist_ok=True)
    failed = False
    with tempfile.TemporaryDirectory(prefix="anyos-own-") as work:
        images = build(Path(work), args.build)
        for name in args.case or CASES:
            begin = time.monotonic()
            for number, (_, wanted) in enumerate(CASES[name], 1):
                count(images[name], number)
                wrong = start(images[name], args.logs / f"{name}-{number}.log", wanted, args.ovmf)
                if wrong:
                    break
            failed |= bool(wrong)
            print(f"{name}: {f'FAIL at start {number}, {wrong}' if wrong else 'PASS'}, "
                  f"{time.monotonic() - begin:.0f} s", flush=True)
    raise SystemExit(failed)


if __name__ == "__main__":
    main()
