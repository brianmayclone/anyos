#!/usr/bin/env python3
"""Check hiding a native app, keyboard focus, explicit return and restart.

python3 tests/compat/hidden_app.py --output build/hide-check --probe build/hideapp
Add --compositor build/sysroot/System/compositor/compositor to test a local build.
"""
from contextlib import ExitStack, suppress
from tempfile import TemporaryDirectory
import time
import json
from pathlib import Path
import re

from PIL import Image

from common_base import ROOT, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check, guest_diagnostics


A, B = (0xe6, 0x29, 0x83), (0x17, 0xcc, 0x92)
MARKER = rb"HIDEAPP ([A-Z]+)(?: tid=(\d+))?\r?\n"


def marker(guest, name):
    out = guest.wait(MARKER, 20)
    match = re.search(MARKER, out)
    check(match[1] == name.encode(), f"expected {name}, got {match[0]!r}")
    return match[2]


def picture(guest, name, visible=""):
    # Count the pixels of the saved frame itself. A foreground maximized
    # window may cover the other one until RESTORE.
    guest.screenshot(name)
    path = guest.log.with_name(f"{guest.log.stem}-{name}.png")
    with Image.open(path) as frame:
        check(frame.size == (1024, 768), f"{name}: unexpected screen size {frame.size}")
        colors = {rgb: n for n, rgb in frame.convert("RGB").getcolors(1024 * 768)}
    counts = {"A": colors.get(A, 0), "B": colors.get(B, 0)}
    print(name, counts, flush=True)
    for window, n in counts.items():
        if name == "blocked" and window == "A":
            # The Terminal is now in front of most of the parent window.
            with Image.open(path) as frame:
                check(frame.convert("RGB").getpixel((145, 390)) == A, "owner click target covered")
        elif window in visible:
            check(n >= 10000, f"{name}: missing window {window} ({n} pixels)")
        elif not (name == "focus" and window == "A"):
            check(n < 32, f"{name}: window {window} leaked ({n} pixels)")


def keyboard(guest, phase):
    # No mouse click or focus shortcut. An actual shell child must start
    # and finish before the next phase, even when the probe runs in parallel.
    guest.enter("id")
    spawn = rb"spawn: '/System/bin/id' -> T(\d+) "
    out = guest.wait(spawn + b"|" + MARKER, 8)
    started = re.search(spawn, out)
    check(started, f"{phase}: Terminal did not launch id")
    done = guest.done.replace(rb"tid=\d+", b"tid=" + started[1])
    out = guest.wait(done + b"|" + MARKER, 8)
    check(re.search(done, out), f"{phase}: id did not finish in Terminal")


def diagnostics(guest, phase):
    errors = guest_diagnostics(guest.log.read_bytes())
    check(not errors, f"{phase}: guest diagnostics {errors}")


def exercise(guest, mode="", mouse=None):
    prefix = mode + "-" if mode else ""
    guest.enter(f"hideapp {mode} &" if mode else "hideapp &")
    tid = marker(guest, "START")
    check(tid and int(tid) > 0, "missing probe TID")
    marker(guest, "A")
    picture(guest, prefix + "a", "A")
    if mode == "restart":
        marker(guest, "MINIMIZED")
        picture(guest, "restart-minimized")
        marker(guest, "ONLY")
        picture(guest, "restart-only", "A")
    elif mode == "tray":
        marker(guest, "HIDDEN")
        picture(guest, "tray-hidden")
        with Image.open(guest.log.with_name(f"{guest.log.stem}-tray-hidden.png")) as frame:
            bar = frame.convert("RGB").crop((0, 0, 1024, 25))
            points = [(x, y) for y in range(25) for x in range(1024)
                      if bar.getpixel((x, y)) == (0xaa, 0x44, 0xff)]
        check(len(points) == 256, "missing tray icon")
        x, y = points[0]
        mouse((x + 8, y + 8), "left-down", "left-up")
        marker(guest, "CLICK")
        for stage, visible in (("MOVED", ""), ("B", "B"), ("FOCUS", "AB")):
            marker(guest, stage)
            picture(guest, prefix + stage.lower(), visible)
    elif not mode:
        for phase in ("HIDDEN", "B", "MOVED", "MODAL", "MAX", "SCALED", "RESET"):
            marker(guest, phase)
            picture(guest, phase.lower())
            keyboard(guest, phase)
        marker(guest, "FOCUS")
        picture(guest, "focus", "B")
        marker(guest, "RESTORE")
        picture(guest, "restore", "AB")
        marker(guest, "REHIDE")
        picture(guest, "rehide")
        marker(guest, "BLOCKED")
        picture(guest, "blocked", "A")
        keyboard(guest, "minimized dialog")
        mouse((145, 390), "left-down", "left-up")
        marker(guest, "CLICKOWNER")
        picture(guest, "clicked-owner", "AB")
        marker(guest, "PARENT")
        picture(guest, "parent", "AB")
        guest.key("x")
        marker(guest, "DIALOG")
    marker(guest, "DONE")
    guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ", 10)
    time.sleep(0.6)
    picture(guest, prefix + "exit")
    diagnostics(guest, prefix + "exit")


def embedded(guest, mouse):
    """The blue child of peerwin64.exe belongs to another process."""
    guest.command("wxe setup", expected_status=0)
    # Leave the client exposed when we bring the shell forward for the timer.
    mouse((435, 194), "left-down", (435, 360), (435, 570), "left-up")
    guest.enter("wxe run /System/bin/peerwin64.exe = &")
    created = rb"compositor: create_window tid=(\d+) win=\d+ size="
    def owner(size):
        pattern = created + size + b" "
        return re.search(pattern, guest.wait(pattern, 30))[1]
    parent = owner(b"492x319")
    child = owner(b"900x200")
    check(child != parent, "expected two different window owners")
    print("peer owners", parent, child)
    time.sleep(1)

    def sample(name, rgb, shown=True):
        guest.screenshot(name)
        with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as frame:
            colors = {color: count for count, color in frame.convert("RGB").getcolors(1024 * 768)}
        count = colors.get(rgb, 0)
        print(name, count)
        check(count >= 10000 if shown else count < 32, f"{name}: unexpected child color count {count}")

    sample("inside", (0x20, 0x70, 0xd0))
    mouse((770, 640), "left-down", "left-up")
    guest.enter(f"hideapp later {int(parent)} &")
    marker(guest, "READY")
    mouse((450, 295), "left-down", "left-up")
    guest.key("x")
    time.sleep(0.7)
    pressed = (0xee, 0xaa, 0x33)
    sample("typed", pressed)
    marker(guest, "AWAY")
    sample("away", pressed, False)
    keyboard(guest, "embedded child")
    marker(guest, "BACK")
    sample("back", pressed)
    diagnostics(guest, "embedded child")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--probe", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--compositor", type=Path)
    cli.add_argument("--peer", type=Path, help="also test WXE with build-pe-peer-windows.sh output")
    cli.add_argument("--peer-only", action="store_true", help="run just the embedded child check")
    args = cli.parse_args()
    if args.peer_only and not args.peer:
        cli.error("--peer-only requires --peer")
    if args.image or args.kernel or args.host_gpu:
        cli.error("requires a fresh shared base and the standard VGA display")
    base = args.base.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    print("Baseline", manifest["commit"], manifest["flavor"], flush=True)
    files = [(args.probe.resolve(strict=True), "/System/bin/hideapp")]
    if args.peer:
        files.append((args.peer.resolve(strict=True), "/System/bin/peerwin64.exe"))
    if args.compositor:
        files.append((args.compositor.resolve(strict=True), "/System/compositor/compositor"))
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    with ExitStack() as stack:
        folder = stack.enter_context(TemporaryDirectory(dir=args.output))
        disk = Path(folder) / "vm.qcow2"
        overlay(base, disk, files)
        qmp = str(args.output / "q")
        guest = stack.enter_context(boot(args, disk, fresh=True, online=False, cpus=2, qmp=qmp))
        try:
            diagnostics(guest, "login")
            keyboard(guest, "preflight")
            picture(guest, "preflight")
            diagnostics(guest, "preflight")
            print("Preflight passed", flush=True)
            if not args.peer_only:
                with pointer(guest, qmp) as mouse:
                    exercise(guest, "tray", mouse)
                    exercise(guest, mouse=mouse)
                exercise(guest, "restart")
            if args.peer:
                with pointer(guest, qmp) as mouse:
                    embedded(guest, mouse)
        except Exception:
            # A stopped VM cannot supply a screenshot. Keep the original error.
            with suppress(Exception):
                guest.screenshot("failure")
            raise
    print("PASS hidden app visibility and Terminal focus")


if __name__ == "__main__":
    main()
