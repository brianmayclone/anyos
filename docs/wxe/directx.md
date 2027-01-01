# DirectX on anyOS

WXE implements Windows APIs in guest PE DLLs. The [Win64 export list](../../libs/libwxecore/routes)
and [i386 build](../../libs/libwxecore/win32/build.rs) are separate. A 32-bit process
cannot use a Win64 COM vtable. Here “missing” refers to the listed interface,
including its connection to WXE. A native building block can exist independently.

| Windows API | PE32 | PE32+ | Native anyOS path | Remaining work | Probe |
|---|---|---|---|---|---|
| DirectDraw | Missing | Missing | GDI bitmap storage and window DC | Surface ownership, lock, palette, blit and flip semantics in WXE | Need palette and color-key pixels |
| D3D9 / 9Ex | Software device, diffuse triangles, depth and stencil, 2D texture storage without sampling | D3D9 windowed fixed-function subset | System32 WGL provider through GDI, optional VirGL | 9Ex, shaders, device loss, multiple devices and texture stages | windows_d3d9.c, windows_d3d9_32.c, windows_d3d9_texture32.c |
| D3D10 / 10.1 | Missing | D3D10CreateDevice1 subset, 9_1 profile | Shared D3D11 storage, recursive device lock | Base D3D10 entry point, general draw pipeline and higher levels | windows_d3d10.h |
| D3D11 | Levels up to 11_1 with shaders, on DXVK and the [Vulkan interface of anyOS](#direct3d-11-for-pe32-1) | Levels 9_1 to 11_1 with shaders, on DXVK and lavapipe. Without the provider a small device for textures, clear, update, copy and staging map | [Direct3D 11 provider](#direct3d-11-for-pe32) on the processor | Video devices, shared handles, a Vulkan driver for the real GPU | windows_d3d11.h, windows_d3d11_draw.c, windows_d3d11_shaders.c |
| D3D12 | Missing | Devices, queues, shaders and windowed swap chains with vkd3d-proton | [Direct3D 12 provider](#direct3d-12-for-pe32) with Venus or lavapipe | PE32, reliable DXGI adapter matching | windows_d3d12.c, windows_d3d12_window.c |
| DXGI | That of DXVK | Factory 1 to 5, adapters, surfaces, windowed blit and flip swap chains, waitable objects for the frame latency, chains for composition | CPU copy to GDI and WXE window presentation | Output enumeration, refresh timing, tearing and display synchronization | windows_dxgi_surface.h, windows_swap.h, windows_dcomp.c |
| DirectComposition | Missing | Devices of both generations, visuals, clips, transforms, surfaces and swap chains as content | Composed on the processor, drawn by the window host with per-pixel opacity | Animations, effects, 3D transforms, surfaces from handles or windows | windows_dcomp.c, windows_dcomp2.c, windows_backdrop.c |
| Direct2D | Missing | Partial DC, window, WIC and BGRA DXGI targets | Guest rasterizer and native surface presentation | RGBA surface targets, gradient and image brushes, command lists, cubic scaling and further effects. Present: bitmap brushes, layers, stroke styles, blend modes, blur, shadow, atlas, scale and 2D transforms, and application effects that pass or blend their inputs; effects with their own shaders are missing | windows_d2d.h, windows_d2d_paint.c |
| Shader compilation and execution | Missing | DXBC through DXVK (SPIR-V) and LLVM | lavapipe | HLSL through D3DCompiler_47, see [below](#shader-compiler). No Direct3D 9 effects | windows_d3d11_draw.c, windows_d3dcompiler.c |
| DirectInput and XInput | DirectInput 8 keyboard and mouse, disconnected XInput slots | Disconnected XInput slots | Window keyboard and pointer events, Raw Input subset on both architectures | Need controller discovery, per-device axes, buttons, hotplug and vibration transport | windows_dinput32.c, windows_dinput32.py, windows_xinput.c |
| DirectSound and XAudio2 | DirectSound 8 playback | Missing | Kernel mixer queue, also used by Win64 WinMM waveOut | Win64 DirectSound, capture, effects and XAudio2 voices | windows_dsound32.c |
| WASAPI | Missing | Playback in shared mode with events, clock and volume, stereo or mono, PCM16 or float | waveOut and the kernel mixer queue. Also [recording](../capture.md) from the microphone and of the sound of the system | Exclusive mode and more than two channels | windows_wasapi.c, windows_wasapi_capture.c |

## XInput without a controller

WXE provides Win64 libraries for XInput 1.1, 1.2, 1.3, 1.4 and 9.1.0.
Setup leaves installed DirectX replacements in place. It also preserves
unrecognized short files, which can still prevent a program from loading
that DLL. Setup repairs a truncated WXE copy when the header still
identifies the Win64 DLL and its `.wxexi` code section. The state, vibration
and capability calls use the same slot check as PE32. Slots 0 through 3
return `ERROR_DEVICE_NOT_CONNECTED` (1167). Index 4 returns
`ERROR_BAD_ARGUMENTS` (160). Enabling input cannot connect a controller.

Win64 1.3 and 1.4 also report an empty keystroke queue for any user
(0xff). For audio, 1.4 exposes `XInputGetAudioDeviceIds` at ordinal 10.
Earlier versions and 9.1.0 expose `XInputGetDSoundAudioDeviceGuids`.
See [Microsoft's version comparison](https://learn.microsoft.com/en-us/windows/win32/xinput/xinput-versions).
Controller discovery, real input and vibration remain unimplemented.

Run `bash tests/compat/build-pe-xinput.sh build/xinput.exe` and copy the
three outputs to the guest drive C. After `wxe setup`, use `wxe run` with
each executable. The PE32 control `xinput32.exe` and Win64 `xinput.exe`
load all five libraries by name. Win64 also compares names and ordinals
for 1.3 and 1.4. The Win64 control `static.exe` additionally imports
`XInputGetState` from 1.3 at startup. Expect `XINPUT OK` and exit 0 each time.

## Direct3D 9 fixed-function rendering

The [Win64 runtime](../../libs/libwxecore/d3d9.c) uses a single WGL device
on its owning thread. It accepts XYZ vertices with diffuse color and an
optional UV pair, 16-bit indices, and A8R8G8B8 mipmaps. It draws line lists
and triangle lists, applies view and projection matrices, and supports depth,
alpha, blend, culling, scissor and fog controls. It can read back a complete
backbuffer before presentation. The texture memory query estimates available
shared memory from the guest. It cannot measure dedicated host video memory.

Build the [optional WGL provider](ui.md#native-virgl) and install its DLLs
in the private guest's `C:\Windows\System32`. The loader requests that
specific provider location. No provider DLL is bundled with WXE.
Build the PE probe with the following command.

```sh
bash tests/compat/build-pe-wgl.sh build/d3d9.exe windows_d3d9.c
```

Install the probe at `/System/bin/d3d9.exe`. Run `wxe setup` followed by
`wxe run /system/bin/d3d9.exe`. Expect exit 0. The probe checks synchronous
initial sizing, buffer boundaries, the interior and exterior pixels of a
textured triangle before swap, presentation and resource cleanup. Only
report acceleration after checking the actual renderer string and the
native VirGL context on the test machine.

## Direct3D 9 for 64-bit programs on a graphics card

With a graphics card that has Vulkan, `Direct3DCreate9` loads DXVK from
`C:\Windows\System32\wxe-d3d9.dll`. It uses the same driver for the card as
Direct3D 11. `scripts/wxe-mesa/stage-d3d9-64.sh` builds it. Without a card,
or with `WXE_D3D9_PROVIDER=builtin`, programs get the device described above,
which has no shaders. WPF always gets that one and draws its windows itself.
`Direct3DCreate9Ex` is not offered to 64-bit programs yet.

The 64-bit D3DX libraries of Microsoft also import `__pioinfo`, `new` and
`delete` from `msvcrt.dll`. `tests/compat/build-pe-msvcrt-d3dx.sh` checks them.

Build the probe with `bash tests/compat/build-pe-d3d9_shaders64.sh shaders.exe`.
It asks for the abilities of the card, draws with shaders of version 3 and
reads the picture back. Expect exit 0 with a card.

## Direct3D 9 for PE32 on VirGL

The built-in PE32 device has no shaders. The x86-64 image also carries a
provider that runs Gallium Nine from Mesa on the isolated VirGL context of
the process. `Direct3DCreate9` and `Direct3DCreate9Ex` load it on first use
when the machine has a virtio GPU with VirGL. Nothing needs to be copied or
selected. Without VirGL, programs get the built-in device, and
`Direct3DCreate9Ex` reports `D3DERR_NOTAVAILABLE`.

Queries return the results of the host: occlusion, events and timestamps. The
guest answers whether timestamps are continuous, because the host has no such
query. The transport accepts all uncompressed formats and BC1 to BC7.

`IDirect3DSurface9::GetDC` lets GDI draw in the memory of a surface, through
`D3DKMTCreateDCFromMemory` as in Windows. Like there, GDI writes 0 into the
alpha channel. Formats with 16 or 24 bits per pixel take a copy instead.

Games often need `d3dx9_NN.dll` from the DirectX runtime of June 2010. It is
not part of anyOS. The setup program of the game or Microsoft's own package
installs it.

The variable `WXE_D3D9_PROVIDER` changes the choice for one launch:

| Value | Direct3D 9 comes from |
|---|---|
| not set | the provider in the image, or the built-in device without VirGL |
| `builtin` | the built-in device |
| `application` | a `d3d9.dll` next to the program |

With `WXE_D3D9_STATS=1` the provider writes a line every two seconds: the frame
rate and where the time of a frame goes. `output` hands the picture over,
`full` waits until the renderer takes more commands, `reply` waits for its
answers and `refresh` for the screen. The rest is the program and the
translation of its calls. `output` can contain `full` and `reply`.

The provider draws on the calling thread, and a second thread reads finished
frames back and hands them to the window. Vertex shaders before version 3
that do not write a color get the Direct3D 9 defaults, white for diffuse and
zero for specular. Multiplication by zero follows the Direct3D 9 rule as
well.

A program may draw while a vertex stream it names has no buffer. Such a stream
reads as zero. `tests/compat/build-pe-d3d9_streams32.sh` builds the probe for it.

### Building the provider

The image build compiles it from the pinned Mesa source and the patches in
`scripts/wxe-mesa`. On Debian and Ubuntu this needs additional packages:

```sh
sudo apt install gcc-mingw-w64-i686-posix g++-mingw-w64-i686-posix \
    meson bison flex python3-mako python3-yaml python3-packaging
```

The result is kept in `~/.cache/anyos/wxe-d3d9` and reused until a source,
patch or build flag changes. If neither the tools nor a finished build are
present, CMake prints a warning and the image is built without the provider.
Set `-DANYOS_WXE_D3D9=OFF` to leave it out deliberately. In the image it is
stored as `/System/share/wxe/d3d9.dll`. WXE copies it to
`C:\Windows\SysWOW64\wxe-d3d9.dll` during setup and after an update.

## Direct3D 12 for PE32+

`d3d12.dll` and `d3d12core.dll` are vkd3d-proton, which translates Direct3D 12 to
Vulkan. They use the Vulkan library of the Direct3D 11 provider and need it in the
image. A program that brings its own `d3d12.dll` gets its own.

DXGI makes the swap chain on the command queue of the program. The program draws
into buffers of Direct3D 12. For each frame WXE copies the buffer on the same queue,
waits for the copy and shows it in the window (`d3d11/queue_buffers.c`). Only the
flip models and formats with four bytes per pixel are supported. There is no
waitable object and no exclusive full screen.
`bash tests/compat/build-pe-d3d12-window.sh OUT.exe` builds the probe for that.

The first device selects a Vulkan driver for the process. WXE tries
`wxe-vulkan-card.dll` (Venus) first. If the requested device fails, it
checks whether that driver can create a device at feature level 11_0.
A working driver stays selected even if the program asked for a higher
level. When the card driver is unavailable or cannot create either device,
WXE tries `wxe-vulkan.dll` (lavapipe). Each validated library stays loaded
once, so retries can reuse it.

The [VM comparison](../../tests/graphics/wxe-d3d12.md) covers a default
device and window presentation. When vkd3d-proton cannot match the DXGI
adapter by LUID or PCI IDs, it uses the first Vulkan device. Selecting a
particular physical card remains unverified (#2339, #2446).

The build needs the tools of the Direct3D 11 provider and `mingw-w64-tools` for the
interface compiler `widl`. Results are kept in `~/.cache/anyos/wxe-d3d12`. Without
the tools CMake prints a warning and builds the image without the provider. Set
`-DANYOS_WXE_D3D12=OFF` to leave it out deliberately.

## Shader compiler

`D3DCompiler_47.dll` translates HLSL to the byte code of Direct3D, for programs that
compile their shaders on the computer of the user, such as OBS Studio. It is the
compiler of [vkd3d 2.2](https://dl.winehq.org/vkd3d/source/) (LGPL 2.1), a file of its
own in both widths. `D3DCompile`, `D3DPreprocess`, `D3DDisassemble`, `D3DReflect` and
the functions for blobs work. A program that brings its own `D3DCompiler_47.dll`
gets its own.

`scripts/wxe-mesa/build-d3dcompiler.sh` names the version and the checksums of the
sources. The build needs `gcc-mingw-w64-x86-64-posix`, `gcc-mingw-w64-i686-posix`,
`bison` and `flex`, and keeps its result in `~/.cache/anyos/wxe-d3dcompiler`. Set
`-DANYOS_WXE_D3DCOMPILER=OFF` to leave it out deliberately.
`bash tests/graphics/build-d3dcompiler.sh` builds the probes. `tests/compat/build-pe-own-library.sh`
builds one that brings its own copy.

## Vulkan

Programs that use Vulkan themselves load `vulkan-1.dll`. On Windows it comes with the
graphics driver. Here it is the loader of Khronos, for programs with 64 and with 32 bits.
It reads its drivers from `HKLM\SOFTWARE\Khronos\Vulkan\Drivers`, where
`libs/libwxecore/src/vulkan_registry.rs` enters those of Direct3D 11 below. A `vulkan-1.dll`
in the folder of a program or placed in System32 by someone else comes first. The loaders
for 64 and for 32 bits are installed on their own, so another one replaces only its kind.

`scripts/wxe-mesa/build-vulkan-loader.sh` names the version and the checksums of the
sources. The build needs both MinGW compilers and CMake, and keeps its result in
`~/.cache/anyos/wxe-vulkan-loader`. Set `-DANYOS_WXE_VULKAN_LOADER=OFF` to leave it out.
The 32-bit loader cannot forward functions of extensions that are newer than itself.
Test: `tests/compat/windows_vulkan_loader.c`.

For a single-device control, build [windows_msaa.c](../../tests/graphics/windows_msaa.c)
with the Vulkan headers and MinGW for each width. Run each with
`loader formats` in a fresh process. This tests the public loader without
a local DLL. It rejects a nonexistent layer, checks direct and dynamic
device queries against each other and probes three color and two depth formats.
The QEMU VGA guest based on 0.6.9171 with the development Khronos loader
reported 15 instance extensions, zero layers and sample mask 5 for each
format. PE32 used Venus through the graphics service and PE32+ used
llvmpipe. Both surface probes also passed. Steam and physical GPUs were
outside this test.

### The driver of a card maker

Status: with NVIDIA's unmodified driver 621.47, Windows programs draw with Vulkan, OpenGL,
Direct3D 11 and Direct3D 12 on a physical GeForce RTX 5090. Direct3D 12 has no ray tracing there,
because the driver makes no device with it ([details](../graphics-api.md), #3105).

The official Windows driver of a card brings its own Vulkan driver, which runs in the program.
It reaches its half in the kernel through the `D3DKMT` functions of `gdi32.dll`. Direct3D
is meant to use the same Vulkan driver, through the translations described below.

| Part | Where |
|---|---|
| Functions of gdi32, both widths | `libs/libwxecore/win32/display_driver.c` |
| Service 0x0343, memory of the program | `kernel/src/syscall/windows/display_driver.rs` |
| Registry values of a card, for the Vulkan loader | `libs/libwxecore/win32/display_registry.c` |
| Structures and checks, knows no card | `drivers/nt/wddm/user.rs` |
| Handles of each program, answers from the bus | `drivers/nt/wddm/client.rs` |
| Way to the running card | `drivers/nt/wddm/programs.rs` |

A driver only ever sees copies of what the program passes. Private data may have 1 MiB. The
table has the 105 functions with a structure of their own that the Vulkan drivers of NVIDIA
621.47 and Intel 31.0.101.2146 name. Seven are connected: open by LUID, close, three lists,
query and escape. The others refuse, with or without a driver. Escape is off, it only checks
the handle. A query is answered for the place on the bus, the kind of card, the number of cards
and their PCI numbers. The kind for private data goes to the driver. The program needs the
capability `display`. Without a driver the lists are empty and nothing else works. The Vulkan loader asks these functions first (`D3DKMTEnumAdapters2`,
then `D3DKMTQueryAdapterInfo` for the registry value `VulkanDriverName` of each card). If the list is
empty it asks `cfgmgr32.dll`, then the registry key named above. For the value, the library looks
below `Enum\PCI` for the device whose `LocationInformation` is `PCI bus B, device D, function F`,
and follows its `Driver` to the key of the class.

```sh
rustc --edition 2021 --test tests/drivers/nt/wddm_user.rs -o build/wddm_user && build/wddm_user
tests/drivers/nt/wddm_sizes.sh LIBDXG       # sizes against Microsoft's headers
python3 tests/compat/windows_display_driver.py --disk build/anyos-uefi.img --output build/run
# the same with --driver viogpudo.sys: a second, virtual card with its Windows driver
```

### Which card draws for a program

`tests/graphics/card_proof` has one program each for Direct3D 11, Direct3D 12 and Vulkan.
They draw the same 3D scene in a window and compare every pixel with rays that are
calculated on the processor, then let the card calculate a chain of whole numbers.
Each names its card and its speed. `PASS` only says that everything was right. Whether a
real card did it is in the line `card`. The folder also has a scene for
[Godot 4](https://godotengine.org), as a program that others have written.

```sh
tests/graphics/card_proof/build.sh VULKAN_HEADERS build/proof
# on a card, or on the model of one, see tests/drivers/nt/card.py
python3 tests/drivers/nt/card.py ... --vulkan probe64.exe --service graphics-service.exe \
    --file build/proof/proof-d3d11.exe=/System/bin/proof-d3d11.exe --run "wxe run /system/bin/proof-d3d11.exe 5 2"
```

A third number lets the scene turn for that many seconds after the test, to be watched on
a screen. Godot fills the whole screen for it (`-- SECONDS HOLD DRIVER SHOW`).

With `--expect VENDOR:DEVICE` the test fails if another card has drawn. Direct3D 12 chooses
its card on its own, so that program reads the notes of vkd3d about it. That case, a card
that DXGI names and vkd3d does not find, has not occurred in a test yet. Godot begins to count
after three pictures, so its speed is without the translation of the shaders.

If vkd3d gets no device from a card, `device-parts.exe [SECONDS]` of the same folder names what the
driver refuses. It steps in between vkd3d and the driver, repeats the real request with parts of it
left out and then asks for a device without the extensions that it found. The search is tested with
`test_device_search.c` on the host.

On 2027-01-01 the three programs and Godot 4.8 with Vulkan and Direct3D 12 passed on the
model of a card, with lavapipe as its Vulkan driver. That was the processor, not a card.

## Direct3D 11 for PE32+

`D3D11CreateDevice` loads a provider on first use: DXVK translates Direct3D 11
to Vulkan. Nothing needs to be copied or selected. There are two Vulkan drivers:

- `wxe-vulkan-card.dll` hands the work to the graphics card, through the
  [interface of anyOS](../graphics-api.md). Without a card it offers no functions.
- `wxe-vulkan.dll` is lavapipe from Mesa and computes on the processor, inside the
  program. The graphics service could do that too, but this way was faster: four runs
  each in turns in one VM, 170 to 228 pictures per second against 79 to 158.

If the card cannot do what Direct3D 11 needs, the program goes on with the processor. This
happens when it creates its device, see `libs/libwxecore/d3d11/card.c`. The first DXGI
factory asks the driver for its cards, so that programs see their names and memory. The
[Direct3D 12 provider](#direct3d-12-for-pe32) makes its own driver choice.

DXGI, Direct2D and
DirectComposition stay with WXE and work on the textures of the provider, so
windows, swap chains and composition behave the same with either device.
`tests/graphics/windows_d3d11_card.c` lists the adapters, draws on each of them and tests a
card that cannot be used.
It also checks the driver version. `CheckInterfaceSupport` reports the highest one for a
card, because its Vulkan driver has no version in the numbers of Windows. Chromium refuses
a card of a known maker with an old driver.
`tests/graphics/windows_card_query.c` checks that asking only for a card does not start the graphics service.

Without the provider, and for programs that ask for level 9_1 before all other
levels, WXE uses its small built-in device. It has textures, copies and clears but
draws nothing. `WXE_D3D11_PROVIDER=builtin` selects it for one launch.
The provider writes a log only when `DXVK_LOG_PATH` names a folder for it.

lavapipe keeps compiled shaders on the disk, below
`%LOCALAPPDATA%\Mesa\Shaders\ACCOUNT`. The second start of a program takes them
from there. That covers Direct3D 11 and 12. Entries are machine code, so each one is
sealed for the account that wrote it with `CryptProtectData`. Changed entries and
those of other accounts are compiled again. A new build of the driver does not use
old entries. The folder holds at most 256 MB, the oldest entries go first. Mesa has
no such cache for Windows; ours is `scripts/wxe-mesa/disk_cache_windows.c`.
`MESA_SHADER_CACHE_DISABLE=true` turns it off. Test:
`tests/graphics/windows_shader_cache.c`.

The provider needs the x86-64 MinGW compiler and the shader compiler of the
Vulkan tools in addition to the packages for Direct3D 9:

```sh
sudo apt install gcc-mingw-w64-x86-64-posix g++-mingw-w64-x86-64-posix \
    glslang-tools
```

The first build also compiles LLVM. Both results are kept in
`~/.cache/anyos/wxe-d3d11`, LLVM separately, because it only changes with its
version. Without the tools CMake prints a warning and the image is built
without the provider. Set `-DANYOS_WXE_D3D11=OFF` to leave it out
deliberately. The image stores `d3d11.dll`, `vulkan.dll` and `vulkan_card.dll` in
`/System/share/wxe`. WXE shows them in `C:\Windows\System32` as
`wxe-d3d11.dll`, `wxe-vulkan.dll` and `wxe-vulkan-card.dll` during setup and after an update.

## Direct3D 11 for PE32

32-bit programs get Direct3D 11 and DXGI from DXVK as well. Vulkan comes from the
[interface of anyOS](../graphics-api.md): the program's library writes its commands
into shared memory, and the virtual card with Vulkan carries them out. Without
such a card the graphics service computes on the processor. That is slower,
but no program has to choose. It takes memory below 4 GiB for everything
that the processor can see.

The image stores `d3d11_32.dll`, `dxgi_32.dll` and `vulkan_32.dll` in
`/System/share/wxe`, and drive C shows them in `SysWOW64` with names that start with
`wxe-`. `scripts/wxe-mesa/build-d3d11-32.sh` builds them, with the same versions of the
sources as for 64-bit programs. LLVM is not needed. Finished builds are kept in
`~/.cache/anyos/wxe-d3d11-32`. `-DANYOS_WXE_D3D11=OFF` leaves out both kinds.

`tests/graphics/windows_d3d11_shaders.c` checks compute shaders, depth, four samples per
pixel and memory that is released while commands still use it. The line to build it is
at its top.
The [PE32 allocation probe](../../tests/graphics/windows_d3d11_limits.c) checks recovery
on the same device after a failed allocation or map (#2373). Build it with MinGW.

```sh
i686-w64-mingw32-gcc-posix -Os -static -s -Wall -Wextra -Werror -o limit32.exe tests/graphics/windows_d3d11_limits.c -ld3d11
```

Place the program in `C:\t` and run `wxe setup`. In the same guest, run
`wxe run c:/t/limit32.exe quit` followed by `wxe run c:/t/limit32.exe full`.
The first process submits 60 copies from six 64 MiB buffers to another
64 MiB buffer, flushes and terminates without an explicit release or fence.
The second process allocates and maps 64 MiB buffers until `E_OUTOFMEMORY`.
After releasing them it uploads a fresh 1 MiB pattern, copies it to a staging
buffer and checks every word. It repeats this three times on the same device,
changing the pattern each time. Check the debug output for three recovery
lines and `D3D11LIMIT PASS`, and both process exits for zero.

On 29 December 2026 both software Venus and VGA guests on base
`22acbee0c433` (0.6.7900) passed that sequence. Each round reached
1,664 MiB before error `8007000e` and verified 1,048,576 bytes afterwards.
Both overlays matched the [published WXE files](../../tests/graphics/wxe-venus-wakeup.md)
from `3c4ba1bc25` and the executable SHA-256
`858837cf0cac23b51e9b7034d6bcbcf6e24e17bf8364f097944e06d0aaa04223`.
Both loaded the SysWOW64 D3D11 and Vulkan providers. Earlier attempts
stopped at an interrupted console message before starting the second process.
Desktop stalls were logged in both final guests. This checks data integrity,
not responsiveness, completion of the first process's copies or full reclamation
of host memory.

DXVK itself ends the program when `Map` finds no more memory. `dxvk-memory.patch` changes
this for 32-bit programs, because their addresses run out first: creating a buffer or a
texture and `Map` return `E_OUTOFMEMORY`, and nothing stays allocated. Other calls that
need memory, such as `UpdateSubresource`, cannot return an error and still end the program.

### Windows without a picture of their own

A child with `WS_EX_NOREDIRECTIONBITMAP` never shows GDI output, only its
composition content. The window host keeps the opacity of every pixel, so
transparent areas show the windows below and the composition tree of the main
window. A window that lends a child to another process is never on screen
itself. What the child leaves open shows the containing window.

### Tests

```sh
bash tests/graphics/build-d3d11-draw.sh draw.exe    # needs vkd3d-compiler
bash tests/compat/build-pe-dcomp.sh dcomp64.exe
bash tests/compat/build-pe-dcomp.sh dcomp2.exe 2
bash tests/compat/build-pe-dcomp.sh backdrop.exe backdrop
```

Each returns 0. `draw.exe` compares shaded triangles pixel by pixel and
requires the provider, the others run on both devices. `backdrop.exe` also
leaves a picture for four seconds that has to be compared: green everywhere,
red and an even mix of both in the lower half of the inner area.

## PE32 system graphics and WMVCore

On 29 December 2026 two separate processes ran after `wxe setup` in an
offline VGA guest on clean anyOS 0.6.8375 (`6fe6ecbe7f40`). Only the two
executables were added to `/System/bin`. No local graphics DLLs were supplied.

* [The system Direct3D 11 test](../../tests/graphics/windows_d3d11_system.c)
  loaded `wxe-dxgi.dll`, `wxe-vulkan.dll` and `wxe-d3d11.dll`. It obtained
  feature level 11.0, checked all 65,536 pixels of a cleared texture and
  completed 300 Present calls at 1016×737 (exit 0).
* [The media library check](../../tests/compat/windows_wmvcore.c) resolved
  `CreateDXGIFactory1` from `dxgi.dll` (exit 1 if this control fails).
  `LoadLibraryW(L"WMVCore.dll")` then returned NULL with error 126.
  The loader reported the failure under `C:\Windows\SysWOW64`. The process
  returned 2, so the combined check failed. Exit 0 requires both loads.

These checks cover library availability for #2377. They leave the game's
movie playback, menu animation and frame rate untested.

## Fullscreen mode changes

Build the [swap-chain probe](../../tests/compat/windows_swapchain_fullscreen.c)
with `bash tests/compat/build-pe-swapchain-fullscreen.sh full32.exe full64.exe`.
It requests `DXGI_SWAP_CHAIN_FLAG_ALLOW_MODE_SWITCH` at creation and keeps
that flag when resizing the buffers from the window procedure. Without
the flag, [DXVK 2.7.1](https://github.com/doitsujin/dxvk/blob/v2.7.1/src/dxgi/dxgi_swapchain.cpp#L744-L755)
clears the requested dimensions before choosing the closest display mode.

On 28 December 2026 the [PE32 test](https://github.com/brianmayclone/anyos/issues/2437)
ran in an anyOS 0.6.7941 VM (`f70c638795eb`) with Venus configured on an
RTX 5090. The original probe exited at line 78 at both 1024×768 and
1920×1080. At 1920×1080, a diagnostic build without the flag requested
800×600 and read back 1920×1080. This happened before and after the
two corrected runs, so the combined test command reported failure.

The corrected PE32 probe and its diagnostic build both exited with 0.
The latter read back 800×600 when starting windowed and when starting
fullscreen. Both runs checked that leaving fullscreen restored the
original display mode and window rectangle. The probe did not identify
the renderer or run a game.

In a separate offline 4 GiB VM on the same image, the corrected PE32+
probe started at 1024×768. Both start modes reached 800×600 in fullscreen,
restored the original desktop mode and window rectangle, then resized
the window client area to 640×480. All five reported buffer sizes matched
the client area. The probe exited with 0. This run used no dedicated GPU.

## Input device identity

On Win64, [HidD_GetHidGuid](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/hidsdi/nf-hidsdi-hidd_gethidguid)
returns the [HID interface class](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/guid-devinterface-hid).
This value is independent of which devices are attached. The Win64 probe
checks all 16 bytes and a guard word in `windows_process.h`. DirectInput
would still need native per-device enumeration and report descriptors.
Window key events alone cannot identify multiple keyboards or gamepads.

## How to interpret acceleration

[GpuDrv](../../libs/libgpu/src/lib.rs) has array and indexed drawing, shader
and sampler hooks. [WXE GPU_FILL](../../kernel/src/syscall/windows/ui.rs)
uses a narrower packed-u32 grid operation. It does not expose a persistent
D3D texture handle, cross-process synchronization or draw command interface.
A useful next native API is an owned render surface with explicit upload,
readback, completion and compositor handoff. A WXE draw implementation also
needs state validation and shader translation even if those hooks exist.

The hardware selector requires a successful native grid submission and
checked readback. WARP selects the anyOS CPU loop. Both paths pack clears
in the declared texture order. Formats 29, 91 and 93 encode linear RGB to
[sRGB](https://learn.microsoft.com/en-us/windows/win32/direct3d11/d3d10-graphics-programming-guide-output-merger-stage)
before the fill. Alpha remains linear and BGRX clears set X to 255.
Map, UpdateSubresource and copies preserve the raw bytes, including copies
between UNORM and sRGB within one channel family. Copies across distinct
families are rejected. Present converts RGBA to opaque
BGRA in the window DC and scales on the CPU. Sync intervals up to 4 space
the frames by the time of a 60 Hz screen. The device profile is incomplete even at 9_1.

## Regression checks

Use a private overlay on the [shared guest](../compat-vms.md) with a matched
WXE, wxeui, kernel and the two probes built by tests/compat/build-pe.sh and
build-pe32.sh as /System/bin/hello.exe and /System/bin/i386.exe. Also stage
child64.exe from the first build alongside hello.exe.

1. With standard VGA, run `wxe setup` and `gpuinfo`. Confirm grid-u32 is false.
   Run `wxe run /system/bin/hello.exe`. Expect D3D_CPU_OK, no D3D_GPU_OK and
   exit 37 for the entire runtime suite.
2. Run `wxe run /system/bin/hello.exe swap`. Expect exit 38. The probe reads
   red BGRA, blue RGBA and sRGB midtones via GDI, checks the frame count and verifies
   that a zero format on resize preserves the previous format.
3. In a separate VirGL guest, run `gpuinfo --grid`. Require the guard check,
   both D3D markers, a kernel GPU_FILL readback and exit 38 for
   `wxe run /system/bin/hello.exe swapgpu`. A VirGL result covers that guest
   driver only. Physical boot needs separate testing.

The Steam installer exercises PE32 startup and window creation. Reaching an
installer dialog alone gives no evidence of D3D draws, shader execution or a
usable client login window.

## DirectShow audio (PE32)

`CLSID_FilterGraph` plays MPEG audio and PCM WAV files through DirectSound.
`RenderFile`, `IMediaControl`, `IMediaEventEx`, `IMediaSeeking`,
`IMediaPosition` and `IBasicAudio` are available. A graph holds one file.
There are no video renderers, filters of other makers or type information. The
decoder is [minimp3](../../third_party/minimp3), built into the PE32 runtime,
because a 32-bit process cannot load the [native codecs](../video-codecs.md).
`tests/compat/build-pe-quartz32.sh` builds the probe.

A program can also join the filters itself: File Source (Async.), MPEG-1 Stream
Splitter, Wave Parser, DMO Wrapper Filter and the DirectSound output. The
wrapper offers one media object, the MP3 decoder of Windows Media
(`CLSID_CMP3DecMediaObject`). The filters have pins, media types and
enumerators, but no samples pass through them: once the way from a file to the
sound output is complete, the graph plays that file. Age of Empires III needs
this and ends with an access violation when the wrapper is missing, but only on
a computer with a sound card. `tests/compat/build-pe-sound-filters32.sh` builds
the probe.

## DirectSound (PE32)

`dsound.dll` offers `IDirectSound8` playback for PE32. One worker thread per
process mixes all playing buffers with 32-bit float samples and linear
resampling into the native 48 kHz stereo queue. The reported play cursor is
the mixing position, about 40 ms ahead of the speakers. If the sound breaks
off because the computer is too busy, the lead grows by 20 ms each time, up to
120 ms, and stays there until the program ends.

- Formats: PCM8 and PCM16, mono and stereo, 100 Hz to 200 kHz, plain or
  extensible headers. Other formats return `DSERR_BADFORMAT`.
- Extensible buffers may have up to eight channels. The mixer folds them to
  stereo with the ITU-R BS.775 shares and leaves the low-frequency channel out.
- Volume, pan, frequency, duplicates, loops and position notifications.
- 3D sources need a mono buffer. Distance rolloff, cones, orientation,
  head-relative mode and deferred settings affect volume and panning. There
  is no Doppler shift.
- The primary buffer controls master volume. Direct access to its samples,
  effects, property sets and capture are not available.
- Buffers keep playing when their window loses the focus.
- Without an audio device, creation returns `DSERR_NODRIVER`.
- `CoCreateInstance` makes the classes `CLSID_DirectSound` and
  `CLSID_DirectSound8`. Their objects work after `Initialize`.
- `GetDeviceID` turns the default playback identifiers into that of the device.

`tests/compat/build-pe-dsound32.sh` builds the probe. It plays 440 Hz left
with 880 Hz right, the same tones at double rate, 1000 Hz on the right, then
660 Hz on the left from the rear channel of a 5.1 buffer.

## DirectInput (PE32)

`dinput8.dll` offers the ANSI and Unicode `IDirectInput8` interfaces with the
system keyboard and the system mouse. Devices see the native events of the
process's own windows. A state or data request on the window's thread also
reads pending native events, so a program does not have to run its message
loop first.

- Immediate and buffered data, event notification, custom data formats, axis
  mode, object enumeration and names.
- Foreground access is lost when the program becomes inactive. Background
  access does not deliver input that belongs to other programs.
- The exclusive mouse hides the pointer and reports the motion of the mouse
  itself, also beyond the screen edge. The desktop pointer stays in its place.
  If the window is not ready yet, the next mouse event tries again.
- Game controllers, force feedback and action maps are not available.

Build the probe with `tests/compat/build-pe-dinput32.sh` and run it with
`tests/compat/windows_dinput32.py`, which injects keys, motion, a right click,
one wheel step and exclusive motion wider than the screen.

## Optional Win64 Direct3D 11 provider

For Win64 imports and unqualified LoadLibraryA/W calls, a launcher can pass
`WXE_D3D11_PROVIDER=application` in the child's environment. The loader
then resolves `d3d11.dll` and `dxgi.dll` beside the executable and applies
the usual application DLL read permission checks. Supply both libraries.
The selection is captured at startup. A child inheriting this environment
also needs the pair next to its own executable if it requests Direct3D 11.
Changing the variable after launch affects future children only.
Other imports retain the normal System32-first search. A qualified
`C:\Windows\System32\dxgi.dll` request still selects the system module,
which lets the Vulkan loader query the display without recursively
entering the application's Vulkan-based DXGI provider.

To check selection, put a matching optional Win64 provider pair and both
test executables in `C:\game` in a private VM overlay. The test starts
two children with the same executable and a different working directory,
checks the selected modules with and without the option and looks up
both system libraries by absolute path. It does not create a device.

```sh
src=tests/graphics/windows_d3d11_provider.c
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib "$src" \
  -Wl,-e,mainCRTStartup -lkernel32 -o provider.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib -DTEST_PROVIDER_CHILD "$src" \
  -Wl,-e,mainCRTStartup -lkernel32 -ld3d11 -ldxgi -o provider-child.exe
```

Run `wxe run c:/game/provider.exe` and check for exit 0. For the dynamic
probe, repeat both builds with `-DDYNAMIC_PROVIDER`, remove the two graphics
import libraries from the child link, and name the outputs `late.exe` and
`provider-late.exe`. Run `wxe run c:/game/late.exe` and check for exit 0.

### Hardware readback and release

For the optional Direct3D GPU probe, use a private guest with Venus
enabled. Put the matching Win64 Vulkan loader, `venus.json`, Venus ICD,
and the `x64` pair from [DXVK 2.7.1](https://github.com/doitsujin/dxvk/releases/tag/v2.7.1)
in `C:\game`. Leave the WXE System32 providers intact. The test selects
the external libraries by absolute path inside its process and requests
the adapter's real NVIDIA identifier when applicable.

```sh
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib \
  tests/graphics/windows_d3d11_venus.c -Wl,-e,mainCRTStartup \
  -lkernel32 -luser32 -o direct.exe
x86_64-w64-mingw32-gcc-posix -Os -ffreestanding -nostdlib \
  tests/graphics/windows_display_config.c -Wl,-e,mainCRTStartup \
  -lkernel32 -luser32 -o display_config.exe
```

The standalone `display_config.exe` checks the single active WXE display
against the client desktop dimensions. It also checks the display names,
filter flags and short buffers. The DXVK probe additionally checks the
adapter LUID against the enumerated DXGI adapter. WXE exposes a logical
source mode. The virtual target has no EDID or physical scan-out timing,
so its mode index is invalid and its refresh rate uses the system default.

Run `wxe run c:/game/direct.exe`. Check the reported vendor and device,
feature level `0000b100` (11.1), and `00000400` matching RGBA pixels.
The probe copies a cleared render target to staging memory, maps every
row using the returned pitch, and releases the context, device, adapter
and factory. Expect exit 0. This verifies the optional Vulkan-backed
provider independently of WXE's built-in offscreen D3D11 renderer.

### AirSim Blocks on Win64 (#1990)

[AirSim v1.8.1 for Windows](https://github.com/microsoft/AirSim/releases)
rendered the Blocks scene and responded to throttle and steering in a private
four-vCPU KVM guest. Unreal Engine 4 selected `Virtio-GPU Venus (NVIDIA
GeForce RTX 5090)` at D3D11 feature level 11_0. DXVK translated D3D11
to Vulkan via Mesa Venus (`blob=on,hostmem=2G,venus=on`). Window presentation
still copies pixels through WXE GDI from a renderer thread.

For this test, place the optional Win64 libraries beside
`Blocks/Binaries/Win64/Blocks.exe` under the extracted WindowsNoEditor directory.
The run used DXVK 2.7.1 (`d3d11.dll`, `dxgi.dll`), `vulkan-1.dll`,
`libvulkan_virtio.dll`, `venus.json` and the Visual C++ runtimes
`msvcp140.dll`, `vcruntime140.dll`, `vcruntime140_1.dll`. Supply these
separately. Set `WXE_D3D11_PROVIDER=application` in the child environment, point `VK_DRIVER_FILES`
at the absolute Windows path of `venus.json`, and set `DXVK_LOG_LEVEL=warn`
and `DXVK_HUD=fps,frametimes`. Use the executable directory as the working
directory and choose the car when prompted.

```text
Blocks.exe -windowed -ResX=854 -ResY=480 -NoSplash -nosound -csvCaptureFrames=1500 -ExecCmds="stat fps" -stdout -FullStdOutLogOutput
```

The scene render target was 848×452. Run the [frame counter](../../tests/compat/airsim_frames.py)
on the CSV under `Blocks/Saved/Profiling/CSV` to skip the first 500 frames.

```sh
python3 tests/compat/airsim_frames.py "$capture" --warmup 500
```

| Verbose serial diagnostics | 1,000 frames | Engine FPS | Median frame | p95 frame |
|---|---:|---:|---:|---:|
| Previous logging | 20.513 s | 48.75 | 20.28 ms | 24.97 ms |
| Repetitive calls sampled by type | 10.996 s | 90.94 | 10.47 ms | 14.96 ms |

Each row represents one complete warm sample during a short drive. An earlier
control run stalled and ended before Unreal flushed its CSV. The comparison
measures logging overhead in this VM. It does not predict gains with verbose
logging off. Physical display refresh, fullscreen, bare-metal performance
and audio remain unverified. The default audio path requested XAudio 2.7.
