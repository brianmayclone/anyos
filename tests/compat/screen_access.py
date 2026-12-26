#!/usr/bin/env python3
"""Who gets a picture of the screen: Screenshot, VNC and RDP do, other programs only after a question.

Needs xvfb-run -a and a 4096 MiB image of anyOS, as rdp_desktop.py.
"""
import ctypes
import os
from pathlib import Path
import re
import secrets
import socket
import struct
import tempfile
import time

from cryptography.hazmat.decrepit.ciphers.algorithms import TripleDES
from cryptography.hazmat.primitives.ciphers import Cipher, modes
from PIL import Image

from linux_gui import boot, check, parser
from qmp_mouse import pointer
from rdp_desktop import capture, client, stage

DENY, ALLOW, STOP = (799, 107), (930, 107), (864, 107)
SYMBOL = (946, 12)
LOGO, LOG_OUT = (18, 12), (80, 191)
VNC_PASSWORD = b"testonly"
# Places in the dock of 1024x768
FINDER, TERMINAL, DOCK = 392, 572, 725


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
        self.sock.sendall(struct.pack(">BxHiii", 2, 3, 2, 0, -223))
        self.clear()

    def clear(self):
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
            if encoding == -223:
                self.width, self.height = w, h
                self.clear()
                continue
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


    def click(self, x, y):
        for buttons in (0, 1, 0):
            self.sock.sendall(struct.pack(">BBHH", 5, buttons, x, y))
            time.sleep(.2)


def use_terminal(guest, click, enter, command):
    """Click and type like the viewer. The command must arrive in the Terminal."""
    for x in FINDER, TERMINAL:
        # Away from the dock first, it moves its icons under the pointer.
        click(20, 400)
        time.sleep(1)
        click(x, DOCK)
        time.sleep(4)
    enter(command)
    time.sleep(2)
    guest.screenshot(command)
    guest.wait(b"spawn: '/System/bin/" + command.encode() + b"'", 20)
    guest.wait(guest.done, 20)


def x_input():
    """The mouse and the keyboard of the display that shows the RDP client"""
    x, xt = ctypes.CDLL("libX11.so.6"), ctypes.CDLL("libXtst.so.6")
    x.XOpenDisplay.restype = ctypes.c_void_p
    x.XStringToKeysym.restype = ctypes.c_ulong
    display = ctypes.c_void_p(x.XOpenDisplay(os.environ["DISPLAY"].encode()))
    check(bool(display), "no display")

    def click(to_x, to_y):
        xt.XTestFakeMotionEvent(display, -1, to_x, to_y, 0)
        x.XFlush(display)
        time.sleep(.3)
        for down in 1, 0:
            xt.XTestFakeButtonEvent(display, 1, down, 0)
            x.XFlush(display)
            time.sleep(.2)

    def enter(text):
        for name in [*text, "Return"]:
            code = x.XKeysymToKeycode(display, ctypes.c_ulong(x.XStringToKeysym(name.encode())))
            for down in 1, 0:
                xt.XTestFakeKeyEvent(display, code, down, 0)
                x.XFlush(display)
                time.sleep(.05)

    return click, enter


def watch(guest, port, password, seconds, output, resize):
    from PIL import Image
    viewer = Viewer(port)
    viewer.ask(True)
    viewer.update()
    viewer.type("root")
    viewer.key(0xFF09)
    viewer.type(password.decode())
    viewer.key(0xFF0D)
    time.sleep(12)

    def enter(text):
        viewer.type(text)
        viewer.key(0xFF0D)

    use_terminal(guest, viewer.click, enter, "uptime")
    start, updates, changed = time.monotonic(), 0, 0
    while time.monotonic() - start < seconds:
        viewer.ask()
        changed += viewer.update()
        updates += 1
    for action, size in (("large", (1280, 1024)), ("small", (1024, 768))):
        resize(action)
        for _ in range(20):
            viewer.ask()
            viewer.update()
            if (viewer.width, viewer.height) == size:
                break
        check((viewer.width, viewer.height) == size, f"the client did not get the size {size}")
        viewer.ask()
        check(viewer.update() == size[0] * size[1], "no whole picture in the new size")
    image = Image.frombytes("RGB", (viewer.width, viewer.height), bytes(viewer.seen), "raw", "BGRX")
    image.save(output)
    print(f"VNC {seconds} s: {updates} updates, {changed} pixels", flush=True)
    check(updates > seconds and len(image.resize((64, 48)).getcolors(3072)) > 30, "no desktop over VNC")
    viewer.sock.close()


def main():
    cli = parser()
    cli.add_argument("--client", default="xfreerdp")
    cli.add_argument("--seconds", type=int, default=180, help="how long to watch over VNC")
    args = cli.parse_args()
    args.avc = False
    # Others on this computer may run the same test.
    with socket.socket() as rdp, socket.socket() as vnc:
        rdp.bind(("127.0.0.1", 0))
        vnc.bind(("127.0.0.1", 0))
        args.port, vnc_port = rdp.getsockname()[1], vnc.getsockname()[1]
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    password = secrets.token_hex(16).encode()

    def forward(cmd):
        cmd[cmd.index("-netdev") + 1] += f",hostfwd=tcp:127.0.0.1:{vnc_port}-:5900"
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

            def note(wanted, seconds):
                end = time.monotonic() + seconds
                while time.monotonic() < end:
                    found = re.search(rb"rdptest: note ([a-z ]+)", fixture("note"))[1].strip()
                    if found == wanted:
                        return
                    time.sleep(2)
                check(False, f"the recording program says {found!r}, not {wanted!r}")

            for ending in ("stop", "sign out"):
                fixture("background")
                time.sleep(3)
                with pointer(guest, qmp) as click:
                    click(ALLOW, "down", "up")
                    note(b"records", 20)
                    if ending == "stop":
                        click(SYMBOL, "down", "up")
                        time.sleep(1.5)
                        click(STOP, "down", "up")
                        note(b"ended", 20)
                    else:
                        click(LOGO, "down", "up")
                        time.sleep(1)
                        guest.screenshot("logo-menu")
                        click(LOG_OUT, "down", "up")
                        guest.wait(rb"compositor: logged out", 30)
                        guest.wait_login_ready()
                        time.sleep(1.5)
                        guest.key("ret")
                        guest.wait(rb"authenticated as root|authentication complete, uid=0|dock: screen_size=", 60)
                        time.sleep(6)
                        guest.open_terminal()
                note(b"stayed black", 90)
                print(f"No picture after the end ({ending}): PASS", flush=True)

            guest.command("mkdir /Users/Screenshot.app")
            guest.command("cp /System/bin/rdptest /Users/Screenshot.app/Screenshot")
            guest.enter("/Users/Screenshot.app/Screenshot nopicture")
            check(b"OK" in guest.wait(rb"rdptest: (OK|FAILED)", 30), "a program that only has the name gets a picture")
            guest.wait(rb"lxe exit: tid=\d+ parent=\d+ code=\d+ ", 10)
            print("Another Screenshot: PASS", flush=True)
            fixture("password")
            fixture("vnc")
            # The server can be ready before the command ends.
            if b"vncd: listening on" not in guest.command("svc start vncd"):
                guest.wait(rb"vncd: listening on", 30)
            watch(guest, vnc_port, password, args.seconds, args.output / "vnc.png", fixture)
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
                use_terminal(guest, *x_input(), "whoami")
            print("RDP: PASS", flush=True)
            guest.command("open /Applications/Screenshot.app")
            time.sleep(6)
            with pointer(guest, qmp) as click:
                click((602, 527), "down", "up")
                time.sleep(5)
                click((700, 597), "down", "up")
                time.sleep(6)
                guest.screenshot("screenshot-app")
                shown = Image.open(args.output / "verify-screenshot-app.png").convert("RGB")
                shown = shown.crop((260, 255, 760, 565)).resize((64, 48))
                check(len(shown.getcolors(3072)) > 100, "Screenshot shows no picture")
                # Back to the Terminal, which looks out to the left
                click((212, 600), "down", "up")
                time.sleep(1)
            print("Screenshot: PASS", flush=True)
            guest.command("killall Screenshot")
            guest.command("cp /System/bin/rdptest /Applications/Screenshot.app/Screenshot")
            # The session starts programs of apps, so the shell is not the parent.
            guest.enter("/Applications/Screenshot.app/Screenshot exec")
            guest.wait(rb"rdptest: replacing", 30)
            output = guest.wait(rb"rdptest: (OK|FAILED|a picture[^\n]*)|lxe exit: tid=\d+ parent=\d+ code=[1-9]", 30)
            check(b"rdptest: OK" in output, "wrong rights after exec")
            print("Replaced program: PASS", flush=True)
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
