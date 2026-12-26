#!/usr/bin/env python3
"""One anyOS desktop for AVM tests that stays open between single steps.

    session.py start DISK OUTPUT [--fresh] [--user] [--memory MIB] [--data FILE]
    session.py do 'click(400, 300); shot("menu")'
    session.py stop

`start` runs until `stop`. `do` executes Python in it with these names:
guest, mouse, click, move, drag, wheel, shot, text, key, wait, tail.
A lock keeps a second machine from starting. DISK is a private qcow2 overlay
or an image that is opened as a snapshot.
"""
import argparse
import contextlib
import fcntl
import io
import os
from pathlib import Path
import socket
import sys
import time
import traceback
import types

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE.parent)]
WORK = HERE.parents[2] / "build/avm-lab"


def names(guest, qmp):
    from qmp_mouse import pointer

    def mouse(*points):
        with pointer(guest, str(qmp)) as act:
            act(*points)

    def click(x, y, button="left", times=1):
        mouse((x, y), *[f"{button}-down", f"{button}-up"] * times)

    def drag(start, *points):
        mouse(start, "left-down", *points, "left-up")

    def wheel(x, y, steps):
        mouse((x, y), *["wheel-down" if steps > 0 else "wheel-up"] * abs(steps))

    def shot(name):
        guest.screenshot(name)
        print(guest.log.with_name(f"{guest.log.stem}-{name}.png"))

    def tail(count=30, match=""):
        lines = guest.log.read_text(errors="replace").splitlines()
        print("\n".join([line for line in lines if match in line][-count:]))

    return dict(guest=guest, mouse=mouse, click=click, move=lambda x, y: mouse((x, y)),
                drag=drag, wheel=wheel, shot=shot, text=guest.text, enter=guest.enter,
                key=lambda *keys: [guest.key(k) for k in keys] and None,
                wait=guest.wait, tail=tail, time=time)


def serve(args):
    import linux_gui

    WORK.mkdir(parents=True, exist_ok=True)
    lock = (WORK / "lock").open("w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        raise SystemExit("A machine of this checkout is still running")
    linux_gui.MEMORY = args.memory
    args.output.mkdir(parents=True, exist_ok=True)
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "AVM/" + args.output.name)

    def adjust(cmd):
        for number, disk in enumerate(args.data, 1):
            cmd += ["-drive", f"if=none,id=data{number},format=raw,cache=unsafe,file={disk.resolve()}",
                    "-device", f"ide-hd,drive=data{number},bus=ahci0.{number}"]
        if args.microphone:
            from synthetic_microphone import microphone
            cmd += microphone(args.microphone.resolve())
        return cmd

    options = types.SimpleNamespace(
        qemu="qemu-system-x86_64", ovmf="/usr/share/qemu/OVMF.fd", output=args.output,
        persistent_overlay=args.disk.suffix == ".qcow2", nvme=args.nvme, adjust_qemu=adjust,
        audio_capture=args.audio and args.audio.resolve())
    address, qmp = WORK / "control", WORK / "qmp"
    for path in (address, qmp):
        path.unlink(missing_ok=True)
    with linux_gui.boot(options, args.disk, qmp=str(qmp), online=args.online, fresh=args.fresh,
                        cpus=args.cpus, standard_user=args.user) as guest, \
            socket.socket(socket.AF_UNIX) as server:
        space = names(guest, qmp)
        server.bind(str(address))
        server.listen()
        print("READY", flush=True)
        while guest.process.poll() is None:
            server.settimeout(2)
            try:
                client, _ = server.accept()
            except TimeoutError:
                continue
            with client:
                client.settimeout(None)
                code = b"".join(iter(lambda: client.recv(65536), b"")).decode()
                if code == "stop":
                    client.sendall(b"stopped\n")
                    break
                out = io.StringIO()
                with contextlib.redirect_stdout(out):
                    try:
                        exec(code, space)
                    except BaseException:
                        traceback.print_exc(limit=-3, file=out)
                with contextlib.suppress(OSError):
                    client.sendall(out.getvalue().encode())
    address.unlink(missing_ok=True)


def send(code):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.connect(str(WORK / "control"))
        sock.sendall(code.encode())
        sock.shutdown(socket.SHUT_WR)
        sys.stdout.write(b"".join(iter(lambda: sock.recv(65536), b"")).decode())


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawTextHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    start = commands.add_parser("start")
    start.add_argument("disk", type=Path)
    start.add_argument("output", type=Path)
    start.add_argument("--fresh", action="store_true", help="the disk has never been started")
    start.add_argument("--user", action="store_true", help="sign in as the standard user")
    start.add_argument("--memory", type=int, default=8192)
    start.add_argument("--cpus", type=int, default=4)
    start.add_argument("--data", type=Path, action="append", default=[], help="a further raw disk")
    start.add_argument("--audio", type=Path, help="record the sound of anyOS as WAV")
    start.add_argument("--microphone", type=Path, metavar="FOLDER",
                       help="a microphone that hears 1 kHz, what anyOS plays goes to FOLDER/played.raw")
    start.add_argument("--nvme", action="store_true")
    start.add_argument("--offline", dest="online", action="store_false")
    commands.add_parser("do").add_argument("code")
    commands.add_parser("stop")
    args = parser.parse_args()
    if args.command == "start":
        serve(args)
    else:
        send("stop" if args.command == "stop" else args.code)
