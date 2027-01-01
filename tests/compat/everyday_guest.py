#!/usr/bin/env python3
"""Drive the Everyday 80 series on one persistent overlay of a personal ISO install.

Append GUI actions to the printed steps path and inspect each result. Before
shutting down in the GUI, optionally write a multiple of ten (10..80) to
checkpoint or create finish in the series directory to prevent another boot.
The login file contains one private line for the local test account. The
action confirm types it into the approval dialog of the system, and only
while the picture shows that this dialog shades the menu bar.
"""
import argparse
import fcntl
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import time
from types import SimpleNamespace
from unittest.mock import patch
from urllib.parse import urlsplit

from linux_gui import Guest, boot
from qmp_mouse import pointer
from retention import backing
from windows_programs import ROOT, action, catalog

OUTPUT = ROOT / "build" / "everyday-80"


def read_login(path):
    path = path.resolve(strict=True)
    if not path.is_file():
        raise ValueError("expected a local login file")
    # Accept ignored local files or a file outside a Git working tree.
    if subprocess.run(["git", "rev-parse", "--show-toplevel"], cwd=path.parent,
                      stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL).returncode == 0:
        if subprocess.run(["git", "check-ignore", "-q", "--", path.name],
                          cwd=path.parent).returncode:
            raise ValueError("login file must be ignored or outside Git")
    value = path.read_bytes().removesuffix(b"\n").removesuffix(b"\r")
    if not value or not all(32 <= byte <= 126 for byte in value):
        raise ValueError("expected one printable ASCII login line")
    return value.decode("ascii")


def login(g, value):
    g.wait(rb"\[UEFI\] Framebuffer:")
    time.sleep(1)
    g.key("v")
    g.wait_login_ready()
    time.sleep(2)
    g.key("ret")
    time.sleep(1)
    try:
        g.enter(value)
    except Exception:
        raise RuntimeError("could not enter the test login") from None
    g.wait(rb"authentication complete, uid=1000\b|authenticated as \w+\(uid=1000\b", 25)
    g.start_preview()
    time.sleep(4)


def series_dir(name):
    if not re.fullmatch(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,63}", name):
        raise ValueError("use a simple series name")
    out = OUTPUT / name
    if out.resolve() != out:
        raise ValueError("series must stay under build/everyday-80")
    out.mkdir(mode=0o700, parents=True, exist_ok=True)
    return out


def overlay(out, base):
    base = base.resolve(strict=True)
    stat = base.stat()
    if not base.is_file() or stat.st_mode & 0o222 or backing(base) is not None:
        raise ValueError("expected a read-only standalone qcow2 base")
    subprocess.run(["qemu-img", "info", "-f", "qcow2", base], check=True,
                   stdout=subprocess.DEVNULL)
    identity = [str(base), stat.st_dev, stat.st_ino, stat.st_size, stat.st_mtime_ns]
    record = out / "base.json"
    disk = out / "guest.qcow2"
    if record.is_symlink() or disk.is_symlink():
        raise ValueError("expected a local disk and base record")
    if record.exists():
        if json.loads(record.read_text()) != identity:
            raise ValueError("base changed, use a new series")
        if not disk.is_file():
            raise ValueError("missing series disk, restore it before continuing")
    else:
        if disk.exists():
            raise ValueError("missing base record for existing disk")
        record.write_text(json.dumps(identity))
        subprocess.run(["qemu-img", "create", "-q", "-f", "qcow2", "-F", "qcow2",
                        "-b", base, disk], check=True)
    if not disk.is_file() or backing(disk) != base:
        raise ValueError("unexpected backing file for the series disk")
    return disk


def adjust(cmd):
    cmd = [s.replace("cache=unsafe", "cache=writeback") if s.startswith("if=none,id=os,")
           else s for s in cmd]
    return cmd + ["-device", "qemu-xhci", "-device", "usb-tablet"]


def approval_open(picture):
    """Whether the approval dialog of the system shades the dark menu bar.

    The compositor lays 0x94080c16 over every screen, also over its own bar,
    which no program can cover. White signs in the bar then have one known
    color and nothing there is brighter. A light menu bar counts as closed.
    """
    header, sep, pixels = picture.partition(b"\n255\n")
    size = header.split()
    if not sep or len(size) != 3 or size[0] != b"P6":
        raise ValueError("unexpected screendump format")
    width, height = int(size[1]), int(size[2])
    if len(pixels) != width * height * 3:
        raise ValueError("incomplete screendump")
    bar = pixels[:width * (height // 32) * 3]
    white = [255 - (255 - part) * 0x94 // 255 for part in (0x08, 0x0c, 0x16)]
    signs = 0
    for at in range(0, len(bar), 3):
        off = [bar[at + i] - white[i] for i in range(3)]
        if max(off) > 3:
            return False
        signs += min(off) >= -3
    return signs >= 20


def approval_shown(g):
    with tempfile.TemporaryDirectory() as work:
        path = Path(work) / "screen.ppm"
        g.send(f'screendump "{path}"')
        return approval_open(path.read_bytes())


def dispatch(g, mouse, line, value):
    if line == "confirm":
        if not approval_shown(g):
            print("no approval dialog of the system, nothing typed", flush=True)
            return
        try:
            g.enter(value)
        except Exception:
            raise RuntimeError("could not confirm with the test login") from None
    elif line.startswith("url "):
        url = line[4:]
        parsed = urlsplit(url)
        if parsed.scheme != "https" or not parsed.hostname or parsed.username is not None:
            raise ValueError("expected a public HTTPS page")
        action(g, mouse, "site", url)
    elif line.startswith("wxe "):
        action(g, mouse, "site", catalog()[int(line[4:])][1])
    elif line == "allow":
        g.allow()
    else:
        action(g, mouse, line, "")


def drive(g, mouse, stream, value):
    # Keep Guest.key pacing. Shorter delays can leave keys queued at the next click.
    shots = {"desktop"}
    g.screenshot("desktop")
    while g.process.poll() is None:
        pos = stream.tell()
        line = stream.readline()
        if not line.endswith("\n"):
            stream.seek(pos)
        elif line.strip():
            try:
                command = line.strip()
                if command.startswith("shot "):
                    name = command[5:]
                    if name in shots:
                        print("duplicate screenshot name", flush=True)
                        continue
                    shots.add(name)
                dispatch(g, mouse, command, value)
            except (KeyError, ValueError) as error:
                print("invalid GUI action", type(error).__name__, flush=True)
        else:
            continue
        time.sleep(.2)
    return g.process.returncode


def run_guest(out, disk, value):
    def evidence():
        return {p for p in out.glob("verify*")
                if p.suffix.lower() in (".png", ".ppm") or p.name == "verify.log"}

    if evidence():
        raise ValueError("archive previous verification files before resuming")
    run = Path(tempfile.mkdtemp(prefix="run-", dir=out))
    steps = run / "steps"
    steps.touch()
    print(steps, flush=True)
    args = SimpleNamespace(output=out, nvme=True, qemu="qemu-system-x86_64",
                           ovmf="/usr/share/qemu/OVMF.fd", persistent_overlay=True,
                           adjust_qemu=adjust)

    def personal_login(g, *args, **kwargs):
        login(g, value)

    try:
        with tempfile.TemporaryDirectory() as work, patch.object(Guest, "login", personal_login):
            qmp = work + "/qmp"
            with boot(args, disk, online=True, fresh=True, qmp=qmp, standard_user=True) as g, \
                    pointer(g, qmp, delay=.06) as mouse, steps.open() as stream:
                return drive(g, mouse, stream, value)
    finally:
        for path in evidence():
            if path.is_file():
                path.rename(run / path.name)


def checkpoint(out, disk):
    marker = out / "checkpoint"
    pending = [p for p in (out / "copy0", out / "copy1") if p.exists()]
    if pending and (len(pending) > 1 or marker.exists()):
        raise ValueError("conflicting checkpoint requests")
    if pending:
        marker = pending[0]
    elif not marker.exists():
        return
    tag = marker.read_text().strip()
    if not re.fullmatch("[1-8]0", tag):
        raise ValueError("expected checkpoint 10, 20, ... 80")
    slots = [out / "save0.qcow2", out / "save1.qcow2"]
    # Persist the selected slot before copying. A retry after publication
    # must replace the same slot, never the older surviving checkpoint.
    if pending:
        target = slots[int(marker.name[-1])]
    else:
        target = min(slots, key=lambda p: p.stat().st_mtime_ns if p.exists() else -1)
        marker = marker.rename(out / f"copy{slots.index(target)}")
    subprocess.run(["qemu-img", "check", "-f", "qcow2", disk], check=True)
    # Publish only a complete copy. Keep the previous save if copying fails.
    with tempfile.TemporaryDirectory(dir=out) as work:
        tmp = Path(work) / "save.qcow2"
        subprocess.run(["cp", "--reflink=auto", "--sparse=always", disk, tmp], check=True)
        tmp.replace(target)
    marker.unlink()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base", type=Path, required=True)
    parser.add_argument("--login-file", type=Path, required=True)
    parser.add_argument("--series", required=True)
    parser.add_argument("--label", default="Everyday/80 programs",
                        help="group and name of the live preview")
    args = parser.parse_args()
    os.environ["ANYOS_VM_PREVIEW_LABEL"] = args.label
    out = series_dir(args.series)
    with (out / ".lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        value = read_login(args.login_file)
        disk = overlay(out, args.base)
        finish = out / "finish"
        pending = out / "stopped"
        if pending.exists():
            checkpoint(out, disk)
            pending.unlink()
        while not finish.exists():
            status = run_guest(out, disk, value)
            if status != 0:
                raise RuntimeError(f"QEMU exited with status {status}, disk retained")
            pending.touch()
            checkpoint(out, disk)
            pending.unlink()
            if not finish.exists():
                time.sleep(2)


if __name__ == "__main__":
    main()
