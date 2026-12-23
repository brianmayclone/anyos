# Graphics of Android apps

Apps draw with Vulkan or OpenGL ES. OpenGL ES goes through ANGLE to Vulkan.
The Vulkan driver is Lavapipe from Mesa 25.0.7 with LLVM 19.1.7. It computes
every picture on the processor and turns shaders into x86-64 code. It replaced
SwiftShader. `scripts/build_axe_lavapipe.py` builds it from pinned sources,
`bin/axe/runtime/lavapipe.patch` holds the changes:

- Pictures are drawn directly into the buffers the window shows.
- Compressed textures (ETC2, EAC, ASTC with 8 bits per color) are unpacked when an app
  uploads them. Reading them back in packed form is not supported.
- Memory of an app is ordinary memory instead of one shared file, because
  anyOS limits such files to 128 MiB.

| Flicky Bee 1.3, a 3D level, Linux host | Frames per second |
| --- | --- |
| SwiftShader | 2 to 3 |
| Lavapipe | 40 to 52 |

Both ran on the same computer while it had other work. Shattered Pixel Dungeon
reaches about 66 with either driver. Its first start takes two seconds longer
with Lavapipe, which then keeps the shaders.

GravityMark 1.90 opens its menu in anyOS. Its scene of 100,000 asteroids needs
more than 30 seconds for the first picture on the processor.

## Open

1. No graphics processor is used yet. In a virtual machine Venus could do it.
2. The time of a frame was only measured on the Linux host.
