#!/usr/bin/env python3
"""Exercise the native AXE sample on a disposable anyOS desktop (1024x768)."""
from pathlib import Path
import re
import tempfile
import time

from PIL import Image

from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check


def picture(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"verify-{name}.png")) as image:
        check(image.size == (1024, 768), "requires the standard test desktop")
        return image.convert("RGB")


def planet(image):
    points = [(x, y) for y in range(268, 565, 3) for x in range(260, 845, 3)
              if image.getpixel((x, y)) == (255, 170, 50)]
    check(len(points) > 40, "no rendered planet in the activity window")
    return tuple(sum(axis) // len(axis) for axis in zip(*points))


def launch(guest, command):
    guest.enter(command)
    started = guest.wait(rb"spawn: '/System/axe/system/bin/activity' -> T[0-9]+ ", 30)
    return re.search(rb"spawn: '/System/axe/system/bin/activity' -> T([0-9]+) ", started)[1]


def close(guest, mouse, tid):
    mouse((270, 236), "left-down", "left-up")
    guest.wait(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", 10)
    guest.wait(guest.done, 10)


def bionic(guest):
    help_text = guest.command("axe linker", 45)
    check(b"PROGRAM [ARGS-FOR-PROGRAM...]" in help_text, "missing Android linker help")
    probe = guest.command("axe bionic", 45)
    check(re.search(rb"AXE_BIONIC_OK pid=[1-9][0-9]*", probe), "Bionic probe failed")
    print("PASS AXE Android linker, Bionic allocation, formatting and stdio")


def art(guest):
    dex = guest.command("axe dex", 45)
    check(b"Processing '/system/framework/core-libart.jar'" in dex
          and b"Checksum verified" in dex, "DEX verification failed")
    help_text = guest.command("axe art", 45)
    check(b"dalvikvm: [options] class [argument ...]" in help_text
          and b"-Xbootclasspath:" in help_text, "ART help failed")
    for _ in range(2):
        java = guest.command("axe java", 60)
        check(b"AXE_JAVA_OK Integer.parseInt=699" in java
              and b"art-probe F " not in java and b"EXCEPTION:" not in java,
              "ART initialization, Java call or shutdown failed")
    print("PASS AXE libcore DEX, ART startup and repeated Integer.parseInt via JNI")


def aegis(guest):
    for _ in range(2):
        check_aegis_launch(guest.command("axe aegis", 90))
    print("PASS AXE repeated Aegis startup, encrypted RAM vault, resources, permission denial, "
          "private receiver and dynamic shortcut")


def check_aegis_launch(output):
    for marker in (b"AXE_FRAMEWORK_OK android.net.Uri", b"AXE_AEGIS_LOADED TotpInfo",
                   b"AXE_BINDER_NDK_OK local lifecycle and ping", b"AXE_ACTIVITY_THREAD_OK",
                   b"AXE_RESOURCES_OK app_name activity_main theme",
                   b"AXE_SYSTEM_ASSETS_OK", b"AXE_SYSTEM_RESOURCES_OK framework-res.apk",
                   b"AXE_SERVICE_MANAGER_OK local registry", b"AXE_CONTEXT_OK system",
                   b"AXE_APP_CONTEXT_OK", b"AXE_APP_ATTACHED", b"AXE_APP_TITLE_OK",
                   b"AXE_PROFILE_OK private RAM", b"AXE_APP_ONCREATE_OK",
                   b"AXE_APP_RECEIVER_SHORTCUT_OK",
                   b"AXE_AEGIS_TOTP_OK RFC6238", b"AXE_AEGIS_VAULT_OK encrypted roundtrip"):
        check(marker in output, f"Aegis compatibility probe failed at {marker!r}")
    check(b"aegis-probe F " not in output and b"EXCEPTION:" not in output,
          "Aegis probe reported a fatal error")
    check(output.count(b"AXE_APP_CONSTRUCTOR_OK") == 2, "Aegis constructors failed")
    check(b"Missing ActivityManager" not in output, "Android permission fallback active")
    for error in (b"Exception in thread", b"UnsatisfiedLinkError", b"Uncaught exception",
                  b"ServiceNotFoundException"):
        check(error not in output, f"Aegis startup error {error!r}")


def binder(guest):
    for _ in range(2):
        probe = guest.command("axe binder", 45)
        check(b"AXE_BINDER_OK protocol=8 identity fd reply death" in probe
              and b"AXE_BINDER_FAIL" not in probe and b"Binder test failed" not in probe,
              "Binder transaction or cleanup failed")
    print("PASS AXE Binder IPC, ownership, FD transfer, reply, death and context reuse")


def colors(guest, socket):
    tid = launch(guest, "axe sample")
    missing = {(255, 0, 0), (0, 255, 0), (0, 0, 255)}
    for index in range(24):
        time.sleep(.31)
        image = picture(guest, f"colors-{index}")
        missing.discard(image.getpixel((510, 390)))
        if not missing:
            break
    check(not missing, f"missing NDK frames: {sorted(missing)}")
    with pointer(guest, socket, delay=.025) as mouse:
        close(guest, mouse, tid)
    print("PASS AXE independent NDK sample, RGB cycle and clean exit")


def exercise(guest, socket, bootstrap):
    if bootstrap:
        output = guest.command("axe run bootstrap", 45)
        check(b"AXE_BOOTSTRAP_OK" in output, "Android ELF and environment check failed")
    tid = launch(guest, "axe play")
    time.sleep(1)
    first = planet(picture(guest, "first"))
    with pointer(guest, socket, delay=.025) as mouse:
        for attempt in range(4):
            position = planet(picture(guest, "moving"))
            if attempt == 0:
                check(first != position, "activity did not advance")
            mouse(position, "left-down", "left-up")
            scored = picture(guest, "score")
            if scored.getpixel((300, 272)) == (210, 255, 129):
                break
        else:
            raise RuntimeError("no score change after pointer input")
        mouse((208, 382), "left-down", "left-up")
        picture(guest, "background")
        mouse((662, 725), "left-down", "left-up")
        restored = picture(guest, "restored")
        check(restored.getpixel((300, 272)) == (210, 255, 129), "score lost after Dock restore")
        check(planet(restored) != planet(picture(guest, "resumed")), "game did not resume")
        # Extend only the right edge. The 512x320 surface should move 64 px
        # to the right, with unchanged pixel scale and canvas-local taps.
        mouse((767, 416), "left-down", (799, 416), (895, 416), "left-up")
        time.sleep(.45)
        wide = picture(guest, "wider")
        green = (210, 255, 129)
        check(wide.getpixel((364, 272)) == green and wide.getpixel((300, 272)) != green,
              "score not centered after horizontal resize")
        mouse((290, 330), "left-down", "left-up")
        check(picture(guest, "margin").getpixel((364, 272)) == green,
              "tap in margin reached the activity")
        for _ in range(5):
            mouse(planet(picture(guest, "target")), "left-down", "left-up")
            if picture(guest, "hit").getpixel((410, 272)) == green:
                break
        else:
            raise RuntimeError("no second score after resize")
        close(guest, mouse, tid)
    print("PASS AXE activity, animation, input, Dock restore, lifecycle and clean exit")


if __name__ == "__main__":
    cli = parser()
    cli.add_argument("--bootstrap", action="store_true", help="also run the installed bootstrap probe")
    cli.add_argument("--colors", action="store_true", help="also test the optional Colors.apk")
    cli.add_argument("--bionic", action="store_true", help="also test the optional Android runtime")
    cli.add_argument("--binder", action="store_true", help="test Binder with the Bionic fixtures")
    cli.add_argument("--art", action="store_true", help="verify libcore and load the ART launcher")
    cli.add_argument("--aegis", action="store_true", help="run the pinned Aegis APK compatibility test")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "q")
        with boot(args, args.image or args.build / "anyos-uefi.img", fresh=True, qmp=qmp, cpus=2) as vm:
            if args.bionic:
                bionic(vm)
            if args.binder:
                binder(vm)
            if args.art:
                art(vm)
            if args.aegis:
                aegis(vm)
            if args.colors:
                colors(vm, qmp)
            exercise(vm, qmp, args.bootstrap)
