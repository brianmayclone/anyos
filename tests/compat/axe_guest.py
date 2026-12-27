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


def app_constructors(guest):
    for package in ("com.twofasapp", "org.fossify.math", "com.fsck.k9", "org.schabi.newpipe"):
        output = guest.command("axe check-app " + package, 80)
        check(output.count(b"AXE_APP_CONSTRUCTOR_OK") == 2 and b"AXE_APP_CONSTRUCTORS_OK" in output,
              "missing Application or launcher constructor for " + package)
        print("PASS AXE application and launcher constructors", package)


def aegis_toast(guest, socket):
    guest.enter("axe aegis toast")
    guest.wait(rb"AXE_TOAST_SENT", 90)
    guest.wait(rb"notifyd: show notification", 10)
    time.sleep(1)
    shown = picture(guest, "toast")
    time.sleep(4)
    hidden = picture(guest, "dismiss")
    region = (712, 48, 906, 110)
    check(shown.crop(region).tobytes() != hidden.crop(region).tobytes(),
          "notification missing or failed to dismiss")
    with pointer(guest, socket) as mouse:
        mouse((346, 40), "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_CLOSED", 10)
        guest.wait(guest.done, 10)
    print("PASS AXE Android text toast, dismissal and window close")


def aegis_window(guest, socket):
    check(b"AXE_WINDOW_VALIDATION_OK" in guest.command("axe window-check", 30),
          "runtime accepted an invalid window request")
    guest.enter("axe aegis window")
    started = guest.wait(rb"AXE_WINDOW_SENT", 90)
    for marker in (b"AXE_ACTIVITY_CREATE_OK", b"AXE_DECOR_OK 360x640",
                   b"AXE_WINDOW_REPOSITORY_OK", b"AXE_WINDOW_STARTED", b"AXE_WINDOW_RESUMED",
                   b"AXE_FRAME_OK", b"AXE_WINDOW_OPEN"):
        check(marker in started, f"missing Android milestone {marker!r}")
    tid = re.search(rb"spawn: '/System/axe/system/bin/linker64' -> T([0-9]+) ", started)[1]
    time.sleep(1.5)
    def check_view(label):
        screen = picture(guest, label)
        check(screen.getpixel((638, 641)) == (217, 226, 255), "missing Android add button")
        check(screen.getpixel((662, 716)) == (255, 255, 255), "missing AXE shield")
        check(screen.getpixel((374, 190)) == (48, 63, 159), "no synthetic account card")
        return screen.crop((332, 118, 692, 122)).tobytes()
    progress = check_view("aegis-window")
    time.sleep(2)
    check(check_view("aegis-next") != progress, "Android timer did not advance")
    with pointer(guest, socket) as mouse:
        mouse((234, 252), "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_EVENT_OK", 10)
        time.sleep(1.5)
        mouse((666, 728), "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_EVENT_OK", 10)
        time.sleep(1.5)
        check_view("aegis-restored")
        mouse((648, 650), "left-down", "left-up")
        for _ in range(2):
            guest.wait(rb"AXE_WINDOW_EVENT_OK", 10)
        picture(guest, "aegis-click")
        mouse((346, 40), "left-down", "left-up")
        guest.wait(rb"AXE_WINDOW_CLOSED", 10)
        guest.wait(rb"exit: tid=" + tid + rb" parent=\d+ code=0 ", 10)
        guest.wait(guest.done, 10)
        picture(guest, "aegis-closed")
    print("PASS AXE Android window, focus, Dock, touch dispatch and clean exit")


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
                   b"AXE_ACTIVITY_ATTACH_OK", b"AXE_ACTIVITY_THEME_OK", b"AXE_LAYOUT_XML_OK",
                   b"AXE_HWUI_REGISTER_OK", b"AXE_CANVAS_OK", b"AXE_INPUT_EVENTS_OK",
                   b"AXE_DRAWABLE_OK", b"AXE_DISPLAY_OK 360x640 160dpi", b"AXE_FONTS_OK",
                   b"AXE_ACTIVITY_CREATE_OK", b"AXE_DECOR_OK 360x640", b"AXE_FRAME_OK",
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


def newest_in_dock(screen):
    """The Dock icon of the program started last: the mark on the right."""
    marks = [x for x in range(screen.width) if min(screen.getpixel((x, 753))) > 200]
    check(marks, "no running program in the Dock")
    return marks[-1] - 1, 725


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
        mouse(newest_in_dock(picture(guest, "background")), "left-down", "left-up")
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
    cli.add_argument("--aegis-window", action="store_true", help="run the standalone Aegis window test")
    cli.add_argument("--aegis-toast", action="store_true", help="run only the Android text toast test")
    cli.add_argument("--apps", action="store_true", help="test all four additional upstream releases")
    args = cli.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory() as work:
        qmp = str(Path(work) / "q")
        with boot(args, args.image or args.build / "anyos-uefi.img", fresh=True, qmp=qmp, cpus=2) as vm:
            if args.apps:
                app_constructors(vm)
            if args.aegis_toast:
                aegis_toast(vm, qmp)
                raise SystemExit(0)
            if args.aegis_window:
                aegis_window(vm, qmp)
                raise SystemExit(0)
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
