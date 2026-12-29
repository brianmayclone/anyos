# SPDX-License-Identifier: MIT
"""Observe the USB microphone menu with and without a playback driver on the 1024x768 compatibility desktop."""
from contextlib import contextmanager
import json
from pathlib import Path
import re
import socket
import subprocess
import sys
import tempfile
import time

from PIL import Image

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "compat"))
from common_base import DISK, overlay
from linux_gui import boot, parser
from qmp_mouse import pointer
from run import check, guest_diagnostics
from xhci_hub import Qmp, detach


@contextmanager
def control(path):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(10)
        sock.connect(path)
        with sock.makefile("rb") as stream:
            yield Qmp(sock, stream)


def picture(guest, name):
    time.sleep(2)
    guest.screenshot(name)
    return Image.open(guest.log.parent / f"verify-{name}.png").convert("RGB")


def slider(image, percent, second=0):
    check(image.size == (1024, 768), "unexpected guest size")
    for y, expected in [(76, percent), (138, second)]:
        blue = sum(image.getpixel((x, y)) == (39, 136, 252) for x in range(786, 993))
        print("slider", y, blue)
        check(abs(blue - max(0, round(2.06 * expected) - 9)) <= 5, "unexpected menu fill")


def attach_mic(guest, path):
    guest.offset = guest.log.stat().st_size
    with control(path) as qmp:
        qmp.command("device_add", driver="usb-redir", id="mic", bus="usbx.0", chardev="fixture")
    pattern = rb"USB: device (\d+) [^\n]*cafe:0003"
    address = int(re.search(pattern, guest.wait(pattern, 15))[1])
    return address


def exercise_capture(guest, path, fixture, menu_stop):
    from usb_capture import capture, verify_result

    before = picture(guest, "before")
    address = attach_mic(guest, path)
    region = (850, 1, 960, 24)
    if menu_stop:
        from usb_capture import stop_recording, verify_stopped
        attached = picture(guest, "attached")
        with pointer(guest, path) as mouse:
            start = capture(guest, mouse, fixture, True)
            stop_recording(guest, mouse, fixture, start)
            stopped = picture(guest, "stopped")
            check(attached.crop(region).tobytes() == stopped.crop(region).tobytes(), "active tray after stop")
            capture(guest, mouse, fixture, False)
            verify_stopped(fixture.read_bytes())
    else:
        with pointer(guest, path) as mouse:
            capture(guest, mouse, fixture, False)
            start = capture(guest, mouse, fixture, True)
    with control(path) as qmp:
        offset = guest.log.stat().st_size
        detach(guest, qmp, "mic", [address])
    if not menu_stop:
        guest.offset = offset
        guest.wait(b"MIC denied or stopped", 10)
        guest.wait(b"MIC bytes=.*?after=None", 10)
        verify_result(guest.log.read_bytes()[start:], True)
    after = picture(guest, "removed")
    active = Image.open(guest.log.parent / "verify-active.png").convert("RGB")
    dots = sum(active.getpixel((x, y)) == (255, 88, 56)
               for y in range(25) for x in range(925, 965))
    check(dots >= 5, "no active capture indicator")
    print("Active indicator pixels", dots)
    check(before.crop(region).tobytes() == after.crop(region).tobytes(), "tray did not return")
    print("PASS menu stop and fresh consent" if menu_stop else "PASS unplug during capture")


def exercise(guest, path, speakers):
    before = picture(guest, "before")
    if speakers:
        with pointer(guest, path) as mouse:
            mouse((946, 12), "left-down", "left-up", (500, 300))
            original = picture(guest, "original")
            slider(original, 80)
            mouse((946, 12), "left-down", "left-up", (500, 300))
            time.sleep(1)
    address = attach_mic(guest, path)
    region = (850, 1, 960, 24)
    offset = 62 if speakers else 0
    panel = (730, 33, 1010, 95 + offset)
    attached = picture(guest, "attached")
    unchanged = before.crop(region).tobytes() == attached.crop(region).tobytes()
    check(unchanged == speakers, "unexpected tray change on microphone attach")

    def check_gain(image, gain):
        if speakers:
            slider(image, 80, gain)
        else:
            slider(image, gain)

    with pointer(guest, path) as mouse:
        def click(point):
            mouse(point, "left-down", "left-up", (500, 300))
        click((946, 12))
        check_gain(picture(guest, "full"), 100)
        click((889, 76 + offset))
        half = picture(guest, "half")
        check_gain(half, 50)
        click((757, 65 + offset))
        muted = picture(guest, "muted")
        check_gain(muted, 0)
        check(muted.getpixel((757, 53 + offset)) == (202, 64, 78), "mute indicator missing")
        click((757, 65 + offset))
        restored = picture(guest, "restored")
        check(restored.crop(panel).tobytes() == half.crop(panel).tobytes(), "mute did not restore gain")
        click((946, 12))
        closed = picture(guest, "closed")
        check(closed.crop(panel).tobytes() == before.crop(panel).tobytes(), "menu still visible")
        click((946, 12))
        reopened = picture(guest, "reopened")
        check(reopened.crop(panel).tobytes() == half.crop(panel).tobytes(), "gain changed on reopen")
    with control(path) as qmp:
        detach(guest, qmp, "mic", [address])
    after = picture(guest, "removed")
    check(after.crop(panel).tobytes() == before.crop(panel).tobytes(), "menu survived removal")
    check(before.crop(region).tobytes() == after.crop(region).tobytes(), "tray did not return")
    if speakers:
        with pointer(guest, path) as mouse:
            mouse((946, 12), "left-down", "left-up", (500, 300))
            volume = picture(guest, "output")
            slider(volume, 80)
            # Compare the same open popup, including its shadow below the volume row.
            check(volume.crop(panel).tobytes() == original.crop(panel).tobytes(), "output menu changed")
    print("PASS gain, mute, reopen and removal", "with AC97" if speakers else "input only")


def main():
    cli = parser()
    cli.add_argument("--monitor", type=Path, required=True)
    cli.add_argument("--speakers", action="store_true", help="keep a virtual AC97 output throughout")
    cli.add_argument("--capture", type=Path, help="capture.rs guest probe for synthetic live removal")
    cli.add_argument("--menu-stop", action="store_true", help="stop from tray and deny the next request")
    args = cli.parse_args()
    if args.menu_stop and not args.capture:
        cli.error("--menu-stop requires --capture")
    if args.capture and args.speakers:
        cli.error("live removal uses the input-only fixture")
    args.output = args.output.resolve()
    args.output.mkdir(parents=True)
    base = args.build.resolve(strict=True)
    print("Baseline", json.loads((base / "manifest.json").read_text())["commit"])
    disk = args.output / "vm.qcow2"
    files = [(args.monitor.resolve(strict=True), "/System/audiomon")]
    if args.capture:
        files.append((args.capture.resolve(strict=True), "/System/bin/miccheck"))
    overlay(base, disk, files)
    args.usb_hotplug = True
    if args.speakers:
        args.audio_capture = args.output / "output.wav"
    with tempfile.TemporaryDirectory() as tmp:
        path = str(Path(tmp) / "q")
        mic = Path(tmp) / "mic"
        args.adjust_qemu = lambda cmd: cmd + ["-chardev", f"socket,id=fixture,path={mic}"]
        trace = args.output / "microphone.log"
        with trace.open("wb") as out:
            fixture = subprocess.Popen([sys.executable, HERE / "usb_mic.py", mic], stdout=out)
        try:
            for _ in range(100):
                if mic.exists():
                    break
                time.sleep(.02)
            check(mic.exists(), "missing fixture socket")
            with boot(args, disk, fresh=True, qmp=path, cpus=4, online=False) as guest:
                if args.capture:
                    exercise_capture(guest, path, trace, args.menu_stop)
                else:
                    exercise(guest, path, args.speakers)
        finally:
            try:
                fixture.wait(timeout=3)
            except subprocess.TimeoutExpired:
                fixture.terminate()
                fixture.wait(timeout=5)
            output = trace.read_bytes()
            print("fixture", output)
        check(fixture.returncode == 0, "fixture failed")
        if args.capture:
            check(output.count(b"start packets") == 1, "unexpected stream count")
        else:
            check(output.strip() == b"packets 0", "unexpected capture")
    log = guest.log.read_bytes()
    devices = re.findall(rb"Audio: registered '([^\r\n]+)'", log)
    check(devices == ([b"Intel AC'97"] if args.speakers else []), f"unexpected audio devices {devices}")
    check(not guest_diagnostics(log), "guest diagnostics")


if __name__ == "__main__":
    main()
