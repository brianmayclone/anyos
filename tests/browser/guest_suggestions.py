#!/usr/bin/env python3
"""Suggestions below the address bar and below the search field of the start
page of Surf in anyOS: keys, mouse and Esc.
The searches come from the real engine and are only looked at in the picture."""
from pathlib import Path
import time

from PIL import Image, ImageChops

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
        # No pause: what is typed right after the shortcut belongs to the field.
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
        guest.key("ctrl-t")
        time.sleep(1)
        field = (args.field_x, args.field_y)
        mouse(field, "left-down", "left-up")
        time.sleep(.3)
        guest.text("har")
        time.sleep(.4)
        capture(guest, "start-page")
        guest.key("down")
        time.sleep(.3)
        opened("Harbour", lambda: guest.key("ret"))


def shrink(args, disk, servers):
    """Compare the whole area under the address field at 1024x768, 100%."""
    sites = [servers[name] for name in ("Harbour", "Meadow", "Lagoon")]
    origin = "10.0.2.2:"
    with boot(args, disk, fresh=True, online=True) as guest:
        def card(tag, pause=.5):
            time.sleep(pause)
            capture(guest, tag)
            with Image.open(args.output / (tag + ".png")) as image:
                return image.convert("RGB").crop((168, 91, 892, 205))

        time.sleep(1)
        for i, site in enumerate(sites):
            if i:
                guest.key("ctrl-l")
                time.sleep(.4)
            guest.enter(("/Applications/Surf.app http://" if not i else "") + origin + str(site.server_port))
            deadline = time.monotonic() + 30
            while not site.visits:
                check(time.monotonic() < deadline, "Missing local visit")
                time.sleep(.1)
            time.sleep(3)

        guest.key("ctrl-l")
        empty = card("empty")
        guest.text(origin)
        many = card("many")
        guest.text(str(sites[0].server_port))
        one = card("one")
        guest.text("/unmatched")
        gone = card("none")
        later = card("later", 2)
        guest.key("ctrl-a")
        guest.text(origin + str(sites[0].server_port))
        again = card("again")
        guest.key("down")
        guest.key("ret")
        time.sleep(3)
        visits = [site.visits for site in sites]
        print("visits", visits, flush=True)

    def changes(frame):
        return ImageChops.difference(empty, frame).getbbox()

    print("changed rectangles", [changes(im) for im in (many, one, gone, later, again)], flush=True)
    check(visits == [2, 1, 1], "Choosing the new suggestion failed")
    check(changes(many) and changes(many)[3] > 90, "Expected three suggestions")
    check(changes(one) and 39 <= changes(one)[3] <= 54, "Old rows remained after shrinking")
    check(ImageChops.difference(one, again).getbbox() is None, "Reopened list changed")
    check(changes(gone) is None and changes(later) is None, "Suggestion pixels remained")


def main():
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    cli.add_argument("--anyui", type=Path, required=True)
    cli.add_argument("--row-x", type=int, default=500, help="a place in the first row")
    cli.add_argument("--row-y", type=int, default=110)
    cli.add_argument("--field-x", type=int, default=480, help="a place in the field of the start page")
    cli.add_argument("--field-y", type=int, default=194)
    cli.add_argument("--shrink", action="store_true", help="Check local suggestions shrinking to zero")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "guest.qcow2"
    overlay(args.image.resolve(strict=True).parent, disk, [
        (args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"),
        (args.anyui.resolve(strict=True), "/Libraries/libanyui.so")])
    servers = start()
    try:
        if args.shrink:
            shrink(args, disk, servers)
        else:
            exercise(args, disk, servers)
    finally:
        for server in servers.values():
            server.shutdown()
    print("PASS", flush=True)


if __name__ == "__main__":
    main()
