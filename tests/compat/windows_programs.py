#!/usr/bin/env python3
"""Check the WXE desktop sample and drive one disposable guest via its GUI.

Operators inspect screenshots before each action. Never infer a successful
download, install or task from a click, a URL, or a running process.
"""
import argparse
from collections import Counter
import json
import os
from pathlib import Path
import re
import tempfile
import time
from unittest.mock import patch
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[2]
REPORT = ROOT / "docs/wxe/popular-programs.md"
STAGES = ("download", "install", "start", "task", "remove")


def catalog(path=REPORT):
    rows = {}
    packages = set()
    products = set()
    last = float("inf")
    for line in path.read_text().splitlines():
        if not re.match(r"^\| \d{3} \|", line):
            continue
        rank, name, vendor, site, bits, setup, license, package, count = (
            field.strip() for field in line.strip("|").split("|"))
        url = urlsplit(site)
        if (rank != f"{len(rows)+1:03}" or not name or not vendor or
                name.casefold() in products or package.casefold() in packages or
                not package or not 0 < int(count) <= last or
                url.scheme != "https" or not url.hostname or url.username or
                bits not in ("32", "64", "32/64") or not setup or not license):
            raise ValueError(f"invalid or duplicate catalog row: {line}")
        last = int(count)
        products.add(name.casefold())
        packages.add(package.casefold())
        rows[int(rank)] = (name, site)
    if len(rows) != 200:
        raise ValueError(f"expected 200 products, got {len(rows)}")
    return rows


def results(path=REPORT):
    runs = {}
    for line in path.read_text().splitlines():
        if not line.startswith("| R"):
            continue
        fields = [s.strip() for s in line.strip("|").split("|")]
        if not re.fullmatch(r"R\d{3}", fields[0]):
            raise ValueError(f"invalid result ID: {line}")
        rank, account, browser, version, *marks, evidence = fields
        number = int(rank[1:])
        key = number, account, browser
        if (not 1 <= number <= 200 or account not in ("root", "standard", "admin") or
                browser not in ("Surf", "Firefox") or (browser == "Firefox" and number % 5) or
                not version or not evidence or
                len(marks) != 5 or set(marks) - {"ja", "nein", "?"} or
                marks[0] == "?" or key in runs):
            raise ValueError(f"invalid or duplicate result: {line}")
        for i in range(1, 4):
            if marks[i] != "?" and marks[i-1] != "ja":
                raise ValueError(f"missing prerequisite: {line}")
        if marks[4] != "?" and marks[1] != "ja":
            raise ValueError(f"removal without installation: {line}")
        runs[key] = marks
    return runs


def summary(runs, limit):
    products = {n for n, _, _ in runs if n <= limit}
    print(f"{len(products)} of {limit} distinct products attempted")
    for account in ("standard", "admin", "root"):
        for browser in ("Surf", "Firefox"):
            ids = range(1, limit+1) if browser == "Surf" else range(5, limit+1, 5)
            data = [runs.get((n, account, browser), ["?"] * 5) for n in ids]
            print(account, browser, len(ids), "yes/no/unknown")
            for stage, column in zip(STAGES, zip(*data)):
                counts = Counter(column)
                print(stage, *(counts[x] for x in ("ja", "nein", "?")))


def action(guest, mouse, line, site):
    op, _, arg = line.partition(" ")
    if op == "site" and not arg:
        guest.key("ctrl-l")
        time.sleep(.4)
        guest.enter(site)
    elif op in ("click", "double", "move", "right", "up", "down"):
        x, y = map(int, arg.split())
        if not 0 <= x < 1024 or not 0 <= y < 768:
            raise ValueError("outside desktop")
        events = {"click": ("left-down", "left-up"),
                  "double": ("left-down", "left-up") * 2,
                  "move": (), "right": ("right-down", "right-up"),
                  "up": ("wheel-up",), "down": ("wheel-down",)}
        mouse((x, y), *events[op])
    elif op == "key" and re.fullmatch("[a-z0-9_-]+", arg):
        guest.key(arg)
    elif op == "text" and arg.isascii() and arg.isprintable():
        guest.text(arg)
    elif op == "shot" and re.fullmatch("[a-zA-Z0-9_-]+", arg):
        guest.screenshot(arg)
    elif op == "wait" and 0 <= float(arg) <= 120:
        time.sleep(float(arg))
    else:
        raise ValueError(f"unknown GUI action: {line}")


def drive(base, rank, account, browser, site):
    from linux_gui import Guest, boot
    from qmp_mouse import pointer
    from types import SimpleNamespace

    meta = json.loads((base / "manifest.json").read_text())
    disk = base / "anyos-uefi.img"
    if disk.stat().st_mode & 0o222 or disk.stat().st_size != meta["size"]:
        raise ValueError("expected a read-only published baseline")
    output = ROOT / "build" / "windows-programs" / f"{rank:03}-{account}-{browser}"
    output.mkdir(parents=True, exist_ok=True)
    run = Path(tempfile.mkdtemp(dir=output))
    steps = run / "steps"
    steps.touch()
    (run / "manifest.json").write_text(json.dumps(meta))
    print(meta["commit"], site, steps, flush=True)
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = f"Codex Programme/{rank:03} {browser}"
    args = SimpleNamespace(output=run, nvme=True, qemu="qemu-system-x86_64",
                           ovmf="/usr/share/qemu/OVMF.fd",
                           adjust_qemu=lambda cmd: cmd + ["-device", "qemu-xhci",
                                                          "-device", "usb-tablet"])
    # The generic root login normally opens a terminal. Stay on the desktop.
    with tempfile.TemporaryDirectory() as work, patch.object(Guest, "open_terminal"):
        qmp = work + "/qmp"
        with boot(args, disk, online=True, fresh=True, qmp=qmp,
                  standard_user=account == "standard") as guest, pointer(
                      guest, qmp, delay=.06) as mouse, steps.open() as stream:
            guest.screenshot("desktop")
            deadline = time.monotonic() + 1200
            while time.monotonic() < deadline:
                pos = stream.tell()
                line = stream.readline()
                if not line.endswith("\n"):
                    stream.seek(pos)
                    time.sleep(.25)
                    continue
                if line.strip() == "end":
                    return
                action(guest, mouse, line.strip(), site)
                time.sleep(.2)
            raise TimeoutError("guest exceeded 20 minutes")


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--limit", type=int, choices=(20, 50, 100, 200), default=200)
    cli.add_argument("--run", type=int, choices=range(1, 201), metavar="ID")
    cli.add_argument("--base", type=Path)
    cli.add_argument("--account", choices=("standard", "root"), default="standard")
    cli.add_argument("--browser", choices=("Surf", "Firefox"), default="Surf")
    args = cli.parse_args()
    rows = catalog()
    runs = results()
    if args.run is None:
        summary(runs, args.limit)
    elif args.browser == "Firefox" and args.run % 5:
        cli.error("Firefox sample uses every fifth ID")
    elif not args.base:
        cli.error("--run needs --base pointing at a read-only release directory")
    else:
        drive(args.base.resolve(), args.run, args.account, args.browser, rows[args.run][1])


if __name__ == "__main__":
    main()
