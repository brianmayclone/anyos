"""Render a keyboard in a fresh Blender session with Cycles on the LXE CPU."""
from pathlib import Path

import bpy
from mathutils import Vector


def material(name, rgb, roughness):
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    shader = mat.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*rgb, 1)
    shader.inputs["Roughness"].default_value = roughness
    mat.diffuse_color = (*rgb, 1)
    return mat


def key(x, y, label):
    accent = label == ".a"
    height = 1.16 if accent else .83
    bpy.ops.mesh.primitive_cube_add(location=(x, y, height / 2))
    cap = bpy.context.object
    cap.dimensions = (1.94, 1.94, height)
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    for v in cap.data.vertices:
        if v.co.z > 0:
            v.co.x *= .90
            v.co.y *= .90
    bevel = cap.modifiers.new("Rounded edges", "BEVEL")
    bevel.width = .145
    bevel.segments = 8
    bevel.harden_normals = True
    cap.data.materials.append(blue if accent else graphite)

    bpy.ops.object.text_add(location=(x, y, height))
    glyph = bpy.context.object.data
    glyph.body = label
    glyph.align_x = glyph.align_y = "CENTER"
    glyph.size = 1.26 if accent else .45
    glyph.offset = .022 if accent else .004
    glyph.extrude = .009
    glyph.bevel_depth = .005
    glyph.materials.append(white if accent else silver)


def aim(obj):
    obj.rotation_euler = (Vector((0, 0, .78)) - obj.location).to_track_quat("-Z", "Y").to_euler()


def softbox(position, color, size, power):
    bpy.ops.object.light_add(type="AREA", location=position)
    light = bpy.context.object
    light.data.color = color
    light.data.size = size
    light.data.energy = power
    aim(light)


if not bpy.app.background:
    raise RuntimeError("Run in a new background session with --factory-startup")

bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.delete()
blue = material("Cobalt", (.022, .145, .80), .27)
graphite = material("Graphite", (.035, .043, .070), .36)
white = material("Porcelain", (.99, .99, 1), .25)
silver = material("Silver", (.45, .52, .66), .42)
bpy.ops.mesh.primitive_plane_add(size=32)
bpy.context.object.data.materials.append(graphite)
for row, labels in enumerate(["QWERT", ["A", "S", ".a", "D", "F"], "ZXCVB"]):
    for column, label in enumerate(labels):
        key((column - 2) * 2, (1 - row) * 2, label)

softbox((-4, -4, 8), (.78, .87, 1), 5, 720)
softbox((1, 4, 3.8), (.44, .54, 1), 3, 380)
softbox((5, -1, 2.5), (1, .50, .26), 3, 270)
bpy.ops.object.camera_add(location=(3, -7, 9.5))
camera = bpy.context.object
camera.data.lens = 72
camera.data.dof.use_dof = True
camera.data.dof.focus_distance = (camera.location - Vector((0, 0, 1.16))).length
camera.data.dof.aperture_fstop = .26
aim(camera)
scene = bpy.context.scene
scene.camera = camera
scene.render.engine = "CYCLES"
scene.cycles.device = "CPU"
scene.cycles.samples = 256
scene.cycles.use_denoising = False
scene.cycles.max_bounces = 4
scene.render.resolution_x = 800
scene.render.resolution_y = 600
scene.render.resolution_percentage = 100
scene.render.filepath = str(Path.home() / "keycaps.png")
bpy.ops.render.render(write_still=True)
