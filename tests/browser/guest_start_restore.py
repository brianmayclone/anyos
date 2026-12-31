#!/usr/bin/env python3
"""Open a synthetic version-one tile file twice on a clean Surf test disk."""
from pathlib import Path
import struct
import time

from PIL import Image

from guest_start_page import SITES, boot, capture, check, overlay, parser, pointer, start, tiles


def old_tiles(root, servers):
    folder = "/.local/surf/storage-start"
    lines = ["surf-sites 1"]
    files = []
    for name, named, slot, title in (
        ("Harbour", 0, 0, "Just a moment…"),
        ("Meadow", 1, 1, "My meadow"),
        ("Lagoon", 0, -1, "Checking your browser..."),
    ):
        url = f"http://10.0.2.2:{servers[name].server_port}/"
        lines.append(f"{url}\t0\t{named}\t{slot}\t5000\t1800000000\t{title}")
        key = 0xcbf29ce484222325
        for byte in url.encode():
            key = ((key ^ byte) * 0x100000001b3) % (1 << 64)
        picture = root / f"{key:016x}.view"
        color = SITES[name if named else "Just a moment…"][0]
        picture.write_bytes(b"SPV1" + struct.pack("<II", 168, 105) + bytes((*color[::-1], 255)) * 168 * 105)
        files.append((picture, f"{folder}/{picture.name}"))
    sites = root / "sites"
    sites.write_text("\n".join(lines))
    return files + [(sites, f"{folder}/sites")]


def exercise(args, servers):
    disk = args.output / "guest.qcow2"
    files = old_tiles(args.output, servers)
    files.append((args.surf.resolve(strict=True), "/Applications/Surf.app/Surf"))
    overlay(args.image.resolve(strict=True).parent, disk, files)
    qmp = str(args.output / "qmp")
    with boot(args, disk, fresh=True, online=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
        def look(name):
            time.sleep(3)
            capture(guest, name)
            with Image.open(args.output / f"{name}.png") as frame:
                found = tiles(frame)
                print(name, found, flush=True)
                return found, frame.convert("RGB").crop((100, 230, 900, 600)).tobytes()

        guest.enter("/Applications/Surf.app")
        shown, clean = look("clean")
        check(list(shown) == ["Meadow"], "Stale picture or missing custom tile")
        x, y = shown["Meadow"]
        mouse((x - 190, y), "left-down", "left-up")
        time.sleep(5)
        check(servers["Harbour"].visits == 1, "Pinned address lost")
        guest.key("ctrl-t")
        mouse((5, 400))
        shown, restored = look("restored")
        check(list(shown) == ["Harbour", "Meadow"] and clean != restored, "Good preview missing")
        guest.key("alt-f4")
        time.sleep(3)
        guest.enter("/Applications/Surf.app")
        shown, again = look("again")
        check(again == restored, "Tile grid changed on restart")
        mouse(shown["Meadow"], "left-down", "left-up")
        time.sleep(4)
        check(servers["Meadow"].visits == 1 and not servers["Lagoon"].visits, "Unexpected target")
        print("PASS old previews removed, pinned site restored and both targets opened")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--surf", type=Path, required=True)
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    servers = start()
    try:
        exercise(args, servers)
    finally:
        for server in servers.values():
            server.shutdown()
