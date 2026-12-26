#!/usr/bin/env python3
"""Who gets a picture of the screen: Screenshot, VNC and RDP do, other programs only after a question.

Needs xvfb-run -a and a 4096 MiB image of anyOS, as rdp_desktop.py.
"""
from pathlib import Path
import re
import secrets
import socket
import struct
import tempfile
import time

from cryptography.hazmat.decrepit.ciphers.algorithms import TripleDES
from cryptography.hazmat.primitives.ciphers import Cipher, modes

from linux_gui import boot, check, parser
from qmp_mouse import pointer
from rdp_desktop import capture, client, stage

DENY, ALLOW = (799, 107), (930, 107)
VNC_PASSWORD = b"testonly"


class Viewer:
    """A VNC client that only knows uncompressed pictures and plain areas"""

    def __init__(self, port):
        self.sock = socket.create_connection(("127.0.0.1", port), 20)
        self.sock.settimeout(30)
        check(self.read(12) == b"RFB 003.008\n", "unexpected protocol")
        self.sock.sendall(b"RFB 003.008\n")
        check(2 in self.read(self.read(1)[0]), "no sign-in with a password")
        self.sock.sendall(b"\2")
        key = bytes(int(f"{b:08b}"[::-1], 2) for b in VNC_PASSWORD)
        des = Cipher(TripleDES(key * 3), modes.ECB()).encryptor()
        self.sock.sendall(des.update(self.read(16)))
        check(self.read(4) == bytes(4), "wrong password")
        self.sock.sendall(b"\1")
        self.width, self.height = struct.unpack(">HH", self.read(4))
        self.bytes = self.read(16)[0] // 8
        self.read(struct.unpack(">I", self.read(4))[0])
        self.sock.sendall(struct.pack(">BxHii", 2, 2, 2, 0))
        self.seen = bytearray(self.width * self.height * self.bytes)

    def read(self, count):
        data = b""
        while len(data) < count:
            part = self.sock.recv(count - len(data))
            check(part, "the server ended the connection")
            data += part
        return data

    def ask(self, whole=False):
        self.sock.sendall(struct.pack(">BBHHHH", 3, not whole, 0, 0, self.width, self.height))

    def update(self):
        """Wait for one update. Returns the number of changed pixels."""
        while (kind := self.read(1)[0]) != 0:
            check(kind == 3, f"unexpected message {kind}")
            self.read(struct.unpack(">3xI", self.read(7))[0])
        changed = 0
        for _ in range(struct.unpack(">xH", self.read(3))[0]):
            x, y, w, h, encoding = struct.unpack(">HHHHi", self.read(12))
            check(encoding in (0, 2), "unexpected encoding")
            row = w * self.bytes
            if encoding == 2:
                check(self.read(4) == bytes(4), "only plain areas are expected")
                pixels = self.read(self.bytes) * (w * h)
            else:
                pixels = self.read(row * h)
            for line in range(h):
                at = ((y + line) * self.width + x) * self.bytes
                self.seen[at:at + row] = pixels[line * row:(line + 1) * row]
            changed += w * h
        return changed

    def type(self, text):
        for key in [ord(c) for c in text]:
            for down in (1, 0):
                self.sock.sendall(struct.pack(">BBxxI", 4, down, key))
            time.sleep(.05)

    def key(self, keysym):
        self.sock.sendall(struct.pack(">BBxxI", 4, 1, keysym) + struct.pack(">BBxxI", 4, 0, keysym))


def watch(port, password, seconds, output):
    from PIL import Image
    viewer = Viewer(port)
    viewer.ask(True)
    viewer.update()
    viewer.type("root")
    viewer.key(0xFF09)
    viewer.type(password.decode())
    viewer.key(0xFF0D)
    start, updates, changed = time.monotonic(), 0, 0
    while time.monotonic() - start < seconds:
        viewer.ask()
        changed += viewer.update()
        updates += 1
    image = Image.frombytes("RGB", (viewer.width, viewer.height), bytes(viewer.seen), "raw", "BGRX")
    image.save(output)
    print(f"VNC {seconds} s: {updates} updates, {changed} pixels", flush=True)
    check(updates > seconds and len(image.resize((64, 48)).getcolors(3072)) > 30, "no desktop over VNC")
    viewer.sock.close()


def main():
    cli = parser()
    cli.add_argument("--port", type=int, default=23390)
    cli.add_argument("--client", default="xfreerdp")
    cli.add_argument("--seconds", type=int, default=180, help="how long to watch over VNC")
    args = cli.parse_args()
    args.avc = False
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    password = secrets.token_hex(16).encode()

    def forward(cmd):
        cmd[cmd.index("-netdev") + 1] += f",hostfwd=tcp:127.0.0.1:{args.port + 1}-:5900"
        return cmd
    args.adjust_qemu = forward
    with tempfile.TemporaryDirectory() as scratch:
        disk, qmp = stage(args, Path(scratch), password), str(Path(scratch) / "qmp")
        with boot(args, disk, rdp_port=args.port, qmp=qmp) as guest:
            def fixture(action):
                output = guest.command("rdptest " + action, 60)
                check(b"rdptest: OK" in output, f"{action} failed")
                return output

            with pointer(guest, qmp) as click:
                for answer, name in ((DENY, b"refused"), (ALLOW, b"allowed")):
                    guest.enter("rdptest screen")
                    guest.wait(rb"rdptest: no picture of 1024x768", 30)
                    time.sleep(3)
                    guest.screenshot("question")
                    click(answer, "down", "up")
                    guest.wait(rb"rdptest: " + name, 30)
                    check(b"rdptest: OK" in guest.wait(guest.done, 10), "unexpected picture")
                    time.sleep(2)
            print("Consent: PASS", flush=True)
            fixture("password")
            fixture("vnc")
            guest.command("svc start vncd")
            guest.wait(rb"vncd: listening on", 30)
            watch(args.port + 1, password, args.seconds, args.output / "vnc.png")
            print("VNC: PASS", flush=True)
            fixture("enable")
            time.sleep(1)
            pin = re.search(rb"rdptest: fingerprint ([a-f0-9]{64})", fixture("pin"))
            check(pin, "missing certificate fingerprint")
            with client(args, pin[1].decode(), password) as proc:
                guest.wait(rb"rdpd: active 1024x768", 20)
                time.sleep(4)
                check(proc.poll() is None, "client disconnected")
                picture = capture(args.output / "rdp.png")
                check(len(picture.resize((64, 48)).getcolors(3072)) > 30, "no desktop over RDP")
            print("RDP: PASS", flush=True)
            guest.enter("open /Applications/Screenshot.app")
            time.sleep(6)
            guest.screenshot("screenshot-app")
            guest.command("killall Screenshot")
            guest.command("cp /System/bin/rdptest /Applications/Screenshot.app/Screenshot")
            output = guest.command("/Applications/Screenshot.app/Screenshot exec")
            check(b"rdptest: replacing" in output and b"rdptest: OK" in output, "wrong rights after exec")
            print("Replaced program: PASS", flush=True)
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
