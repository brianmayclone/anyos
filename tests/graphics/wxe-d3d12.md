# WXE Direct3D 12 driver choice (#2339, #2446)

Four x86-64 VMs ran anyOS 0.6.7900 from the same base `22acbee0c433`
on 28 December 2026. Each used four vCPUs, 4 GiB RAM and a disposable
overlay. The baseline used the supplied DLLs. The trial used the WXE
changes based on `2777e270e2` with a rebuilt vkd3d-proton 3.2.0 core
that keeps one reference per validated driver. Its installed SHA-256 was
`ea3049e6131e950b8dfe42bcb1907e378d86c472d1081628eb485fbd75ab47e8`.

## PE32+ window probe

The [probe](../compat/windows_d3d12_window.c) requests the default device
at feature level 11_0. It checks colours in the window, buffer ownership,
a resize to 128 × 64, seven presents and device release. It passed in all
four configurations. The table shows the DLLs loaded by this process.

| VM display | Baseline | Trial |
| --- | --- | --- |
| Standard VGA | lavapipe | Card DLL, then lavapipe |
| VirtIO with Venus | Card DLL, then lavapipe | Card DLL alone |

The Venus guests reported instance version `0x404155`. The trial uses
Mesa 25.1.9 for Venus and 25.0.7 for lavapipe. DXGI can load the card DLL
during [adapter discovery](../../libs/libwxecore/d3d11/card.c), so its
presence alone does not identify the renderer. The trial on Venus
presented frames without loading lavapipe. All four configurations
reported that vkd3d-proton could not match the DXGI adapter. It then
selected the first Vulkan device. The host Vulkan ICD was set to lavapipe. Mesa EGL warned that it
could not force software rendering for an explicitly selected device.
These tests establish neither physical GPU operation nor game performance.

Each VM also ran the window probe beside a [failing card DLL](windows_d3d11_card.c).
On standard VGA the trial loaded this local DLL and then lavapipe.
On Venus the trial loaded the System32 card DLL instead. That run does
not demonstrate fallback from a failing card.

A fifth, separate Venus VM used the failing DLL as the system card
provider in its private overlay. Build the fixture from
`windows_d3d11_card.c` with `-DBROKEN_CARD -shared` and stage it as
`/System/share/wxe/vulkan_card.dll` before `wxe setup` in a fresh guest.
The loader recorded the small test DLL in System32 (image size
`0x1f000`), then loaded lavapipe. The window probe passed and the
capability query still returned 160/160/160 bytes. This checks fallback
while Venus is advertised. The DXGI warning remained.

## Regression checks

Each of the four comparison VMs ran eight commands with successful exit status and probe output.
Besides the two window runs, these covered the [Direct3D 11 adapter
probe](windows_d3d11_card.c) with and without the nearby DLL, the
[shader probe](windows_d3d11_shaders.c) in both widths, the
[PE32 allocation limit](windows_d3d11_limits.c) and the
[PE32+ capability query](windows_card_query.c).

The card-only, unrestricted and repeated card-only queries returned
0/256/0 bytes with VGA and 160/160/160 with Venus. Both PE32 programs
loaded the 32-bit Vulkan DLL and logged an unresolved `WxeVenusAdapter`
on both builds. They passed their Direct3D 11 checks. There was no
PE32 Direct3D 12 test.

### PE32 adapter lookup

The [PE32 Venus bridge](../../libs/libwxecore/win32/venus32.c) provides
renderer access. PE32 uses [DXVK for DXGI](../../libs/libwxecore/win32/d3d11_32.c).
Only PE32+ exposes the WXE adapter registration function. The original
Mesa patch looked it up before checking the Vulkan device type, so
even CPU devices triggered the unresolved name on PE32. The updated
patch guards just the registration block with `_WIN64`. Both builds
still publish the Vulkan device list.

For Mesa 25.1.9, the changed `vn_physical_device.c` was recompiled with
i686 MinGW and linked with the existing objects. The stripped PE32 DLL
had SHA-256 `9b50924f97afff84006e5451cd61b48d01aeba97e4f9eb87c241908b5248a8ec`.
For x86-64, MinGW preprocessing of the same translation unit produced
byte-identical output before and after the patch. The guest controls
reused the existing PE32+ DLLs.

Two fresh overlays of base `22acbee0c433` (anyOS 0.6.7900) repeated
the PE32 shader and allocation probes and the PE32+ window and explicit
adapter probes. All eight processes exited with zero. Both PE32 programs
loaded `wxe-vulkan.dll` in each guest. Neither guest logged the earlier
unresolved `WxeVenusAdapter` lookup. The PE32+ probes loaded only the
card ICD on Venus and also loaded lavapipe on standard VGA. Both adapter
probes recorded zero remaining device and adapter references. The DXGI
matching warning persisted on PE32+.

## Explicit DXGI adapter lifetime

The [PE32+ adapter probe](windows_d3d12_adapter.c) holds the first
adapter from a fresh DXGI factory, releases the factory and passes that
adapter to `D3D12CreateDevice` at feature level 11_0. It then releases the
device and adapter. In WXE the factory does not own adapter references.
Both final releases should therefore return zero. Run each case in a
new process because the first device fixes the process-wide driver choice.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
  tests/graphics/windows_d3d12_adapter.c -o adapter.exe
```

With the failing system card DLL described above, the first trial
(`03832b7e81`) created a device on lavapipe and passed the window test.
The adapter probe exited with 4. The device had zero references left
and the adapter had two. Both unsuccessful card attempts acquired an
adapter reference and returned on Vulkan instance failure before
reaching `out_release_adapter`. The WXE path now uses that existing
cleanup label on instance failure.

With the same adapter probe and failing system DLL on the same VM base,
the corrected core returned zero for both releases. The probe exited
with 0. The independent window and capability probes also passed.
The installed core had SHA-256
`c8fad0e1b6efcd3f42fbf1401cc84f5c2c041bf4df638eb22a78fe55de0421bc`.

Two further 0.6.7900 VMs ran the corrected core with the normal card
DLL. The explicit adapter, window and capability probes passed on both
Venus and standard VGA. The two Direct3D 12 processes loaded only the
card ICD on Venus and also loaded lavapipe on VGA. The VGA log retained
the adapter probe's PASS marker and exit status, but not the numeric
reference line. The probe requires both counts to be zero before PASS.

The DXGI matching warning was unchanged. Venus publishes a guest LUID
for integrated and discrete GPUs. The CPU model exposes neither type,
so the logical WXE adapter has no matching physical GPU identity.

## Build and test limits

The trial reused the earlier provider build. All 17 files from the
cleaned Venus patch matched the Mesa 25.1.9 build trees after the PE32
calling convention changes in [build-venus.sh](../../scripts/wxe-mesa/build-venus.sh).
The initial runs recompiled only the changed vkd3d-proton loader and
relinked the core DLL.

## Clean Direct3D 12 rebuild

For the follow-up, a private copy of the unpacked vkd3d-proton 3.2.0
sources had the patch from `2777e270e2` reversed and the one from
`150016be9e` applied, both with zero fuzz. Meson 1.6.1 and MinGW built
132 object files in a new build directory. The tests reused the existing
Mesa and Direct3D 11 providers. The installed PE32+ files had these hashes.

| DLL | SHA-256 |
| --- | --- |
| d3d12.dll | `4ccac67b0fc0993786ef3aaa1fed40cc0a99660718c2a500f265d549b6f12a6c` |
| d3d12core.dll | `cf801b35d0153bf69cda38ab60bbca108f6c44de0553789900e31f76d570f3a0` |

Three fresh anyOS 0.6.7900 overlays on `22acbee0c433` each ran the
adapter, window and capability probes in separate processes. All nine
exited with zero. Each adapter log recorded zero remaining device and
adapter references, including the VGA run. Both Direct3D 12 processes
still reported the DXGI matching warning in every VM.

| VM display | DLLs loaded by each Direct3D 12 probe | Capability query (card / any / card) |
| --- | --- | --- |
| Venus | Card DLL alone | 160 / 160 / 160 |
| Venus with failing system card DLL | Card DLL, then lavapipe | 160 / 160 / 160 |
| Standard VGA | Card DLL, then lavapipe | 0 / 256 / 0 |

## Library references

An isolated host check with simulated library calls alternated drivers
10,000 times and held one reference per valid DLL. It also checked a
missing library, a missing export and a rejected instance entry point.
The guest runs did not measure WXE library reference counts.

## Comparing DXGI and Vulkan identities

The [PE32+ inventory](windows_adapter_inventory.c) enumerates a fresh
DXGI factory and queries one System32 Vulkan ICD directly. Build with
MinGW and Vulkan headers, then run each combination in a new WXE process.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
  -I"$VULKAN_HEADERS/include" tests/graphics/windows_adapter_inventory.c -o inventory.exe
```

| Argument | Options |
| --- | --- |
| First | `card` for wxe-vulkan-card.dll or `cpu` for wxe-vulkan.dll |
| Second | `vk-first` for Vulkan then DXGI or `dxgi-first` for DXGI, Vulkan, then DXGI |

The first DXGI factory can already call [card_find](../../libs/libwxecore/d3d11/card.c)
and enumerate the card ICD, even in a CPU run. The "before" snapshot
precedes the explicit Vulkan query. Only `vk-first` queries that ICD
before creating a factory. A completed inventory records observations
without requiring a matching adapter.

In vkd3d-proton 3.2.0, `d3d12_find_physical_device` first compares valid
Vulkan LUIDs with the DXGI adapter LUID. If no device matches, it tries
the vendor and device IDs. If both comparisons fail with devices present,
it warns and uses the first device in that ICD. A successful window probe
alone cannot establish adapter identity.

### Venus with a CPU renderer

On anyOS 0.6.7900 (base `22acbee0c433`, Venus instance `0x404155`),
all four processes exited with zero. Both initial DXGI snapshots and
all four subsequent snapshots listed the same two logical adapters.

| DXGI index | Description | Vendor and device | Flags | LUID (high:low) |
| --- | --- | --- | --- | --- |
| 0 | anyOS WXE GPU compute | 0000:0000 | 0 | 57584500:00000002 |
| 1 | anyOS WXE software renderer | 0000:0000 | 2 (software) | 57584500:00000001 |

Each explicit Vulkan query returned one device. The card ICD reported
`Virtio-GPU Venus (llvmpipe (LLVM 22.1.2, 256 bits))`. The CPU ICD
reported `llvmpipe (LLVM 19.1.7, 256 bits)`. Both reported type 4 (CPU),
vendor and device `10005:0000` and an invalid LUID in both orders.
In the CPU runs the card DLL loaded before lavapipe with `dxgi-first`
and after it with `vk-first`. The loader trace alone cannot identify
the device queried by the program.

Neither Vulkan device matches either WXE adapter by LUID or PCI IDs.
The two Vulkan names distinguish the providers in this VM, but provide
no key shared with DXGI. The [Venus patch](../../scripts/wxe-mesa/venus.patch)
registers only integrated and discrete GPUs with WXE. These observations
give no reason to assign a physical GPU identity to the CPU renderer.

### Standard VGA

In the first VGA run on the same base, both CPU queries completed.
Both card queries exited with 3 after the loader logged the System32
card DLL. That revision grouped lookup failures together. Neither exit
establishes which lookup failed.

The revised probe reserves exit 9 for a successful lookup of
`vk_icdGetInstanceProcAddr` followed by a null return for
`vkCreateInstance`. Exit 3 still covers failure to load the DLL or
resolve the ICD entry point. The [card-only build](../../scripts/wxe-mesa/build-d3d11.sh)
uses [wxe_card](../../scripts/wxe-mesa/vn_renderer_wxe.c) to gate global
lookups. A missing wxegdi module, missing WxeVulkanCard export or negative
card result can each close this gate.

On a fresh 0.6.7900 VGA overlay the revised PE32+ probe (SHA-256
`bd8bd75a7bff177d66b501f8e5b50964fda4963ce5c4795d7c7d83bb6ce20e70`)
recorded the following results in both orders.

- The card ICD returned null for the global lookup of `vkCreateInstance`
  and the process exited with 9. There was no Vulkan enumeration or
  subsequent DXGI snapshot. The `vk-first` process never queried DXGI.
- The CPU ICD reported one llvmpipe device (LLVM 19.1.7, 256 bits),
  type 4, `10005:0000`, invalid LUID. Both processes exited with zero.
- All available DXGI snapshots showed only the WXE software renderer at
  index 0, flags 2, `0000:0000`, LUID `57584500:00000001`. Having one
  device on each side still leaves no shared identifier.

A fresh Venus overlay repeated all four combinations with this same
executable. All four exited with zero and reproduced the Venus table,
including both Vulkan device names and the two invalid LUIDs. Across
the two final overlays, six processes completed enumeration and two
returned the expected card lookup rejection on VGA. The probes did
not test physical GPUs or Steam.

## Published WXE packages on software Venus, 29 December 2026

A separate private overlay used the same base `22acbee0c433` (0.6.7900)
and the [published WXE packages](wxe-venus-wakeup.md) from `3c4ba1bc25`.
All four processes exited with zero. Reading the stopped overlay back
confirmed the staged hashes of eight DLLs, three package IDs and four
test executables. This run retained the links created by WXE.

- PE32 Direct3D 11 passed the shader and allocation tests. Each process
  reported error 126 looking for `SysWOW64/wxe-vulkan-card.dll`, then
  loaded `wxe-vulkan.dll`. The latter linked to `/System/share/wxe/vulkan_32.dll`.
  Each of three allocation rounds reached 1,600 MiB before returning
  `0x8007000e`. No unresolved `WxeVenusAdapter` was logged.
- Both PE32+ Direct3D 12 processes loaded `System32/wxe-vulkan-card.dll`,
  linked to `/System/share/wxe/vulkan_card.dll`. The loader recorded no
  System32 lavapipe fallback. The window test passed pixel and resize
  checks. The explicit adapter test reported `0000:0000`, LUID
  `57584500:00000002`, and zero remaining device and adapter references.
  Both still warned that no Vulkan physical device matched the DXGI adapter.

The Direct3D 12 DLLs after staging had these SHA-256 hashes.

| File | SHA-256 |
| --- | --- |
| d3d12.dll | `89d42642687c80158287949dd6fe064718df157eaff8d07b704f0d0cda07e178` |
| d3d12core.dll | `7969e86cc9a7a9ac9d0ed919f7c2c1f419246d241f7055196a3dfaf3d037acbe` |

## RGBA8 multisample resolve, 29 December 2026 (#2353)

Build the PE32+ probe from the repository root and place it in the guest
as `C:\t\resolve.exe`.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror tests/compat/windows_d3d12.c -o resolve.exe
```

Run `wxe setup` and then `wxe run c:/t/resolve.exe` once without arguments,
once with `2` and once with `4`. Omitting the argument selects one sample.
For multisampling the probe queries quality levels for
`DXGI_FORMAT_R8G8B8A8_UNORM`. Exit 15 indicates a failed query. Exit 21
means the query succeeded with zero levels and the probe stopped before
allocating the target. For a supported count it uses quality index zero.

| Guest on base 22acbee0c433 (0.6.7900) | Default | 2 samples | 4 samples |
| --- | --- | --- | --- |
| VGA, card DLL followed by System32/wxe-vulkan.dll | 0 | 21 | 0 |
| Software Venus, System32/wxe-vulkan-card.dll only | 0 | 21 | 0 |

Each private overlay used the same published packages from `3c4ba1bc25`
as the preceding run. Readback from both overlays confirmed the eight DLLs,
three ID files and the probe (SHA-256
`68ecab7444f139661b13016c9293597b3061e56cd85760b42070abad73d05101`).
The System32 card and fallback links pointed to `/System/share/wxe/vulkan_card.dll`
and `/System/share/wxe/vulkan.dll` respectively. All six processes reported
the DXGI adapter mismatch.

The default path copies the cleared 64 × 64 target directly. The four-sample
path calls `ResolveSubresource` into a single-sample texture first. After
the fence, both paths matched `0xff3300ff` at all 64 diagonal pixels.
This uniform clear leaves edge coverage, depth and shader rendering untested.
The probe ran without a window or Godot. The game's renderer, actual sample
count and cause of the black scene remain open.

### RGBA8 sample counts across APIs (#2353)

On the 0.6.8685 LXE image at `5ba6077909d8` with QEMU VGA
(`1234:1111`), the software Vulkan driver already excluded two samples
for an optimal 2D RGBA8 color attachment. Both Direct3D APIs agreed.

| PE32+ probe | 1 sample | 2 samples | 4 samples |
| --- | ---: | ---: | ---: |
| Vulkan image and framebuffer color masks, both 0x5 | yes | no | yes |
| D3D11 quality levels | 1 | 0 | 1 |
| D3D12 quality levels | 1 | 0 | 1 |
| D3D12 clear and readback exit | 0 | 21 | 0 |

Build with MinGW and the Vulkan headers. The Vulkan probe expects one
physical device. Use a fresh process for each API to avoid reusing a
driver chosen by an earlier call.

```sh
headers=${VULKAN_INCLUDE:-/usr/include}
work=$(mktemp -d)
ln -s "$headers/vulkan" "$work/vulkan"
ln -s "$headers/vk_video" "$work/vk_video"
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
    -Wno-cast-function-type -I"$work" tests/graphics/windows_msaa.c -o msaa.exe
```

Place the executable beside the resolve probe above. After `wxe setup`,
run `wxe run c:/t/msaa.exe cpu`, then repeat with `11` and `12`.
The three queries exited 0. The direct Vulkan query used
`wxe-vulkan.dll` and reported llvmpipe (LLVM 19.1.7, 256 bits).
The optional `card` argument selects the card ICD and was untested here.
All four D3D12 processes logged the DXGI adapter mismatch.
The two-sample control stopped at the quality query, before resolve.
The game may select another format or sample count. Its choices and the
cause of the black scene remain unknown.

Overlay readback verified both probes, WXE and the five provider files.
SHA-256 prefixes for the inputs were `78864f7dd8eb` (msaa), `68ecab7444f1`
(resolve), `6237f08f4f3b` (WXE), `4917e059bfb7` (D3D11), `89d42642687c`
(D3D12), `7969e86cc9a7` (D3D12Core), `2ffea82423da` (Vulkan) and
`9cb1927486fb` (Vulkan card).

### D3D11 control with mixed samples (#2353)

The D3D12 clear above gives every sample the same color. To check mixing
independently in D3D11, build the existing shader probe for PE32+.

```sh
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
    tests/graphics/windows_d3d11_shaders.c -ld3d11 -ldxgi -ld3dcompiler_47 -lgdi32 -o shade.exe
```

After `wxe setup`, run `wxe run c:/t/shade.exe 3 0` and then
`wxe run c:/t/shade.exe 3 0 samples`. Zero skips the texture churn loop.
The second run draws green at depth 0.2 with masks 1, 5 and 7 in separate
frames. Red at depth 0.8 can fill only the other samples. The test reads
the resolved swap-chain buffer before presentation and checks every pixel.
Green must cover one, two and three quarters respectively, red the remainder.
Each fractional channel may round to either adjacent byte. Blue must be
zero and alpha 255.

On the same VGA base `5ba6077909d8`, both processes reached feature level
11_0 and exited 0. Overlay readback confirmed the probe SHA-256 prefix
`c4b98464bfe7`. All three masks passed at 808 × 608 (1,473,792 pixel
comparisons). Both runs also passed the full green depth test and the
textured cube check. This covers software D3D11. It leaves D3D12 shader
output, geometric edge coverage and the final displayed image unverified.

### D3D12 control with mixed samples (#2353)

Build the current resolve probe as above. After setup run
`wxe run c:/t/resolve.exe 4 1`, then repeat with `4 5` and `4 7`.
The optional mask selects a pipeline that draws a green triangle over
a red clear. Only this path loads the shader compiler. The test checks
the entire 64 × 64 RGBA8 copy after the fence, including in clear-only
runs. Step 13 reports the first unexpected packed pixel.

| Mask | Red | Green | Blue | Alpha |
| --- | --- | --- | --- | --- |
| 1 | 191–192 | 63–64 | 0 | 255 |
| 5 | 127–128 | 127–128 | 0 | 255 |
| 7 | 63–64 | 191–192 | 0 | 255 |

The triangle covers the whole target. These checks distinguish the number
of green samples per pixel. They cannot identify individual sample positions.

On VGA base `5ba6077909d8` all three masked runs exited 0 after 12,288
pixel checks in total. The clear controls for 1, 2 and 4 samples exited
0, 21 and 0 respectively. All six emitted the DXGI adapter warning above.
Argument control `4 3` returned 22 before device creation because the test
at that revision accepted only the three listed masks. This says nothing about driver support
for mask 3.

The same guest ran `shade.exe 0 0` and `shade.exe 0 0 samples`. With a
zero-second budget the updated D3D11 loop still checked the cube on frames
1 and 4 respectively (zero-based). Both runs exited 0 after two and five
frames. Overlay readback confirmed SHA-256 prefixes `5f8124486df9` for
resolve, `048016000527` for shade and `2048c82abedd` for d3dcompiler_47.
WXE and the other five DLLs matched the sample-count run. This software
test leaves the cause of the black scene in Thrive open.

### D3D12 depth per sample (#2353)

Use the same build command and run `wxe run c:/t/resolve.exe 4 1 less`.
Repeat with masks 5 and 7, then repeat all three with `greater`.
The probe asks for four samples on both RGBA8 and D32_FLOAT before
drawing. Exit 30 indicates a failed depth query and 31 means zero
depth quality levels.

The target starts blue. The first draw writes green at depth 0.5 through
the requested sample mask. Three scissored draws use red with all samples
enabled. They change the viewport depth range while keeping vertex depth
fixed. Each row below gives the expected colors after resolve.

| Comparison | Depth clear | x 0–15 at 0.25 | x 16–47 at 0.5 | x 48–63 at 0.75 |
| --- | --- | --- | --- | --- |
| LESS | 1 | Red | Mixed | Mixed |
| GREATER | 0 | Mixed | Mixed | Red |

The nearer strip must be opaque red throughout (step 36). In the other
two strips, including the tie, red can fill only samples missed by green.
Step 13 checks the mixed colors against the previous table. Any remaining
blue fails the check. The depth buffer itself is never copied to the CPU.

On VGA base `5ba6077909d8`, the first strip build (SHA-256 prefix
`c26f393ab62f`) passed all three LESS cases and GREATER with 1 and 5.
With `4 7 greater` it exited 13. The first unexpected mixed pixel was
`0xff008080` (R=128, G=128, B=0, A=255). Mask 7 requires R=63 or 64
and G=191 or 192. That build stopped at the first mismatch without
recording its location. The same mask over a red clear without depth
passed. The clear controls returned 0/21/0 and the invalid argument
returned 22. All twelve device runs logged the DXGI adapter warning.

The coordinate-reporting build (`b72f2f85f1db`) repeated the matrix in a
fresh overlay and ran `4 7 greater` four more times. All five attempts
stopped at (47, 0) with the same value and exit 13. This is the last
column of the equal-depth strip, immediately before the red-only region.
The other five depth cases passed, as did the three mask-only cases.
The clear and argument controls returned the same codes as before.
Fifteen DXGI adapter warnings were visible in the serial output.

For a separate control, change `RIGHT_EDGE` from `3 * SIDE / 4` to
`SIDE / 2` and rebuild. This moves the right scissor
boundary and the corresponding expected-color boundary from 48 to 32.
In this build (`d3082c135ad6`), `4 7 less` and `4 5 greater` passed.
Both `4 7 greater` runs failed at (31, 0) with the same packed value.
The first mismatch followed the boundary. All three strip jobs failed
their pixel checks. These runs do not isolate the responsible software
layer or establish a link to the black scene in Thrive.

### D3D12 scissor without depth (#2707)

Run `wxe run c:/t/resolve.exe 4 2 clip` on the VGA software base above.
This clears the target red and draws one green triangle with a scissor
covering x=48–63, y=0–63. There is no depth attachment. The left 48
columns must remain red. The right 16 columns must have the mixed color
for the mask. Masks 2, 4 and 8 each select one sample, like mask 1.

Repeat with `over` in place of `clip`. Green now covers the full target
through the mask, then red uses all samples inside the same scissor.
The expected regions exchange colors. A write of red over an already
red sample is invisible in this control.

The probe checks all 4,096 pixels before returning the first error code.
For each affected row it reports the first and last incorrect x coordinate
and the number of incorrect pixels. Consecutive rows with the same three
values share one output line. Only the first incorrect color is logged.

The initial counting build (`e23f4ba3b44b`) found exactly 64 errors in
column 47 in each failing case. The first unexpected pixels were as follows.

| Mode | Masks | First packed RGBA8 value | Exit |
| --- | --- | --- | --- |
| clip | 2, 8, 7 | 0xff0040bf | 36 |
| over | 2, 8 | 0xff0000ff | 13 |
| over | 7 | 0xff008080 | 13 |
| greater | 7 | 0xff008080 | 13 |

Masks 1, 4 and 5 passed in both depth-free scissor modes. Full-target
draws with masks 2 and 7 also passed.

The row-reporting build (`c592743a5f4a`) repeated both scissor modes for
all six masks, full-target masks 2 and 7, LESS 7 and GREATER 5 and 7.
The seven failures above each reported exactly one wrong pixel per row
from y=0 to 63, first and last x=47. All ten other cases passed.

In the same guest, moving only `RIGHT_EDGE` to 32 (`11b2905775ec`)
moved that entire column to x=31 for both GREATER 7 and clip 2. Clip 5
passed. Across both binaries 11 of 20 processes passed, with 576 errors
in 81,920 pixel checks. The job failed. A single clipped draw without
depth reproduces the edge error. Attribution to a particular translation
or rasterization stage remains open.

### D3D11 scissor comparison (#2707)

Build the D3D11 shader probe as above. Run `wxe run c:/t/shade.exe clip`.
This mode creates the usual window and swap chain but draws to separate
64 × 64 RGBA8 targets without depth. It clears to red and draws one green
triangle with the scissor starting at x=0, 32 or 48. The one-sample case
copies directly. Four-sample cases resolve to the single-sample texture
before staging readback. The mode never calls Present.

Each of the 24 cases checks 4,096 pixels. The log gives the mismatch count,
the subset in column x=edge−1 and the first unexpected packed color (zero
when the case passes). At edge zero the scissor covers the entire image.
The process returns 1 if any case fails.

On VGA base `5ba6077909d8`, overlay readback confirmed the PE32+ probe
SHA-256 prefix `8a846b8df289`. Both runs reported feature level 11_0.
The existing `shade.exe 0 0 samples` control passed with exit 0.
The clip run returned 1 with 512 errors in 98,304 comparisons.

| Samples | Masks | Edge 0 | Edge 32 | Edge 48 | First wrong color |
| --- | --- | --- | --- | --- | --- |
| 1 | 1 | Pass | Pass | Pass | — |
| 4 | 1, 4, 5 | Pass | Pass | Pass | — |
| 4 | 2, 8, 7 | Pass | 64 at x=31 | 64 at x=47 | 0xff0040bf |
| 4 | 15 | Pass | 64 at x=31 | 64 at x=47 | 0xff008080 |

Counts are per mask. All eight failing cases covered exactly one full
column outside the scissor. The same edge error occurs through D3D11
and D3D12. This comparison does not isolate a Vulkan implementation or
establish a cause for the game symptom.

### Direct Vulkan scissor comparison (#2707)

Build from the repository root in Bash. Set `VK_INCLUDE` to the directory
containing the Vulkan SDK's `vulkan` and `vk_video` header directories.

```sh
src=tests/graphics/vulkan_probe
out=build/vkclip
mkdir -p "$out"
for shader in clip.vert lines.vert clip.frag clip.comp; do
    glslangValidator -V --target-env vulkan1.0 --vn "${shader/./_}" \
        -o "$out/$shader.h" "$src/$shader"
done
x86_64-w64-mingw32-gcc-posix -Os -s -static -Wall -Wextra -Werror \
    -Wno-cast-function-type -Wno-missing-field-initializers -I"$out" -I"$VK_INCLUDE" \
    "$src/windows_clip.c" -o "$out/vkclip.exe"
```

After setup run `wxe run c:/t/vkclip.exe`. The PE32+ probe loads
`System32/wxe-vulkan.dll` directly and requires RGBA8 color support for
one and four samples. It sets the scissor dynamically, resolves four
samples in the render pass and copies the resulting image to coherent
host memory. It checks each pixel after the transfer barrier and fence.
Exit 1 indicates pixel errors and 2 indicates setup or API failure.

On the same VGA base `5ba6077909d8`, overlay readback confirmed
`26c7a1dad45a` (probe), `6237f08f4f3b` (WXE) and `2ffea82423da` (Vulkan).
The device line lost its first three characters on serial output but
identified llvmpipe (LLVM 19.1.7, 256 bits), Vulkan 1.4, type 4.
All 24 case lines and the total matched D3D11 after removing the API
prefix. The run exited 1 with 512 errors in 98,304 pixels. The edge
error therefore reproduces without either Direct3D translation layer.
This test does not distinguish rasterization from resolve or establish
whether the same behavior occurs outside the WXE software driver.

### Vulkan samples without resolve (#2707)

Run `wxe run c:/t/vkclip.exe raw` with the current build. This mode needs
a graphics and compute queue and a sampleable four-sample RGBA8 target.
The render pass has one attachment and no resolve attachment. After the
color writes, a compute shader fetches samples 0 through 3 by index and
packs their RGBA8 values into a 64 KiB storage buffer. The CPU checks all
four values after the shader-write barrier and fence.

For every pixel left of the scissor, all samples must be opaque red.
Inside the scissor, the mask selects the samples that must be opaque
green. Each line counts wrong pixels once, gives the subset immediately
left of the edge, then counts errors separately by sample index.
`nonGreenErrors` counts erroneous samples whose observed color was
anything other than opaque green.

On VGA base `5ba6077909d8` with llvmpipe LLVM 19.1.7, the probe
(`932211957cde` from overlay readback) exited 1 in both modes. All 24
resolve cases matched the earlier run. The raw mode checked 344,064
individual samples in 86,016 pixels. The following counts are per edge
and mask at x=32 and x=48.

| Mask | Wrong pixels | Sample 0 | Sample 1 | Sample 2 | Sample 3 |
| --- | --- | --- | --- | --- | --- |
| 1, 4, 5 | 0 | 0 | 0 | 0 | 0 |
| 2, 7 | 64 | 0 | 64 | 0 | 0 |
| 8 | 64 | 0 | 0 | 0 | 64 |
| 15 | 64 | 0 | 64 | 0 | 64 |

All full-target cases passed. Every erroneous sample was green in the
column immediately left of the scissor. Sample 1 accounted for 384
errors and sample 3 for 256. Together they affected 512 pixels because
both indices failed on the same pixels with mask 15. All 21 case lines
also matched the initial build before serial output was grouped by line.
The error reproduces without resolve. The sample indices alone do not
establish physical sample locations or identify a specific driver routine.

### Correcting the lower scissor planes in WXE lavapipe (#2707)

Mesa 25.0.7 llvmpipe stores the lower scissor bounds relative to the
preceding pixel in `lp_setup_add_scissor_planes`. Its multisample
rasterizer adds sample offsets in units of 1/256 pixel. With a cutoff of
127, offsets 160 and 224 in the preceding pixel could pass the lower
plane. For the left edge those offsets belong to indices 3 and 1, for
the top edge to indices 2 and 3. A cutoff of 255 excludes the entire
preceding pixel while preserving all four samples in the first valid
pixel. The patch changes only the lower X and Y planes for multisampling.
The upper bounds and single-sample equations are unchanged.

Run `vkclip.exe` and `vkclip.exe raw` as above, then append `top` or
`box` to each command. Top clips at y=0, 32 and 48. Box uses 32 × 32
rectangles with both origins set to 1, 17 or 31, checking all four
sides. The auxiliary `left` field always counts errors in column
x=edge−1. Use the full-image error totals for the top and box modes.

Two fresh overlays on VGA base `5ba6077909d8` used identical probes
and WXE files except for the software Vulkan DLL. Both DLLs came from
the same private Mesa build with the same shader-cache identifier.
Only lp_setup.c was recompiled before relinking. The complete patch
applied without fuzz to the original archive and produced the same
six patched files as the tested tree. Normal staging hashes the patch
into a new package and shader-cache identifier.

| Probe | Original errors | Corrected errors |
| --- | ---: | ---: |
| Vulkan left, resolved / raw pixels | 512 / 512 | 0 / 0 |
| Vulkan top, resolved / raw pixels | 640 / 640 | 0 / 0 |
| Vulkan box, resolved / raw pixels | 870 / 870 | 0 / 0 |
| D3D11 clip | 512 | 0 |
| D3D12 4 7 greater | 64 | 0 |

Overlay SHA-256 prefixes were `670a29c3404e` and `bc759852a397` for
the original and corrected DLLs, `83664c3cf67c` for vkclip,
`8a846b8df289` for shade, `c592743a5f4a` for resolve and
`11b2905775ec` for the shifted probe. All eight original processes
failed their pixel checks. All 17 corrected processes exited 0,
including D3D12 LESS 7, GREATER 5, clip 2/8/7, over 7, shifted GREATER
7 and clip 2, and D3D11 samples with the cube. The DXGI adapter warning
remained. The shared plane helper also handles lines, but the scissor
tests used triangles. This private software test does not cover a staged
release package, hardware or the game in #2353.

### Vulkan line-list control (#2707)

The same lower-plane helper is called from `lp_setup_line.c`.
Use `vkclip.exe lines` and `vkclip.exe raw lines`. Repeat each command
with `top` and `box` appended. Omit `lines` for the six triangle controls.
The line-list vertex shader places one unit-width line through the center
of each row. For the top-edge sweep the draw starts at instance 1 and
the shader transposes the coordinates to draw one line per column.
Each draw uses 128 vertices and a single instance. This checks coverage
of the union of the lines and does not measure overlap between them.

Two fresh VGA overlays on `5ba6077909d8` used the same private software
DLLs as the preceding comparison. Overlay readback confirmed identical
probe `94a866dfe8c3` and WXE `6237f08f4f3b`. Only the Vulkan DLL changed
from `670a29c3404e` to `bc759852a397`. All 12 processes exited 1 before
the change and 0 afterwards.

| Geometry | Original left / top / box errors | Corrected left / top / box errors |
| --- | --- | --- |
| Lines | 512 / 640 / 384 | 0 / 0 / 0 |
| Triangle | 512 / 640 / 870 | 0 / 0 / 0 |

Counts are pixels. The resolved and raw runs independently gave the
same totals for each geometry. All 270 combinations per DLL were checked
in order, including 24 resolved and 21 raw cases per geometry and sweep.
This covers axis-aligned unit-width line lists. Diagonal and wide lines,
internal driver dispatch and a regular package rebuild remain unverified.

### Diagonal line coverage (#2707)

Run `vkclip.exe raw diagonal` and `vkclip.exe raw wide`, each with no
suffix, with `top` and with `box`. These draws use two crossing
diagonals at width 1 or 4. The wide mode checks the device feature and
maximum width before enabling wide lines. Unavailable support returns 2.

Each run first records four sample values per pixel with mask 15 and
a full-target scissor. Every sample index must see both red and green,
and the reference may contain only those two colors. Each of the next
21 draws must preserve that reference where both mask and scissor allow
writes and leave all other samples red. Compare the printed green counts
between widths as well. This tests clipping relative to the device's
own line coverage, without prescribing a diagonal rasterization rule.

Two VGA overlays on `5ba6077909d8` confirmed matching probe
`27417e8342ff` and WXE `6237f08f4f3b`. With each private DLL the
reference covered 190 green pixels per sample index at width 1 and
732 at width 4. Every reference had the same counts across all three
sweeps for its width.

| Width | Original DLL 670a29c3404e, left / top / box | Corrected DLL bc759852a397 |
| --- | --- | --- |
| 1 | 21 / 26 / 53 | 0 / 0 / 0 |
| 4 | 75 / 95 / 149 | 0 / 0 / 0 |

Across the six diagonal runs, 419 of 516,096 pixel comparisons failed
before the change and zero afterwards. The three axis-aligned raw runs
and the left-edge triangle controls with and without resolve also went
from exit 1 to 0. The comparison used private software DLLs only.

### HDR and depth sample counts (#2353)

Append `formats` to each RGBA8 probe command above. Run `msaa.exe cpu formats`,
`msaa.exe 11 formats` and `msaa.exe 12 formats` in separate processes.
The Vulkan path queries optimal 2D attachment support. For D24S8 the
framebuffer limit combines the depth and stencil masks by intersection.

On stock LXE `5ba6077909d8` (0.6.8685, VGA `1234:1111`), RGBA8, RGBA16F,
R11G11B10F, D32F and D24S8 all gave the same result. Vulkan llvmpipe
(LLVM 19.1.7) returned 0x5 for both masks. D3D11 and D3D12 each reported
1, 0 and 1 quality levels for 1×, 2× and 4×. Each created and released ten
64×64 resources individually at quality index zero, two per format.
The probe skipped allocation at 2× because neither API advertised it.

All six default and extended runs exited 0. Both D3D12 runs warned about
the DXGI adapter match. The invalid argument control `msaa.exe 12 bad`
exited 22. Readback SHA256 prefixes were `6bbeca49cc5c` for the probe,
`6237f08f4f3b` for WXE and `2ffea82423da` for the software Vulkan DLL.
This checks format support and Direct3D allocation only. Rendering with
these attachments and the sample count selected by Thrive remain open.

### RGBA16F resolve with D32 (#2353, #2707)

Run the D3D12 probe as `resolve.exe 4 7 greater hdr`. With four samples
and green intensity 4, the expected resolved color for n surviving green
samples is (1 − n/4, n, 0, 1). The probe checks every binary16 channel
exactly in 64 rows of 512 bytes. The first mismatch prints the packed
red and green channels only.

On stock LXE `5ba6077909d8` with VGA, probe `362d4bfd45ab` and software
Vulkan DLL `2ffea82423da`, LESS masks 1, 5 and 7 and GREATER mask 5
passed all 4096 pixels each. GREATER mask 7 (T8688) exited 13 with
one mismatch at x=47 in every row. At (47,0) the probe read 0x40003800
(0.5, 2) instead of 0x42003400 (0.25, 3). The affected column matches
the RGBA8 case. Both invalid argument controls exited 22.

The guest failed its diagnostics with a 181 ms spin timeout before the
first HDR run. No causal link is established. This run did not test the
private scissor correction, hardware or a game.

A fresh overlay repeated all eleven commands with the private scissor
build `bc759852a397`. Of the seven files checked on disk, only the
software Vulkan DLL differed from the stock run. The same probe passed
all five HDR cases (20,480 pixel checks), including GREATER 7 (T20092).
The other ten exit codes were unchanged, including 21 for two samples
and 22 for both invalid arguments. Guest diagnostics passed this time.
The stock DLL differs from the original private build used in the
controlled rasterizer comparison above. This HDR run checks the result
with the private DLL and leaves the regular package untested.

### Single-bit HDR masks at the scissor edge (#2707)

Run `resolve.exe 4 2 greater hdr` and repeat with masks 1, 4 and 8.
Two fresh VGA overlays on LXE `5ba6077909d8` used the same executable
`362d4bfd45ab`. Only the Vulkan DLL differed among seven files read back.
Both DLLs came from the private build described above.

| Vulkan DLL | Mask 1 | Mask 2 | Mask 4 | Mask 8 |
| --- | ---: | ---: | ---: | ---: |
| Original `670a29c3404e`, wrong pixels | 0 | 64 | 0 | 64 |
| Corrected `bc759852a397`, wrong pixels | 0 | 0 | 0 | 0 |

Both failures (exit 13) covered x=47 in all 64 rows. At (47,0) both
returned packed RG 0x00003c00 (1, 0) instead of 0x3c003a00 (0.75, 1).
Masks 2 and 8 select indices 1 and 3, matching the earlier raw Vulkan
left-edge result. These HDR checks read resolved colors only. All four
corrected processes exited 0 across 16,384 pixel comparisons.

### Stock D3D11 scissor comparison across process widths (#2707)

Build the same shader probe with `i686-w64-mingw32-gcc-posix` and
`x86_64-w64-mingw32-gcc-posix` using the flags above. Run both with
`clip` in one fresh VGA guest. On LXE `5ba6077909d8` both reported
feature level 11_0. The WXE spawn records identify the process widths
independently of the truncated PE32 banner.

| Process | Probe SHA-256 prefix | D3D11 DLL | Software Vulkan DLL | Wrong pixels | Exit |
| --- | --- | --- | --- | ---: | ---: |
| PE32 T5344 | e840dac56768 | 6ed721c9a049 | c56c941a8dcf | 512 / 98,304 | 1 |
| PE32+ T5396 | 67465a44c03c | 4917e059bfb7 | 2ffea82423da | 512 / 98,304 | 1 |

All 24 case lines and the total matched byte for byte, including the
first wrong colors and the eight failing cases in the D3D11 table above.
This comparison used a 35-second delay after WXE setup. Two earlier
runs gave the same totals but interleaved filesystem output interrupted
individual records. The private corrected DLL is 64-bit. A corrected
PE32 build remains untested.

### Direct Vulkan across process widths (#2707)

Build `windows_clip.c` with the same generated shader headers for both
MinGW targets. The PE32 probe loads the WXE Venus client from SysWOW64.
On VGA the graphics service renders in software, as described in the
[PE32 provider notes](../../docs/wxe/directx.md#direct3d-11-for-pe32-1).
The PE32+ probe loads lavapipe from System32. Run each executable without
arguments and then with `raw`, `raw top` and `raw box`.

On stock LXE `5ba6077909d8` (VGA), PE32 `1f2af8d57888` reported Venus
with llvmpipe and PE32+ `8259d57812df` reported llvmpipe directly.
Both reported LLVM 19.1.7. The respective Vulkan DLL prefixes were
`c56c941a8dcf` and `2ffea82423da`. All 87 case lines matched between
the two executables. All eight processes returned 1 for pixel mismatches.

| Mode | Wrong pixels per process | Wrong samples by index 0 / 1 / 2 / 3 |
| --- | ---: | --- |
| Resolved left | 512 / 98,304 | Not read individually |
| Raw left | 512 / 86,016 | 0 / 384 / 0 / 256 |
| Raw top | 640 / 86,016 | 0 / 0 / 512 / 256 |
| Raw box | 870 / 86,016 | 0 / 288 / 384 / 390 |

Several samples can fail in one pixel. Every wrong raw sample was green.
The 24 resolved cases also matched the D3D11 results above, including the
first wrong colors. The PE32 error thus occurs without Direct3D or a
resolve operation. The private PE32+ DLL comparison does not verify a
corrected graphics service for PE32.

### PE32 graphics service comparison (#2707)

The PE32 Vulkan client sends work to the guest graphics service on VGA.
That executable links its own copy of lavapipe. To test the lower
scissor planes there, build the static service with the functions in
`scripts/build_graphics_service.py`. Keep the original binary. In the
private Mesa 25.0.7 source tree apply only the two `lp_setup.c` hunks
from `tests/graphics/lp_setup-scissor.patch`. Rebuild the static lavapipe
archive and relink with the same object order. The incremental Mesa
build recompiled only `lp_setup.c`.

Use a fresh LXE VGA overlay per build. Install the private binary as
`/System/bin/graphics-service` and repeat the four PE32 Vulkan commands
above, followed by the PE32 D3D11 shader probe with `clip`. On base
`5ba6077909d8` both services reported Vulkan ready. Only the service
differed among nine files read back, including both probes, WXE and the
Vulkan DLLs. The original private service reproduced all 87 stock
Vulkan case lines. D3D11 matched the 24 resolved cases in both guests.

| PE32 probe | Pixels checked | Original errors | Corrected errors |
| --- | ---: | ---: | ---: |
| Vulkan raw left | 86,016 | 512 | 0 |
| Vulkan raw top | 86,016 | 640 | 0 |
| Vulkan raw box | 86,016 | 870 | 0 |
| Vulkan resolved left | 98,304 | 512 | 0 |
| D3D11 clip | 98,304 | 512 | 0 |

All five processes exited 1 with service `b04ffba76401` (T11922) and
0 with `2730d4e24dca` (T1702). This confirms the correction in a private
service build. The checked-in service patch and shared packages stayed
unchanged. A regular package rebuild, cache transition, fresh installation
and game testing remain open.

### PE32 line coverage through the graphics service (#2707)

Repeat `raw diagonal`, `raw wide` and `raw lines` with the PE32 probe
`1f2af8d57888` on each private service above. Run each mode with no
suffix, then with `top` and `box`. On fresh VGA overlays of LXE
`5ba6077909d8`, only the service differed among five files read back.
The original service started as T2146 and the corrected one as T15922.

| Line geometry | Original errors, left / top / box | Corrected errors |
| --- | --- | --- |
| Crossing diagonals, width 1 | 21 / 26 / 53 | 0 / 0 / 0 |
| Crossing diagonals, width 4 | 75 / 95 / 149 | 0 / 0 / 0 |
| Axis-aligned, width 1 | 512 / 640 / 384 | 0 / 0 / 0 |

All 189 case lines per service matched the corresponding private PE32+
DLL results. Each diagonal reference had 190 green pixels per sample
index at width 1 and 732 at width 4. Across 774,144 pixel comparisons
per guest, the error count fell from 1,955 to zero. All nine processes
per guest changed from exit 1 to exit 0. Diagonals use the device's own
unclipped coverage as the reference. This comparison checks scissoring
before resolve and leaves the regular packages untested.

### PE32 format and allocation control (#2353)

Build `windows_msaa.c` with the MinGW flags above, using
`i686-w64-mingw32-gcc-posix` for PE32. Run `s32.exe venus formats` and
`s32.exe 11 formats` separately. The Venus mode selects the SysWOW64
client explicitly. For PE32+ run `s64.exe cpu formats`, then repeat with
`11` and `12`.

On stock VGA LXE `5ba6077909d8`, both probes (`2af64f0b01d0` and
`26fd507e8060`) reported the same sample counts for RGBA8, RGBA16F,
R11G11B10F, D32F and D24S8. Venus via graphics service `ae325de46c2f`
and direct lavapipe each reported image and framebuffer masks 0x5.
D3D11 in both widths and D3D12 in PE32+ each reported quality counts
1/0/1 and created ten 64×64 resources at 1× and 4×. The five processes
exited 0. D3D12 still warned about the DXGI adapter match.

The command parser rejected PE32 `12`, `cpu`, `card` and PE32+ `venus`
with exit 22 before loading a provider. Those controls only check argument
handling. This test does not draw or determine the game's sample count.

### D3D12 creates targets with an unadvertised sample count (#2717)

Use the same two builds of `windows_msaa.c` as in the PE32 format
control. Run `s32.exe 11 counts`, `s64.exe 11 counts` and
`s64.exe 12 counts` in separate WXE processes. The Direct3D-only
`counts` mode requests 1, 2 and 4 samples at quality index zero even
when the device reported no quality levels. It logs the HRESULT and
reads SampleDesc.Count from each returned resource. An actual count of
zero means no count was read. For unadvertised counts the test accepts
only E_INVALIDARG or DXGI_ERROR_UNSUPPORTED. It reports inconsistencies
with exit 1 after checking all five formats.

On stock VGA LXE `5ba6077909d8` the PE32 probe `2f2ef5d292b3` and
PE32+ probe `f83833baf38f` both reported quality levels 1/0/1 for RGBA8,
RGBA16F, R11G11B10F, D32F and D24S8. All 1× and 4× requests succeeded
with the requested count. Each row below applies to all five formats.

| Process | 2× request | GetDesc count | Created mask | Exit |
| --- | --- | --- | --- | --- |
| D3D11 PE32 T1988 | 0x80070057 | — | 0x5 | 0 |
| D3D11 PE32+ T2012 | 0x80070057 | — | 0x5 | 0 |
| D3D12 PE32+ T2072 | S_OK | 2 | 0x7 | 1 |

The D3D12 `formats` control T2124 skipped 2× and exited 0 with mask 0x5.
Both D3D12 processes warned about the DXGI adapter match. The PE32
`venus counts` and PE32+ `cpu counts` argument controls exited 22.
The descriptor alone cannot establish physical sample storage, rendering
or resolve behavior. The relation to the scene in #2353 remains open.

### D3D12 allocation requirements at two sizes (#2717)

Run `s64.exe 12 sizes` with the PE32+ build of `windows_msaa.c`.
This mode calls GetResourceAllocationInfo for a single texture at a
time using the same descriptors as the creation test. It queries both
64 × 64 and 2048 × 2048 without creating the textures. It accepts a
finite size for a count with no quality levels and reports it for
comparison. Exit 0 does not establish support for that count.

On stock VGA LXE `5ba6077909d8`, T14032 (probe `cad9844f59d3`) returned
all 30 sizes with quality counts 1/0/1 for each format.

| Target | 1× | 2× | 4× |
| --- | ---: | ---: | ---: |
| 64 × 64, all five formats | 64 KiB | 4 MiB | 4 MiB |
| 2048 × 2048, RGBA8, R11G11B10F, D32F or D24S8 | 16 MiB | 32 MiB | 64 MiB |
| 2048 × 2048, RGBA16F | 32 MiB | 64 MiB | 128 MiB |
| Reported alignment in every format | 64 KiB | 4 MiB | 4 MiB |

At the larger size, the 2× requirement was twice the 1× value. The
separate 64 × 64 `12 counts` control T14084 reproduced the mismatch
for all five formats and exited 1. The `12 formats`, default `12` and
PE32 `11 counts` controls exited 0. PE32 `11 sizes` and PE32+ `cpu sizes`
exited 22. Actual memory use and 2× rasterization remain unmeasured.

### Private D3D12 descriptor validation comparison (#2717)

In vkd3d-proton `16ff748b`, the ordinary quality query in `device.c`
tests the Vulkan sample bit against `format->supported_sample_counts`.
The shared resource descriptor validator in `resource.c` checks the
attachment flags for multisampled textures but skips this mask check.
Both committed creation and the allocation query use that validator.

For a private comparison, immediately after successful format lookup in
`d3d12_resource_validate_desc`, reject counts above one with E_INVALIDARG
when the mask has no bit in common with
`vk_samples_from_sample_count(desc->SampleDesc.Count)`. Keep the existing
single-sample checks. Relink both cores against the same cached objects
and run the PE32+ probe `cad9844f59d3` on separate VGA LXE overlays of
`5ba6077909d8`. Only `d3d12core.dll` differed among eleven files read back.

| Query or control | Original c252dee9c52e | Private check de6b1e9b91c8 |
| --- | --- | --- |
| Quality levels for 1× / 2× / 4× | 1 / 0 / 1 | 1 / 0 / 1 |
| 2× allocation size at both dimensions | Finite | UINT64_MAX |
| 2× committed creation at 64 × 64 | S_OK, descriptor count 2 | E_INVALIDARG |
| Exits for sizes / counts / formats | 0 / 1 / 0 | 0 / 0 / 0 |

All five typed formats agreed. The 20 size and alignment pairs for 1×
and 4× were unchanged, and all ten corresponding resources still
reported the requested count. Both guests retained the DXGI warning.

The mask comes from a Vulkan image query with transfer usage. This
comparison leaves typeless depth formats, castable and tiled resources,
other quality indices and copy layouts untested. The private check has
not been applied to the package recipe. No game or hardware was tested.

### Typeless depth allocation controls (#2717)

Run the PE32+ probe with `12 typeless`. The two output labels name
the resource. Quality levels come from D32_FLOAT for R32_TYPELESS
and D24_UNORM_S8_UINT for R24G8_TYPELESS. Both resources use
ALLOW_DEPTH_STENCIL and quality index zero. The exit code checks
creation against those levels. Check the printed sizes separately.

On two VGA LXE overlays of `5ba6077909d8`, only the core above differed
among eleven files read back. Probe `8cb68906006e` saw levels 1/0/1
for both formats in both guests. At 2× the original returned S_OK
and count 2 for both, with sizes 4 MiB at 64² and 32 MiB at 2048².
The private core returned E_INVALIDARG and four UINT64_MAX sizes.
All four 1× and 4× creations succeeded with the requested counts.
Their eight size and alignment pairs matched across guests. The probe
exit changed from 1 to 0. Both guests logged the DXGI adapter warning.
This covers allocation only. No depth view was created or drawn.

### Copy footprint comparison (#2717)

Run the PE32+ probe with `12 layouts`. It calls GetCopyableFootprints
for each typed format above with 65 × 65 pixels and a 512-byte base.
The probe compares total size validity with the advertised levels
and checks row alignment, placement and total length for finite layouts.
This is a consistency check within the provider. It does not establish
Windows behavior or exercise a GPU copy.

Probe `8608ca68a866` ran on two VGA LXE overlays of `5ba6077909d8`.
Only the private core differed among eleven files read back.
The original returned finite layouts for all five unadvertised 2×
requests (exit 1). The private check returned UINT64_MAX total bytes
for each (exit 0). All twelve 1× and 4× plane records matched between
guests, including offsets, row counts, row sizes, pitches and totals.
D24S8 returned offsets 512 and 33792 with 512-byte pitches and 66113
total bytes excluding the base. Both guests logged the DXGI warning.

### Quality index boundary on the installed providers (#2729)

Run `12 quality` in PE32+ and `11 quality` in PE32+ and PE32. Repeat
with `counts` in the same order. For each advertised sample count the
quality probe requests index zero and then the reported number of levels,
the first ordinary index outside the range. It excludes the two reserved
pattern selectors. The pair after `got=` is the returned count and quality.

On VGA LXE `5ba6077909d8` with only the probes added (PE32+ `00bb99cb53cb`,
PE32 `e160cf7f6539`), all five formats reported levels 1/0/1 at 1×/2×/4×.
All 30 index-zero controls succeeded. All 30 index-one requests also
returned S_OK and reported index one at the requested count. Each quality
probe exited 1. The guest harness failed because it expected both D3D11
quality probes to pass. Guest diagnostics were clear.

The separate count controls exited 1/0/0. At 2× with index zero only
D3D12 accepted the requests. The private sample mask check was absent
here and would not distinguish quality indices at supported counts.
This test measures resource descriptors only. No sample positions or
rendered output were checked.

### Private D3D12 quality comparison (#2729)

Both private cores include the #2717 count check. The second also
rejects ordinary nonzero quality indices below 0xfffffffe with
E_INVALIDARG in the texture branch of d3d12_resource_validate_desc.
This assumes the current provider reports at most one ordinary level.
Revisit the test if that changes.

Run PE32+ probe `dc21b44ec27d` with `12 quality`, `12 patterns` and
`12 counts` on separate VGA LXE overlays of `5ba6077909d8` per core.
Only d3d12core.dll differed among eleven files read back. The exits
changed from 1/1/0 with `29b6de9279eb` to 0/0/0 with `9838105bd862`.

* At 1× and 4× all ten index-one calls changed from S_OK to E_INVALIDARG.
  All ten index-zero controls still returned the requested descriptor.
* At 4× all five 0xfffffffd requests changed from S_OK to E_INVALIDARG.
  Both reserved selectors 0xfffffffe and 0xffffffff retained S_OK and
  their descriptor values for all five formats. The patterns probe logs
  those selectors without requiring success. No sample positions were read.
* Both cores rejected all five 2× requests at index zero.

The D3D12 comparison left both D3D11 providers and the package recipe unchanged.

### D3D11 pattern control (#2729)

Use `11 patterns` in both PE32 and PE32+ alongside `11 quality` and
`11 counts`. The pattern loop skips 1× and unadvertised counts. The final
`pattern_pairs` line counts completed format and sample-count pairs.
Each pair contributes three requests. Exit 77 means no pair was exercised.
Compare the count with the quality-level lines to detect partial coverage.
For each such count check that 0xfffffffd is rejected. Compare the HRESULT
and returned descriptor for each reserved selector with the original
provider separately. The probe does not fail on selector differences.

Both probe binaries compiled. A host test of the argument dispatcher with
stubbed graphics calls passed 54 combinations per bitness, including
rejection of the patterns mode for Vulkan. Eight host cases with stubbed
allocation exercised zero, five and ten pairs and checked exits 77, 0
and 1. The guest comparisons follow below.

For each bitness, save the output of one patterns invocation per file.
Compare the original and candidate with
`python3 tests/graphics/msaa_patterns.py before.log after.log`.
Check process exits and guest diagnostics separately. The comparison
requires the same API and advertised levels, complete ordered records,
a nonzero matching pair count and identical results for both reserved
selectors. The candidate must reject the ordinary boundary index.
Run the host checks with
`python3 -B -m unittest discover -s tests/graphics -p test_msaa_patterns.py`.

### Private PE32 D3D11 validation (#2729)

In DXVK 2.7.1, CheckMultisampleQualityLevels1 exposes at most one
ordinary level. In NormalizeTextureProperties immediately after
DecodeSampleCount, the private variant rejects nonzero Quality with
E_INVALIDARG except for D3D11_STANDARD_MULTISAMPLE_PATTERN and
D3D11_CENTER_MULTISAMPLE_PATTERN. Revisit this condition if the provider
exposes additional levels.

On two VGA LXE overlays of `5ba6077909d8`, PE32 probe `cfe5aef67277`
ran `11 quality`, `11 patterns` and `11 counts`. Only d3d11_32.dll
changed among eleven files read back. Both variants used the same
cached link inputs except for the texture object. Exits changed from
1/1/0 with `35e44b794889` to 0/0/0 with `2b9015ca5a08`.

All ten index-one requests at 1× and 4× and all five 0xfffffffd requests
at 4× changed from S_OK to E_INVALIDARG. Ten index-zero controls and
ten reserved selector calls retained S_OK and their descriptor values.
The pattern comparator matched five pairs. Both cores rejected all five
2× requests. This checks PE32 resource creation, not sample locations.
The installed package was unchanged.

### Private PE32+ D3D11 validation (#2729)

A separate DXVK 2.7.1 build used the repository's 64-bit DXVK patch
and cross file. Both variants shared the link inputs except for the
texture object. On two more VGA LXE overlays of `5ba6077909d8`, PE32+
probe `9e0325da9463` ran the same three commands. Only d3d11.dll
changed among eleven files read back. Exits changed from 1/1/0 with
`43ff67f28651` to 0/0/0 with `01f8c428cdad`.

All 142 MSAA records matched PE32 byte for byte from the MSAA marker
onward (25 quality, 21 pattern and 25 count records per variant).
This includes the same 15 new rejections and 20 unchanged controls.
The reserved selector checks cover descriptor values only. Regular
package builds, physical devices and sample positions remain untested.

### D3D11 center pattern at a fractional edge (#2742)

Run windows_d3d11_shaders.c with `edge zero`, `edge standard` and
`edge center` in separate processes. The test clears a 64 × 64 RGBA8
4× target red and draws green with all samples enabled, a full scissor
and a left triangle edge at x=32.25. It resolves and checks 4096 pixels
before presentation. At x=32 the standard pattern covers three samples.
Four coincident centers would all lie inside the triangle.

On VGA LXE `5ba6077909d8`, run PE32 `19fb1a96538b` and PE32+
`c279829b8235` on each of two overlays with the original and modified
D3D11 provider pairs from #2729. All four combinations returned
0/0/1. Zero and standard matched throughout. Center missed exactly
the 64 pixels in column 32 each time. At (32,0) all three modes read
0xff00bf40 instead of the center expectation 0xff00ff00. The harness
confirmed reproduction. The center test itself failed. An earlier
interleaved output line prompted a repeat with a single write per result.
This comparison alone cannot isolate coverage from resolve.

### D3D11 individual samples without resolve (#2742)

Repeat with `raw zero`, `raw standard` and `raw center`. This mode adds
shader resource usage to the multisampled target. After unbinding it,
a second draw uses Texture2DMS.Load to read the four green values
into R, G, B and A of a single-sample target. The test compares each
channel at all 4096 pixels. No ResolveSubresource call occurs.

On the same VGA LXE base and provider pairs, PE32 `3a2f5ad1c67b` and
PE32+ `fcaf91d57e6e` each returned 0/0/1 on both overlays. Every row
at x=32 read 0xff00ffff, giving 255, 255, 0, 255 in sample index order.
Only index 2 differed from the center expectation, exactly 64 times per
center case. This matches the three-quarter green resolve result.
The defect reproduces without resolve and without the #2729 change.
One vertical edge distinguishes these coverage cases but cannot locate
all sample positions or identify the responsible provider layer.

### Stock D3D11 coverage on two axes (#2742)

Run `grid zero`, `grid standard`, `grid center` in order with each probe.
The top half of the 64 × 64 target has eight four-row bands whose left
edges cross column 32. The bottom half has eight eight-column bands
whose top edges cross row 48. Band j uses fraction (2j+1)/16. A set
bit j in the x or y mask means that the sample was green at the edge
in at least one pixel of that band. The error counters compare every
sample individually without resolve.

VGA LXE `5ba6077909d8` with the installed D3D11 providers and only the
two probes added gave exits 0/0/1 twice per bitness. On the second run
PE32 `640d68815946` and PE32+ `8cc04e74f3e8` also checked all 16384
values per invocation against the standard pattern. All six matched
that reference exactly, including both center requests.

| Sample index | x mask | y mask | Center mismatches |
| --- | --- | --- | --- |
| 0 | 07 | 01 | 28 |
| 1 | 7f | 07 | 20 |
| 2 | 01 | 1f | 20 |
| 3 | 1f | 7f | 28 |

Center would give 0f on both axes. The 96 mismatches per center run
were confined to the two tested edges. These thresholds bound coverage
without determining exact sample locations.

Both overall jobs failed guest diagnostics. A SPIN TIMEOUT at
0xffffffff8147208c appeared before the first probe in the first log
(187 ms) and between launch and output of the PE32+ zero control
T24216 in the second (188 ms). Both lines were interleaved. All twelve
probe results and process exits were checked separately. No causal link
to the coverage result was established.

### Vulkan sample location capabilities on VGA (#2742)

Run windows_msaa.c with `cpu locations` (PE32+) and `venus locations`
(PE32). This requests Vulkan 1.1 and enumerates device extensions. If
VK_EXT_sample_locations is present, also report its sample count mask,
4× grid and precision. Repeat with `formats` for the format controls.

On VGA LXE `5ba6077909d8`, only probes `c5b20f35fc2a` (PE32+) and
`d401ef3732d8` (PE32) were added. Both reported standardSampleLocations
equal to one. Neither llvmpipe (148 extensions) nor Venus over llvmpipe
(141 extensions) advertised VK_EXT_sample_locations. The extension
property branch therefore remains untested. All five attachment masks
were 5 on each path and matched the corresponding format controls.
The four Vulkan runs exited 0. D3D12 and PE32 D3D11 rejected the Vulkan
option with exit 22.

The guest failed diagnostics with a 187 ms SPIN TIMEOUT before T14604.
Interleaved output obscured the lock address. The missing extension
rules out using that interface directly on these two software paths.
It does not establish how DXVK selected the pattern or what hardware
would expose.

### DXVK multisample state before Vulkan pipeline creation (#2742)

Repeat the grid series on VGA LXE `5ba6077909d8` with private DXVK
2.7.1 traces in d3d11_32.dll `390e26c9b460` and d3d11.dll `6f3d3a93e3c2`.
Only those two files differed among ten read back against the second
stock grid run. Guest diagnostics were clear. Both bitnesses returned
0/0/1 and all six grid records matched the stock run byte for byte.

* In d3d11_texture.cpp immediately after DecodeSampleCount, each 64 × 64
  texture retained the requested Quality (0, 0xffffffff or 0xfffffffe).
  The Vulkan image sample count was four in all cases.
* In dxvk_graphics.cpp log the four-sample state before each
  vkCreateGraphicsPipelines call with a multisample state. Each process
  emitted two records. All twelve had sample mask 0xf, null multisample
  pNext, sample shading disabled and no VK_DYNAMIC_STATE_SAMPLE_LOCATIONS_EXT
  in the dynamic state list.

Thus the center selector reached DXVK, but these pipeline creation calls
specified no distinct sample locations for it. The software devices
also lacked VK_EXT_sample_locations in the separate capability probe.
The trace counts creation attempts, not successful binds or draws.
It does not cover other pipeline fields, emulation or physical devices.

### Source trace for the 4× software path (#2742)

DXVK 2.7.1 copies SampleDesc into the common texture descriptor
in d3d11_device.cpp. In d3d11_texture.cpp, DecodeSampleCount receives
only Count. In dxvk_graphics.cpp the fragment output state derives
rasterizationSamples from pipeline state and computes the sample mask.
The selector still appears in the texture descriptor, which explains
why GetDesc alone passed the selector controls.

The PE32+ software recipe in scripts/wxe-mesa/build-d3d11.sh uses
Mesa 25.0.7. The following source paths are relative to its
src/gallium directory.

* frontends/lavapipe/lvp_execute.c sets rasterizer multisampling
  from the sample count in update_samples.
* drivers/llvmpipe/lp_rast.c defines lp_sample_pos_4x. In sixteenths,
  the four (x,y) pairs are (6,2), (14,6), (2,10) and (10,14).
  Against the grid's odd thresholds these give x masks 07/7f/01/1f
  and y masks 01/07/1f/7f, matching both guest bitnesses.
* lp_scene.c copies those positions into fixed-point scene state
  in lp_scene_begin_binning. lp_rast_tri_tmp.h uses that state for
  the per-sample plane tests.
* lp_state_fs.c also embeds the table as LLVM constants for 4×
  multisampling. lp_bld_interp.c reads the generated position array
  for interpolation. Clearing the multisample flag would leave
  coverage_samples at one in the fragment shader key.

A center implementation needs to preserve four independent samples
and distinguish center from standard for coverage and interpolation.
Replacing the global table would also change the passing standard
controls. A scene-wide change must account for pattern switches
without a framebuffer change and for compiled shader reuse. This
source trace adds no new execution evidence for the PE32 service.

### Alternating D3D11 targets on one context (#2742)

The stock VGA guest on LXE 5ba6077909d8 ran both PE32 and PE32+.
Only the two probes were injected. Sample quality is fixed at texture
creation, so each switch run uses two 64×64 4× targets on one context.
The grid draws reuse the same vertex and pixel shaders. Each pass clears
its target and reads all four samples per pixel before the next draw.
The third pass reuses the first texture and render target view.

| Arguments | Pass order | Wrong samples per pass | Exit in both builds |
| --- | --- | --- | --- |
| `switch standard` | standard, center, standard | 0, 96, 0 | 1 |
| `switch center` | center, standard, center | 96, 0, 96 | 1 |

All six center passes differed from the center reference by 28/20/20/28
samples across indices 0–3. All twelve passes matched the standard grid.
The failure reproduced regardless of which target was bound first.
The `grid zero` and `raw standard` controls passed in both builds and
`switch zero` returned 22. Guest diagnostics were clear. This test
does not measure pipeline cache hits or physical GPU behavior.

A second guest on the same base cleared the single-sample extraction
target to 0.5 in every channel before each fetch draw. The expected
RGBA8 channel values are exclusively 0 and 255, so a skipped write
would leave a detectable intermediate value. All 14 grid lines and
both raw controls were byte-identical to the first run. Only the two
probe executables changed among ten files read back from the overlay.
Guest diagnostics were again clear.
