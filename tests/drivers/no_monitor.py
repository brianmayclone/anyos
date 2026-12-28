#!/usr/bin/env python3
"""The desktop on a modelled Intel card without any monitor (Linux/KVM, OVMF).

    python3 tests/drivers/no_monitor.py --image FILE --output DIR [--firmware-picture] [--id 191b]

For computers in a data centre, see docs/hardware-lab.md. --image comes from
tests/lab/direct.py and starts the driver by itself.
Nobody presses a key. Without --firmware-picture the firmware has no screen
either, so that the driver's picture is the only one there is. Passed: the
desktop runs on the driver, and the card has copied parts of it.
"""
import argparse
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "tests/compat"), str(ROOT / "tests/drivers")]
import vm_preview
from vm_process import vm_process

STEPS = (r"picture: no screen", r"\[OK\] Desktop on Intel graphics driver \(i915\): 1920x1080",
         r"copying by the card works", r"the card has copied \d+ areas, \d+ MiB")
BAD = r"KERNEL PANIC|FATAL|No bootable option|driver stopped|Module: [^\n]*failed|stopped copying"


def told_by_programs(disk):
    """The lines of the 3D tests that matter, once they are done. The pieces of
    their file may lie anywhere on the disk, so only whole lines are looked for.
    Two of them say PASS or FAIL: buffers, and all together."""
    time.sleep(2)
    lines = re.findall(rb"(?:CLIENT (?:PASS|FAIL|WRONG:|/usr/bin/|ended with)|GLES (?:renderer|picture): |\tdeviceName +=)[ -~]*(?=\n)", disk.read_bytes())
    ends = [line for line in lines if re.match(rb"CLIENT (PASS|FAIL) \d", line)]
    return len(ends) > 1 and "\n".join(line.decode() for line in lines)


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument("--image", type=Path, required=True)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    p.add_argument("--id", default="191b")
    p.add_argument("--firmware-picture", action="store_true")
    p.add_argument("--connector", help="the image names this one, which then shows the picture")
    p.add_argument("--plug-after", type=float, metavar="SECONDS", help="somebody connects a monitor then")
    p.add_argument("--plugged", action="store_true", help="a monitor from the start, only nobody at the keyboard")
    p.add_argument("--bios", action="store_true", help="start by BIOS, --image is made for that")
    p.add_argument("--nvme", action="store_true", help="the system is on an NVMe disk")
    p.add_argument("--programs", action="store_true", help="wait for the 3D tests of direct.py --programs too and show what they wrote. "
                   "The model draws nothing, so the picture is wrong there")
    p.add_argument("--limit", type=int, default=180)
    args = p.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "GPU/Intel model without a monitor")
    steps = list(STEPS)
    if args.connector:
        steps[0] = rf"picture: {re.escape(args.connector)} is used without asking"
        steps.append(rf"picture: {re.escape(args.connector)} 1920x1080, 60 Hz wanted, result 0")
    monitor = ["--unplugged"]
    if args.plug_after:
        monitor += ["--plug-after", str(args.plug_after)]
        steps.append(r"picture: \S+, \d+ sizes, the present one stays")
    if args.plugged:
        monitor, steps[0] = [], r"picture: \S+ shows the desktop"
    log = args.output / "serial.log"
    log.write_bytes(b"")
    with tempfile.TemporaryDirectory(prefix="anyos-screen-") as work, (args.output / "model.log").open("w") as told:
        sock = Path(work) / "gpu.sock"
        # What the guest writes stays here, so results can be found in it.
        disk = args.output.resolve() / "written.qcow2"
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-b", args.image.resolve(), "-F",
                        "qcow2" if args.image.suffix == ".qcow2" else "raw", disk], check=True)
        model = subprocess.Popen([sys.executable, ROOT / "tests/drivers/intel_gpu.py", "--socket", sock, "--id", args.id,
                                  "--picture", args.output / "screen.png", *monitor],
                                 stdout=told, stderr=told)
        try:
            while not sock.exists():
                if model.poll() is not None:
                    raise SystemExit("the model did not start, see model.log")
                time.sleep(.05)
            command = ["qemu-system-x86_64", "-enable-kvm", "-cpu", "host", "-smp", "4", "-m", "4096", "-display", "none", "-no-reboot",
                       "-machine", "q35,memory-backend=ram", "-object", "memory-backend-memfd,id=ram,size=4096M,share=on",
                       "-global", "q35-pcihost.pci-hole64-size=0", "-fw_cfg", "name=opt/ovmf/X-PciMmio64Mb,string=0",
                       "-vga", "std" if args.firmware_picture else "none", "-nic", "none", "-serial", f"file:{log.resolve()}",
                       *([] if args.bios else ["-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}"]),
                       "-drive", f"if=none,id=os,format=qcow2,file={disk}", "-device", "nvme,drive=os,serial=test" if args.nvme else "ide-hd,drive=os,bus=ide.0",
                       "-device", '{"driver":"vfio-user-pci","addr":"2.0","socket":{"type":"unix","path":"%s"}}' % sock]
            attach = vm_preview.standalone_monitor(command)
            start, result = time.monotonic(), "timeout"
            with vm_process(command) as vm:
                attach(vm, log)
                while time.monotonic() - start < args.limit and vm.poll() is None:
                    text = log.read_text(errors="replace")
                    if re.search(BAD, text):
                        result = "FAIL"
                        break
                    if all(re.search(s, text) for s in steps) and (not args.programs or told_by_programs(disk)):
                        result = "PASS"
                        time.sleep(15)  # until the sign-in screen stands
                        break
                    time.sleep(.2)
        finally:
            try:
                model.wait(10)  # it saves the picture on the screen
            except subprocess.TimeoutExpired:
                model.kill()
                model.wait()
    text = log.read_text(errors="replace")
    for step in steps:
        found = re.search(rf"[^\n]*{step}[^\n]*", text)
        print("  ", found[0].strip() if found else f"missing: {step}")
    if args.plugged or args.plug_after:
        seen = re.search(r"picture: .* (\d+) colours", (args.output / "model.log").read_text())
        print("  ", seen[0] if seen else "missing: a picture on the screen")
        if not seen or int(seen[1]) < 1000:  # the test pattern has a few hundred
            result = "FAIL"
    if args.programs:
        print(told_by_programs(disk) or "missing: results of the 3D tests")
    if result == "PASS":
        disk.unlink()
    print(f"{result}, {time.monotonic() - start:.0f} s")
    return result != "PASS"


if __name__ == "__main__":
    sys.exit(main())
