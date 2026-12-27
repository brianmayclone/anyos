#!/usr/bin/env python3
"""Exercise ARM64 xHCI input and storage beside VirtIO MMIO and secondary NVMe.

Uses a temporary overlay for the raw boot disk. The only input devices are
the USB keyboard and tablet. No login, host USB devices or network required.
"""
import argparse
import json
from pathlib import Path
import re
import socket
import struct
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


class Qmp:
    def __init__(self, stream):
        self.stream = stream
        if "QMP" not in json.loads(stream.readline()):
            raise RuntimeError("missing QMP greeting")
        self.request("qmp_capabilities")

    def request(self, name, **args):
        self.stream.write(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
        self.stream.flush()
        while True:
            result = json.loads(self.stream.readline())
            if "error" in result:
                raise RuntimeError(result["error"])
            if "return" in result:
                return result["return"]

    def key(self, code):
        self.request("send-key", keys=[{"type": "qcode", "data": code}], **{"hold-time": 100})

    def screenshot(self, path):
        self.request("screendump", filename=str(path))
        with path.open("rb") as f:
            if f.readline().strip() != b"P6":
                raise RuntimeError("expected binary PPM")
            width, height = map(int, f.readline().split())
            if f.readline().strip() != b"255":
                raise RuntimeError("expected 8-bit RGB")
            rgb = f.read()
        if len(rgb) != 3 * width * height or width < 640 or height < 400:
            raise RuntimeError(f"unexpected display {width}x{height}")
        # Ignore the top and bottom quarters, including clocks and status.
        stride = width * 3
        return rgb[stride * (height // 4):stride * (height * 3 // 4)]


def wait(proc, log, pattern, seconds, offset=0):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if proc.poll() is not None:
            raise RuntimeError(f"QEMU exited {proc.returncode}")
        text = log.read_text(errors="replace")[offset:]
        if re.search(r"kernel panic|panicked at", text, re.I):
            raise RuntimeError("kernel panic")
        match = re.search(pattern, text)
        if match:
            return match
        time.sleep(.2)
    raise TimeoutError(f"missing guest marker: {pattern}")


def exercise(proc, qmp, work):
    log = work / "serial"
    wait(proc, log, r"login: ui ready", 80)
    wait(proc, log, r"virtio-blk: capacity=\d+ sectors", 2)
    wait(proc, log, r"Mounted exFAT at '/' .*device 0\)", 2)
    nvme = wait(proc, log, r"NVMe: disk (\d+):", 3)[1]
    usb = wait(proc, log, r"USB Storage: registered as disk (\d+) ", 15)[1]
    if len({"0", usb, nvme}) != 3:
        raise RuntimeError(f"disk ID collision: VirtIO=0, NVMe={nvme}, USB={usb}")
    wait(proc, log, r"secondary NVMe read\+flush=true", 3)
    wait(proc, log, rf"USB disk {usb} flush=true", 3)
    wait(proc, log, rf"disk={usb} part=Some\(0\) start=2048 size=32768", 3)
    wait(proc, log, r"xHCI: PCI interrupt received", 8)
    print(f"PASS exFAT on VirtIO disk 0, NVMe disk {nvme} read+flush, "
          f"USB disk {usb} MBR+flush, xHCI interrupt", flush=True)

    for kind in ("Keyboard", "Pointer"):
        wait(proc, log, rf"\[USB-HID\] registered {kind} \(addr=\d+, [^\n]*Xhci\)", 3)
    mice = qmp.request("query-mice")
    if not any(m["current"] and m["absolute"] and "Tablet" in m["name"] for m in mice):
        raise RuntimeError(f"expected selected USB tablet: {mice}")

    # The hardware cursor is not necessarily included in screendump. Check
    # the compositor's independent, periodic account of its screen position.
    offset = len(log.read_text(errors="replace"))
    x, y = 6144, 24576
    qmp.request("input-send-event", events=[
        {"type": "abs", "data": {"axis": "x", "value": x}},
        {"type": "abs", "data": {"axis": "y", "value": y}},
    ])
    wait(proc, log, r"\[USB-HID\] dev \d+ \(Pointer\) data: n=", 5)

    # Escape first puts both a returning user and a fresh image in the picker.
    # Right opens the account panel. Escape must restore the picker. Compare
    # sampled RGB channels to tolerate caret blinks and avatar highlighting.
    frame = work / "screen.ppm"
    time.sleep(.8)
    qmp.key("esc")
    wait(proc, log, r"\[USB-HID\] dev \d+ \(Keyboard\) data: n=", 5)
    time.sleep(.8)
    before = qmp.screenshot(frame)
    qmp.key("right")
    time.sleep(1)
    opened = qmp.screenshot(frame)
    qmp.key("esc")
    time.sleep(1)
    closed = qmp.screenshot(frame)

    def changes(a, b):
        if len(a) != len(b):
            raise RuntimeError("display size changed during input")
        return sum(abs(p - q) > 16 for p, q in zip(a[::11], b[::11]))

    changed = changes(before, opened)
    residual = changes(before, closed)
    if changed < 400 or residual > changed // 2:
        raise RuntimeError(f"keyboard panel transition failed: changed={changed}, residual={residual}")
    print(f"PASS USB keyboard opened and closed the account panel ({changed}, {residual})", flush=True)

    heartbeat = wait(proc, log, r"\[cursor-hb\] virt=\((\d+),(\d+)\) on M\d+ \((\d+)x(\d+)\)",
                     45, offset)
    px, py, width, height = map(int, heartbeat.groups())
    if abs(px - x * (width - 1) // 32767) > 1 or abs(py - y * (height - 1) // 32767) > 1:
        raise RuntimeError(f"unexpected compositor position {px},{py} on {width}x{height}")
    print(f"PASS USB tablet reached compositor at {px},{py} on {width}x{height}")


def run(kernel, image, work, fail_flush):
    its = "off" if fail_flush else "on"
    for name, mib in (("nvme", 64), ("usb", 32)):
        with (work / name).open("xb") as disk:
            disk.truncate(mib << 20)
            # A recognizable MBR checks that the USB block backend read sector zero.
            if name == "usb":
                disk.seek(446)
                disk.write(struct.pack("<4xB3xII", 0x82, 2048, 32768))
                disk.seek(510)
                disk.write(b"\x55\xaa")
    qmp_path = work / "qmp"
    serial = work / "serial"
    args = [
        "qemu-system-aarch64", "-machine", f"virt,gic-version=3,its={its}", "-cpu", "max",
        "-smp", "2", "-m", "512M", "-nic", "none", "-display", "none", "-monitor", "none",
        "-no-reboot", "-serial", f"file:{serial}", "-kernel", kernel,
        "-qmp", f"unix:{qmp_path},server=on,wait=off",
        "-drive", f"if=none,id=os,file={image},format=raw,snapshot=on",
        "-device", "virtio-blk-device,drive=os", "-device", "virtio-gpu-device",
        "-device", "qemu-xhci,id=xhci,addr=2",
        "-device", "usb-kbd,bus=xhci.0,port=1",
        "-device", "usb-tablet,bus=xhci.0,port=2",
        "-drive", f"if=none,id=secondary,file={work / 'nvme'},format=raw",
        "-device", "nvme,drive=secondary,serial=anyOS-test,addr=3",
    ]
    if fail_flush:
        args += ["-S", "-blockdev", f"driver=file,node-name=under,filename={work / 'usb'}",
                 "-blockdev", "driver=blkdebug,node-name=stick,image=under,"
                 "inject-error.0.event=none,inject-error.0.iotype=flush,inject-error.0.errno=5",
                 "-trace", "scsi_disk_new_request"]
    else:
        args += ["-drive", f"if=none,id=stick,file={work / 'usb'},format=raw",
                 "-device", "usb-storage,bus=xhci.0,port=3,drive=stick"]
    with (work / "trace").open("wb") as trace, subprocess.Popen(args, stderr=trace) as proc:
        try:
            for _ in range(100):
                if qmp_path.exists() or proc.poll() is not None:
                    break
                time.sleep(.05)
            with socket.socket(socket.AF_UNIX) as sock:
                sock.settimeout(8)
                sock.connect(str(qmp_path))
                with sock.makefile("rwb") as stream:
                    qmp = Qmp(stream)
                    if fail_flush:
                        # Dirty our disposable node before attaching it. Otherwise
                        # QEMU can coalesce a flush without calling blkdebug.
                        qmp.request("human-monitor-command", **{
                            "command-line": 'qemu-io stick "write 1M 512"'})
                        qmp.request("device_add", driver="usb-storage", bus="xhci.0",
                                    port="3", drive="stick")
                        qmp.request("cont")
                        wait(proc, serial, r"INTx INTID=37 vector=", 10)
                        wait(proc, serial, r"USB disk 12 flush=false", 10)
                        wait(proc, serial, r"xHCI: PCI interrupt received", 10)
                        if b"data=35 00 00 00 00 00 00 00 00 00" not in (work / "trace").read_bytes():
                            raise RuntimeError("no SYNCHRONIZE CACHE (10)")
                        print("PASS xHCI INTx and injected USB flush failure")
                    else:
                        exercise(proc, qmp, work)
                        wait(proc, serial, r"MSI-X via ITS device=16 vector=", 2)
        except Exception:
            print((work / "trace").read_text(errors="replace")[-1000:])
            if serial.exists():
                lines = serial.read_text(errors="replace").splitlines()
                print("\n".join(line for line in lines if re.search(
                    r"USB|xHCI|PCI\]|NVMe|login:|cursor-hb|panic|fault|Mounted exFAT", line))[-4000:])
                print("\n".join(lines[-8:]))
            raise
        finally:
            proc.terminate()
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.wait()


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kernel", type=Path, nargs="?", default=ROOT / "build/arm64/kernel.elf")
    parser.add_argument("image", type=Path, nargs="?", default=ROOT / "build/arm64/anyos.img")
    args = parser.parse_args()
    for fail_flush in (False, True):
        with tempfile.TemporaryDirectory() as work:
            run(args.kernel.resolve(), args.image.resolve(), Path(work), fail_flush)
