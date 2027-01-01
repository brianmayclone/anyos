# Graphics of Android apps

Apps draw with Vulkan or OpenGL ES. OpenGL ES goes through ANGLE to Vulkan.
There are two Vulkan drivers, and every app takes one when it starts
(`ro.hardware.vulkan` in `runtime/native/properties.cpp`):

- **Venus**, when the kernel offers a graphics card. It hands the work to the shared
  [graphics interface](../graphics-api.md) of anyOS and knows no card itself.
  The kernel can also offer a card through a graphics service that runs a
  Windows Vulkan driver. Both the Android startup check and the Venus driver
  ask for a card only (`CAPS` with `ONLY_A_CARD`).
- **Lavapipe** otherwise. It computes every picture on the processor inside
  the app. The kernel may start the Windows graphics service to identify the
  device. If the driver reports just one device and it is a CPU, Android
  draws locally. This check needs a kernel and service that both understand
  the CPU flag. It leaves drivers with several devices unchanged.

The choice applies to both APIs in the process. A failure during the
initial check selects local Lavapipe. If the card disappears after that
choice, AXE cannot move an existing Vulkan instance to Lavapipe.

They come from Mesa: lavapipe from 25.0.7, and Venus from 25.1.9 because it passes ray
tracing on. `scripts/build_axe_lavapipe.py` builds both.

## Venus: the graphics card

The transport is the one of Linux programs in `scripts/lxe-mesa`. `runtime/venus` adds what
Android needs:

- `vn_android_axe.c` and `window.patch`: an app draws into an image on the card. When it shows
  the picture, the card copies it into memory that the window can read. There is no way
  without this copy yet.
- `vn_pictures.c` and `pictures.patch`: pictures of decoders and cameras, see
  [below](#pictures-of-videos-and-cameras-in-vulkan).
- `vn_unpack.c`, `unpack_etc2.comp` and `unpack.patch`: Android games bring their textures as
  ETC2, EAC or ASTC. Most graphics cards of PCs do not know these formats. So the card unpacks
  them with a compute shader when an app uploads them. Such textures take four to eight
  times as much memory for ETC2 and 4 to 36 times for ASTC. Reading them back in packed form
  is not possible, and copies between packed and ordinary images are left out with a note in
  the log. Queues that can only copy are not offered; whether that costs speed must be
  measured on a real card.
  `tests/axe/unpack_textures.sh` compares every texel with Mesa's own decoders.
  The shaders need Vulkan 1.2, so the driver asks the card for that even if the app wants less.

A virtual card needs a memory window (`hostmem`) of 8 GB for 3DMark. A program may use
three quarters of a window from 4 GB on, half of a smaller one,
and the host's software driver puts all textures there. Linux also shares at most 64 MB per block
with such a card, `tests/graphics/large_buffers.c` helps.

Isolated processes get no graphics card, their filter refuses the calls.

Tested in anyOS only with a virtual card that the processor of the host computes, so there are
no useful speeds yet. No real card has been tried. Flicky Bee (Vulkan) and Shattered Pixel
Dungeon (OpenGL ES) were played. Unciv, Feudal Tactics, RetroArch, Aegis, 2FAS and OsmAnd
show their first pages.

3DMark with the virtual card. The scores only tell how fast the busy host computes the card:

| Test | Score |
|---|---|
| Wild Life | 572 |
| Wild Life Extreme | 224 |
| Sling Shot Extreme, OpenGL | 1169 |
| Sling Shot Extreme, Vulkan | 2005 |
| Sling Shot | 1098 |
| Wild Life stress test, 20 rounds | 977 best, 236 worst |
| Wild Life Unlimited | 637 |
| Wild Life Extreme stress test, 20 rounds | 358 best, 79 worst |
| Wild Life Extreme Unlimited | 295 |
| Sling Shot Extreme Unlimited, OpenGL | 2673 |
| Sling Shot Unlimited | 3358 |
| Solar Bay, with ray tracing | 756 |
| Solar Bay Unlimited | 665 |
| Solar Bay stress test, 20 rounds | 914 best, 149 worst |
| Steel Nomad Light, ARM64 translated | 116 |
| Steel Nomad Light Unlimited, ARM64 translated | 108 |
| Steel Nomad Light stress test, 20 rounds, ARM64 translated | 146 best, 32 worst |

Steel Nomad Light needs `hostmem=16G`: it takes 11 to 12 GB of card memory in up to 644 blocks.
A program may have 12 GB in 1024 blocks. Its x86-64 code ends with an error here too, see below.

Solar Bay follows its rays on the card. That needs a host whose card can do it. The software
driver of the host, lavapipe 25.1.9 and the 26.2.4 of Ubuntu, ends while Solar Bay loads. For
these results 25.1.9 had `tests/graphics/lavapipe-empty-mask.patch`. Opacity Micromap could not
be tried: the host's driver does not have that function.

Sling Shot Unlimited showed that long command buffers got lost: the app went on without drawing.
`scripts/lxe-mesa/commands.patch` fixes this, also for Linux programs.

After Sling Shot Extreme with Vulkan, the next OpenGL test waits forever. 3DMark keeps its own lock
file until it ends. Closing the app and starting it again helps.

## Lavapipe: the processor

It turns shaders into x86-64 code with LLVM 19.1.7 and replaced SwiftShader.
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
`drivers/gpu/service/mesa.patch` is shared with the graphics service, see `docs/graphics-api.md`.
Textures packed as BC7 are read about twelve times faster than before, measured apart from any app.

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
| Wild Life | Vulkan | x86-64 | 307 | 1.84 | anyOS |
| Wild Life Extreme | Vulkan | x86-64 | 96 | 0.58 | anyOS |
| Sling Shot | OpenGL ES 3.0 | x86-64 | 926 | 3.08 and 3.62 | anyOS |
| Solar Bay, with ray tracing | Vulkan | x86-64 | 182 | 0.69 | anyOS |
| Sling Shot Extreme | OpenGL ES 3.1 | x86-64 | 424 | 1.64 and 1.35 | anyOS |
| Sling Shot Extreme | Vulkan | x86-64 | 835 | 3.48 and 2.66 | anyOS |
| Steel Nomad Light | Vulkan | ARM64, translated | 39 | 0.29 | anyOS |

The Unlimited variants draw a fixed number of frames at a fixed size, without waiting for the
screen. They took 15 to 48 minutes each, Steel Nomad Light an hour and 45 minutes. Sling Shot ran while the computer had less other work:

| Unlimited test | Score | Frames per second |
| --- | ---: | ---: |
| Wild Life | 340 | 2.04 |
| Wild Life Extreme | 105 | 0.63 |
| Solar Bay | 176 | 0.67 |
| Sling Shot Extreme, OpenGL ES 3.1 | 414 | 1.77 and 1.21 |
| Sling Shot, OpenGL ES 3.0 | 773 | 4.09 and 1.98 |
| Steel Nomad Light, ARM64 translated | 38 | 0.29 |

The stress tests repeat a test 20 times. Stability is the lowest score divided by the best:

| Stress test | Best | Lowest | Stability |
| --- | ---: | ---: | ---: |
| Wild Life | 358 | 263 | 73.5 % |
| Wild Life Extreme | 121 | 71 | 58.7 % |
| Solar Bay | 214 | 196 | 91.6 % |
| Steel Nomad Light, ARM64 translated | 47 | 39 | 83.0 % |

The computer had other work meanwhile. During the drop in Wild Life Extreme its load rose
sharply, so these values do not show how steady AXE itself is.

3DMark measures Sling Shot with the time of day. A run across midnight gets 0 points, because
the time since the start becomes negative.

Once Sling Shot stayed at "The benchmark is running" after its last part. 3DMark had evaluated the
result twice at the same time and damaged its own file. This happens if its background thread
has read the system information before the main thread asks for it. Closing the app and starting
it again helps.

3DMark sends every result to 3dmark.com and has no setting against it. The files held the
measurements, a random number of the installation, "anyOS" as the device and the model of the
processor. Tests with the data already installed also run without a
network connection, so run them that way.

The x86-64 tests of the first table ran one after the other. The computer always had other
work, so the same test varies: earlier Wild Life had 221 to 298 points, Sling Shot 393 and 628,
Sling Shot Extreme 230 and 445 with OpenGL and 620 with Vulkan. Steel Nomad Light had 33.

Sling Shot Extreme draws the same scenes about twice as fast with Vulkan as with OpenGL, which
AXE translates to Vulkan.

The test of opacity micromaps ran with 0.82 frames per second without them and 1.10 with them
(ARM64, translated). The x86-64 code of this test ends with an error.

Do not start a test while 3DMark downloads another one. It stops the download, takes the part for
the whole and later calls the files damaged.

The number of processors decides. On the Linux host Sling Shot Extreme had 1975 points with
all 16 processors and 402 with four, Steel Nomad Light 91 with all of them.

Steel Nomad Light needs about 9 GB of memory, mostly for textures that the software
driver has to unpack. With 10 GB in the virtual machine it ended for lack of memory, with
16 GB it ran through.

The physics part of Sling Shot, which only measures the processor, ran at 45, 33 and
23 frames per second. The x86-64 code of Steel Nomad Light ends with an error at the end
of loading, on the Linux host as well: it stores an object at an address that its
own instructions do not accept. The ARM64 code of the same package does not have
this problem. `axe window PACKAGE arm64` starts it for tests.

## Open

1. No real graphics card has been tried yet, only a virtual one that the processor of the host computes.
2. The time of a frame was only measured on the Linux host.

## Windows drawn in software

AXE draws the windows of apps in software, and Android then refuses three things that apps
with a modern interface expect from every phone:

- **Recorded layers** (`RenderNode`). Some versions of Compose draw them without asking, for
  example while an entry leaves a list. `Layers.java` gives each window a canvas that has such a
  layer drawn by Android's own renderer and takes over the picture.
- **Shaders of the app** (`RuntimeShader`) are allowed in this canvas. Android's software
  drawing can do them.
- **`PixelCopy`** reads back what a window, a map or a video shows. `copies.cpp` takes the last
  frame of the surface instead of asking the graphics driver.

Android's renderer looks for a screen before it draws for the first time and ends the app if
there is none. `screens.cpp` describes one, so `HardwareRenderer` and `lockHardwareCanvas` work too.
`tests/axe/layers` and `tests/axe/canvas` check all of this.

## Pictures of videos and cameras in Vulkan

Decoders and cameras make pictures with separate brightness and color (YV12 and `Y8Cb8Cr8_420`). Flutter
gives them to Vulkan as images with an external format. `runtime/pictures.patch` tells both drivers how
these buffers are laid out (`native/buffers.cpp`) and which colors they mean, by the same rule as for all
other videos. `lavapipe-video.patch` lets the software driver use their memory directly.

The graphics card does not reach this memory. `venus/vn_pictures.c` therefore gives such an image memory of
its own on the card. The barrier that hands the picture to the card copies it there, and the barrier that gives
it back copies it out again. An app that changes a picture has to wait for the card then. Shared buffers that
are no pictures (`BLOB`) are not offered with a card.

A decoder makes the rows longer than the video is wide, for example 384 instead of 360. `native/decoded.cpp`
gives apps a view of the visible width, or they would show a green stripe at the side.

The test is `tests/axe/pictures`. It passes with software drawing and with a virtual card that the processor
computes, and a Flutter app played videos with both. A real card is not tested.
