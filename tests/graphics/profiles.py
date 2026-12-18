#!/usr/bin/env python3
"""Exercise the real profile picker across cold boots on a disposable disk."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile
import time

from PIL import Image, ImageChops, ImageStat

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from compat.desktop import desktop, options


def provision(args, tmp):
    root = tmp / "root"
    source = Path(args.image).resolve()
    args.image = tmp / "profiles.img"
    subprocess.run(["cp", "--sparse=always", source, args.image], check=True)
    conf = tmp / "users.conf"
    conf.write_text(
        "".join(
            f"[user]\nname={name}\nuid={uid}\ngid={uid}\nfullname={label}\n"
            for name, uid, label in [
                ("root", 0, "Admin"),
                ("ocean", 1000, "Ocean"),
                ("sun", 1001, "Sun"),
            ]
        )
    )
    subprocess.run(
        [
            "cmake",
            f"-DUSERS_CONF={conf}",
            f"-DSYSROOT_DIR={root}",
            "-DCONFIG_DIR=config",
            "-P",
            "config/provision_users.cmake",
        ],
        check=True,
    )
    subprocess.run(
        [
            "build/buildsystem/mkimage",
            "--uefi",
            "--bootloader",
            "build/bootx64.efi",
            "--kernel",
            "build/kernel/x86_64-anyos/release/anyos_kernel.elf",
            "--output",
            args.image,
            "--image-size",
            "4096",
            "--sysroot",
            root,
        ],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def check_picker(path):
    screenshot = Image.open(path).convert("RGB")
    for x, name in [(344, "fox"), (512, "frog")]:
        icon = Image.open(f"sysroot/System/media/avatars/{name}.png").convert("RGB")
        expected = icon.resize((84, 84)).crop((14, 14, 70, 70))

        def error(center):
            region = screenshot.crop((center - 28, 398, center + 28, 454))
            return sum(ImageStat.Stat(ImageChops.difference(expected, region)).mean) / 3

        assert error(x) < 40 and error(680) > 48, (name, error(x), error(680))


def verify(args):
    out = args.output
    for i in range(3):
        args.output = out / str(i)
        with desktop(
            args, snapshot=False, login=False, record=bool(args.video and i == 2)
        ) as (guest, mouse):
            guest.wait(rb"\[UEFI\] Framebuffer:")
            time.sleep(1)
            guest.key("v")
            guest.wait_login_ready()
            time.sleep(0.65)
            guest.screenshot("welcome")
            if i == 2 and args.video:
                recorder = subprocess.Popen(
                    [
                        sys.executable,
                        "tests/browser/record_desktop.py",
                        mouse.path.parent / "capture",
                        args.video,
                        "--seconds",
                        "8",
                    ]
                )
                time.sleep(1)
            if i:
                guest.key("esc")
                time.sleep(0.4)
            guest.screenshot("picker")
            if i == 2:
                check_picker(args.output / "guest-picker.png")
                # The last authenticated account was the unprivileged user.
                welcome = Image.open(args.output / "guest-welcome.png").convert("RGB")
                frog = Image.open("sysroot/System/media/avatars/frog.png").convert("RGB")
                sample = frog.resize((84, 84)).crop((14, 14, 70, 70))
                diff = ImageChops.difference(sample, welcome.crop((484, 382, 540, 438)))
                assert max(ImageStat.Stat(diff).mean) < 48, "wrong returning account"
                if args.video:
                    for key in ["right", "right", "left", "ret", "esc", "left", "ret"]:
                        guest.key(key)
                        time.sleep(0.62)
                    assert recorder.wait(timeout=12) == 0
                print(
                    "PASS: two saved portraits and fallback across cold boots",
                    flush=True,
                )
                break
            mouse.drag([344, 512][i], 426)
            guest.screenshot("selected")
            guest.key("ret")
            guest.wait(rb"dock: screen_size=", 20)
            time.sleep(2.2)
            guest.key("alt-r")
            guest.wait(rb"580x64|spawn: '/System/Runner.app'", 12)
            time.sleep(0.65)
            guest.enter("settings")
            guest.wait(rb"first_present tid=\d+ win=\d+ size=960x626", 20)
            time.sleep(0.5)
            mouse.drag(92, 209)
            guest.screenshot("profile")
            mouse.drag(316 + 64 * (i * 3), 340)
            time.sleep(1.2)
            guest.screenshot("saved")
            print("Saved profile", i, flush=True)
            time.sleep(0.6)
            guest.send("stop")
            log = guest.log.read_bytes()
            assert b"LXE Manager.app' -> T" not in log, f"LXE autostart on boot {i}"
            assert b"lxemanager: ui ready" not in log, f"LXE prompt on boot {i}"


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    options(parser, "build/diagnose/profiles")
    parser.add_argument("--video", type=Path)
    args = parser.parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=args.output) as work:
        provision(args, Path(work))
        verify(args)
