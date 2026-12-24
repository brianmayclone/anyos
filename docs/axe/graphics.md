# Graphics of Android apps

Apps draw with Vulkan or OpenGL ES. OpenGL ES goes through ANGLE to Vulkan.
The Vulkan driver is Lavapipe from Mesa 25.0.7 with LLVM 19.1.7. It computes
every picture on the processor and turns shaders into x86-64 code. It replaced
SwiftShader. `scripts/build_axe_lavapipe.py` builds it from pinned sources,
`bin/axe/runtime/lavapipe.patch` holds the changes below. `lavapipe-raster.patch` holds
two later changes of Mesa: lines that come close to the camera no longer fill whole
tiles of the picture. `lavapipe-micromap.patch` adds an extension that Mesa lacks for this
driver, `VK_EXT_opacity_micromap`: maps that tell for the parts of a triangle whether a ray
passes through. `tests/axe/micromap` compares it with the reference code of the extension.
`lavapipe-samplers.patch` shares one table of functions between all textures. Mesa keeps
32 KiB for every combination of texture type and sampler, now only for those in use. Solar Bay
still reaches 256 MB of them in anyOS; the cause is open.
`lavapipe-window.patch` keeps the address of a closed window's images valid, since apps such as
RetroArch still draw into them for a moment.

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

## 3DMark

3DMark 2.5.4969 on the processor alone, without a graphics processor. The virtual
machine had four processors.

| Test | Draws with | Code | Score | Frames per second | Where |
| --- | --- | --- | ---: | ---: | --- |
| Wild Life | Vulkan | x86-64 | 298 | 1.79 | anyOS |
| Wild Life Extreme | Vulkan | x86-64 | 88 | 0.53 | anyOS |
| Sling Shot | OpenGL ES 3.0 | x86-64 | 628 | 1.85 and 2.79 | anyOS |
| Solar Bay, with ray tracing | Vulkan | x86-64 | 177 | 0.67 | anyOS |
| Sling Shot Extreme | OpenGL ES 3.1 | x86-64 | 445 | 1.67 and 1.46 | anyOS |
| Sling Shot Extreme | Vulkan | x86-64 | 620 | not noted | anyOS |
| Steel Nomad Light | Vulkan | ARM64, translated | 33 | 0.25 | anyOS |

The computer had other work during all runs, so the same test varies: Wild Life had 221
points in a later run, Sling Shot 393, Sling Shot Extreme 230 in an earlier one.

The test of opacity micromaps ran with 0.82 frames per second without them and 1.10 with them
(ARM64, translated). The x86-64 code of this test ends with an error.

Do not start a test while 3DMark downloads another one. It stops the download, takes the part for
the whole and later calls the files damaged.

The number of processors decides. On the Linux host Sling Shot Extreme had 1975 points with
all 16 processors and 402 with four, Steel Nomad Light 91 with all of them.

Steel Nomad Light needs about 9 GB of memory, mostly for textures that the software
driver has to unpack. With 10 GB in the virtual machine it ended for lack of memory, with
16 GB it ran through.

The physics part of Sling Shot, which only measures the processor, ran at 38, 31 and
19 frames per second. The x86-64 code of Steel Nomad Light ends with an error at the end
of loading, on the Linux host as well: it stores an object at an address that its
own instructions do not accept. The ARM64 code of the same package does not have
this problem. `axe window PACKAGE arm64` starts it for tests.

## Open

1. No graphics processor is used yet. In a virtual machine Venus could do it.
2. The time of a frame was only measured on the Linux host.
