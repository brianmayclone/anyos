# Which renderer did the game use?

This review covers existing x86-64 VM reports as of 28 December 2026.
The [application list](../../docs/app-compatibility.md) records what each
game did. The tables below distinguish an engine's selected device from a
renderer named only in a test report. Missing build numbers remain unknown.

## Runs with a recorded graphics path

| Program | anyOS guest | Evidence and limits |
| --- | --- | --- |
| AirSim Blocks 1.8.1, WXE (#1990) | `7d95e555d8aa`, private WXE builds | [UE4 selected Virtio-GPU Venus (NVIDIA GeForce RTX 5090)](../../docs/wxe/directx.md#airsim-blocks-on-win64-1990) with DXVK 2.7.1. The [same guest offered VirGL](../../docs/app-compatibility.md#test-environments). Steering and throttle worked. |
| AirSim Blocks 1.8.1, LXE | Revision unrecorded | [UE selected Mesa 25.0.7 Venus on the RTX 5090](../../docs/lxe/vulkan.md#airsim-blocks-on-lxe) at 800×600 without sound. In the separate Debian Mesa 22.3.6 run, the kernel advertised Venus but UE selected llvmpipe (LLVM 15.0.6) on the CPU. |
| Forger 1.0, native (#2303) | 0.5.7397, `8843abd6e97d` | [Build c54ed45818](forger.md#guest-checks-on-28-december-2026) reported Venus instance version zero and used VirGL. QEMU reported control error 0x1200 and hung at shutdown. This run leaves Vulkan reflections unverified. Build 5dadba275e passed eight VirGL checks. |
| Forger 1.0, native (#2537) | 0.6.7900, `22acbee0c433` | [Build 83f9fb3da4](forger.md#rain-in-trenches) used VirGL for the open and covered trench test. The [earlier RTX 5090 comparison](../../docs/graphics-api.md#libgl-over-vulkan) used separate Vulkan and VirGL runs on 26 December. |
| Minetest 5.5.1 and SuperTuxKart 1.5, WXE (#1512) | 0.5.7397, `8843abd6e97d` | [AMD VirGL](../../docs/wxe/everyday-apps.md#28-december-2026) for walking in a world and steering across the starting line. No full lap. |
| Warzone 2100 4.3.3-3, LXE (#1991, #1993) | Base `ed7c0327fb4e`, private LXEGUI fix | [Fast Play](../../docs/lxe/everyday-apps.md#warzone-2100-433) worked with software OpenGL and with VirGL after the BC7 upload fix. The separate Vulkan graphics service run used no card. |

## 0 A.D. window edges

The [LXE VirGL comparison for #1327](https://github.com/brianmayclone/anyos/issues/1327#issuecomment-7883471435)
used UEFI base `06f15fd3c489` (repository version 0.4.1473) with private
kernel and compositor builds. This identifies the base of the edge test
only. The separate Acropolis Bay play report does not specify a build.

During camera motion, the test compared the raw display output with the
wallpaper before video encoding. A match required at least 18 exact
wallpaper pixels per 24-pixel row on at least four rows. Seven captures
matched on the left and six on the right, with ten distinct captures
affected out of 400. After `2b0ef7b020` staged the strips in scratch
memory before writing them to the display, neither side matched in
400 captures.

The [host regression](../compositor_pixels.rs) checks the completed
pixels of twelve incremental frames against full repaints in RAM.
It cannot observe intermediate writes during scanout. The report
leaves software rendering under WXE unverified.

## Steam games under WXE

The [game reports](../../docs/app-compatibility.md) name the paths below.
For these Steam runs the exact guest revision and Steam build ID are missing
unless specified. A launch record cannot date a later frame rate measurement.

| Game | Recorded path and remaining question |
| --- | --- |
| Age of Empires II HD (#2392) | VirGL on the host RTX 5090 during a random map at 1920×1080. |
| Back to the Future, episodes 1–5 (#1175, #2358, #2370, #2397) | Each episode's play report names VirGL on the host RTX 5090. |
| Age of Empires III (2007) (#2351) | CPU rendering with VirtIO. The [separate trial](../../docs/wxe/everyday-apps.md#additional-applications-and-games) has VirGL results. |
| Act of Aggression (#2377) and Age of Mythology Extended Edition 2.8 (#2437) | Vulkan on the host RTX 5090. The game reports do not identify the Vulkan driver used for the measured matches. |
| Alex Kidd in Miracle World DX (#2446) | Experimental 64-bit graphics driver and a separate CPU menu test. The report does not identify Venus or VirGL. |
| Arma 2 (#2454) and BattleBit Remastered (#2457) | Startup failed before gameplay. No gameplay renderer established. |

## Other game reports with incomplete versions

The [application list](../../docs/app-compatibility.md) also identifies
VirGL for the Crysis single-player demo (#2222), Battlefield 2 demo
(#2285), 0 A.D. 28 (#1185), Minetest 5.6.1 on LXE and Xonotic 0.8.6
on LXE and WXE (#1986, #1453). The last Battlefield 2 check used
0.5.6505 with a newer kernel and WXE. The report does not tie that
version to both timed runs. The X-Plane 12 demo (#1461) had extra
Vulkan drivers on an RTX 5090 host. The cockpit report does not
identify the selected driver.

## Interpreting the results

- **Host models.** The [VirGL encoder](virgl_commands.rs) uses a mock control
  queue. The [Venus stream test](venus_queue.rs) simulates replies. Neither
  identifies the renderer used by a game.
- **Virtual machines.** Check the engine's selected device or the active
  renderer reported during play. A QEMU option, an installed DLL or an FPS
  figure alone cannot establish that selection. A Venus device backed by
  llvmpipe uses the CPU.
- **Physical cards.** The [shared GPU measurements](virgl.md) cover host
  GPUs. The guest sees VirtIO. These results establish no direct operation
  of an Intel, AMD or NVIDIA card by an anyOS hardware driver.
