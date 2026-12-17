"""Runs inside the Debian Blender process, in a disposable LXE home."""
from pathlib import Path
import sys

import bpy


def render():
    home = Path.home()
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 6
    scene.cycles.use_denoising = False
    scene.render.resolution_x = 480
    scene.render.resolution_y = 320
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.render.filepath = str(home / "render.png")
    bpy.ops.wm.save_as_mainfile(filepath=str(home / "cube.blend"))
    bpy.ops.render.render(write_still=True)
    if not Path(scene.render.filepath).is_file():
        raise RuntimeError("Missing Cycles output")
    print("CYCLES_RENDER_OK", flush=True)


def check_cube(scale):
    cube = bpy.data.objects["Cube"]
    if any(abs(v - scale) > 0.001 for v in cube.scale):
        raise RuntimeError(f"Unexpected cube scale {tuple(cube.scale)}")
    print(f"CUBE_SCALE_OK {scale}", flush=True)


if not bpy.app.background:
    import gpu
    check_cube(1)
    print("BLENDER_GL", gpu.platform.renderer_get(), gpu.platform.version_get(), flush=True)
elif "--" in sys.argv and sys.argv[-1] == "verify":
    check_cube(2)
else:
    render()
