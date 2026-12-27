#!/usr/bin/env python3
"""Nobody watches a visit over VNC: a connection from before ends, a new one is
closed at once, also after a restart. Same --image as window.py, with the
test relay, and the build folder it comes from.
"""
from contextlib import suppress
from pathlib import Path
import secrets
import socket
import tempfile
import time

from window import APP, APPROVE, NAME, PRIMARY, boot, check, developer, parser, pointer, post, starts
from rdp_desktop import stage
from screen_access import Viewer


def closed(port):
    """The server ends a connection without a word."""
    with socket.create_connection(("127.0.0.1", port), 20) as sock:
        sock.settimeout(40)
        with suppress(ConnectionResetError):
            return sock.recv(12) == b""
        return True


def exercise(guest, qmp, desk, port, password):
    for action in "password", "vnc":
        check(b"rdptest: OK" in guest.command("rdptest " + action, 60), action)
    guest.command("svc enable vncd")
    if b"vncd: listening on" not in guest.command("svc start vncd"):
        guest.wait(rb"vncd: listening on", 30)
    viewer = Viewer(port)
    viewer.ask(True)
    viewer.update()
    viewer.type("root")
    viewer.key(0xFF09)
    viewer.type(password.decode())
    viewer.key(0xFF0D)
    time.sleep(8)
    end = time.monotonic() + 20
    while len(set(viewer.seen[::997])) <= 30 and time.monotonic() < end:
        viewer.ask(True)
        viewer.update()
    check(len(set(viewer.seen[::997])) > 30, "no desktop over VNC before the visit")

    ticket = post(desk, "/api/ticket", {"note": "VM", "hours": 1}, X_Assist_Page="1")
    guest.enter(f'"{APP}/{NAME}" &')
    time.sleep(5)
    with pointer(guest, qmp) as mouse:
        def click(place):
            mouse(place, "left-down", "left-up", (804, 700))
            time.sleep(.6)

        click(PRIMARY)
        guest.wait(rb"ASSIST Power", 20)
        time.sleep(1)
        click(PRIMARY)
        guest.wait(rb"ASSIST Number", 20)
        guest.text(ticket["ticket"].replace(" ", ""))
        click(PRIMARY)
        guest.wait(rb"ASSIST Asking", 20)
        time.sleep(2)
        guest.text(password.decode())
        click(APPROVE)
        guest.wait(rb"ASSIST Visit\(Looking", 90)
        viewer.sock.settimeout(20)
        with suppress(ConnectionResetError, BrokenPipeError):
            while viewer.sock.recv(65536):
                pass
        print("The connection from before ended", flush=True)
        check(closed(port), "a new connection is served during the visit")
        guest.send("system_reset")
        starts(guest)
        guest.wait(rb"vncd: listening on", 120)
        guest.wait(rb"ASSIST Visit\(Looking", 120)
        guest.screenshot("again")
        check(closed(port), "a new connection is served after a restart")


def main():
    args = parser().parse_args()
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    password = secrets.token_hex(16).encode()
    with socket.socket() as free:
        free.bind(("127.0.0.1", 0))
        port = free.getsockname()[1]

    def adjust(cmd):
        cmd = [c for c in cmd if c != "-no-reboot"]
        cmd[cmd.index("-netdev") + 1] += f",hostfwd=tcp:127.0.0.1:{port}-:5900"
        return cmd

    args.adjust_qemu = adjust
    with tempfile.TemporaryDirectory() as scratch, developer(out / "desk") as desk:
        qmp = str(out / "qmp")
        with boot(args, stage(args, Path(scratch), password), qmp=qmp, online=True, fresh=True) as guest:
            try:
                exercise(guest, qmp, desk, port, password)
            except Exception:
                guest.screenshot("failed")
                raise
    print("PASS")


if __name__ == "__main__":
    main()
