#!/usr/bin/env python3
"""Suggestions below the address bar of Surf in anyOS: keys, mouse and Esc.
The searches come from the real engine and are only looked at in the picture."""
from pathlib import Path
import time

from guest_navigation import boot, capture, check, pointer
from guest_start_page import start, visit
from common_base import overlay
from linux_gui import parser


def exercise(args, disk, servers):
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def opened(name, action):
            before = {server.name: server.visits for server in servers.values()}
            action()
            time.sleep(3)
            after = {server.name: server.visits for server in servers.values()}
            before[name] += 1
            check(after == before, f"{name} was not opened alone: {after}")

        time.sleep(1)
        visit(guest, {name: servers[name] for name in ("Harbour", "Meadow", "Lagoon")})
        guest.key("ctrl-t")
        time.sleep(1)
        guest.text("mea")
        time.sleep(.4)
        capture(guest, "page")
        guest.key("down")
        time.sleep(.3)
        capture(guest, "chosen")
        opened("Meadow", lambda: guest.key("ret"))
        capture(guest, "opened")
        guest.key("ctrl-l")
        time.sleep(.6)
        guest.text("lag")
        time.sleep(.4)
        # Beside the address field, below the toolbar.
        row = (args.row_x, args.row_y)
        mouse(row)
        time.sleep(.3)
        capture(guest, "pointed")
        opened("Lagoon", lambda: mouse(row, "left-down", "left-up"))
        guest.key("ctrl-l")
        time.sleep(.6)
        guest.text("wetter")
        time.sleep(3)
        capture(guest, "searches")
        guest.key("down")
        guest.key("down")
        time.sleep(.3)
        capture(guest, "search-chosen")
        guest.key("esc")
        time.sleep(.5)
        capture(guest, "closed")


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, required=True)
    cli.add_argument("--row-x", type=int, default=500, help="a place in the first row")
    cli.add_argument("--row-y", type=int, default=140)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "guest.qcow2"
    overlay(args.image.resolve(strict=True).parent, disk, [
        (args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
        (args.anyui.resolve(strict=True), "/Libraries/libanyui.so")])
    servers = start()
    try:
        exercise(args, disk, servers)
    finally:
        for server in servers.values():
            server.shutdown()
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
