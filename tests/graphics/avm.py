#!/usr/bin/env python3
"""AVM on a disposable 1024x768 guest desktop with nested AMD-V or VT-x.

Start from a fresh image. --media also expects /t.iso (El Torito serial
marker AVM MBR PASS), /vmlinuz and /initrd (marker AVM LINUX PASS).
--input boots /key.img assembled from tests/graphics/avm_input.asm.
The default run is offline. --download explicitly enables guest networking
to test cancelling and restarting Ubuntu on a disposable exFAT volume.
"""
import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def write(guest, text):
    for char in text:
        guest.key("shift-" + char.lower() if char.isupper()
                  else {".": "dot", "/": "shift-7", " ": "spc", "z": "y", "y": "z"}.get(char, char))
    time.sleep(.65)


def open_app(guest):
    write(guest, "/Applications/AVM.app")
    guest.key("ret")
    ready = guest.wait(rb"\[permdialog\] entering event loop|avmmanager: ui ready", 20)
    if b"permdialog" in ready:
        guest.screenshot("permissions")
        guest.key("ret")
    guest.wait(rb"avmmanager: Probe exited 0", 25)
    time.sleep(.8)


def choose_preset(click, kind):
    # The assistant shows four presets. Use the full row hit area.
    click(448, {"linux": 275, "windows": 365, "kernel": 455, "iso": 545}[kind])


def download_form(guest, click, filename):
    click(480, 387)
    for y, value in [(339, "/Volumes/disk1"), (409, filename)]:
        click(465, y)
        guest.key("ctrl-a")
        write(guest, value)


def installers(guest, click):
    choose_preset(click, "linux")
    for count, minimum in enumerate((28 << 20, 4 << 20), 1):
        download_form(guest, click, "linux.iso")
        guest.screenshot(f"ready-{count}")
        click(774, 580)
        while True:
            result = guest.wait(rb"AVMFETCH (?:ERROR .+|DONE|PROGRESS \d+ \d+)", 120)
            match = re.search(rb"AVMFETCH PROGRESS (\d+)", result)
            assert match, result[-250:]
            if int(match.group(1)) >= minimum:
                guest.screenshot(f"progress-{count}")
                click(637, 580)
                break
        result = guest.wait(rb"avmmanager: Fetch exited 1", 90)
        assert b"Download cancelled." in result, result[-250:]
        time.sleep(.5)
    click(656, 580)


def power_off(guest, click):
    click(899, 171)
    guest.screenshot("power")
    click(792, 203)
    guest.wait(rb"avmmanager: Guest exited 0", 25)


def exercise(guest, click, args):
    open_app(guest)
    guest.screenshot("choices")
    # Leaving a pressed title icon cancels the command. The rest of the
    # frame still drags, and the same icon must follow the moved window.
    click(765, 216, -80, 60)
    click(514, 216, 70, -45)
    guest.screenshot("moved")
    assert b"AVM TEST PASS" not in guest.log.read_bytes()
    click(584, 171, -70, 45)
    click(765, 216)
    status = guest.wait(rb"avmmanager: Test exited 0", 20)
    assert b"AVM TEST PASS" in status
    click(899, 171)
    if args.download:
        installers(guest, click)

    # Disk creation only writes three small AVMDISK1 headers to the snapshot.
    choose_preset(click, "windows")
    click(783, 580)
    for y in (286, 356, 426):
        click(705, y)
        click(772, 580)
    guest.screenshot("hardware")
    click(783, 633)
    guest.wait(rb"avmmanager: library saved, 1 machines", 15)
    click(249, 351)
    time.sleep(1)
    open_app(guest)
    guest.screenshot("reopened")
    # Editing a saved machine checks that ConfD returned all three drive paths.
    click(702, 410)
    click(783, 580)
    guest.screenshot("reopened-hardware")
    click(783, 633)
    guest.wait(rb"avmmanager: library saved, 1 machines", 15)

    if args.input:
        click(765, 351)
        choose_preset(click, "linux")
        click(783, 580)
        click(454, 216)
        click(442, 286)
        write(guest, "/key.img")
        click(783, 633)
        guest.wait(rb"avmmanager: library saved, 2 machines", 15)
        click(750, 455)
        guest.wait(rb"AVM input ready", 40)
        time.sleep(1)
        click(421, 410)
        guest.key("a")
        guest.wait(rb"AVM key pass", 10)
        # Tab must stay inside the guest, even when followed by a key
        # that would activate the next focusable host control.
        for key in ("tab", "shift-tab"):
            guest.key(key)
            guest.wait(rb"AVM tab pass", 10)
            guest.key("spc")
            guest.wait(rb"AVM space pass", 10)
        click(626, 439)
        status = guest.wait(rb"AVM mouse 09 00 00", 10)
        packets = re.findall(rb"AVM mouse 28 (..) (..)", status)
        # 205 x 29 desktop units at a 722x451 logical canvas correspond
        # to 182 x 26 guest pixels. The i8042 reports an inverted Y axis.
        dx = sum(int(x, 16) for x, _ in packets)
        dy = sum(256 - int(y, 16) for _, y in packets)
        assert abs(dx - 182) <= 2 and abs(dy - 26) <= 2, (dx, dy)
        guest.wait(rb"AVM mouse 08 00 00", 10)
        guest.screenshot("input")
        click(835, 171)  # Serial console
        guest.screenshot("serial")
        click(867, 171)  # Back to display
        click(867, 171)  # Keyboard menu
        guest.screenshot("keyboard")
        assert b"AVM CAD pass" not in guest.log.read_bytes()
        click(790, 202)
        guest.wait(rb"AVM CAD pass", 10)
        power_off(guest, click)
        click(899, 171)
        # Remove the temporary entry before exercising the ISO workflow.
        click(702, 455)
        click(234, 580)
        click(681, 477)
        guest.wait(rb"avmmanager: library saved, 1 machines", 15)
        # Repeated keys after a removal must never confirm another removal.
        guest.key("ret")
        guest.key("spc")
        time.sleep(.5)
        assert b"library saved, 0 machines" not in guest.log.read_bytes()

    if args.media:
        click(765, 351)
        choose_preset(click, "linux")
        click(443, 339)
        write(guest, "/t.iso")
        click(783, 580)
        click(454, 216)
        click(783, 633)
        guest.wait(rb"avmmanager: library saved, 2 machines", 15)
        click(750, 455)
        guest.wait(rb"AVM MBR PASS", 60)
        time.sleep(1)
        guest.screenshot("firmware")
        power_off(guest, click)
        click(899, 171)

        click(765, 306)
        choose_preset(click, "kernel")
        click(443, 339)
        write(guest, "/vmlinuz")
        click(443, 409)
        write(guest, "/initrd")
        click(783, 580)
        click(783, 633)
        guest.wait(rb"avmmanager: library saved, 3 machines", 15)
        time.sleep(.5)
        guest.screenshot("library")
        # A fourth entry opens the shorter last page. Verify both arrows
        # and remove the temporary entry, returning to the first page.
        click(765, 261)
        choose_preset(click, "iso")
        click(443, 339)
        write(guest, "/t.iso")
        click(783, 580)
        click(783, 633)  # Empty system disk opens the creation assistant
        click(772, 580)
        guest.screenshot("custom-iso-disk")
        click(783, 633)
        guest.wait(rb"avmmanager: library saved, 4 machines", 15)
        guest.screenshot("last-page")
        click(669, 261)
        click(701, 261)
        click(702, 320)
        click(234, 580)
        click(681, 477)
        guest.wait(rb"avmmanager: library saved, 3 machines", 15)
        guest.key("ret")
        time.sleep(.5)
        # This click must launch the third machine, not a stale hidden row.
        click(415, 500)
        time.sleep(.5)
        guest.screenshot("kernel-start")
        guest.wait(rb"AVM LINUX PASS", 60)
        time.sleep(.5)
        guest.screenshot("linux")
        power_off(guest, click)
        click(115, 171)
    else:
        click(249, 351)
    time.sleep(1)
    guest.command("sync")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/avm-manager")
    parser.add_argument("--media", action="store_true")
    parser.add_argument("--input", action="store_true")
    parser.add_argument("--download", action="store_true")
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        extra = {}
        if args.download:
            volume = Path(work) / "media.img"
            with volume.open("xb") as f:
                f.truncate(8 << 30)
            subprocess.run(["mkfs.exfat", "-L", "AVM", volume], check=True)
            extra["extra_drives"] = [f"if=none,id=data,format=raw,file={volume}"]
            extra["extra_devices"] = ["ide-hd,drive=data,bus=ahci0.1"]
        with desktop(args, network=args.download, memory_mib=3072, **extra) as (guest, mouse):
            exercise(guest, mouse.drag, args)
        if args.download:
            result = subprocess.check_output(["fsck.exfat", "-n", volume], text=True)
            assert "directories 1, files 0" in result, result
    print("AVM control center passed")


if __name__ == "__main__":
    main()
