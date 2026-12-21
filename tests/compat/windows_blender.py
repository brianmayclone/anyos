#!/usr/bin/env python3
"""Check a private portable Win64 Blender build in a shared-base snapshot."""
import argparse
from pathlib import Path
import re

from common_base import ROOT, overlay
from linux_gui import boot
from overlay_files import inject_esp_kernel
from run import check

DEST = "/System/var/wxe/drive_c/Blender"


def run(args):
    app = args.app.resolve(strict=True)
    for name in ("blender.exe", "blender_cpu_check.dll", "blender.shared"):
        check((app / name).exists(), f"missing {name}")
    base = (ROOT / "current").resolve(strict=True)
    args.output.mkdir(parents=True, exist_ok=True)
    disk = args.output / "test.qcow2"
    files = [(app, DEST)]
    if args.render:
        script = args.output.resolve() / "render.py"
        script.write_text("""import bpy
scene = bpy.context.scene
scene.render.engine = 'CYCLES'
scene.cycles.device = 'CPU'
scene.cycles.samples = 2
scene.render.resolution_percentage = 10
scene.render.filepath = 'C:/Blender/check.png'
bpy.ops.render.render(write_still=True)
image = bpy.data.images.load(scene.render.filepath)
assert tuple(image.size) == (192, 108)
# Check the cube against the background without requiring a bit-exact render.
red = image.pixels[:][::4]
assert max(red) - min(red) > 0.05
print('WXE_RENDER_OK', flush=True)
# Mutate again after saving so the check requires a fresh load from disk.
path = 'C:/Blender/check.blend'
cube = bpy.data.objects['Cube']
cube.location.x = 2.5
bpy.ops.wm.save_as_mainfile(filepath=path)
cube.location.x = 0.0
bpy.ops.wm.open_mainfile(filepath=path)
assert bpy.data.objects['Cube'].location.x == 2.5
print('WXE_PROJECT_OK', flush=True)
""")
        files.append((script, DEST + "/render.py"))
    if args.wxe:
        files.append((args.wxe.resolve(strict=True), "/System/bin/wxe"))
    if args.kernel:
        files.append((args.kernel.resolve(strict=True), "/System/kernel.bin"))
    overlay(base, disk, files)
    if args.kernel:
        inject_esp_kernel(base / "anyos-uefi.img", disk, args.kernel.resolve())
    with boot(args, disk, fresh=True, online=False) as guest:
        guest.command("wxe setup", timeout=120)
        guest.enter(f"wxe run {DEST}/blender.exe --version")
        exit_pattern = rb"wxe run: process \d+ exited with (\d+)"
        trace = guest.wait(exit_pattern + rb"|sys_wxe_spawn: FAILED[^\r\n]*\n|\[FATAL\]", 120)
        check(re.search(exit_pattern, trace), f"Blender failed to start, see {guest.log}")
        status = int(re.search(exit_pattern, trace)[1])
        check(status == 0, f"Blender process exited with {status:#010x}")
        version = re.search(rb"Blender (\d+\.\d+\.\d+)", trace)
        check(version, "Blender exited without a version")
        print("PASS Blender", version[1].decode(), "version probe", flush=True)
        if args.render:
            guest.enter(f"wxe run {DEST}/blender.exe -b --factory-startup --python-exit-code 17 -P C:/Blender/render.py")
            trace = guest.wait(exit_pattern + rb"|sys_wxe_spawn: FAILED[^\r\n]*\n|\[FATAL\]", 180)
            exited = re.search(exit_pattern, trace)
            check(b"WXE_RENDER_OK" in trace, f"background render failed, see {guest.log}")
            print("PASS default scene CPU render and PNG reload")
            check(b"WXE_PROJECT_OK" in trace, f"project round trip failed, see {guest.log}")
            print("PASS edited project save and reopen")
            check(exited and int(exited[1]) == 0, f"Blender shutdown failed, see {guest.log}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", type=Path, required=True, help="extracted portable folder")
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--render", action="store_true")
    parser.add_argument("--wxe", type=Path)
    parser.add_argument("--kernel", type=Path, help="flat kernel binary")
    parser.add_argument("--qemu", default="qemu-system-x86_64")
    parser.add_argument("--ovmf", default="/usr/share/OVMF/OVMF_CODE_4M.fd")
    run(parser.parse_args())
