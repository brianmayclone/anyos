#!/usr/bin/env python3
"""Check the shipped icon files and every path that programs refer to."""
import json
from pathlib import Path
import re
import struct
import sys

ROOT = Path(__file__).resolve().parent.parent
SIZES = [16, 20, 24, 32, 40, 48, 56, 64, 96, 128, 256]
errors = []


def frames(path):
    data = path.read_bytes()
    count = struct.unpack_from("<HHH", data)[2]
    for i in range(count):
        width, *_, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        png = data[offset:offset + size]
        if len(png) != size or png[:8] != b"\x89PNG\r\n\x1a\n":
            errors.append(f"{path}: frame {i} is damaged")
        elif struct.unpack_from(">II", png, 16) != (width or 256,) * 2:
            errors.append(f"{path}: frame {i} has the wrong dimensions")
        yield width or 256


catalog = json.loads((ROOT / "assets/icons/catalog.json").read_text())
for name, targets in catalog.items():
    if not targets:
        errors.append(f"{name}: unused drawing")
    if not (ROOT / f"assets/icons/{name}.svg").is_file():
        errors.append(f"{name}: source missing")
    for target in targets:
        target = target.partition(" ")[0]  # a width may follow
        path = ROOT / target
        if not path.is_file():
            errors.append(f"{target}: not generated")
        elif path.stat().st_size > 256 * 1024:
            errors.append(f"{target}: too large for the icon loaders")
        elif path.suffix == ".ico" and list(frames(path)) != SIZES:
            errors.append(f"{target}: unexpected sizes")

stdlib = (ROOT / "libs/stdlib/src/icons.rs").read_text()
paths = set(re.findall(r"/System/media/icons/[\w/-]+\.ico", stdlib))
drives = (ROOT / "system/daemons/desktopd/src/drives.rs").read_text()
paths |= set(re.findall(r"/System/media/icons/[\w/-]+\.ico", drives))
devices = (ROOT / "libs/libdevices/src/icons.rs").read_text()
paths |= {f"/System/media/icons/devices/{n}.ico"
          for n in re.findall(r'=> "([\w-]+)"|load\("([\w-]+)"', devices) for n in n if n}
for path in sorted(paths):
    if not (ROOT / "sysroot" / path[1:]).is_file():
        errors.append(f"{path}: referenced but not shipped")

print("\n".join(errors) or f"ICON_CATALOG_OK {len(catalog)} drawings, {len(paths)} references")
sys.exit(bool(errors))
