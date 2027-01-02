#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Collect startup evidence for trusted local Windows packages in one offline guest.

Build the watcher with build-windows-start-watch.sh. Supply --base with a
published common-base version, --watch with that binary, and --plan with a
local JSON file. For a candidate use --image with a raw first-boot disk
instead of --base. Each input path is relative to the plan file.

{"files": [["setup.exe", "setup.exe"], ["editor", "editor"]],
 "steps": [["install", 120, "run C:/setup.exe /S"],
           ["editor", 20, "run -- C:/editor/editor.exe"]]}

windows_start_plan.json is a reusable template. Copy it beside the local
inputs directory. The template uses a renamed VLC setup, the GIMP 3.2
executable and portable SumatraPDF for the next run. KeePass needs .NET.

Destination paths are below drive C. Repeated --put HOST GUEST arguments
are for matching runtime builds. Use a new --output folder. Inspect the
screenshots and per-step logs. Exit status alone cannot prove a GUI launch.
The watcher terminates its direct WXE child at the deadline. A detached
child can persist, so verify the foreground program in each screenshot.
"""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time

from common_base import DISK, overlay
from linux_gui import boot, parser
from overlay_files import inject, inject_esp_kernel

DRIVE = "/System/var/wxe/drive_c/"
MARK = rb"STARTCHECK (begin|end) ([A-Za-z0-9._-]+)(?: ([0-9]+|timeout|error))?\r?\n"


def load_plan(path):
    data = json.loads(path.read_text())
    files, steps = [], {}
    for source, dest in data["files"]:
        if any(piece in ("", ".", "..") for piece in dest.split("/")) or "\\" in dest:
            raise ValueError(dest)
        files.append(((path.parent / source).resolve(strict=True), DRIVE + dest))
    for name, seconds, command in data["steps"]:
        if not re.fullmatch(r"[a-zA-Z0-9_-]{1,64}", name) or name in steps:
            raise ValueError(name)
        if type(seconds) is not int or not 1 <= seconds <= 3600:
            raise ValueError(seconds)
        if not command or any(c in command for c in "\t\r\n\0"):
            raise ValueError(name)
        steps[name] = (seconds, command)
    if not steps:
        raise ValueError("empty plan")
    return files, steps


def observe(g, steps, out):
    g.offset = 0
    g.wait(rb"wxe: offline runtime ready", 180)
    g.offset = g.log.stat().st_size
    g.enter("startwatch")
    last = next(reversed(steps))
    active = None
    finished = set()
    deadline = time.monotonic() + 90
    with (out / "results.tsv").open("x", buffering=1) as report:
        while time.monotonic() < deadline:
            try:
                buf = g.wait(MARK, 1)
            except TimeoutError:
                if active and time.monotonic() >= picture:
                    g.screenshot(f"{active}-{index}")
                    index += 1
                    picture = time.monotonic() + (6 if index < 3 else 20)
                continue
            match = re.search(MARK, buf)
            name = match[2].decode()
            if name not in steps:
                raise ValueError("unknown step")
            if match[1] == b"begin":
                active, start, index = name, g.offset, 1
                now = time.monotonic()
                picture = now + 3
                deadline = now + steps[name][0] * 3 + 90
                print("begin", name, flush=True)
                continue
            status = match[3].decode() if match[3] else "unknown"
            if active == name:
                with g.log.open("rb") as stream:
                    stream.seek(start)
                    log = stream.read(g.offset - start)
                (out / f"step-{name}.log").write_bytes(log)
                finished.add(name)
            else:
                status = "missing begin"
            print(name, status, sep="\t", file=report)
            print("end", name, status, flush=True)
            active = None
            deadline = time.monotonic() + 90
            if name == last:
                break
    if missing := steps.keys() - finished:
        raise RuntimeError(f"missing evidence for {sorted(missing)}")


def main():
    cli = parser()
    cli.add_argument("--base", type=Path)
    cli.add_argument("--plan", type=Path, required=True)
    cli.add_argument("--watch", type=Path, required=True)
    cli.add_argument("--put", nargs=2, action="append", default=[])
    args = cli.parse_args()
    if bool(args.image) == bool(args.base):
        cli.error("specify one of --base or --image")
    os.environ.setdefault("ANYOS_VM_PREVIEW_LABEL", "Codex Programme/Windows startup")
    files, steps = load_plan(args.plan)
    out = args.output = args.output.resolve()
    out.mkdir(parents=True)
    plan = out / "start-plan"
    plan.write_text("".join(f"{n}\t{s}\t{c}\n" for n, (s, c) in steps.items()))
    files += [(Path(src).resolve(strict=True), dest) for src, dest in args.put]
    files += [(args.watch.resolve(strict=True), "/System/bin/startwatch"), (plan, "/start-plan")]
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    with tempfile.TemporaryDirectory(dir=out) as folder:
        disk = Path(folder) / "series.qcow2"
        if args.image:
            raw = args.image.resolve(strict=True)
            subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "raw", "-b", raw, disk], check=True)
            inject(raw, disk, files)
        else:
            base = args.base.resolve(strict=True)
            raw = base / DISK
            print("baseline", json.loads((base / "manifest.json").read_text())["commit"], flush=True)
            overlay(base, disk, files)
        if args.kernel:
            inject_esp_kernel(raw, disk, args.kernel.resolve())
        with boot(args, disk, online=False, fresh=True) as guest:
            observe(guest, steps, out)


if __name__ == "__main__":
    main()
