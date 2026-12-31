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
        if window in visible:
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


def exercise(guest, restart=False):
    prefix = "restart-" if restart else ""
    guest.enter("hideapp restart &" if restart else "hideapp &")
    tid = marker(guest, "START")
    check(tid and int(tid) > 0, "missing probe TID")
    marker(guest, "A")
    picture(guest, prefix + "a", "A")
    if not restart:
        for phase in ("HIDDEN", "B", "MOVED", "MODAL", "MAX"):
            marker(guest, phase)
            picture(guest, phase.lower())
            keyboard(guest, phase)
        marker(guest, "FOCUS")
        picture(guest, "focus", "B")
        marker(guest, "RESTORE")
        picture(guest, "restore", "AB")
        marker(guest, "REHIDE")
        picture(guest, "rehide")
    marker(guest, "DONE")
    guest.wait(rb"lxe exit: tid=" + tid + rb" parent=\d+ code=0 ", 10)
    time.sleep(0.6)
    picture(guest, prefix + "exit")
    diagnostics(guest, prefix + "exit")


def main():
    cli = parser()
    cli.description = __doc__
    cli.add_argument("--probe", type=Path, required=True)
    cli.add_argument("--base", type=Path, default=ROOT / "clean")
    cli.add_argument("--compositor", type=Path)
    args = cli.parse_args()
    if args.image or args.kernel or args.host_gpu:
        cli.error("requires a fresh shared base and the standard VGA display")
    base = args.base.resolve(strict=True)
    manifest = json.loads((base / "manifest.json").read_text())
    print("Baseline", manifest["commit"], manifest["flavor"], flush=True)
    files = [(args.probe.resolve(strict=True), "/System/bin/hideapp")]
    if args.compositor:
        files.append((args.compositor.resolve(strict=True), "/System/compositor/compositor"))
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=False)
    with ExitStack() as stack:
        folder = stack.enter_context(TemporaryDirectory(dir=args.output))
        disk = Path(folder) / "vm.qcow2"
        overlay(base, disk, files)
        guest = stack.enter_context(boot(args, disk, fresh=True, online=False, cpus=2))
        try:
            diagnostics(guest, "login")
            keyboard(guest, "preflight")
            picture(guest, "preflight")
            diagnostics(guest, "preflight")
            print("Preflight passed", flush=True)
            exercise(guest)
            exercise(guest, restart=True)
        except Exception:
            # A stopped VM cannot supply a screenshot. Keep the original error.
            with suppress(Exception):
                guest.screenshot("failure")
            raise
    print("PASS hidden app visibility, Terminal focus and restart")


if __name__ == "__main__":
    main()
