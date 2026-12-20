"""Standard-user Settings regression on two cold boots of one private overlay."""
import argparse
from pathlib import Path
import time

from PIL import Image, ImageChops

from common_base import overlay
from linux_gui import boot
from qmp_mouse import pointer
from run import check


def exercise(args):
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=False)
    args.output = out
    disk = out / "vm.qcow2"
    patch = []
    if args.compositor:
        patch.append((args.compositor.resolve(), "/System/compositor/compositor"))
    if args.settings:
        patch.append((args.settings.resolve(), "/Applications/Settings.app/Settings"))
    overlay(Path("build/common-base/current").resolve(), disk, patch)
    args.persistent_overlay = True
    qmp = str(out / "qmp")
    speed = (802, 360, 876, 390)
    content = (270, 105, 530, 565)
    for phase in ("set", "restore"):
        with boot(args, disk, fresh=True, standard_user=True, qmp=qmp) as guest, pointer(guest, qmp) as mouse:
            def click(x, y, button="left"):
                mouse((x, y), button + "-down", button + "-up")
                time.sleep(.5)

            def shot(name):
                time.sleep(.6)
                path = out / "desktop.ppm"
                guest.send(f"screendump {path}")
                with Image.open(path) as image:
                    image.save(out / (name + ".png"))
                    return image.convert("RGB")

            def scroll(natural):
                click(104, 242)
                prefix = "natural" if natural else "normal"
                before = shot(prefix + "-before").crop(content)
                for direction in ("down", "up"):
                    mouse((600, 350), *(["wheel-" + direction] * 3))
                    now = shot(prefix + "-" + direction).crop(content)
                    changed = ImageChops.difference(before, now).getbbox() is not None
                    # At the top, wheel-down only moves conventional scrolling.
                    # Wheel-up must then move both, even if inertia is settling.
                    check(changed == (direction == "up" or not natural), "unexpected wheel direction")
                    before = now
                click(104, 604)

            time.sleep(1)
            click(663, 722)
            time.sleep(2)
            click(104, 604)
            page = shot(phase)
            if phase == "set":
                click(914, 191)
                click(915, 376)
                click(915, 376)
                changed = shot("changed")
                expected = changed.crop(speed)
                check(ImageChops.difference(page.crop(speed), expected).getbbox(), "speed unchanged")
            else:
                check(not ImageChops.difference(expected, page.crop(speed)).getbbox(), "speed reset")
                r, g, b = page.getpixel((911, 191))
                check(g > max(r, b) + 60, "natural scrolling reset")
                scroll(True)
                click(914, 191)
                scroll(False)
                click(914, 238)
                click(104, 242, "right")
                r, g, b = shot("swapped").getpixel((76, 242))
                check(b > r + 30, "secondary button did not select General")
        guest.log.rename(out / (phase + ".log"))


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("output", type=Path)
    cli.add_argument("--compositor", type=Path)
    cli.add_argument("--settings", type=Path)
    cli.add_argument("--qemu", default="qemu-system-x86_64")
    cli.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    exercise(cli.parse_args())
    print("MOUSE_PROFILE_OK")
