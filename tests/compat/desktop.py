"""Reusable offline snapshot with a logged-in terminal and QMP mouse."""
from contextlib import contextmanager
import json
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time

from compat.run import Guest


def options(parser, output):
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/qemu/OVMF.fd")
    parser.add_argument("--image", default="build/anyos-uefi.img")
    parser.add_argument("--output", type=Path, default=Path(output))


@contextmanager
def desktop(args, *, extra_devices=(), reboot=False, memory_mib=2048, vga="std",
            login=True, snapshot=True, network=False, record=False, extra_drives=(), display="none", cores=4, relative=False):
    args.output.mkdir(parents=True, exist_ok=True)
    log = args.output.resolve() / "guest.log"
    with tempfile.TemporaryDirectory() as work, socket.socket(socket.AF_UNIX) as sock:
        monitor = str(Path(work) / "monitor")
        cmd = [args.qemu, "-enable-kvm", "-cpu", "host", "-smp", str(cores), "-m", str(memory_mib),
               "-display", display, "-vga", vga, "-no-reboot", "-nic", "user,model=virtio-net-pci" if network else "none",
               "-drive", f"if=pflash,readonly=on,format=raw,file={args.ovmf}",
               "-drive", f"if=none,id=os,format={'qcow2' if str(args.image).endswith('.qcow2') else 'raw'},"
                         f"snapshot={'on' if snapshot else 'off'},file={args.image}",
               "-device", "ahci,id=ahci0", "-device", "ide-hd,drive=os,bus=ahci0.0",
               "-qmp", f"unix:{work}/qmp,server=on,wait=off",
               "-serial", f"file:{log}", "-monitor", f"unix:{monitor},server=on,wait=off"]
        if relative:
            # Without the pointer of VMware the mouse tells distances, as a real one does.
            cmd.extend(["-machine", "vmport=off"])
        if record:
            cmd.extend(["-monitor", f"unix:{work}/capture,server=on,wait=off"])
        for drive in extra_drives:
            cmd.extend(["-drive", drive])
        for device in extra_devices:
            cmd.extend(["-device", device])
        with subprocess.Popen(cmd) as proc:
            try:
                for _ in range(100):
                    if Path(monitor).exists() or proc.poll() is not None:
                        break
                    time.sleep(.1)
                sock.settimeout(8)
                sock.connect(monitor)
                guest = Guest(proc, sock, log, False)
                if login:
                    guest.login(reboot)
                yield guest, Mouse(Path(work) / "qmp")
            finally:
                proc.terminate()
                proc.wait(timeout=10)


class Mouse:
    def __init__(self, path):
        self.path = path

    @contextmanager
    def at(self, x, y):
        with socket.socket(socket.AF_UNIX) as sock:
            sock.settimeout(4)
            sock.connect(str(self.path))
            with sock.makefile("rb") as stream:
                def request(name, **args):
                    sock.sendall(json.dumps({"execute": name, "arguments": args}).encode() + b"\n")
                    while True:
                        msg = json.loads(stream.readline())
                        if "error" in msg:
                            raise RuntimeError(msg)
                        if "return" in msg:
                            return

                def move(px, py):
                    request("input-send-event", events=[
                        {"type": "abs", "data": {"axis": "x", "value": px * 32768 // 1024}},
                        {"type": "abs", "data": {"axis": "y", "value": py * 32768 // 768}}])

                stream.readline()
                request("qmp_capabilities")
                def button(key, down):
                    request("input-send-event", events=[
                        {"type": "btn", "data": {"button": key, "down": down}}])

                move(x, y)
                time.sleep(.15)
                yield move, button

    def drag(self, x, y, dx=0, dy=0, button="left"):
        with self.at(x, y) as (move, press):
            for down in (True, False):
                press(button, down)
                time.sleep(.12)
                if down and (dx or dy):
                    for i in range(1, 13):
                        move(x + dx * i // 12, y + dy * i // 12)
                        time.sleep(.03)
            time.sleep(.25)
