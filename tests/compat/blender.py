#!/usr/bin/env python3
"""Install Blender on LXE, render a PNG and edit a saved project after reboot."""
from pathlib import Path
import re
import shutil
import tempfile
import time

from PIL import Image, ImageChops

from linux_gui import boot, parser, stage
from qmp_mouse import pointer
from run import check
from selfhost.extract import extract

PROJECT = "/home/lxe-0/cube.blend"
SCRIPT = "--python-exit-code 1 --python /opt/scene.py"


def prepare(root, opt):
    shutil.copyfile(Path(__file__).with_name("blender_scene.py"), opt / "scene.py")


def install(guest):
    out = guest.command("lxe blender --setup", timeout=1500)
    check(b"blender: ready" in out, "Blender installation incomplete")
    out = guest.command("lxe blender --background --factory-startup " + SCRIPT, timeout=180)
    check(b"CYCLES_RENDER_OK" in out and b"Sample 6/6" in out, "Cycles render failed")
    guest.enter("sync")
    time.sleep(3)


def check_render(disk, output):
    root = "/System/var/lxe/rootfs"
    extract(disk, root + "/home/lxe-0/render.png", output / "render.png")
    with Image.open(output / "render.png") as image:
        image.load()
        check(image.format == "PNG" and image.size == (480, 320), "incorrect output image")
        # The default cube's three faces have different illumination.
        gray = image.convert("L")
        top, left, right = [gray.getpixel(p) for p in [(240, 110), (200, 165), (285, 165)]]
        check(top > right + 20 and right > left + 20, "missing cube or incorrect shading")
    extract(disk, root + PROJECT, output / "cube.blend")
    with (output / "cube.blend").open("rb") as project:
        check(project.read(7) == b"BLENDER", "invalid project")


def viewport(guest, name):
    guest.screenshot(name)
    with Image.open(guest.log.with_name(f"{guest.log.stem}-{name}.png")) as image:
        return image.crop((305, 305, 545, 550)).convert("RGB")


def edit(guest, qmp):
    version = guest.command("lxe blender --version")
    check(b"Blender 3.4" in version and b"preparing Debian" not in version,
          "unexpected version or package reinstallation")
    guest.enter(f"lxe blender {PROJECT} {SCRIPT}")
    output = guest.wait(rb"BLENDER_GL [^\r\n]+[\r\n]", timeout=90)
    check(b"CUBE_SCALE_OK 1" in output and b"llvmpipe" in output,
          "wrong project or renderer")
    print(re.search(rb"BLENDER_GL [^\r\n]+", output)[0].decode(), flush=True)
    with pointer(guest, qmp, .25) as mouse:
        # Wait for the first 3D frame, then position the mouse in the viewport.
        deadline = time.monotonic() + 45
        while time.monotonic() < deadline:
            before = viewport(guest, "before")
            colors = before.getcolors(before.width * before.height)
            if sum(n for n, (r, g, b) in colors if r > 220 and 80 < g < 190 and b < 90) > 60:
                break
        else:
            raise TimeoutError("no selected cube in the viewport")
        mouse((473, 378), (452, 370))
        for key in ["s", "2", "ret"]:
            guest.key(key)
            time.sleep(.65)
        time.sleep(2)
        after = viewport(guest, "after")
        check(sum(ImageChops.difference(before, after).convert("L").histogram()[20:]) > 8000,
              "scale command did not change the viewport")
        guest.key("ctrl-s")
        guest.wait(rb'Saved "cube\.blend"', timeout=40)
        mouse("wheel-up", "wheel-up")
        time.sleep(1)
        zoomed = viewport(guest, "zoomed")
        check(sum(ImageChops.difference(after, zoomed).convert("L").histogram()[20:]) > 2000,
              "wheel did not zoom the viewport")
        mouse("middle-down", (484, 398), (514, 427), (554, 464), "middle-up")
        time.sleep(1)
        rotated = viewport(guest, "rotated")
        check(sum(ImageChops.difference(zoomed, rotated).convert("L").histogram()[20:]) > 2000,
              "middle-button drag did not rotate the viewport")
        guest.key("ctrl-q")
        out = guest.wait(guest.done, 45)
        check(b"Blender quit" in out and b"[ERROR]" not in out, "unclean exit")
    time.sleep(1)
    out = guest.command(f"lxe blender -b {PROJECT} {SCRIPT} -- verify", timeout=120)
    check(b"CUBE_SCALE_OK 2" in out, "saved scale was lost on reopening")
    print("PASS Cycles PNG, offline 3D viewport, scale, save and reopen", flush=True)


def main():
    args = parser().parse_args()
    args.output = args.output.resolve()
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.image or stage(args, prepare)
    if not args.image:
        with boot(args, disk, install=True) as guest:
            install(guest)
    check_render(disk, args.output)
    with tempfile.TemporaryDirectory() as work:
        qmp = work + "/qmp"
        with boot(args, disk, qmp=qmp) as guest:
            edit(guest, qmp)


if __name__ == "__main__":
    main()
